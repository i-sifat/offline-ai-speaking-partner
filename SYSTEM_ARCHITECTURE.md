# System Architecture

**Recommendation (Architecture B/C hybrid):** a shared **Rust core** owns all platform-independent logic; **native Kotlin** owns the Android shell (UI, services, permissions, audio devices); **sherpa-onnx** and **llama.cpp** are linked in-process as native libraries on both platforms; the pronunciation model runs via ONNX Runtime behind a Rust trait. One process per app, no microservices, no server subprocess. Full comparison of alternatives A–D is in Section 8; binding decisions are ADRs in `TECHNOLOGY_DECISIONS.md`.

## 1. Guiding principles

1. **In-process first.** A separate process is justified only where Android forces it (the foreground service lifecycle) — and even there, the service hosts the same in-process Rust core; it does not talk to a daemon.
2. **Engines behind traits.** ASR/TTS/LLM/pronunciation/wake-word are interfaces (`AsrEngine`, `TtsEngine`, `LlmEngine`, `PronunciationEngine`, `WakeWordEngine`) in the Rust core. Platform implementations wrap sherpa-onnx/llama.cpp/ONNX. Swapping a model = new manifest entry + implementation binding, not redesign.
3. **Kotlin owns Android, Rust owns logic, C++ owns inference.** Rust is not forced into sherpa-onnx's C++ core or Android's service model; Kotlin is not forced into scoring/state-machine logic.
4. **Unload aggressively.** Models load lazily and unload when idle/memory pressure demands. Simultaneous residency of LLM + ASR + TTS + pronunciation is the exception (during scoring), not the steady state.

## 2. Component diagram

```mermaid
flowchart TB
    subgraph ANDROID["Android app (Kotlin)"]
        UI["Compose UI<br/>conversation screen, settings, model import"]
        SVC["Foreground mic service<br/>type=microphone, notification"]
        AUD["AudioRecord / AudioTrack<br/>echo cancellation, focus"]
        UI --> SVC
        SVC --> AUD
    end
    subgraph CORE["Rust core (shared, UniFFI to Kotlin)"]
        CM["ConversationManager<br/>turn-taking, barge-in, correction policy"]
        MR["ModelRegistry + Manifest<br/>hash validation, profiles, storage"]
        DB["Local store (SQLite via rusqlite)<br/>sessions, scores, history"]
        DSP["Prosody DSP (pure Rust)<br/>F0, rate, pauses, energy"]
        PE["PronunciationScorer<br/>alignment, GOP/calibration glue"]
        CM --> MR
        CM --> DB
        CM --> PE
        PE --> DSP
    end
    subgraph ENG["Native engines (bundled, in-process)"]
        SH["sherpa-onnx (AAR/.so)<br/>Moonshine streaming ASR · Silero VAD · Kokoro TTS · KWS"]
        LL["llama.cpp (.so)<br/>GGUF LLM, CPU/GPU/NPU fallback"]
        ORT["ONNX Runtime<br/>Pronunciada/ZIPA 52 MB"]
    end
    SVC --> CM
    AUD --> SH
    CM --> SH
    CM --> LL
    PE --> ORT
    MR --> SH
    MR --> LL
    MR --> ORT
```

## 3. Rust core responsibilities

| Module | Responsibility | Explicitly not responsible for |
|---|---|---|
| `conversation` | Session state machine (Idle→Listening→Thinking→Speaking→Scoring→Idle), streaming LLM consumption, sentence-segmented TTS queue, barge-in, correction policy, context/memory truncation | Audio device I/O, Android lifecycle |
| `models` | Registry, manifest parsing, SHA-256 validation, profile resolution (Android-minimal vs desktop), import-from-local-file, storage accounting | Downloading anything |
| `pronunciation` | Reference phonemes (lexicon/G2P data tables), alignment result handling, score calibration constants, feedback selection/ranking | The ONNX graph itself (engine adapter) |
| `audio` (shared types + DSP) | Sample-format contracts (16 kHz mono f32), prosody features, loudness/rate/pause metrics | Platform capture/playback |
| `store` | SQLite schema: sessions, turns, per-phoneme scores, user settings, model-import records; retention/pruning | Sync/cloud |
| `engines` (traits + platform impls) | `AsrEngine`, `TtsEngine`, `LlmEngine`, `PronunciationEngine`, `WakeWordEngine` traits; Android impls bind sherpa AAR / llama JNI; desktop impls bind sherpa C API / llama.cpp Rust bindings | UI |

## 4. Conversation loop (one turn)

```mermaid
sequenceDiagram
    participant U as User
    participant K as Kotlin shell/service
    participant C as Rust ConversationManager
    participant S as sherpa-onnx (VAD+Moonshine)
    participant L as llama.cpp (GGUF)
    participant T as sherpa-onnx Kokoro TTS
    participant P as Pronunciada/ZIPA

    U->>K: starts conversation (tap / invitation tap)
    K->>C: start_session(profile, correction_policy)
    C->>S: open stream (VAD segmentation)
    U->>S: speaks
    S-->>C: final transcript + audio buffer
    C->>P: score(audio, intended=intended transcript)
    Note over C,P: scoring is async; conversation does not wait beyond a short budget
    C->>L: chat(context + transcript) [streaming]
    L-->>C: tokens
    C->>T: enqueue sentences as they complete
    T-->>U: spoken reply (barge-in monitored by VAD)
    C-->>K: turn events (transcript, reply, scores, corrections)
    Note over C,K: CorrectionPolicy decides: none / post-turn note / session summary
```

Key properties:

- **Perceived latency** = ASR finalisation + LLM time-to-first-sentence + TTS first-audio, not full-reply generation. Sentence-segmented TTS streaming is how PocketPal-class voice modes operate **[D]** and is required here.
- **Scoring budget:** pronunciation scoring runs after ASR final, in parallel with early LLM streaming where RAM allows, else immediately after the reply starts; a hard timeout (profile-dependent, e.g. 2 s) degrades to "unscored turn" rather than stalling conversation. **[A — tune in benchmarks]**
- **Barge-in:** VAD speech during TTS playback → stop `AudioTrack`, cancel pending TTS sentences, truncate LLM stream, transition to Listening. Echo cancellation (Android `AcousticEchoCanceler`/platform AEC where available) reduces self-triggering; playback ducking is a fallback.

## 5. Data flow contracts

- Audio: 16 kHz, mono, float32 PCM between Kotlin/USB/desktop capture and engines. Resampling (48 kHz device → 16 kHz) happens at the platform edge.
- Events (Rust→Kotlin/desktop UI): `SessionStarted`, `PartialTranscript`, `FinalTranscript`, `ReplyDelta`, `SpeechStarted/Finished`, `TurnScored{phonemeScores, wordScores, prosody}`, `CorrectionSuggested`, `ModelLoaded/Unloaded`, `Error{code,message}`. UniFFI-compatible value types (ADR-003).
- Persistence: SQLite in app-private storage. Raw audio retained only if the user enables "keep recordings for review" (default: keep scores + transcripts, delete audio after scoring). No network-backed storage anywhere.

## 6. Model profiles

Profiles resolve which bundled/imported files fill each engine slot (details in `MODEL_STRATEGY.md`):

| Profile | LLM | ASR | TTS | Pronunciation |
|---|---|---|---|---|
| Android minimal | 1.5B Q4_K_M GGUF (~1.07 GB) [D] | Moonshine tiny int8 (sherpa) | Kokoro int8 (~93 MB) [D] | Pronunciada 52 MB [D] |
| Android quality (imported models only) | 3B Q4_K_M GGUF [E ~1.9 GB] | Moonshine base / Whisper base-q5 (imported) | Kokoro int8/fp16 | Pronunciada/ZIPA |
| Desktop default | 3B Q4_K_M | Moonshine base streaming | Kokoro int8 | Pronunciada/ZIPA |
| Desktop quality | 7–8B Q4_K_M (imported) | streaming + offline refine | Kokoro fp16 | Pronunciada/ZIPA |

Defaults are **bundled in the installer**; "quality" rows are reached only by importing local files. No profile ever downloads.

## 7. Platform split

- **Android:** Kotlin (Compose UI) + foreground `microphone`-type service + UniFFI Rust core + sherpa AAR (Kotlin API) + llama.cpp `.so` (JNI). See `ANDROID_IMPLEMENTATION.md`.
- **Desktop:** Rust core + Rust GUI (toolkit decided in `DESKTOP_IMPLEMENTATION.md`) + sherpa-onnx Rust/C-API bindings + llama.cpp Rust bindings; optional background daemon mode sharing the same core. See `DESKTOP_IMPLEMENTATION.md`.

## 8. Alternatives considered

| Option | Description | Performance | Memory | Build complexity | Android fit | Desktop fit | Verdict |
|---|---|---|---|---|---|---|---|
| A. Entirely Rust | Rust UI too (egui/iced/Tauri) | High | Low | Medium | Poor: Android services/permissions/audio still need Kotlin/JNI shims; Rust Android UI is not the reliable path for foreground-service types | Good | Rejected as sole strategy; Rust still primary for logic |
| **B. Rust core + Kotlin Android (chosen)** | UniFFI bridge; sherpa Kotlin AAR; llama.cpp JNI | High | Low–medium | Medium (one bridge to maintain) | **Best** | Core reused; desktop shell separate | **SELECTED** |
| C. Kotlin-led, Rust only inference glue | Logic duplicated in Kotlin world | Medium | Medium | Low initially, high long-term (two logic homes) | Good | Poor (desktop would need Kotlin/JVM or rewrite) | Rejected: defeats shared-core goal |
| D. Separate implementations, shared formats only | Android Kotlin app + desktop Rust app, common GGUF/ONNX/manifest | High each | Low each | High (everything twice) | Good | Good | Rejected for a solo/small team: double the conversation/scoring/registry code |

Option B is also the industry-proven shape (Mozilla Application Services/UniFFI pattern for Rust↔Kotlin) **[D: https://mozilla.github.io/application-services/book/android-faqs.html]**.

## 9. Failure behaviour

- Engine load failure → session blocked with a specific, actionable error (missing/corrupt model file + hash), other functions (e.g. text chat) still usable.
- ASR silence/noise hallucination → VAD gating + confidence floor; empty turns produce no LLM call.
- Thermals/RAM pressure (Android `onTrimMemory`) → unload pronunciation model first, then LLM KV truncation, then TTS voice cache.
- Crash safety: sessions/scores are committed per turn; a crash loses at most the in-flight turn.
