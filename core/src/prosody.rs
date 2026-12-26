//! Deterministic prosody DSP (pure Rust, no ML).
//!
//! Computes interpretable features from 16 kHz mono f32 audio: duration,
//! RMS level, voiced ratio, an approximate syllable rate (energy-peak
//! counting), pause statistics, and a median F0 estimate via
//! autocorrelation. These complement — never replace — the ML
//! pronunciation scorer. F0/rate figures are coaching aids and are
//! validated against human-visible curves in Phase 4/6 benchmarks.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProsodyFeatures {
    pub duration_s: f32,
    pub rms: f32,
    /// Fraction of 25 ms frames above the relative energy threshold.
    pub voiced_ratio: f32,
    /// Rough syllable-nuclei per second while speaking (voiced time).
    pub syllables_per_second: f32,
    /// Silence runs longer than 200 ms.
    pub pause_count: usize,
    pub total_pause_s: f32,
    /// Median F0 over confidently voiced frames, if any.
    pub median_f0_hz: Option<f32>,
}

const FRAME_MS: usize = 25;
const HOP_MS: usize = 10;
const PAUSE_MIN_S: f32 = 0.20;

fn frame_rms(samples: &[f32], sample_rate: u32, start: usize, len: usize) -> f32 {
    let end = (start + len).min(samples.len());
    if start >= end {
        return 0.0;
    }
    let mut sum = 0.0_f32;
    for &s in &samples[start..end] {
        sum += s * s;
    }
    let n = (end - start) as f32;
    let _ = sample_rate; // RMS is time-normalised; rate only matters to callers.
    (sum / n.max(1.0)).sqrt()
}

/// Autocorrelation F0 estimate for one frame (search range 50-400 Hz).
/// Returns `None` for unvoiced/aperiodic frames.
pub fn estimate_f0(frame: &[f32], sample_rate: u32) -> Option<f32> {
    let n = frame.len();
    if n < 16 {
        return None;
    }
    let mean: f32 = frame.iter().sum::<f32>() / n as f32;
    let centered: Vec<f32> = frame.iter().map(|s| s - mean).collect();
    let energy: f32 = centered.iter().map(|s| s * s).sum();
    if energy <= 1e-9 {
        return None;
    }
    let min_period = (sample_rate / 400).max(1) as usize; // 400 Hz
    let max_period = ((sample_rate / 50) as usize).min(n.saturating_sub(2)); // 50 Hz
    if max_period <= min_period {
        return None;
    }
    let mut best_lag = 0usize;
    let mut best_val = f32::NEG_INFINITY;
    for lag in min_period..=max_period {
        let mut corr = 0.0_f32;
        for i in 0..(n - lag) {
            corr += centered[i] * centered[i + lag];
        }
        let normalized = corr / energy;
        if normalized > best_val {
            best_val = normalized;
            best_lag = lag;
        }
    }
    // Require a reasonably periodic frame.
    if best_val < 0.30 || best_lag == 0 {
        return None;
    }
    Some(sample_rate as f32 / best_lag as f32)
}

pub fn analyze(samples: &[f32], sample_rate: u32) -> ProsodyFeatures {
    let duration_s = samples.len() as f32 / sample_rate.max(1) as f32;
    if samples.is_empty() {
        return ProsodyFeatures {
            duration_s: 0.0,
            rms: 0.0,
            voiced_ratio: 0.0,
            syllables_per_second: 0.0,
            pause_count: 0,
            total_pause_s: 0.0,
            median_f0_hz: None,
        };
    }

    let frame_len = ((sample_rate as usize * FRAME_MS) / 1000).max(1);
    let hop = ((sample_rate as usize * HOP_MS) / 1000).max(1);

    let overall_rms = frame_rms(samples, sample_rate, 0, samples.len());
    let mut frame_levels: Vec<f32> = Vec::new();
    let mut start = 0usize;
    while start < samples.len() {
        frame_levels.push(frame_rms(samples, sample_rate, start, frame_len));
        start += hop;
    }
    let max_level = frame_levels.iter().copied().fold(0.0_f32, f32::max);
    let threshold = (max_level * 0.15).max(1e-4);
    let voiced_flags: Vec<bool> = frame_levels.iter().map(|&l| l >= threshold).collect();
    let voiced_frames = voiced_flags.iter().filter(|&&v| v).count();
    let voiced_ratio = if frame_levels.is_empty() {
        0.0
    } else {
        voiced_frames as f32 / frame_levels.len() as f32
    };

    // Pause runs: consecutive unvoiced frames spanning >= 200 ms.
    let hop_s = hop as f32 / sample_rate as f32;
    let mut pause_count = 0usize;
    let mut total_pause_s = 0.0_f32;
    let mut run = 0usize;
    for &voiced in &voiced_flags {
        if voiced {
            if run as f32 * hop_s >= PAUSE_MIN_S {
                pause_count += 1;
                total_pause_s += run as f32 * hop_s;
            }
            run = 0;
        } else {
            run += 1;
        }
    }
    if run as f32 * hop_s >= PAUSE_MIN_S {
        pause_count += 1;
        total_pause_s += run as f32 * hop_s;
    }

    // Syllable nuclei: local energy peaks above threshold, at least
    // 120 ms apart. A coaching approximation, not a linguistic count.
    let mut nuclei = 0usize;
    let mut last_peak_frame: i64 = -100;
    for i in 1..frame_levels.len().saturating_sub(1) {
        let prev = frame_levels[i - 1];
        let cur = frame_levels[i];
        let next = frame_levels[i + 1];
        if cur >= threshold && cur >= prev && cur >= next && cur > prev {
            if i as i64 - last_peak_frame >= 12 {
                nuclei += 1;
                last_peak_frame = i as i64;
            }
        }
    }
    let voiced_s = (voiced_frames as f32 * hop_s).max(1e-3);
    let syllables_per_second = nuclei as f32 / voiced_s;

    // Median F0 over voiced frames.
    let mut f0s: Vec<f32> = Vec::new();
    let mut start = 0usize;
    while start < samples.len() {
        let end = (start + frame_len).min(samples.len());
        if end > start && estimate_f0(&samples[start..end], sample_rate).is_some() {
            // Only keep estimates from frames above the energy threshold.
            let idx = start / hop;
            if voiced_flags.get(idx).copied().unwrap_or(false) {
                if let Some(f0) = estimate_f0(&samples[start..end], sample_rate) {
                    f0s.push(f0);
                }
            }
        }
        start += hop;
    }
    f0s.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let median_f0_hz = if f0s.is_empty() {
        None
    } else {
        Some(f0s[f0s.len() / 2])
    };

    ProsodyFeatures {
        duration_s,
        rms: overall_rms,
        voiced_ratio,
        syllables_per_second,
        pause_count,
        total_pause_s,
        median_f0_hz,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::PI;

    fn sine(freq: f32, seconds: f32, sample_rate: u32, amplitude: f32) -> Vec<f32> {
        let n = (seconds * sample_rate as f32) as usize;
        (0..n)
            .map(|i| amplitude * (2.0 * PI * freq * i as f32 / sample_rate as f32).sin())
            .collect()
    }

    #[test]
    fn silence_has_no_voicing_or_f0() {
        let features = analyze(&vec![0.0; 16_000], 16_000);
        assert_eq!(features.pause_count, 1);
        assert!(features.median_f0_hz.is_none());
        assert!(features.rms < 1e-6);
    }

    #[test]
    fn steady_tone_yields_f0_near_the_source() {
        let audio = sine(150.0, 1.0, 16_000, 0.5);
        let f0 = estimate_f0(&audio[0..400], 16_000).expect("voiced frame");
        assert!((f0 - 150.0).abs() < 15.0, "f0 was {f0}");

        let features = analyze(&audio, 16_000);
        assert!(features.voiced_ratio > 0.8);
        let median = features.median_f0_hz.expect("median f0");
        assert!((median - 150.0).abs() < 20.0, "median was {median}");
    }

    #[test]
    fn long_silence_gap_is_counted_as_pause() {
        let mut audio = sine(120.0, 0.5, 16_000, 0.5);
        audio.extend(vec![0.0; 8_000]); // 0.5 s gap
        audio.extend(sine(120.0, 0.5, 16_000, 0.5));
        let features = analyze(&audio, 16_000);
        assert!(features.pause_count >= 1, "pauses: {}", features.pause_count);
        assert!(features.total_pause_s >= 0.2);
    }
}
