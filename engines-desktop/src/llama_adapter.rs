//! llama.cpp adapter (Phase 2.2, v2).
//!
//! Improvements over the v1 spike:
//! - The model's own chat template is applied (fallback: raw
//!   "Role: text" completion prompt when the model has no template).
//! - Sampling is temp/top-k/top-p/min-p chain (greedy when temp <= 0),
//!   not greedy-only.
//! - The `llama_context` persists across turns. Each `generate()`
//!   re-renders the full prompt from core messages and feeds only the
//!   token suffix that is not already in the KV cache; if the
//!   retokenized history does not match what is already fed, the
//!   context is recreated and the full prompt is fed (correctness
//!   over speed).
//!
//! Lifetime safety: the context borrows the model in the crate's API,
//! so it is stored as `LlamaContext<'static>` via a transmute. This is
//! sound here because (a) the model and backend are owned by this same
//! struct, (b) the underlying C objects are heap-allocated and stable
//! across Rust moves, and (c) `Drop` tears down in the order
//! context -> model -> backend (fields are `Option`s taken in that
//! order). The engine must not be moved after first use in a way that
//! violates (b) for the C pointers — they are raw C pointers, stable
//! regardless of Rust-side moves.
//!
//! Known limitation: thinking-mode suppression for chat-template
//! models is NOT done via template kwargs (this llama.cpp version's
//! Rust binding exposes no `llama_chat_apply_template_ext`). Raw
//! completion prompts do not trigger thinking on Gemma 4 (measured);
//! template prompts are verified by the spike example. If a template
//! emits a thinking block, it is included in the returned text — the
//! conversation manager's sentence splitter will speak it, so this
//! must be checked per model (see spike output) before shipping a
//! template-based profile.

use speaking_partner_core::engines::{EngineError, EngineResult, LlmEngine, Message, Role};
use std::num::NonZeroU32;
use std::path::Path;
use std::time::Instant;

type Ctx<'a> = llama_cpp_2::context::LlamaContext<'a>;

pub struct LlamaCppEngine {
    backend: Option<&'static llama_cpp_2::llama_backend::LlamaBackend>,
    model: Option<llama_cpp_2::model::LlamaModel>,
    ctx: Option<Ctx<'static>>,
    fed_prompt_tokens: Vec<llama_cpp_2::token::LlamaToken>,
    fed_generated_tokens: Vec<llama_cpp_2::token::LlamaToken>,
    n_ctx: u32,
    n_threads: i32,
    max_new_tokens: i32,
    temperature: f32,
    top_k: i32,
    top_p: f32,
    seed: u32,
    turn_counter: u32,
    use_chat_template: bool,
}


/// The llama backend can only be initialized once per process
/// (a second `LlamaBackend::init` fails with
/// `BackendAlreadyInitialized`), but the GUI rebuilds the engine
/// on every Talk press. Keep one process-wide backend for life.
fn global_backend() -> EngineResult<&'static llama_cpp_2::llama_backend::LlamaBackend> {
    use std::sync::OnceLock;
    static BACKEND: OnceLock<llama_cpp_2::llama_backend::LlamaBackend> = OnceLock::new();
    if let Some(b) = BACKEND.get() {
        return Ok(b);
    }
    let b = llama_cpp_2::llama_backend::LlamaBackend::init()
        .map_err(|e| EngineError::new(format!("llama backend init: {e:?}")))?;
    match BACKEND.set(b) {
        Ok(()) => Ok(BACKEND.get().expect("backend just set")),
        Err(_) => Ok(BACKEND.get().expect("backend set by racing thread")),
    }
}

impl LlamaCppEngine {
    pub fn load(
        model_path: &Path,
        n_ctx: u32,
        n_threads: i32,
        max_new_tokens: i32,
    ) -> EngineResult<Self> {
        Self::load_full(model_path, n_ctx, n_threads, max_new_tokens, 0, 0.7, 40, 0.92, 1234, true)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn load_full(
        model_path: &Path,
        n_ctx: u32,
        n_threads: i32,
        max_new_tokens: i32,
        gpu_layers: u32,
        temperature: f32,
        top_k: i32,
        top_p: f32,
        seed: u32,
        use_chat_template: bool,
    ) -> EngineResult<Self> {
        // Polaris/RADV: stop Mesa silently spilling VRAM allocations
        // into system memory (measured collapse to ~6 tok/s when VRAM
        // fills; see ggml-org discussion #23295 / RX 580 guides).
        // Respect an explicit user setting.
        #[cfg(target_os = "linux")]
        if std::env::var_os("RADV_PERFTEST").is_none() {
            std::env::set_var("RADV_PERFTEST", "nogttspill");
        }
        let backend = global_backend()?;
        #[allow(unused_mut)]
        let mut model_params = llama_cpp_2::model::params::LlamaModelParams::default();
        if gpu_layers > 0 {
            // Only takes effect when a GPU backend was compiled in
            // (feature `llama-vulkan`); on CPU-only builds the value
            // is ignored by the backend and layers stay on CPU.
            model_params = model_params.with_n_gpu_layers(gpu_layers);
        }
        let model = llama_cpp_2::model::LlamaModel::load_from_file(
            &backend,
            model_path,
            &model_params,
        )
        .map_err(|e| EngineError::new(format!("load GGUF {}: {e:?}", model_path.display())))?;
        Ok(Self {
            backend: Some(backend),
            model: Some(model),
            ctx: None,
            fed_prompt_tokens: Vec::new(),
            fed_generated_tokens: Vec::new(),
            n_ctx,
            n_threads,
            max_new_tokens,
            temperature,
            top_k,
            top_p,
            seed,
            turn_counter: 0,
            use_chat_template,
        })
    }

    fn ensure_ctx(&mut self) -> EngineResult<()> {
        if self.ctx.is_some() {
            return Ok(());
        }
        let backend = self.backend.as_ref().expect("backend present");
        let model = self.model.as_ref().expect("model present");
        let mut ctx_params =
            llama_cpp_2::context::params::LlamaContextParams::default()
                .with_n_ctx(NonZeroU32::new(self.n_ctx));
        ctx_params = ctx_params.with_n_threads(self.n_threads);
        ctx_params = ctx_params.with_n_threads_batch(self.n_threads);
        // KV cache at Q8_0 (default): halves KV RAM/VRAM vs F16 with
        // no measured speed or quality change for short conversational
        // contexts on the RX 580 (see LLAMA_CPP_OPTIMIZATION_REPORT.md).
        // SPEAKING_PARTNER_KV_CACHE=f16|q4_0 overrides.
        let kv = match std::env::var("SPEAKING_PARTNER_KV_CACHE").ok().as_deref() {
            Some("f16") => llama_cpp_2::context::params::KvCacheType::F16,
            Some("q4_0") => llama_cpp_2::context::params::KvCacheType::Q4_0,
            _ => llama_cpp_2::context::params::KvCacheType::Q8_0,
        };
        ctx_params = ctx_params.with_type_k(kv).with_type_v(kv);
        let ctx = model
            .new_context(backend, ctx_params)
            .map_err(|e| EngineError::new(format!("create llama context: {e:?}")))?;
        // SAFETY: see module docs — model/backend are owned by this
        // struct, C objects are heap-stable, Drop order is manual.
        let ctx: Ctx<'static> = unsafe { std::mem::transmute(ctx) };
        self.ctx = Some(ctx);
        Ok(())
    }

    fn reset_ctx(&mut self) -> EngineResult<()> {
        self.ctx = None;
        self.fed_prompt_tokens.clear();
        self.fed_generated_tokens.clear();
        self.ensure_ctx()
    }

    fn build_prompt(&self, messages: &[Message]) -> EngineResult<String> {
        if self.use_chat_template {
            if let Some(model) = self.model.as_ref() {
                if let Ok(tmpl) = model.chat_template(None) {
                    let chat: Vec<llama_cpp_2::model::LlamaChatMessage> = messages
                        .iter()
                        .map(|m| {
                            let role = match m.role {
                                Role::System => "system",
                                Role::User => "user",
                                Role::Assistant => "assistant",
                            };
                            llama_cpp_2::model::LlamaChatMessage::new(
                                role.to_string(),
                                m.content.clone(),
                            )
                        })
                        .collect::<Result<_, _>>()
                        .map_err(|e| EngineError::new(format!("chat message: {e:?}")))?;
                    if let Ok(prompt) = model.apply_chat_template(&tmpl, &chat, true) {
                        return Ok(prompt);
                    }
                    // Fall through to raw completion on template errors.
                }
            }
        }
        let mut prompt = String::new();
        for message in messages {
            let role = match message.role {
                Role::System => "System",
                Role::User => "User",
                Role::Assistant => "Assistant",
            };
            prompt.push_str(&format!("{role}: {}\n", message.content));
        }
        prompt.push_str("Assistant:");
        Ok(prompt)
    }

    fn make_sampler(&self) -> llama_cpp_2::sampling::LlamaSampler {
        use llama_cpp_2::sampling::LlamaSampler;
        let seed = self.seed.wrapping_add(self.turn_counter);
        if self.temperature <= 0.0 {
            LlamaSampler::chain_simple([LlamaSampler::dist(seed), LlamaSampler::greedy()])
        } else {
            LlamaSampler::chain_simple([
                LlamaSampler::top_k(self.top_k),
                LlamaSampler::top_p(self.top_p, 1),
                LlamaSampler::min_p(0.05, 1),
                LlamaSampler::temp(self.temperature),
                LlamaSampler::dist(seed),
            ])
        }
    }
}

impl Drop for LlamaCppEngine {
    fn drop(&mut self) {
        // Context first, then model, then backend (see module docs).
        self.ctx = None;
        self.fed_prompt_tokens.clear();
        self.fed_generated_tokens.clear();
        self.model = None;
        self.backend = None;
    }
}

impl LlmEngine for LlamaCppEngine {
    fn generate(
        &mut self,
        messages: &[Message],
        on_token: &mut dyn FnMut(&str),
    ) -> EngineResult<String> {
        let started = Instant::now();
        self.ensure_ctx()?;
        self.turn_counter += 1;

        let prompt = self.build_prompt(messages)?;
        // Tokenize in a scope so the vocab borrow ends before the
        // mutable context borrow below (disjoint-field splitting).
        let prompt_tokens = {
            let model = self.model.as_ref().expect("model present");
            model.vocab().tokenize(prompt.as_bytes(), true, true)
        };
        if prompt_tokens.len() + self.max_new_tokens as usize > self.n_ctx as usize {
            return Err(EngineError::new(format!(
                "prompt+max_new ({}+{}) exceeds n_ctx ({})",
                prompt_tokens.len(),
                self.max_new_tokens,
                self.n_ctx
            )));
        }

        // Decide the reusable KV prefix: previous prompt tokens plus
        // the previously generated tokens, iff the new prompt's
        // retokenization matches that exact sequence.
        let reusable = {
            let prev_len = self.fed_prompt_tokens.len();
            let gen_len = self.fed_generated_tokens.len();
            prompt_tokens.len() >= prev_len + gen_len
                && prompt_tokens[..prev_len] == self.fed_prompt_tokens[..]
                && prompt_tokens[prev_len..prev_len + gen_len] == self.fed_generated_tokens[..]
        };
        let (feed_from, start_pos) = if reusable {
            (
                self.fed_prompt_tokens.len() + self.fed_generated_tokens.len(),
                (self.fed_prompt_tokens.len() + self.fed_generated_tokens.len()) as i32,
            )
        } else {
            self.reset_ctx()?;
            (0usize, 0i32)
        };

        let mut sampler = self.make_sampler();
        let ctx = self.ctx.as_mut().expect("ctx present");
        let suffix = &prompt_tokens[feed_from..];
        // batch capacity must fit the whole suffix: a fixed 512
        // made any prompt over 512 fresh tokens fail outright
        let mut batch = llama_cpp_2::llama_batch::LlamaBatch::new(suffix.len().max(1) as i32, 1);
        if !suffix.is_empty() {
            let last_index = (suffix.len() - 1) as i32;
            for (i, token) in suffix.iter().enumerate() {
                batch
                    .add(*token, start_pos + i as i32, &[0], i as i32 == last_index)
                    .map_err(|e| EngineError::new(format!("batch add prompt: {e:?}")))?;
            }
            ctx.decode(&mut batch)
                .map_err(|e| EngineError::new(format!("decode prompt: {e:?}")))?;
        }
        let prompt_s = started.elapsed().as_secs_f64();

        let mut decoder = encoding_rs::UTF_8.new_decoder();
        let mut output = String::new();
        let mut generated_tokens: Vec<llama_cpp_2::token::LlamaToken> = Vec::new();
        let mut n_cur = start_pos + suffix.len() as i32;
        let gen_start = Instant::now();
        while (generated_tokens.len() as i32) < self.max_new_tokens {
            let token = sampler.sample(ctx, batch.n_tokens() - 1);
            sampler.accept(token);
            // Disjoint-field borrow: ctx is borrowed from self.ctx,
            // vocab from self.model — allowed by the borrow checker.
            let vocab = self.model.as_ref().expect("model present").vocab();
            if vocab.is_eog(token) {
                break;
            }
            generated_tokens.push(token);
            let piece = vocab.token_to_piece(token, true, None);
            let mut piece_str =
                String::with_capacity(decoder.max_utf8_buffer_length(piece.len()).unwrap_or(piece.len()));
            let (_, _, _) = decoder.decode_to_string(&piece, &mut piece_str, false);
            output.push_str(&piece_str);
            on_token(&output); // callback copies; cloning here was O(n^2) churn
            batch.clear();
            batch
                .add(token, n_cur, &[0], true)
                .map_err(|e| EngineError::new(format!("batch add gen: {e:?}")))?;
            ctx.decode(&mut batch)
                .map_err(|e| EngineError::new(format!("decode gen: {e:?}")))?;
            n_cur += 1;
        }
        let gen_s = gen_start.elapsed().as_secs_f64();

        self.fed_prompt_tokens = prompt_tokens;
        self.fed_generated_tokens = generated_tokens.clone();
        eprintln!(
            "[llama_adapter] reused_prefix={} prompt+first_s={:.2} gen_tokens={} gen_s={:.2} gen_tok_s={:.1}",
            reusable,
            prompt_s,
            generated_tokens.len(),
            gen_s,
            generated_tokens.len() as f64 / gen_s.max(1e-9)
        );
        Ok(output.trim().to_string())
    }
}
