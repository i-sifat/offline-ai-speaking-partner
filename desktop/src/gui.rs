//! Minimal iced GUI for the speaking partner.
//!
//! Design (Apple HIG-inspired, deliberately low cognitive load):
//! - One window, one primary action: the big Talk button.
//! - The conversation transcript is the content; chrome recedes
//!   (status is a single small line, settings are folded away).
//! - Model/voice/backend selection lives behind one "Voices" toggle
//!   (progressive disclosure) and applies without restarting.
//!
//! Threading: the conversation manager (engines included) lives on a
//! dedicated worker thread. The UI thread only renders state and
//! drains events on a 200 ms poll subscription. Mic capture runs on
//! its own thread and forwards finished speech segments to the
//! worker; barge-in during playback is handled by the shared
//! interrupt flag (see `audio::MicCapture`).

use crate::engine_factory::{build_manager, EngineOptions};
use crate::audio::MicCapture;
use iced::widget::canvas::{Canvas, Frame, Geometry, Path, Program};
use iced::widget::{button, checkbox, column, container, pick_list, row, scrollable, slider, text, Space};
use iced::{mouse, Color, Rectangle, Renderer, Theme};
use iced::{Element, Length, Subscription, Task};
use speaking_partner_core::config::{AccentProfile, ConversationMode};
use speaking_partner_core::conversation::ConversationManager;
use speaking_partner_core::events::SessionEvent;
use speaking_partner_core::models::{tts_profiles, TtsProfile};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{mpsc, Arc};

#[derive(Debug, Clone, PartialEq)]
enum Status {
    Idle,
    Loading,
    Listening,
    Error(String),
}

#[derive(Debug, Clone, PartialEq)]
enum Line {
    User(String, String),
    Partner(String, String),
    Correction(String),
    Note(String),
}

fn now_label() -> String {
    chrono::Local::now().format("%I:%M %p").to_string()
}

const MODE_LABELS: [&str; 3] = [
    "Free Conversation",
    "Language Practice",
    "Interview Practice",
];

fn mode_from_idx(idx: usize) -> ConversationMode {
    match idx {
        1 => ConversationMode::LanguagePractice,
        2 => ConversationMode::Interview,
        _ => ConversationMode::Free,
    }
}

fn downloads_dir() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Downloads")
}

/// Saved conversation exports (newest first by filename).
fn scan_history() -> Vec<String> {
    let dir = downloads_dir();
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .filter_map(|e| e.file_name().into_string().ok())
                .filter(|n| n.starts_with("speaking-partner-transcript"))
                .collect()
        })
        .unwrap_or_default();
    names.sort_by(|a, b| b.cmp(a));
    names
}

fn device_labels(default_label: &str, names: &[String]) -> Vec<String> {
    let mut labels = vec![default_label.to_string()];
    for n in names {
        if !labels.contains(n) {
            labels.push(n.clone());
        }
    }
    labels
}

enum WorkerCmd {
    Build(
        EngineOptions,
        Arc<AtomicBool>,
        Arc<AtomicBool>,
    ),
    Audio(Vec<f32>),
    SetVoice(String),
    /// Play a one-line TTS preview with the given options.
    Preview(EngineOptions, Arc<AtomicBool>, Arc<AtomicBool>),
    /// Mic thread stopped itself (auto-listen off): sync the UI.
    MicStopped,
    SetMode(ConversationMode),
    /// Download the minimal model set into the given root.
    Download(std::path::PathBuf),
}

enum UiEvent {
    Ready,
    Events(Vec<SessionEvent>),
    BuildError(String),
    /// One line of downloader progress (shown in the status area).
    Progress(String),
    DownloadDone(String),
    DownloadError(String),
    PreviewDone(Result<(), String>),
    MicStopped,
}

pub struct AppState {
    status: Status,
    transcript: Vec<Line>,
    profiles: Vec<TtsProfile>,
    profile_idx: usize,
    voice_idx: usize,
    backend_idx: usize, // 0 = Vulkan, 1 = CPU
    show_settings: bool,
    mic_on: bool,
    pending_turn: bool,
    cmd_tx: Option<mpsc::SyncSender<WorkerCmd>>,
    event_rx: Arc<std::sync::Mutex<mpsc::Receiver<UiEvent>>>,
    interrupt: Arc<AtomicBool>,
    playing: Arc<AtomicBool>,
    mic_level: Arc<AtomicU32>,
    tick: u64,
    mic_flag: Arc<AtomicBool>,
    download_status: String,
    // Engines take seconds to load; build once and reuse until
    // the profile/backend changes or a fresh model download lands.
    engine_built: bool,
    engine_dirty: bool,
    // Recent mic levels for the recorder-style waveform.
    // Written only on the UI thread (Poll), read only by view.
    wave: Vec<f32>,
    volume: u32,
    input_names: Vec<String>,
    output_names: Vec<String>,
    input_idx: usize,
    output_idx: usize,
    auto_listen: bool,
    auto_listen_flag: Arc<AtomicBool>,
    /// 0 = idle (Export/Clear), 1 = confirming (Yes/No),
    /// 2 = clearing (spinner). Replaces the old one-word confirm.
    clear_phase: u8,
    clear_started: std::time::Instant,
    /// Transient line shown in the bottom status bar.
    notice: Option<(String, std::time::Instant)>,
    /// Settings tab: 0 = General, 1 = Advanced.
    settings_tab: u8,
    previewing: bool,
    mode_idx: usize,
    /// Words from gentle corrections, deduped (vocabulary list).
    vocab: Vec<String>,
    history_files: Vec<String>,
    /// Installed LLM GGUF filenames (picker in AI Model).
    llm_files: Vec<String>,
    llm_idx: usize,
    /// Last known window width; the settings sidebar
    /// auto-collapses below 1050px so the conversation
    /// area is never crushed.
    win_w: f32,
    /// Sidebar slide animation position, 0 (hidden) to 1 (shown).
    sidebar_anim: f32,
    /// Smoothed mic/playback level for the orb (raw samples
    /// jump every 100ms poll; a lerp keeps the pulse fluid).
    level_smooth: f32,
    last_poll: std::time::Instant,
}

impl Default for AppState {
    fn default() -> Self {
        let profiles = tts_profiles();
        let profile_idx = profiles
            .iter()
            .position(|p| p.id == "supertonic_gguf")
            .unwrap_or(0);
        // Bounded channels: a fast mic producer must not queue
        // unbounded audio ahead of a slow worker (RAM growth).
        let (cmd_tx, cmd_rx) = mpsc::sync_channel::<WorkerCmd>(16);
        let (event_tx, event_rx) = mpsc::sync_channel::<UiEvent>(64);
        std::thread::spawn(move || worker_loop(cmd_rx, event_tx));
        let voice_idx = profiles[profile_idx]
            .voices
            .iter()
            .position(|v| v.id == profiles[profile_idx].default_voice)
            .unwrap_or(0);
        Self {
            status: Status::Idle,
            transcript: Vec::new(),
            profiles,
            profile_idx,
            voice_idx,
            backend_idx: 0,
            show_settings: true,
            mic_on: false,
            pending_turn: false,
            cmd_tx: Some(cmd_tx),
            event_rx: Arc::new(std::sync::Mutex::new(event_rx)),
            interrupt: Arc::new(AtomicBool::new(false)),
            playing: Arc::new(AtomicBool::new(false)),
            mic_level: Arc::new(AtomicU32::new(0)),
            tick: 0,
            mic_flag: Arc::new(AtomicBool::new(false)),
            download_status: String::new(),
            engine_built: false,
            engine_dirty: true,
            wave: Vec::new(),
            volume: 80,
            #[cfg(feature = "mic")]
            input_names: crate::audio::input_device_names(),
            #[cfg(not(feature = "mic"))]
            input_names: Vec::new(),
            #[cfg(feature = "mic")]
            output_names: crate::audio::output_device_names(),
            #[cfg(not(feature = "mic"))]
            output_names: Vec::new(),
            input_idx: 0,
            output_idx: 0,
            auto_listen: true,
            auto_listen_flag: Arc::new(AtomicBool::new(true)),
            clear_phase: 0,
            clear_started: std::time::Instant::now(),
            notice: None,
            settings_tab: 0,
            previewing: false,
            mode_idx: 0,
            vocab: Vec::new(),
            history_files: scan_history(),
            llm_files: scan_llms(&models_root()),
            llm_idx: 0,
            win_w: 1220.0,
            sidebar_anim: 1.0,
            level_smooth: 0.0,
            last_poll: std::time::Instant::now(),
        }
    }
}

impl AppState {
    fn current_profile(&self) -> &TtsProfile {
        &self.profiles[self.profile_idx]
    }

    fn current_voice_id(&self) -> String {
        let p = self.current_profile();
        p.voices
            .get(self.voice_idx)
            .map(|v| v.id.clone())
            .unwrap_or_else(|| p.default_voice.clone())
    }

    fn engine_options(&self) -> EngineOptions {
        let backend = if self.backend_idx == 0 { "vulkan" } else { "cpu" };
        EngineOptions {
            tts_profile_id: self.current_profile().id.clone(),
            tts_voice: Some(self.current_voice_id()),
            asr_backend: backend.to_string(),
            tts_backend: backend.to_string(),
            llm_backend: backend.to_string(),
            llm_model: self.llm_files.get(self.llm_idx).cloned(),
            models_root: models_root(),
            ..EngineOptions::default()
        }
    }

    fn send(&self, cmd: WorkerCmd) {
        if let Some(tx) = &self.cmd_tx {
            let _ = tx.send(cmd);
        }
    }

    /// Bound transcript RAM in long sessions (drop oldest lines).
    fn cap_transcript(&mut self) {
        const MAX_LINES: usize = 200;
        if self.transcript.len() > MAX_LINES {
            let drop_n = self.transcript.len() - MAX_LINES;
            self.transcript.drain(..drop_n);
        }
    }

    fn apply_events(&mut self, events: Vec<SessionEvent>) {
        let mut saw_error = false;
        for event in events {
            match event {
                SessionEvent::FinalTranscript { text } => {
                    self.transcript.push(Line::User(text, now_label()));
                }
                SessionEvent::SentenceSpoken { text } => {
                    self.transcript.push(Line::Partner(text, now_label()));
                }
                SessionEvent::CorrectionSuggested { correction } => {
                    if !self.vocab.iter().any(|w| w == &correction.word) {
                        self.vocab.push(correction.word.clone());
                        if self.vocab.len() > 50 {
                            self.vocab.remove(0);
                        }
                    }
                    self.transcript.push(Line::Correction(format!(
                        "{} — /{}/ not /{}/",
                        correction.word,
                        correction.expected_phone,
                        correction.observed_phone.as_deref().unwrap_or("-")
                    )));
                }
                SessionEvent::Notice { message } => {
                    self.transcript.push(Line::Note(message));
                }
                SessionEvent::Error { message, .. } => {
                    // visible, not overwritten below by the idle swap
                    self.status = Status::Error(message.clone());
                    self.transcript.push(Line::Note(format!("Error: {message}")));
                    saw_error = true;
                }
                _ => {}
            }
        }
        self.cap_transcript();
        self.pending_turn = false;
        if saw_error {
            return;
        }
        self.status = if self.mic_on {
            Status::Listening
        } else {
            Status::Idle
        };
    }
}

fn worker_loop(cmd_rx: mpsc::Receiver<WorkerCmd>, event_tx: mpsc::SyncSender<UiEvent>) {
    let mut manager: Option<ConversationManager> = None;
    let mut current_interrupt: Option<Arc<AtomicBool>> = None;
    loop {
        match cmd_rx.recv() {
            Ok(WorkerCmd::Build(opts, interrupt, playing)) => {
                current_interrupt = Some(interrupt.clone());
                match build_manager(&opts, Some((interrupt, playing, false))) {
                    Ok((mut m, _cap, _sr, _p, _v)) => {
                        let _ = m.start_session();
                        manager = Some(m);
                        let _ = event_tx.send(UiEvent::Ready);
                    }
                    Err(e) => {
                        let _ = event_tx.send(UiEvent::BuildError(e));
                    }
                }
            }
            Ok(WorkerCmd::Audio(samples)) => {
                eprintln!(
                    "[gui] audio segment: {} samples ({:.1}s)",
                    samples.len(),
                    samples.len() as f32 / 16_000.0
                );
                if let Some(mgr) = manager.as_mut() {
                    let flag = current_interrupt.clone();
                    if let Some(f) = &flag {
                        f.store(false, Ordering::SeqCst);
                    }
                    let events = mgr.process_turn(&samples, &move || {
                        flag.as_ref().map(|f| f.load(Ordering::SeqCst)).unwrap_or(false)
                    });
                    eprintln!("[gui] turn events: {}", events.len());
                    let _ = event_tx.send(UiEvent::Events(events));
                }
            }
            Ok(WorkerCmd::Download(root)) => {
                let mut report = |line: String| {
                    let _ = event_tx.send(UiEvent::Progress(line));
                };
                match crate::models_download::download_set(&root, "minimal", &mut report) {
                    Ok(()) => {
                        let _ = event_tx.send(UiEvent::DownloadDone(
                            "Models downloaded. Tap Talk.".to_string(),
                        ));
                    }
                    Err(e) => {
                        let _ = event_tx.send(UiEvent::DownloadError(e));
                    }
                }
            }
            Ok(WorkerCmd::Preview(opts, interrupt, playing)) => {
                interrupt.store(false, Ordering::SeqCst);
                if manager.is_none() {
                    match build_manager(&opts, Some((interrupt.clone(), playing.clone(), false))) {
                        Ok((m, _cap, _sr, _p, _v)) => {
                            let mut m = m;
                            let _ = m.start_session();
                            manager = Some(m);
                            current_interrupt = Some(interrupt.clone());
                        }
                        Err(e) => {
                            let _ = event_tx.send(UiEvent::PreviewDone(Err(e)));
                            continue;
                        }
                    }
                }
                let result = match manager.as_mut() {
                    Some(mgr) => mgr.preview_speech(
                        "Hello! This is a longer voice preview, so you can really hear how this voice sounds in conversation.                          Welcome to Speaking Partner, your offline English practice buddy.                          Take your time, speak naturally, and do not worry about making mistakes.                          I will listen carefully, answer you out loud, and quietly share a tip whenever it helps you sound more natural.                          Ready when you are. Whenever you are ready, tap the Talk button and say hello!",
                    ),
                    None => Err("no engine loaded".to_string()),
                };
                let _ = event_tx.send(UiEvent::PreviewDone(result));
            }
            Ok(WorkerCmd::SetMode(mode)) => {
                if let Some(mgr) = manager.as_mut() {
                    mgr.set_mode(mode);
                }
            }
            Ok(WorkerCmd::MicStopped) => {
                let _ = event_tx.send(UiEvent::MicStopped);
            }
            Ok(WorkerCmd::SetVoice(voice)) => {
                if let Some(mgr) = manager.as_mut() {
                    mgr.set_tts_voice(voice);
                }
            }
            Err(_) => break, // UI dropped the sender: exit
        }
    }
}

#[derive(Debug, Clone)]
enum Message {
    ToggleMic,
    ToggleSettings,
    ProfileChosen(String),
    VoiceChosen(String),
    BackendChosen(String),
    DownloadModels,
    VolumeChanged(f32),
    InputChosen(String),
    OutputChosen(String),
    PreviewVoice,
    ExportTranscript,
    ClearTranscript,
    ClearCancel,
    AutoListenChanged(bool),
    ModeChosen(String),
    LlmChosen(String),
    SettingsTab(u8),
    LocalInfoPressed,
    LoadHistory(String),
    EscapePressed,
    WindowResized(f32),
    Poll,
}

fn backend_label(idx: usize) -> String {
    if idx == 0 {
        "Vulkan (GPU)".to_string()
    } else {
        "CPU".to_string()
    }
}

fn update(state: &mut AppState, message: Message) -> Task<Message> {
    match message {
        Message::Poll => {
            state.tick += 1;
            let elapsed_ms = state.last_poll.elapsed().as_millis().min(100) as f32;
            state.last_poll = std::time::Instant::now();
            let target = sidebar_target(state);
            if reduced_motion() {
                state.sidebar_anim = target;
            } else if (state.sidebar_anim - target).abs() > 0.001 {
                let step = elapsed_ms / 280.0;
                state.sidebar_anim = if state.sidebar_anim < target {
                    (state.sidebar_anim + step).min(target)
                } else {
                    (state.sidebar_anim - step).max(target)
                };
            }
            if state.clear_phase == 2 && state.clear_started.elapsed().as_millis() >= 600 {
                state.transcript.clear();
                state.clear_phase = 0;
                state.notice = Some((
                    "Conversation cleared".to_string(),
                    std::time::Instant::now(),
                ));
            }
            if let Some((_, since)) = &state.notice {
                if since.elapsed().as_secs() >= 4 {
                    state.notice = None;
                }
            }
            let raw_level = if state.playing.load(Ordering::SeqCst) {
                #[cfg(feature = "mic")]
                {
                    crate::audio::playback_level()
                }
                #[cfg(not(feature = "mic"))]
                {
                    0.0
                }
            } else if state.mic_on {
                (state.mic_level.load(Ordering::SeqCst) as f32 / 1000.0).clamp(0.0, 1.0)
            } else {
                0.0
            };
            state.level_smooth += (raw_level - state.level_smooth) * 0.35;
            if state.mic_on {
                let lvl = (state.mic_level.load(Ordering::SeqCst) as f32 / 1000.0).clamp(0.0, 1.0);
                state.wave.push(lvl);
                if state.wave.len() > 56 {
                    state.wave.drain(..state.wave.len() - 56);
                }
            } else if !state.wave.is_empty() {
                state.wave.clear();
            }
            let mut drained = Vec::new();
            if let Ok(rx) = state.event_rx.lock() {
                while let Ok(ev) = rx.try_recv() {
                    drained.push(ev);
                }
            }
            for ev in drained {
                match ev {
                    UiEvent::Ready => {
                        state.engine_built = true;
                        if state.mode_idx != 0 {
                            state.send(WorkerCmd::SetMode(mode_from_idx(state.mode_idx)));
                        }
                        state.engine_dirty = false;
                        state.status = if state.mic_on {
                            Status::Listening
                        } else {
                            Status::Idle
                        };
                        state.transcript.push(Line::Note(
                            "Ready. Tap Talk and speak naturally.".to_string(),
                        ));
                    }
                    UiEvent::Events(events) => state.apply_events(events),
                    UiEvent::BuildError(e) => {
                        state.engine_built = false;
                        state.status = Status::Error(e);
                        state.pending_turn = false;
                    }
                    UiEvent::Progress(line) => {
                        state.download_status = line;
                    }
                    UiEvent::DownloadDone(msg) => {
                        state.engine_dirty = true;
                        state.llm_files = scan_llms(&models_root());
                        state.download_status = msg.clone();
                        state.transcript.push(Line::Note(msg));
                        state.cap_transcript();
                        if state.status == Status::Error(String::new()) {
                            state.status = Status::Idle;
                        }
                    }
                    UiEvent::PreviewDone(result) => {
                        state.previewing = false;
                        if let Err(e) = result {
                            state.status = Status::Error(e);
                        }
                    }
                    UiEvent::MicStopped => {
                        state.mic_on = false;
                        state.mic_flag.store(false, Ordering::SeqCst);
                        if !matches!(state.status, Status::Error(_)) {
                            state.status = Status::Idle;
                        }
                    }
                    UiEvent::DownloadError(e) => {
                        state.download_status = format!("Download failed: {e}");
                        state.status = Status::Error(e);
                    }
                }
            }
            Task::none()
        }
        Message::ToggleMic => {
            if state.mic_on {
                state.mic_on = false;
                state.mic_flag.store(false, Ordering::SeqCst);
                state.status = Status::Idle;
            } else {
                state.mic_flag = Arc::new(AtomicBool::new(true));
                state.mic_on = true;
                if state.engine_built && !state.engine_dirty {
                    // already loaded: listening right away, no wait
                    state.status = Status::Listening;
                } else {
                    state.status = Status::Loading;
                    state.send(WorkerCmd::Build(state.engine_options(), state.interrupt.clone(), state.playing.clone()));
                }
                start_mic_thread(state);
            }
            Task::none()
        }
        Message::ToggleSettings => {
            state.show_settings = !state.show_settings;
            Task::none()
        }
        Message::ProfileChosen(label) => {
            if let Some(idx) = state
                .profiles
                .iter()
                .position(|p| label == profile_label(p))
            {
                state.profile_idx = idx;
                state.voice_idx = state
                    .current_profile()
                    .voices
                    .iter()
                    .position(|v| v.id == state.current_profile().default_voice)
                    .unwrap_or(0);
                state.engine_dirty = true;
                if state.mic_on {
                    state.status = Status::Loading;
                    state.send(WorkerCmd::Build(state.engine_options(), state.interrupt.clone(), state.playing.clone()));
                }
            }
            Task::none()
        }
        Message::VoiceChosen(label) => {
            if let Some(idx) = state
                .current_profile()
                .voices
                .iter()
                .position(|v| label == voice_label(v))
            {
                state.voice_idx = idx;
                state.send(WorkerCmd::SetVoice(state.current_voice_id()));
            }
            Task::none()
        }
        Message::SettingsTab(tab) => {
            state.settings_tab = tab;
            Task::none()
        }
        Message::LocalInfoPressed => {
            state.notice = Some((
                "Everything runs locally — no cloud, no telemetry.".to_string(),
                std::time::Instant::now(),
            ));
            Task::none()
        }
        Message::LlmChosen(label) => {
            let labels: Vec<String> = state.llm_files.iter().map(|f| llm_label(f)).collect();
            if let Some(idx) = labels.iter().position(|l| l == &label) {
                state.llm_idx = idx;
                state.engine_dirty = true;
                if state.mic_on {
                    state.status = Status::Loading;
                    state.send(WorkerCmd::Build(state.engine_options(), state.interrupt.clone(), state.playing.clone()));
                }
            }
            Task::none()
        }
        Message::ModeChosen(label) => {
            if let Some(idx) = MODE_LABELS.iter().position(|l| *l == label) {
                state.mode_idx = idx;
                state.send(WorkerCmd::SetMode(mode_from_idx(idx)));
            }
            Task::none()
        }
        Message::LoadHistory(name) => {
            let path = downloads_dir().join(&name);
            match std::fs::read_to_string(&path) {
                Ok(text) => {
                    let mut loaded: Vec<Line> = Vec::new();
                    for raw in text.lines() {
                        let line = raw.trim_end();
                        if line.is_empty() || line.starts_with('#') {
                            continue;
                        }
                        if let Some(rest) = line.strip_prefix("You (") {
                            if let Some((time, spoken)) =
                                rest.split_once("): ")
                            {
                                loaded.push(Line::User(
                                    spoken.to_string(),
                                    time.to_string(),
                                ));
                                continue;
                            }
                        }
                        if let Some(rest) = line.strip_prefix("AI (") {
                            if let Some((time, spoken)) =
                                rest.split_once("): ")
                            {
                                loaded.push(Line::Partner(
                                    spoken.to_string(),
                                    time.to_string(),
                                ));
                                continue;
                            }
                        }
                        if let Some(tip) = line.strip_prefix("Tip: ") {
                            loaded.push(Line::Correction(tip.to_string()));
                        } else {
                            loaded.push(Line::Note(line.to_string()));
                        }
                    }
                    if loaded.is_empty() {
                        state.transcript.push(Line::Note(format!(
                            "{name}: no messages found"
                        )));
                    } else {
                        state.transcript = loaded;
                    }
                }
                Err(e) => state
                    .transcript
                    .push(Line::Note(format!("Could not open {name}: {e}"))),
            }
            state.cap_transcript();
            Task::none()
        }
        Message::WindowResized(w) => {
            state.win_w = w;
            Task::none()
        }
        Message::EscapePressed => {
            if state.clear_phase == 1 {
                state.clear_phase = 0;
            } else if state.show_settings {
                state.show_settings = false;
            } else if state.mic_on {
                state.mic_on = false;
                state.mic_flag.store(false, Ordering::SeqCst);
                state.status = Status::Idle;
            }
            Task::none()
        }
        Message::InputChosen(label) => {
            let labels = device_labels("Default Microphone", &state.input_names);
            if let Some(idx) = labels.iter().position(|l| l == &label) {
                state.input_idx = idx;
                let name = if idx == 0 {
                    None
                } else {
                    state.input_names.get(idx - 1).cloned()
                };
                #[cfg(feature = "mic")]
                crate::audio::set_input_device(name);
                if state.mic_on {
                    // restart the capture thread on the new device
                    state.mic_flag.store(false, Ordering::SeqCst);
                    state.mic_flag = Arc::new(AtomicBool::new(true));
                    start_mic_thread(state);
                }
            }
            Task::none()
        }
        Message::OutputChosen(label) => {
            let labels = device_labels("Default Speakers", &state.output_names);
            if let Some(idx) = labels.iter().position(|l| l == &label) {
                state.output_idx = idx;
                let name = if idx == 0 {
                    None
                } else {
                    state.output_names.get(idx - 1).cloned()
                };
                #[cfg(feature = "mic")]
                crate::audio::set_output_device(name);
            }
            Task::none()
        }
        Message::PreviewVoice => {
            if !state.previewing {
                state.previewing = true;
                state.send(WorkerCmd::Preview(
                    state.engine_options(),
                    state.interrupt.clone(),
                    state.playing.clone(),
                ));
            }
            Task::none()
        }
        Message::ExportTranscript => {
            let turns = state
                .transcript
                .iter()
                .filter(|l| matches!(l, Line::User(..)))
                .count();
            let tips = state
                .transcript
                .iter()
                .filter(|l| matches!(l, Line::Correction(..)))
                .count();
            let mut out = format!(
                "# Speaking Partner conversation\n\n{turns} turns, {tips} tips\n\n"
            );
            for line in &state.transcript {
                match line {
                    Line::User(t, time) => out.push_str(&format!("You ({time}): {t}\n")),
                    Line::Partner(t, time) => out.push_str(&format!("AI ({time}): {t}\n")),
                    Line::Correction(t) => out.push_str(&format!("Tip: {t}\n")),
                    Line::Note(t) => out.push_str(&format!("({t})\n")),
                }
            }
            let home = std::env::var_os("HOME")
                .map(std::path::PathBuf::from)
                .unwrap_or_else(|| std::path::PathBuf::from("."));
            let dir = home.join("Downloads");
            let _ = std::fs::create_dir_all(&dir);
            let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
            let path = dir.join(format!("speaking-partner-transcript-{stamp}.txt"));
            match std::fs::write(&path, out) {
                Ok(()) => state
                    .transcript
                    .push(Line::Note(format!("Exported to {}", path.display()))),
                Err(e) => state
                    .transcript
                    .push(Line::Note(format!("Export failed: {e}"))),
            }
            state.history_files = scan_history();
            state.cap_transcript();
            Task::none()
        }
        Message::ClearTranscript => {
            // Button label depends on phase: Idle shows "Clear"
            // (-> Yes/No), Confirming shows "Yes" (-> spinner),
            // Clearing is done by the Poll timer below.
            match state.clear_phase {
                0 => state.clear_phase = 1,
                1 => {
                    state.clear_phase = 2;
                    state.clear_started = std::time::Instant::now();
                }
                _ => {}
            }
            Task::none()
        }
        Message::ClearCancel => {
            state.clear_phase = 0;
            Task::none()
        }
        Message::AutoListenChanged(on) => {
            state.auto_listen = on;
            state.auto_listen_flag.store(on, Ordering::SeqCst);
            Task::none()
        }
        Message::VolumeChanged(v) => {
            state.volume = v.round().clamp(0.0, 100.0) as u32;
            #[cfg(feature = "mic")]
            crate::audio::set_playback_volume(state.volume);
            Task::none()
        }
        Message::DownloadModels => {
            state.download_status = "Downloading models (one-time, ~3.4 GiB)…".to_string();
            state.send(WorkerCmd::Download(state.engine_options().models_root.clone()));
            Task::none()
        }
        Message::BackendChosen(label) => {
            let idx = if label.starts_with("Vulkan") { 0 } else { 1 };
            state.backend_idx = idx;
            state.engine_dirty = true;
            if state.mic_on {
                state.status = Status::Loading;
                state.send(WorkerCmd::Build(state.engine_options(), state.interrupt.clone(), state.playing.clone()));
            }
            Task::none()
        }
    }
}

fn start_mic_thread(state: &mut AppState) {
    let state_mic_level = state.mic_level.clone();
    let playing = state.playing.clone();
    let interrupt = state.interrupt.clone();
    let mic_flag = state.mic_flag.clone();
    let auto_listen_flag = state.auto_listen_flag.clone();
    let cmd_tx = match state.cmd_tx.clone() {
        Some(tx) => tx,
        None => return,
    };
    mic_flag.store(true, Ordering::SeqCst);
    std::thread::spawn(move || {
        let mut cap = match MicCapture::start(playing, interrupt, Some(state_mic_level.clone())) {
            Ok(c) => c,
            Err(e) => {
                eprintln!("mic start failed: {e}");
                return;
            }
        };
        let auto_flag = auto_listen_flag.clone();
        while mic_flag.load(Ordering::SeqCst) {
            let segment = cap.next_turn_until(30, &mic_flag);
            if segment.is_empty() {
                continue;
            }
            if cmd_tx.send(WorkerCmd::Audio(segment)).is_err() {
                break;
            }
            if !auto_flag.load(Ordering::SeqCst) {
                let _ = cmd_tx.send(WorkerCmd::MicStopped);
                break;
            }
        }
    });
}

fn key_map(
    event: iced::Event,
    _status: iced::event::Status,
    _id: iced::window::Id,
) -> Option<Message> {
    if let iced::Event::Window(iced::window::Event::Resized(size)) = event {
        return Some(Message::WindowResized(size.width));
    }
    if let iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
        key,
        modifiers,
        ..
    }) = event
    {
        if key == iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape) {
            return Some(Message::EscapePressed);
        }
        if modifiers.control()
            && key == iced::keyboard::Key::Character(",".into())
        {
            return Some(Message::ToggleSettings);
        }
    }
    None
}

fn sidebar_target(state: &AppState) -> f32 {
    if state.show_settings && state.win_w >= 1050.0 {
        1.0
    } else {
        0.0
    }
}

fn subscription(state: &AppState) -> Subscription<Message> {
    // Low-power polling: 100 ms while a conversation/download is
    // active (orb animation + progress), 500 ms when idle so the
    // window does not wake the CPU 10x/s doing nothing.
    let animating = (state.sidebar_anim - sidebar_target(state)).abs() > 0.001;
    let ms = if animating {
        16
    } else if state.mic_on || state.pending_turn || !state.download_status.is_empty() {
        100
    } else {
        500
    };
    Subscription::batch([
        iced::time::every(std::time::Duration::from_millis(ms)).map(|_| Message::Poll),
        iced::event::listen_with(key_map),
    ])
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum OrbMode {
    Idle,
    Listening,
    Thinking,
    Speaking,
    Error,
}

struct WaveProgram {
    levels: Vec<f32>,
    active: bool,
}

impl Program<Message> for WaveProgram {
    type State = ();

    fn draw(
        &self,
        _state: &Self::State,
        _renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        let mut frame = Frame::new(_renderer, bounds.size());
        let n = self.levels.len().max(1) as f32;
        let slot = bounds.width / 56.0;
        let mid = bounds.center().y;
        let col = if self.active {
            Color { r: 1.0, g: 0.62, b: 0.28, a: 0.95 }
        } else {
            Color { r: 0.5, g: 0.55, b: 0.65, a: 0.35 }
        };
        for (i, lvl) in self.levels.iter().enumerate() {
            let h = (lvl * bounds.height * 0.46).max(1.5);
            let x = i as f32 * slot;
            frame.fill(
                &Path::rectangle(iced::Point::new(x + slot * 0.22, mid - h), iced::Size::new(slot * 0.56, h * 2.0)),
                col,
            );
        }
        let _ = n;
        vec![frame.into_geometry()]
    }
}

struct SpinnerProgram {
    tick: u64,
}

impl Program<Message> for SpinnerProgram {
    type State = ();

    fn draw(
        &self,
        _state: &Self::State,
        _renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        let mut frame = Frame::new(_renderer, bounds.size());
        let center = bounds.center();
        let phase = (self.tick / 2) % 8;
        for i in 0..8u64 {
            let ang = (i as f64) * std::f64::consts::FRAC_PI_4;
            let off = iced::Vector::new(
                (ang.cos() * 7.0) as f32,
                (ang.sin() * 7.0) as f32,
            );
            let rel = (8 + phase as i64 - i as i64) % 8;
            let alpha = 0.25 + 0.75 * (1.0 - rel as f32 / 8.0);
            frame.fill(
                &Path::circle(center + off, 2.2),
                Color::from_rgba8(SP_PURPLE.0, SP_PURPLE.1, SP_PURPLE.2, alpha),
            );
        }
        vec![frame.into_geometry()]
    }
}

struct LogoProgram {
    level: f32,
    tick: u64,
    active: bool,
}

impl Program<Message> for LogoProgram {
    type State = ();

    fn draw(
        &self,
        _state: &Self::State,
        _renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        let mut frame = Frame::new(_renderer, bounds.size());
        let heights = [0.45f32, 0.8, 1.0, 0.65, 0.35];
        let t = self.tick as f32;
        let col = Color::from_rgb8(121, 87, 245);
        for (i, h) in heights.iter().enumerate() {
            let anim = if self.active {
                0.65 + 0.35 * (t * 0.7 + i as f32 * 1.3).sin().max(0.0) + self.level
            } else {
                1.0
            };
            let bh = (bounds.height * h * anim).clamp(2.0, bounds.height);
            let x = i as f32 * (bounds.width / 5.0);
            frame.fill(
                &Path::rectangle(
                    iced::Point::new(x + 1.5, (bounds.height - bh) / 2.0),
                    iced::Size::new(4.0, bh),
                ),
                col,
            );
        }
        vec![frame.into_geometry()]
    }
}

struct OrbProgram {
    mode: OrbMode,
    level: f32,
    tick: u64,
}

impl Program<Message> for OrbProgram {
    type State = ();

    fn draw(
        &self,
        _state: &Self::State,
        _renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        let mut frame = Frame::new(_renderer, bounds.size());
        let center = bounds.center();
        let base_r = (bounds.width.min(bounds.height) * 0.30).max(10.0);
        let t = self.tick as f64;
        let (rgb, pulse, speed): ((f32, f32, f32), f64, f64) = match self.mode {
            OrbMode::Idle => ((0.45, 0.42, 0.85), 0.04 * (0.5 + 0.5 * (t * 0.25).sin()), 0.25),
            OrbMode::Listening => ((0.55, 0.48, 1.0), (self.level as f64 * 0.9), 0.8),
            OrbMode::Thinking => ((0.32, 0.52, 1.0), 0.06 * (0.5 + 0.5 * (t * 0.6).sin()), 0.6),
            OrbMode::Speaking => ((0.58, 0.42, 1.0), 0.05 * (0.5 + 0.5 * (t * 2.0).sin()) + (self.level as f64 * 0.5).min(0.35), 2.0),
            OrbMode::Error => ((0.95, 0.35, 0.35), 0.0, 0.0),
        };
        let r = base_r * (1.0 + pulse as f32);
        let purple = (0.475f32, 0.341f32, 0.961f32);
        let blue = (0.224f32, 0.545f32, 1.0f32);
        let mix = |a: (f32, f32, f32), b: (f32, f32, f32), f: f32, alpha: f32| Color {
            r: a.0 + (b.0 - a.0) * f,
            g: a.1 + (b.1 - a.1) * f,
            b: a.2 + (b.2 - a.2) * f,
            a: alpha,
        };
        // Outer glow, drifting toward purple at the edge.
        for (scale, alpha) in [(1.65f32, 0.05f32), (1.35, 0.10), (1.15, 0.16)] {
            frame.fill(&Path::circle(center, r * scale), mix(rgb, purple, 0.6, alpha));
        }
        // Gradient body: concentric discs interpolating
        // purple (outside) to blue (inside).
        for i in 0..9 {
            let f = i as f32 / 8.0;
            let scale = 1.0 - f * 0.45;
            frame.fill(&Path::circle(center, r * scale), mix(purple, blue, f, 0.5));
        }
        // Three orbiting blobs (out-of-phase drift), each
        // tinted by its current position in the gradient.
        for i in 0..3 {
            let ang = t * 0.05 * speed + (i as f64) * 2.094;
            let off = iced::Vector::new(
                (ang.cos() * (r as f64 * 0.45)) as f32,
                (ang.sin() * (r as f64 * 0.45)) as f32,
            );
            let c = center + off;
            let f = ((ang.sin() + 1.0) / 2.0) as f32;
            frame.fill(&Path::circle(c, r * 0.62), mix(purple, blue, f, 0.5));
        }
        // Bright core.
        frame.fill(&Path::circle(center, r * 0.30), mix(rgb, (1.0, 1.0, 1.0), 0.35, 0.8));
        // Thin outer rings; they breathe outward with voice level.
        let ring_grow = if self.mode == OrbMode::Listening {
            1.0 + self.level * 0.12
        } else {
            1.0
        };
        for (scale, alpha) in [(1.22f32, 0.35f32), (1.38, 0.18)] {
            frame.stroke(
                &Path::circle(center, r * scale * ring_grow),
                iced::widget::canvas::Stroke::default()
                    .with_color(mix(rgb, (0.66, 0.60, 1.0), 0.5, alpha))
                    .with_width(1.5),
            );
        }
        // Thinking: small particles travel around the orb.
        if self.mode == OrbMode::Thinking {
            for i in 0..5 {
                let ang = t * 0.9 + (i as f64) * 1.2566;
                let off = iced::Vector::new(
                    (ang.cos() * (r as f64 * 1.3)) as f32,
                    (ang.sin() * (r as f64 * 1.3)) as f32,
                );
                frame.fill(
                    &Path::circle(center + off, 3.5),
                    mix(rgb, (0.66, 0.60, 1.0), 0.4, 0.85),
                );
            }
        }
        vec![frame.into_geometry()]
    }
}

fn orb_mode(state: &AppState) -> (OrbMode, f32) {
    match &state.status {
        Status::Error(_) => (OrbMode::Error, 0.0),
        Status::Loading => (OrbMode::Thinking, 0.0),
        Status::Listening => {
            if state.pending_turn {
                (OrbMode::Thinking, 0.0)
            } else {
                (OrbMode::Listening, state.level_smooth.clamp(0.0, 0.8))
            }
        }
        Status::Idle => {
            if state.playing.load(Ordering::SeqCst) {
                (OrbMode::Speaking, state.level_smooth)
            } else {
                (OrbMode::Idle, 0.0)
            }
        }
    }
}

fn sp_color(r: u8, g: u8, b: u8) -> Color {
    Color::from_rgb8(r, g, b)
}

const SP_PURPLE: (u8, u8, u8) = (121, 87, 245);
const SP_BLUE: (u8, u8, u8) = (57, 139, 255);
const SP_LAVENDER: (u8, u8, u8) = (169, 154, 255);
const SP_MUTED: (u8, u8, u8) = (163, 163, 186);
const SP_GREEN: (u8, u8, u8) = (53, 214, 154);
const SP_RED: (u8, u8, u8) = (241, 107, 120);
const SP_SURFACE: (u8, u8, u8) = (23, 24, 39);

/// 8pt spacing rhythm used across the layout.
const SP_XS: f32 = 4.0;
const SP_SM: f32 = 8.0;
const SP_MD: f32 = 16.0;

fn reduced_motion() -> bool {
    use std::sync::OnceLock;
    static REDUCED: OnceLock<bool> = OnceLock::new();
    *REDUCED.get_or_init(|| std::env::var_os("SPEAKING_PARTNER_REDUCED_MOTION").is_some())
}

fn ui_font(weight: iced::font::Weight) -> iced::Font {
    iced::Font {
        family: iced::font::Family::Name("Inter"),
        weight,
        ..iced::Font::default()
    }
}

fn semibold() -> iced::Font {
    ui_font(iced::font::Weight::Semibold)
}

/// Human-readable picker labels (never raw engine ids).
fn profile_label(p: &speaking_partner_core::models::TtsProfile) -> String {
    // Short display name: "Supertonic 3 (GGUF, Vulkan)" -> "Supertonic 3"
    p.label.split('(').next().unwrap_or(&p.label).trim().to_string()
}

/// Catalog LLM files the picker offers (downloaded ones found on
/// disk are unioned in by `scan_llms`).
const LLM_CATALOG: [&str; 3] = [
    "gemma-4-E2B-it-Q4_K_M.gguf",
    "gemma-4-E4B-it-Q4_K_M.gguf",
    "Qwen3.5-4B-Q4_K_M.gguf",
];

fn llm_label(file: &str) -> String {
    let f = file.trim_end_matches(".gguf");
    let f = f
        .strip_suffix("-it-Q4_K_M")
        .or_else(|| f.strip_suffix("-Q4_K_M"))
        .unwrap_or(f);
    f.replace('-', " ")
}

fn scan_llms(root: &std::path::Path) -> Vec<String> {
    let mut found: Vec<String> = LLM_CATALOG
        .iter()
        .filter(|f| root.join(f).exists() || root.join("models").join(f).exists())
        .map(|f| f.to_string())
        .collect();
    for dir in [root.to_path_buf(), root.join("models")] {
        if let Ok(rd) = std::fs::read_dir(&dir) {
            for entry in rd.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                let lower = name.to_lowercase();
                if lower.ends_with(".gguf")
                    && (lower.contains("gemma") || lower.contains("qwen") || lower.contains("llama"))
                    && !found.contains(&name)
                {
                    found.push(name);
                }
            }
        }
    }
    if found.is_empty() {
        found.push(LLM_CATALOG[0].to_string());
    }
    found.sort();
    found
}

fn voice_label(v: &speaking_partner_core::models::TtsVoice) -> String {
    if v.label.is_empty() {
        v.id.clone()
    } else {
        v.label.clone()
    }
}

/// Elevated control surface shared by buttons and pickers.
const SP_ELEVATED: (u8, u8, u8) = (32, 34, 56);
const SP_ELEVATED_HOVER: (u8, u8, u8) = (42, 44, 74);
const SP_BORDER: (u8, u8, u8) = (46, 48, 84);

fn app_button_style(
    _theme: &Theme,
    status: iced::widget::button::Status,
) -> iced::widget::button::Style {
    use iced::widget::button::Status;
    let bg = match status {
        Status::Hovered => SP_ELEVATED_HOVER,
        Status::Pressed | Status::Disabled => (26, 27, 48),
        Status::Active => SP_ELEVATED,
    };
    iced::widget::button::Style {
        background: Some(iced::Background::Color(sp_color(bg.0, bg.1, bg.2))),
        text_color: sp_color(241, 240, 250),
        border: iced::Border::default()
            .rounded(10)
            .color(sp_color(SP_BORDER.0, SP_BORDER.1, SP_BORDER.2))
            .width(1),
        shadow: iced::Shadow::default(),
        snap: true,
    }
}

fn app_pick_style(
    _theme: &Theme,
    _status: iced::widget::pick_list::Status,
) -> iced::widget::pick_list::Style {
    iced::widget::pick_list::Style {
        text_color: sp_color(241, 240, 250),
        placeholder_color: sp_color(SP_MUTED.0, SP_MUTED.1, SP_MUTED.2),
        handle_color: sp_color(SP_LAVENDER.0, SP_LAVENDER.1, SP_LAVENDER.2),
        background: iced::Background::Color(sp_color(
            SP_ELEVATED.0, SP_ELEVATED.1, SP_ELEVATED.2,
        )),
        border: iced::Border::default()
            .rounded(10)
            .color(sp_color(SP_BORDER.0, SP_BORDER.1, SP_BORDER.2))
            .width(1),
    }
}

fn app_slider_style(
    _theme: &Theme,
    _status: iced::widget::slider::Status,
) -> iced::widget::slider::Style {
    iced::widget::slider::Style {
        rail: iced::widget::slider::Rail {
            backgrounds: (
                iced::Background::Color(sp_color(SP_PURPLE.0, SP_PURPLE.1, SP_PURPLE.2)),
                iced::Background::Color(sp_color(SP_ELEVATED.0, SP_ELEVATED.1, SP_ELEVATED.2)),
            ),
            width: 6.0,
            border: iced::Border::default().rounded(3),
        },
        handle: iced::widget::slider::Handle {
            shape: iced::widget::slider::HandleShape::Circle { radius: 9.0 },
            background: iced::Background::Color(Color::WHITE),
            border_width: 2.0,
            border_color: sp_color(SP_PURPLE.0, SP_PURPLE.1, SP_PURPLE.2),
        },
    }
}

fn card_style() -> container::Style {
    container::Style {
        background: Some(iced::Background::Color(sp_color(30, 31, 54))),
        border: iced::Border::default()
            .rounded(16)
            .color(sp_color(42, 44, 74))
            .width(1),
        ..container::Style::default()
    }
}

fn avatar(letter: &'static str, rgb: (u8, u8, u8)) -> Element<'static, Message> {
    container(
        text(letter)
            .size(13)
            .font(semibold())
            .color(Color::WHITE),
    )
    .padding([6, 11])
    .style(move |_| container::Style {
        background: Some(iced::Background::Color(sp_color(rgb.0, rgb.1, rgb.2))),
        border: iced::Border::default().rounded(50),
        ..container::Style::default()
    })
    .into()
}

fn surface_style() -> container::Style {
    container::Style {
        background: Some(iced::Background::Color(sp_color(
            SP_SURFACE.0, SP_SURFACE.1, SP_SURFACE.2,
        ))),
        border: iced::Border::default()
            .rounded(14)
            .color(sp_color(38, 40, 64))
            .width(1),
        ..container::Style::default()
    }
}

/// (big status, small instruction, dot color)
fn status_texts(state: &AppState) -> (String, String, Color) {
    let muted = sp_color(SP_MUTED.0, SP_MUTED.1, SP_MUTED.2);
    let _ = muted;
    match &state.status {
        Status::Error(msg) => (
            "Something went wrong".to_string(),
            msg.clone(),
            sp_color(SP_RED.0, SP_RED.1, SP_RED.2),
        ),
        Status::Loading => (
            "Getting ready…".to_string(),
            "Loading models (first Talk only)…".to_string(),
            sp_color(SP_PURPLE.0, SP_PURPLE.1, SP_PURPLE.2),
        ),
        Status::Listening => (
            "Listening…".to_string(),
            "I'm listening. Take your time.".to_string(),
            sp_color(SP_BLUE.0, SP_BLUE.1, SP_BLUE.2),
        ),
        Status::Idle => {
            if state.playing.load(Ordering::SeqCst) {
                (
                    "Speaking…".to_string(),
                    "Speaking my response…".to_string(),
                    sp_color(SP_PURPLE.0, SP_PURPLE.1, SP_PURPLE.2),
                )
            } else {
                (
                    "Ready to talk".to_string(),
                    "Tap Talk and speak naturally.".to_string(),
                    sp_color(SP_GREEN.0, SP_GREEN.1, SP_GREEN.2),
                )
            }
        }
    }
}

/// Label above a full-width control (pickers in the sidebar):
/// keeps long option labels from wrapping or overflowing.
fn labeled_field<'a>(title: &'static str, control: Element<'a, Message>) -> Element<'a, Message> {
    column![
        text(title)
            .size(12)
            .color(sp_color(SP_MUTED.0, SP_MUTED.1, SP_MUTED.2)),
        control
    ]
    .spacing(SP_XS)
    .width(Length::Fill)
    .into()
}

fn divider() -> Element<'static, Message> {
    container(Space::new().height(1))
        .style(|_| container::Style {
            background: Some(iced::Background::Color(sp_color(
                SP_BORDER.0, SP_BORDER.1, SP_BORDER.2,
            ))),
            ..container::Style::default()
        })
        .height(1)
        .into()
}

fn phosphor_icon(cp: char, size: f32, color: Color) -> iced::widget::Text<'static, Theme, Renderer> {
    text(cp.to_string())
        .size(size)
        .font(iced::Font {
            family: iced::font::Family::Name("Phosphor"),
            ..iced::Font::default()
        })
        .color(color)
}

fn icon_badge(cp: char) -> Element<'static, Message> {
    container(phosphor_icon(cp, 20.0, sp_color(SP_LAVENDER.0, SP_LAVENDER.1, SP_LAVENDER.2)))
        .padding([7, 9])
        .style(|_| container::Style {
            background: Some(iced::Background::Color(Color::from_rgba8(
                SP_PURPLE.0, SP_PURPLE.1, SP_PURPLE.2, 0.16,
            ))),
            border: iced::Border::default().rounded(10),
            ..container::Style::default()
        })
        .into()
}

fn section_card<'a>(
    glyph: char,
    title: &'static str,
    subtitle: &'static str,
    content: Vec<Element<'a, Message>>,
) -> Element<'a, Message> {
    let muted = sp_color(SP_MUTED.0, SP_MUTED.1, SP_MUTED.2);
    let lavender = sp_color(SP_LAVENDER.0, SP_LAVENDER.1, SP_LAVENDER.2);
    container(
        column![
            row![
                container(phosphor_icon(glyph, 20.0, lavender))
                    .padding([7, 9])
                    .style(|_| container::Style {
                        background: Some(iced::Background::Color(Color::from_rgba8(
                            SP_PURPLE.0, SP_PURPLE.1, SP_PURPLE.2, 0.16,
                        ))),
                        border: iced::Border::default().rounded(10),
                        ..container::Style::default()
                    }),
                column![
                    text(title).size(16).font(semibold()),
                    text(subtitle).size(12).color(muted),
                ]
                .spacing(2),
            ]
            .spacing(12),
            column(content).spacing(12),
        ]
        .spacing(14),
    )
    .padding(16)
    .style(|_| card_style())
    .width(Length::Fill)
    .into()
}

fn view(state: &AppState) -> Element<'_, Message> {
    let profile = state.current_profile();
    let (mode, level) = orb_mode(state);
    let (mode, level) = if state.playing.load(Ordering::SeqCst) {
        // Real playback RMS, with a floor so pauses between
        // sentences don't flatline the orb.
        (OrbMode::Speaking, if level < 0.05 { 0.3 } else { level })
    } else {
        (mode, level)
    };
    let (big_status, small_status, dot) = status_texts(state);
    let backend = backend_label(state.backend_idx);

    // ---------- top bar ----------
    let top_bar = row![
        Canvas::new(LogoProgram {
            level,
            tick: state.tick,
            active: state.mic_on || state.playing.load(Ordering::SeqCst),
        })
        .width(46)
        .height(28),
        text("AI Speaking Partner").size(20).font(semibold()),
        Space::new().width(Length::Fill),
        text("●").size(12).color(dot),
        text(format!("Local · LLM: Gemma 4 E2B · TTS: {backend}")).size(13),
        Space::new().width(Length::Fill),
        button("Settings").style(app_button_style).on_press(Message::ToggleSettings),
    ]
    .spacing(10)
    .align_y(iced::Alignment::Center)
    .padding([SP_SM, SP_MD]);

    // ---------- transcript ----------
    let mut lines: Vec<Element<'_, Message>> = Vec::new();
    if state.transcript.is_empty() {
        lines.push(
            text("Your conversation will appear here.\nCorrections will appear quietly under the reply.")
                .size(14)
                .color(sp_color(SP_MUTED.0, SP_MUTED.1, SP_MUTED.2))
                .into(),
        );
    }
    for line in &state.transcript {
        match line {
            Line::User(t, time) => lines.push(
                container(
                    row![
                        avatar("Y", SP_BLUE),
                        column![
                            row![
                                text("You").size(12).font(semibold()).color(sp_color(SP_BLUE.0, SP_BLUE.1, SP_BLUE.2)),
                                text(time.clone())
                                    .size(12)
                                    .color(sp_color(SP_MUTED.0, SP_MUTED.1, SP_MUTED.2)),
                            ]
                            .spacing(8),
                            text(t).size(15),
                        ]
                        .spacing(SP_XS),
                    ]
                    .spacing(12),
                )
                .padding(12)
                .style(|_| card_style())
                .width(Length::Fill)
                .into(),
            ),
            Line::Partner(t, time) => lines.push(
                container(
                    row![
                        avatar("AI", SP_PURPLE),
                        column![
                            row![
                                text("AI").size(12).font(semibold()).color(sp_color(SP_LAVENDER.0, SP_LAVENDER.1, SP_LAVENDER.2)),
                                text(time.clone())
                                    .size(12)
                                    .color(sp_color(SP_MUTED.0, SP_MUTED.1, SP_MUTED.2)),
                            ]
                            .spacing(8),
                            text(t).size(15),
                        ]
                        .spacing(SP_XS),
                    ]
                    .spacing(12),
                )
                .padding(12)
                .style(|_| card_style())
                .width(Length::Fill)
                .into(),
            ),
            Line::Correction(t) => lines.push(
                text(format!("Tip: {t}"))
                    .size(12)
                    .color(sp_color(SP_GREEN.0, SP_GREEN.1, SP_GREEN.2))
                    .into(),
            ),
            Line::Note(t) => lines.push(
                text(t.clone())
                    .size(12)
                    .color(sp_color(SP_MUTED.0, SP_MUTED.1, SP_MUTED.2))
                    .into(),
            ),
        }
    }
    let transcript_panel = container(scrollable(column(lines).spacing(10).padding(4)).height(Length::Fill))
        .padding(SP_MD)
        .style(|_| surface_style())
        .width(Length::Fill)
        .height(Length::Fill);

    // ---------- left column ----------
    let talk_button = button(
        text(if state.mic_on { "Stop" } else { "Talk" })
            .size(24)
            .color(Color::WHITE),
    )
    .padding([18, 64])
    .style(|_, status| {
        let (lift, dim) = match status {
            iced::widget::button::Status::Hovered => (0.18f32, 1.0f32),
            iced::widget::button::Status::Pressed => (0.0, 0.82),
            _ => (0.0, 1.0),
        };
        let lift_c = |c: (u8, u8, u8)| {
            let f = |v: u8| ((v as f32 * dim) + (255.0 - v as f32) * lift).round() as u8;
            sp_color(f(c.0), f(c.1), f(c.2))
        };
        button::Style {
        background: Some(iced::Background::Gradient(
            iced::gradient::Gradient::Linear(
                iced::gradient::Linear::new(iced::Radians::PI / 4.0)
                    .add_stop(0.0, lift_c(SP_PURPLE))
                    .add_stop(1.0, lift_c(SP_BLUE)),
            ),
        )),
        text_color: Color::WHITE,
        border: iced::Border::default().rounded(50),
        shadow: iced::Shadow {
            color: Color::from_rgba8(SP_PURPLE.0, SP_PURPLE.1, SP_PURPLE.2, 0.35),
            offset: iced::Vector::new(0.0, 4.0),
            blur_radius: 18.0,
        },
        snap: true,
        }
    })
    .on_press(Message::ToggleMic);

    let wave = |active: bool| {
        Canvas::new(WaveProgram {
            levels: state.wave.clone(),
            active,
        })
        .width(Length::Fill)
        .height(48)
    };

    let mut left: Vec<Element<'_, Message>> = Vec::new();
    left.push(
        Canvas::new(OrbProgram { mode, level, tick: state.tick })
            .width(Length::Fill)
            .height(if state.win_w < 850.0 { 180 } else { 230 })
            .into(),
    );
    left.push(
        container(text(big_status).size(26).font(semibold()))
            .center_x(Length::Fill)
            .into(),
    );
    left.push(
        container(
            text(small_status)
                .size(13)
                .color(sp_color(SP_MUTED.0, SP_MUTED.1, SP_MUTED.2)),
        )
        .center_x(Length::Fill)
        .into(),
    );
    left.push(
        row![wave(state.mic_on), talk_button, wave(state.mic_on)]
            .spacing(16)
            .align_y(iced::Alignment::Center)
            .into(),
    );
    if !state.download_status.is_empty() {
        left.push(
            container(
                text(state.download_status.clone())
                    .size(12)
                    .color(sp_color(SP_MUTED.0, SP_MUTED.1, SP_MUTED.2)),
            )
            .center_x(Length::Fill)
            .into(),
        );
    }
    let header_controls: Vec<Element<'_, Message>> = match state.clear_phase {
        1 => vec![
            text("Clear conversation?")
                .size(13)
                .color(sp_color(SP_MUTED.0, SP_MUTED.1, SP_MUTED.2))
                .into(),
            button("No")
                .style(app_button_style)
                .on_press(Message::ClearCancel)
                .into(),
            button("Yes")
                .style(|_, _status| iced::widget::button::Style {
                    background: Some(iced::Background::Color(sp_color(
                        SP_RED.0, SP_RED.1, SP_RED.2,
                    ))),
                    text_color: Color::WHITE,
                    border: iced::Border::default().rounded(10),
                    shadow: iced::Shadow::default(),
                    snap: true,
                })
                .on_press(Message::ClearTranscript)
                .into(),
        ],
        2 => vec![
            Canvas::new(SpinnerProgram { tick: state.tick })
                .width(22)
                .height(22)
                .into(),
            text("Clearing…")
                .size(13)
                .color(sp_color(SP_MUTED.0, SP_MUTED.1, SP_MUTED.2))
                .into(),
        ],
        _ => vec![
            button("Export")
                .style(app_button_style)
                .on_press(Message::ExportTranscript)
                .into(),
            button("Clear")
                .style(app_button_style)
                .on_press(Message::ClearTranscript)
                .into(),
        ],
    };
    left.push(
        row![
            text("Conversation").size(15).font(semibold()),
            Space::new().width(Length::Fill),
            row(header_controls).spacing(8),
        ]
        .spacing(8)
        .align_y(iced::Alignment::Center)
        .into(),
    );
    left.push(transcript_panel.into());
    let left_col = column(left).spacing(SP_SM).width(Length::Fill).height(Length::Fill);

    // ---------- settings sidebar ----------
    let profile_labels: Vec<String> = state.profiles.iter().map(profile_label).collect();
    let voice_labels: Vec<String> = profile.voices.iter().map(voice_label).collect();
    let selected_profile = profile_labels.get(state.profile_idx).cloned();
    let selected_voice = profile.voices.get(state.voice_idx).map(voice_label);

    // Phosphor icon glyphs (private-use codepoints).
    const I_GEARN: char = '\u{e270}';
    const I_X: char = '\u{e4f6}';
    const I_SLIDERS: char = '\u{e434}';
    const I_BOLT: char = '\u{e2de}';
    const I_CPU: char = '\u{e610}';
    const I_SPEAKER: char = '\u{e44a}';
    const I_SPEAKER_LOW: char = '\u{e44c}';
    const I_CHAT: char = '\u{e16e}';
    const I_MIC: char = '\u{e326}';
    const I_DOWNLOAD: char = '\u{e20c}';
    const I_SHIELD: char = '\u{e40c}';
    const I_PLAY: char = '\u{e3d0}';
    const I_CARED: char = '\u{e13a}';
    const I_CUBE: char = '\u{e1da}';
    const I_WAVE: char = '\u{e802}';
    const I_BOOK: char = '\u{e8f2}';
    const I_GAUGE: char = '\u{e628}';

    let icon = |cp: char, size: f32, color: Color| {
        text(cp.to_string())
            .size(size)
            .font(iced::Font {
                family: iced::font::Family::Name("Phosphor"),
                ..iced::Font::default()
            })
            .color(color)
    };
    let purple = sp_color(SP_PURPLE.0, SP_PURPLE.1, SP_PURPLE.2);
    let lavender = sp_color(SP_LAVENDER.0, SP_LAVENDER.1, SP_LAVENDER.2);
    let muted = sp_color(SP_MUTED.0, SP_MUTED.1, SP_MUTED.2);
    let _ = lavender;
    let tab_button = |label: &'static str,
                      glyph: char,
                      active: bool,
                      msg: Message| {
        button(
            row![
                icon(glyph, 16.0, if active { Color::WHITE } else { muted }),
                text(label).size(14).font(semibold()).color(if active {
                    Color::WHITE
                } else {
                    muted
                }),
            ]
            .spacing(8),
        )
        .width(Length::Fill)
        .padding([10, 0])
        .style(move |_, _status| iced::widget::button::Style {
            background: Some(iced::Background::Color(if active {
                purple
            } else {
                Color::TRANSPARENT
            })),
            text_color: if active { Color::WHITE } else { muted },
            border: iced::Border::default().rounded(10),
            shadow: iced::Shadow::default(),
            snap: true,
        })
        .on_press(msg)
    };

    let llm_labels: Vec<String> = state.llm_files.iter().map(|f| llm_label(f)).collect();
    let input_labels = device_labels("Default Microphone", &state.input_names);
    let output_labels = device_labels("Default Speakers", &state.output_names);

    let mut content: Vec<Element<'_, Message>> = Vec::new();
    if state.settings_tab == 0 {
        // ---------- AI Model ----------
        content.push(section_card(
            I_CPU,
            "AI Model",
            "Choose your models",
            vec![
                row![
                    labeled_field(
                        "LLM Model",
                        pick_list(
                            llm_labels.clone(),
                            llm_labels.get(state.llm_idx).cloned(),
                            Message::LlmChosen,
                        )
                        .style(app_pick_style)
                        .width(Length::Fill)
                        .into(),
                    ),
                    labeled_field(
                        "TTS Model",
                        pick_list(profile_labels, selected_profile, Message::ProfileChosen)
                            .style(app_pick_style)
                            .width(Length::Fill)
                            .into(),
                    ),
                ]
                .spacing(12)
                .into(),
            ],
        ));
        // ---------- Voice ----------
        content.push(section_card(
            I_SPEAKER,
            "Voice",
            "Select a voice and adjust volume",
            vec![
                row![
                    labeled_field(
                        "Voice",
                        pick_list(voice_labels, selected_voice, Message::VoiceChosen)
                            .style(app_pick_style)
                            .width(Length::Fill)
                            .into(),
                    ),
                    button(
                        row![
                            icon(I_PLAY, 14.0, Color::WHITE),
                            text(if state.previewing { "Playing…" } else { "Preview" })
                                .size(14)
                                .color(Color::WHITE),
                        ]
                        .spacing(8),
                    )
                    .style(app_button_style)
                    .on_press(Message::PreviewVoice),
                ]
                .spacing(12)
                .align_y(iced::Alignment::End)
                .into(),
                row![
                    icon(I_SPEAKER_LOW, 18.0, muted),
                    slider(0.0f32..=100.0f32, state.volume as f32, Message::VolumeChanged)
                        .step(1.0f32)
                        .style(app_slider_style),
                    text(format!("{}%", state.volume)).size(13),
                ]
                .spacing(8)
                .align_y(iced::Alignment::Center)
                .into(),
            ],
        ));
        // ---------- Conversation ----------
        content.push(section_card(
            I_CHAT,
            "Conversation",
            "Conversation behavior",
            vec![
                labeled_field(
                    "Mode",
                    pick_list(
                        MODE_LABELS.iter().map(|l| l.to_string()).collect::<Vec<_>>(),
                        Some(MODE_LABELS[state.mode_idx].to_string()),
                        Message::ModeChosen,
                    )
                    .style(app_pick_style)
                    .width(Length::Fill)
                    .into(),
                ),
                column![
                    checkbox(state.auto_listen)
                        .label("Auto-listen after reply")
                        .on_toggle(Message::AutoListenChanged),
                    text("Automatically start listening after the AI finishes speaking.")
                        .size(12)
                        .color(muted),
                ]
                .spacing(4)
                .into(),
            ],
        ));
        // ---------- Performance ----------
        let rtf_v = profile
            .rtf_vulkan
            .map(|v| format!("{v:.2}"))
            .unwrap_or_else(|| "-".to_string());
        let rtf_c = profile
            .rtf_cpu
            .map(|v| format!("{v:.2}"))
            .unwrap_or_else(|| "-".to_string());
        let backend_picker: Element<'_, Message> = pick_list(
            vec![backend_label(0), backend_label(1)],
            Some(backend_label(state.backend_idx)),
            Message::BackendChosen,
        )
        .style(app_pick_style)
        .width(190)
        .into();
        content.push(section_card(
            I_BOLT,
            "Performance",
            "Optimize for your device",
            vec![
                row![
                    text("Backend").size(13),
                    Space::new().width(Length::Fill),
                    backend_picker,
                ]
                .spacing(8)
                .align_y(iced::Alignment::Center)
                .into(),
                row![
                    text("●").size(10).color(sp_color(SP_GREEN.0, SP_GREEN.1, SP_GREEN.2)),
                    text(format!("RTF {rtf_v} Vulkan · {rtf_c} CPU"))
                        .size(12)
                        .color(muted),
                ]
                .spacing(8)
                .into(),
            ],
        ));
        // ---------- Audio ----------
        let input_picker: Element<'_, Message> = pick_list(
            input_labels.clone(),
            input_labels.get(state.input_idx).cloned(),
            Message::InputChosen,
        )
        .style(app_pick_style)
        .width(190)
        .into();
        let output_picker: Element<'_, Message> = pick_list(
            output_labels.clone(),
            output_labels.get(state.output_idx).cloned(),
            Message::OutputChosen,
        )
        .style(app_pick_style)
        .width(190)
        .into();
        content.push(section_card(
            I_MIC,
            "Audio",
            "Devices and input settings",
            vec![
                row![
                    text("Input Device").size(13),
                    Space::new().width(Length::Fill),
                    input_picker,
                ]
                .spacing(8)
                .align_y(iced::Alignment::Center)
                .into(),
                row![
                    text("Output Device").size(13),
                    Space::new().width(Length::Fill),
                    output_picker,
                ]
                .spacing(8)
                .align_y(iced::Alignment::Center)
                .into(),
                row![
                    button(
                        row![
                            icon(I_WAVE, 16.0, lavender),
                            text(if state.mic_on { "Stop test" } else { "Test microphone" })
                                .size(13),
                        ]
                        .spacing(8),
                    )
                    .style(app_button_style)
                    .on_press(Message::ToggleMic)
                    .width(Length::Fill),
                    button(
                        row![
                            icon(I_PLAY, 14.0, lavender),
                            text("Test speakers").size(13),
                        ]
                        .spacing(8),
                    )
                    .style(app_button_style)
                    .on_press(Message::PreviewVoice)
                    .width(Length::Fill),
                ]
                .spacing(12)
                .into(),
            ],
        ));
        // ---------- Downloads ----------
        let voices_installed =
            models_root().join(&profile.model_file).exists();
        let dl_status = if !state.download_status.is_empty() {
            state.download_status.clone()
        } else if voices_installed {
            "~3.4 GiB · Installed".to_string()
        } else {
            "~3.4 GiB · Not installed".to_string()
        };
        content.push(section_card(
            I_DOWNLOAD,
            "Downloads",
            "Manage models and voices",
            vec![row![
                icon_badge(I_CUBE),
                column![
                    text("Default voices").size(14).font(semibold()),
                    text(dl_status).size(12).color(muted),
                ]
                .spacing(2),
                Space::new().width(Length::Fill),
                button(
                    row![
                        icon(I_DOWNLOAD, 15.0, Color::WHITE),
                        text("Download").size(14).color(Color::WHITE),
                    ]
                    .spacing(8),
                )
                .style(|_, _status| iced::widget::button::Style {
                    background: Some(iced::Background::Gradient(
                        iced::gradient::Gradient::Linear(
                            iced::gradient::Linear::new(iced::Radians::PI / 4.0)
                                .add_stop(
                                    0.0,
                                    sp_color(SP_PURPLE.0, SP_PURPLE.1, SP_PURPLE.2),
                                )
                                .add_stop(1.0, sp_color(SP_BLUE.0, SP_BLUE.1, SP_BLUE.2)),
                        ),
                    )),
                    text_color: Color::WHITE,
                    border: iced::Border::default().rounded(10),
                    shadow: iced::Shadow::default(),
                    snap: true,
                })
                .on_press(Message::DownloadModels),
            ]
            .spacing(12)
            .align_y(iced::Alignment::Center)
            .into()],
        ));
        // ---------- Local processing ----------
        content.push(
            button(
                row![
                    container(icon(I_SHIELD, 22.0, sp_color(SP_GREEN.0, SP_GREEN.1, SP_GREEN.2)))
                        .padding([7, 9])
                        .style(|_| container::Style {
                            background: Some(iced::Background::Color(Color::from_rgba8(
                                SP_GREEN.0, SP_GREEN.1, SP_GREEN.2, 0.16,
                            ))),
                            border: iced::Border::default().rounded(10),
                            ..container::Style::default()
                        }),
                    column![
                        text("Local Processing").size(15).font(semibold()),
                        text("Your data stays on this device.")
                            .size(12)
                            .color(muted),
                    ]
                    .spacing(2),
                    Space::new().width(Length::Fill),
                    icon(I_CARED, 18.0, muted),
                ]
                .spacing(12)
                .align_y(iced::Alignment::Center),
            )
            .style(|_, _status| iced::widget::button::Style {
                background: Some(iced::Background::Color(sp_color(
                    SP_SURFACE.0, SP_SURFACE.1, SP_SURFACE.2,
                ))),
                text_color: sp_color(241, 240, 250),
                border: iced::Border::default()
                    .rounded(16)
                    .color(sp_color(SP_BORDER.0, SP_BORDER.1, SP_BORDER.2))
                    .width(1),
                shadow: iced::Shadow::default(),
                snap: true,
            })
            .padding(16)
            .width(Length::Fill)
            .on_press(Message::LocalInfoPressed)
            .into(),
        );
    } else {
        // ---------- Advanced tab ----------
        let turn_count = state
            .transcript
            .iter()
            .filter(|l| matches!(l, Line::User(..)))
            .count();
        let tip_count = state
            .transcript
            .iter()
            .filter(|l| matches!(l, Line::Correction(..)))
            .count();
        content.push(section_card(
            I_GAUGE,
            "Session",
            "This conversation so far",
            vec![text(format!("{turn_count} turns · {tip_count} tips"))
                .size(14)
                .into()],
        ));
        let mut vocab_content: Vec<Element<'_, Message>> = Vec::new();
        if state.vocab.is_empty() {
            vocab_content.push(
                text("No words yet.").size(12).color(muted).into(),
            );
        } else {
            for word in state.vocab.iter().rev().take(12) {
                vocab_content.push(
                    text(word.as_str())
                        .size(13)
                        .color(lavender)
                        .into(),
                );
            }
        }
        content.push(section_card(
            I_BOOK,
            "Vocabulary",
            "Words from gentle corrections",
            vocab_content,
        ));
        content.push(section_card(
            I_DOWNLOAD,
            "History",
            "Saved conversations",
            {
                let mut items: Vec<Element<'_, Message>> = Vec::new();
                if state.history_files.is_empty() {
                    items.push(text("No saved conversations yet.").size(12).color(muted).into());
                } else {
                    for name in state.history_files.iter().take(6) {
                        items.push(
                            button(text(name.as_str()).size(12))
                                .style(app_button_style)
                                .on_press(Message::LoadHistory(name.clone()))
                                .width(Length::Fill)
                                .into(),
                        );
                    }
                }
                items
            },
        ));
    }

    let mut side: Vec<Element<'_, Message>> = Vec::new();
    side.push(
        row![
            container(icon(I_GEARN, 22.0, lavender))
                .padding([8, 10])
                .style(|_| container::Style {
                    background: Some(iced::Background::Color(sp_color(
                        SP_PURPLE.0, SP_PURPLE.1, SP_PURPLE.2,
                    ))),
                    border: iced::Border::default().rounded(50),
                    ..container::Style::default()
                }),
            text("Settings").size(20).font(semibold()),
            Space::new().width(Length::Fill),
            button(icon(I_X, 16.0, muted))
                .style(|_, _status| iced::widget::button::Style {
                    background: None,
                    text_color: sp_color(SP_MUTED.0, SP_MUTED.1, SP_MUTED.2),
                    border: iced::Border::default().rounded(8),
                    shadow: iced::Shadow::default(),
                    snap: true,
                })
                .on_press(Message::ToggleSettings),
        ]
        .spacing(12)
        .align_y(iced::Alignment::Center)
        .into(),
    );
    side.push(
        container(
            row![
                tab_button("General", I_SLIDERS, state.settings_tab == 0, Message::SettingsTab(0)),
                tab_button("Advanced", I_BOLT, state.settings_tab == 1, Message::SettingsTab(1)),
            ]
            .spacing(4),
        )
        .padding(4)
        .style(|_| container::Style {
            background: Some(iced::Background::Color(sp_color(
                SP_ELEVATED.0, SP_ELEVATED.1, SP_ELEVATED.2,
            ))),
            border: iced::Border::default().rounded(12),
            ..container::Style::default()
        })
        .into(),
    );
    side.push(
        scrollable(column(content).spacing(14))
            .height(Length::Fill)
            .into(),
    );

    let sidebar = container(column(side).spacing(SP_MD).padding(SP_MD))
        .style(|_| surface_style())
        .width(340)
        .height(Length::Fill);

    // ---------- bottom bar ----------
    let bottom_text: &str = match &state.notice {
        Some((msg, _)) => msg.as_str(),
        None => match &state.status {
        Status::Error(_) => "Model initialization failed",
        Status::Loading => "Loading model…",
        Status::Listening => "Microphone active",
        Status::Idle => {
            if state.playing.load(Ordering::SeqCst) {
                "AI speaking"
            } else if state.engine_built {
                "Ready"
            } else {
                "Ready — tap Talk to load models"
            }
        }
        }
    };
    let bottom_bar = row![
        text("●").size(12).color(dot),
        text(bottom_text).size(13),
    ]
    .spacing(8)
    .align_y(iced::Alignment::Center)
    .padding(8);

    // ---------- assemble ----------
    let anim = state.sidebar_anim.clamp(0.0, 1.0);
    let eased = anim * anim * (3.0 - 2.0 * anim);
    let side_w = 340.0 * eased;
    let main_row = if eased > 0.02 {
        row![left_col, sidebar.width(side_w.round())].spacing(12)
    } else {
        row![left_col].spacing(12)
    };

    column![top_bar, main_row, bottom_bar]
        .spacing(SP_SM)
        .padding(SP_MD)
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

static MODELS_ROOT: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

pub fn models_root() -> PathBuf {
    MODELS_ROOT
        .get()
        .cloned()
        .unwrap_or_else(|| PathBuf::from("spikes"))
}

pub fn run(models_root: PathBuf) -> Result<(), String> {
    let _ = MODELS_ROOT.set(models_root);
    #[cfg(feature = "mic")]
    crate::audio::set_playback_volume(80);
    iced::application(
        || (AppState::default(), Task::none()),
        update,
        view,
    )
    .default_font(ui_font(iced::font::Weight::Normal))
    .font(include_bytes!("../../assets/fonts/InterVariable.ttf"))
    .font(include_bytes!("../../assets/fonts/NotoSansBengaliVariable.ttf"))
    .font(include_bytes!("../../assets/fonts/Phosphor.ttf"))
    .theme(|_: &AppState| {
        Theme::custom(
            "speaking-partner",
            iced::theme::Palette {
                background: sp_color(16, 17, 27),
                text: sp_color(241, 240, 250),
                primary: sp_color(SP_PURPLE.0, SP_PURPLE.1, SP_PURPLE.2),
                success: sp_color(SP_GREEN.0, SP_GREEN.1, SP_GREEN.2),
                warning: sp_color(240, 180, 80),
                danger: sp_color(SP_RED.0, SP_RED.1, SP_RED.2),
            },
        )
    })
    .subscription(subscription)
    .title(|_: &AppState| "AI Speaking Partner".to_string())
    .window(iced::window::Settings {
        size: iced::Size::new(1220.0, 800.0),
        min_size: Some(iced::Size::new(900.0, 620.0)),
        ..iced::window::Settings::default()
    })
    .run()
    .map_err(|e| format!("iced run failed: {e}"))
}

// Keep AccentProfile referenced for future accent-profile UI wiring.
#[allow(dead_code)]
fn _accent_anchor(_: AccentProfile) {}
