//! Runnable demonstration of one full conversation turn against fake
//! engines. This proves the core state machine, not speech quality:
//! no real ASR/LLM/TTS models are involved.
//!
//! Run with: cargo run --example demo_turn

use speaking_partner_core::config::{CorrectionPolicy, SessionConfig};
use speaking_partner_core::conversation::ConversationManager;
use speaking_partner_core::engines::fake::{
    FakeAsr, FakeLlm, FakePronunciation, FakeTts,
};
use speaking_partner_core::pronunciation::{
    PhonemeScore, PronunciationResult, WordScore,
};

fn main() {
    let mut config = SessionConfig::default();
    config.correction_policy = CorrectionPolicy::Gentle;

    let pronunciation = PronunciationResult {
        sentence_acceptance: 0.30,
        words: vec![WordScore {
            word: "think".to_string(),
            acceptance: 0.18,
            phonemes: vec![PhonemeScore {
                expected: "θ".to_string(),
                observed: Some("t".to_string()),
                acceptance: 0.18,
            }],
        }],
    };

    let mut manager = ConversationManager::new(
        config,
        Box::new(FakeAsr::new("I think that is a good idea")),
        Box::new(FakeTts::default()),
        Box::new(FakeLlm::new([
            "I agree with you. What made you think of that?",
        ])),
        Box::new(FakePronunciation::new(pronunciation)),
    );

    println!("{:?}", manager.start_session());
    // 1 second of non-silent audio stands in for the user speaking.
    let audio = vec![0.1_f32.sin(); 16_000];
    for event in manager.process_turn(&audio, &|| false) {
        println!("{event:?}");
    }
    println!("{:?}", manager.end_session());
    println!("state after demo: {:?}", manager.state());
}
