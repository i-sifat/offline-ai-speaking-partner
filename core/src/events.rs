//! Events emitted by the core to platform shells (Kotlin/desktop UI).
//!
//! These types are deliberately plain data (strings, numbers, nested
//! structs) so they can be exposed through UniFFI unchanged in Phase 2.

use crate::config::AccentProfile;
use crate::pronunciation::{Correction, PronunciationResult};
use crate::prosody::ProsodyFeatures;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SessionEvent {
    SessionStarted {
        accent: AccentProfile,
    },
    /// SQLite/engine-level notice, e.g. scoring unavailable this turn.
    Notice {
        message: String,
    },
    PartialTranscript {
        text: String,
    },
    FinalTranscript {
        text: String,
    },
    TurnScored {
        result: PronunciationResult,
        prosody: ProsodyFeatures,
    },
    ReplyDelta {
        /// Accumulated reply text so far (not an incremental fragment),
        /// which keeps shell rendering trivial.
        text_so_far: String,
    },
    /// Generation stats for the finished reply: tokens
    /// generated and seconds spent generating (TTS excluded).
    /// Shells show this as a muted footer under the reply.
    TurnStats { tokens: usize, gen_secs: f64 },
    /// One synthesized sentence is ready to play / has played.
    SentenceSpoken {
        text: String,
    },
    /// Barge-in: remaining reply sentences were discarded.
    Interrupted {
        spoken_sentences: usize,
    },
    /// Non-interruptive correction, emitted after the spoken reply.
    CorrectionSuggested {
        correction: Correction,
    },
    SessionEnded {
        turns: usize,
    },
    Error {
        code: String,
        message: String,
    },
}
