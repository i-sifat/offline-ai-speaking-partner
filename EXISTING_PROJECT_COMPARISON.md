# Existing Project Comparison & Build Decision

Classification key (from the brief): **A** directly reusable application · **B** good fork candidate · **C** reusable native inference engine/model · **D** reusable algorithm/implementation reference · **E** unsuitable.

## 1. Comparison matrix

Evidence and URLs: see `GITHUB_RESEARCH.md`. Sizes are documented file sizes unless marked [E].

| Project | Type | Platforms | Bundled models? | Android native? | Pronunciation scoring? | Conversation? | Runtime conflicts | Class |
|---|---|---|---|---|---|---|---|---|
| Engclaw | Electron/TypeScript desktop app | macOS arm64, Win x64, Linux x64 | No — downloads ~1.5 GB on first run | No | Yes — wav2vec2 phones + espeak + DTW + Kokoro ref, /100 fitted to human ratings | Yes, but LLM = external provider | Electron, GPL-3.0, downloads, desktop-only | **B/D** (desktop reference only) |
| Mimora | Python desktop app | Windows/macOS/Linux | No — asks to download ~4–8.5 GB | No | Yes — phoneme (default) / acoustic engines, 0–5 grade, calibrated | No (phrase drills from user text) | Python runtime, `llama-server` subprocess, 16 GB RAM floor | **D** |
| Cadence (name) | Multiple unrelated projects | varies | varies / unknown | one has Capacitor+Next.js backend | none verified | varies | ambiguity; backend/account in the Android one | **E** |
| Aria (name) | Small Android assistants | Android | "bundled or downloaded once" (one), unclear (other) | Yes (Kotlin) | No | Basic assistant | tiny single-dev projects, unverified maintenance | **E** (D at most) |
| PocketPal AI | React Native mobile app | Android, iOS | No — HF downloads in-app | Via RN bridges (not native Kotlin shell) | **No** | Yes — mature voice loop, personas, tools | React Native, downloads, store Plus gating | **C/D** (integration reference) |
| sherpa-onnx | C++ engine + bindings | Android, iOS, Win, macOS, Linux, embedded | Yes — bundle `.so` + ONNX | Yes — official AAR + Kotlin API | Alignment only | Pipeline components | none for this project (pin version/models) | **C — SELECTED** |
| llama.cpp | C/C++ engine | Android arm64 (CPU/GPU/NPU), desktop | Yes — bundle GGUF | Yes — NDK example + releases | n/a | LLM inference | none (choose JNI path carefully) | **C — SELECTED** |
| Kokoro-82M | TTS model (ONNX via sherpa) | wherever ONNX Runtime runs | Yes — int8 ≈86–93 MB | Yes via sherpa-onnx | n/a (reference voice) | TTS output | no emotion control (accepted) | **C — SELECTED** |
| Moonshine | ASR model family | edge/Android via sherpa int8 | Yes — tiny int8 ~28.5 MiB bundle file class | Yes via sherpa-onnx | n/a (transcript; display-grade per Engclaw) | ASR input | version-name confusion (pin checkpoint) | **C — SELECTED (streaming)** |
| ZIPA | Phone-recognition model | ONNX (browser/phone exports) | Yes — small 64M class | via ONNX Runtime [A] | Phone sequence only — **not** a score | n/a | NC variants excluded | **C/D — via Pronunciada** |
| Pronunciada | Pronunciation engine (52 MB model) | Python, C/C++, WASM/Node; iPhone timing reported | Yes — 52 MB + adapters | **Not verified** — spike required [A] | **Yes — calibrated per-phoneme/word/sentence 0–1** | n/a (scorer) | needs transcript; licence per-file | **C — SELECTED, spike-gated** |
| whisper.cpp | C/C++ ASR engine | Android, desktop | Yes — GGML files 31 MB–2.9 GB by variant | Yes (examples; PocketPal `whisper.rn`) | No | ASR input | two ASR engines = footprint cost | **C — fallback only** |

## 2. Why no project is category A

Category A requires: standalone + offline + bundled models + Android native + desktop + conversation + pronunciation coaching, with no forbidden runtime. **No inspected project meets more than about half of that list.** The two pronunciation coaches are desktop/download/Python-or-Electron; the one mature Android voice app has no pronunciation and a JS runtime; the engines (sherpa-onnx, llama.cpp) meet the engine criteria but are not products.

## 3. Why no project is a clean category B fork

- **Engclaw fork** → inherits Electron/TypeScript (desktop-only shell), GPL-3.0 obligations for the whole work, a 1.26 GB fp32 phone model unsuitable for Android RAM/storage, first-run downloads, and an external-provider conversation design. Replacing all of that is a rewrite wearing a fork's name.
- **Mimora fork** → inherits a Python runtime and a `llama-server` subprocess — both explicitly forbidden — plus a 16 GB RAM floor.
- **PocketPal fork** → inherits React Native (forbidden in favour of native Kotlin), Hugging-Face download provisioning (forbidden), and then still requires building the entire pronunciation subsystem, Android background-service design, and desktop app from zero.

In each case the reusable residue is *engines and ideas*, which categories C/D already capture without fork obligations. **Decision: build the application from scratch; reuse engines C and references D.** (ADR-001.)

## 4. What remains missing from the selected stack (to be built)

1. Conversation manager (turn-taking, barge-in, correction policy, memory) — no selected engine provides this. → Rust core, `SYSTEM_ARCHITECTURE.md`.
2. Android foreground-microphone service + scheduled-invitation notifications within platform rules. → Kotlin shell, `ANDROID_IMPLEMENTATION.md`.
3. Model registry/manifest/validator and local-file import (no downloads). → `MODEL_STRATEGY.md`.
4. Pronunciada Android integration (ONNX/JNI glue) — spike S3. Fallback: ZIPA + Rust GOP scorer.
5. Free-speech pronunciation pipeline: ASR transcript → reference phonemes (lexicon/G2P for en-US, later en-GB) → alignment → calibrated scores → non-interruptive feedback policy.
6. Desktop daemon/UI reusing the Rust core. → `DESKTOP_IMPLEMENTATION.md`.
7. Validation corpus (user's own recordings + human ratings) and benchmark harness. → `TESTING_AND_ACCEPTANCE.md`.

## 5. Risk note on "small solo projects"

Engclaw (30 stars), Mimora (48), Pronunciada (96), ZIPA (98), Aria/Cadence variants (<100) are all small-community projects at research date **[D]**. The architecture therefore treats every one as *replaceable behind an interface* (`ModelEngine` traits in `REPOSITORY_STRUCTURE.md`): if Pronunciada stalls, the ZIPA-direct path slots in; if a sherpa-onnx release regresses, the AAR version is pinned and rollback is a manifest change. No component is load-bearing without a fallback or a migration note (ADR-012).
