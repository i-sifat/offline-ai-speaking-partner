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
use iced::widget::{button, column, container, pick_list, row, scrollable, text, Space};
use iced::{mouse, Color, Rectangle, Renderer, Theme};
use iced::{Element, Length, Subscription, Task};
use speaking_partner_core::config::AccentProfile;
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

impl Status {
    fn label(&self) -> String {
        match self {
            Status::Idle => "Tap Talk to start".to_string(),
            Status::Loading => "Getting ready…".to_string(),
            Status::Listening => "Listening…".to_string(),
            Status::Error(e) => format!("Something went wrong: {e}"),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Line {
    User(String),
    Partner(String),
    Correction(String),
    Note(String),
}

enum WorkerCmd {
    Build(
        EngineOptions,
        Arc<AtomicBool>,
        Arc<AtomicBool>,
    ),
    Audio(Vec<f32>),
    SetVoice(String),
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
        Self {
            status: Status::Idle,
            transcript: Vec::new(),
            profiles,
            profile_idx,
            voice_idx: 0,
            backend_idx: 0,
            show_settings: false,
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
                    self.transcript.push(Line::User(text));
                }
                SessionEvent::SentenceSpoken { text } => {
                    self.transcript.push(Line::Partner(text));
                }
                SessionEvent::CorrectionSuggested { correction } => {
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
                        state.download_status = msg.clone();
                        state.transcript.push(Line::Note(msg));
                        state.cap_transcript();
                        if state.status == Status::Error(String::new()) {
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
                .position(|p| label.starts_with(&p.id))
            {
                state.profile_idx = idx;
                state.voice_idx = 0;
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
                .position(|v| label.starts_with(&v.id))
            {
                state.voice_idx = idx;
                state.send(WorkerCmd::SetVoice(state.current_voice_id()));
            }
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
        while mic_flag.load(Ordering::SeqCst) {
            let segment = cap.next_turn_until(30, &mic_flag);
            if segment.is_empty() {
                continue;
            }
            if cmd_tx.send(WorkerCmd::Audio(segment)).is_err() {
                break;
            }
        }
    });
}

fn subscription(state: &AppState) -> Subscription<Message> {
    // Low-power polling: 100 ms while a conversation/download is
    // active (orb animation + progress), 500 ms when idle so the
    // window does not wake the CPU 10x/s doing nothing.
    let ms = if state.mic_on || state.pending_turn || !state.download_status.is_empty() {
        100
    } else {
        500
    };
    iced::time::every(std::time::Duration::from_millis(ms)).map(|_| Message::Poll)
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
            OrbMode::Idle => ((0.42, 0.44, 0.72), 0.04 * (0.5 + 0.5 * (t * 0.25).sin()), 0.25),
            OrbMode::Listening => ((1.0, 0.62, 0.28), (self.level as f64 * 0.9), 0.8),
            OrbMode::Thinking => ((0.32, 0.52, 1.0), 0.06 * (0.5 + 0.5 * (t * 0.6).sin()), 0.6),
            OrbMode::Speaking => ((0.58, 0.42, 1.0), 0.10 * (0.5 + 0.5 * (t * 2.0).sin()) + self.level as f64 * 0.2, 2.0),
            OrbMode::Error => ((0.95, 0.35, 0.35), 0.0, 0.0),
        };
        let r = base_r * (1.0 + pulse as f32);
        let col = |a: f32| Color {
            r: rgb.0,
            g: rgb.1,
            b: rgb.2,
            a,
        };
        // Outer glow layers.
        for (scale, alpha) in [(1.65f32, 0.05f32), (1.35, 0.10), (1.15, 0.16)] {
            frame.fill(&Path::circle(center, r * scale), col(alpha));
        }
        // Three orbiting blobs (out-of-phase drift, ChatGPT-orb style).
        for i in 0..3 {
            let ang = t * 0.05 * speed + (i as f64) * 2.094;
            let off = iced::Vector::new(
                (ang.cos() * (r as f64 * 0.45)) as f32,
                (ang.sin() * (r as f64 * 0.45)) as f32,
            );
            let c = center + off;
            frame.fill(&Path::circle(c, r * 0.62), col(0.55));
        }
        // Core.
        frame.fill(&Path::circle(center, r * 0.72), col(0.92));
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
                let lvl = state.mic_level.load(Ordering::SeqCst) as f32 / 1000.0;
                (OrbMode::Listening, lvl.clamp(0.0, 0.8))
            }
        }
        Status::Idle => {
            if state.playing.load(Ordering::SeqCst) {
                (OrbMode::Speaking, 0.35)
            } else {
                (OrbMode::Idle, 0.0)
            }
        }
    }
}

fn view(state: &AppState) -> Element<'_, Message> {
    let profile = state.current_profile();
    let (mode, level) = orb_mode(state);
    // While the worker is speaking, the orb pulses with playback
    // state; while listening it follows the real mic level.
    let (mode, level) = if state.playing.load(Ordering::SeqCst) {
        (OrbMode::Speaking, level.max(0.3))
    } else {
        (mode, level)
    };

    let mut lines: Vec<Element<'_, Message>> = Vec::new();
    if state.transcript.is_empty() {
        lines.push(
            text("Tap Talk and speak naturally.\nCorrections will appear quietly under the reply.")
                .size(14)
                .into(),
        );
    }
    for line in &state.transcript {
        match line {
            Line::User(t) => lines.push(text(format!("You:  {t}")).size(15).into()),
            Line::Partner(t) => lines.push(text(format!("Partner:  {t}")).size(15).into()),
            Line::Correction(t) => lines.push(text(format!("Tip: {t}")).size(12).into()),
            Line::Note(t) => lines.push(text(t.clone()).size(12).into()),
        }
    }

    let mut content: Vec<Element<'_, Message>> = Vec::new();
    content.push(
        row![
            text("Speaking Partner").size(20),
            Space::new().width(Length::Fill),
            button(if state.show_settings {
                "Hide voices"
            } else {
                "Voices"
            })
            .on_press(Message::ToggleSettings),
        ]
        .spacing(8)
        .into(),
    );
    content.push(
        container(text(state.status.label()).size(14))
            .center_x(Length::Fill)
            .into(),
    );
    if !state.download_status.is_empty() {
        content.push(
            container(text(state.download_status.clone()).size(12))
                .center_x(Length::Fill)
                .into(),
        );
    }
    content.push(
        Canvas::new(OrbProgram {
            mode,
            level,
            tick: state.tick,
        })
        .width(Length::Fill)
        .height(220)
        .into(),
    );
    content.push(
        Canvas::new(WaveProgram {
            levels: state.wave.clone(),
            active: state.mic_on,
        })
        .width(Length::Fill)
        .height(56)
        .into(),
    );
    content.push(
        scrollable(column(lines).spacing(8).padding(8))
            .height(Length::Fill)
            .width(Length::Fill)
            .into(),
    );
    content.push(
        container(
            button(text(if state.mic_on { "Stop" } else { "Talk" }).size(22))
                .padding([16, 52])
                .on_press(Message::ToggleMic),
        )
        .center_x(Length::Fill)
        .into(),
    );

    if state.show_settings {
        let profile_labels: Vec<String> = state
            .profiles
            .iter()
            .map(|p| {
                let rtf = p
                    .rtf_vulkan
                    .map(|v| format!("{v:.2}"))
                    .unwrap_or_else(|| "-".to_string());
                format!("{} (RTF {})", p.id, rtf)
            })
            .collect();
        let voice_labels: Vec<String> = profile
            .voices
            .iter()
            .map(|v| format!("{} — {}", v.id, v.label))
            .collect();
        let selected_profile = profile_labels.get(state.profile_idx).cloned();
        let selected_voice = profile
            .voices
            .get(state.voice_idx)
            .map(|v| format!("{} — {}", v.id, v.label));
        content.push(
            column![
                text("Text-to-speech model").size(14),
                pick_list(profile_labels, selected_profile, Message::ProfileChosen),
                text("Voice").size(14),
                pick_list(voice_labels, selected_voice, Message::VoiceChosen),
                text("Backend").size(14),
                pick_list(
                    vec![backend_label(0), backend_label(1)],
                    Some(backend_label(state.backend_idx)),
                    Message::BackendChosen,
                ),
                text(format!(
                    "Speed (RTF, lower is faster): Vulkan {} · CPU {}",
                    profile
                        .rtf_vulkan
                        .map(|v| v.to_string())
                        .unwrap_or_else(|| "-".to_string()),
                    profile
                        .rtf_cpu
                        .map(|v| v.to_string())
                        .unwrap_or_else(|| "-".to_string())
                ))
                .size(12),
                button("Download default voices (one-time, ~3.4 GiB)")
                    .on_press(Message::DownloadModels),
                text("Downloads LLM + ASR + default voice into the models folder, verified by SHA-256.")
                    .size(12),
            ]
            .spacing(6)
            .into(),
        );
    }

    column(content).spacing(10).padding(16).width(Length::Fill).into()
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
    iced::application(
        || (AppState::default(), Task::none()),
        update,
        view,
    )
    .subscription(subscription)
    .window_size((680.0, 780.0))
    .run()
    .map_err(|e| format!("iced run failed: {e}"))
}

// Keep AccentProfile referenced for future accent-profile UI wiring.
#[allow(dead_code)]
fn _accent_anchor(_: AccentProfile) {}
