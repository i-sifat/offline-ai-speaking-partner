# Technology Decisions (Architecture Decision Records)

Each ADR records: recommendation, alternatives, evidence, risk, migration strategy, and decide-now vs defer.

---

## ADR-001 — Build the application from scratch; reuse engines, not applications

- **Decision:** No fork of Engclaw, Mimora, or PocketPal. Reuse sherpa-onnx, llama.cpp, Kokoro, Moonshine, Pronunciada/ZIPA as libraries/models.
- **Alternatives:** Fork Engclaw (desktop-complete) / Mimora (scoring-complete) / PocketPal (Android-complete).
- **Evidence:** Engclaw is Electron/TypeScript, GPL-3.0, downloads models, desktop-only, external-provider LLM **[D: https://github.com/pikann/engclaw]**; Mimora is Python + `llama-server` subprocess, 16 GB RAM **[D: https://github.com/vikonix/Mimora]**; PocketPal is React Native, HF downloads, no pronunciation **[D: https://github.com/a-ghorbani/pocketpal-ai]**.
- **Risk:** Medium — more upfront work than a fork; mitigated by engine reuse and phased roadmap.
- **Migration:** n/a (greenfield). Engine swaps remain possible behind traits (ADR-012).
- **Timing:** Decide now. This is the load-bearing decision.

## ADR-002 — Rust shared core + Kotlin Android shell (Architecture B)

- **Decision:** Platform-independent logic in Rust; Android UI/services/audio in Kotlin; desktop shell in Rust reusing the core.
- **Alternatives:** A (all-Rust incl. Android UI), C (Kotlin-led), D (separate implementations). Comparison in `SYSTEM_ARCHITECTURE.md` §8.
- **Evidence:** UniFFI/Rust↔Kotlin is the documented Mozilla pattern **[D: https://mozilla.github.io/application-services/book/android-faqs.html , https://mozilla.github.io/uniffi-rs/]**; Android foreground-service/microphone rules are Kotlin-framework APIs **[D: https://developer.android.com/develop/background-work/services/fgs/service-types]**.
- **Risk:** Medium — bridge debugging (see ADR-003).
- **Migration:** Core traits isolate logic; worst case the Kotlin shell calls a thinner Rust API.
- **Timing:** Decide now.

## ADR-003 — UniFFI for Rust↔Kotlin (core API); direct JNI/AAR for sherpa-onnx and llama.cpp

- **Decision:** UniFFI (UDL/proc-macros) for our own Rust core API (value types, async callbacks → Kotlin data classes/sealed exceptions). sherpa-onnx via its **official Kotlin AAR API** (no Rust wrapper — avoids double ONNX-Runtime bridging). llama.cpp via NDK-built `.so` + thin JNI (either hand-written Kotlin JNI or a small UniFFI shim — spike decides).
- **Alternatives:** Hand-written JNI everywhere; `flutter_rust_bridge` (no Flutter here); Rust `sherpa-onnx` crate for everything (extra FFI layer + version coupling for marginal gain on Android).
- **Evidence:** UniFFI generates idiomatic Kotlin bindings incl. typed exceptions **[D: https://mozilla.github.io/uniffi-rs/latest/kotlin/gradle.html]**; sherpa-onnx ships Kotlin API + prebuilt AAR **[D: https://github.com/k2-fsa/sherpa-onnx]**; PocketPal proves llama.cpp-over-JSI and whisper.cpp bridging work on Android, but via React Native (not copied) **[D]**.
- **Risk:** Medium-high — UniFFI async/callback ergonomics and `.so` naming/loading pitfalls are documented (loader expects its own library name; copy/rename errors fail at first call) **[D: https://github.com/mozilla/uniffi-rs issues/guides]**. Mitigation: keep the UniFFI surface tiny (≤15 functions, no streaming object graphs — streams stay Kotlin-side, core calls are turn-level).
- **Migration:** If UniFFI hurts, collapse to JNI for the same ≤15 functions; core logic unchanged.
- **Timing:** Decide now (UniFFI for core); defer llama.cpp JNI-vs-shim detail to Spike S2.

## ADR-004 — llama.cpp linked in-process (no `llama-server` subprocess, no Ollama)

- **Decision:** Link llama.cpp as a library (`.so`/static) on both platforms; GGUF files bundled/imported.
- **Alternatives:** Mimora-style `llama-server` subprocess; Ollama (forbidden by brief); PocketPal-style `llama.rn` (React Native — rejected with RN).
- **Evidence:** Official Android example + arm64 CPU/GPU/NPU release artefacts exist **[D: https://github.com/ggml-org/llama.cpp/blob/master/docs/android.md]**; React Native is excluded by requirement, so the RN bridge is not an option.
- **Risk:** Medium — NDK/CMake build maintenance for llama.cpp + GPU/NPU backend variance across SoCs. Mitigation: CPU-first (universal), GPU/NPU as opportunistic acceleration with CPU fallback, pinned llama.cpp commit.
- **Migration:** Engine trait allows swapping to a maintained AAR wrapper (e.g. `ffmpegkit-maintained/llama-android`) if NDK maintenance proves heavier than expected **[D: https://github.com/ffmpegkit-maintained/llama-android]**.
- **Timing:** Decide now (in-process); spike S2 validates build + tok/s on target hardware.

## ADR-005 — sherpa-onnx as the single ASR/VAD/TTS/KWS runtime

- **Decision:** One engine (sherpa-onnx C++ core + ONNX Runtime) provides streaming ASR (Moonshine), VAD (Silero), TTS (Kokoro int8), forced alignment (utility), and optional keyword spotting. Version pinned; only needed modules shipped.
- **Alternatives:** whisper.cpp for ASR + separate TTS stack (PocketPal shape); direct ONNX Runtime everywhere (more glue code).
- **Evidence:** Apache-2.0 code, Android/Kotlin/Rust APIs, prebuilt APKs/AAR **[D: https://github.com/k2-fsa/sherpa-onnx]**; downstream Android TTS/ASR apps built on it **[D]**.
- **Risk:** Medium — per-model licences vary (some converted models are not Apache-2.0) **[D]**; large API surface tempts scope creep. Mitigation: per-model licence manifest, module allow-list.
- **Migration:** whisper.cpp fallback profile exists (ADR-006); TTS could move to direct ONNX Kokoro if sherpa TTS regresses.
- **Timing:** Decide now; Spike S1 validates latency/footprint on target phone.

## ADR-006 — ASR: Moonshine (streaming, sherpa int8) default; whisper.cpp fallback

- **Decision:** Default ASR = Moonshine tiny/base int8 via sherpa-onnx **streaming** (low partial latency). whisper.cpp (e.g. base/small q5) is a documented fallback/importable profile, not bundled by default.
- **Alternatives:** whisper.cpp-only (PocketPal); Zipformer streaming ASR in sherpa.
- **Evidence:** Moonshine designed for edge real-time transcription, tiny 27M/base 61M **[D: https://github.com/usefulsensors/moonshine]**; sherpa int8 bundles exist (file-size variance by bundle contents) **[D]**; whisper.cpp sizes/RAM documented (tiny 75 MiB/273 MB … small 466 MiB/852 MB) **[D: https://github.com/ggml-org/whisper.cpp]**; Engclaw uses Moonshine for display transcription, not scoring **[D]**.
- **Risk:** High-ish — Moonshine WER on the user's accented English is unmeasured; streaming-variant naming is confusing (original tiny/base vs Streaming tiny/small/medium). Mitigation: pin exact checkpoint by hash; benchmark WER on user recordings (Spike S1); whisper fallback path designed from day one.
- **Migration:** `AsrEngine` trait; swapping default = manifest + profile change.
- **Timing:** Decide now (default + fallback); checkpoint choice deferred to S1 results.

## ADR-007 — Pronunciation: Pronunciada (ZIPA-based, 52 MB) spike-gated; ZIPA+GOP in Rust as fallback

- **Decision:** v1 pronunciation engine = Pronunciada model (52 MB [D]) + adapters + calibration, integrated via ONNX Runtime. **Gate:** Android spike S3 must demonstrate correct Kotlin/JNI (or UniFFI) execution + scores agreeing with desktop reference on sample files. If S3 fails, fall back to ZIPA-small ONNX phone posteriors + Rust lattice/GOP scorer (lower accuracy, fully in our control).
- **Alternatives:** Engclaw-style wav2vec2-large phone model (1.26 GB fp32, int8 rejected upstream — too heavy for Android) **[D]**; Mimora phoneme/acoustic engines (Python — forbidden runtime); MFA (workstation tooling only).
- **Evidence:** Pronunciada: 52 MB shared model, calibrated 0–1 per-phoneme probabilities, C++/WASM builds, iPhone timing reported **[MU: https://github.com/moglearn/pronunciada]**; ZIPA alone ranks pairs 62.1% vs Pronunciada 83.9% on upstream's six-language benchmark — raw phones ≠ scores **[MU]**.
- **Risk:** High — Android binding unverified; upstream numbers are on Apple silicon/iPhone, not target-class Android; English (`en-US`) adapter quality for *this user* is unmeasured.
- **Migration:** Both paths sit behind `PronunciationEngine`; UI consumes calibrated scores + evidence, never raw phone strings.
- **Timing:** Decision recorded now; **final commit deferred to Spike S3** (before Phase 4 of roadmap).

## ADR-008 — TTS: Kokoro-82M int8 via sherpa-onnx; sentence-streaming; no emotion claims

- **Decision:** Bundled Kokoro int8 ONNX (≈86–93 MB class [D]) through sherpa-onnx; en-US voice default, en-GB voice in later profile. Synthesis is sentence-chunked for streaming.
- **Alternatives:** Piper/VITS voices (smaller, less natural); direct ONNX Kokoro (more glue).
- **Evidence:** 82M params, Apache-2.0, fp32 326 MB / int8 92.4 MB / q8f16 86 MB file sizes **[D: https://huggingface.co/onnx-community/Kokoro-82M-ONNX]**; Engclaw ships ≈93 MB int8 **[D]**.
- **Risk:** Low-medium — first-audio latency on low-end SoCs unmeasured (Spike S1); no emotional prosody control (accepted limitation, communicated in `PROJECT_VISION.md`).
- **Migration:** TTS trait + sherpa voice swap; Piper profile possible later.
- **Timing:** Decide now.

## ADR-009 — LLM: Qwen2.5-class GGUF Q4_K_M (1.5B Android / 3B desktop defaults)

- **Decision:** Default bundled LLM = a 1.5B-class instruction GGUF at Q4_K_M on Android (file ≈1065.6 MB for Qwen2.5-1.5B [D]) and 3B-class Q4_K_M on desktop. Exact checkpoint chosen by Spike S2 conversation-quality check; any GGUF importable thereafter.
- **Alternatives:** 0.5B (smallest footprint, weaker conversation), Gemma/Phi families (also GGUF-available; PocketPal supports Gemma/Qwen/Phi/Llama GGUFs [D]).
- **Evidence:** Community Android reports ~9–10 tok/s for 1.5B Q4-class on mid-range ARM **[D, community — planning range only]**; Qwen2.5 GGUF context defaults to 8192 in metadata despite 32k config **[D]** (KV budget accordingly).
- **Risk:** Medium — 1.5B conversation quality/repetition; thermals over 30 min. Mitigations: system-prompt + repetition controls in llama.cpp params, context truncation policy, thermal benchmark gate.
- **Migration:** GGUF swap = manifest change (no code change) — this is the model-swapping requirement working as designed.
- **Timing:** Class/quant decide now; exact checkpoint deferred to S2.

## ADR-010 — Android background: notification invitation + user-started microphone foreground service; no always-on mic

- **Decision:** Scheduled invitations = local notification (exact alarm where granted). Microphone foreground service (`foregroundServiceType="microphone"`, `RECORD_AUDIO` + `FOREGROUND_SERVICE_MICROPHONE`) starts only from user-visible actions (tap, app foreground, or user-requested exact-alarm path). Wake-word always-on = post-v1, opt-in, foreground-service-bound only.
- **Alternatives:** Background service start from alarm without user action (restricted since Android 12; typed FGS required since Android 14/API 34, stricter on API 35) **[D: https://developer.android.com/develop/background-work/services/fgs/restrictions-bg-start , https://developer.android.com/about/versions/14/changes/fgs-types-required]**.
- **Evidence:** Platform restrictions documented above; force-stop removes alarms/services until relaunch (user must be told).
- **Risk:** Medium — OEM battery killers (Xiaomi/Oppo/Vivo) may still kill the service; mitigated by UX copy + battery-optimisation exemption request flow + `BOOT_COMPLETED` reschedule (where allowed).
- **Migration:** Invitation delivery can degrade gracefully to in-app reminders.
- **Timing:** Decide now. Never propose impossible always-on mic.

## ADR-011 — Storage: SQLite (rusqlite) in Rust core; app-private files for models

- **Decision:** Sessions/scores/settings in SQLite; model files in app-private storage (Android `filesDir`, desktop app-data dir) with manifest + hashes. No Room/DataStore duplication across the bridge; Kotlin reads via core API.
- **Alternatives:** Room on Android + rusqlite on desktop (two schemas); flat JSON files (fragile).
- **Risk:** Low. Migration: schema versioning+migrations from v1.
- **Timing:** Decide now.

## ADR-012 — Everything swappable behind traits; pin versions; defer only where spiked

- **Decision:** `AsrEngine/TtsEngine/LlmEngine/PronunciationEngine/WakeWordEngine` traits; pinned engine versions + per-model hash/licence manifest; any component may be replaced without core redesign.
- **Evidence:** Small-community upstream risk across Pronunciada/ZIPA/sherpa conversions (Section 5 of `EXISTING_PROJECT_COMPARISON.md`).
- **Timing:** Decide now (architecture), defer component finals to spikes S1–S3.

### Decision-risk summary

| ADR | Decision | Risk | Decide now / defer |
|---|---|---|---|
| 001 | Build from scratch, reuse engines | Medium | Now |
| 002 | Rust core + Kotlin Android | Medium | Now |
| 003 | UniFFI core; AAR/JNI engines | Med-high | Now (llama detail → S2) |
| 004 | llama.cpp in-process | Medium | Now (validate S2) |
| 005 | sherpa-onnx single speech runtime | Medium | Now (validate S1) |
| 006 | Moonshine default, whisper fallback | Med-high | Now (checkpoint → S1) |
| 007 | Pronunciada spike-gated, ZIPA+GOP fallback | **High** | **Defer final to S3** |
| 008 | Kokoro int8 TTS | Low-med | Now |
| 009 | 1.5B/3B Q4_K_M GGUF defaults | Medium | Class now, checkpoint → S2 |
| 010 | No always-on Android mic | Medium | Now |
| 011 | SQLite in Rust core | Low | Now |
| 012 | Traits + pinning | Low | Now |
| 013 | Desktop-only v1 (Android deferred) | Low | Now (user decision, 25 Dec 2026) |

## ADR-013 — Desktop-only v1; Android deferred, not cancelled

- **Decision (user-approved 25 Dec 2026):** V1 ships a Linux desktop application only. The Android app (`ANDROID_IMPLEMENTATION.md`) is deferred until the desktop version is stable; it is not cancelled, and the Rust core is kept platform-independent so Android remains addable without redesign.
- **Rationale presented to the user:** Android is not technically necessary for the core product (conversation, TTS, pronunciation coaching all work on desktop with more RAM, easier audio devices, a feasible background daemon/wake word, and no Java/Android SDK or tied-to-a-phone spike gating). Its costs — typed foreground-service restrictions, OEM battery killers, RAM/thermal ceilings, smaller models — are deferred until mobile use is actually wanted.
- **Consequences:** Phase 0 gate becomes desktop spikes (sherpa-onnx Linux prebuilt, llama.cpp Linux build + GGUF tok/s) runnable on the development host itself. `RESOURCE_BUDGET.md` Android rows become post-v1 references; the desktop-default profile (3B-class LLM) becomes the v1 bundled default. ADR-002's Kotlin shell is parked, not deleted, and `ANDROID_IMPLEMENTATION.md` remains the design record.
- **Risk:** Low — the core was already platform-independent; only platform shells change.
- **Migration back:** Add the Kotlin shell + UniFFI bridge per ADR-002/003 when Android is scheduled; engines and models carry over.
