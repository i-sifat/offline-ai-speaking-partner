//! Desktop engine adapters behind the core engine traits.
//!
//! TTS/ASR path: audio.cpp GGUF via the flat C-API
//! (`audiocpp_adapter`, feature `audiocpp`) on the Vulkan backend.
//! The old sherpa-onnx adapters are gone — audio.cpp won every
//! bench (Kokoro by ear, Moonshine on accuracy at WER 3.9%).
//! Model files are local paths from the registry in
//! `speaking_partner_core::models`; this crate has no network code.

#[cfg(feature = "audiocpp")]
pub mod audiocpp_adapter;
#[cfg(feature = "llama-cpu")]
pub mod llama_adapter;
#[cfg(feature = "tinyasr")]
pub mod tinyasr_adapter;

use speaking_partner_core::config::AccentProfile;
use speaking_partner_core::engines::{EngineError, EngineResult, PronunciationEngine};
use speaking_partner_core::pronunciation::PronunciationResult;
use std::path::{Path, PathBuf};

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
