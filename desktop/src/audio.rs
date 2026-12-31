//! Audio front-end: resampling, energy VAD, mic capture, playback.
//!
//! The pure helpers (resampler, VAD segmentation) are unit-tested
//! without hardware. The cpal-backed capture/playback code is behind
//! the `mic` feature and is exercised manually on a machine with a
//! microphone (the dev host has ALSA devices but no human speaker
//! during automated runs, so loop verification uses file sources).

#[cfg(feature = "mic")]
use std::collections::VecDeque;
#[cfg(feature = "mic")]
use std::sync::atomic::AtomicBool;
use std::sync::atomic::{AtomicU32, Ordering};
#[cfg(feature = "mic")]
use std::sync::{mpsc, Arc, Mutex};
#[cfg(feature = "mic")]
use std::time::Duration;

/// Stateful linear resampler for streaming chunks.
#[derive(Debug, Clone)]
pub struct LinearResampler {
    ratio: f64,
    frac: f64,
    prev: Option<f32>,
}

impl LinearResampler {
    pub fn new(from_rate: u32, to_rate: u32) -> Self {
        Self {
            ratio: from_rate as f64 / to_rate.max(1) as f64,
            frac: 0.0,
            prev: None,
        }
    }

    pub fn push(&mut self, input: &[f32], out: &mut Vec<f32>) {
        if (self.ratio - 1.0).abs() < 1e-9 {
            out.extend_from_slice(input);
            return;
        }
        let mut samples: Vec<f32> = Vec::with_capacity(input.len() + 1);
        if let Some(p) = self.prev {
            samples.push(p);
        }
        samples.extend_from_slice(input);
        // `frac` is the fractional read position within `samples`
        // relative to the previous chunk boundary; the first sample
        // of `samples` is the previous chunk's last sample when
        // `prev` was set, aligned by carrying the phase in `frac`.
        let start = self.frac;
        let mut pos = start;
        while (pos as usize) < samples.len() {
            let i = pos as usize;
            let f = (pos - i as f64) as f32;
            let a = samples[i];
            let b = samples.get(i + 1).copied().unwrap_or(a);
            out.push(a * (1.0 - f) + b * f);
            pos += self.ratio;
        }
        // Carry the fractional overshoot into the next chunk: the next
        // chunk's first sample is this chunk's last, so the residual
        // phase is (pos - samples.len()) measured from that sample.
        self.frac = pos - (samples.len() as f64 - 1.0).max(0.0);
        if self.frac < 0.0 {
            self.frac = 0.0;
        }
        self.prev = input.last().copied();
    }
}

/// RMS of a frame.
pub fn rms(frame: &[f32]) -> f32 {
    if frame.is_empty() {
        return 0.0;
    }
    (frame.iter().map(|s| s * s).sum::<f32>() / frame.len() as f32).sqrt()
}

/// Energy-based VAD segmentation for offline/file audio (16 kHz mono
/// expected, any rate works proportionally).
///
/// Frames of 20 ms; speech when RMS > `threshold`. Segments include
/// 100 ms pre-roll, end after 700 ms of silence, gaps < 300 ms are
/// merged, and segments with < 250 ms of speech are dropped.
pub fn vad_segments(samples: &[f32], sample_rate: u32) -> Vec<Vec<f32>> {
    const THRESHOLD: f32 = 0.01;
    let frame = ((sample_rate as usize * 20) / 1000).max(1);
    let preroll = ((sample_rate as usize * 100) / 1000).max(1);
    let silence_frames_needed = ((sample_rate as usize * 700) / 1000 / frame).max(1);
    let min_speech_frames = ((sample_rate as usize * 250) / 1000 / frame).max(1);

    let n_frames = (samples.len() + frame - 1) / frame;
    let mut speech_frames: Vec<bool> = Vec::with_capacity(n_frames);
    for i in 0..n_frames {
        let start = i * frame;
        let end = (start + frame).min(samples.len());
        speech_frames.push(rms(&samples[start..end]) > THRESHOLD);
    }

    let mut segments = Vec::new();
    let mut i = 0usize;
    while i < n_frames {
        if !speech_frames[i] {
            i += 1;
            continue;
        }
        let seg_start_frame = i;
        let mut last_speech = i;
        let mut silence_run = 0usize;
        let mut j = i;
        while j < n_frames {
            if speech_frames[j] {
                last_speech = j;
                silence_run = 0;
            } else {
                silence_run += 1;
                if silence_run >= silence_frames_needed {
                    break;
                }
            }
            j += 1;
        }
        let speech_count = (seg_start_frame..=last_speech)
            .filter(|&k| speech_frames[k])
            .count();
        if speech_count >= min_speech_frames {
            let start = (seg_start_frame * frame).saturating_sub(preroll);
            let end = ((last_speech + 1) * frame).min(samples.len());
            segments.push(samples[start..end].to_vec());
        }
        i = j;
    }
    segments
}

// ---------------------------------------------------------------------
// cpal-backed capture + playback (feature `mic`)
// ---------------------------------------------------------------------

#[cfg(feature = "mic")]
pub struct MicCapture {
    rx: mpsc::Receiver<Vec<f32>>,
    _stream: Option<cpal::Stream>,
    _feeder: Option<std::thread::JoinHandle<()>>,
    buffer: Vec<f32>,
}

/// Per-chunk capture processing shared by the cpal callback
/// and the doctor's virtual test source: mono downmix, level
/// meter, barge-in energy tracking, resample to 16 kHz.
#[cfg(feature = "mic")]
struct ChunkProcessor {
    tx: mpsc::SyncSender<Vec<f32>>,
    playing: Arc<AtomicBool>,
    interrupt: Arc<AtomicBool>,
    level: Option<Arc<std::sync::atomic::AtomicU32>>,
    resampler: LinearResampler,
    loud_ms: u32,
    channels: usize,
    in_rate: u32,
}

#[cfg(feature = "mic")]
impl ChunkProcessor {
    fn new(
        tx: mpsc::SyncSender<Vec<f32>>,
        playing: Arc<AtomicBool>,
        interrupt: Arc<AtomicBool>,
        level: Option<Arc<std::sync::atomic::AtomicU32>>,
        channels: usize,
        in_rate: u32,
    ) -> Self {
        Self {
            tx,
            playing,
            interrupt,
            level,
            resampler: LinearResampler::new(in_rate, 16_000),
            loud_ms: 0,
            channels,
            in_rate,
        }
    }

    fn handle(&mut self, data: &[f32]) {
        let mut mono = Vec::with_capacity(data.len() / self.channels.max(1));
        for frame in data.chunks_exact(self.channels.max(1)) {
            mono.push(frame.iter().sum::<f32>() / self.channels.max(1) as f32);
        }
        let chunk_rms = rms(&mono);
        push_history(&LEVEL_HISTORY, chunk_rms);
        if let Some(level) = &self.level {
            let milli = (chunk_rms * 1000.0) as u32;
            let prev = level.load(Ordering::SeqCst);
            level.store(milli.max(prev * 9 / 10), Ordering::SeqCst);
        }
        if self.playing.load(Ordering::SeqCst) {
            let chunk_ms = (mono.len() as u64 * 1000 / self.in_rate.max(1) as u64) as u32;
            if chunk_rms > 0.06 {
                self.loud_ms += chunk_ms;
                if self.loud_ms > 150 {
                    self.interrupt.store(true, Ordering::SeqCst);
                }
            } else {
                self.loud_ms = self.loud_ms.saturating_sub(chunk_ms);
            }
        }
        let mut out16 = Vec::new();
        self.resampler.push(&mono, &mut out16);
        if !out16.is_empty() {
            let _ = self.tx.try_send(out16);
        }
    }
}

#[cfg(feature = "mic")]
impl MicCapture {
    /// Start capturing into 16 kHz mono chunks. While `playing` is
    /// true, sustained mic energy above the barge-in threshold sets
    /// `interrupt` (see module docs: playback echo is the caller's
    /// responsibility via headset/echo-aware placement).
    pub fn start(
        playing: Arc<AtomicBool>,
        interrupt: Arc<AtomicBool>,
        level: Option<Arc<std::sync::atomic::AtomicU32>>,
    ) -> Result<Self, String> {
        use cpal::traits::{DeviceTrait, StreamTrait};
        let device = chosen_device(false).ok_or_else(|| "no input device".to_string())?;
        let supported = device
            .default_input_config()
            .map_err(|e| format!("input config: {e}"))?;
        let format = supported.sample_format();
        let config = supported.config();
        let channels = config.channels as usize;
        let in_rate = config.sample_rate.0;
        let (tx, rx) = mpsc::sync_channel::<Vec<f32>>(64);

        let make_state = |tx: mpsc::SyncSender<Vec<f32>>| {
            ChunkProcessor::new(tx, playing.clone(), interrupt.clone(), level.clone(), channels, in_rate)
        };

        let stream = match format {
            cpal::SampleFormat::F32 => {
                let mut state = make_state(tx.clone());
                device.build_input_stream(
                    &config,
                    move |data: &[f32], _info: &cpal::InputCallbackInfo| state.handle(data),
                    |e| eprintln!("mic stream error: {e}"),
                    None,
                )
            }
            cpal::SampleFormat::I16 => {
                let mut state = make_state(tx.clone());
                device.build_input_stream(
                    &config,
                    move |data: &[i16], _info: &cpal::InputCallbackInfo| {
                        let f: Vec<f32> = data.iter().map(|s| *s as f32 / 32768.0).collect();
                        state.handle(&f);
                    },
                    |e| eprintln!("mic stream error: {e}"),
                    None,
                )
            }
            cpal::SampleFormat::U16 => {
                let mut state = make_state(tx.clone());
                device.build_input_stream(
                    &config,
                    move |data: &[u16], _info: &cpal::InputCallbackInfo| {
                        let f: Vec<f32> =
                            data.iter().map(|s| (*s as f32 - 32768.0) / 32768.0).collect();
                        state.handle(&f);
                    },
                    |e| eprintln!("mic stream error: {e}"),
                    None,
                )
            }
            other => return Err(format!("unsupported input sample format: {other:?}")),
        }
        .map_err(|e| format!("build input stream: {e}"))?;
        stream.play().map_err(|e| format!("start input stream: {e}"))?;
        Ok(Self {
            rx,
            _stream: Some(stream),
            _feeder: None,
            buffer: Vec::new(),
        })
    }

    /// Virtual microphone for headless tests (doctor): feeds
    /// mono samples at `in_rate` through the exact same chunk
    /// processor (downmix/resample/level) the cpal callback
    /// uses, in 20 ms frames. `next_turn` segmentation then
    /// behaves as it would for a real device.
    pub fn start_test_source(
        samples: Vec<f32>,
        in_rate: u32,
        playing: Arc<AtomicBool>,
        interrupt: Arc<AtomicBool>,
        level: Option<Arc<std::sync::atomic::AtomicU32>>,
    ) -> Self {
        let (tx, rx) = mpsc::sync_channel::<Vec<f32>>(64);
        let feeder = std::thread::spawn(move || {
            let mut proc = ChunkProcessor::new(tx, playing, interrupt, level, 1, in_rate);
            let frame = (in_rate / 50).max(1) as usize;
            for chunk in samples.chunks(frame) {
                proc.handle(chunk);
            }
        });
        Self {
            rx,
            _stream: None,
            _feeder: Some(feeder),
            buffer: Vec::new(),
        }
    }

    /// Block until a speech segment ends (700 ms silence after speech)
    /// or `max_secs` elapses. Returns 16 kHz mono samples (may be
    /// empty on timeout with no speech).
    pub fn next_turn(&mut self, max_secs: u32) -> Vec<f32> {
        let never = AtomicBool::new(false);
        self.next_turn_until(max_secs, &never)
    }

    /// Like `next_turn`, but returns an empty segment as soon as
    /// `stop` is set (GUI Stop button) instead of keeping the mic
    /// capturing and later processing that audio.
    pub fn next_turn_until(&mut self, max_secs: u32, stop: &AtomicBool) -> Vec<f32> {
        let frame = 320usize; // 20 ms @ 16 kHz
        let mut segment: Vec<f32> = Vec::new();
        let mut speech_seen = false;
        let mut silence_ms: u32 = 0;
        let mut total_ms: u32 = 0;
        loop {
            if stop.load(Ordering::SeqCst) {
                return Vec::new();
            }
            match self.rx.recv_timeout(Duration::from_millis(200)) {
                Ok(chunk) => {
                    self.buffer.extend_from_slice(&chunk);
                    while self.buffer.len() >= frame {
                        let part: Vec<f32> = self.buffer.drain(..frame).collect();
                        let chunk_ms = 20u32;
                        total_ms += chunk_ms;
                        if rms(&part) > 0.01 {
                            speech_seen = true;
                            silence_ms = 0;
                        } else if speech_seen {
                            silence_ms += chunk_ms;
                        }
                        if speech_seen {
                            segment.extend_from_slice(&part);
                            if silence_ms >= 700 {
                                return segment;
                            }
                        }
                        if total_ms >= max_secs * 1000 {
                            return segment;
                        }
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    if total_ms >= max_secs * 1000 {
                        return segment;
                    }
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => return segment,
            }
        }
    }
}

/// Selected input/output devices by cpal name (None = system
/// default), set from the GUI device dropdowns.
#[cfg(feature = "mic")]
static INPUT_DEVICE: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
#[cfg(feature = "mic")]
static OUTPUT_DEVICE: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

#[cfg(feature = "mic")]
pub fn set_input_device(name: Option<String>) {
    *INPUT_DEVICE.lock().unwrap_or_else(|e| e.into_inner()) = name;
}

#[cfg(feature = "mic")]
pub fn set_output_device(name: Option<String>) {
    *OUTPUT_DEVICE.lock().unwrap_or_else(|e| e.into_inner()) = name;
}

#[cfg(feature = "mic")]
fn chosen_device(
    want_output: bool,
) -> Option<cpal::Device> {
    use cpal::traits::{DeviceTrait, HostTrait};
    let host = cpal::default_host();
    let want = if want_output {
        OUTPUT_DEVICE.lock().unwrap_or_else(|e| e.into_inner()).clone()
    } else {
        INPUT_DEVICE.lock().unwrap_or_else(|e| e.into_inner()).clone()
    };
    if let Some(name) = want {
        let found = if want_output {
            host.output_devices().ok().and_then(|mut it| {
                it.find(|d| d.name().map(|n| n == name).unwrap_or(false))
            })
        } else {
            host.input_devices().ok().and_then(|mut it| {
                it.find(|d| d.name().map(|n| n == name).unwrap_or(false))
            })
        };
        if found.is_some() {
            return found;
        }
    }
    if want_output {
        host.default_output_device()
    } else {
        host.default_input_device()
    }
}

/// Names of connected input devices (empty if enumeration fails).
#[cfg(feature = "mic")]
pub fn input_device_names() -> Vec<String> {
    use cpal::traits::HostTrait;
    cpal::default_host()
        .input_devices()
        .map(|it| it.filter_map(|d| cpal::traits::DeviceTrait::name(&d).ok()).collect())
        .unwrap_or_default()
}

/// Names of connected output devices (empty if enumeration fails).
#[cfg(feature = "mic")]
pub fn output_device_names() -> Vec<String> {
    use cpal::traits::HostTrait;
    cpal::default_host()
        .output_devices()
        .map(|it| it.filter_map(|d| cpal::traits::DeviceTrait::name(&d).ok()).collect())
        .unwrap_or_default()
}

/// Playback volume (percent) for `play_pcm`, set from the GUI
/// volume slider. Process-wide: one app, one output.
static PLAYBACK_VOLUME_PCT: AtomicU32 = AtomicU32::new(100);

/// Recent per-chunk RMS values (mic input and speaker output),
/// drained by the GUI to draw recorder-style waveforms.
#[cfg(feature = "mic")]
static LEVEL_HISTORY: std::sync::Mutex<std::collections::VecDeque<f32>> =
    std::sync::Mutex::new(std::collections::VecDeque::new());
#[cfg(feature = "mic")]
static PLAYBACK_HISTORY: std::sync::Mutex<std::collections::VecDeque<f32>> =
    std::sync::Mutex::new(std::collections::VecDeque::new());

#[cfg(feature = "mic")]
fn push_history(hist: &std::sync::Mutex<std::collections::VecDeque<f32>>, v: f32) {
    let mut g = hist.lock().unwrap_or_else(|e| e.into_inner());
    g.push_back(v);
    while g.len() > 240 {
        g.pop_front();
    }
}

#[cfg(feature = "mic")]
pub fn drain_level_history() -> Vec<f32> {
    LEVEL_HISTORY
        .lock()
        .map(|mut g| g.drain(..).collect())
        .unwrap_or_default()
}

#[cfg(feature = "mic")]
pub fn drain_playback_history() -> Vec<f32> {
    PLAYBACK_HISTORY
        .lock()
        .map(|mut g| g.drain(..).collect())
        .unwrap_or_default()
}

/// Live playback level (milli-RMS of samples actually written
/// to the output callback), read by the GUI orb's speaking
/// animation. 0 when nothing is playing.
#[cfg(feature = "mic")]
static PLAYBACK_LEVEL_MILLI: AtomicU32 = AtomicU32::new(0);

#[cfg(feature = "mic")]
pub fn playback_level() -> f32 {
    PLAYBACK_LEVEL_MILLI.load(Ordering::SeqCst) as f32 / 1000.0
}

/// When true, `play_pcm` is skipped by the TTS wrapper:
/// used when synthesizing purely to save a WAV file, so
/// downloading a reply does not also play it aloud.
#[cfg(feature = "mic")]
static SUPPRESS_PLAYBACK: AtomicBool = AtomicBool::new(false);

#[cfg(feature = "mic")]
pub fn set_suppress_playback(on: bool) {
    SUPPRESS_PLAYBACK.store(on, Ordering::SeqCst);
}

#[cfg(feature = "mic")]
pub fn playback_suppressed() -> bool {
    SUPPRESS_PLAYBACK.load(Ordering::SeqCst)
}

/// Set playback volume, 0 (mute) to 100.
pub fn set_playback_volume(pct: u32) {
    PLAYBACK_VOLUME_PCT.store(pct.min(100), Ordering::SeqCst);
}

/// Play samples on the default output device, polling `interrupt`.
/// Returns true if playback completed, false if interrupted.
/// Sets `playing` for the duration (used by the mic barge-in monitor).
#[cfg(feature = "mic")]
pub fn play_pcm(
    samples: &[f32],
    sample_rate: u32,
    interrupt: &Arc<AtomicBool>,
    playing: &Arc<AtomicBool>,
) -> bool {
    use cpal::traits::{DeviceTrait, StreamTrait};
    let Some(device) = chosen_device(true) else {
        return false;
    };
    let Ok(supported) = device.default_output_config() else {
        return false;
    };
    let out_format = supported.sample_format();
    let cfg = supported.config();
    let out_rate = cfg.sample_rate.0;
    let channels = cfg.channels as usize;
    let mut resampler = LinearResampler::new(sample_rate, out_rate);
    let mut mono = Vec::new();
    resampler.push(samples, &mut mono);
    let gain = PLAYBACK_VOLUME_PCT.load(Ordering::SeqCst) as f32 / 100.0;
    if gain != 1.0 {
        for sample in mono.iter_mut() {
            *sample = (*sample * gain).clamp(-1.0, 1.0);
        }
    }
    // Expand mono to the device channel count (duplicate per frame)
    // so interleaved slots stay in frame alignment.
    let interleaved: Vec<f32> = mono
        .iter()
        .flat_map(|s| std::iter::repeat(*s).take(channels.max(1)))
        .collect();
    let queue: Arc<Mutex<VecDeque<f32>>> = Arc::new(Mutex::new(interleaved.into_iter().collect()));
    let done = Arc::new(AtomicBool::new(false));

    let make_stream = |queue: Arc<Mutex<VecDeque<f32>>>, done: Arc<AtomicBool>| {
        let q = queue.clone();
        let d = done.clone();
        let mut started = false;
        device.build_output_stream(
            &cfg,
            move |out: &mut [f32], _info: &cpal::OutputCallbackInfo| {
                let mut guard = q.lock().unwrap_or_else(|e| e.into_inner());
                let mut acc = 0.0f32;
                let mut n = 0u32;
                for slot in out.iter_mut() {
                    let v = guard.pop_front().unwrap_or(0.0);
                    *slot = v;
                    acc += v * v;
                    n += 1;
                }
                if n > 0 {
                    let lvl = (acc / n as f32).sqrt();
                    PLAYBACK_LEVEL_MILLI.store((lvl * 1000.0) as u32, Ordering::SeqCst);
                    push_history(&PLAYBACK_HISTORY, lvl);
                }
                if guard.is_empty() {
                    if started {
                        d.store(true, Ordering::SeqCst);
                    }
                } else {
                    started = true;
                }
            },
            |e| eprintln!("speaker stream error: {e}"),
            None,
        )
    };

    let stream = match out_format {
        cpal::SampleFormat::F32 => make_stream(queue.clone(), done.clone()).ok(),
        cpal::SampleFormat::I16 => {
            // Convert queue values via a wrapper stream over i16 data.
            let q = queue.clone();
            let d = done.clone();
            let mut started = false;
            device
                .build_output_stream(
                    &cfg,
                    move |out: &mut [i16], _info: &cpal::OutputCallbackInfo| {
                        let mut guard = q.lock().unwrap_or_else(|e| e.into_inner());
                        let mut acc = 0.0f32;
                        let mut n = 0u32;
                        for slot in out.iter_mut() {
                            let v = guard.pop_front().unwrap_or(0.0).clamp(-1.0, 1.0);
                            *slot = (v * 32767.0) as i16;
                            acc += v * v;
                            n += 1;
                        }
                        if n > 0 {
                            let lvl = (acc / n as f32).sqrt();
                            PLAYBACK_LEVEL_MILLI.store((lvl * 1000.0) as u32, Ordering::SeqCst);
                            push_history(&PLAYBACK_HISTORY, lvl);
                        }
                        if guard.is_empty() {
                            if started {
                                d.store(true, Ordering::SeqCst);
                            }
                        } else {
                            started = true;
                        }
                    },
                    |e| eprintln!("speaker stream error: {e}"),
                    None,
                )
                .ok()
        }
        cpal::SampleFormat::U16 => {
            let q = queue.clone();
            let d = done.clone();
            let mut started = false;
            device
                .build_output_stream(
                    &cfg,
                    move |out: &mut [u16], _info: &cpal::OutputCallbackInfo| {
                        let mut guard = q.lock().unwrap_or_else(|e| e.into_inner());
                        let mut acc = 0.0f32;
                        let mut n = 0u32;
                        for slot in out.iter_mut() {
                            let v = guard.pop_front().unwrap_or(0.0).clamp(-1.0, 1.0);
                            *slot = ((v * 0.5 + 0.5) * 65535.0) as u16;
                            acc += v * v;
                            n += 1;
                        }
                        if n > 0 {
                            let lvl = (acc / n as f32).sqrt();
                            PLAYBACK_LEVEL_MILLI.store((lvl * 1000.0) as u32, Ordering::SeqCst);
                            push_history(&PLAYBACK_HISTORY, lvl);
                        }
                        if guard.is_empty() {
                            if started {
                                d.store(true, Ordering::SeqCst);
                            }
                        } else {
                            started = true;
                        }
                    },
                    |e| eprintln!("speaker stream error: {e}"),
                    None,
                )
                .ok()
        }
        _ => None,
    };
    let Some(stream) = stream else {
        return false;
    };
    let _ = channels;
    if stream.play().is_err() {
        return false;
    }
    playing.store(true, Ordering::SeqCst);
    let completed = loop {
        if interrupt.load(Ordering::SeqCst) {
            break false;
        }
        if done.load(Ordering::SeqCst) {
            break true;
        }
        std::thread::sleep(Duration::from_millis(30));
    };
    playing.store(false, Ordering::SeqCst);
    PLAYBACK_LEVEL_MILLI.store(0, Ordering::SeqCst);
    drop(stream);
    completed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resampler_identity_and_downsample() {
        let mut r = LinearResampler::new(16_000, 16_000);
        let mut out = Vec::new();
        r.push(&[0.1, -0.2, 0.3], &mut out);
        assert_eq!(out, vec![0.1, -0.2, 0.3]);

        let mut r = LinearResampler::new(32_000, 16_000);
        let mut out = Vec::new();
        r.push(&[0.0, 1.0, 0.0, -1.0], &mut out);
        assert_eq!(out.len(), 2);
        assert!((out[0] - 0.0).abs() < 1e-6);
        assert!((out[1] - 0.0).abs() < 1e-6);
    }

    #[test]
    fn vad_segments_split_on_silence() {
        let sr = 16_000u32;
        let tone = |n: usize| vec![0.2f32; n];
        let silence = |n: usize| vec![0.0f32; n];
        let mut audio = silence(sr as usize / 2);
        audio.extend(tone(sr as usize)); // 1 s speech
        audio.extend(silence(sr as usize)); // 1 s gap
        audio.extend(tone(sr as usize / 2)); // 0.5 s speech
        audio.extend(silence(sr as usize / 2));
        let segments = vad_segments(&audio, sr);
        assert_eq!(segments.len(), 2);
        assert!(segments[0].len() > 15_000);
        assert!(segments[1].len() > 7_000);
    }

    #[test]
    fn vad_drops_short_blips() {
        let sr = 16_000u32;
        let mut audio = vec![0.0f32; sr as usize];
        audio.extend(vec![0.2f32; 800]); // 50 ms blip
        audio.extend(vec![0.0f32; sr as usize]);
        assert!(vad_segments(&audio, sr).is_empty());
    }
}
