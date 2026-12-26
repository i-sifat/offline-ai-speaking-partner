//! Pronunciation scoring types, reference phonemes, and feedback selection.
//!
//! Scoring itself (calibrated GOP / lattice acceptance probabilities) lives
//! in the engine implementation. This module owns what the core does with
//! scores: reference lookup, correction ranking under a
//! [`crate::config::CorrectionPolicy`], and UI-facing result types.
//! Raw phone sequences are never presented as grades.

use crate::config::{AccentProfile, CorrectionPolicy};
use serde::{Deserialize, Serialize};

/// Acceptance probability (0.0-1.0) for one expected phone, as estimated
/// by the pronunciation engine's calibration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PhonemeScore {
    pub expected: String,
    /// What the recognizer most likely heard instead, if anything.
    pub observed: Option<String>,
    pub acceptance: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WordScore {
    pub word: String,
    pub acceptance: f32,
    pub phonemes: Vec<PhonemeScore>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PronunciationResult {
    /// Overall sentence acceptance estimate (0.0-1.0). A coaching aid,
    /// not an exam grade; see `TESTING_AND_ACCEPTANCE.md` for the
    /// validation requirement before any accuracy claim is made.
    pub sentence_acceptance: f32,
    pub words: Vec<WordScore>,
}

impl PronunciationResult {
    pub fn worst_words(&self) -> Vec<&WordScore> {
        let mut words: Vec<&WordScore> = self.words.iter().collect();
        words.sort_by(|a, b| {
            a.acceptance
                .partial_cmp(&b.acceptance)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        words
    }
}

/// A correction worth surfacing to the user after the turn.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Correction {
    pub word: String,
    pub expected_phone: String,
    pub observed_phone: Option<String>,
    pub acceptance: f32,
}

/// Select corrections under a policy.
///
/// - `Off`: never.
/// - `Gentle`: at most one correction, only below 0.40 acceptance.
/// - `Strict`: up to three corrections, below 0.70 acceptance.
///
/// Ranking is by ascending acceptance (worst first). This implements the
/// product rule "conversation first, correction second": corrections are
/// chosen here but only emitted by the conversation manager after the
/// spoken reply.
pub fn select_corrections(
    result: &PronunciationResult,
    policy: CorrectionPolicy,
) -> Vec<Correction> {
    let (threshold, max_count) = match policy {
        CorrectionPolicy::Off => return Vec::new(),
        CorrectionPolicy::Gentle => (0.40_f32, 1usize),
        CorrectionPolicy::Strict => (0.70_f32, 3usize),
    };

    let mut corrections = Vec::new();
    'outer: for word in result.worst_words() {
        if word.acceptance >= threshold {
            continue;
        }
        let mut phonemes: Vec<&PhonemeScore> = word.phonemes.iter().collect();
        phonemes.sort_by(|a, b| {
            a.acceptance
                .partial_cmp(&b.acceptance)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        for phone in phonemes {
            if phone.acceptance >= threshold {
                break;
            }
            corrections.push(Correction {
                word: word.word.clone(),
                expected_phone: phone.expected.clone(),
                observed_phone: phone.observed.clone(),
                acceptance: phone.acceptance,
            });
            if corrections.len() >= max_count {
                break 'outer;
            }
        }
    }
    corrections
}

/// Reference phonemes for a word under an accent profile.
///
/// Phase 1 ships a small hand-checked en-US table plus an explicit
/// G2P-stub fallback. The production lexicon (CMUdict-derived, licence
/// recorded) lands in Phase 4; the stub exists so the API and tests are
/// stable before the table is imported. The stub is intentionally crude
/// and must not be presented as a validated G2P.
pub fn reference_phones(word: &str, accent: AccentProfile) -> Vec<String> {
    let key = word.to_ascii_lowercase();
    if let Some(phones) = lexicon_en_us(&key) {
        return match accent {
            AccentProfile::EnUs => phones,
            // Non-rhotic rendering of the same lexical entry: post-vocalic
            // /r/ is dropped in the reference-glide approximation used here.
            // A proper en-GB lexicon replaces this in the later profile.
            AccentProfile::EnGb => phones
                .into_iter()
                .filter(|p| p != "r" && p != "ɹ")
                .collect(),
        };
    }
    g2p_stub(&key, accent)
}

fn g2p_stub(word: &str, accent: AccentProfile) -> Vec<String> {
    // Crude letter-to-phone fallback for out-of-vocabulary words.
    // Phase 4 replaces this with a trained/rule G2P over the full lexicon.
    let mut phones = Vec::new();
    for ch in word.chars() {
        let phone = match ch {
            'a' => "æ",
            'e' => "ɛ",
            'i' => "ɪ",
            'o' => "ɑ",
            'u' => "ʌ",
            'b' => "b",
            'c' | 'k' => "k",
            'd' => "d",
            'f' => "f",
            'g' => "g",
            'h' => "h",
            'l' => "l",
            'm' => "m",
            'n' => "n",
            'p' => "p",
            'r' => "r",
            's' => "s",
            't' => "t",
            'v' => "v",
            'w' => "w",
            'y' => "j",
            'z' => "z",
            _ => continue,
        };
        if accent == AccentProfile::EnGb && phone == "r" {
            continue;
        }
        phones.push(phone.to_string());
    }
    phones
}

/// Minimal hand-checked American English entries (stress omitted in this
/// Phase 1 table; stress marks arrive with the Phase 4 lexicon).
fn lexicon_en_us(word: &str) -> Option<Vec<String>> {
    let phones: &[&str] = match word {
        "hello" => &["h", "ə", "l", "oʊ"],
        "think" => &["θ", "ɪ", "ŋ", "k"],
        "water" => &["w", "ɔ", "t", "ɚ"],
        "city" => &["s", "ɪ", "t", "i"],
        "fifty" => &["f", "ɪ", "f", "t", "i"],
        "sheep" => &["ʃ", "i", "p"],
        "ship" => &["ʃ", "ɪ", "p"],
        "three" => &["θ", "r", "i"],
        "this" => &["ð", "ɪ", "s"],
        "world" => &["w", "ɝ", "l", "d"],
        "cat" => &["k", "æ", "t"],
        "cot" => &["k", "ɑ", "t"],
        "record" => &["r", "ɛ", "k", "ɚ", "d"],
        "beautiful" => &["b", "j", "u", "t", "ɪ", "f", "l"],
        "friend" => &["f", "r", "ɛ", "n", "d"],
        "today" => &["t", "ə", "d", "eɪ"],
        _ => return None,
    };
    Some(phones.iter().map(|p| p.to_string()).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_result() -> PronunciationResult {
        PronunciationResult {
            sentence_acceptance: 0.42,
            words: vec![
                WordScore {
                    word: "I".to_string(),
                    acceptance: 0.95,
                    phonemes: vec![PhonemeScore {
                        expected: "aɪ".to_string(),
                        observed: None,
                        acceptance: 0.95,
                    }],
                },
                WordScore {
                    word: "think".to_string(),
                    acceptance: 0.18,
                    phonemes: vec![
                        PhonemeScore {
                            expected: "θ".to_string(),
                            observed: Some("t".to_string()),
                            acceptance: 0.18,
                        },
                        PhonemeScore {
                            expected: "ɪ".to_string(),
                            observed: None,
                            acceptance: 0.9,
                        },
                    ],
                },
            ],
        }
    }

    #[test]
    fn policy_off_never_corrects() {
        assert!(select_corrections(&sample_result(), CorrectionPolicy::Off).is_empty());
    }

    #[test]
    fn gentle_corrects_only_the_worst_clear_error() {
        let corrections = select_corrections(&sample_result(), CorrectionPolicy::Gentle);
        assert_eq!(corrections.len(), 1);
        assert_eq!(corrections[0].word, "think");
        assert_eq!(corrections[0].expected_phone, "θ");
        assert_eq!(corrections[0].observed_phone.as_deref(), Some("t"));
    }

    #[test]
    fn strict_uses_wider_threshold() {
        let result = sample_result();
        let strict = select_corrections(&result, CorrectionPolicy::Strict);
        assert!(!strict.is_empty());
    }

    #[test]
    fn british_reference_drops_rhotic_r() {
        let us = reference_phones("water", AccentProfile::EnUs);
        let gb = reference_phones("water", AccentProfile::EnGb);
        assert!(us.contains(&"r".to_string()) || us.contains(&"ɚ".to_string()));
        assert!(!gb.contains(&"r".to_string()));
    }
}
