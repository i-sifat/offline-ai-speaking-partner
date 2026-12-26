# Implementation Status

Last updated: 25 December 2026 (host-measured; see "Evidence" below).

## Scope decision: desktop-only v1 (ADR-013)

On 25 Dec 2026 the user chose **desktop-only for v1**. Android is deferred
(not cancelled): no JDK, Android SDK, or phone is needed for the current
work. `ANDROID_IMPLEMENTATION.md` remains the design record; the Rust core
stays platform-independent so Android can be added later without redesign.

## Environment observed on this host (measured, not assumed)

| Tool | State |
|---|---|
| Rust (`cargo`/`rustc`) | Installed this session via rustup: cargo 1.101.0, rustc 1.101.0 |
| CPU / RAM | AMD Ryzen 7 3700X (8 cores / 16 threads), 23 GB RAM |
| Java / Android SDK / device | Absent — irrelevant for desktop-only v1 |
| cmake (system) | Absent — spike used the pip `cmake` wheel inside `spikes/venv` |
| sudo | Requires a password; no system packages were installed |

## Phase 0 desktop spikes — RUN, with one important negative finding

Spike artefacts (engines, models, venv, build trees) live under `spikes/`
(gitignored, reproducible from the URLs/commands below). Spike code used
upstream Python bindings / CLI tools to validate the same engines and
model files the shipped Rust app will use; **the shipped app will not use
Python**. Host: Ryzen 7 3700X, Linux x86-64, 25 Dec 2026.

### S1-desktop — sherpa-onnx (Moonshine ASR + Kokoro TTS): PARTIAL PASS

- Moonshine tiny int8 (`sherpa-onnx-moonshine-tiny-en-int8.tar.bz2`,
  103 MB tarball / 120 MB extracted): load 0.61 s (4 threads); decode
  6.62 s audio in 0.124 s; 16.71 s audio in 0.328 s. **WER 3.9%** on the
  model's bundled test wavs (77 reference words). Caveat: these are clean
  bundled recordings, **not** evidence for accented speech (R2 stands;
  the user's corpus benchmark A10/A11 is still required).
- Kokoro int8 multi-lang (`kokoro-int8-multi-lang-v1_0.tar.bz2`, 127 MB
  tarball / 183 MB extracted incl. espeak data; `model.int8.onnx` itself
  109 MB): load 2.03 s; synthesis **1.26× realtime at 4 threads**
  (5.60 s for 4.43 s audio), 1.16–1.47× realtime at 8 threads.
  "Hello." alone: 1.37 s synthesis for 0.86 s audio.
  **Finding:** Kokoro int8 via sherpa-onnx is slower than realtime on
  this CPU. Turn-based use is viable (first sentence audible after
  ~1.3 s), but gapless sentence streaming is not guaranteed. Phase 2
  must evaluate, in order: english-only Kokoro int8 (smaller bundle),
  Kokoro fp32/FP16 sherpa builds, Piper voices, and thread/provider
  tuning — measured, not assumed.
- Round-trip (TTS → Moonshine): 12-word test sentence, 2 word errors
  ("short speaking" heard as "shot-speaking") — intelligible, not perfect.
- Prefetch correction to earlier docs: the Moonshine bundle is ~120 MB
  extracted, and Kokoro int8 multi-lang model file is 109 MB (not 92 MB;
  92.4 MB was the English-only quantized ONNX listing). Manifest byte
  counts are updated at build-time pinning.

### S2-desktop — llama.cpp + GGUF: PASS (this host)

- Built `llama-cli` from ggml-org/llama.cpp commit `4d2408e`
  (Release, CPU, `GGML_NATIVE=ON`, portable cmake from the spike venv).
- Model: Qwen2.5-1.5B-Instruct-GGUF `qwen2.5-1.5b-instruct-q4_k_m.gguf`,
  **1,117,320,736 bytes** on disk (1065.6 MiB — the figure cited earlier
  as "1065.6 MB" was MiB), sha256 prefix `6a1a2eb6d15622bf…`.
- Measured (8 threads, two runs): prompt **199–200 tok/s**,
  generation **33.6–34.3 tok/s**. Whole CLI invocation incl. model load:
  ~2.5–2.8 s wall.
- 3B-class desktop default not yet measured (extrapolation forbidden by
  our own rules — measure in Phase 2/6).

### S3-desktop — Pronunciada: PASS for engine viability (Rust binding still open)

- Via `pip install pronunciada` (Python binding) on the spike TTS wav:
  per-phoneme/word/sentence probabilities returned; internal pipeline
  **289 ms** total for a 4.4 s utterance; warm call 0.07 s.
- Discrimination check: correct transcript prob ≈ 1.000; the same audio
  scored against a transcript with one wrong word (`nice`→`cold`) gave
  that word prob 0.001 while other words stayed ≥0.985.
- Caveats: clean TTS audio, not human accented speech (A11 corpus still
  required). The shipped app needs the C++/ONNX path (`cpp/` in the
  pronunciada repo) bound from Rust — that integration is Phase 4 work;
  the model/engine itself is validated on this host.

## LLM benchmark mission (completed 25 Dec 2026) — see FINAL_MODEL_AND_RUNTIME_DECISION.md

Full investigation (hardware audit, RX 580 Vulkan feasibility, CPU
thread sweep, GPU-max and hybrid offload sweeps, quantization,
load-mode/RAM/VRAM measurement, sampling/speculative tests, and a
5-turn multi-turn quality test) is documented in:
`HARDWARE_AUDIT.md`, `RX580_VULKAN_COMPATIBILITY.md`,
`CPU_ONLY_BENCHMARKS.md`, `GPU_ONLY_BENCHMARKS.md`,
`HYBRID_CPU_GPU_BENCHMARKS.md`, `RAM_ONLY_BENCHMARKS.md`,
`QUANTIZATION_COMPARISON.md`, `LLAMA_CPP_OPTIMIZATION_REPORT.md`,
`MODEL_ACCURACY_AND_QUALITY.md`, `MULTI_TURN_CONVERSATION_TESTS.md`,
`PERFORMANCE_COMPARISON.md`, `FINAL_MODEL_AND_RUNTIME_DECISION.md`.
Raw outputs + exact commands: `benchmark-results/`.

**Decision:** desktop default LLM is now **Gemma 4 E2B-it Q4_K_M**
(quality 10/10 on the scripted test; 62.2 GPU / 13.6 CPU tok/s),
reasoning pinned off, GPU ngl99 primary with CPU t=4 fallback;
Qwen2.5-1.5B retained as the minimal/fast profile. This supersedes
the Qwen3.5-2B candidate below (speed-only bake-off) because the
quality test showed Qwen3.5-2B and Qwen2.5-1.5B teaching wrong
pronunciation articulation. Validation debt (second script/blind
reviewer, quant spot-check, GPU soak, source-build parity) is listed
in `FINAL_MODEL_AND_RUNTIME_DECISION.md` §5. Disk note: spike models
now total ~20 GB under `spikes/models/` (host 87% full) — no further
large downloads without a cleanup decision; nothing was deleted.

## LLM bake-off (user-requested candidates, measured 25 Dec 2026)

Question asked by the user: why not Gemma 4 E4B/E2B, Qwen3.5-4B/2B, or
Llama 3.2 3B instead of Qwen2.5-1.5B — and should they be tested?
Answer: they were tested, on this host, same protocol (Q4_K_M, 8 threads,
`-n 96`, temp 0.7, one fixed conversation prompt; full table in
`RESOURCE_BUDGET.md` §0).

Findings:

- **Speed ranks inversely with size, as expected:** Qwen2.5-1.5B
  34.3 tok/s > Qwen3.5-2B 22.7 > Gemma4-E2B 19.3 > Llama-3.2-3B 11.2 >
  Qwen3.5-4B 9.1 ≈ Gemma4-E4B 8.8 tok/s.
- **Thinking-by-default is the practical trap:** Gemma 4 (E2B/E4B) and
  Qwen3.5 (2B/4B) spent a whole 96-token budget "thinking" and produced
  no visible answer until `--reasoning off` was passed. The shipped
  `LlmEngine` must therefore pin reasoning-off for conversation (or an
  explicit small reasoning budget) — a llama.cpp parameter, not a model
  change. Qwen2.5 and Llama 3.2 have no thinking mode.
- **Licence:** Gemma 4 and Qwen3.5 GGUF cards list Apache-2.0; Llama 3.2
  is under Meta's Community License (not Apache) — one more reason it is
  not the bundled default.
- **Size:** Gemma4-E4B file is 4.98 GB and Gemma4-E2B 3.11 GB — both far
  above Qwen3.5-2B's 1.28 GB with no measured speed advantage.
- **Quality:** all six answered the single prompt coherently (reasoning
  off where applicable; Qwen3.5-2B hallucinated a minor detail,
  "Freetown Market"). One prompt cannot rank conversation quality.

Decision recorded: **desktop bundled-default candidate revised from
"3B-class" to Qwen3.5-2B Q4_K_M** (1,280,835,840 bytes, 22.7 tok/s,
Apache-2.0) — `core/src/models.rs::desktop_default_manifest()` and
`models/manifests/desktop-default.json` updated. This remains
*candidate* status until the Phase 2 multi-turn conversation quality
test (5–8 turns under the practice-partner system prompt, user rubric)
confirms it against Qwen2.5-1.5B (speed fallback profile). Gemma4-E4B
and Qwen3.5-4B become import-only "desktop quality" profiles;
Llama 3.2 3B is import-only (licence + speed), never bundled by default.

Note: spike model files under `spikes/models/` total ~15 GB; the disk
reached 81% (14 GB free). Losing candidates should be deleted after
their hashes above are recorded (the hashes in `RESOURCE_BUDGET.md` §0
make re-download verifiable).

**Cleanup + expanded bench (later on 25 Dec 2026, user-directed):**
Qwen2.5-1.5B, all Qwen3.5-2B quants (Q3/Q4/Q5/Q8), and Llama-3.2-3B
were deleted (~9 GB freed; 18 GB free, disk 75%). Remaining on disk:
Gemma-E2B (default), Gemma-E4B (quality profile), Qwen3.5-4B (second
list). The expanded 38-point language-partner bench
(`LANGUAGE_PARTNER_BENCHMARK.md`) scored E2B 36/38, E4B 37/38,
Qwen3.5-4B 32/38 — confirming E2B as default on speed/size/fallback
at tied quality. Qwen3.5-9B download+test is queued for a later,
user-approved round (now fits the freed disk).

## Phase 2.1/2.2 desktop engine spikes (25 Dec 2026)

**2.1 sherpa-onnx Rust adapter — PASS.** New workspace crate
`engines-desktop` wraps the `sherpa-onnx` crate (2.0.4, safe RAII over
the C API) behind core traits: `MoonshineAsr` (offline recognizer) and
`KokoroTts` (offline TTS), plus an `UnavailablePronunciation` stub for
the Phase 4 degradation path. Verified with
`cargo run --example sherpa_spike` (debug build): ASR load 0.816 s,
decode RTF 0.019 (matches the Python spike's 0.124 s decode);
Kokoro load 2.36 s, "Hello." synthesis 1.49 s (RTF 1.73), longer
sentence RTF 1.23 — confirming Kokoro int8 is slower than realtime on
this CPU in Rust exactly as in Python (engine property, not binding
overhead). Workspace `cargo test` still green (23 core tests).

**2.2 llama-cpp-2 binding — FIXED via shared sherpa linking.**
Added optional `llama-cpp-2` 0.1.161 dependency (`llama-cpu` feature),
a `LlamaCppEngine` adapter (per-call context, greedy sampling,
raw-completion prompt building for now), and spike examples. Build
required locally extracted libclang-19 (apt-downloaded .debs in
`spikes/tools/llvm`, no system install; `LIBCLANG_PATH` + quoted
`BINDGEN_EXTRA_CLANG_ARGS` for the space in the workspace path) and
the pip cmake in PATH. Symptom: binaries linking **both** the
statically-linked sherpa-onnx archive and llama-cpp-sys aborted
before `main()` with `std::bad_alloc` (debug and release), while
either library alone worked. **Fix:** sherpa-onnx switched to its
`shared` feature (shared libs copied to `target/debug/`; run with
`LD_LIBRARY_PATH=target/debug` for examples — the shipped desktop
binary will carry an `$ORIGIN` rpath instead). Verified:
`llama_spike` loads Gemma-E2B in 1.56 s and generates at
**14.6 tok/s** (CPU, t=4, debug Rust) with a coherent reply, and
`sherpa_spike` still passes (ASR RTF 0.021, Kokoro RTF 1.25) in the
same workspace. Remaining adapter work: chat-template application
(+ reasoning-off pinning at the template level), temperature sampling
chain, persistent session context.

**2.2b Llama speed hypotheses (measured, Gemma-E2B, adapter):**
debug/generic 14.6 tok/s → release 17.4 → `target-cpu=native`
(GGML_NATIVE=ON) 16.5 → release+native 16.7 tok/s. CPU ceiling on this
host ≈17 tok/s (first sentence ~1.2 s — usable, but the GPU profile
is the natural-feeling one). **Vulkan build succeeded** behind the
new `llama-vulkan` feature (llama-cpp-2 `vulkan`): SDK assembled from
apt-downloaded .debs extracted under `spikes/tools/vulkan-sdk`
(include/lib/bin symlinks; CMAKE_PREFIX_PATH + CMake user-package
registry entries for SPIRV-Headers/SPIRV-Tools because the cmake
crate wipes CMAKE_PREFIX_PATH; libvulkan1 runtime needed for the
`.so.1` target). Adapter pins `with_n_gpu_layers(1000)` under that
feature. Measured: **45.8 tok/s generation, prompt+first-token
0.05 s**, model load 1.38 s, layers verified on Vulkan0 (RX 580).
Build env recipe: `VULKAN_SDK=spikes/tools/vulkan-sdk`, PATH prepend
`vulkan-sdk/bin:spikes/venv/bin`, LIBCLANG_PATH/BINDGEN_EXTRA_CLANG_ARGS
as in 2.2, LD_LIBRARY_PATH incl. `target/release` (sherpa shared libs)
+ extracted vulkan lib dir. Stale-cache lesson: a failed cmake
configure leaves a build dir that cargo reuses — delete
`target/release/build/llama-cpp-sys-2/<hash>` before retrying.

**TTS candidate survey + GGUF Vulkan bench (25 Dec 2026, user-directed):**
30+ candidates surveyed with per-model Vulkan verdicts in
`TTS_CANDIDATE_SURVEY.md`. sherpa-onnx master `provider.cc` has no
Vulkan provider (source-read). Via official audio.cpp v0.9.9 prebuilt
Vulkan on the RX 580, GGUF TTS measured (per-sentence wall incl. load):
Pocket Q8 0.34–0.50 s, Supertonic Q8 ~0.7 s, MOSS-Nano Q8 0.7–1.0 s,
Qwen3-TTS-0.6B Q8 ~17 s (marginal RTF ≈0.55). ZipVoice (sherpa) and
Kokoro were removed after the user's listening ranking
(Supertonic > Pocket > Kokoro; ZipVoice voice also rejected).
Supertonic sherpa adapter is the current default; GGUF-Vulkan is the
recorded faster alternative pending an integration decision. Disk
after survey: ~5.8 GB free (92% used) — next bench candidates that
fit: Chatterbox-Turbo GGUF (699 MB), Gradium-Phonon EN (95 MB).

**Qwen3.5-9B (downloaded, benched, deleted):** file
5,680,522,464 bytes, sha256 prefix `03b74727a860a563`. CPU t=4:
pp 28.4 / tg 5.9 tok/s. GPU ngl99: pp 174.5 / tg 23.3 tok/s (fits in
8 GiB). Language-partner bench: **35/38** (A9 B9 C11 D6) — below
Gemma-E2B (36) and E4B (37) while being the slowest and largest
candidate on disk, i.e. dominated. Deleted after recording (hash
above); the E2B-default / Qwen3.5-4B-second / E4B-quality-profile
lineup is unchanged. Disk after cleanup: ~13 GB free (82%).

## Phase 2 desktop app — CLI loop implemented (25-26 Dec 2026)

New workspace crate `desktop/` (`speaking-partner-desktop`):

- `voices` subcommand: lists every TTS profile from the core registry
  (RTF-ordered, with voice counts/defaults and user scores).
- `file <wav>` subcommand: one full spoken turn from a wav file —
  resample → Moonshine ASR (audio.cpp GGUF) → Gemma LLM
  (chat template, temp/top-p sampling, persistent KV context with
  token-prefix reuse) → selected TTS profile (audio.cpp GGUF,
  Vulkan) → reply wav out. Verified end-to-end on the bundled
  `bria.wav`: accurate transcript, coherent reply, 6.2 s reply wav;
  Vulkan turn: prompt+first 0.04 s, generation ~28–52 tok/s
  (run-dependent), CPU ~21 tok/s with turn-2 reuse (prompt 0.31 s).
- `loop` subcommand: `--source file:<wav>` (VAD-segmented turns,
  headless-verifiable) and `--source mic` (cpal capture, energy-VAD
  endpointing at 700 ms silence, speaker playback via
  `PlayingTts`, mic-energy barge-in flag wired into the core's
  interrupt predicate). Mic mode smoke-tested: capture starts and
  listens without crashing (no human speaker in the test
  environment, so no live conversation was recorded — the file
  source exercises the identical turn logic).
- audio.cpp is loaded via `dlopen(RTLD_DEEPBIND)` in
  `engines-desktop` (fix for the ggml symbol collision with
  llama-cpp-sys that blocked Vulkan registration in one binary;
  verified: llama + audiocpp Vulkan coexist in the desktop binary).
- Features: `audiocpp` (GGUF ASR/TTS), `llama-cpu` (LLM, needs
  libclang+cmake), `gpu` (+Vulkan LLM, needs Vulkan SDK env),
  `mic` (cpal/ALSA, needs ALSA dev headers + pkg-config; dev host
  uses apt-downloaded .debs extracted under `spikes/tools/alsa`
  with a no-space symlink prefix at `/tmp/opencode/alsa-root`
  because the workspace path contains a space). Default
  `cargo test` (28 tests incl. desktop audio units) needs none of
  these and is warning-free.
- Kokoro fully removed (model files, demo wav, Rust adapter class);
  sherpa Moonshine ASR removed after the bench (audio.cpp Moonshine
  Small GGUF kept: WER 3.9% = sherpa accuracy, Vulkan wall ~0.4 s).
  TTS profiles live in `core::models::tts_profiles()` (11 profiles,
  RTF-ordered, voices listed, user scores recorded) — selecting a
  model/voice in the app is a profile switch, not a rebuild.

Next increments: egui GUI (voice/model selectors, transcript view),
Pronunciada adapter (Phase 4), packaging (rpath/bundled libs —
the dlopen search order in `audiocpp_adapter.rs` is the hook).

**GUI (iced, Orb design — user picked framework iced, then Orb look):**
`desktop/src/gui.rs` implements the minimal single-window UI:
center orb (custom canvas: layered translucent blobs; warm when
listening with real mic level, blue swirl while thinking, violet
pulse while speaking, red on error), one-line status, quiet
transcript, one big Talk/Stop button, and model/voice/backend
selectors folded behind a "Voices" toggle (progressive disclosure).
Worker thread owns the conversation manager; mic capture thread
feeds segments; barge-in uses the shared interrupt flag end-to-end.
Verified: full build with `--features audiocpp,llama-cpu,mic,gui`
and an 8 s live launch smoke on the dev desktop (window opened,
event loop alive, no errors). Build needs the extracted-deb
sysroots for ALSA + wayland/xkbcommon/fontconfig (pkg-config paths
must not contain spaces — `/tmp/opencode/*-root` symlink farms;
recipes in git history of this file's spikes). Default
`cargo test` (28 tests) remains feature-free and green.

## Phase 1 Rust core — implemented and verified on this host

(See git history / module docs; unchanged by the desktop decision.)

- `config`, `engines` (traits + fakes), `conversation` (state machine
  with barge-in predicate, scoring degradation, post-reply corrections),
  `pronunciation` (policy-based correction selection; Phase 1 stub
  lexicon), `prosody` (pure-Rust DSP), `models` (manifest + SHA-256
  validation + local import, no network code), `store` (SQLite + memory),
  `events` DTOs.
- Evidence: `cargo test` — **23 passed, 0 failed**;
  `cargo run --example demo_turn` completes a full fake-engine turn.
  This proves the state machine, not speech quality.

## What this means for the next phases (desktop-only)

1. **Phase 2 (next):** desktop engine adapters behind the core traits —
   evaluate Rust bindings for sherpa-onnx (C API) and llama.cpp against
   the spike-proven engine builds; `cpal` audio; GUI toolkit spike
   (egui vs iced per `DESKTOP_IMPLEMENTATION.md`). TTS speed finding
   (S1) is a Phase 2 selection task with measurements.
2. **Phase 4:** Pronunciada Rust/ONNX binding (S3 validated the model;
   binding risk R1 now applies to the C++ path, with ZIPA+GOP fallback).
3. Android work remains parked per `ANDROID_IMPLEMENTATION.md` until
   the user reschedules it.

## Evidence log (commands/artefacts)

- `spikes/sherpa/spike_asr_tts.py` — ASR/TTS/round-trip measurements above.
- `spikes/sherpa/spike_tts_output.wav` — Kokoro output used for the
  Pronunciada scoring checks.
- `spikes/llama.cpp/build/bin/llama-cli` + `spikes/models/*.gguf` —
  tok/s measurements above (build: portable cmake, Release, CPU only).
- `cargo test` (23 passed) and `cargo run --example demo_turn` in the
  workspace root.

## Not yet done (explicitly)

- Rust bindings for sherpa-onnx / llama.cpp / Pronunciada in the shipped
  code (spikes used Python/CLI front-ends to the same engines).
- Desktop GUI, microphone/speaker audio path, daemon/notifications.
- User-corpus pronunciation/ASR benchmarks (A10/A11) — needs recordings
  of real speakers, starting with the user.
- UniFFI bridge — parked with Android (ADR-013); desktop↔core is direct
  Rust, no bridge needed for v1.
