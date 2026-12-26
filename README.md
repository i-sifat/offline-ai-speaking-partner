# Standalone Offline AI Speaking Partner — Research & Architecture Proposal

**Status:** Research proposal only. No implementation has started.
**Research date:** 25 December 2026
**Target accents (v1):** American English (`en-US`). British English (`en-GB`) is a later, separate target profile.
**Operating principle:** Fully offline, bundled models, no account, no cloud, no Python runtime, no runtime downloads.

> Every factual claim in this document set is labelled **[Documented]**, **[Estimate]**, or **[Assumption]** and carries a source URL where a source exists. Anything not measured on target hardware is an estimate, not a benchmark.

## 1. What this project is

A personal, local-first conversational partner and pronunciation coach:

- The user starts a conversation manually, or accepts a scheduled invitation shown as a local notification.
- Speech is transcribed on-device, answered by a local LLM, and spoken back by a local TTS voice.
- Pronunciation feedback is continuous but **non-interruptive**: the conversation continues; corrections are offered after the turn, or in a quiet summary, not by interrupting every sentence.
- Feedback covers phoneme accuracy, word stress, intonation contour, speech rate, pauses, and rhythm — with the explicit caveat that only part of this is ML-scored and part is deterministic DSP (see `PRONUNCIATION_ENGINE.md`).

## 2. What this project is not (v1 exclusions)

- Not a cloud API client, not an Ollama client, not a web wrapper.
- Not an always-on background microphone on Android (Android does not permit this reliably; see `ANDROID_IMPLEMENTATION.md`).
- Not an emotion/expressive TTS system. Kokoro-class TTS is natural-sounding, not genuinely expressive (see `MODEL_STRATEGY.md`).
- Not a certified pronunciation examiner. Scores are coaching aids until validated on real recordings of the intended user (see `TESTING_AND_ACCEPTANCE.md`).

## 3. Final recommendation (summary)

Full reasoning is in `SYSTEM_ARCHITECTURE.md`, `TECHNOLOGY_DECISIONS.md`, and `EXISTING_PROJECT_COMPARISON.md`. The one-line version:

> **Rust shared core (conversation state machine, model registry, pronunciation scoring logic, storage) exposed to a native Kotlin Android app via UniFFI; sherpa-onnx (Apache-2.0) for ASR/VAD/TTS and llama.cpp (MIT) for GGUF LLM inference, both bundled as native libraries; Pronunciada/ZIPA (52 MB class) as the v1 pronunciation engine behind a spike gate; a Rust desktop app reusing the same core and engines. Build from scratch — fork no existing application.**

No existing application satisfies the bundled-offline + Android + pronunciation constraints simultaneously (Section 14, question 1). The closest desktop applications (Engclaw, Mimora) download models at first use, are desktop-only, and depend on Electron/TypeScript or Python respectively.

## 4. Document map

| # | Document | Purpose |
|---|----------|---------|
| 01 | `README.md` | This overview and final answers |
| 02 | `PROJECT_VISION.md` | Product vision, user experience, non-goals |
| 03 | `GITHUB_RESEARCH.md` | Per-repository investigation with evidence |
| 04 | `EXISTING_PROJECT_COMPARISON.md` | Classification A–E and fork/extend/build decision |
| 05 | `SYSTEM_ARCHITECTURE.md` | System design, diagrams, conversation engine |
| 06 | `TECHNOLOGY_DECISIONS.md` | Architecture Decision Records (ADRs) |
| 07 | `REPOSITORY_STRUCTURE.md` | Monorepo layout and module responsibilities |
| 08 | `MODEL_STRATEGY.md` | Model registry, bundling, validation, swapping |
| 09 | `ANDROID_IMPLEMENTATION.md` | Kotlin service, permissions, background rules |
| 10 | `DESKTOP_IMPLEMENTATION.md` | Rust desktop daemon and UI |
| 11 | `PRONUNCIATION_ENGINE.md` | ASR vs phoneme recognition vs alignment vs scoring |
| 12 | `RESOURCE_BUDGET.md` | Size/RAM/latency budgets, documented vs estimated |
| 13 | `RISK_REGISTER.md` | Risks, likelihood, mitigation, migration |
| 14 | `IMPLEMENTATION_ROADMAP.md` | Phased plan with spike gates |
| 15 | `TESTING_AND_ACCEPTANCE.md` | Measurable acceptance criteria and benchmark protocol |

## 5. Hard constraints honoured by this design

1. Fully standalone; completely offline in airplane mode.
2. No cloud API, no external AI server, no Ollama, no Python runtime.
3. No runtime package or model downloads; additional models are imported only from local files.
4. All default models and native libraries bundled in the installation package.
5. Inference uses only the host device's hardware. Desktop uses desktop resources; Android uses device resources; the two may ship different model sizes.
6. Model swapping by selecting a locally present file — no application redesign.
7. No mandatory account, telemetry, subscription, or internet connection.
8. Rust for shared logic; native Kotlin for Android (no React Native, no Flutter).
9. Small storage, RAM, startup time, and latency are treated as acceptance criteria, not aspirations.

Native OS services and drivers (camera/mic stacks, GPU drivers, Android framework services) are acceptable platform dependencies. Application-level runtimes are not.

## 6. How to read evidence labels

- **[Documented]** — stated in an upstream README, docs, model card, release notes, or licence file, with URL.
- **[Measured by upstream]** — a number the upstream project reports measuring on named hardware. Still not independently reproduced here.
- **[Estimate]** — derived by arithmetic from documented sizes, or a plausible range. Must be replaced by measurement before any performance claim is made publicly.
- **[Assumption]** — a design premise that must be validated in a spike (listed in `IMPLEMENTATION_ROADMAP.md`).

## 7. Final answers (Section 14 of the brief)

1. **Does an existing open-source application already satisfy most requirements?** No. Engclaw and Mimora are the closest (desktop, offline-after-download pronunciation coaching), but both download models at runtime, neither runs on Android, Engclaw's conversation feature depends on a user-configured external AI provider, and Mimora requires a Python runtime and a `llama-server` subprocess. PocketPal AI runs LLMs on Android but has no pronunciation assessment and downloads models from Hugging Face by design.
2. **Fork, extend, or build from scratch?** Build from scratch, reusing **engines and algorithms** (sherpa-onnx, llama.cpp, Kokoro, Moonshine, Pronunciada/ZIPA), not applications. Forking Engclaw (Electron/TypeScript, GPL-3.0) or Mimora (Python) would import exactly the runtimes this project forbids. Details in `EXISTING_PROJECT_COMPARISON.md`.
3. **Is Rust the right primary language?** Yes for shared application logic (conversation manager, registry, scoring logic, persistence), **no** for everything: Android UI/services stay Kotlin, and sherpa-onnx/llama.cpp stay C/C++ behind their official bindings. Rust is not forced into components where a maintained Kotlin/C++ binding is more reliable.
4. **Is Kotlin necessary for Android?** Yes. Foreground-service types, `RECORD_AUDIO` permission flow, `AudioRecord`/`AudioTrack`, notifications, exact alarms, and battery-optimisation UX are Android-framework APIs. A native Kotlin shell is the smallest reliable surface; Rust sits behind UniFFI.
5. **Which inference engines?** sherpa-onnx (ASR: Moonshine/Zipformer streaming, VAD: Silero, TTS: Kokoro-82M ONNX int8, optional KWS) + llama.cpp (GGUF LLM) + ONNX Runtime direct for the pronunciation model (Pronunciada/ZIPA). whisper.cpp is retained only as a documented fallback ASR, not a second bundled engine in v1.
6. **Smallest realistic installation footprint?** Android minimal profile **[Estimate]**: ~1.4–1.7 GB installed (1.5B Q4 LLM ≈1.07 GB documented file size class + ASR int8 + Kokoro int8 ≈93 MB documented + Pronunciada 52 MB documented + native libs/app). A 0.5B LLM profile reduces this to ~0.8 GB at a real conversation-quality cost. Desktop minimal (3B) is ~2.6–3.0 GB. See `RESOURCE_BUDGET.md`.
7. **Minimum practical Android hardware?** **[Assumption, to be validated]** arm64 device, 8 GB RAM, Snapdragon 778G / Dimensity 700 class or newer, Android 11+. 6 GB RAM devices are expected to work only with the 0.5B profile and aggressive model unloading; below that is not a v1 target.
8. **Excluded from v1:** always-on wake word on Android, British-accent scoring/calibration, emotional/expressive TTS, speaker diarization, cloud sync, accounts, in-app downloads, multi-language ASR, voice cloning, GPU/NPU hard requirements.
9. **Choices likely to change:** pronunciation engine integration (Pronunciada Android path is a spike, not a proven fact), LLM model choice per profile, sherpa-onnx packaging (AAR vs built `.so`), UniFFI vs direct JNI for llama.cpp, desktop UI toolkit.
10. **Most reliable implementation order:** (1) engine spikes on Android hardware, (2) Rust core state machine with fake engines, (3) Android shell + sherpa ASR/TTS loop, (4) llama.cpp conversation loop, (5) Pronunciada scoring behind the spike gate, (6) background invitations, (7) desktop app reusing the core, (8) hardening/benchmarks. See `IMPLEMENTATION_ROADMAP.md`.

## 8. Principal sources (full citations in `GITHUB_RESEARCH.md`)

- Engclaw — https://github.com/pikann/engclaw (GPL-3.0-or-later; models downloaded from Hugging Face after consent; ~1.5 GB English speech models; installer <250 MB) **[Documented]**
- Mimora — https://github.com/vikonix/Mimora (MIT code; Python 3.11–3.14; models ~4 GB, up to ~8.5 GB; 16 GB RAM stated) **[Documented]**
- PocketPal AI — https://github.com/a-ghorbani/pocketpal-ai (MIT; React Native; llama.cpp/whisper.cpp/ONNX TTS; models downloaded from Hugging Face) **[Documented]**
- sherpa-onnx — https://github.com/k2-fsa/sherpa-onnx (Apache-2.0; Android AAR + Kotlin API; streaming/non-streaming ASR, VAD, TTS, KWS, forced alignment) **[Documented]**
- llama.cpp — https://github.com/ggml-org/llama.cpp (MIT; GGUF; Android arm64 CPU/GPU/NPU builds documented in releases) **[Documented]**
- Pronunciada — https://github.com/moglearn/pronunciada (Apache-2.0 code; 52 MB model; ZIPA CC BY 4.0; needs a transcript) **[Documented]**
- ZIPA — https://github.com/lingjzhu/zipa (small 64–65M / large 300–302M; ONNX FP32/FP16/INT8; non-NC variants CC BY 4.0) **[Documented]**
- whisper.cpp — https://github.com/ggml-org/whisper.cpp (MIT; tiny 75 MiB/~273 MB RAM … large 2.9 GiB/~3.9 GB, per its README table) **[Documented]**
- Kokoro / Moonshine model cards and sherpa-onnx model bundles — see `GITHUB_RESEARCH.md` for per-file sizes **[Documented]/[Estimate]** as labelled there.
