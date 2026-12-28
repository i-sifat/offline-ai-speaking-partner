# Repository Structure

Monorepo, in-process architecture. The Rust core is the single source of truth for logic; platform shells are thin. No microservices, no server processes.

```
offline-speaking-partner/
├── Cargo.toml                  # workspace root (Rust core + desktop)
├── Cargo.lock
├── README.md                   # → docs/01 in the proposal set (copy/symlink at repo creation)
├── docs/                       # the 15 proposal documents + ADRs + user guide
│
├── core/                       # ── Rust shared core (platform-independent) ──
│   ├── Cargo.toml
│   └── src/
│       ├── lib.rs              # public API surface (UniFFI-exported)
│       ├── conversation/       # ConversationManager, state machine, correction policy, memory
│       ├── engines/            # traits: AsrEngine, TtsEngine, LlmEngine, PronunciationEngine, WakeWordEngine
│       ├── models/             # ModelRegistry, manifest types, hash validation, profiles, import
│       ├── pronunciation/      # reference phonemes (en-US; en-GB later), alignment handling, calibration glue, feedback selection
│       ├── prosody/            # pure-Rust DSP: F0/energy/rate/pause features
│       ├── store/              # SQLite schema + migrations (rusqlite), repositories
│       ├── config/             # settings types, correction policy, profile selection
│       └── events.rs           # Rust↔shell event/value types (UniFFI-compatible)
│
├── ffi/                        # ── UniFFI bindings ──
│   ├── speaking_partner.udl    # (or proc-macro annotations) — core API for Kotlin
│   └── build.rs                # binding generation glue
│
├── engines-android/            # ── Android native engine glue ──
│   ├── sherpa/                 # Kotlin wrappers over sherpa-onnx AAR (ASR/VAD/TTS/KWS adapters → core traits)
│   ├── llama/                  # JNI glue for llama.cpp (.so built by NDK/CMake) → LlmEngine
│   └── pronun/                 # ONNX Runtime glue for Pronunciada/ZIPA → PronunciationEngine (Spike S3)
│
├── engines-desktop/            # ── Desktop engine impls (Rust) ──
│   ├── sherpa-rs/              # sherpa-onnx C-API bindings → Asr/Tts traits
│   ├── llama-rs/               # llama.cpp Rust bindings → LlmEngine
│   └── pronun-rs/              # ort crate → PronunciationEngine
│
├── android/                    # ── Kotlin Android app ──
│   ├── app/src/main/
│   │   ├── kotlin/.../ui/          # Compose screens: conversation, history, settings, model import
│   │   ├── kotlin/.../service/     # ConversationService (FGS microphone), InvitationReceiver/AlarmScheduler
│   │   ├── kotlin/.../audio/       # AudioRecord/AudioTrack, AEC/noise suppression, focus handling
│   │   ├── kotlin/.../bridge/      # UniFFI-generated bindings + thin adapters to engines-android
│   │   └── AndroidManifest.xml     # FGS type, permissions, boot receiver
│   ├── app/src/main/assets/models/ # BUNDLED default models (Android minimal profile) + models.json manifest
│   └── app/build.gradle.kts        # abiFilters arm64-v8a (+x86_64 debug), AAR deps, packaging
│
├── desktop/                    # ── Rust desktop app ──
│   ├── src/main.rs             # app entry (GUI + optional --daemon headless core host)
│   ├── src/ui/                 # conversation UI, settings, model import
│   ├── src/audio/              # cpal capture/playback, device selection
│   ├── src/daemon/             # scheduled invitations, notifications, autostart (opt-in)
│   └── resources/models/       # BUNDLED desktop-default models + models.json
│
├── models/                     # ── Model governance (no model binaries in git) ──
│   ├── manifests/
│   │   ├── android-minimal.json    # pinned files: name, size, sha256, licence, engine slot
│   │   ├── desktop-default.json
│   │   └── desktop-quality.json    # import-only expectations (files not shipped)
│   ├── licenses/                   # per-model licence texts/NOTICE aggregation
│   └── README.md                   # how to fetch+verify a pinned file into a build (build-time only)
│
├── data/                       # ── Lexicon / G2P tables (checked in, small) ──
│   ├── lexicon-en-us.tsv           # word → phonemes + stress (CMU-style; licence-checked subset)
│   ├── lexicon-en-gb.tsv           # later profile
│   └── g2p-rules...                # fallback grapheme→phoneme for OOV words
│
├── tests/
│   ├── core/                       # Rust unit/integration (state machine with fake engines)
│   ├── android/                    # Kotlin unit + instrumented (service, permissions, audio)
│   ├── golden/                     # fixed audio fixtures + expected scores (regression)
│   └── corpus/                     # user's benchmark recordings + human ratings (not shipped in app)
│
├── benches/                    # criterion benches (core) + on-device benchmark harness (scripts)
├── scripts/
│   ├── fetch-pinned-models.sh      # BUILD-TIME only: downloads pinned files by hash into assets (never at runtime)
│   ├── verify-models.sh            # sha256 + licence manifest check
│   ├── package-android.sh          # assemble signed APK/AAB with bundled models
│   └── package-desktop.sh          # assemble installer/AppImage/deb with bundled models
└── .github/workflows/          # CI: core tests, Android build, model-hash verification, size reporting
```

## Module responsibilities (one line each)

- **`core/conversation`** — owns the turn-taking state machine, LLM streaming consumption, sentence TTS queueing, barge-in, correction policy, bounded memory. The product's brain; fully testable with fake engines.
- **`core/engines`** — traits only. No ONNX/GGUF knowledge leaks above this layer.
- **`core/models`** — registry/manifest/validation/profiles/import/storage accounting. Answers "what is installed, is it intact, which profile uses it".
- **`core/pronunciation`** — reference-phoneme lookup, alignment-result interpretation, calibration constants, feedback ranking ("which errors are worth mentioning"). Engine-agnostic.
- **`core/prosody`** — deterministic DSP features (F0, energy, rate, pauses). Pure Rust, unit-tested with synthetic signals.
- **`core/store`** — SQLite persistence. One schema for both platforms.
- **`ffi`** — the only Rust↔Kotlin contract. Deliberately tiny.
- **`engines-android`** — adapters from sherpa AAR / llama JNI / ONNX Runtime to core traits. No business logic.
- **`engines-desktop`** — Rust-side adapters equivalents.
- **`android/…/service`** — Android lifecycle only: FGS, notifications, alarms, permissions plumbing.
- **`android/…/audio`** — `AudioRecord`/`AudioTrack`, AEC/NS, audio focus. Feeds the core normalized 16 kHz mono f32.
- **`desktop/…/daemon`** — optional headless/background mode: scheduler + notifications sharing the same core in-process.
- **`models/`** — governance: pinned manifests (hash+size+licence) are the contract between "shipped" and "verified". Binaries fetched at **build time** by script, never at runtime, never committed to git.
- **`data/`** — small checked-in text tables (lexicon/G2P). Licence of the source lexicon must be recorded in `models/licenses/` before shipping.
- **`tests/corpus`** — the user's own validation recordings + human ratings; **excluded from app packages** (test-only).

## Deliberate exclusions

- No `server/` directory (no `llama-server`, no Ollama, no HTTP API in v1).
- No `python/` directory (no Python runtime anywhere in the shipped app; offline analysis tooling, if ever needed, lives outside the shipped artefact and is documented separately).
- No `web/` frontend (no Electron/React Native/Flutter).
- No split of `core` into micro-crates beyond workspace practicality — modules, not microservices.
