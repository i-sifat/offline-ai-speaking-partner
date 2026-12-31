//! Model registry, manifests, validation, and local-file import.
//!
//! Hard rules enforced here: default models are bundled files verified by
//! SHA-256 against a checked-in manifest; additional models enter only by
//! importing a local file. This module contains no network code.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

/// Compute the SHA-256 of a file, streaming in chunks.
pub fn sha256_of_file(path: &Path) -> io::Result<String> {
    let mut file = fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelEntry {
    /// Engine slot this file fills: "llm" | "asr" | "tts" | "pronunciation" | "vad" | "wake_word".
    pub slot: String,
    /// Engine implementation name: "llama.cpp" | "audiocpp-gguf" | "onnx" ...
    pub engine: String,
    /// File name within the models directory.
    pub file: String,
    /// Expected size in bytes (0 = unpinned in this Phase 1 build).
    pub bytes: u64,
    /// Expected SHA-256 hex (empty = unpinned; pinned at build time by
    /// `scripts/verify-models.sh` and recorded in the shipped manifest).
    pub sha256: String,
    /// Licence identifier recorded for this exact file.
    pub license: String,
    /// HTTPS URL the shipped app downloads this file from on first run
    /// (the distributable carries no model bytes). Empty = imported
    /// locally only. The downloader verifies size + SHA-256 before use.
    #[serde(default)]
    pub download_url: String,
}

impl ModelEntry {
    pub fn is_pinned(&self) -> bool {
        self.bytes > 0 && self.sha256.len() == 64
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelManifest {
    pub profile: String,
    pub platform: String,
    pub models: Vec<ModelEntry>,
}

impl ModelManifest {
    pub fn by_slot(&self, slot: &str) -> Option<&ModelEntry> {
        self.models.iter().find(|m| m.slot == slot)
    }

    /// Parse a manifest JSON file (the format pinned in `models/manifests/`).
    pub fn from_json_file(path: &Path) -> Result<Self, String> {
        let text = fs::read_to_string(path).map_err(|e| format!("read manifest: {e}"))?;
        serde_json::from_str(&text).map_err(|e| format!("parse manifest: {e}"))
    }

    pub fn to_json_string(&self) -> Result<String, String> {
        serde_json::to_string_pretty(self).map_err(|e| format!("serialize manifest: {e}"))
    }
}

/// The Android minimal bundled profile (file sizes are the documented
/// values from `RESOURCE_BUDGET.md`; hashes are pinned at build time).
pub fn android_minimal_manifest() -> ModelManifest {
    ModelManifest {
        profile: "android-minimal".to_string(),
        platform: "android-arm64".to_string(),
        models: vec![
            ModelEntry {
                slot: "llm".to_string(),
                engine: "llama.cpp".to_string(),
                // Same Gemma-E2B default as desktop (Android parked per
                // ADR-013; kept consistent so resurrecting it needs no
                // manifest archaeology). The earlier Qwen2.5-1.5B entry
                // pointed at a deleted model file.
                file: "gemma-4-E2B-it-Q4_K_M.gguf".to_string(),
                bytes: 3_106_738_272,
                // unsloth/gemma-4-E2B-it-GGUF (LFS oid verified 26 Dec 2026).
                sha256: "740185b21d22ceb83a11c3aa62ad5842ef32c70f6096d756bbee85a1e4ec34b8".to_string(),
                license: "Apache-2.0".to_string(),
                download_url: "https://huggingface.co/unsloth/gemma-4-E2B-it-GGUF/resolve/main/gemma-4-E2B-it-Q4_K_M.gguf".to_string(),
            },
            ModelEntry {
                slot: "asr".to_string(),
                engine: "audiocpp-gguf".to_string(),
                file: "moonshine-streaming-small-q8_0.gguf".to_string(),
                bytes: 300_622_464,
                sha256: "98731a08788a6dacc5dc56f32f36153f3373629adc7163ac83498a2702f210a9".to_string(),
                license: "MIT".to_string(),
                download_url: "https://huggingface.co/audio-cpp/audio.cpp-gguf/resolve/main/Moonshine-Streaming-GGUF/moonshine-streaming-small-q8_0.gguf".to_string(),
            },
            ModelEntry {
                slot: "tts".to_string(),
                engine: "audiocpp-gguf".to_string(),
                // Supertonic 3 GGUF (Vulkan path; user listening-test
                // winner over Pocket/Kokoro, Dec 2026). Kokoro was the
                // earlier default and was removed after the listening
                // test ranked it last.
                file: "supertonic-3-q8_0.gguf".to_string(),
                bytes: 193_181_124, // measured GGUF file size
                sha256: "9afe45ae82a5ffa0a4f0ec4d375ad280a7a2c126e8e1d0699d90514eabc7b918".to_string(),
                license: "BigScience OpenRAIL-M (upstream Supertonic 3)".to_string(),
                download_url: "https://huggingface.co/audio-cpp/audio.cpp-gguf/resolve/main/Supertonic-3-GGUF/supertonic-3-q8_0.gguf".to_string(),
            },
            ModelEntry {
                slot: "pronunciation".to_string(),
                engine: "onnx".to_string(),
                file: "pronunciada-model.onnx".to_string(),
                bytes: 52_000_000,
                sha256: String::new(),
                download_url: String::new(),
                license: "Apache-2.0 (weights-derived components CC BY 4.0)".to_string(),
            },
        ],
    }
}

/// The desktop default bundled profile: larger LLM, same speech stack.
pub fn desktop_default_manifest() -> ModelManifest {
    let mut manifest = android_minimal_manifest();
    manifest.profile = "desktop-default".to_string();
    manifest.platform = "desktop".to_string();
    if let Some(llm) = manifest.models.iter_mut().find(|m| m.slot == "llm") {
        // Revised after the 25 Dec 2026 desktop LLM bake-off + multi-turn
        // quality test (see FINAL_MODEL_AND_RUNTIME_DECISION.md):
        // Gemma 4 E2B-it Q4_K_M scored 10/10 on the scripted conversation
        // test (incl. correct pronunciation coaching) vs 5/10 for
        // Qwen3.5-2B and Qwen2.5-1.5B, and measured 62.2 GPU tok/s /
        // 13.6 CPU tok/s on the dev host. Reasoning must be pinned off
        // for conversation (thinking-by-default trap, measured).
        llm.file = "gemma-4-E2B-it-Q4_K_M.gguf".to_string();
        llm.bytes = 3_106_738_272;
        llm.engine = "llama.cpp".to_string();
    }
    manifest
}

#[derive(Debug)]
pub enum ModelError {
    Io(io::Error),
    MissingFile { path: PathBuf },
    SizeMismatch { path: PathBuf, expected: u64, actual: u64 },
    HashMismatch { path: PathBuf, expected: String, actual: String },
}

impl std::fmt::Display for ModelError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ModelError::Io(e) => write!(f, "io error: {e}"),
            ModelError::MissingFile { path } => {
                write!(f, "model file missing: {}", path.display())
            }
            ModelError::SizeMismatch {
                path,
                expected,
                actual,
            } => write!(
                f,
                "size mismatch for {}: expected {expected} bytes, got {actual}",
                path.display()
            ),
            ModelError::HashMismatch {
                path,
                expected,
                actual,
            } => write!(
                f,
                "sha256 mismatch for {}: expected {expected}, got {actual}",
                path.display()
            ),
        }
    }
}

impl std::error::Error for ModelError {}

impl From<io::Error> for ModelError {
    fn from(value: io::Error) -> Self {
        ModelError::Io(value)
    }
}

pub type ModelResult<T> = Result<T, ModelError>;

/// Validate one bundled model file against its manifest entry.
/// Unpinned entries (Phase 1 placeholders) check existence only.
pub fn validate_entry(dir: &Path, entry: &ModelEntry) -> ModelResult<()> {
    let path = dir.join(&entry.file);
    if !path.is_file() {
        return Err(ModelError::MissingFile { path });
    }
    if entry.bytes > 0 {
        let actual = fs::metadata(&path)?.len();
        if actual != entry.bytes {
            return Err(ModelError::SizeMismatch {
                path,
                expected: entry.bytes,
                actual,
            });
        }
    }
    if entry.sha256.len() == 64 {
        let actual = sha256_of_file(&path)?;
        if actual != entry.sha256 {
            return Err(ModelError::HashMismatch {
                path,
                expected: entry.sha256.clone(),
                actual,
            });
        }
    }
    Ok(())
}

pub fn validate_manifest(dir: &Path, manifest: &ModelManifest) -> ModelResult<()> {
    for entry in &manifest.models {
        validate_entry(dir, entry)?;
    }
    Ok(())
}

/// In-memory registry of installed/imported models and active selection
/// per slot. Persistence of this state lives in the store layer; the
/// registry is the validation/selection logic.
#[derive(Debug, Default, Clone)]
pub struct ModelRegistry {
    /// slot -> file name currently selected.
    active: HashMap<String, String>,
    /// Every known model file by slot.
    known: HashMap<String, Vec<ModelEntry>>,
}

impl ModelRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Register a bundled manifest: all entries become known, and the
    /// first entry per slot becomes active.
    pub fn register_manifest(&mut self, manifest: &ModelManifest) {
        for entry in &manifest.models {
            self.known
                .entry(entry.slot.clone())
                .or_default()
                .push(entry.clone());
            self.active
                .entry(entry.slot.clone())
                .or_insert_with(|| entry.file.clone());
        }
    }

    /// Import a model from a local file the user already has.
    /// Copies it into `dest_dir`, records its hash/size, and activates it
    /// for its slot. Returns the recorded entry.
    pub fn import_local_file(
        &mut self,
        slot: &str,
        engine: &str,
        src: &Path,
        dest_dir: &Path,
        license: &str,
    ) -> ModelResult<ModelEntry> {
        if !src.is_file() {
            return Err(ModelError::MissingFile {
                path: src.to_path_buf(),
            });
        }
        fs::create_dir_all(dest_dir)?;
        let file_name = src
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "imported-model".to_string());
        let dest = dest_dir.join(&file_name);
        if dest != src {
            // Never silently overwrite an existing model with different
            // bytes (a same-named import replacing a verified default
            // would defeat manifest validation).
            if dest.is_file() {
                let existing = sha256_of_file(&dest)?;
                let incoming = sha256_of_file(src)?;
                if existing != incoming {
                    return Err(ModelError::HashMismatch {
                        path: dest,
                        expected: existing,
                        actual: incoming,
                    });
                }
            } else {
                fs::copy(src, &dest)?;
            }
        }
        let entry = ModelEntry {
            slot: slot.to_string(),
            engine: engine.to_string(),
            file: file_name.clone(),
            bytes: fs::metadata(&dest)?.len(),
            sha256: sha256_of_file(&dest)?,
            license: license.to_string(),
            download_url: String::new(),
        };
        self.known.entry(slot.to_string()).or_default().push(entry.clone());
        self.active.insert(slot.to_string(), file_name);
        Ok(entry)
    }

    pub fn activate(&mut self, slot: &str, file: &str) -> bool {
        let known = self
            .known
            .get(slot)
            .map(|entries| entries.iter().any(|e| e.file == file))
            .unwrap_or(false);
        if known {
            self.active.insert(slot.to_string(), file.to_string());
        }
        known
    }

    pub fn active_file(&self, slot: &str) -> Option<&str> {
        self.active.get(slot).map(|s| s.as_str())
    }

    pub fn known_for_slot(&self, slot: &str) -> Vec<&ModelEntry> {
        self.known
            .get(slot)
            .map(|entries| entries.iter().collect())
            .unwrap_or_default()
    }

    /// Total bytes of all known (bundled + imported) model files.
    pub fn total_bytes(&self) -> u64 {
        self.known.values().flat_map(|v| v.iter()).map(|e| e.bytes).sum()
    }
}

/// One selectable voice within a TTS profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TtsVoice {
    /// Voice identifier passed to the engine adapter at runtime.
    pub id: String,
    pub label: String,
}

/// One selectable TTS model + engine combination.
///
/// Profiles are ordered by measured Vulkan generation RTF (fastest
/// first — the user's stated priority). `rtf_vulkan`/`rtf_cpu` are
/// generation real-time factors measured on the dev host
/// (Ryzen 7 3700X + RX 580; see TTS_CANDIDATE_SURVEY.md §7), where
/// <1.0 means faster than realtime. `user_score` is the user's
/// listening score out of 10 from the 1-minute demo round where one
/// was given (different rounds — see TTS_BENCHMARK.md).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TtsProfile {
    pub id: String,
    pub label: String,
    /// "audiocpp-gguf" (the Vulkan path).
    pub engine: String,
    /// audio.cpp family hint (e.g. "supertonic", "qwen3_tts");
    /// the audio.cpp family of this profile.
    pub audiocpp_family: String,
    /// Per-request options applied by the audio.cpp adapter
    /// (e.g. language/instruct for families that declare them).
    pub request_options: Vec<(String, String)>,
    pub model_file: String,
    pub voices: Vec<TtsVoice>,
    pub default_voice: String,
    pub rtf_vulkan: Option<f32>,
    pub rtf_cpu: Option<f32>,
    pub sample_rate: u32,
    pub user_score: Option<f32>,
    pub license_note: String,
}

fn voices(pairs: &[(&str, &str)]) -> Vec<TtsVoice> {
    pairs
        .iter()
        .map(|(id, label)| TtsVoice {
            id: id.to_string(),
            label: label.to_string(),
        })
        .collect()
}

/// All TTS profiles, fastest Vulkan generation first.
pub fn tts_profiles() -> Vec<TtsProfile> {
    // Only the bundled "default" voice is offered: the numbered
    // sid voices need per-sid voice-style assets
    // (voice_style_sidN.safetensors) that the GGUF download does
    // not ship, so selecting one failed at synthesis time with
    // "missing asset resource: voice_style_sid0".
    let supertonic_sids: Vec<(String, String)> =
        vec![("default".to_string(), "Default voice".to_string())];
    let supertonic_voices: Vec<TtsVoice> = supertonic_sids
        .iter()
        .map(|(id, label)| TtsVoice {
            id: id.clone(),
            label: label.clone(),
        })
        .collect();

    let pocket_voices = voices(&[
        ("alba", "Alba"), ("anna", "Anna"), ("azelma", "Azelma"),
        ("bill_boerst", "Bill Boerst"), ("caro_davy", "Caro Davy"),
        ("charles", "Charles"), ("cosette", "Cosette"),
        ("eponine", "Eponine"), ("estelle", "Estelle"), ("eve", "Eve"),
        ("fantine", "Fantine"), ("george", "George"),
        ("giovanni", "Giovanni"), ("jane", "Jane"), ("javert", "Javert"),
        ("jean", "Jean"), ("juergen", "Juergen"), ("lola", "Lola"),
        ("marius", "Marius"), ("mary", "Mary"), ("michael", "Michael"),
        ("paul", "Paul"), ("peter_yearsley", "Peter Yearsley"),
        ("rafael", "Rafael"), ("stuart_bell", "Stuart Bell"),
    ]);

    let qwen3_voices = voices(&[
        ("Ryan", "Ryan"), ("Serena", "Serena"), ("Vivian", "Vivian"),
        ("Uncle_Fu", "Uncle Fu"), ("Dylan", "Dylan"), ("Eric", "Eric"),
        ("Aiden", "Aiden"), ("Ono_Anna", "Ono Anna"), ("Sohee", "Sohee"),
    ]);

    vec![
        TtsProfile {
            id: "supertonic_gguf".to_string(),
            label: "Supertonic 3 (GGUF, Vulkan)".to_string(),
            engine: "audiocpp-gguf".to_string(),
            audiocpp_family: "supertonic".to_string(),
            request_options: vec![("language".to_string(), "en".to_string())],
            model_file: "supertonic-3-q8_0.gguf".to_string(),
            voices: supertonic_voices.clone(),
            default_voice: "default".to_string(),
            rtf_vulkan: Some(0.060),
            rtf_cpu: Some(0.205),
            sample_rate: 44_100,
            user_score: None, // sherpa-voice ranked #1 by ear earlier; GGUF voice to be re-ranked
            license_note: "BigScience OpenRAIL-M (upstream Supertonic 3)".to_string(),
        },
        TtsProfile {
            id: "phonon_40m_en".to_string(),
            label: "Gradium Phonon 40M EN (GGUF, Vulkan)".to_string(),
            engine: "audiocpp-gguf".to_string(),
            audiocpp_family: "gradium_phonon".to_string(),
            request_options: vec![],
            model_file: "phonon-40m-en-q8_0.gguf".to_string(),
            voices: voices(&[("default", "Default voice")]),
            default_voice: "default".to_string(),
            rtf_vulkan: Some(0.066),
            rtf_cpu: Some(0.203),
            sample_rate: 24_000,
            user_score: None,
            license_note: "CC BY-NC 4.0 (40m packages) — personal/research only; 31m Apache variant exists upstream".to_string(),
        },
        TtsProfile {
            id: "pocket_gguf".to_string(),
            label: "Pocket TTS English (GGUF, Vulkan)".to_string(),
            engine: "audiocpp-gguf".to_string(),
            audiocpp_family: "pocket_tts".to_string(),
            request_options: vec![],
            model_file: "pocket-tts-english-q8_0.gguf".to_string(),
            voices: pocket_voices,
            default_voice: "alba".to_string(),
            rtf_vulkan: Some(0.069),
            rtf_cpu: Some(0.262),
            sample_rate: 24_000,
            user_score: None, // sherpa Pocket ranked #2 earlier; GGUF alba voice to be re-ranked
            license_note: "CC BY 4.0 (upstream Pocket TTS; audio.cpp-gguf table, verified 26 Dec 2026)".to_string(),
        },
        TtsProfile {
            id: "moss_nano".to_string(),
            label: "MOSS-TTS-Nano 100M (GGUF, Vulkan)".to_string(),
            engine: "audiocpp-gguf".to_string(),
            audiocpp_family: "moss_tts_nano".to_string(),
            request_options: vec![],
            model_file: "moss-tts-nano-100m-q8_0.gguf".to_string(),
            voices: voices(&[("default", "Default voice")]),
            default_voice: "default".to_string(),
            rtf_vulkan: Some(0.152),
            rtf_cpu: Some(0.252),
            sample_rate: 48_000,
            user_score: Some(8.5),
            license_note: "OpenMOSS terms (verify before shipping)".to_string(),
        },
        TtsProfile {
            id: "qwen3_tts_1_7b_customvoice".to_string(),
            label: "Qwen3-TTS 1.7B CustomVoice (GGUF, Vulkan)".to_string(),
            engine: "audiocpp-gguf".to_string(),
            audiocpp_family: "qwen3_tts".to_string(),
            request_options: vec![("instruct".to_string(), "natural expressive American voice".to_string())],
            model_file: "qwen3-tts-12hz-1.7b-customvoice-q8_0.gguf".to_string(),
            voices: qwen3_voices,
            default_voice: "Ryan".to_string(),
            rtf_vulkan: Some(0.569),
            rtf_cpu: Some(2.191),
            sample_rate: 24_000,
            user_score: Some(9.0),
            license_note: "Apache-2.0 (upstream Qwen3-TTS; verify GGUF repack terms)".to_string(),
        },
        TtsProfile {
            id: "breeze_tts_2".to_string(),
            label: "Breeze-TTS-2 (GGUF, Vulkan)".to_string(),
            engine: "audiocpp-gguf".to_string(),
            audiocpp_family: "breeze_tts".to_string(),
            request_options: vec![],
            model_file: "breeze-tts-2-q4_0.gguf".to_string(),
            voices: voices(&[("default", "Default voice")]),
            default_voice: "default".to_string(),
            rtf_vulkan: Some(1.020),
            rtf_cpu: Some(3.032),
            sample_rate: 24_000,
            user_score: Some(9.0),
            license_note: "verify upstream license (llama-voice pack lists Breeze-NC)".to_string(),
        },
        TtsProfile {
            id: "omnivoice".to_string(),
            label: "OmniVoice (GGUF, Vulkan)".to_string(),
            engine: "audiocpp-gguf".to_string(),
            audiocpp_family: "omnivoice".to_string(),
            request_options: vec![],
            model_file: "omnivoice-q8_0.gguf".to_string(),
            voices: voices(&[
                ("default", "Default voice"),
                ("design", "Voice design (instruct)"),
                ("clone", "Voice clone (reference)"),
            ]),
            default_voice: "default".to_string(),
            rtf_vulkan: Some(1.156),
            rtf_cpu: Some(6.908),
            sample_rate: 24_000,
            user_score: Some(8.5),
            license_note: "upstream terms (verify before shipping)".to_string(),
        },
        TtsProfile {
            id: "chatterbox_turbo".to_string(),
            label: "Chatterbox Turbo (GGUF, Vulkan)".to_string(),
            engine: "audiocpp-gguf".to_string(),
            audiocpp_family: "chatterbox_turbo".to_string(),
            request_options: vec![],
            model_file: "chatterbox-turbo-q8_0.gguf".to_string(),
            voices: voices(&[
                ("default", "Default voice"),
                ("clone", "Voice clone (reference)"),
            ]),
            default_voice: "default".to_string(),
            rtf_vulkan: Some(1.168),
            rtf_cpu: Some(2.925),
            sample_rate: 24_000,
            user_score: Some(8.0),
            license_note: "MIT (upstream code; verify weights terms)".to_string(),
        },
        TtsProfile {
            id: "qwen3_tts_0_6b_base".to_string(),
            label: "Qwen3-TTS 0.6B Base clone (GGUF, Vulkan)".to_string(),
            engine: "audiocpp-gguf".to_string(),
            audiocpp_family: "qwen3_tts".to_string(),
            request_options: vec![],
            model_file: "qwen3-tts-12hz-0.6b-base-q8_0.gguf".to_string(),
            voices: voices(&[("clone", "Voice clone (reference)")]),
            default_voice: "clone".to_string(),
            // Batch-demo wall/audio incl. load; per-line generation RTF
            // was not cleanly separated for this model (see survey).
            rtf_vulkan: Some(2.70),
            rtf_cpu: None,
            sample_rate: 24_000,
            user_score: None,
            license_note: "Apache-2.0 (upstream; verify GGUF repack terms)".to_string(),
        },
    ]
}


/// One downloadable model file: which install set it belongs to and the
/// pinned manifest entry (file name relative to the models directory,
/// may contain sub-directories such as `embeddings/...`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadEntry {
    /// Install set name used by `models download <set>`: "minimal"
    /// (default = LLM + ASR + default TTS), a TTS profile id, or an
    /// optional LLM id ("qwen3.5-4b", "gemma-e4b", "moonshine-tiny-asr"
    /// for the small ASR variant).
    pub set: String,
    pub entry: ModelEntry,
}

fn dl(
    set: &str,
    slot: &str,
    engine: &str,
    file: &str,
    bytes: u64,
    sha256: &str,
    license: &str,
    url_path: &str,
) -> DownloadEntry {
    DownloadEntry {
        set: set.to_string(),
        entry: ModelEntry {
            slot: slot.to_string(),
            engine: engine.to_string(),
            file: file.to_string(),
            bytes,
            sha256: sha256.to_string(),
            license: license.to_string(),
            download_url: format!(
                "https://huggingface.co/audio-cpp/audio.cpp-gguf/resolve/main/{url_path}"
            ),
        },
    }
}

/// Everything the shipped app can download on first run. The
/// distributable intentionally contains no model bytes; every entry
/// here is pinned (size + SHA-256 from the publisher's LFS oid,
/// verified against local copies on 26 Dec 2026) and downloaded over
/// HTTPS into `<models_dir>/<file>` beside the app.
pub fn download_catalog() -> Vec<DownloadEntry> {
    vec![
        // --- minimal default set (LLM + ASR + default TTS voice) ---
        DownloadEntry {
            set: "minimal".to_string(),
            entry: desktop_default_manifest()
                .models
                .into_iter()
                .find(|m| m.slot == "llm")
                .expect("llm in desktop manifest"),
        },
        dl(
            "minimal", "asr", "audiocpp-gguf", "moonshine-streaming-small-q8_0.gguf",
            300_622_464,
            "98731a08788a6dacc5dc56f32f36153f3373629adc7163ac83498a2702f210a9",
            "MIT",
            "Moonshine-Streaming-GGUF/moonshine-streaming-small-q8_0.gguf",
        ),
        dl(
            "minimal", "tts", "audiocpp-gguf", "supertonic-3-q8_0.gguf",
            193_181_124,
            "9afe45ae82a5ffa0a4f0ec4d375ad280a7a2c126e8e1d0699d90514eabc7b918",
            "BigScience OpenRAIL-M",
            "Supertonic-3-GGUF/supertonic-3-q8_0.gguf",
        ),
        // --- optional TTS profiles (set name = profile id) ---
        dl(
            "pocket_gguf", "tts", "audiocpp-gguf", "pocket-tts-english-q8_0.gguf",
            127_867_968,
            "3f71cf6a51f93c2f2e554e98970a3f49fb9a98d0c64bed5a815e65be3d2ff588",
            "CC BY 4.0",
            "PocketTTS-GGUF/english/pocket-tts-english-q8_0.gguf",
        ),
        DownloadEntry {
            set: "tinyasr".to_string(),
            entry: ModelEntry {
                slot: "asr".to_string(),
                engine: "tinyasr".to_string(),
                file: "tinyasr-en-ru-uk.tzf.gz".to_string(),
                bytes: 33_400_935,
                sha256: "5215d4e6c90b9c119f1267862d83833ba5b6ea9c28c5df4ebefe4265e26f2f53"
                    .to_string(),
                license: "Apache-2.0 (Telegram TinyASR; training data YODAS v3 CC BY 3.0)"
                    .to_string(),
                download_url: "https://huggingface.co/TelegramMessenger/TinyASR/resolve/main/models/en-ru-uk.tzf.gz"
                    .to_string(),
            },
        },
        DownloadEntry {
            set: "tinyasr".to_string(),
            entry: ModelEntry {
                slot: "asr-vad".to_string(),
                engine: "tinyasr".to_string(),
                file: "tinyasr-silero-vad.onnx.gz".to_string(),
                bytes: 1_936_861,
                sha256: "4f4fd094f7d05a852d037c5c190c91fd2c0b87047f4f788da63ad7322e7fbc13"
                    .to_string(),
                license: "MIT (Silero VAD, bundled with TinyASR Apache-2.0)".to_string(),
                download_url: "https://huggingface.co/TelegramMessenger/TinyASR/resolve/main/models/silero_vad.onnx.gz"
                    .to_string(),
            },
        },
        dl(
            "pocket_gguf", "tts-embedding", "audiocpp-gguf", "embeddings/alba.safetensors",
            6_194_424,
            "69c32db63ca56843d994f81f343f62e0bf2d73f7e4c9bc73e44bb1110b1d8845",
            "CC BY 4.0",
            "PocketTTS-GGUF/english/embeddings/alba.safetensors",
        ),
        dl(
            "phonon_40m_en", "tts", "audiocpp-gguf", "phonon-40m-en-q8_0.gguf",
            95_281_792,
            "6e13f07a475e43184973ce214db523d60ac5c5d3abce2ffe8896630f2a0e5892",
            "CC BY-NC 4.0 (personal/research only)",
            "Gradium-Phonon-GGUF/40m-en/phonon-40m-en-q8_0.gguf",
        ),
        dl(
            "phonon_40m_en", "tts-embedding", "audiocpp-gguf", "embeddings/default.safetensors",
            256_136,
            "0de1098d1051686a138d068e83ff09deb5053328bc74ec9541a1fdb90bfc24da",
            "CC BY-NC 4.0 (personal/research only)",
            "Gradium-Phonon-GGUF/40m-en/default-voice.safetensors",
        ),
        dl(
            "moss_nano", "tts", "audiocpp-gguf", "moss-tts-nano-100m-q8_0.gguf",
            193_343_328,
            "823b0de64f01f1ee9a168356c1199be500d71ec2f769f0183b416c9e6dbc0abc",
            "OpenMOSS terms (see profile license_note)",
            "MOSS-TTS-Nano-100M-GGUF/moss-tts-nano-100m-q8_0.gguf",
        ),
        dl(
            "qwen3_tts_1_7b_customvoice", "tts", "audiocpp-gguf",
            "qwen3-tts-12hz-1.7b-customvoice-q8_0.gguf",
            2_817_055_200,
            "c8ac3f94b6e73f137c0e7ecc9270bc8faec7a476ff799b87e48844d1d0987ac3",
            "Apache-2.0 (upstream; verify GGUF repack terms)",
            "Qwen3-TTS-12Hz-1.7B-CustomVoice-GGUF/qwen3-tts-12hz-1.7b-customvoice-q8_0.gguf",
        ),
        dl(
            "qwen3_tts_0_6b_base", "tts", "audiocpp-gguf",
            "qwen3-tts-12hz-0.6b-base-q8_0.gguf",
            1_991_217_728,
            "c7d0e6c9485a25ae1f6a4c0796f0023230a0051c44cbd2bd05d73770f2cce637",
            "Apache-2.0 (upstream; verify GGUF repack terms)",
            "Qwen3-TTS-12Hz-0.6B-Base-GGUF/qwen3-tts-12hz-0.6b-base-q8_0.gguf",
        ),
        dl(
            "breeze_tts_2", "tts", "audiocpp-gguf", "breeze-tts-2-q4_0.gguf",
            3_794_800_192,
            "56b3cc598b1f9220b6fb23dc9eaa098a9a1d0cc6604298a76faac79eef4824b8",
            "verify upstream license (profile license_note)",
            "Breeze-TTS-2-GGUF/breeze-tts-2-q4_0.gguf",
        ),
        dl(
            "omnivoice", "tts", "audiocpp-gguf", "omnivoice-q8_0.gguf",
            1_350_296_096,
            "0e5a721edd1b08d9067ef66f40ded609a6b14f5a8445c703f9869736cabd350a",
            "upstream terms (see profile license_note)",
            "OmniVoice-GGUF/omnivoice-q8_0.gguf",
        ),
        dl(
            "chatterbox_turbo", "tts", "audiocpp-gguf", "chatterbox-turbo-q8_0.gguf",
            699_102_368,
            "acf02bed2b9ac94e271a01f556526818161a28009120f2337b9e8e10035c42b6",
            "MIT (upstream code; verify weights terms)",
            "Chatterbox-Turbo-GGUF/chatterbox-turbo-q8_0.gguf",
        ),
        // --- optional LLMs / small ASR (set name selects the file) ---
        DownloadEntry {
            set: "qwen3.5-4b".to_string(),
            entry: ModelEntry {
                slot: "llm".to_string(),
                engine: "llama.cpp".to_string(),
                file: "Qwen3.5-4B-Q4_K_M.gguf".to_string(),
                bytes: 2_740_937_888,
                sha256: "00fe7986ff5f6b463e62455821146049db6f9313603938a70800d1fb69ef11a4".to_string(),
                license: "Apache-2.0".to_string(),
                download_url: "https://huggingface.co/unsloth/Qwen3.5-4B-GGUF/resolve/main/Qwen3.5-4B-Q4_K_M.gguf".to_string(),
            },
        },
        DownloadEntry {
            set: "gemma-e4b".to_string(),
            entry: ModelEntry {
                slot: "llm".to_string(),
                engine: "llama.cpp".to_string(),
                file: "gemma-4-E4B-it-Q4_K_M.gguf".to_string(),
                bytes: 4_977_171_584,
                sha256: "85a896a047553e842f25297ee5b031d64ff30147d9c4af17b1e4b394cd1fab87".to_string(),
                license: "Apache-2.0".to_string(),
                download_url: "https://huggingface.co/unsloth/gemma-4-E4B-it-GGUF/resolve/main/gemma-4-E4B-it-Q4_K_M.gguf".to_string(),
            },
        },
        dl(
            "moonshine-tiny-asr", "asr", "audiocpp-gguf", "moonshine-streaming-tiny-q8_0.gguf",
            60_409_088,
            "0f795f14924dbfe40d2ee0e220382c9b23cd9e89064c6ffb97e236d81f1d7020",
            "MIT",
            "Moonshine-Streaming-GGUF/moonshine-streaming-tiny-q8_0.gguf",
        ),
    ]
}

/// Download sets offered to the user, in display order.
pub fn download_sets() -> Vec<&'static str> {
    vec![
        "minimal",
        "pocket_gguf",
        "phonon_40m_en",
        "moss_nano",
        "qwen3_tts_1_7b_customvoice",
        "qwen3_tts_0_6b_base",
        "breeze_tts_2",
        "omnivoice",
        "chatterbox_turbo",
        "qwen3.5-4b",
        "gemma-e4b",
        "moonshine-tiny-asr",
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("sp-models-{tag}-{nanos}"));
        fs::create_dir_all(&dir).expect("temp dir");
        dir
    }

    fn entry_for(dir: &Path, name: &str, contents: &[u8]) -> ModelEntry {
        fs::write(dir.join(name), contents).expect("write fixture");
        ModelEntry {
            slot: "llm".to_string(),
            engine: "llama.cpp".to_string(),
            file: name.to_string(),
            bytes: contents.len() as u64,
            sha256: sha256_of_file(&dir.join(name)).expect("hash"),
            license: "MIT".to_string(),
            download_url: String::new(),
        }
    }

    #[test]
    fn validation_detects_size_and_hash_mismatch() {
        let dir = temp_dir("validate");
        let entry = entry_for(&dir, "model.gguf", b"weights");
        assert!(validate_entry(&dir, &entry).is_ok());

        let mut wrong_size = entry.clone();
        wrong_size.bytes += 1;
        assert!(matches!(
            validate_entry(&dir, &wrong_size),
            Err(ModelError::SizeMismatch { .. })
        ));

        let mut wrong_hash = entry.clone();
        wrong_hash.sha256 = "0".repeat(64);
        assert!(matches!(
            validate_entry(&dir, &wrong_hash),
            Err(ModelError::HashMismatch { .. })
        ));

        let missing = ModelEntry {
            file: "nope.gguf".to_string(),
            ..entry.clone()
        };
        assert!(matches!(
            validate_entry(&dir, &missing),
            Err(ModelError::MissingFile { .. })
        ));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn import_copies_validates_and_activates() {
        let src_dir = temp_dir("src");
        let dest_dir = temp_dir("dest");
        let src = src_dir.join("my-model.gguf");
        fs::write(&src, b"local weights").expect("write source");

        let mut registry = ModelRegistry::new();
        let entry = registry
            .import_local_file("llm", "llama.cpp", &src, &dest_dir, "Apache-2.0")
            .expect("import works");
        assert_eq!(registry.active_file("llm"), Some("my-model.gguf"));
        assert!(validate_entry(&dest_dir, &entry).is_ok());
        assert_eq!(registry.total_bytes(), entry.bytes);

        // Switching back to an unknown file is rejected.
        assert!(!registry.activate("llm", "unknown.gguf"));
        assert_eq!(registry.active_file("llm"), Some("my-model.gguf"));

        let _ = fs::remove_dir_all(&src_dir);
        let _ = fs::remove_dir_all(&dest_dir);
    }

    #[test]
    fn bundled_manifests_cover_all_slots() {
        for manifest in [android_minimal_manifest(), desktop_default_manifest()] {
            for slot in ["llm", "asr", "tts", "pronunciation"] {
                assert!(manifest.by_slot(slot).is_some(), "missing {slot}");
            }
        }
        // Android and desktop intentionally share the same default LLM
        // file today (Android is parked per ADR-013); the manifests must
        // not drift apart silently.
        assert_eq!(
            android_minimal_manifest().by_slot("llm").expect("llm").file,
            desktop_default_manifest().by_slot("llm").expect("llm").file
        );
    }

    #[test]
    fn tts_profiles_sorted_by_vulkan_rtf_fastest_first() {
        let profiles = tts_profiles();
        let with_rtf: Vec<f32> = profiles.iter().filter_map(|p| p.rtf_vulkan).collect();
        let mut sorted = with_rtf.clone();
        sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        assert_eq!(with_rtf, sorted);
        // Fastest three are the sub-0.1 RTF group.
        assert!(with_rtf[0] < 0.07 && with_rtf[1] < 0.07 && with_rtf[2] < 0.07);
    }

    #[test]
    fn tts_profiles_carry_voices_and_user_scores() {
        let profiles = tts_profiles();
        let by_id = |id: &str| {
            profiles
                .iter()
                .find(|p| p.id == id)
                .unwrap_or_else(|| panic!("profile {id} missing"))
        };
        // Pocket exposes its 25 named English voices; alba is bench default.
        let pocket = by_id("pocket_gguf");
        assert_eq!(pocket.voices.len(), 25);
        assert_eq!(pocket.default_voice, "alba");
        // Qwen3 CustomVoice speakers include Ryan (bench voice).
        let qwen = by_id("qwen3_tts_1_7b_customvoice");
        assert!(qwen.voices.iter().any(|v| v.id == "Ryan"));
        assert_eq!(qwen.user_score, Some(9.0));
        // Phonon carries its non-commercial warning in the profile.
        let phonon = by_id("phonon_40m_en");
        assert!(phonon.license_note.contains("CC BY-NC"));
        // User listening scores from the 1-minute demo round.
        assert_eq!(by_id("breeze_tts_2").user_score, Some(9.0));
        assert_eq!(by_id("omnivoice").user_score, Some(8.5));
        assert_eq!(by_id("moss_nano").user_score, Some(8.5));
        assert_eq!(by_id("chatterbox_turbo").user_score, Some(8.0));
        // Every profile's default voice must exist in its voice list
        // ("default" is the adapter-level no-override sentinel and is
        // always acceptable).
        for profile in &profiles {
            assert!(
                profile.default_voice == "default"
                    || profile.voices.iter().any(|v| v.id == profile.default_voice),
                "{} default voice {:?} not in voice list",
                profile.id,
                profile.default_voice
            );
        }
    }

    #[test]
    fn download_catalog_is_fully_pinned_and_https() {
        let catalog = download_catalog();
        assert!(!catalog.is_empty());
        for item in &catalog {
            let e = &item.entry;
            assert!(e.is_pinned(), "{} must be pinned", e.file);
            assert!(
                e.download_url.starts_with("https://"),
                "{} url must be https: {}",
                e.file,
                e.download_url
            );
            // No path traversal in catalog destinations.
            assert!(!e.file.contains(".."), "{} escapes models dir", e.file);
            assert!(!e.file.starts_with('/'), "{} must be relative", e.file);
        }
        // Minimal set = default LLM + ASR + default TTS.
        let minimal: Vec<&str> = catalog
            .iter()
            .filter(|c| c.set == "minimal")
            .map(|c| c.entry.file.as_str())
            .collect();
        assert_eq!(minimal.len(), 3);
        // Every audiocpp TTS profile has a downloadable set.
        for profile in tts_profiles() {
            if profile.engine == "audiocpp-gguf" {
                assert!(
                    catalog
                        .iter()
                        .any(|c| c.set == profile.id || c.entry.file == profile.model_file),
                    "no download entry for profile {} ({})",
                    profile.id,
                    profile.model_file
                );
            }
        }
    }

    #[test]
    fn import_refuses_to_overwrite_different_existing_file() {
        let src_dir = temp_dir("reimport-src");
        let dest_dir = temp_dir("reimport-dest");
        let src = dest_dir.join("model.gguf");
        fs::write(&src, b"original bytes").expect("write existing");
        let other = src_dir.join("model.gguf");
        fs::write(&other, b"different bytes!").expect("write other");
        let mut registry = ModelRegistry::new();
        let err = registry
            .import_local_file("llm", "llama.cpp", &other, &dest_dir, "MIT")
            .expect_err("different bytes same name must be refused");
        assert!(matches!(err, ModelError::HashMismatch { .. }));
        // Original bytes untouched.
        assert_eq!(fs::read(&src).expect("read back"), b"original bytes");
        let _ = fs::remove_dir_all(&src_dir);
        let _ = fs::remove_dir_all(&dest_dir);
    }
}

