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
use iced::widget::{button, checkbox, column, container, pick_list, row, scrollable, slider, text, text_input, Space};
use iced::{mouse, Color, Rectangle, Renderer, Theme};
use iced::{Element, Length, Subscription, Task};
mod settings;

use speaking_partner_core::config::{AccentProfile, ConversationMode};

use crate::theme::{app_button_style, app_pick_style, app_scroll_style, app_slider_style, card_style};
use crate::theme::panel_style as surface_style;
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

/// ~30 seconds of speech so a voice can really be judged.
const PREVIEW_TEXT: &str = "Hello! This is a longer voice preview, so you can really hear how this voice sounds in conversation. Welcome to Speaking Partner, your offline English practice buddy. Take your time, speak naturally, and do not worry about making mistakes. I will listen carefully, answer you out loud, and quietly share a tip whenever it helps you sound more natural. Ready when you are. Whenever you are ready, tap the Talk button and say hello!";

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
        // Long driver names would push the dropdown menu past
        // the window edge; truncate for display (selection is
        // by index, so the real name is untouched).
        let shown = if n.chars().count() > 26 {
            format!("{}…", n.chars().take(25).collect::<String>())
        } else {
            n.clone()
        };
        if !labels.contains(&shown) {
            labels.push(shown);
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
    /// Speak the given text with the current voice (voice-picker
    /// preview and per-message replay share this path).
    PreviewText(String, EngineOptions, Arc<AtomicBool>, Arc<AtomicBool>),
    /// One typed conversation turn (no mic involved).
    TextTurn(String, EngineOptions, Arc<AtomicBool>, Arc<AtomicBool>),
    /// Write the last reply's captured audio to a WAV file.
    SaveLastAudioTo(PathBuf),
    /// Synthesize this text (without playing it) and save to a WAV.
    SaveReplyAudio(
        String,
        PathBuf,
        EngineOptions,
        Arc<AtomicBool>,
        Arc<AtomicBool>,
    ),
    StopPreview(Arc<AtomicBool>),
    /// Mic thread stopped itself (auto-listen off): sync the UI.
    MicStopped,
    SetMode(ConversationMode),
    /// Download a model set ("minimal", "tinyasr", ...) into the root.
    Download(std::path::PathBuf, String),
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
    /// One session event streamed live from the worker while
    /// a turn is generating (token deltas arrive one by one).
    LiveEvent(SessionEvent),
    /// Engines were built outside the Talk flow (typed turn or
    /// preview): mark built without the "Ready" transcript note.
    EngineReady,
    NoticeLine(String),
    MicStopped,
}

/// User preferences persisted between runs (JSON in the
/// user config dir). Loaded at startup, saved (debounced)
/// after any settings change. See `save_persisted`.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct PersistedSettings {
    llm_model: Option<String>,
    tts_profile: Option<String>,
    voice_id: Option<String>,
    volume: u32,
    auto_listen: bool,
    backend_idx: usize,
    mode_idx: usize,
    input_device: Option<String>,
    output_device: Option<String>,
    settings_tab: u8,
    temperature: f32,
    top_k: u32,
    ctx_len: u32,
    debug_logging: bool,
    /// 0 = Moonshine (audio.cpp), 1 = TinyASR (CPU).
    #[serde(default)]
    asr_engine_idx: usize,
}

impl Default for PersistedSettings {
    fn default() -> Self {
        Self {
            llm_model: None,
            tts_profile: None,
            voice_id: None,
            volume: 80,
            auto_listen: true,
            backend_idx: 0,
            mode_idx: 0,
            input_device: None,
            output_device: None,
            settings_tab: 0,
            temperature: 0.7,
            top_k: 40,
            ctx_len: 4096,
            debug_logging: false,
            asr_engine_idx: 0,
        }
    }
}

fn persisted_path() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty())
        .or_else(|| {
            std::env::var_os("HOME")
                .map(|h| PathBuf::from(h).join(".config"))
        })
        .unwrap_or_else(|| PathBuf::from(".config"));
    base.join("speaking-partner").join("settings.json")
}

fn load_persisted() -> PersistedSettings {
    std::fs::read_to_string(persisted_path())
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn save_persisted(state: &AppState) {
    let data = PersistedSettings {
        llm_model: state.llm_files.get(state.llm_idx).cloned(),
        tts_profile: Some(state.current_profile().id.clone()),
        voice_id: Some(state.current_voice_id()),
        volume: state.volume,
        auto_listen: state.auto_listen,
        backend_idx: state.backend_idx,
        mode_idx: state.mode_idx,
        input_device: if state.input_idx == 0 {
            None
        } else {
            state.input_names.get(state.input_idx - 1).cloned()
        },
        output_device: if state.output_idx == 0 {
            None
        } else {
            state.output_names.get(state.output_idx - 1).cloned()
        },
        settings_tab: state.settings_tab,
        temperature: state.temperature,
        top_k: state.top_k,
        ctx_len: state.ctx_len,
        debug_logging: state.debug_logging,
        asr_engine_idx: state.asr_engine_idx,
    };
    let path = persisted_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(text) = serde_json::to_string_pretty(&data) {
        let _ = std::fs::write(&path, text);
    }
}

/// What a save prompt writes: the last captured reply, or a
/// specific AI message re-synthesized for the file.
#[derive(Debug, Clone)]
enum SaveTarget {
    LastAudio,
    Message(String),
}

#[derive(Debug, Clone)]
struct SavePrompt {
    filename: String,
    folder_idx: usize,
    target: SaveTarget,
}

fn save_folders() -> Vec<(String, PathBuf)> {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    vec![
        ("Downloads".to_string(), downloads_dir()),
        ("Home".to_string(), home.clone()),
        ("Documents".to_string(), home.join("Documents")),
    ]
}

fn suggested_filename(text: &str) -> String {
    let mut slug = String::new();
    for word in text.split_whitespace().take(5) {
        let clean: String = word
            .chars()
            .filter(|c| c.is_alphanumeric())
            .collect::<String>()
            .to_lowercase();
        if !clean.is_empty() {
            if !slug.is_empty() {
                slug.push('-');
            }
            slug.push_str(&clean);
        }
        if slug.len() >= 36 {
            break;
        }
    }
    if slug.is_empty() {
        slug = "reply".to_string();
    }
    format!("{}.wav", &slug[..slug.len().min(40)])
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
    temperature: f32,
    top_k: u32,
    ctx_len: u32,
    debug_logging: bool,
    /// 0 = Moonshine (audio.cpp), 1 = TinyASR (CPU).
    asr_engine_idx: usize,
    /// Backend switch waiting for confirmation (mic live).
    pending_backend: Option<usize>,
    settings_dirty: bool,
    last_save: std::time::Instant,
    /// Formatted generation stats per AI line (transcript
    /// index), shown as a muted footer on the card.
    turn_stats: std::collections::HashMap<usize, String>,
    pending_stats: Option<(usize, f64)>,
    /// Transcript index of the AI line currently streaming
    /// (created by the first ReplyDelta, filled in place).
    ai_line_idx: Option<usize>,
    /// Typed-message composer contents.
    draft: String,
    /// A typed user line was echoed into the transcript before
    /// the worker confirms it; swallow the duplicate
    /// FinalTranscript when it arrives.
    echo_pending: bool,
    /// Voice page forced on (mic tap): the big orb stays even
    /// though a conversation exists. Sending text clears it,
    /// dropping back to the compact messenger layout.
    force_voice: bool,
    /// Open save-audio prompt, if any.
    save_prompt: Option<SavePrompt>,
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
        let persisted = load_persisted();
        let profiles = tts_profiles();
        let profile_idx = persisted
            .tts_profile
            .as_deref()
            .and_then(|id| profiles.iter().position(|p| p.id == id))
            .or_else(|| profiles.iter().position(|p| p.id == "supertonic_gguf"))
            .unwrap_or(0);
        // Bounded channels: a fast mic producer must not queue
        // unbounded audio ahead of a slow worker (RAM growth).
        let (cmd_tx, cmd_rx) = mpsc::sync_channel::<WorkerCmd>(16);
        let (event_tx, event_rx) = mpsc::sync_channel::<UiEvent>(64);
        std::thread::spawn(move || worker_loop(cmd_rx, event_tx));
        let voice_idx = persisted
            .voice_id
            .as_deref()
            .and_then(|id| {
                profiles[profile_idx]
                    .voices
                    .iter()
                    .position(|v| v.id == id)
            })
            .or_else(|| {
                profiles[profile_idx]
                    .voices
                    .iter()
                    .position(|v| v.id == profiles[profile_idx].default_voice)
            })
            .unwrap_or(0);
        let llm_files = scan_llms(&models_root());
        let llm_idx = persisted
            .llm_model
            .as_deref()
            .and_then(|f| llm_files.iter().position(|x| x == f))
            .or_else(|| llm_files.iter().position(|x| x == LLM_CATALOG[0]))
            .unwrap_or(0);
        #[cfg(feature = "mic")]
        {
            crate::audio::set_input_device(persisted.input_device.clone());
            crate::audio::set_output_device(persisted.output_device.clone());
        }
        if persisted.debug_logging {
            std::env::set_var("SPEAKING_PARTNER_DEBUG", "1");
        }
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
            input_idx: persisted
                .input_device
                .as_deref()
                .and_then(|n| {
                    crate::audio::input_device_names()
                        .iter()
                        .position(|d| d == n)
                        .map(|i| i + 1)
                })
                .unwrap_or(0),
            output_idx: persisted
                .output_device
                .as_deref()
                .and_then(|n| {
                    crate::audio::output_device_names()
                        .iter()
                        .position(|d| d == n)
                        .map(|i| i + 1)
                })
                .unwrap_or(0),
            auto_listen: persisted.auto_listen,
            auto_listen_flag: Arc::new(AtomicBool::new(persisted.auto_listen)),
            clear_phase: 0,
            clear_started: std::time::Instant::now(),
            notice: None,
            settings_tab: 0,
            previewing: false,
            mode_idx: 0,
            vocab: Vec::new(),
            history_files: scan_history(),
            llm_files,
            llm_idx,
            temperature: if persisted.temperature > 0.0 {
                persisted.temperature
            } else {
                0.7
            },
            top_k: if persisted.top_k == 0 { 40 } else { persisted.top_k },
            ctx_len: if persisted.ctx_len == 0 {
                4096
            } else {
                persisted.ctx_len
            },
            debug_logging: persisted.debug_logging,
            asr_engine_idx: persisted.asr_engine_idx.min(1),
            pending_backend: None,
            settings_dirty: false,
            last_save: std::time::Instant::now(),
            turn_stats: std::collections::HashMap::new(),
            pending_stats: None,
            ai_line_idx: None,
            draft: String::new(),
            echo_pending: false,
            force_voice: false,
            save_prompt: None,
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
            asr_engine: if self.asr_engine_idx == 1 {
                "tinyasr".to_string()
            } else {
                "audiocpp".to_string()
            },
            temperature: self.temperature,
            top_k: self.top_k as i32,
            ctx_len: self.ctx_len,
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
            self.turn_stats = self
                .turn_stats
                .drain()
                .filter_map(|(k, v)| k.checked_sub(drop_n).map(|nk| (nk, v)))
                .collect();
            if let Some(idx) = self.ai_line_idx {
                self.ai_line_idx = idx.checked_sub(drop_n);
            }
        }
    }

    /// Live token delta: grow (or create) the current turn's
    /// single AI line in place, ChatGPT-style.
    fn stream_delta(&mut self, text_so_far: String) {
        self.pending_turn = true;
        match self.ai_line_idx {
            Some(i) if matches!(self.transcript.get(i), Some(Line::Partner(..))) => {
                if let Some(Line::Partner(t, _)) = self.transcript.get_mut(i) {
                    *t = text_so_far;
                }
            }
            _ => {
                self.transcript.push(Line::Partner(text_so_far, now_label()));
                self.ai_line_idx = Some(self.transcript.len() - 1);
            }
        }
    }

    fn apply_events(&mut self, events: Vec<SessionEvent>) {
        let mut saw_error = false;
        for event in events {
            match event {
                SessionEvent::ReplyDelta { text_so_far } => {
                    self.stream_delta(text_so_far);
                }
                SessionEvent::TurnStats { tokens, gen_secs } => {
                    self.pending_stats = Some((tokens, gen_secs));
                }
                SessionEvent::FinalTranscript { text } => {
                    self.ai_line_idx = None;
                    self.pending_stats = None;
                    if self.echo_pending {
                        self.echo_pending = false;
                    } else {
                        self.transcript.push(Line::User(text, now_label()));
                    }
                }
                SessionEvent::SentenceSpoken { text } => {
                    let idx = match self.ai_line_idx {
                        Some(i)
                            if matches!(self.transcript.get(i), Some(Line::Partner(..))) =>
                        {
                            i
                        }
                        _ => {
                            self.transcript.push(Line::Partner(text, now_label()));
                            self.ai_line_idx = Some(self.transcript.len() - 1);
                            self.transcript.len() - 1
                        }
                    };
                    if let Some((tokens, secs)) = self.pending_stats.take() {
                        let tps = tokens as f64 / secs.max(0.01);
                        self.turn_stats.insert(
                            idx,
                            format!("{tokens} tok · {tps:.0} tok/s · {secs:.1}s"),
                        );
                    }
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
                    self.echo_pending = false;
                    self.ai_line_idx = None;
                    self.pending_stats = None;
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

fn drain_capture(
    captured: &Option<(Arc<std::sync::Mutex<Vec<f32>>>, Arc<std::sync::Mutex<u32>>)>,
) -> (Vec<f32>, u32) {
    match captured {
        Some((samples, sr)) => {
            let mut guard = samples.lock().unwrap_or_else(|e| e.into_inner());
            let rate = *sr.lock().unwrap_or_else(|e| e.into_inner());
            (std::mem::take(&mut *guard), if rate == 0 { 44_100 } else { rate })
        }
        None => (Vec::new(), 44_100),
    }
}

fn install_sink(
    manager: &mut ConversationManager,
    event_tx: &mpsc::SyncSender<UiEvent>,
) {
    let tx = event_tx.clone();
    manager.set_event_sink(Box::new(move |ev| {
        let _ = tx.send(UiEvent::LiveEvent(ev));
    }));
}

fn worker_loop(cmd_rx: mpsc::Receiver<WorkerCmd>, event_tx: mpsc::SyncSender<UiEvent>) {
    let mut manager: Option<ConversationManager> = None;
    let mut current_interrupt: Option<Arc<AtomicBool>> = None;
    let mut captured: Option<(Arc<std::sync::Mutex<Vec<f32>>>, Arc<std::sync::Mutex<u32>>)> =
        None;
    let mut last_reply_audio: Vec<f32> = Vec::new();
    let mut last_reply_sr: u32 = 44_100;
    loop {
        match cmd_rx.recv() {
            Ok(WorkerCmd::Build(opts, interrupt, playing)) => {
                current_interrupt = Some(interrupt.clone());
                match build_manager(&opts, Some((interrupt, playing, true))) {
                    Ok((mut m, cap, sr, _p, _v)) => {
                        captured = Some((cap, sr));
                        let _ = drain_capture(&captured);
                        let _ = m.start_session();
                        install_sink(&mut m, &event_tx);
                        manager = Some(m);
                        let _ = event_tx.send(UiEvent::Ready);
                    }
                    Err(e) => {
                        manager = None;
                        captured = None;
                        current_interrupt = None;
                        let _ = event_tx.send(UiEvent::BuildError(e));
                    }
                }
            }
            Ok(WorkerCmd::Audio(samples)) => {
                if std::env::var_os("SPEAKING_PARTNER_DEBUG").is_some() {
                    eprintln!(
                        "[gui] audio segment: {} samples ({:.1}s)",
                        samples.len(),
                        samples.len() as f32 / 16_000.0
                    );
                }
                if let Some(mgr) = manager.as_mut() {
                    let flag = current_interrupt.clone();
                    if let Some(f) = &flag {
                        f.store(false, Ordering::SeqCst);
                    }
                    let events = mgr.process_turn(&samples, &move || {
                        flag.as_ref().map(|f| f.load(Ordering::SeqCst)).unwrap_or(false)
                    });
                    if std::env::var_os("SPEAKING_PARTNER_DEBUG").is_some() {
                        eprintln!("[gui] turn events: {}", events.len());
                    }
                    let (audio, sr) = drain_capture(&captured);
                    if !audio.is_empty() {
                        last_reply_audio = audio;
                        last_reply_sr = sr;
                    }
                    // events already reached the UI live via
                    // the sink; the Vec stays for the debug log.
                    let _ = &events;
                }
            }
            Ok(WorkerCmd::Download(root, set)) => {
                let mut report = |line: String| {
                    let _ = event_tx.send(UiEvent::Progress(line));
                };
                match crate::models_download::download_set(&root, &set, &mut report) {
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
            Ok(WorkerCmd::PreviewText(text, opts, interrupt, playing)) => {
                interrupt.store(false, Ordering::SeqCst);
                if manager.is_none() {
                    match build_manager(&opts, Some((interrupt.clone(), playing.clone(), true))) {
                        Ok((m, cap, sr, _p, _v)) => {
                            captured = Some((cap, sr));
                            let mut m = m;
                            let _ = m.start_session();
                            install_sink(&mut m, &event_tx);
                            manager = Some(m);
                            current_interrupt = Some(interrupt.clone());
                            let _ = event_tx.send(UiEvent::EngineReady);
                        }
                        Err(e) => {
                            let _ = event_tx.send(UiEvent::PreviewDone(Err(e)));
                            continue;
                        }
                    }
                }
                let result = match manager.as_mut() {
                    Some(mgr) => mgr.preview_speech(&text),
                    None => Err("no engine loaded".to_string()),
                };
                let (audio, sr) = drain_capture(&captured);
                if result.is_ok() && !audio.is_empty() {
                    last_reply_audio = audio;
                    last_reply_sr = sr;
                }
                let _ = event_tx.send(UiEvent::PreviewDone(result));
            }
            Ok(WorkerCmd::TextTurn(text, opts, interrupt, playing)) => {
                interrupt.store(false, Ordering::SeqCst);
                if manager.is_none() {
                    match build_manager(&opts, Some((interrupt.clone(), playing.clone(), true))) {
                        Ok((m, cap, sr, _p, _v)) => {
                            captured = Some((cap, sr));
                            let mut m = m;
                            let _ = m.start_session();
                            install_sink(&mut m, &event_tx);
                            manager = Some(m);
                            current_interrupt = Some(interrupt.clone());
                            let _ = event_tx.send(UiEvent::EngineReady);
                        }
                        Err(e) => {
                            let _ = event_tx.send(UiEvent::BuildError(e));
                            continue;
                        }
                    }
                }
                if let Some(mgr) = manager.as_mut() {
                    let flag = current_interrupt.clone();
                    let events = mgr.process_text_turn(&text, &move || {
                        flag.as_ref()
                            .map(|f| f.load(Ordering::SeqCst))
                            .unwrap_or(false)
                    });
                    let (audio, sr) = drain_capture(&captured);
                    if !audio.is_empty() {
                        last_reply_audio = audio;
                        last_reply_sr = sr;
                    }
                    let _ = &events;
                }
            }
            Ok(WorkerCmd::SaveLastAudioTo(path)) => {
                if last_reply_audio.is_empty() {
                    let _ = event_tx.send(UiEvent::NoticeLine(
                        "No reply audio yet — have a conversation first.".to_string(),
                    ));
                } else if let Some(parent) = path.parent() {
                    let _ = std::fs::create_dir_all(parent);
                    let msg = match crate::wav::write_wav_pcm16(
                        &path,
                        &last_reply_audio,
                        last_reply_sr,
                    ) {
                        Ok(()) => format!("Saved audio to {}", path.display()),
                        Err(e) => format!("Could not save audio: {e}"),
                    };
                    let _ = event_tx.send(UiEvent::NoticeLine(msg));
                }
            }
            Ok(WorkerCmd::SaveReplyAudio(text, path, opts, interrupt, playing)) => {
                if manager.is_none() {
                    match build_manager(&opts, Some((interrupt.clone(), playing.clone(), true))) {
                        Ok((m, cap, sr, _p, _v)) => {
                            captured = Some((cap, sr));
                            let mut m = m;
                            let _ = m.start_session();
                            install_sink(&mut m, &event_tx);
                            manager = Some(m);
                            current_interrupt = Some(interrupt.clone());
                            let _ = event_tx.send(UiEvent::EngineReady);
                        }
                        Err(e) => {
                            let _ = event_tx.send(UiEvent::NoticeLine(format!(
                                "Could not load voices: {e}"
                            )));
                            continue;
                        }
                    }
                }
                #[cfg(feature = "mic")]
                crate::audio::set_suppress_playback(true);
                let result = match manager.as_mut() {
                    Some(mgr) => mgr.preview_speech(&text),
                    None => Err("no engine loaded".to_string()),
                };
                #[cfg(feature = "mic")]
                crate::audio::set_suppress_playback(false);
                let (audio, sr) = drain_capture(&captured);
                let msg = match result {
                    Err(e) => format!("Could not synthesize audio: {e}"),
                    Ok(()) if audio.is_empty() => {
                        "Nothing captured — try Preview first.".to_string()
                    }
                    Ok(()) => {
                        if let Some(parent) = path.parent() {
                            let _ = std::fs::create_dir_all(parent);
                        }
                        match crate::wav::write_wav_pcm16(&path, &audio, sr) {
                            Ok(()) => format!("Saved audio to {}", path.display()),
                            Err(e) => format!("Could not save audio: {e}"),
                        }
                    }
                };
                let _ = event_tx.send(UiEvent::NoticeLine(msg));
            }
            Ok(WorkerCmd::SetMode(mode)) => {
                if let Some(mgr) = manager.as_mut() {
                    mgr.set_mode(mode);
                }
            }
            Ok(WorkerCmd::StopPreview(flag)) => {
                flag.store(true, Ordering::SeqCst);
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
    ReplayText(String),
    RegenerateText(String),
    CopyText(String),
    DraftChanged(String),
    SendText,
    SaveAudio,
    DownloadPressed(String),
    SavePromptFilename(String),
    SavePromptFolder(usize),
    SavePromptConfirm,
    SavePromptCancel,
    ExportTranscript,
    ClearTranscript,
    ClearCancel,
    AutoListenChanged(bool),
    ModeChosen(String),
    LlmChosen(String),
    AsrChosen(String),
    SettingsTab(u8),
    TemperatureChanged(f32),
    TopKChanged(f32),
    CtxLenChosen(String),
    DebugLoggingChanged(bool),
    StopPreview,
    BackendConfirmYes,
    BackendConfirmNo,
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
    if matches!(
        message,
        Message::ProfileChosen(_)
            | Message::VoiceChosen(_)
            | Message::LlmChosen(_)
            | Message::AsrChosen(_)
            | Message::ModeChosen(_)
            | Message::VolumeChanged(_)
            | Message::AutoListenChanged(_)
            | Message::BackendChosen(_)
            | Message::BackendConfirmYes
            | Message::InputChosen(_)
            | Message::OutputChosen(_)
            | Message::SettingsTab(_)
            | Message::TemperatureChanged(_)
            | Message::TopKChanged(_)
            | Message::CtxLenChosen(_)
            | Message::DebugLoggingChanged(_)
    ) {
        state.settings_dirty = true;
    }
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
            if state.settings_dirty && state.last_save.elapsed().as_millis() >= 800 {
                save_persisted(state);
                state.settings_dirty = false;
                state.last_save = std::time::Instant::now();
            }
            if state.clear_phase == 2 && state.clear_started.elapsed().as_millis() >= 600 {
                state.transcript.clear();
                state.turn_stats.clear();
                state.ai_line_idx = None;
                state.pending_stats = None;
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
            #[cfg(feature = "mic")]
            {
                let fresh: Vec<f32> = if state.playing.load(Ordering::SeqCst) {
                    crate::audio::drain_playback_history()
                } else if state.mic_on {
                    crate::audio::drain_level_history()
                } else {
                    Vec::new()
                };
                if state.mic_on || state.playing.load(Ordering::SeqCst) {
                    state.wave.extend(fresh.iter().map(|v| v.clamp(0.0, 1.0)));
                    if state.wave.len() > 72 {
                        state.wave.drain(..state.wave.len() - 72);
                    }
                } else if !state.wave.is_empty() {
                    state.wave.clear();
                }
            }
            let mut scrolled = false;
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
                    UiEvent::Events(events) => {
                        state.apply_events(events);
                        scrolled = true;
                    }
                    UiEvent::LiveEvent(ev) => {
                        match ev {
                            SessionEvent::ReplyDelta { text_so_far } => {
                                state.stream_delta(text_so_far);
                                scrolled = true;
                            }
                            other => {
                                state.apply_events(vec![other]);
                                scrolled = true;
                            }
                        }
                    }
                    UiEvent::BuildError(e) => {
                        state.engine_built = false;
                        state.echo_pending = false;
                        state.status = Status::Error(e);
                        state.pending_turn = false;
                    }
                    UiEvent::Progress(line) => {
                        state.download_status = line;
                    }
                    UiEvent::DownloadDone(msg) => {
                        state.engine_dirty = true;
                        if state.asr_engine_idx == 1 {
                            state.send(WorkerCmd::Build(
                                state.engine_options(),
                                state.interrupt.clone(),
                                state.playing.clone(),
                            ));
                        }
                        state.llm_files = scan_llms(&models_root());
                        state.download_status = msg.clone();
                        state.transcript.push(Line::Note(msg));
                        state.cap_transcript();
                        if state.status == Status::Error(String::new()) {
                            state.status = Status::Idle;
                        }
                    }
                    UiEvent::EngineReady => {
                        state.engine_built = true;
                        state.engine_dirty = false;
                    }
                    UiEvent::NoticeLine(msg) => {
                        state.transcript.push(Line::Note(msg));
                        state.cap_transcript();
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
            if scrolled {
                iced::widget::operation::scroll_to(
                    "conversation",
                    iced::widget::scrollable::AbsoluteOffset { x: None, y: None },
                )
            } else {
                Task::none()
            }
        }
        Message::ToggleMic => {
            if state.mic_on {
                state.mic_on = false;
                state.force_voice = false;
                state.mic_flag.store(false, Ordering::SeqCst);
                state.status = Status::Idle;
            } else {
                state.force_voice = true;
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
                }
                // Stop the old engines and start the new profile
                // right away (queued behind any running turn).
                state.send(WorkerCmd::Build(state.engine_options(), state.interrupt.clone(), state.playing.clone()));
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
        Message::TemperatureChanged(v) => {
            state.temperature = v.clamp(0.0, 2.0);
            state.engine_dirty = true;
            Task::none()
        }
        Message::TopKChanged(v) => {
            state.top_k = (v.round() as u32).clamp(1, 200);
            state.engine_dirty = true;
            Task::none()
        }
        Message::CtxLenChosen(label) => {
            if let Ok(n) = label.parse::<u32>() {
                state.ctx_len = n;
                state.engine_dirty = true;
            }
            Task::none()
        }
        Message::DebugLoggingChanged(on) => {
            state.debug_logging = on;
            if on {
                std::env::set_var("SPEAKING_PARTNER_DEBUG", "1");
            } else {
                std::env::remove_var("SPEAKING_PARTNER_DEBUG");
            }
            Task::none()
        }
        Message::StopPreview => {
            state.send(WorkerCmd::StopPreview(state.interrupt.clone()));
            Task::none()
        }
        Message::BackendConfirmYes => {
            if let Some(idx) = state.pending_backend.take() {
                state.backend_idx = idx;
                state.engine_dirty = true;
                if state.mic_on {
                    state.status = Status::Loading;
                }
                state.send(WorkerCmd::Build(state.engine_options(), state.interrupt.clone(), state.playing.clone()));
            }
            Task::none()
        }
        Message::BackendConfirmNo => {
            state.pending_backend = None;
            Task::none()
        }
        Message::AsrChosen(label) => {
            let idx = if label.starts_with("TinyASR") { 1 } else { 0 };
            state.asr_engine_idx = idx;
            state.engine_dirty = true;
            let tiny_ready = models_root().join("tinyasr-en-ru-uk.tzf.gz").exists();
            if idx == 1 && !tiny_ready {
                state.download_status =
                    "Downloading TinyASR model (one-time, ~35 MB)…".to_string();
                state.send(WorkerCmd::Download(
                    state.engine_options().models_root.clone(),
                    "tinyasr".to_string(),
                ));
            } else {
                if state.mic_on {
                    state.status = Status::Loading;
                }
                state.send(WorkerCmd::Build(state.engine_options(), state.interrupt.clone(), state.playing.clone()));
            }
            Task::none()
        }
        Message::LlmChosen(label) => {
            let labels: Vec<String> = state.llm_files.iter().map(|f| llm_label(f)).collect();
            if let Some(idx) = labels.iter().position(|l| l == &label) {
                state.llm_idx = idx;
                state.engine_dirty = true;
                if state.mic_on {
                    state.status = Status::Loading;
                }
                state.send(WorkerCmd::Build(state.engine_options(), state.interrupt.clone(), state.playing.clone()));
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
                    state.turn_stats.clear();
                    state.ai_line_idx = None;
                    state.pending_stats = None;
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
            if state.save_prompt.is_some() {
                state.save_prompt = None;
            } else if state.clear_phase == 1 {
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
        Message::CopyText(text) => iced::clipboard::write(text),
        Message::ReplayText(text) => {
            state.send(WorkerCmd::PreviewText(
                text,
                state.engine_options(),
                state.interrupt.clone(),
                state.playing.clone(),
            ));
            Task::none()
        }
        Message::RegenerateText(text) => {
            state.echo_pending = true;
            state.force_voice = false;
            state.transcript.push(Line::User(text.clone(), now_label()));
            state.cap_transcript();
            state.pending_turn = true;
            state.send(WorkerCmd::TextTurn(
                text,
                state.engine_options(),
                state.interrupt.clone(),
                state.playing.clone(),
            ));
            Task::none()
        }
        Message::DraftChanged(v) => {
            state.draft = v;
            Task::none()
        }
        Message::SendText => {
            let text = state.draft.trim().to_string();
            if !text.is_empty() {
                state.draft.clear();
                state.force_voice = false;
                state.echo_pending = true;
                state.transcript.push(Line::User(text.clone(), now_label()));
                state.cap_transcript();
                state.pending_turn = true;
                state.send(WorkerCmd::TextTurn(
                    text,
                    state.engine_options(),
                    state.interrupt.clone(),
                    state.playing.clone(),
                ));
            }
            Task::none()
        }
        Message::SaveAudio => {
            let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
            state.save_prompt = Some(SavePrompt {
                filename: format!("reply-{stamp}.wav"),
                folder_idx: 0,
                target: SaveTarget::LastAudio,
            });
            Task::none()
        }
        Message::DownloadPressed(text) => {
            state.save_prompt = Some(SavePrompt {
                filename: suggested_filename(&text),
                folder_idx: 0,
                target: SaveTarget::Message(text),
            });
            Task::none()
        }
        Message::SavePromptFilename(v) => {
            if let Some(prompt) = state.save_prompt.as_mut() {
                prompt.filename = v;
            }
            Task::none()
        }
        Message::SavePromptFolder(idx) => {
            if let Some(prompt) = state.save_prompt.as_mut() {
                prompt.folder_idx = idx;
            }
            Task::none()
        }
        Message::SavePromptCancel => {
            state.save_prompt = None;
            Task::none()
        }
        Message::SavePromptConfirm => {
            if let Some(prompt) = state.save_prompt.take() {
                let folders = save_folders();
                let folder = folders
                    .get(prompt.folder_idx)
                    .map(|(_, p)| p.clone())
                    .unwrap_or_else(|| downloads_dir());
                let name = PathBuf::from(&prompt.filename)
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .filter(|n| !n.is_empty())
                    .unwrap_or_else(|| "reply.wav".to_string());
                let path = folder.join(name);
                match prompt.target {
                    SaveTarget::LastAudio => {
                        state.send(WorkerCmd::SaveLastAudioTo(path));
                    }
                    SaveTarget::Message(text) => {
                        state.send(WorkerCmd::SaveReplyAudio(
                            text,
                            path,
                            state.engine_options(),
                            state.interrupt.clone(),
                            state.playing.clone(),
                        ));
                    }
                }
            }
            Task::none()
        }
        Message::PreviewVoice => {
            if !state.previewing {
                state.previewing = true;
                state.send(WorkerCmd::PreviewText(
                    PREVIEW_TEXT.to_string(),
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
            state.send(WorkerCmd::Download(
                state.engine_options().models_root.clone(),
                "minimal".to_string(),
            ));
            Task::none()
        }
        Message::BackendChosen(label) => {
            let idx = if label.starts_with("Vulkan") { 0 } else { 1 };
            if state.mic_on && idx != state.backend_idx {
                // switching backend reloads the engines: ask first
                state.pending_backend = Some(idx);
            } else {
                state.backend_idx = idx;
                state.engine_dirty = true;
                if state.mic_on {
                    state.status = Status::Loading;
                    state.send(WorkerCmd::Build(state.engine_options(), state.interrupt.clone(), state.playing.clone()));
                }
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
    playing: bool,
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
        let mid = bounds.height / 2.0;
        let col = if self.playing {
            Color { r: 0.55, g: 0.55, b: 1.0, a: 0.95 }
        } else if self.active {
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
        let center = iced::Point::new(bounds.width / 2.0, bounds.height / 2.0);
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
        let center = iced::Point::new(bounds.width / 2.0, bounds.height / 2.0);
        // Radius capped by height so the full orb (glow
        // included) always fits inside the canvas.
        let base_r = (bounds.height * 0.30).min(bounds.width * 0.16).max(10.0);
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
        for (scale, alpha) in [(1.38f32, 0.05f32), (1.24, 0.09), (1.12, 0.14)] {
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
        frame.fill(&Path::circle(center, r * 0.26), mix(rgb, (1.0, 1.0, 1.0), 0.22, 0.65));
        // Thin outer rings; they breathe outward with voice level.
        let ring_grow = if self.mode == OrbMode::Listening {
            1.0 + self.level * 0.12
        } else {
            1.0
        };
        for (scale, alpha) in [(1.18f32, 0.35f32), (1.30, 0.18)] {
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
    // Very short display names: pick_list menus take the width
    // of the longest option, and long labels run off-window.
    match p.id.as_str() {
        "supertonic_gguf" => "Supertonic 3".to_string(),
        "phonon_40m_en" => "Phonon 40M".to_string(),
        "pocket_gguf" => "Pocket TTS".to_string(),
        "moss_nano" => "MOSS-TTS-Nano".to_string(),
        "qwen3_tts_1_7b_customvoice" => "Qwen3-TTS 1.7B".to_string(),
        "breeze_tts_2" => "Breeze-TTS-2".to_string(),
        "omnivoice" => "OmniVoice".to_string(),
        "chatterbox_turbo" => "Chatterbox".to_string(),
        _ => {
            let short = p.label.split('(').next().unwrap_or(&p.label).trim();
            if short.chars().count() > 16 {
                format!("{}…", short.chars().take(15).collect::<String>())
            } else {
                short.to_string()
            }
        }
    }
}

/// Catalog LLM files the picker offers (downloaded ones found on
/// disk are unioned in by `scan_llms`).
const LLM_CATALOG: [&str; 3] = [
    "gemma-4-E2B-it-Q4_K_M.gguf",
    "gemma-4-E4B-it-Q4_K_M.gguf",
    "Qwen3.5-4B-Q4_K_M.gguf",
];

fn llm_label(file: &str) -> String {
    let lower = file.to_lowercase();
    if lower.contains("gemma-4-e2b") {
        return "Gemma E2B".to_string();
    }
    if lower.contains("gemma-4-e4b") {
        return "Gemma E4B".to_string();
    }
    if lower.contains("qwen3.5-4b") {
        return "Qwen3.5 4B".to_string();
    }
    let f = file.trim_end_matches(".gguf");
    let f = f
        .strip_suffix("-it-Q4_K_M")
        .or_else(|| f.strip_suffix("-Q4_K_M"))
        .unwrap_or(f);
    let human = f.replace('-', " ");
    let mut chars = human.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => human,
    }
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
                    && !lower.contains("tts")
                    && !lower.contains("mtp")
                    && !lower.starts_with("mmproj")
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
    // Keep catalog order (Gemma E2B first = default); only the
    // disk extras appended after the catalog are sorted.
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

fn user_card_style(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(iced::Background::Color(Color::from_rgba8(
            SP_BLUE.0, SP_BLUE.1, SP_BLUE.2, 0.10,
        ))),
        border: iced::Border::default()
            .rounded(16)
            .color(Color::from_rgba8(SP_BLUE.0, SP_BLUE.1, SP_BLUE.2, 0.35))
            .width(1),
        ..container::Style::default()
    }
}

fn ai_card_style(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(iced::Background::Color(Color::from_rgba8(
            SP_PURPLE.0, SP_PURPLE.1, SP_PURPLE.2, 0.12,
        ))),
        border: iced::Border::default()
            .rounded(16)
            .color(Color::from_rgba8(SP_PURPLE.0, SP_PURPLE.1, SP_PURPLE.2, 0.35))
            .width(1),
        ..container::Style::default()
    }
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
    let center_status: Vec<Element<'_, Message>> = if state.win_w >= 1050.0 {
        vec![
            text("●").size(12).color(dot).into(),
            text(format!(
                "Local · LLM: {} · TTS: {backend}",
                state
                    .llm_files
                    .get(state.llm_idx)
                    .map(|f| llm_label(f))
                    .unwrap_or_else(|| "Gemma 4 E2B".to_string())
            ))
            .size(13)
            .into(),
        ]
    } else {
        Vec::new()
    };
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
        row(center_status).spacing(8),
        Space::new().width(Length::Fill),
        button(
            text("\u{e270}".to_string())
                .size(19)
                .font(iced::Font {
                    family: iced::font::Family::Name("Phosphor"),
                    ..iced::Font::default()
                })
                .color(sp_color(SP_LAVENDER.0, SP_LAVENDER.1, SP_LAVENDER.2)),
        )
        .padding([9, 12])
        .style(app_button_style)
        .on_press(Message::ToggleSettings),
    ]
    .spacing(10)
    .align_y(iced::Alignment::Center)
    .padding([SP_SM, SP_MD]);

    // ---------- transcript ----------
    let mut lines: Vec<Element<'_, Message>> = Vec::new();
    if state.transcript.is_empty() {
        lines.push(
            text("Your conversation will appear here.")
                .size(14)
                .color(sp_color(SP_MUTED.0, SP_MUTED.1, SP_MUTED.2))
                .into(),
        );
    }
    let mut idx = 0usize;
    while idx < state.transcript.len() {
        match &state.transcript[idx] {
            Line::User(t, time) => {
                lines.push(
                    row![
                        Space::new().width(Length::Fill),
                    container(
                        row![
                            avatar("Y", SP_BLUE),
                            column![
                                row![
                                    text("You").size(12).font(semibold()).color(sp_color(SP_BLUE.0, SP_BLUE.1, SP_BLUE.2)),
                                    text(time.clone())
                                        .size(12)
                                        .color(sp_color(SP_MUTED.0, SP_MUTED.1, SP_MUTED.2)),
                                    Space::new().width(Length::Fill),
                                    button(settings::phosphor_icon('\u{e1ca}', 13.0, sp_color(SP_MUTED.0, SP_MUTED.1, SP_MUTED.2)))
                                    .style(app_button_style)
                                    .padding([4, 7])
                                    .on_press(Message::CopyText(t.clone())),
                                ]
                                .spacing(8),
                                text(t).size(15),
                            ]
                            .spacing(SP_XS),
                        ]
                        .spacing(12),
                    )
                    .padding(12)
                    .style(user_card_style)
                    .width(Length::FillPortion(4)),
                    ]
                    .spacing(8)
                    .into(),
                );
                idx += 1;
                // The AI card right below its user turn.
                if let Some(Line::Partner(at, atime)) = state.transcript.get(idx) {
                    let partner_idx = idx;
                    let mut ai_col = vec![
                        row![
                            text("AI").size(12).font(semibold()).color(sp_color(SP_LAVENDER.0, SP_LAVENDER.1, SP_LAVENDER.2)),
                            text(atime.clone())
                                .size(12)
                                .color(sp_color(SP_MUTED.0, SP_MUTED.1, SP_MUTED.2)),
                            Space::new().width(Length::Fill),
                            button(settings::phosphor_icon('\u{e1ca}', 13.0, sp_color(SP_MUTED.0, SP_MUTED.1, SP_MUTED.2)))
                                    .style(app_button_style)
                                    .padding([4, 7])
                                    .on_press(Message::CopyText(at.clone())),
                        ]
                        .spacing(8)
                        .into(),
                        text(at).size(15).into(),
                        row![
                            button(
                                row![
                                    settings::phosphor_icon(
                                        '\u{e44a}',
                                        14.0,
                                        sp_color(SP_LAVENDER.0, SP_LAVENDER.1, SP_LAVENDER.2),
                                    ),
                                    text("Replay").size(12),
                                ]
                                .spacing(6),
                            )
                            .style(app_button_style)
                            .padding([6, 12])
                            .on_press(Message::ReplayText(at.clone())),
                            button(
                                row![
                                    text("\u{e20c}".to_string())
                                        .size(13)
                                        .font(iced::Font {
                                            family: iced::font::Family::Name("Phosphor"),
                                            ..iced::Font::default()
                                        })
                                        .color(sp_color(SP_LAVENDER.0, SP_LAVENDER.1, SP_LAVENDER.2)),
                                    text("Save").size(12),
                                ]
                                .spacing(6),
                            )
                            .style(app_button_style)
                            .padding([6, 12])
                            .on_press(Message::DownloadPressed(at.clone())),
                            button(text("Regenerate").size(12))
                                .style(app_button_style)
                                .padding([6, 12])
                                .on_press(Message::RegenerateText(t.clone())),
                        ]
                        .spacing(8)
                        .into(),
                    ];
                    idx += 1;
                    if let Some(Line::Correction(tip)) = state.transcript.get(idx) {
                        ai_col.push(
                            text(format!("Tip: {tip}"))
                                .size(12)
                                .color(sp_color(SP_GREEN.0, SP_GREEN.1, SP_GREEN.2))
                                .into(),
                        );
                        idx += 1;
                    }
                    if let Some(stats) = state.turn_stats.get(&partner_idx) {
                        ai_col.push(
                            text(stats.clone())
                                .size(11)
                                .color(sp_color(SP_MUTED.0, SP_MUTED.1, SP_MUTED.2))
                                .into(),
                        );
                    }
                    lines.push(
                        row![
                        container(
                            row![
                                avatar("AI", SP_PURPLE),
                                column(ai_col)
                                .spacing(SP_XS),
                            ]
                            .spacing(12),
                        )
                        .padding(12)
                        .style(ai_card_style)
                        .width(Length::FillPortion(4)),
                        Space::new().width(Length::Fill),
                        ]
                        .spacing(8)
                        .into(),
                    );
                }
            }
            Line::Partner(t, time) => {
                let stats_el: Element<'_, Message> =
                    match state.turn_stats.get(&idx) {
                        Some(stats) => text(stats.clone())
                            .size(11)
                            .color(sp_color(SP_MUTED.0, SP_MUTED.1, SP_MUTED.2))
                            .into(),
                        None => Space::new().height(0).into(),
                    };
                let regen_el: Element<'_, Message> =
                    match state.transcript[..idx].iter().rev().find_map(|l| match l {
                        Line::User(ut, _) => Some(ut.clone()),
                        _ => None,
                    }) {
                        Some(prev) => button(text("Regenerate").size(12))
                            .style(app_button_style)
                            .padding([6, 12])
                            .on_press(Message::RegenerateText(prev))
                            .into(),
                        None => Space::new().width(0).into(),
                    };
                lines.push(
                    row![
                    container(
                        row![
                            avatar("AI", SP_PURPLE),
                            column![
                                row![
                                    text("AI").size(12).font(semibold()).color(sp_color(SP_LAVENDER.0, SP_LAVENDER.1, SP_LAVENDER.2)),
                                    text(time.clone())
                                        .size(12)
                                        .color(sp_color(SP_MUTED.0, SP_MUTED.1, SP_MUTED.2)),
                                    Space::new().width(Length::Fill),
                                    button(settings::phosphor_icon('\u{e1ca}', 13.0, sp_color(SP_MUTED.0, SP_MUTED.1, SP_MUTED.2)))
                                    .style(app_button_style)
                                    .padding([4, 7])
                                    .on_press(Message::CopyText(t.clone())),
                                ]
                                .spacing(8),
                                text(t).size(15),
                                stats_el,
                                row![
                                    button(
                                        row![
                                            settings::phosphor_icon(
                                                '\u{e44a}',
                                                14.0,
                                                sp_color(SP_LAVENDER.0, SP_LAVENDER.1, SP_LAVENDER.2),
                                            ),
                                            text("Replay").size(12),
                                        ]
                                        .spacing(6),
                                    )
                                    .style(app_button_style)
                                    .padding([6, 12])
                                    .on_press(Message::ReplayText(t.clone())),
                                    button(
                                        row![
                                            settings::phosphor_icon(
                                                '\u{e20c}',
                                                13.0,
                                                sp_color(SP_LAVENDER.0, SP_LAVENDER.1, SP_LAVENDER.2),
                                            ),
                                            text("Save").size(12),
                                        ]
                                        .spacing(6),
                                    )
                                    .style(app_button_style)
                                    .padding([6, 12])
                                    .on_press(Message::DownloadPressed(t.clone())),
                                    regen_el,
                                ]
                                .spacing(8),
                            ]
                            .spacing(SP_XS),
                        ]
                        .spacing(12),
                    )
                    .padding(12)
                    .style(ai_card_style)
                    .width(Length::FillPortion(4)),
                    Space::new().width(Length::Fill),
                    ]
                    .spacing(8)
                    .into(),
                );
                idx += 1;
            }
            Line::Correction(tip) => {
                lines.push(
                    text(format!("Tip: {tip}"))
                        .size(12)
                        .color(sp_color(SP_GREEN.0, SP_GREEN.1, SP_GREEN.2))
                        .into(),
                );
                idx += 1;
            }
            Line::Note(t) => {
                lines.push(
                    text(t.clone())
                        .size(12)
                        .color(sp_color(SP_MUTED.0, SP_MUTED.1, SP_MUTED.2))
                        .into(),
                );
                idx += 1;
            }
        }
    }
    let transcript_panel = container(
        scrollable(column(lines).spacing(10).padding(4))
            .id("conversation")
            .style(app_scroll_style)
            .height(Length::Fill),
    )
        .padding(SP_MD)
        .style(|_| surface_style())
        .width(Length::Fill)
        .height(Length::Fill);

    // ---------- left column ----------
    let talk_button = button(
        text(if state.mic_on { "Stop" } else { "Talk" })
            .size(19)
            .color(Color::WHITE),
    )
    .padding([10, 36])
    .style(crate::theme::primary_button_style)
    .on_press(Message::ToggleMic);

    let wave = |active: bool| {
        Canvas::new(WaveProgram {
            levels: state.wave.clone(),
            active,
            playing: state.playing.load(Ordering::SeqCst),
        })
        .width(Length::Fill)
        .height(48)
    };

    let has_conversation = state
        .transcript
        .iter()
        .any(|l| matches!(l, Line::User(..) | Line::Partner(..)));
    let messenger = has_conversation && !state.force_voice;

    let typing_row_voice: Element<'_, Message> = row![
        text_input("Type a message…", &state.draft)
            .on_input(Message::DraftChanged)
            .on_submit(Message::SendText)
            .padding([10, 14])
            .width(Length::Fill),
        button(text("Send").size(14).color(Color::WHITE))
            .style(crate::theme::primary_button_style)
            .padding([10, 20])
            .on_press(Message::SendText),
    ]
    .spacing(8)
    .into();

    let state_mic_on = state.mic_on;
    let typing_row_messenger: Element<'_, Message> = row![
        Canvas::new(OrbProgram { mode, level, tick: state.tick })
            .width(44)
            .height(44),
        text_input("Type a message…", &state.draft)
            .on_input(Message::DraftChanged)
            .on_submit(Message::SendText)
            .padding([10, 14])
            .width(Length::Fill),
        button(text("Send").size(14).color(Color::WHITE))
            .style(crate::theme::primary_button_style)
            .padding([10, 20])
            .on_press(Message::SendText),
        button(
            text("\u{e326}".to_string())
                .size(18)
                .font(iced::Font {
                    family: iced::font::Family::Name("Phosphor"),
                    ..iced::Font::default()
                })
                .color(Color::WHITE),
        )
        .style(move |theme: &Theme, status: iced::widget::button::Status| {
            if state_mic_on {
                iced::widget::button::Style {
                    background: Some(iced::Background::Color(sp_color(
                        SP_RED.0, SP_RED.1, SP_RED.2,
                    ))),
                    text_color: Color::WHITE,
                    border: iced::Border::default().rounded(12),
                    shadow: iced::Shadow::default(),
                    snap: true,
                }
            } else {
                crate::theme::primary_button_style(theme, status)
            }
        })
        .padding([10, 14])
        .on_press(Message::ToggleMic),
    ]
    .spacing(8)
    .align_y(iced::Alignment::Center)
    .into();

    let mut left: Vec<Element<'_, Message>> = Vec::new();
    if !messenger {
    left.push(
        Canvas::new(OrbProgram { mode, level, tick: state.tick })
            .width(Length::Fill)
            .height(if state.win_w < 850.0 { 200 } else { 240 })
            .into(),
    );
    let _ = &big_status;
    if matches!(state.status, Status::Error(_)) {
        left.push(
            container(
                text(small_status)
                    .size(14)
                    .font(semibold())
                    .color(sp_color(SP_RED.0, SP_RED.1, SP_RED.2)),
            )
            .center_x(Length::Fill)
            .into(),
        );
    }
    left.push(Space::new().height(SP_MD).into());
    left.push(
        row![wave(state.mic_on), talk_button, wave(state.mic_on)]
            .spacing(16)
            .align_y(iced::Alignment::Center)
            .into(),
    );
        left.push(typing_row_voice);
    }
    if let Some(prompt) = &state.save_prompt {
        let folders = save_folders();
        let folder_path = folders
            .get(prompt.folder_idx)
            .map(|(_, path)| path.clone())
            .unwrap_or_else(downloads_dir);
        let clean_name = PathBuf::from(&prompt.filename)
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| "reply.wav".to_string());
        let full_path = folder_path.join(&clean_name);
        let chips: Vec<Element<'_, Message>> = folders
            .iter()
            .enumerate()
            .map(|(i, (name, _))| {
                let active = i == prompt.folder_idx;
                button(text(name.clone()).size(13))
                    .padding([8, 14])
                    .style(if active {
                        crate::theme::primary_button_style
                    } else {
                        app_button_style
                    })
                    .on_press(Message::SavePromptFolder(i))
                    .into()
            })
            .collect();
        left.push(
            container(
                column![
                    row![
                        text("Save reply audio").size(15).font(semibold()),
                        Space::new().width(Length::Fill),
                        button(text("\u{e4f6}".to_string()).size(15).font(iced::Font {
                            family: iced::font::Family::Name("Phosphor"),
                            ..iced::Font::default()
                        }))
                        .style(app_button_style)
                        .padding([6, 10])
                        .on_press(Message::SavePromptCancel),
                    ]
                    .spacing(8)
                    .align_y(iced::Alignment::Center),
                    text_input("filename.wav", &prompt.filename)
                        .on_input(Message::SavePromptFilename)
                        .on_submit(Message::SavePromptConfirm)
                        .padding([10, 12])
                        .width(Length::Fill),
                    row(chips).spacing(8),
                    text(full_path.display().to_string())
                        .size(12)
                        .color(sp_color(SP_MUTED.0, SP_MUTED.1, SP_MUTED.2)),
                    row![
                        Space::new().width(Length::Fill),
                        button("Cancel")
                            .style(app_button_style)
                            .padding([10, 18])
                            .on_press(Message::SavePromptCancel),
                        button("Save")
                            .style(crate::theme::primary_button_style)
                            .padding([10, 22])
                            .on_press(Message::SavePromptConfirm),
                    ]
                    .spacing(8),
                ]
                .spacing(12),
            )
            .padding(16)
            .style(|_| card_style())
            .width(Length::Fill)
            .into(),
        );
    }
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
    let ctx_chars: usize = state
        .transcript
        .iter()
        .map(|l| match l {
            Line::User(t, _) | Line::Partner(t, _) => t.len(),
            Line::Correction(t) | Line::Note(t) => t.len(),
        })
        .sum();
    let ctx_est = (ctx_chars + 240) / 4;
    let ctx_frac = ctx_est as f32 / state.ctx_len.max(1) as f32;
    let ctx_label = if ctx_est >= 1000 {
        format!("~{:.1}k", ctx_est as f64 / 1000.0)
    } else {
        format!("~{ctx_est}")
    };
    let ctx_color = if ctx_frac > 0.9 {
        sp_color(SP_RED.0, SP_RED.1, SP_RED.2)
    } else if ctx_frac > 0.75 {
        crate::theme::WARNING
    } else {
        sp_color(SP_MUTED.0, SP_MUTED.1, SP_MUTED.2)
    };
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
            button("Save audio")
                .style(app_button_style)
                .on_press(Message::SaveAudio)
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
            text(format!("{ctx_label}/{} ctx", state.ctx_len))
                .size(11)
                .color(ctx_color),
            row(header_controls).spacing(8),
        ]
        .spacing(8)
        .align_y(iced::Alignment::Center)
        .into(),
    );
    left.push(transcript_panel.into());
    if messenger {
        left.push(typing_row_messenger);
    }

    let left_col = column(left).spacing(SP_SM).width(Length::Fill).height(Length::Fill);

    // ---------- settings sidebar ----------
    let profile_labels: Vec<String> = state.profiles.iter().map(profile_label).collect();
    let selected_profile = profile_labels.get(state.profile_idx).cloned();
    let selected_voice = profile.voices.get(state.voice_idx).map(voice_label);

    let sidebar = settings::sidebar(state);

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
        text(bottom_text).size(12),
    ]
    .spacing(8)
    .align_y(iced::Alignment::Center)
    .padding([3, 16]);

    // ---------- assemble ----------
    let anim = state.sidebar_anim.clamp(0.0, 1.0);
    let eased = anim * anim * (3.0 - 2.0 * anim);
    let side_w = 320.0 * eased;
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
        #[cfg(target_os = "linux")]
        platform_specific: iced::window::settings::PlatformSpecific {
            application_id: "speaking-partner".to_string(),
            ..Default::default()
        },
        size: iced::Size::new(1180.0, 760.0),
        min_size: Some(iced::Size::new(900.0, 620.0)),
        ..iced::window::Settings::default()
    })
    .run()
    .map_err(|e| format!("iced run failed: {e}"))
}

// Keep AccentProfile referenced for future accent-profile UI wiring.
#[allow(dead_code)]
fn _accent_anchor(_: AccentProfile) {}
