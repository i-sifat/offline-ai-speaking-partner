# GitHub Research

**Research date:** 25 December 2026. Star/fork/commit counts below were observed on this date from the public repository pages and will drift; they are recorded as maintenance signals, not quality proofs.
**Method:** repository README/docs/licence pages and linked model cards were read directly. No repository is described beyond what was inspected. Where several unrelated projects share a name (Cadence, Aria), that ambiguity is recorded rather than resolved by guessing.

Evidence labels: **[D]** documented upstream · **[MU]** measured/reported by upstream on named hardware · **[E]** estimate derived here · **[A]** assumption requiring a spike.

---

## 1. Engclaw — `pikann/engclaw`

- **URL:** https://github.com/pikann/engclaw · Site: https://engclaw.org
- **Licence:** GPL-3.0-or-later (code); models under their own licences (see `MODEL_LICENSES.md` upstream) **[D]**
- **Activity:** 523 commits observed; 30 stars, 3 forks at research date — young, small community **[D]**
- **Stack:** Electron desktop app (TypeScript/React), `onnxruntime-node`, bundled `espeak-ng`; Bun/npm tooling; platforms macOS (Apple Silicon only), Windows x64, Linux x64 **[D]**
- **Offline behaviour:** Practice works offline **after** a first-run download of speech models from Hugging Face (SHA-256 checked, resumable). English speech models ≈1.5 GB; installer <250 MB; 8 GB RAM described as a practical starting point, phone recognizer file ≈1.26 GB fp32, target <~3 s for a 5 s clip on a recent laptop **[D]**
- **Scoring (how it works, per upstream docs):** wav2vec2 phone recognizer (`wav2vec2-lv-60-espeak-cv-ft`, ≈1.26 GB, Apache-2.0) produces IPA phones; `espeak-ng` produces expected phones; alignment gives phoneme error rate; Moonshine v2 Small (≈142 MB, MIT) transcribes (display only, not scored); Kokoro-82M reference voice (≈93 MB int8, Apache-2.0) is compared frame-by-frame with DTW plus pitch/energy intonation curves; final /100 from a small model fitted to speechocean762 human ratings. Int8 was tested for the phone model and **rejected** because it changed output too much **[D]**
- **Conversation:** "Converse" speaking partner exists, but the LLM is an **optional user-configured external AI provider** (or Engclaw's own hosted service via Amazon Bedrock); the rest of the app works without one **[D]**
- **Android:** None. Desktop-only (Electron) **[D]**
- **Pronunciation capability:** Real phone-level scoring on desktop; strictness is acknowledged by upstream ("a tough grader", "no sense of charm") **[D]**
- **Bundling verdict:** Models are deliberately **not** committed/bundled in v1 upstream behaviour (downloaded to app-data dir) — incompatible with this project's "bundled by default, no runtime downloads" constraint as-is, though technically bundleable **[D]**
- **Known limits (upstream-stated):** no Intel Mac support (`onnxruntime-node` has no darwin/x64 binary); 15-minute recording cap; network needed for models/YouTube/updates/optional account **[D]**
- **Classification:** **B (fork candidate) for desktop UX/scoring reference; D (algorithm reference). Not A/C for this project** — GPL-3.0 + Electron/TypeScript + runtime downloads + no Android + external-provider conversation all conflict with hard constraints. Its scoring *design* (phone recognizer + espeak reference + DTW + calibrated head) is the reference architecture for `PRONUNCIATION_ENGINE.md`.

## 2. Mimora — `vikonix/Mimora`

- **URL:** https://github.com/vikonix/Mimora
- **Licence:** MIT (code); model weights under their own licences (e.g. Supertonic-3 weights OpenRAIL-M, therefore not bundled upstream) **[D]**
- **Activity:** 363 commits, 48 stars, 8 forks observed — small, active solo-scale project **[D]**
- **Stack:** Python 3.11–3.14 desktop app (Tkinter), PyTorch wheels; Kokoro (EN) / Supertonic (ES) TTS; wav2vec2 phoneme recognizer + espeak reference phonemes (default `phoneme` engine) or acoustic DTW engine (OpenPronounce-derived); local LLM via official **`llama-server` subprocess**; NLLB translation **[D]**
- **Offline behaviour:** "100% offline after install", but first start **asks to download models**; models ≈4 GB (up to ≈8.5 GB with all options); stated requirement **16 GB RAM, no GPU required**; Windows primary, macOS/Linux supported **[D]**
- **Pronunciation capability:** Grade 0–5 with words-to-fix, reference-vs-user replay, per-user calibration from a voice clone; Spanish scoring explicitly experimental (no Spanish calibration) **[D]**
- **Conversation:** Not a conversational partner — it generates practice phrases from user-supplied text (or verbatim sentences in no-LLM mode). No free conversation loop **[D]**
- **Android:** None (Python desktop) **[D]**
- **Runtime conflicts with this project:** Python runtime (forbidden), external `llama-server` subprocess (forbidden as an external-engine dependency pattern), runtime model downloads (forbidden), 16 GB RAM floor (too heavy for the Android target) **[D]**
- **Useful references:** interchangeable `phoneme` vs `acoustic` scoring engines, calibration workflow (`calibrate.py` re-anchoring to logged samples), no-LLM mode for slow machines **[D]**
- **Classification:** **D (implementation reference). Not B** — forking would import Python + subprocess architecture. Its calibration and dual-engine ideas inform `PRONUNCIATION_ENGINE.md`.

## 3. Cadence — ambiguous name, no canonical offline speaking-partner found

Searches returned multiple unrelated projects sharing the name, e.g.:

- `AdeshDeshmukh/cadence` — "local-first, cross-platform voice interface"**
- `Arunodoy18/Cadence` — native Android (Capacitor) app with a **Next.js API backend** (account creation in README) **[D]**
- `mrcord77/cadence` — local TTS/voice-cloning web app
- `amenophis1er/cadence` — Go STT→LLM→TTS pipeline library
- `wuisabel-gif/Cadence` — writing-style tool

None inspected satisfied "standalone offline Android + desktop speaking partner with bundled models". Because there is no single canonical repository, no capability is attributed to "Cadence" as a whole.
**Classification: E (unsuitable/unverifiable as named).** If a specific Cadence URL is intended, it must be re-investigated before any reuse.

## 4. Aria — ambiguous name, small Android voice-assistant projects

- `BigWizard94/aria-voice-assistant` — Android voice assistant, offline mode via "Phi-3 Mini via ONNX", replaces Google Assistant positioning **[D]**
- `chartmann1590/aria-assistant` — on-device Android assistant: Gemma-class LLM, Whisper STT, Piper/sherpa-onnx TTS; "models bundled or downloaded once" **[D]**

Both are small community projects; neither was found to include phoneme-level pronunciation assessment, and maintenance depth could not be established to the standard required for a fork decision.
**Classification: E for this project (D at most as a UI reference).** Not a pronunciation coach; not bundled-model by default.

## 5. PocketPal AI — `a-ghorbani/pocketpal-ai`

- **URL:** https://github.com/a-ghorbani/pocketpal-ai · https://pocketpal.dev
- **Licence:** MIT **[D]**. Store builds gate "hands-free voice + local API server" behind an optional one-time purchase ("PocketPal Plus"); source/GitHub-APK builds include it **[D]**
- **Activity:** 10.7k stars, 1.4k forks, 1,198 commits observed — the most mature mobile project investigated **[D]**
- **Stack:** React Native (JS/TS) UI; bridges: `llama.rn` (llama.cpp over JSI), `whisper.rn` (whisper.cpp), `@pocketpalai/react-native-speech` + ONNX Runtime for Kokoro/Kitten/Supertonic TTS, Phonon (Rust) on supported devices; hardware: CPU universal fallback, GPU (Metal / OpenCL-Adreno), NPU (Qualcomm Hexagon) **[D]**
- **Offline behaviour:** Works offline **after downloading a model once** from Hugging Face in-app; privacy note lists network uses (model/voice downloads, PalsHub, store purchases, a jsDelivr compatibility-rules fetch at launch, opt-in leaderboard) **[D]**
- **Conversation/voice:** On-device chat with streaming, voice mode (Whisper dictation → chat → TTS reply), personas ("Pals"), tools. This is the closest existing **Android conversation loop** found **[D]**
- **Pronunciation:** None. Whisper transcription only; no phoneme/posterior/GOP scoring found in inspected docs **[D]**
- **Platforms:** Android + iOS. No desktop app **[D]**
- **Conflicts with this project:** React Native (project requires native Kotlin), runtime model downloads by design (project forbids), no pronunciation engine, no bundled default models, Plus gating in store builds **[D]**
- **Value:** Best available **integration reference** for llama.cpp + whisper.cpp + ONNX TTS on Android (bridge patterns, GPU/NPU fallback, benchmarking UI) **[D]**
- **Classification: C (reusable native inference integration reference) / D. Not A, not B** under the hard constraints. Forking it would mean replacing the UI framework, the model-provisioning strategy, and adding an entire pronunciation subsystem — i.e. a new application informed by PocketPal, which is what `SYSTEM_ARCHITECTURE.md` proposes.

## 6. sherpa-onnx — `k2-fsa/sherpa-onnx`

- **URL:** https://github.com/k2-fsa/sherpa-onnx · Docs: https://k2-fsa.github.io/sherpa/onnx/
- **Licence:** Apache-2.0 (code). Individual models keep their own licences; release notes warn some converted models are **not** under Apache-2.0 **[D]**
- **Activity:** 16.9k stars, 2.1k forks, 2,448 commits observed; frequent releases (v1.13.x series referenced in-tree) **[D]**
- **Stack:** C++ core on ONNX Runtime; APIs for C, C++, Python, Kotlin/Java, Swift, Rust, Go, C#, Dart, JS, Pascal; Android AAR (`SherpaOnnxAar`) with Kotlin API, arm64-v8a/x86_64/armv7 builds; Windows/macOS/Linux desktop builds **[D]**
- **Functions:** streaming + non-streaming ASR, TTS (VITS/Piper/Kokoro-class), VAD (Silero), keyword spotting, speaker ID/diarization, language ID, punctuation, speech enhancement, **forced alignment** (word timestamps from audio+transcript) **[D]**
- **Models relevant here:** Moonshine tiny/base int8 bundles (`csukuangfj/sherpa-onnx-moonshine-*-int8` on Hugging Face); a sherpa Moonshine-tiny quantized bundle is listed at 29,858,559 bytes (~28.5 MiB) in a downstream consumer's model table **[D]**, while a full 5-file tiny bundle with preprocessor etc. totals ~119 MB in another integration write-up **[D]** — i.e. size depends on exactly which files are shipped; the bundle must be pinned by checksum (see `MODEL_STRATEGY.md`).
- **Pronunciation:** Forced alignment only — no GOP/posterior pronunciation scoring. Alignment is a component, not a scorer **[D]**
- **Bundling:** Fully bundleable (`.aar`/`.so` + ONNX files in APK assets/`filesDir`); prebuilt Android APKs and Kotlin examples are published upstream **[D]**
- **Risks:** large API surface (pin version; ship only ASR+VAD+TTS+KWS modules); ONNX Runtime version coupling; model licences vary per bundle **[D]**
- **Classification: C (reusable native inference engine) — SELECTED as the ASR/VAD/TTS/KWS engine.**

## 7. llama.cpp — `ggml-org/llama.cpp`

- **URL:** https://github.com/ggml-org/llama.cpp
- **Licence:** MIT **[D]**. 139k stars, 27k forks, thousands of releases observed — extremely mature **[D]**
- **Stack:** C/C++ GGML inference for GGUF models; CPU (incl. ARM SME2 / x86 AMX paths documented), GPU (Vulkan/Metal/OpenCL), Qualcomm Snapdragon (Adreno + Hexagon NPU toolchains documented); official `examples/llama.android` importable into Android Studio; release artefacts include "Android arm64 (CPU)" and "Android arm64 (Snapdragon: CPU, Adreno GPU, Hexagon NPU)" **[D]**
- **Model sizes (documented file sizes):** Qwen2.5-1.5B-Instruct GGUF Q4_K_M is listed at 1065.6 MB in a GGUF-compression table (982.2 MB after lossless compression, **not** assumed here) **[D]**; Qwen2.5-0.5B Q4-class ≈468 MiB in an independent phone benchmark table **[D]**. 3B-class Q4_K_M is ~1.9 GB **[E]** (parameter-count arithmetic; verify per-file before shipping).
- **Speed (independent, not upstream-official):** community reports of Qwen2.5-1.5B at ~9–10 tok/s and 0.5B at ~11–21 tok/s on mid-range ARM Android hardware **[D, community]**. Treat only as a planning range **[E]** until measured on the target device.
- **Android integration options:** (a) build `llama.cpp` via NDK/CMake into our `.so` and call from Kotlin JNI or from Rust via `llama-cpp-2`-style bindings; (b) use a maintained Kotlin AAR wrapper (e.g. `ffmpegkit-maintained/llama-android`, wraps a pinned llama.cpp build as an AAR with coroutine API) **[D]**. Option must be spiked (ADR-004).
- **Bundling:** GGUF file in APK assets / desktop bundle; mmap loading keeps resident RAM below file size on Android **[D/E]**
- **Classification: C (reusable engine) — SELECTED as the LLM engine.** Note: Mimora's use of a `llama-server` *subprocess* is explicitly **not** copied; this project links the library in-process.

## 8. Kokoro TTS (hexgrad/Kokoro-82M) via sherpa-onnx / ONNX

- **URLs:** https://github.com/hexgrad/kokoro · https://huggingface.co/hexgrad/Kokoro-82M · ONNX exports: https://huggingface.co/onnx-community/Kokoro-82M-ONNX
- **Licence:** Apache-2.0 (model card) **[D]**
- **Size:** 82M parameters. ONNX file sizes **[D]**: fp32 326 MB, fp16 163 MB, quantized 8-bit 92.4 MB, mixed q8f16 86 MB. Engclaw ships the int8 file at ≈93 MB **[D]**; sherpa-onnx ships `kokoro-int8-multi-lang-v1_0` bundles **[D]**.
- **Voices/accents:** multilingual/multi-voice incl. American and British English voices; sentence-at-a-time synthesis (streaming at sentence granularity) **[D]**
- **Expressiveness:** natural prosody for read speech; **no** emotion control, no voice cloning in the base model. "Natural-sounding" must not be sold as "expressive" **[D]**
- **CPU performance:** downstream tables report ~2× realtime on a midrange CPU for the 212 MB (fp32-class) build **[D, downstream]**; int8 via sherpa-onnx is the Android candidate **[A — spike]**.
- **Classification: C (reusable model/engine) — SELECTED as default TTS**, run through sherpa-onnx to avoid a second ONNX integration path for TTS.

## 9. Moonshine ASR (Useful Sensors)

- **URLs:** https://github.com/usefulsensors/moonshine (now `moonshine-ai` on Hugging Face) · model card in-repo
- **Licence:** MIT (upstream repo/model card; sherpa int8 conversions inherit upstream licence) **[D]**
- **Sizes:** original family has only tiny (27M) and base (61M) **[D]**; later "Moonshine Streaming" tiny/small/medium variants exist under different names/repos (34M tiny at Q8_0 = 48 MB in a GGUF conversion table **[D]**). **Name/version confusion is a real risk**: the exact checkpoint, licence, and file set must be pinned by hash (ADR-006).
- **Design intent:** real-time transcription on low-cost/edge hardware; streaming variants pair a lightweight audio frontend for low-latency partial results **[D]**
- **Accuracy position:** designed for speed over maximum accuracy; Engclaw uses Moonshine v2 Small for *display* transcription only, explicitly not for scoring **[D]**. Expect higher WER than Whisper-small/medium on accented speech **[E]** — must be measured on the user's recordings.
- **Android path:** via sherpa-onnx int8 bundles + Kotlin API (Section 6) **[D]**
- **Classification: C (reusable model) — SELECTED as default streaming ASR**, with whisper.cpp documented as fallback.

## 10. ZIPA phoneme recognition — `lingjzhu/zipa`

- **URL:** https://github.com/lingjzhu/zipa · Paper: ACL 2025 (https://aclanthology.org/2025.acl-long.961/)
- **Licence:** code MIT; most weights **CC BY 4.0**, but `ns` variants trained on MMS-ulab v2 are **CC BY-NC-SA 4.0 (non-commercial)** — those variants are excluded **[D]**
- **Models:** Zipformer CTC/transducer; small 64–65M params, large 300–302M; ONNX exports in FP32/FP16/INT8 for browser/phone use **[D]**
- **Capability:** multilingual **phone recognition** (audio → IPA phone sequence). It does **not** by itself produce calibrated pronunciation scores, GOP, or accept/reject probabilities. Pronunciada's published six-language benchmark ranks paired recordings 83.9% correctly vs ZIPA-alone 62.1% **[MU, upstream]** — direct evidence that raw phone sequences are insufficient scoring.
- **Integration:** ONNX via sherpa-onnx-style Zipformer support or direct ONNX Runtime; Pronunciada already consumes ZIPA as its frozen frontend **[D]**
- **Classification: C/D — SELECTED indirectly via Pronunciada** (and directly as fallback phone recognizer). Never expose raw ZIPA output as a "pronunciation score" in the UI.

## 11. Pronunciada — `moglearn/pronunciada`

- **URL:** https://github.com/moglearn/pronunciada · https://pronunciada.dev
- **Licence:** Apache-2.0 code; ZIPA CC BY 4.0; some dictionaries (Italian/Portuguese/Russian) CC BY-SA — English path must be licence-checked file-by-file **[D]**
- **Activity:** 96 stars, 15 forks, 609 commits observed; PyPI + npm/WASM + C/C++ (`cpp/`) distributions exist **[D]**
- **Model:** one shared **52 MB** speech model for all languages + small per-language adapters (66–722 KB) + a 3.9 MB "judge" network in the documented pipeline **[D]**
- **Method:** recording + transcript → ZIPA phone predictions (+adapter) → lattice alignment against dictionary/G2P reference phonemes with allowed variants → calibrated 0–1 acceptance probabilities per phoneme/word/sentence, plus stress/tone heads; `strictness` parameter; forced-alignment timings API (word/sound timestamps) **[D]**
- **Reported performance [MU upstream, not independently reproduced]:** median 43 ms/sentence on Apple M3 Pro CPU; earlier version 84 ms on iPhone 17 Pro Max; 163 paired comparisons on learner speech (speechocean762 etc.) with 128 significant wins / 35 ties / 0 losses vs six comparator systems incl. Azure. These are upstream claims on named hardware — promising, but **not** evidence for a specific Android SoC until spiked.
- **Limits (upstream-stated):** scoring needs a transcript (for free speech, ASR output is the transcript — with ASR-error propagation, see `PRONUNCIATION_ENGINE.md`); learner benchmarks cover six languages; Japanese pitch accent not scored; some phoneme contrasts remain hard **[D]**
- **Android status:** C/C++ and WASM/Node builds are published, and an iPhone timing is reported **[D]**; a maintained **Kotlin/Android** binding was **not** found in inspected docs **[D]**. Android integration via ONNX Runtime + JNI/UniFFI glue is therefore **[A]** and gated by Spike S3 (`IMPLEMENTATION_ROADMAP.md`).
- **Classification: C (reusable engine/model) — SELECTED as v1 pronunciation engine, contingent on Spike S3.** Fallback if the spike fails: ZIPA-small ONNX + our own GOP/lattice scorer in Rust (ADR-007), accepting lower accuracy.

## 12. whisper.cpp — `ggml-org/whisper.cpp`

- **URL:** https://github.com/ggml-org/whisper.cpp
- **Licence:** MIT **[D]**
- **Documented sizes (upstream README table) [D]:** tiny 75 MiB / ~273 MB RAM; base 142 MiB / ~388 MB; small 466 MiB / ~852 MB; medium 1.5 GiB / ~2.1 GB; large 2.9 GiB / ~3.9 GB. Quantized (`tiny-q5_1` 31 MiB, `base-q5_1` 60 MB, `small-q5_1` 190 MB in downstream tables) reduce both **[D]**.
- **Android:** supported (NDK examples; PocketPal uses `whisper.rn` over whisper.cpp) **[D]**
- **Position:** higher-accuracy non-streaming/batch ASR at higher cost/latency than Moonshine-tiny; hallucination risk on silence/noise is documented behaviour of Whisper-family models **[D/E]**
- **Classification: C (reusable engine) — fallback/manual ASR profile only in v1** (not bundled by default; selectable when the user imports a GGML file). Bundling both Moonshine and Whisper by default would blow the footprint budget for marginal gain.

## 13. Other projects noted during search (not shortlisted)

- **Open-LLM-VTuber / sherpa-onnx voice apps (VoxSherpa TTS, Sherpa Transcript):** useful proof that sherpa-onnx Kotlin Android TTS/ASR apps ship, but single-purpose (TTS-only or STT-only), no conversation manager, no pronunciation **[D]**. Classification **D** (packaging reference).
- **localdive / OGAD / Modelship (sherpa-onnx listed projects):** desktop voice assistants using sherpa-onnx (Moonshine/Whisper/Parakeet + Kokoro/Piper) with **Ollama** or server backends — Ollama/server dependency conflicts with this project's constraints **[D]**. Classification **E** for reuse, **D** for pipeline shape (VAD→STT→LLM→TTS).
- **MFA (Montreal Forced Aligner) class tools:** accurate offline alignment for building *benchmarks/ground truth* on a workstation, but Python/heavy — not a shipped runtime component **[D]**. Classification **D** (offline tooling only).

## 14. Cross-cutting findings

1. **Nobody bundles by default.** Engclaw, Mimora, PocketPal, and most sherpa demos download models on first use. Bundling is technically straightforward (assets/files) but changes APK/IPA size and store constraints — this project accepts ~1.5 GB-class installs deliberately. **[D]**
2. **Phone-recognizer size is the pronunciation crux.** Engclaw's fp32 wav2vec2 phone model is 1.26 GB and int8 was rejected upstream for quality loss **[D]**; Pronunciada's ZIPA-based 52 MB model claims better-than-OpenPronounce results at 1/24th the size **[MU]**. This is why Pronunciada, not wav2vec2-large, is the v1 choice — subject to Android spike validation.
3. **Conversation ≠ coaching.** Only PocketPal has a mature Android voice-conversation loop, and it has zero pronunciation assessment. Only Engclaw/Mimora have pronunciation assessment, and neither has an Android-bundled conversation loop. The integration itself is the product. **[D]**
4. **Licence hygiene matters per-file.** sherpa-onnx code (Apache-2.0) ≠ every converted model; ZIPA NC variants; Pronunciada CC BY-SA dictionaries; Supertonic OpenRAIL-M weights (Mimora). `MODEL_STRATEGY.md` therefore requires a per-model licence manifest pinned by hash.
