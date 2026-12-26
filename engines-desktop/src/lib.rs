//! Desktop engine adapters behind the core engine traits.
//!
//! TTS/ASR primary path: audio.cpp GGUF via the flat C-API
//! (`audiocpp_adapter`, feature `audiocpp`) on the Vulkan backend.
//! Legacy sherpa-onnx adapters (Supertonic/Pocket, ONNX/CPU) remain
//! as fallbacks. Kokoro and the sherpa Moonshine ASR adapter were
//! removed 25 Dec 2026: Kokoro by user listening verdict (robotic,
//! flat prosody), sherpa Moonshine after the ASR bench showed the
//! audio.cpp Moonshine GGUF matches its accuracy (WER 3.9%) on the
//! Vulkan path. Model files are local paths from the registry in
//! `speaking_partner_core::models`; this crate has no network code.

#[cfg(feature = "audiocpp")]
pub mod audiocpp_adapter;
#[cfg(feature = "llama-cpu")]
pub mod llama_adapter;

use speaking_partner_core::config::AccentProfile;
use speaking_partner_core::engines::{
    EngineError, EngineResult, PronunciationEngine, TtsEngine,
};
use speaking_partner_core::pronunciation::PronunciationResult;
use std::path::{Path, PathBuf};

fn engine_err(context: &str, message: impl std::fmt::Display) -> EngineError {
    EngineError::new(format!("{context}: {message}"))
}

/// Supertonic 3 TTS adapter (sherpa-onnx offline TTS).
///
/// The user listening test ranked Supertonic first, Pocket second and
/// Kokoro last (Kokoro bundle removed from this host). Default speaker
/// is configurable (`sid`); language is passed via GenerationConfig
/// extra["lang"] ("en" for English; GB/US variants follow the bundle's
/// documented codes once pinned).
pub struct SupertonicTts {
    tts: sherpa_onnx::OfflineTts,
    sid: i32,
    lang: String,
}

impl SupertonicTts {
    pub fn new(model_dir: &Path, num_threads: i32, sid: i32, lang: &str) -> EngineResult<Self> {
        let p = |name: &str| -> String {
            model_dir.join(name).to_string_lossy().into_owned()
        };
        let config = sherpa_onnx::OfflineTtsConfig {
            model: sherpa_onnx::OfflineTtsModelConfig {
                supertonic: sherpa_onnx::OfflineTtsSupertonicModelConfig {
                    duration_predictor: Some(p("duration_predictor.int8.onnx")),
                    text_encoder: Some(p("text_encoder.int8.onnx")),
                    vector_estimator: Some(p("vector_estimator.int8.onnx")),
                    vocoder: Some(p("vocoder.int8.onnx")),
                    tts_json: Some(p("tts.json")),
                    unicode_indexer: Some(p("unicode_indexer.bin")),
                    voice_style: Some(p("voice.bin")),
                },
                num_threads,
                provider: Some("cpu".to_string()),
                ..Default::default()
            },
            ..Default::default()
        };
        let tts = sherpa_onnx::OfflineTts::create(&config)
            .ok_or_else(|| engine_err("create Supertonic TTS", "returned None (check model paths)"))?;
        Ok(Self {
            tts,
            sid,
            lang: lang.to_string(),
        })
    }
}

impl TtsEngine for SupertonicTts {
    fn sample_rate(&self) -> u32 {
        self.tts.sample_rate() as u32
    }

    fn synthesize(&mut self, text: &str, _voice: &str) -> EngineResult<Vec<f32>> {
        let mut extra = std::collections::HashMap::new();
        extra.insert(
            "lang".to_string(),
            serde_json::Value::String(self.lang.clone()),
        );
        let generation = sherpa_onnx::GenerationConfig {
            sid: self.sid,
            speed: 1.0,
            num_steps: 8,
            extra: Some(extra),
            ..Default::default()
        };
        let audio = self
            .tts
            .generate_with_config(text, &generation, Some(|_s: &[f32], _p: f32| -> bool { true }))
            .ok_or_else(|| engine_err("Supertonic synthesis failed", "returned None"))?;
        Ok(audio.samples().to_vec())
    }
}

/// Pocket TTS adapter (sherpa-onnx, zero-shot voice cloning from a
/// reference sample). The reference audio (samples + sample rate) is
/// fixed at construction; a shipped voice profile would bundle one
/// licensed reference clip per voice.
pub struct PocketTts {
    tts: sherpa_onnx::OfflineTts,
    reference_audio: Vec<f32>,
    reference_sample_rate: i32,
}

impl PocketTts {
    pub fn new(
        model_dir: &Path,
        num_threads: i32,
        reference_audio: Vec<f32>,
        reference_sample_rate: i32,
    ) -> EngineResult<Self> {
        let p = |name: &str| -> String {
            model_dir.join(name).to_string_lossy().into_owned()
        };
        let config = sherpa_onnx::OfflineTtsConfig {
            model: sherpa_onnx::OfflineTtsModelConfig {
                pocket: sherpa_onnx::OfflineTtsPocketModelConfig {
                    lm_flow: Some(p("lm_flow.int8.onnx")),
                    lm_main: Some(p("lm_main.int8.onnx")),
                    encoder: Some(p("encoder.onnx")),
                    decoder: Some(p("decoder.int8.onnx")),
                    text_conditioner: Some(p("text_conditioner.onnx")),
                    vocab_json: Some(p("vocab.json")),
                    token_scores_json: Some(p("token_scores.json")),
                    ..Default::default()
                },
                num_threads,
                provider: Some("cpu".to_string()),
                ..Default::default()
            },
            ..Default::default()
        };
        let tts = sherpa_onnx::OfflineTts::create(&config)
            .ok_or_else(|| engine_err("create Pocket TTS", "returned None (check model paths)"))?;
        Ok(Self {
            tts,
            reference_audio,
            reference_sample_rate,
        })
    }
}

impl TtsEngine for PocketTts {
    fn sample_rate(&self) -> u32 {
        self.tts.sample_rate() as u32
    }

    fn synthesize(&mut self, text: &str, _voice: &str) -> EngineResult<Vec<f32>> {
        let generation = sherpa_onnx::GenerationConfig {
            reference_audio: Some(self.reference_audio.clone()),
            reference_sample_rate: self.reference_sample_rate,
            num_steps: 5,
            ..Default::default()
        };
        let audio = self
            .tts
            .generate_with_config(text, &generation, Some(|_s: &[f32], _p: f32| -> bool { true }))
            .ok_or_else(|| engine_err("Pocket synthesis failed", "returned None"))?;
        Ok(audio.samples().to_vec())
    }
}

/// Placeholder pronunciation engine used until the Pronunciada/ZIPA
/// ONNX adapter lands (Phase 4, ADR-007). The conversation manager
/// treats its error as "unscored turn" and continues the conversation,
/// which is the designed degradation path.
#[derive(Debug, Default)]
pub struct UnavailablePronunciation {
    pub reason: String,
}

impl PronunciationEngine for UnavailablePronunciation {
    fn score(
        &mut self,
        _audio: &[f32],
        _intended_text: &str,
        _accent: AccentProfile,
    ) -> EngineResult<PronunciationResult> {
        Err(EngineError::new(format!(
            "pronunciation engine not yet integrated: {}",
            if self.reason.is_empty() {
                "pending Phase 4 (Pronunciada/ZIPA adapter)"
            } else {
                &self.reason
            }
        )))
    }
}

/// Resolve a model-bundle path relative to an explicit models root.
/// Kept here so desktop binaries and examples share one convention.
pub fn bundle_path(models_root: &Path, bundle: &str) -> PathBuf {
    models_root.join(bundle)
}
