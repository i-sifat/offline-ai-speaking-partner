//! Session configuration shared across platforms.

use serde::{Deserialize, Serialize};

/// Target accent profile. Scoring, reference phonemes, and the TTS voice
/// follow the selected profile; there is no accent classifier in v1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AccentProfile {
    /// American English (v1 default): rhotic reference.
    EnUs,
    /// British English (later profile): non-rhotic reference.
    EnGb,
}

impl AccentProfile {
    pub fn code(self) -> &'static str {
        match self {
            AccentProfile::EnUs => "en-US",
            AccentProfile::EnGb => "en-GB",
        }
    }

    pub fn system_prompt_hint(self) -> &'static str {
        match self {
            AccentProfile::EnUs => {
                "Speak American English. Use natural, conversational American phrasing."
            }
            AccentProfile::EnGb => {
                "Speak British English. Use natural, conversational British phrasing."
            }
        }
    }
}

/// How assertively the partner surfaces pronunciation corrections.
///
/// Corrections are always delivered after the spoken reply (never by
/// interrupting the user), see `pronunciation::select_corrections`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CorrectionPolicy {
    /// Never surface corrections during conversation.
    Off,
    /// At most one correction per turn, only for clear errors.
    Gentle,
    /// Up to three corrections per turn, lower threshold.
    Strict,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionConfig {
    pub accent: AccentProfile,
    pub correction_policy: CorrectionPolicy,
    /// Maximum number of completed turns kept in the LLM context window.
    pub max_context_turns: usize,
    /// Default TTS voice identifier for the selected accent profile.
    pub tts_voice: String,
}

impl Default for SessionConfig {
    fn default() -> Self {
        Self {
            accent: AccentProfile::EnUs,
            correction_policy: CorrectionPolicy::Gentle,
            max_context_turns: 12,
            // Supertonic sid 6 (user listening-test winner, Dec 2026).
            tts_voice: "supertonic-6".to_string(),
        }
    }
}

impl SessionConfig {
    pub fn for_accent(accent: AccentProfile) -> Self {
        let mut config = Self::default();
        config.accent = accent;
        if accent == AccentProfile::EnGb {
            config.tts_voice = "supertonic-6-gb".to_string();
        }
        config
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn british_profile_switches_voice_and_prompt() {
        let config = SessionConfig::for_accent(AccentProfile::EnGb);
        assert_eq!(config.accent.code(), "en-GB");
        assert_ne!(config.tts_voice, SessionConfig::default().tts_voice);
        assert!(config.accent.system_prompt_hint().contains("British"));
    }
}
