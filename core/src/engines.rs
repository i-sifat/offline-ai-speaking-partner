//! Inference engine traits.
//!
//! Platform implementations wrap sherpa-onnx (ASR/VAD/TTS), llama.cpp (LLM),
//! and ONNX Runtime (pronunciation). The core depends only on these traits,
//! so model/engine swaps are configuration changes, not redesigns.

use crate::config::AccentProfile;
use crate::pronunciation::PronunciationResult;
use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EngineError {
    pub message: String,
}

impl EngineError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl fmt::Display for EngineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "engine error: {}", self.message)
    }
}

impl std::error::Error for EngineError {}

pub type EngineResult<T> = Result<T, EngineError>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Role {
    System,
    User,
    Assistant,
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Role::System => "system",
            Role::User => "user",
            Role::Assistant => "assistant",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Message {
    pub role: Role,
    pub content: String,
}

impl Message {
    pub fn system(content: impl Into<String>) -> Self {
        Self {
            role: Role::System,
            content: content.into(),
        }
    }
    pub fn user(content: impl Into<String>) -> Self {
        Self {
            role: Role::User,
            content: content.into(),
        }
    }
    pub fn assistant(content: impl Into<String>) -> Self {
        Self {
            role: Role::Assistant,
            content: content.into(),
        }
    }
}

/// Speech-to-text. Implementations: sherpa-onnx streaming ASR (Moonshine by
/// default), whisper.cpp as an importable fallback profile.
pub trait AsrEngine: Send {
    fn sample_rate(&self) -> u32 {
        16_000
    }
    fn transcribe(&mut self, audio: &[f32]) -> EngineResult<String>;
}

/// Text-to-speech. Implementations: Kokoro-82M via sherpa-onnx.
pub trait TtsEngine: Send {
    fn sample_rate(&self) -> u32 {
        24_000
    }
    fn synthesize(&mut self, text: &str, voice: &str) -> EngineResult<Vec<f32>>;
}

/// Conversational LLM. Implementations: llama.cpp over GGUF, in-process.
/// `on_token` is invoked for each streamed chunk (typically sub-word
/// pieces); the full reply is also returned.
pub trait LlmEngine: Send {
    fn generate(
        &mut self,
        messages: &[Message],
        on_token: &mut dyn FnMut(&str),
    ) -> EngineResult<String>;
}

/// Pronunciation scoring. Implementations: Pronunciada/ZIPA via ONNX
/// Runtime (spike-gated, ADR-007), or the ZIPA+GOP fallback scorer.
/// Returns calibrated acceptance probabilities, never raw phone strings
/// presented as grades.
pub trait PronunciationEngine: Send {
    fn score(
        &mut self,
        audio: &[f32],
        intended_text: &str,
        accent: AccentProfile,
    ) -> EngineResult<PronunciationResult>;
}

/// Optional keyword/wake-word spotting. Not enabled by default on any
/// platform; on Android it may only run inside an already-running
/// microphone foreground service (see `ANDROID_IMPLEMENTATION.md`).
pub trait WakeWordEngine: Send {
    fn process(&mut self, audio: &[f32]) -> EngineResult<bool>;
}

/// Deterministic fake engines for core tests and the demo binary.
/// These exist so the conversation state machine can be verified without
/// model files or target hardware; they make no quality claims.
pub mod fake {
    use super::*;
    use crate::pronunciation::PronunciationResult;
    use std::collections::VecDeque;

    #[derive(Debug, Default)]
    pub struct FakeAsr {
        pub transcript: String,
        pub calls: usize,
    }

    impl FakeAsr {
        pub fn new(transcript: impl Into<String>) -> Self {
            Self {
                transcript: transcript.into(),
                calls: 0,
            }
        }
    }

    impl AsrEngine for FakeAsr {
        fn transcribe(&mut self, _audio: &[f32]) -> EngineResult<String> {
            self.calls += 1;
            Ok(self.transcript.clone())
        }
    }

    #[derive(Debug, Default)]
    pub struct FakeTts {
        /// Every text passed to `synthesize`, in order.
        pub spoken: Vec<String>,
    }

    impl TtsEngine for FakeTts {
        fn synthesize(&mut self, text: &str, _voice: &str) -> EngineResult<Vec<f32>> {
            self.spoken.push(text.to_string());
            // 0.1 s of silence per call keeps callers' duration math sane.
            Ok(vec![0.0; (self.sample_rate() / 10) as usize])
        }
    }

    #[derive(Debug)]
    pub struct FakeLlm {
        pub replies: VecDeque<String>,
        pub calls: usize,
        pub last_messages: Vec<Message>,
    }

    impl Default for FakeLlm {
        fn default() -> Self {
            Self {
                replies: VecDeque::new(),
                calls: 0,
                last_messages: Vec::new(),
            }
        }
    }

    impl FakeLlm {
        pub fn new(replies: impl IntoIterator<Item = impl Into<String>>) -> Self {
            Self {
                replies: replies.into_iter().map(Into::into).collect(),
                calls: 0,
                last_messages: Vec::new(),
            }
        }
    }

    impl LlmEngine for FakeLlm {
        fn generate(
            &mut self,
            messages: &[Message],
            on_token: &mut dyn FnMut(&str),
        ) -> EngineResult<String> {
            self.calls += 1;
            self.last_messages = messages.to_vec();
            let reply = self
                .replies
                .pop_front()
                .unwrap_or_else(|| "I see.".to_string());
            // Stream in three chunks so tests can observe delta events.
            let third = (reply.chars().count() / 3).max(1);
            let mut done = 0usize;
            for ch in reply.chars() {
                let _ = ch;
                done += 1;
                if done == third || done == third * 2 {
                    let upto: String = reply.chars().take(done).collect();
                    on_token(&upto);
                }
            }
            on_token(&reply);
            Ok(reply)
        }
    }

    #[derive(Debug, Default)]
    pub struct FakePronunciation {
        pub result: Option<PronunciationResult>,
        pub calls: usize,
    }

    impl FakePronunciation {
        pub fn new(result: PronunciationResult) -> Self {
            Self {
                result: Some(result),
                calls: 0,
            }
        }
        pub fn failing(message: &str) -> Self {
            let _ = EngineError::new(message);
            Self {
                result: None,
                calls: 0,
            }
        }
    }

    impl PronunciationEngine for FakePronunciation {
        fn score(
            &mut self,
            _audio: &[f32],
            _intended_text: &str,
            _accent: AccentProfile,
        ) -> EngineResult<PronunciationResult> {
            self.calls += 1;
            self.result
                .clone()
                .ok_or_else(|| EngineError::new("fake pronunciation engine has no result"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fake::*;
    use super::*;

    #[test]
    fn fake_llm_streams_and_counts_calls() {
        let mut llm = FakeLlm::new(["Hello there, friend."]);
        let mut chunks = Vec::new();
        let reply = llm
            .generate(
                &[Message::user("hi")],
                &mut |chunk| chunks.push(chunk.to_string()),
            )
            .expect("fake llm works");
        assert_eq!(reply, "Hello there, friend.");
        assert_eq!(llm.calls, 1);
        assert!(chunks.len() >= 2);
        assert_eq!(chunks.last().expect("chunk").as_str(), reply.as_str());
    }
}
