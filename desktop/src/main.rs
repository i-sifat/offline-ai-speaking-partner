//! Desktop CLI for the offline AI speaking partner (Phase 2).
//!
//! Subcommands:
//!   voices                          list TTS profiles + voices (RTF order)
//!   file <wav> [options]            one spoken turn: wav -> ASR -> LLM -> TTS -> reply wav
//!
//! The interactive microphone loop arrives with the ALSA capture
//! layer (next increment); file mode exercises the identical engine
//! pipeline headlessly and is the verification path for CI/hosts
//! without a microphone.

mod audio;
mod doctor;
mod engine_factory;
mod models_download;
#[cfg(feature = "gui")]
mod gui;
#[cfg(feature = "gui")]
mod theme;
mod wav;

use engine_factory::{build_manager, EngineOptions};
use speaking_partner_core::events::SessionEvent;
use speaking_partner_core::models::tts_profiles;
use std::path::PathBuf;
use std::time::Instant;

fn print_usage() {
    println!("speaking-partner-desktop — offline AI speaking partner (desktop)");
    println!();
    println!("Usage:");
    println!("  voices");
    println!("  doctor [--wav <file>] [--expected <text>] [--json] [engine options]  headless smoke test, timed stages");
    println!("  file <input.wav> [--tts <profile-id>] [--voice <voice-id>]");
    println!("  loop [--source mic|file:<wav>] [--max-turns N] [engine options as file]");
    println!("       [--backend vulkan|cpu] [--llm-backend vulkan|cpu]");
    println!("       [--out <reply.wav>] [--models-root <dir>] [--threads N]");
    println!();
    println!("  models list [--models-root <dir>]   show download sets + presence");
    println!("  models download <set>... [--models-root <dir>]  (default set: minimal)");
    println!("  models verify [--models-root <dir>] check pinned minimal set");
    println!();
    println!("Defaults: TTS supertonic_gguf, backends vulkan, models-root = shipped layout (see engine_factory)");
    println!("Build features: audiocpp (GGUF ASR/TTS), llama-cpu (LLM), gpu (+Vulkan LLM).");
}

fn cmd_voices() {
    println!(
        "{:<28} {:<16} {:>8} {:>8}  {:<14} voices: {}",
        "profile", "engine", "rtf-vk", "rtf-cpu", "default", "available (sample)"
    );
    for p in tts_profiles() {
        let vk = p
            .rtf_vulkan
            .map(|v| format!("{v:.3}"))
            .unwrap_or_else(|| "-".to_string());
        let cpu = p
            .rtf_cpu
            .map(|v| format!("{v:.2}"))
            .unwrap_or_else(|| "-".to_string());
        let sample: Vec<String> = p
            .voices
            .iter()
            .take(4)
            .map(|v| v.id.clone())
            .collect::<Vec<_>>();
        let more = if p.voices.len() > 4 {
            format!(" +{} more", p.voices.len() - 4)
        } else {
            String::new()
        };
        let score = p
            .user_score
            .map(|s| format!(" user={s:.1}"))
            .unwrap_or_default();
        println!(
            "{:<28} {:<16} {:>8} {:>8}  {:<14} {}{} ({} voices){}",
            p.id,
            p.engine,
            vk,
            cpu,
            p.default_voice,
            sample.join(", "),
            more,
            p.voices.len(),
            score
        );
    }
}

fn parse_opts(args: &[String]) -> Result<(EngineOptions, Option<PathBuf>, PathBuf), String> {
    let mut opts = EngineOptions::default();
    let mut input: Option<PathBuf> = None;
    let mut out: Option<PathBuf> = None;
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        let next = |i: &mut usize| -> Result<String, String> {
            *i += 1;
            args.get(*i).cloned().ok_or_else(|| format!("missing value after {a}"))
        };
        match a.as_str() {
            "--tts" => opts.tts_profile_id = next(&mut i)?,
            "--voice" => opts.tts_voice = Some(next(&mut i)?),
            "--backend" => {
                let v = next(&mut i)?;
                opts.asr_backend = v.clone();
                opts.tts_backend = v;
            }
            "--llm-backend" => opts.llm_backend = next(&mut i)?,
            "--models-root" => opts.models_root = PathBuf::from(next(&mut i)?),
            "--out" => out = Some(PathBuf::from(next(&mut i)?)),
            "--threads" => {
                let v: i32 = next(&mut i)?.parse().map_err(|_| "bad --threads".to_string())?;
                opts.llm_threads = v;
                opts.threads = v;
            }
            other if !other.starts_with("--") && input.is_none() => {
                input = Some(PathBuf::from(other));
            }
            other => return Err(format!("unknown argument: {other}")),
        }
        i += 1;
    }
    let input = input.ok_or_else(|| "file mode needs an input wav path".to_string())?;
    let out = out.unwrap_or_else(|| {
        let stem = input
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "input".to_string());
        input.with_file_name(format!("{stem}_reply.wav"))
    });
    Ok((opts, Some(input), out))
}

fn cmd_file(args: &[String]) -> i32 {
    let (opts, input, out_path) = match parse_opts(args) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("error: {e}");
            print_usage();
            return 2;
        }
    };
    let input = input.expect("parse_opts guarantees input");

    let wall0 = Instant::now();
    let wav = match wav::read_wav(&input) {
        Ok(w) => w,
        Err(e) => {
            eprintln!("error: {e}");
            return 1;
        }
    };
    let audio16k = wav::resample(&wav.samples, wav.sample_rate, 16_000);
    println!(
        "input: {} ({:.1}s @ {} Hz, {} ch) -> 16 kHz mono",
        input.display(),
        wav.samples.len() as f64 / wav.sample_rate.max(1) as f64,
        wav.sample_rate,
        wav.channels
    );

    let (mut manager, captured, captured_sr, profile, voice) = match build_manager(&opts, None) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("error: {e}");
            return 1;
        }
    };
    println!(
        "engines ready in {:.2}s (tts={} voice={} asr={} llm={})",
        wall0.elapsed().as_secs_f64(),
        profile.id,
        voice,
        opts.asr_backend,
        opts.llm_backend
    );

    let started = manager.start_session();
    let _ = started;
    let t0 = Instant::now();
    let events = manager.process_turn(&audio16k, &|| false);
    let turn_s = t0.elapsed().as_secs_f64();

    let mut reply = String::new();
    for event in &events {
        match event {
            SessionEvent::FinalTranscript { text } => println!("USER: {text}"),
            SessionEvent::ReplyDelta { text_so_far } => reply = text_so_far.clone(),
            SessionEvent::SentenceSpoken { text } => println!("SPEAK: {text}"),
            SessionEvent::CorrectionSuggested { correction } => {
                println!(
                    "CORRECTION: {} /{}/ heard as /{}/ (acceptance {:.2})",
                    correction.word,
                    correction.expected_phone,
                    correction.observed_phone.as_deref().unwrap_or("-"),
                    correction.acceptance
                );
            }
            SessionEvent::Notice { message } => println!("NOTE: {message}"),
            SessionEvent::Error { code, message } => println!("ERROR[{code}]: {message}"),
            SessionEvent::TurnScored { .. } => {}
            _ => {}
        }
    }
    println!("REPLY: {reply}");

    let samples = captured.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let sr = *captured_sr.lock().unwrap_or_else(|e| e.into_inner());
    if samples.is_empty() || sr == 0 {
        eprintln!("error: no TTS audio captured (turn failed upstream?)");
        return 1;
    }
    if let Err(e) = wav::write_wav_pcm16(&out_path, &samples, sr) {
        eprintln!("error: {e}");
        return 1;
    }
    println!(
        "wrote {} ({:.1}s @ {} Hz) | turn wall {:.2}s | total {:.2}s",
        out_path.display(),
        samples.len() as f64 / sr as f64,
        sr,
        turn_s,
        wall0.elapsed().as_secs_f64()
    );
    0
}

fn print_events(events: &[SessionEvent]) -> (String, bool) {
    let mut reply = String::new();
    let mut had_error = false;
    for event in events {
        match event {
            SessionEvent::FinalTranscript { text } => println!("USER: {text}"),
            SessionEvent::ReplyDelta { text_so_far } => reply = text_so_far.clone(),
            SessionEvent::SentenceSpoken { text } => println!("SPEAK: {text}"),
            SessionEvent::Interrupted { spoken_sentences } => {
                println!("(interrupted after {spoken_sentences} sentence(s))")
            }
            SessionEvent::CorrectionSuggested { correction } => {
                println!(
                    "CORRECTION: {} /{}/ heard as /{}/ (acceptance {:.2})",
                    correction.word,
                    correction.expected_phone,
                    correction.observed_phone.as_deref().unwrap_or("-"),
                    correction.acceptance
                );
            }
            SessionEvent::Notice { message } => println!("NOTE: {message}"),
            SessionEvent::Error { code, message } => {
                println!("ERROR[{code}]: {message}");
                had_error = code == "empty_turn";
            }
            SessionEvent::TurnScored { .. } => {}
            _ => {}
        }
    }
    (reply, had_error)
}

#[cfg(feature = "mic")]
enum TurnSource {
    File(std::vec::IntoIter<Vec<f32>>),
    Mic(crate::audio::MicCapture),
}

#[cfg(not(feature = "mic"))]
enum TurnSource {
    File(std::vec::IntoIter<Vec<f32>>),
}

fn cmd_loop(args: &[String]) -> i32 {
    let mut opts = EngineOptions::default();
    let mut source_arg = "mic".to_string();
    let mut max_turns: usize = 0;
    let mut out_path: Option<PathBuf> = None;
    let mut i = 0usize;
    while i < args.len() {
        let a = args[i].clone();
        let next = |i: &mut usize| -> Result<String, String> {
            *i += 1;
            args.get(*i).cloned().ok_or_else(|| format!("missing value after {a}"))
        };
        match a.as_str() {
            "--source" => source_arg = next(&mut i).unwrap_or_default(),
            "--max-turns" => {
                max_turns = next(&mut i)
                    .ok()
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(0);
            }
            "--tts" => opts.tts_profile_id = next(&mut i).unwrap_or_default(),
            "--voice" => opts.tts_voice = next(&mut i).ok(),
            "--backend" => {
                let v = next(&mut i).unwrap_or_default();
                opts.asr_backend = v.clone();
                opts.tts_backend = v;
            }
            "--llm-backend" => opts.llm_backend = next(&mut i).unwrap_or_default(),
            "--models-root" => {
                if let Ok(v) = next(&mut i) {
                    opts.models_root = PathBuf::from(v);
                }
            }
            "--out" => out_path = next(&mut i).ok().map(PathBuf::from),
            "--threads" => {
                if let Ok(v) = next(&mut i).and_then(|s| s.parse::<i32>().map_err(|_| "bad threads".to_string())) {
                    opts.llm_threads = v;
                    opts.threads = v;
                }
            }
            other => {
                eprintln!("error: unknown argument: {other}");
                return 2;
            }
        }
        i += 1;
    }

    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    let interrupt = Arc::new(AtomicBool::new(false));
    let playing = Arc::new(AtomicBool::new(false));

    // Build the turn source first (mic capture needs the shared flags).
    let mut source: TurnSource = if let Some(path) = source_arg.strip_prefix("file:") {
        let wav = match wav::read_wav(std::path::Path::new(path)) {
            Ok(w) => w,
            Err(e) => {
                eprintln!("error: {e}");
                return 1;
            }
        };
        let audio16k = wav::resample(&wav.samples, wav.sample_rate, 16_000);
        let segments = audio::vad_segments(&audio16k, 16_000);
        println!("file source: {} segment(s) from {}", segments.len(), path);
        TurnSource::File(segments.into_iter())
    } else if source_arg == "mic" {
        #[cfg(feature = "mic")]
        {
            match crate::audio::MicCapture::start(playing.clone(), interrupt.clone(), None) {
                Ok(cap) => {
                    println!("mic source: listening (speak, pause ~1s to end turn; Ctrl-C to quit)");
                    TurnSource::Mic(cap)
                }
                Err(e) => {
                    eprintln!("error: mic: {e}");
                    return 1;
                }
            }
        }
        #[cfg(not(feature = "mic"))]
        {
            eprintln!("error: mic source needs --features mic (cpal/ALSA build)");
            return 2;
        }
    } else {
        eprintln!("error: --source must be 'mic' or 'file:<wav>'");
        return 2;
    };

    let playing_opt = {
        #[cfg(feature = "mic")]
        {
            // Capture reply audio only when --out asks for it;
            // otherwise playback must not buffer the whole session.
            Some((interrupt.clone(), playing.clone(), out_path.is_some()))
        }
        #[cfg(not(feature = "mic"))]
        {
            let _ = &playing;
            None
        }
    };

    let (mut manager, captured, captured_sr, profile, voice) =
        match build_manager(&opts, playing_opt) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("error: {e}");
                return 1;
            }
        };
    println!(
        "ready (tts={} voice={} asr={} llm={})",
        profile.id, voice, opts.asr_backend, opts.llm_backend
    );
    let _ = manager.start_session();

    let mut turn_no = 0usize;
    let mut empty_streak = 0usize;
    loop {
        if max_turns > 0 && turn_no >= max_turns {
            break;
        }
        let segment: Vec<f32> = match &mut source {
            TurnSource::File(it) => match it.next() {
                Some(s) => s,
                None => break,
            },
            #[cfg(feature = "mic")]
            TurnSource::Mic(cap) => cap.next_turn(30),
        };
        if segment.is_empty() {
            empty_streak += 1;
            println!("(no speech detected)");
            if empty_streak >= 3 {
                println!("stopping after 3 empty turns");
                break;
            }
            continue;
        }
        empty_streak = 0;
        turn_no += 1;
        interrupt.store(false, Ordering::SeqCst);
        let t0 = Instant::now();
        let interrupt_ref = interrupt.clone();
        let events = manager.process_turn(&segment, &move || {
            interrupt_ref.load(Ordering::SeqCst)
        });
        let (reply, had_empty_error) = print_events(&events);
        if !reply.is_empty() {
            println!("REPLY: {reply}");
        }
        println!("turn {turn_no} wall {:.2}s", t0.elapsed().as_secs_f64());
        if had_empty_error {
            empty_streak += 1;
            if empty_streak >= 3 {
                break;
            }
        }
    }

    if let Some(out) = out_path {
        let samples = captured.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let sr = *captured_sr.lock().unwrap_or_else(|e| e.into_inner());
        if !samples.is_empty() && sr > 0 {
            match wav::write_wav_pcm16(&out, &samples, sr) {
                Ok(()) => println!("wrote reply audio: {} ({:.1}s @ {sr} Hz)", out.display(), samples.len() as f64 / sr as f64),
                Err(e) => eprintln!("error: {e}"),
            }
        }
    }
    let _ = manager.end_session();
    0
}

fn parse_models_root(args: &[String]) -> PathBuf {
    args.iter()
        .position(|a| a == "--models-root")
        .and_then(|i| args.get(i + 1))
        .map(PathBuf::from)
        .unwrap_or_else(engine_factory::default_models_root)
}

fn cmd_models(args: &[String]) -> i32 {
    use speaking_partner_core::models::{download_catalog, download_sets};
    let root = parse_models_root(args);
    let action = args.first().map(|s| s.as_str()).unwrap_or("list");
    match action {
        "list" => {
            println!("models root: {}", root.display());
            for set in download_sets() {
                let items: Vec<_> = download_catalog()
                    .into_iter()
                    .filter(|c| c.set == *set)
                    .collect();
                let total: u64 = items.iter().map(|c| c.entry.bytes).sum();
                println!("\n[{set}] {:.1} MiB", total as f64 / 1_048_576.0);
                for item in &items {
                    let e = &item.entry;
                    let state = if models_download::is_present(&root, e) {
                        "present"
                    } else {
                        "missing"
                    };
                    println!(
                        "  {state:7} {} ({:.1} MiB) [{}]",
                        e.file,
                        e.bytes as f64 / 1_048_576.0,
                        e.license
                    );
                }
            }
            0
        }
        "download" => {
            let mut sets: Vec<String> = args[1..]
                .iter()
                .filter(|a| !a.starts_with("--"))
                .filter(|a| a.as_str() != parse_models_root_value(args))
                .cloned()
                .collect();
            // --models-root takes a value; drop it from the set list.
            if let Some(i) = args.iter().position(|a| a == "--models-root") {
                sets.retain(|x| Some(x) != args.get(i + 1));
            }
            if sets.is_empty() {
                sets.push("minimal".to_string());
            }
            for set in &sets {
                if let Err(e) = models_download::download_set(&root, set, &mut |line| {
                    println!("{line}");
                }) {
                    eprintln!("error: {e}");
                    return 1;
                }
            }
            0
        }
        "verify" => {
            use speaking_partner_core::models::validate_entry;
            let mut ok = true;
            for item in models_download::entries_for_set("minimal") {
                let e = &item.entry;
                // Flat shipped layout first, then dev nested layouts.
                let mut found = false;
                for cand_root in [
                    root.clone(),
                    root.join("audio-cpp/models"),
                    root.join("models"),
                ] {
                    let mut probe = e.clone();
                    if let Some(name) = std::path::Path::new(&e.file)
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                    {
                        probe.file = name;
                    }
                    if validate_entry(&cand_root, &probe).is_ok() {
                        found = true;
                        break;
                    }
                }
                println!("{}: {}", e.file, if found { "OK" } else { "MISSING/INVALID" });
                ok &= found;
            }
            if ok { 0 } else { 1 }
        }
        other => {
            eprintln!("error: unknown models action '{other}' (list|download|verify)");
            2
        }
    }
}

fn parse_models_root_value(args: &[String]) -> String {
    args.iter()
        .position(|a| a == "--models-root")
        .and_then(|i| args.get(i + 1))
        .cloned()
        .unwrap_or_default()
}

/// One AI Speaking Partner window at a time: a lock file
/// holding the GUI pid. A second launch either takes over a
/// stale lock (dead pid) or exits with a message.
struct SingleInstance {
    path: PathBuf,
}

impl Drop for SingleInstance {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

fn pid_alive(pid: u32) -> bool {
    #[cfg(unix)]
    {
        std::process::Command::new("kill")
            .args(["-0", &pid.to_string()])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .map(|st| st.success())
            .unwrap_or(false)
    }
    #[cfg(windows)]
    {
        std::process::Command::new("tasklist")
            .args(["/FI", &format!("PID eq {pid}"), "/NH"])
            .output()
            .map(|o| {
                String::from_utf8_lossy(&o.stdout).contains(&pid.to_string())
            })
            .unwrap_or(false)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = pid;
        false
    }
}

fn acquire_single_instance() -> Option<SingleInstance> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from(".config"));
    let dir = base.join("speaking-partner");
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("app.lock");
    for _attempt in 0..2 {
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut f) => {
                use std::io::Write;
                let _ = writeln!(f, "{}", std::process::id());
                return Some(SingleInstance { path });
            }
            Err(_) => {
                let alive = std::fs::read_to_string(&path)
                    .ok()
                    .and_then(|t| t.trim().parse::<u32>().ok())
                    .map(pid_alive)
                    .unwrap_or(false);
                if alive {
                    return None;
                }
                let _ = std::fs::remove_file(&path);
            }
        }
    }
    None
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = match args.first().map(|s| s.as_str()) {
        Some("doctor") => doctor::run(&args[1..]),
        Some("voices") => {
            cmd_voices();
            0
        }
        Some("file") => cmd_file(&args[1..]),
        Some("loop") => cmd_loop(&args[1..]),
        Some("models") => cmd_models(&args[1..]),
        Some("gui") => {
            #[cfg(feature = "gui")]
            {
                let Some(_instance_guard) = acquire_single_instance() else {
                    eprintln!("AI Speaking Partner is already running.");
                    std::process::exit(0);
                };
                let models_root = args
                    .iter()
                    .position(|a| a == "--models-root")
                    .and_then(|i| args.get(i + 1))
                    .map(PathBuf::from)
                    .unwrap_or_else(engine_factory::default_models_root);
                match gui::run(models_root) {
                    Ok(()) => 0,
                    Err(e) => {
                        eprintln!("error: {e}");
                        1
                    }
                }
            }
            #[cfg(not(feature = "gui"))]
            {
                eprintln!("gui unavailable: rebuild with --features gui");
                2
            }
        }
        _ => {
            print_usage();
            2
        }
    };
    std::process::exit(code);
}
