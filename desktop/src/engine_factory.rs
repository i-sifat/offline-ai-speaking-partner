//! Conversation-manager construction from CLI options + TTS profile.
//!
//! Engine availability is feature-gated: `audiocpp` (GGUF ASR/TTS),
//! `llama-cpu` / `gpu` (LLM). Without the features the factory returns
//! an actionable error instead of silently degrading.

use speaking_partner_core::config::{AccentProfile, SessionConfig};
use speaking_partner_core::conversation::ConversationManager;
use speaking_partner_core::engines::TtsEngine;
use speaking_partner_core::models::{tts_profiles, TtsProfile};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone)]
pub struct EngineOptions {
    /// Root containing `models/` (LLM) and `audio-cpp/models/` (GGUF
    /// ASR/TTS). Dev default: resolved shipped layout (see below).
    pub models_root: PathBuf,
    pub tts_profile_id: String,
    pub tts_voice: Option<String>,
    pub asr_backend: String,
    pub tts_backend: String,
    pub llm_backend: String,
    /// LLM GGUF filename (catalog pick); None = Gemma 4 E2B default.
    pub llm_model: Option<String>,
    pub llm_threads: i32,
    /// ASR engine: "audiocpp" (Moonshine GGUF, default) or
    /// "tinyasr" (Telegram CPU Zipformer, needs --features tinyasr).
    pub asr_engine: String,
    pub threads: i32,
    /// LLM sampling (Advanced settings; defaults match the
    /// measured conversation tuning).
    pub temperature: f32,
    pub top_k: i32,
    pub ctx_len: u32,
}

/// Default engine threads. Generation on Zen 2 measured best at 4
/// threads (20.6 tok/s) and collapsed at full 16-thread SMT (12.8);
/// smaller machines simply use all logical cores (min(logical, 4)).
pub fn default_threads() -> i32 {
    std::thread::available_parallelism()
        .map(|n| n.get().min(4).max(1) as i32)
        .unwrap_or(4)
}

/// Resolve the shipped models directory (the folder model files are
/// downloaded into and loaded from). Order:
///   1. `$SPEAKING_PARTNER_MODELS`
///   2. `<exe_dir>/models` if it exists (portable install / tarball)
///   3. dev layout `./spikes` if present (checkout builds)
///   4. per-user data dir (`$XDG_DATA_HOME/SpeakingPartner/models`,
///      `~/.local/share/...`, `%LOCALAPPDATA%\SpeakingPartner\models`)
///   5. `<exe_dir>/models` (created by the downloader on first run)
pub fn default_models_root() -> PathBuf {
    if let Some(v) = std::env::var_os("SPEAKING_PARTNER_MODELS") {
        if !v.is_empty() {
            return PathBuf::from(v);
        }
    }
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()));
    if let Some(dir) = &exe_dir {
        let local = dir.join("models");
        if local.is_dir() {
            return local;
        }
    }
    let dev = PathBuf::from("spikes");
    if dev.join("audio-cpp/models").is_dir() {
        return dev;
    }
    if let Some(user) = user_models_dir() {
        return user;
    }
    exe_dir
        .map(|d| d.join("models"))
        .unwrap_or_else(|| PathBuf::from("models"))
}

fn user_models_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        std::env::var_os("LOCALAPPDATA")
            .map(|v| PathBuf::from(v).join("SpeakingPartner").join("models"))
    }
    #[cfg(not(windows))]
    {
        if let Some(x) = std::env::var_os("XDG_DATA_HOME") {
            if !x.is_empty() {
                return Some(PathBuf::from(x).join("SpeakingPartner").join("models"));
            }
        }
        std::env::var_os("HOME")
            .map(|v| PathBuf::from(v).join(".local/share/SpeakingPartner/models"))
    }
}

impl Default for EngineOptions {
    fn default() -> Self {
        let threads = default_threads();
        Self {
            models_root: default_models_root(),
            tts_profile_id: "supertonic_gguf".to_string(),
            tts_voice: None,
            asr_backend: "vulkan".to_string(),
            tts_backend: "vulkan".to_string(),
            llm_backend: "vulkan".to_string(),
            asr_engine: std::env::var("SPEAKING_PARTNER_ASR_ENGINE")
                .unwrap_or_else(|_| "audiocpp".to_string()),
            llm_model: None,
            llm_threads: threads,
            threads,
            temperature: 0.7,
            top_k: 40,
            ctx_len: 4096,
        }
    }
}

/// Hint appended to load failures so first-run users find the fix.
const MODEL_HINT: &str = " — run `speaking-partner models download` (needs internet once) or set --models-root / $SPEAKING_PARTNER_MODELS";

/// Captures synthesized samples so file mode can write the reply wav
/// (and the future playback mode can stream them).
pub struct CaptureTts {
    inner: Box<dyn TtsEngine>,
    captured: Arc<Mutex<Vec<f32>>>,
    captured_sr: Arc<Mutex<u32>>,
}

/// Hard cap on captured TTS audio (~30 min at the device rate).
/// File mode captures one reply; loop mode with --out must not grow
/// RAM for the whole session (that was an unbounded leak).
const CAPTURE_CAP_SECS: usize = 1_800;

fn lock_guard<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl TtsEngine for CaptureTts {
    fn sample_rate(&self) -> u32 {
        self.inner.sample_rate()
    }

    fn synthesize(&mut self, text: &str, voice: &str) -> speaking_partner_core::engines::EngineResult<Vec<f32>> {
        let samples = self.inner.synthesize(text, voice)?;
        *lock_guard(&self.captured_sr) = self.inner.sample_rate();
        let mut cap = lock_guard(&self.captured);
        let max = (self.inner.sample_rate() as usize).max(1) * CAPTURE_CAP_SECS;
        if cap.len() < max {
            let room = max - cap.len();
            cap.extend_from_slice(&samples[..samples.len().min(room)]);
        }
        Ok(samples)
    }
}

pub fn find_profile(id: &str) -> Result<TtsProfile, String> {
    tts_profiles()
        .into_iter()
        .find(|p| p.id == id)
        .ok_or_else(|| format!("unknown TTS profile '{id}' (run `voices` to list)"))
}

#[cfg(feature = "audiocpp")]
fn gguf_path(opts: &EngineOptions, file: &str) -> PathBuf {
    // Shipped layout is flat (`<root>/<file>`); the dev checkout keeps
    // GGUFs under spikes/audio-cpp/models. Prefer whichever exists.
    let flat = opts.models_root.join(file);
    if flat.exists() {
        return flat;
    }
    let dev = opts.models_root.join("audio-cpp/models").join(file);
    if dev.exists() {
        return dev;
    }
    flat
}

/// Same flat-first resolution for the LLM and ASR files.
fn model_path(root: &std::path::Path, subdir: &str, file: &str) -> PathBuf {
    let flat = root.join(file);
    if flat.exists() {
        return flat;
    }
    let nested = root.join(subdir).join(file);
    if nested.exists() {
        return nested;
    }
    flat
}

#[cfg(feature = "audiocpp")]
pub(crate) fn build_audiocpp_tts(
    opts: &EngineOptions,
    profile: &TtsProfile,
) -> Result<Box<dyn TtsEngine>, String> {
    use speaking_partner_engines_desktop::audiocpp_adapter::AudioCppTts;
    let path = gguf_path(opts, &profile.model_file);
    let voice = opts
        .tts_voice
        .clone()
        .unwrap_or_else(|| profile.default_voice.clone());
    let tts = AudioCppTts::load(
        &path,
        Some(&profile.audiocpp_family),
        &opts.tts_backend,
        0,
        opts.threads,
        profile.request_options.clone(),
        &voice,
        profile.sample_rate,
    )
    .map_err(|e| format!("load TTS {} ({}): {}{}", profile.id, path.display(), e.message, MODEL_HINT))?;
    Ok(Box::new(tts))
}

#[cfg(feature = "tinyasr")]
pub(crate) fn build_tinyasr_asr(
    opts: &EngineOptions,
) -> Result<Box<dyn speaking_partner_core::engines::AsrEngine>, String> {
    use speaking_partner_engines_desktop::tinyasr_adapter::TinyAsr;
    let asr_path = model_path(&opts.models_root, "", "tinyasr-en-ru-uk.tzf.gz");
    let vad_path = model_path(&opts.models_root, "", "tinyasr-silero-vad.onnx.gz");
    let engine = TinyAsr::load(&asr_path, &vad_path, opts.threads.max(1) as usize)
        .map_err(|e| {
            format!(
                "load TinyASR ({}): {}{}",
                asr_path.display(),
                e.message,
                MODEL_HINT
            )
        })?;
    Ok(Box::new(engine))
}

#[cfg(not(feature = "tinyasr"))]
pub(crate) fn build_tinyasr_asr(
    _opts: &EngineOptions,
) -> Result<Box<dyn speaking_partner_core::engines::AsrEngine>, String> {
    Err("TinyASR unavailable: rebuild with --features tinyasr".to_string())
}

#[cfg(feature = "audiocpp")]
pub(crate) fn build_audiocpp_asr(
    opts: &EngineOptions,
) -> Result<Box<dyn speaking_partner_core::engines::AsrEngine>, String> {
    use speaking_partner_engines_desktop::audiocpp_adapter::AudioCppMoonshineAsr;
    let path = model_path(
        &opts.models_root,
        "audio-cpp/models",
        "moonshine-streaming-small-q8_0.gguf",
    );
    let asr = AudioCppMoonshineAsr::load(&path, &opts.asr_backend, 0, opts.threads)
        .map_err(|e| format!("load ASR ({}): {}{}", path.display(), e.message, MODEL_HINT))?;
    Ok(Box::new(asr))
}

#[cfg(feature = "llama-cpu")]
pub(crate) fn build_llm(
    opts: &EngineOptions,
) -> Result<Box<dyn speaking_partner_core::engines::LlmEngine>, String> {
    use speaking_partner_engines_desktop::llama_adapter::LlamaCppEngine;
    let file = opts
        .llm_model
        .as_deref()
        .unwrap_or("gemma-4-E2B-it-Q4_K_M.gguf");
    let path = model_path(&opts.models_root, "models", file);
    let gpu_layers = if opts.llm_backend == "vulkan" { 1000 } else { 0 };
    let llm = LlamaCppEngine::load_full(
        &path,
        opts.ctx_len,
        opts.llm_threads,
        280,
        gpu_layers,
        opts.temperature,
        opts.top_k,
        0.92,
        1234,
        true,
    )
    .map_err(|e| format!("load LLM ({}): {}{}", path.display(), e.message, MODEL_HINT))?;
    Ok(Box::new(llm))
}

/// TTS wrapper that plays each synthesized sentence on the default
/// speaker while the mic monitor watches for barge-in. Playback
/// completion/interruption is cooperative: the core's
/// `should_interrupt` predicate (wired to the same flag in loop mode)
/// stops the remaining sentences.
#[cfg(feature = "mic")]
pub struct PlayingTts {
    inner: Box<dyn TtsEngine>,
    interrupt: Arc<std::sync::atomic::AtomicBool>,
    playing: Arc<std::sync::atomic::AtomicBool>,
    captured: Arc<Mutex<Vec<f32>>>,
    captured_sr: Arc<Mutex<u32>>,
    /// Only capture when the caller will write the audio out
    /// (loop --out). Live GUI/loop playback must not accumulate
    /// every reply in RAM for the whole session.
    capture_samples: bool,
}

#[cfg(feature = "mic")]
impl TtsEngine for PlayingTts {
    fn sample_rate(&self) -> u32 {
        self.inner.sample_rate()
    }

    fn synthesize(
        &mut self,
        text: &str,
        voice: &str,
    ) -> speaking_partner_core::engines::EngineResult<Vec<f32>> {
        let samples = self.inner.synthesize(text, voice)?;
        if self.capture_samples {
            *lock_guard(&self.captured_sr) = self.inner.sample_rate();
            let mut cap = lock_guard(&self.captured);
            let max = (self.inner.sample_rate() as usize).max(1) * CAPTURE_CAP_SECS;
            if cap.len() < max {
                let room = max - cap.len();
                cap.extend_from_slice(&samples[..samples.len().min(room)]);
            }
        }
        if !crate::audio::playback_suppressed() {
            crate::audio::play_pcm(
                &samples,
                self.inner.sample_rate(),
                &self.interrupt,
                &self.playing,
            );
        }
        Ok(samples)
    }
}

/// Build a ready-to-run conversation manager plus the captured-TTS
/// buffers (samples, sample rate) for file output.
/// When `playing` is Some((interrupt, playing)), TTS sentences are
/// played aloud (mic feature required); otherwise they are only
/// captured for file output.
#[allow(unreachable_code)] // cfg-gated early returns when features are off
pub fn build_manager(
    opts: &EngineOptions,
    playing: Option<(
        std::sync::Arc<std::sync::atomic::AtomicBool>,
        std::sync::Arc<std::sync::atomic::AtomicBool>,
        bool,
    )>,
) -> Result<
    (
        ConversationManager,
        Arc<Mutex<Vec<f32>>>,
        Arc<Mutex<u32>>,
        TtsProfile,
        String,
    ),
    String,
> {
    let profile = find_profile(&opts.tts_profile_id)?;
    // In no-feature builds the cfg-gated early returns below make the
    // later uses unreachable; reference both so the warnings stay off.
    let _ = &profile;
    let _ = &playing;
    #[cfg(feature = "audiocpp")]
    let asr: Box<dyn speaking_partner_core::engines::AsrEngine> =
        if opts.asr_engine == "tinyasr" {
            build_tinyasr_asr(opts)?
        } else {
            build_audiocpp_asr(opts)?
        };
    #[cfg(not(feature = "audiocpp"))]
    let asr: Box<dyn speaking_partner_core::engines::AsrEngine> = {
        let _ = opts;
        return Err(
            "ASR unavailable: rebuild with --features audiocpp (see IMPLEMENTATION_STATUS.md)"
                .to_string(),
        );
    };

    #[cfg(feature = "llama-cpu")]
    let llm: Box<dyn speaking_partner_core::engines::LlmEngine> = build_llm(opts)?;
    #[cfg(not(feature = "llama-cpu"))]
    let llm: Box<dyn speaking_partner_core::engines::LlmEngine> = {
        return Err(
            "LLM unavailable: rebuild with --features llama-cpu (needs libclang + cmake; see IMPLEMENTATION_STATUS.md)"
                .to_string(),
        );
    };

    let tts_inner: Box<dyn TtsEngine> = match profile.engine.as_str() {
        "audiocpp-gguf" => {
            #[cfg(feature = "audiocpp")]
            {
                build_audiocpp_tts(opts, &profile)?
            }
            #[cfg(not(feature = "audiocpp"))]
            {
                return Err(
                    "TTS unavailable: rebuild with --features audiocpp".to_string(),
                );
            }
        }
        other => {
            return Err(format!(
                "TTS engine '{other}' for profile {} is not wired in desktop file mode yet \
                 (only audiocpp-gguf profiles are wired in the desktop app)",
                profile.id
            ));
        }
    };

    let captured = Arc::new(Mutex::new(Vec::new()));
    let captured_sr = Arc::new(Mutex::new(0u32));
    let tts_boxed: Box<dyn TtsEngine> = match playing {
        Some((interrupt, playing_flag, capture_samples)) => {
            #[cfg(feature = "mic")]
            {
                Box::new(PlayingTts {
                    inner: tts_inner,
                    interrupt,
                    playing: playing_flag,
                    captured: captured.clone(),
                    captured_sr: captured_sr.clone(),
                    capture_samples,
                })
            }
            #[cfg(not(feature = "mic"))]
            {
                let _ = (interrupt, playing_flag, capture_samples);
                return Err(
                    "playback requested but built without the `mic` feature \
                     (rebuild with --features mic)".to_string(),
                );
            }
        }
        None => {
            let _ = tts_inner.sample_rate();
            Box::new(CaptureTts {
                inner: tts_inner,
                captured: captured.clone(),
                captured_sr: captured_sr.clone(),
            })
        }
    };

    let chosen_voice = opts
        .tts_voice
        .clone()
        .unwrap_or_else(|| profile.default_voice.clone());

    let mut config = SessionConfig::for_accent(AccentProfile::EnUs);
    config.tts_voice = chosen_voice.clone();

    let manager = ConversationManager::new(
        config,
        asr,
        tts_boxed,
        llm,
        Box::new(
            speaking_partner_engines_desktop::UnavailablePronunciation::default(),
        ),
    );
    Ok((manager, captured, captured_sr, profile, chosen_voice))
}

