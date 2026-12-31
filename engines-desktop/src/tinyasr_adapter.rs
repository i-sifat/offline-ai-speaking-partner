//! TinyASR adapter (Telegram's on-device Zipformer ASR).
//!
//! CPU-only INT4 inference in pure Rust: a 32 MiB language pack
//! decodes conversation turns at tens of times realtime and
//! needs no GPU. This is the alternative to the audio.cpp
//! Moonshine GGUF path for machines where a 287 MiB ASR model
//! (or its Vulkan runtime) is too much. Models and runtime are
//! Apache-2.0 (relicensed by Telegram in Dec 2026).

use speaking_partner_core::engines::{AsrEngine, EngineError, EngineResult};
use std::io::Read;
use std::path::Path;

pub struct TinyAsr {
    models: tinyasr::Models,
}

fn gunzip(path: &Path) -> EngineResult<Vec<u8>> {
    let f = std::fs::File::open(path).map_err(|e| {
        EngineError::new(format!("tinyasr: cannot open {}: {e}", path.display()))
    })?;
    let mut out = Vec::new();
    flate2::read::GzDecoder::new(f)
        .read_to_end(&mut out)
        .map_err(|e| EngineError::new(format!("tinyasr: gunzip {}: {e}", path.display())))?;
    Ok(out)
}

impl TinyAsr {
    pub fn load(asr_gz: &Path, vad_gz: &Path, threads: usize) -> EngineResult<Self> {
        let asr = gunzip(asr_gz)?;
        let vad = gunzip(vad_gz)?;
        let mut models = tinyasr::Models::load(tinyasr::Files { asr: &asr, vad: &vad })
            .map_err(|e| EngineError::new(format!("tinyasr load: {e}")))?;
        models.set_threads(threads.max(1));
        Ok(Self { models })
    }
}

impl AsrEngine for TinyAsr {
    fn sample_rate(&self) -> u32 {
        16_000
    }

    fn transcribe(&mut self, audio: &[f32]) -> EngineResult<String> {
        let mut tr = tinyasr::Transcription::new(&self.models, "en", 4)
            .map_err(EngineError::new)?;
        tr.push(audio);
        tr.finish();
        let mut text = String::new();
        for words in tr {
            for w in words {
                if !w.join && !text.is_empty() {
                    text.push(' ');
                }
                text.push_str(&w.text);
            }
        }
        Ok(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_model_is_an_error_not_a_panic() {
        let r = TinyAsr::load(
            Path::new("/nonexistent/tinyasr-en-ru-uk.tzf.gz"),
            Path::new("/nonexistent/silero_vad.onnx.gz"),
            2,
        );
        assert!(r.is_err());
    }
}
