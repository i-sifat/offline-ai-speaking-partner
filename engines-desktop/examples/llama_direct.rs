//! Direct llama-cpp-2 usage (upstream simple pattern), bypassing our adapter.
//! Isolates whether the pre-main bad_alloc comes from the binding or our code.

use llama_cpp_2::context::params::LlamaContextParams;
use llama_cpp_2::llama_backend::LlamaBackend;
use llama_cpp_2::llama_batch::LlamaBatch;
use llama_cpp_2::model::params::LlamaModelParams;
use llama_cpp_2::model::LlamaModel;
use llama_cpp_2::sampling::LlamaSampler;
use std::num::NonZeroU32;
use std::path::PathBuf;
use std::time::Instant;

fn main() {
    eprintln!("direct: main entered");
    let backend = LlamaBackend::init().expect("backend init");
    eprintln!("direct: backend ready");
    let model_params = LlamaModelParams::default();
    let model = LlamaModel::load_from_file(
        &backend,
        PathBuf::from("spikes/models/gemma-4-E2B-it-Q4_K_M.gguf"),
        &model_params,
    )
    .expect("load model");
    eprintln!("direct: model loaded");

    let mut ctx_params =
        LlamaContextParams::default().with_n_ctx(NonZeroU32::new(2048));
    ctx_params = ctx_params.with_n_threads(4);
    ctx_params = ctx_params.with_n_threads_batch(4);
    let mut ctx = model.new_context(&backend, ctx_params).expect("new context");
    eprintln!("direct: context created");

    let prompt = "System: You are a friendly English conversation partner.\nUser: Hello, tell me about Dhaka in three sentences.\nAssistant:";
    let tokens_list = model.vocab().tokenize(prompt.as_bytes(), true, true);
    eprintln!("direct: {} prompt tokens", tokens_list.len());

    let mut batch = LlamaBatch::new(512, 1);
    let last_index = (tokens_list.len() - 1) as i32;
    for (i, token) in (0_i32..).zip(tokens_list.iter().copied()) {
        batch.add(token, i, &[0], i == last_index).expect("batch add");
    }
    let t0 = Instant::now();
    ctx.decode(&mut batch).expect("decode prompt");
    eprintln!("direct: prompt decoded in {:.2}s", t0.elapsed().as_secs_f64());

    let mut sampler = LlamaSampler::chain_simple([
        LlamaSampler::dist(1234),
        LlamaSampler::greedy(),
    ]);
    let mut output = String::new();
    let mut n_cur = batch.n_tokens();
    let t0 = Instant::now();
    let mut generated = 0;
    while generated < 64 {
        let token = sampler.sample(&ctx, batch.n_tokens() - 1);
        sampler.accept(token);
        if model.vocab().is_eog(token) {
            break;
        }
        let piece = model.vocab().token_to_piece(token, true, None);
        output.push_str(&String::from_utf8_lossy(&piece));
        batch.clear();
        batch.add(token, n_cur, &[0], true).expect("batch add gen");
        ctx.decode(&mut batch).expect("decode gen");
        n_cur += 1;
        generated += 1;
    }
    let dt = t0.elapsed().as_secs_f64();
    println!("REPLY ({generated} tokens, {dt:.2}s, {:.1} tok/s): {output}", generated as f64 / dt);
}
