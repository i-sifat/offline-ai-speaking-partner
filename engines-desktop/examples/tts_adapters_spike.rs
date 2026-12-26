//! Phase 2 spike: Supertonic + Pocket Rust adapters vs Python bench.
//! Run from repo root:
//!   cargo run -p speaking-partner-engines-desktop --example tts_adapters_spike
//! (with LD_LIBRARY_PATH including target/debug for shared sherpa libs)

use speaking_partner_core::engines::TtsEngine;
use speaking_partner_engines_desktop::{PocketTts, SupertonicTts};
use std::path::Path;
use std::time::Instant;

fn bench(label: &str, tts: &mut dyn TtsEngine) {
    for sentence in ["Hello.", "Hello. This is a short speaking test."] {
        let t0 = Instant::now();
        let samples = tts.synthesize(sentence, "").expect("synthesize");
        let dt = t0.elapsed().as_secs_f64();
        let dur = samples.len() as f64 / tts.sample_rate() as f64;
        println!("{label} {sentence:?} synth {dt:.3}s audio {dur:.2}s RTF {:.3}", dt / dur);
    }
}

fn main() {
    let sup_dir = Path::new("spikes/sherpa/sherpa-onnx-supertonic-3-tts-int8-2026-05-11");
    let t0 = Instant::now();
    let mut sup = SupertonicTts::new(sup_dir, 4, 6, "en").expect("create Supertonic");
    println!("supertonic load {:.2}s sr={}", t0.elapsed().as_secs_f64(), sup.sample_rate());
    bench("supertonic", &mut sup);

    let pocket_dir = Path::new("spikes/sherpa/sherpa-onnx-pocket-tts-int8-2026-01-26");
    let wave = sherpa_onnx::Wave::read(
        pocket_dir.join("test_wavs/bria.wav").to_string_lossy().as_ref(),
    )
    .expect("read pocket reference wav");
    let t0 = Instant::now();
    let mut pocket = PocketTts::new(
        pocket_dir,
        4,
        wave.samples().to_vec(),
        wave.sample_rate(),
    )
    .expect("create Pocket");
    println!("pocket load {:.2}s sr={}", t0.elapsed().as_secs_f64(), pocket.sample_rate());
    bench("pocket", &mut pocket);
}
