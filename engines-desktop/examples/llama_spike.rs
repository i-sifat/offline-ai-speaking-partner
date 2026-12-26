//! Phase 2.2 spike: llama-cpp-2 adapter v2 (chat template, sampling,
//! persistent context with KV-prefix reuse) — two-turn smoke test.
//! Run: cargo run -p speaking-partner-engines-desktop --features llama-cpu --example llama_spike

use speaking_partner_core::engines::{LlmEngine, Message};
use speaking_partner_engines_desktop::llama_adapter::LlamaCppEngine;
use std::path::Path;
use std::time::Instant;

fn main() {
    let model_path = Path::new("spikes/models/gemma-4-E2B-it-Q4_K_M.gguf");
    let t0 = Instant::now();
    let mut engine = LlamaCppEngine::load(model_path, 4096, 4, 96).expect("load Gemma E2B");
    println!("model load: {:.2} s", t0.elapsed().as_secs_f64());

    let mut messages = vec![
        Message::system("You are a friendly English conversation partner. Keep replies brief (2-3 sentences)."),
        Message::user("Hello, my name is Sifat and I live in Dhaka. Tell me about Dhaka in three sentences."),
    ];
    let t0 = Instant::now();
    let reply1 = engine
        .generate(&messages, &mut |_| {})
        .expect("generate turn 1");
    println!("TURN1 wall {:.2}s REPLY: {reply1}", t0.elapsed().as_secs_f64());

    messages.push(Message::assistant(reply1.clone()));
    messages.push(Message::user(
        "Thank you. What is my name, and which city do I live in?",
    ));
    let t0 = Instant::now();
    let reply2 = engine
        .generate(&messages, &mut |_| {})
        .expect("generate turn 2");
    println!("TURN2 wall {:.2}s REPLY: {reply2}", t0.elapsed().as_secs_f64());
}
