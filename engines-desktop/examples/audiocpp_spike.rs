//! Phase 2 spike: audio.cpp C-API adapter (Supertonic GGUF Vulkan +
//! Moonshine GGUF ASR) vs the CLI/Python benches.
//! Run: cargo run -p speaking-partner-engines-desktop --features audiocpp --example audiocpp_spike
//! (LD_LIBRARY_PATH must include spikes/audio-cpp/libpkg/libs and target/debug)

use speaking_partner_core::engines::{AsrEngine, TtsEngine};
use speaking_partner_engines_desktop::audiocpp_adapter::{AudioCppMoonshineAsr, AudioCppTts};
use std::path::Path;
use std::time::Instant;

fn main() {
    // --- TTS: Supertonic GGUF on Vulkan ---
    let t0 = Instant::now();
    let mut tts = AudioCppTts::load(
        Path::new("spikes/audio-cpp/models/supertonic-3-q8_0.gguf"),
        Some("supertonic"),
        "vulkan",
        0,
        4,
        vec![("language".to_string(), "en".to_string())],
        "default",
        44_100,
    )
    .expect("load Supertonic GGUF");
    println!("supertonic load: {:.2}s sr={}", t0.elapsed().as_secs_f64(), tts.sample_rate());
    for sentence in ["Hello.", "Hello. This is a short speaking test."] {
        let t0 = Instant::now();
        let samples = tts.synthesize(sentence, "").expect("synthesize");
        let dt = t0.elapsed().as_secs_f64();
        let dur = samples.len() as f64 / tts.sample_rate() as f64;
        println!("supertonic {sentence:?} synth {dt:.3}s audio {dur:.2}s RTF {:.3}", dt / dur);
    }

    // --- ASR: Moonshine Tiny GGUF on Vulkan (Bria reference clip) ---
    let t0 = Instant::now();
    let mut asr = AudioCppMoonshineAsr::load(
        Path::new("spikes/audio-cpp/models/moonshine-streaming-tiny-q8_0.gguf"),
        "vulkan",
        0,
        4,
    )
    .expect("load Moonshine GGUF");
    println!("moonshine load: {:.2}s", t0.elapsed().as_secs_f64());
    let wave = sherpa_onnx::Wave::read(
        "spikes/sherpa/sherpa-onnx-pocket-tts-int8-2026-01-26/test_wavs/bria.wav",
    )
    .expect("read bria wav");
    // The core ASR contract is 16 kHz mono; bria.wav is 24 kHz, so
    // linearly resample for this spike (the shipped platform layer
    // resamples at capture time).
    let src = wave.samples();
    let ratio = wave.sample_rate() as f64 / 16_000.0;
    let mut resampled = Vec::with_capacity((src.len() as f64 / ratio) as usize);
    let mut pos = 0.0f64;
    while (pos as usize) < src.len() {
        let i = pos as usize;
        let frac = (pos - i as f64) as f32;
        let next = src.get(i + 1).copied().unwrap_or(src[i]);
        resampled.push(src[i] * (1.0 - frac) + next * frac);
        pos += ratio;
    }
    let t0 = Instant::now();
    let text = asr.transcribe(&resampled).expect("transcribe");
    println!(
        "moonshine decode {:.3}s for {:.2}s audio: {}",
        t0.elapsed().as_secs_f64(),
        resampled.len() as f64 / 16_000.0,
        &text[..text.len().min(120)]
    );
}
