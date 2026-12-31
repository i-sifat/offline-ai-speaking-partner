//! `doctor`: CLI-driven smoke test for the whole app.
//!
//! Runs every stage headlessly (model files, ASR engines, LLM,
//! TTS, audio devices, one typed pipeline turn), prints per-stage
//! timings, and exits non-zero if anything failed. With `--json`
//! the results are machine-readable for automation. This is the
//! verification path that does not need a window, a microphone,
//! or a human clicking through the GUI.

use crate::engine_factory::{build_manager, find_profile, EngineOptions};
use speaking_partner_core::engines::{AsrEngine, LlmEngine, Message, TtsEngine};
use speaking_partner_core::models::{download_catalog, tts_profiles};
use std::path::PathBuf;
use std::time::Instant;

#[derive(Debug, serde::Serialize)]
struct Stage {
    name: String,
    status: String,
    ms: u64,
    detail: String,
}

impl Stage {
    fn pass(name: &str, started: Instant, detail: String) -> Self {
        Self {
            name: name.to_string(),
            status: "pass".to_string(),
            ms: started.elapsed().as_millis() as u64,
            detail,
        }
    }
    fn fail(name: &str, started: Instant, detail: String) -> Self {
        Self {
            name: name.to_string(),
            status: "fail".to_string(),
            ms: started.elapsed().as_millis() as u64,
            detail,
        }
    }
    fn skip(name: &str, detail: &str) -> Self {
        Self {
            name: name.to_string(),
            status: "skip".to_string(),
            ms: 0,
            detail: detail.to_string(),
        }
    }
}

fn normalize_words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .map(str::to_string)
        .collect()
}

fn wer(expected: &str, got: &str) -> f64 {
    let a = normalize_words(expected);
    let b = normalize_words(got);
    if a.is_empty() {
        return if b.is_empty() { 0.0 } else { 1.0 };
    }
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut cur = vec![i];
        for j in 1..=b.len() {
            cur.push(
                [
                    prev[j] + 1,
                    cur[j - 1] + 1,
                    prev[j - 1] + usize::from(a[i - 1] != b[j - 1]),
                ]
                .into_iter()
                .min()
                .unwrap_or(0),
            );
        }
        prev = cur;
    }
    prev[b.len()] as f64 / a.len() as f64
}

pub fn run(args: &[String]) -> i32 {
    let mut opts = EngineOptions::default();
    let mut wav_path: Option<PathBuf> = None;
    let mut expected: Option<String> = None;
    let mut json = false;
    let mut quick = false;
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        let next = |i: &mut usize| -> String {
            *i += 1;
            args.get(*i).cloned().unwrap_or_default()
        };
        match a.as_str() {
            "--models-root" => opts.models_root = PathBuf::from(next(&mut i)),
            "--wav" => wav_path = Some(PathBuf::from(next(&mut i))),
            "--expected" => expected = Some(next(&mut i)),
            "--json" => json = true,
            "--quick" => quick = true,
            "--backend" => {
                let v = next(&mut i);
                opts.asr_backend = v.clone();
                opts.tts_backend = v;
            }
            "--llm-backend" => opts.llm_backend = next(&mut i),
            "--tts" => opts.tts_profile_id = next(&mut i),
            "--voice" => opts.tts_voice = Some(next(&mut i)),
            "--threads" => {
                if let Ok(v) = next(&mut i).parse::<i32>() {
                    opts.llm_threads = v;
                    opts.threads = v;
                }
            }
            other => eprintln!("doctor: ignoring unknown argument {other}"),
        }
        i += 1;
    }

    let wall = Instant::now();
    let mut stages: Vec<Stage> = Vec::new();

    // --- model files on disk (existence + size; SHA-256 stays
    // the job of `models verify`) ---
    for set in ["minimal", "tinyasr"] {
        let t = Instant::now();
        let entries: Vec<_> = download_catalog()
            .into_iter()
            .filter(|c| c.set == set)
            .collect();
        let mut missing = Vec::new();
        for c in &entries {
            let flat = opts.models_root.join(&c.entry.file);
            let nested = opts.models_root.join("models").join(&c.entry.file);
            let found = [flat, nested]
                .iter()
                .find(|p| p.exists())
                .and_then(|p| std::fs::metadata(p).ok());
            match found {
                Some(md) if md.len() == c.entry.bytes => {}
                _ => missing.push(c.entry.file.clone()),
            }
        }
        if entries.is_empty() {
            stages.push(Stage::skip(&format!("models-{set}"), "no catalog entries"));
        } else if missing.is_empty() {
            stages.push(Stage::pass(
                &format!("models-{set}"),
                t,
                format!("{} files present", entries.len()),
            ));
        } else {
            stages.push(Stage::fail(
                &format!("models-{set}"),
                t,
                format!(
                    "missing/wrong size: {} (run `models download {set}`)",
                    missing.join(", ")
                ),
            ));
        }
    }

    // --- ASR engines ---
    let mut asr_moon: Option<Box<dyn AsrEngine>> = None;
    let mut asr_tiny: Option<Box<dyn AsrEngine>> = None;

    #[cfg(feature = "audiocpp")]
    {
        let t = Instant::now();
        match crate::engine_factory::build_audiocpp_asr(&opts) {
            Ok(e) => {
                stages.push(Stage::pass("asr-moonshine-load", t, "loaded".to_string()));
                asr_moon = Some(e);
            }
            Err(e) => stages.push(Stage::fail("asr-moonshine-load", t, e)),
        }
    }
    #[cfg(not(feature = "audiocpp"))]
    stages.push(Stage::skip("asr-moonshine-load", "audiocpp feature off"));

    #[cfg(feature = "tinyasr")]
    {
        let t = Instant::now();
        match crate::engine_factory::build_tinyasr_asr(&opts) {
            Ok(e) => {
                stages.push(Stage::pass("asr-tinyasr-load", t, "loaded".to_string()));
                asr_tiny = Some(e);
            }
            Err(e) => stages.push(Stage::fail("asr-tinyasr-load", t, e)),
        }
    }
    #[cfg(not(feature = "tinyasr"))]
    stages.push(Stage::skip("asr-tinyasr-load", "tinyasr feature off"));

    // --- ASR transcribe on a wav, if given ---
    if let Some(wav_path) = &wav_path {
        match crate::wav::read_wav(wav_path) {
            Ok(wav) => {
                let pcm = crate::wav::resample(&wav.samples, wav.sample_rate, 16_000);
                let audio_secs = pcm.len() as f64 / 16_000.0;
                let mut engines: Vec<(&str, &mut dyn AsrEngine)> = Vec::new();
                if let Some(e) = asr_moon.as_mut() {
                    engines.push(("moonshine", &mut **e));
                }
                if let Some(e) = asr_tiny.as_mut() {
                    engines.push(("tinyasr", &mut **e));
                }
                if engines.is_empty() {
                    stages.push(Stage::skip("asr-transcribe", "no ASR engine loaded"));
                }
                for (label, engine) in engines {
                    let name = format!("asr-{label}-transcribe");
                    let t = Instant::now();
                    match engine.transcribe(&pcm) {
                        Ok(text) => {
                            let mut detail = format!(
                                "{:.2}s audio in {:.2}s ({:.0}x) | {}",
                                audio_secs,
                                t.elapsed().as_secs_f64(),
                                audio_secs / t.elapsed().as_secs_f64().max(1e-9),
                                text.chars().take(110).collect::<String>()
                            );
                            if let Some(exp) = &expected {
                                detail.push_str(&format!(" | WER {:.1}%", wer(exp, &text) * 100.0));
                            }
                            stages.push(Stage::pass(&name, t, detail));
                        }
                        Err(e) => stages.push(Stage::fail(&name, t, e.message)),
                    }
                }
            }
            Err(e) => stages.push(Stage::fail("asr-transcribe", Instant::now(), e)),
        }
    } else {
        stages.push(Stage::skip(
            "asr-transcribe",
            "pass --wav <file> [--expected <text>] to measure",
        ));
    }

    // --- LLM load + generate ---
    #[cfg(feature = "llama-cpu")]
    {
        let t = Instant::now();
        match crate::engine_factory::build_llm(&opts) {
            Ok(mut llm) => {
                let mut tokens = 0usize;
                let messages = vec![Message::user(
                    "Say hello in exactly five words.",
                )];
                let gen = Instant::now();
                match llm.generate(&messages, &mut |_| tokens += 1) {
                    Ok(reply) => {
                        let secs = gen.elapsed().as_secs_f64();
                        stages.push(Stage::pass(
                            "llm-generate",
                            t,
                            format!(
                                "{tokens} tokens in {secs:.2}s ({:.1} tok/s) | {}",
                                tokens as f64 / secs.max(1e-9),
                                reply.chars().take(80).collect::<String>()
                            ),
                        ));
                    }
                    Err(e) => stages.push(Stage::fail("llm-generate", t, e.message)),
                }
            }
            Err(e) => stages.push(Stage::fail("llm-generate", t, e)),
        }
    }
    #[cfg(not(feature = "llama-cpu"))]
    stages.push(Stage::skip("llm-generate", "llama-cpu feature off"));

    // --- TTS: every profile load + synthesize (or just the
    // selected one with --quick) ---
    #[cfg(feature = "audiocpp")]
    {
        for profile in tts_profiles() {
            let name = format!("tts-{}", profile.id);
            if quick && profile.id != opts.tts_profile_id {
                continue;
            }
            let t = Instant::now();
            let on_disk = opts.models_root.join(&profile.model_file).exists()
                || opts.models_root.join("models").join(&profile.model_file).exists();
            if !on_disk {
                stages.push(Stage::skip(&name, "model not downloaded"));
                continue;
            }
            let mut popts = opts.clone();
            popts.tts_voice = Some(profile.default_voice.clone());
            match crate::engine_factory::build_audiocpp_tts(&popts, &profile) {
                Ok(mut tts) => {
                    let gen = Instant::now();
                    match tts.synthesize(
                        "Hello! This is a doctor smoke test.",
                        &profile.default_voice,
                    ) {
                        Ok(samples) => {
                            let secs = gen.elapsed().as_secs_f64();
                            let audio =
                                samples.len() as f64 / profile.sample_rate as f64;
                            stages.push(Stage::pass(
                                &name,
                                t,
                                format!(
                                    "{:.2}s audio in {:.2}s (RTF {:.3})",
                                    audio,
                                    secs,
                                    secs / audio.max(1e-9)
                                ),
                            ));
                        }
                        Err(e) => stages.push(Stage::fail(&name, t, e.message)),
                    }
                }
                Err(e) => stages.push(Stage::fail(&name, t, e)),
            }
        }
    }
    #[cfg(not(feature = "audiocpp"))]
    stages.push(Stage::skip("tts-synthesize", "audiocpp feature off"));

    // --- audio devices ---
    #[cfg(feature = "mic")]
    {
        let t = Instant::now();
        let ins = crate::audio::input_device_names();
        let outs = crate::audio::output_device_names();
        let detail = format!(
            "{} input(s), {} output(s){}",
            ins.len(),
            outs.len(),
            ins.first().map(|n| format!(" | first in: {n}")).unwrap_or_default()
        );
        if ins.is_empty() && outs.is_empty() {
            stages.push(Stage::fail("audio-devices", t, "no devices enumerated".to_string()));
        } else {
            stages.push(Stage::pass("audio-devices", t, detail));
        }
    }
    #[cfg(not(feature = "mic"))]
    stages.push(Stage::skip("audio-devices", "mic feature off"));

    // --- virtual microphone: feed a wav through the real
    // capture processor + VAD segmentation (no hardware) ---
    #[cfg(feature = "mic")]
    {
        if let Some(wav_path) = &wav_path {
            let t = Instant::now();
            match crate::wav::read_wav(wav_path) {
                Ok(wav) => {
                    let mut cap = crate::audio::MicCapture::start_test_source(
                        wav.samples.clone(),
                        wav.sample_rate,
                        std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
                        std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
                        None,
                    );
                    let seg = cap.next_turn(30);
                    let rms_v = if seg.is_empty() {
                        0.0
                    } else {
                        (seg.iter().map(|v| v * v).sum::<f32>() / seg.len() as f32).sqrt()
                    };
                    let secs = seg.len() as f64 / 16_000.0;
                    if seg.len() >= 4800 && rms_v > 0.005 {
                        stages.push(Stage::pass(
                            "mic-loop",
                            t,
                            format!(
                                "segmented {:.2}s of speech from {:.2}s wav (rms {:.3})",
                                secs,
                                wav.samples.len() as f64 / wav.sample_rate.max(1) as f64,
                                rms_v
                            ),
                        ));
                    } else {
                        stages.push(Stage::fail(
                            "mic-loop",
                            t,
                            format!(
                                "no speech segment (got {:.2}s, rms {:.4})",
                                secs, rms_v
                            ),
                        ));
                    }
                }
                Err(e) => stages.push(Stage::fail("mic-loop", t, e)),
            }
        } else {
            stages.push(Stage::skip(
                "mic-loop",
                "pass --wav <file> to run the virtual mic test",
            ));
        }
    }
    #[cfg(not(feature = "mic"))]
    stages.push(Stage::skip("mic-loop", "mic feature off"));

    // --- full typed pipeline (no audio hardware involved) ---
    {
        let t = Instant::now();
        match build_manager(&opts, None) {
            Ok((mut mgr, _cap, _sr, _profile, _voice)) => {
                let _ = mgr.start_session();
                let events = mgr.process_text_turn("Hello, say hi in five words.", &|| false);
                let has_error = events.iter().any(|e| {
                    matches!(e, speaking_partner_core::events::SessionEvent::Error { .. })
                });
                let spoken = events
                    .iter()
                    .filter(|e| {
                        matches!(
                            e,
                            speaking_partner_core::events::SessionEvent::SentenceSpoken { .. }
                        )
                    })
                    .count();
                if has_error {
                    stages.push(Stage::fail(
                        "pipeline-text-turn",
                        t,
                        "turn produced an error event".to_string(),
                    ));
                } else {
                    stages.push(Stage::pass(
                        "pipeline-text-turn",
                        t,
                        format!("{spoken} sentence(s) spoken, {} events", events.len()),
                    ));
                }
            }
            Err(e) => stages.push(Stage::fail("pipeline-text-turn", t, e)),
        }
    }

    let failed = stages.iter().filter(|s| s.status == "fail").count();
    let passed = stages.iter().filter(|s| s.status == "pass").count();
    let skipped = stages.iter().filter(|s| s.status == "skip").count();

    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&stages).unwrap_or_else(|_| "[]".to_string())
        );
    } else {
        for st in &stages {
            println!(
                "[{}] {:24} {:>6}ms  {}",
                st.status.to_uppercase(),
                st.name,
                st.ms,
                st.detail
            );
        }
        println!(
            "doctor: {passed} pass, {failed} fail, {skipped} skip in {:.1}s",
            wall.elapsed().as_secs_f64()
        );
    }
    if failed > 0 {
        1
    } else {
        0
    }
}

