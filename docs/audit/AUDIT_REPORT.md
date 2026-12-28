# Audit report

Audit date: 26 December 2026. No Rust source, dependency or existing document was changed, except `README.md`.

Labels: **VERIFIED** (run, or read directly in code/data), **LIKELY** (follows from code, not run), **UNKNOWN**, **RECOMMENDED**.

**What was run** (on a copy, rustc 1.97.1): `cargo test --locked` (30/30 pass, default features), `cargo clippy` (warnings), RustSec database match on `Cargo.lock`, two small bug reproductions, RTF recalculation from raw files.
**Not run:** any model, GPU, microphone, the GUI, builds with `audiocpp`/`llama-*`/`gui`, Windows.

## 1. Executive summary

The core design is good: small engine traits, a testable conversation core, pinned downloads and honest benchmark notes. The desktop wiring around it is weak.

| Top problem | Label |
|---|---|
| GUI never calls `start_session()`, so every turn returns `wrong_state`; the error is then overwritten | VERIFIED (core behaviour reproduced; GUI by reading) |
| `LlamaBatch::new(512, 1)` with all prompt tokens added at once; more than 512 fails | VERIFIED in crate 0.1.161 source; not run with a model |
| GUI barge-in flag is never reset, so later replies are cut after one barge-in | VERIFIED by reading |
| GUI Stop/Talk can leave the old mic thread alive; audio after Stop is still processed | VERIFIED by reading |
| Full LLM reply is generated before TTS starts; UI gets events only after the turn | VERIFIED |
| CI packages native libraries without checksum verification | VERIFIED |
| Windows CI build fails in `ggml-cpu.c`, so no Windows package (see section 2) | VERIFIED |

Fix the P0 items before adding any new feature.

## 2. Git history

**VERIFIED** from the `.git` folder sent after the first pass. The audited files match `HEAD` (`9afe809`).

30 commits on `main`, one author, all dated 26 Dec 2026 (+06:00). Tag `v1.0.0` is at `23e3e02`, one commit before `HEAD`.

| Commits | What changed |
|---|---|
| `32b7c04` | Whole v1.0.0 project added at once, so earlier development is not visible |
| `a0e8c37`, `edc7bae`, `4e6e3a5` | sherpa-onnx adapters, voices and bundled libs removed; audio.cpp only |
| `d5702f0`, `7e20155`, `4ea601e`, `4ad4a45` | Small cleanup |
| `24a229c`, `30ac5e8`, `2d10613`, `1ec5b66`, `6da74e1`, `0c6d3a3` | deb, rpm, setup exe, zstd, stripping, library path |
| `12a4fc4` to `ec49c16` | Repeated fixes for MSVC PDB race on Windows |
| `1c60a28` to `9afe809` | Moved to MinGW cross-build, then more build fixes (`_WIN32_WINNT`) |
| `e8f4b6c` | Removed most CPU variants of audio.cpp's ggml |

Findings:

- **Not regressions:** `LlamaBatch::new(512, 1)` and the GUI without `start_session` are there since the first commit. So the GUI never completed a turn in any committed version.
- **Abandoned:** sherpa-onnx path and native MSVC build.
- **New finding (old CPUs):** `e8f4b6c` keeps only `x64` and `haswell` (plus `zen4` on Linux). CPUs with AVX but no AVX2 (Sandy/Ivy Bridge, older FX) now fall to baseline `x64`. LIKELY slower CPU speech and voice on the older PCs you target; not measured. The commit message says the other builds are unused, which is not true for these CPUs.
- **Secrets:** a simple pattern scan of all patches found none.
- **CI:** 8 runs for `v1.0.0` (the tag was moved between commits) all ended in failure. See below.

### Why the Windows build failed

**VERIFIED (GitHub API):** in the runs for `23e3e02` and `2e039b1`, Linux passed, step "Build the Windows package (cross)" failed, and setup exe and release were skipped. So those runs published nothing. CI logs need sign-in and were not read.

**VERIFIED (reproduced here with Ubuntu 24.04 MinGW GCC 13, llama-cpp-sys-2 0.1.161):** `ggml-cpu.c` does not compile: `unknown type name 'THREAD_POWER_THROTTLING_STATE'`. The headers do not declare this type, even with `_WIN32_WINNT=0x0A00`.

Why the earlier attempts did not help:

1. `3d99f79` to `23e3e02` tried to define `_WIN32_WINNT=0x0A00`. At `23e3e02` the toolchain file also pointed to the real compiler, so the wrapper was likely bypassed.
2. `9afe809` (HEAD) fixes the wrapper use, but the define alone still gives the same error here. **HEAD would very likely fail too.** No CI run for it was seen.

**Fix:** `docs/audit/P0-7-windows-mingw.patch` (not applied). The wrapper adds a small header with the missing type, only for `ggml-cpu.c`. The power-throttling feature stays.

```
git apply docs/audit/P0-7-windows-mingw.patch
```

Tested: patch applies; the patched wrapper compiles `ggml-cpu.c`. The other ggml base and generic CPU files also compiled with MinGW.
**Not tested:** architecture-specific files, llama.cpp itself, Vulkan shaders, Rust build, final link, running on Windows. A later error may still appear; check with a CI run.

Do not use `_WIN32_WINNT=0x0601` for the whole build as a shortcut: it hides this block but can break other code that needs Windows 10.

## 3. Current architecture

| Part | Files | Job | Decision |
|---|---|---|---|
| Core | `core/src/{conversation,engines,config,events}.rs` | Turn state machine, traits | Keep |
| Models | `core/src/models.rs` (~980 lines) | Manifests, hashes, TTS list, download list | Split into 3 files later |
| DSP | `core/src/{prosody,pronunciation}.rs` | Prosody, correction policy | Keep; run only when used |
| Store | `core/src/store.rs` | SQLite / memory history | Keep; connect or feature-gate |
| LLM | `engines-desktop/src/llama_adapter.rs` | llama.cpp | Fix |
| ASR/TTS | `engines-desktop/src/audiocpp_adapter.rs` | `dlopen` FFI to audio.cpp | Keep; harden loading |
| App | `desktop/src/*` | CLI, GUI, audio, download | Fix; separate session controller from UI |
| Vendor | `third_party/gpu-allocator` | Windows DX12 version fix | Keep until upstream fixes; record the diff |
| Build | `build.rs`, `scripts/`, `.github/workflows/release.yml` | Packaging | Fix supply chain |

Missing: hardware detection, automatic backend choice, monitoring, notifications, background service.

Threads in GUI: UI, one worker (engines), one mic thread, audio callbacks, plus llama/audio.cpp pools. No async runtime of our own; this is suitable.

Dependencies:

| Dependency | Why | Verdict | Score |
|---|---|---|---:|
| llama-cpp-2 | GGUF LLM, Vulkan | Right choice; pin version | 8 |
| audio.cpp (dlopen) | Vulkan TTS/ASR | Proven by benchmarks; young ABI, hand-written FFI | 7 |
| iced 0.14 | GUI | Works; brings a large tree (wgpu) | 6 |
| cpal | Audio | Right choice | 8 |
| ureq 2 (rustls) | Download | Small and fit; 3.x can be considered later | 8 |
| rusqlite bundled | History | Fit, but unused by app; old bundled SQLite | 5 |
| serde, serde_json, sha2 | Data, hashes | Standard | 9 |
| encoding_rs | Streaming UTF-8 | Small, correct use | 8 |

## 4. README accuracy

| Old claim | Reality |
|---|---|
| "No implementation has started" | About three crates and a GUI exist |
| sherpa-onnx + Kokoro, Android Kotlin | audio.cpp; Android not built |
| No runtime model downloads | App downloads on first run |
| No GPU requirement discussed | Vulkan is the main path |

`README.md` is rewritten. The old text is in `docs/RESEARCH_PROPOSAL.md`.

## 5. Scores (architecture and stack)

Judgement from code reading; 10 = production ready.

| Category | Score | Reason |
|---|---:|---|
| Architecture | 6 | Good traits; synchronous `Vec<SessionEvent>` blocks streaming |
| Code quality | 6 | Readable, tested core; duplicated CLI parsing; clippy warnings |
| Performance | 5 | Fast engines, but no sentence streaming; engines reload on every Talk |
| Memory | 5 | History capped; reload holds two engine sets at once |
| GPU efficiency | 6 | Measured tuning; no VRAM budget or fallback |
| CPU efficiency | 7 | Thread cap from a real sweep; unused prosody work each turn |
| Security | 6 | Hash-pinned downloads; weak CI supply chain and load checks |
| Reliability | 3 | GUI broken; 512 limit; panic on bad WAV |
| Maintainability | 6 | Good comments; 30+ Markdown files with old claims |
| Dependency selection | 7 | Mostly small and justified |
| Scalability | 5 | Model names hard-coded in `engine_factory.rs` |
| Industry standard | 4 | No typed app errors, structured logs, lockfile use in CI, or integration tests |

## 6. Scores (functions and logic)

| Item | Score | Reason |
|---|---:|---|
| `models_download::download_entry` | 8 | HTTPS check, path check, size limit, hash, atomic rename. No resume or disk check |
| `models::validate_entry` | 8 | Correct; empty hash means existence check only; never called at engine load |
| `ModelRegistry::import_local_file` | 7 | Refuses different overwrite; unused |
| `ConversationManager::process_turn` | 5 | Clear states; blocking; no cancel during generation |
| `split_sentences` | 4 | Splits "3.5" and "e.g." |
| `LlamaCppEngine::generate` | 4 | KV reuse is good; 512 limit; stale bookkeeping after decode error |
| `LlamaCppEngine::build_prompt` | 5 | Silent fallback to raw prompt, no stop strings |
| `AudioCppSession` (load/run/drop) | 7 | Frees handles on errors; `frames * channels` unchecked |
| `wav::read_wav` + `resample` | 3 | Zero sample rate panics; unbounded memory; no low-pass on downsample |
| `vad_segments` / `MicCapture::next_turn` | 5 | Simple fixed threshold; same logic written twice |
| `play_pcm` | 5 | New stream per sentence; no timeout; tail may be cut (LIKELY) |
| `gui::worker_loop` / `start_mic_thread` | 2 | See section 1 |
| `prosody::analyze` | 5 | `estimate_f0` runs twice per voiced frame |
| File structure | 7 | Clean workspace; root folder crowded with documents |

## 7. Adapters, RTF and engines

### Adapters
- Traits are small and consistent. Errors are only a `String`, so the app cannot tell "out of VRAM" from "file missing". RECOMMENDED: add an error kind.
- `on_token` cannot return "stop". Generation cannot be cancelled.
- `ReplyDelta` copies the whole reply for every token (O(n²); small at 280 tokens).
- The `transmute` to `LlamaContext<'static>`: VERIFIED that in 0.1.161 the context stores a raw pointer and `PhantomData`, so it is not dangling today. It can break on upgrade. Keep the version exact (`=0.1.161`).
- audio.cpp downmix and FFI cleanup are reasonable. `sample_rate` `Mutex` is not needed.

### RTF and speed numbers
- Formula used: `synthesis_time / audio_duration`. Correct.
- VERIFIED: registry values equal the arithmetic mean of 6 per-line RTFs in `batch_*` raw files (Supertonic, Phonon, Pocket, MOSS, Qwen 1.7B, Breeze, Chatterbox, OmniVoice).
- Qwen 0.6B value (2.70) includes model loading. It must not be sorted or compared with the others.
- Older docs also use `rtf_incl_load`, and "1.26× realtime" to mean *slower* than real time. Use one definition.
- Mean of ratios gives short lines equal weight. Better: `sum(time) / sum(audio)`, plus worst case.
- `examples/audiocpp_spike.rs` divides by duration without a zero check.
- llama `gen_tok_s` in the adapter log is usable; it includes callback time.
- Six lines and one run are too few for stability claims. No thermal data.

### Engines and RX 580
- VERIFIED: one device (0), `n_gpu_layers = 1000` for Vulkan, `n_ctx = 4096`, Q8 KV by default, `RADV_PERFTEST=nogttspill` set on Linux.
- VERIFIED: no retry on CPU if Vulkan load fails. No VRAM check.
- UNKNOWN: total VRAM of LLM + ASR + TTS; Q8 KV behaviour when flash attention is off; Windows Vulkan on Polaris.
- TDR/DeviceLost on long work is a documented hazard in the repo notes, not reproduced there.
- `Drop` order is handled. Engines are never unloaded when idle.
- `Qwen3-TTS 0.6B` uses voice `clone` but no reference audio is passed (LIKELY unusable).

## 8. Security findings

No Critical issue confirmed. No secrets found by a simple pattern scan (not a full scan).

| ID | Sev. / confidence | Where | Weakness and why it matters | Scenario | Fix |
|---|---|---|---|---|---|
| S1 | High / high (needs upstream compromise) | `release.yml` "Fetch audio.cpp"; `package-windows.sh` | Native binaries downloaded with no pinned SHA-256 | A replaced release asset ships to all users | Pin hash, `curl -f`, fail on mismatch |
| S2 | Medium / medium | `audiocpp_adapter::candidate_paths` | Bare library name is the last choice; Windows search can include the current folder | Planted `audiocpp.dll` runs when the shipped one is missing | Load only absolute paths near the program |
| S3 | Medium (privacy) / high | `gui.rs::start_mic_thread` | Capture continues after Stop for up to one segment | Private speech is processed and answered after Stop | Stop flag checked inside capture; join thread |
| S4 | Medium / high, reproduced | `wav.rs::read_wav`, `resample` | Zero rate panics; tiny rate or huge file exhausts memory | A shared bad WAV kills the app | Limit size, duration, rate (8–192 kHz), channels |
| S5 | Medium / medium | `engine_factory::{default_models_root,build_*}` | Models not verified at load; `./spikes` in current folder is trusted | A bad GGUF in a downloaded folder reaches the C++ parser | Verify on install, cache result; dev path only in debug builds |
| S6 | Low / high | `AUDIOCPP_LIB_PATH/DIR` | Environment chooses native code | Attacker who already controls the environment | Ignore in release, or document |
| S7 | Low / high | `Cargo.lock` libsqlite3-sys 0.30.1 | RUSTSEC-2026-0459 (crafted DB + WAL). The app does not open a DB today | Becomes real when history is connected | Upgrade rusqlite to 0.41+ before connecting |
| S8 | Low / medium | `Cargo.lock` | `lru` 0.16.4 unsound (RUSTSEC-2026-0253). Unmaintained: `paste`, `ttf-parser`, `zbus_names`, `zvariant`, `zvariant_derive` | No known path in this app | Update with iced; add `cargo audit` to CI |
| S9 | Low / high | `release.yml` | `contents: write` for all jobs; actions pinned by tag | Compromised action can change releases | Read by default; write only in release job; pin commits |
| S10 | Info | `main.rs` | Transcripts printed to terminal | Saved logs contain speech | Note it, or add quiet mode |

Unsafe code is in the FFI adapter and the one `transmute`. There is no network server, IPC or auto-update. Model URLs use the `main` branch: the hash keeps this safe, but downloads will fail if upstream replaces a file (reliability; pin the revision).

## 9. Performance and memory weaknesses

| Weakness | Evidence | Effect |
|---|---|---|
| Generate everything, then speak | `process_turn` steps 3–4 | First audio waits for the whole reply |
| Engines rebuilt on each Talk, profile or backend change | `gui.rs::update` | Seconds of delay; old and new models both in VRAM |
| After 12 turns the prompt start changes every turn | `build_messages` + KV prefix check | Full prefill each time; hits the 512 limit |
| Barge-in also forces full prefill | History differs from KV | Same |
| Prosody computed, then dropped because scoring is a stub | `process_turn` step 2 | Wasted CPU each turn |
| New output stream per sentence | `play_pcm` | Gaps |
| Mic queue fills while busy | `sync_channel(64)` + `try_send` | Old audio or speaker echo starts the next turn (LIKELY) |
| Barge-in uses only loudness | `audio.rs` | Speaker can interrupt itself without headphones (LIKELY) |

## 10. Patch map

| ID | File | Problem | Change | Pri | Risk | Benefit |
|---|---|---|---|---|---|---|
| P0-1 | `gui.rs::worker_loop` | No session | Call `start_session()` after build | P0 | Low | GUI works |
| P0-2 | `llama_adapter.rs` | 512 limit | Decode prompt in chunks of 512; logits on last only | P0 | Low | Long chats work |
| P0-3 | `gui.rs` | Flag not reset; error hidden | Reset before turn; keep error status | P0 | Low | Correct behaviour |
| P0-4 | `gui.rs`, `audio.rs` | Mic lifecycle | One owned capture thread, stop token, drop queued audio | P0 | Medium | Privacy, no duplicates |
| P0-5 | `wav.rs` | Panic/OOM | Validate header and limits; tests | P0 | Low | No crash |
| P0-6 | CI, package script | No hash | Pin SHA-256, `--locked`, least permission | P0 | Low | Supply chain |
| P0-7 | `scripts/package-windows.sh` | `ggml-cpu.c` fails on MinGW; no Windows package or release | Apply `P0-7-windows-mingw.patch`, then run CI | P0 | Low | Windows build can pass this step |
| P1-1 | `gui.rs`, `engine_factory.rs` | Reload every time | Keep engines; rebuild only changed one; drop old first | P1 | Medium | Speed, VRAM |
| P1-2 | `core` | Blocking events | Event sink callback + cancel token | P1 | Medium | Live UI, stop generation |
| P1-3 | `core`, `desktop` | No streaming TTS | Sentence queue: LLM → TTS → playback, bounded | P1 | Medium | Low first-audio delay |
| P1-4 | `engine_factory.rs` | Hard-coded models | Select from manifest; CLI and GUI option | P1 | Low | Downloaded models usable |
| P1-5 | `llama_adapter.rs` | Error state, template | Reset KV on error; stop strings; report fallback | P1 | Low | Stable replies |
| P1-6 | `engine_factory.rs` | Silent CPU / no fallback | Validate backend; fallback with a notice | P1 | Medium | Works on more PCs |
| P2-1 | `conversation.rs` | Prefix churn | Trim history in blocks (e.g. 12 → 6) | P2 | Low | Fewer full prefills |
| P2-2 | `conversation.rs`, `prosody.rs` | Waste | Analyse only when scoring works; one F0 call | P2 | Low | Less CPU |
| P2-3 | `audio.rs` | Stream per sentence | One persistent output stream with timeout | P2 | Medium | No gaps |
| P2-4 | `audio.rs`, `wav.rs` | Aliasing | Low-pass before downsample | P2 | Low | Better ASR (to measure) |
| P2-5 | package scripts, `release.yml` | AVX-only CPUs lose their build (`e8f4b6c`) | Keep `sandybridge` and `sse42` variants if shipped upstream | P2 | Low | Faster on old CPUs (measure) |
| P3-1 | `main.rs` | Two parsers | One parser function | P3 | Low | Less code |
| P3-2 | `models.rs` | Large, duplicated data | Split; one manifest source | P3 | Medium | Easier edits |
| P3-3 | repo | No licence; warnings | Add `LICENSE`; clear clippy | P3 | Low | Clean release |
| P3-4 | `Cargo.toml` | Advisories | Upgrade rusqlite; `cargo audit` in CI | P3 | Low | Safety |
| P4 | new modules | Features | Section 11 | P4 | — | — |

Order: P1-3 needs P1-2. P1-6 and section 11 need typed errors. Connecting the store needs P3-4 first.
Independent and safe to do alone: P0-1, P0-2, P0-3, P0-5, P0-6, P0-7, P2-2, P2-4, P3-1, P3-3.

## 11. Future feature logic (design only)

### Shared base
One **supervisor thread** holds a bounded event channel, one timer (next due job) and a policy file.
`Probe -> Sample -> Evaluator (pure function) -> State change -> Notifier -> UI`.
Evaluators have no I/O, so tests use recorded samples. Every probe may return `Unknown`; unknown is never treated as zero.
State: `Normal -> Warning -> Critical`, with hysteresis (different enter/leave limits). Notify only on a change. Dedupe key `(kind, subject, level)` with cooldown.
Resource target (to measure): near 0% CPU when idle, a few MB of RAM.
No data leaves the PC. Do not log transcripts.

### 1. RAM manager
- **Data:** Linux `/proc/meminfo`, `/proc/pressure/memory`, own `/proc/self/status`; Windows `GlobalMemoryStatusEx`, memory resource notification, process counters. The `sysinfo` crate is an option if two native probes are too much work.
- **Logic:** Warning if available < max(15%, 1.5 GB); Critical if < max(7%, 768 MB) or sustained PSI stall. Limits are starting values to tune.
- **Fit check:** `need = measured peak for (model, backend, ctx) + 20% margin`. If never measured, say "unknown, estimate only".
- **Failure/security:** no killing of processes, no memory tricks. Offer unload or a smaller model.
- **Tests:** fake samples; boundary and flapping cases.

### 2. Background service and notifications
- Per-user, opt-in: systemd user service on Linux, Task Scheduler logon task on Windows. Not a system service (no admin, no access to the user's audio).
- The service never opens the microphone. Lifecycle: `Starting -> Running -> Stopping`; one instance lock; restart limit with backoff.
- UI talks over a user-only Unix socket or named pipe; fixed message types, size limit, no commands that run programs.
- Events from the OS where possible (PSI trigger, file watch); else one timer at 5 s under load, 30–60 s idle.
- Missed events after sleep: take a fresh sample, do not replay.
- **Tests:** start/stop, double start, crash restart, duplicate notification.
- Start inside the app process; split into a service only when the user really needs checks while the app is closed.

### 3. Storage manager
- Watch free space of the models and data volumes; size of models, `.part` files, caches.
- Before download: `free >= remaining bytes + max(1 GB, 5%)`. Re-check while writing; handle "disk full" and keep or remove `.part` by rule.
- Add HTTP Range resume (hash the whole file at the end).
- Never delete user data automatically; list items and ask. Refuse symlinks that leave the models folder.
- **Tests:** fake free-space provider, interrupted download, changed models path.

### 4. Performance diagnosis
- Inputs per turn: VAD end, ASR time, prefill time, decode tok/s, TTS time, first-audio time, RAM, VRAM, temperature, clock, backend.
- AMD Linux: `mem_info_vram_used/total`, `gpu_busy_percent`, hwmon under `/sys/class/drm`. Windows: DXGI memory query; temperature may be UNKNOWN.
- Compare with this PC's own profile (median of last N). Rules, most specific first: VRAM near full + decode drop = spill; high temperature + clock drop = throttling; slow cold load only = disk; low GPU busy with Vulkan selected = CPU fallback; high RAM pressure = paging.
- Output: finding, evidence, confidence, one action. No rule match means "cause unknown".

### 5. Backend selection
Keep it in a `plan()` pure function: hardware + profile + request -> ordered candidates.
```
candidates = [Vulkan all layers, Vulkan partial layers, CPU]
skip if engine not built, no device, known crash for this (driver, model, config),
     or measured VRAM > free VRAM - margin
pick the fastest stable one that meets the latency target
load it, run a 16-token probe with timeout
on failure: unload, record reason, try next
all fail: show the exact reason
```
- LLM, ASR and TTS are planned together against one VRAM budget. With little VRAM, keep the LLM on GPU only if the others still fit.
- Partial layer count comes from measurement; model file size is not VRAM use.
- Switch only between turns. A driver crash can kill the process, so run first-time probes in a child process and write a "trying" marker.
- **Tests:** table tests with fake hardware.

### 6. Per-PC profiling
1. Detect CPU, RAM, GPU, VRAM, driver. 2. Show compatible models and download size; download only after consent.
3. For each config: warm-up, then 3–5 runs; record load time, prefill tok/s, decode tok/s (median and worst), peak RAM/VRAM.
4. Sweep threads, GPU layers, context; stop early when a config cannot fit.
5. Stability: 5–10 minute loop; use the **last third** as sustained speed. 6. Save JSON keyed by hardware, driver, engine version, model hash.
- Cancel any time; do not run on battery or while chatting; stop at temperature limit. Driver or engine change marks the profile old.

### 7. Model recommendation
- Quality comes from a versioned local score table (the repo's language-partner bench), with "unrated" allowed.
- Recommend B over A only if: B fits, quality >= A minus a small margin, and sustained speed is >= 25% better **or** memory is >= 25% lower; or quality is clearly higher and latency still meets target.
- Show numbers and trade-offs. At most once per 14 days per pair; "never ask" option. Never auto-switch or auto-download.

### 8. TTS profiling
- Measure load time, first-audio latency, RTF, peak RAM/VRAM, failures.
- `RTF = sum(synthesis seconds) / sum(audio seconds)`; load excluded; monotonic clock; warm-up discarded; reject zero-length audio; report worst line too.
- `audio seconds = frames / sample_rate`. Streaming: first-audio is time to the first chunk. Offline engines: time to the first sentence.
- Same fixed script (short, question, long) for all. Quality and voice: user listening score; speed never overrides a large quality gap.
- Suitable for live talk: worst RTF < 0.8 with the LLM loaded.
- Recommend another model with the same rules as feature 7.

## 12. Lightweight plan

| Now | Better | Trade-off | Same function? |
|---|---|---|---|
| Reload all engines | Keep and swap one | Memory stays used; add idle unload option | Yes |
| Prosody always | Only when a consumer exists | None | Yes (output is dropped now) |
| Full string per token | Send only the new piece | Event type changes | Yes |
| Output stream per sentence | One stream | More state | Yes |
| 100 ms GUI polling | Channel subscription | Small rewrite | Yes |
| rusqlite always compiled | Cargo feature | Build matrix | Yes, if app enables it when used |
| iced default features | Check which are needed (`cargo tree`) | Must test render | UNKNOWN until tested |
| Two VADs, two resamplers, two parsers | One of each | Needs tests | Yes |
| Models hashed by several commands | Cache (size, mtime, hash) | Weaker against local tampering | Yes |

Release profile (LTO, strip) is already good. Binary size was not measured. CI builds may use CPU features of the build machine: UNKNOWN, check `GGML_NATIVE` is off for release.

## 13. Recommended architecture

```
desktop-ui (CLI / iced)  -> commands/events
session controller       -> owns mic, playback, cancel token, state machine
core (pure logic)        -> conversation, plan(), evaluators, recommendation
engine host              -> loads/unloads LLM, ASR, TTS
platform probes          -> RAM, VRAM, disk, thermal (Linux/Windows)
supervisor               -> one timer, notifier, policy
```
Useful: explicit state machines, typed errors, bounded channels, cancel tokens, pure decision functions, `tracing` with no transcript text.
Not needed now: microservices, async runtime everywhere, plugin system, DI framework, a trait for every module. Start with modules inside the current crates.

## 14. Documentation cleanup plan (proposal; needs approval)

| Target | Source files |
|---|---|
| `docs/architecture.md` | SYSTEM_ARCHITECTURE, DESKTOP_IMPLEMENTATION, REPOSITORY_STRUCTURE, PRONUNCIATION_ENGINE, MODEL_STRATEGY |
| `docs/decisions.md` | TECHNOLOGY_DECISIONS, FINAL_MODEL_AND_RUNTIME_DECISION, EXISTING_PROJECT_COMPARISON |
| `docs/benchmarks/` | *_BENCHMARKS, *_COMPARISON, *_REPORT, HARDWARE_AUDIT, TTS_*, MULTI_TURN, MODEL_ACCURACY, RX580 notes |
| `docs/plan.md` | IMPLEMENTATION_ROADMAP, IMPLEMENTATION_STATUS, TESTING_AND_ACCEPTANCE, RISK_REGISTER, PROJECT_VISION |
| `docs/archive/` | RESEARCH_PROPOSAL, GITHUB_RESEARCH, REVIEW_REPORT_FOR_CLAUDE, ANDROID_IMPLEMENTATION |

Known outdated or wrong:
- `REVIEW_REPORT_FOR_CLAUDE.md`: says no GUI, no CI, unpinned hashes, fresh context per turn.
- `IMPLEMENTATION_STATUS.md`: ends with "not yet done" items that are done; says tests are warning-free (they are not now).
- `SYSTEM_ARCHITECTURE` and other early documents: check sherpa-onnx statements.
- `GITHUB_RESEARCH.md`: points to `MODEL_LICENSES.md`, which does not exist.
- `scripts/package-linux.sh` carries its own README text, separate from `scripts/PACKAGE_README_LINUX.md`.

Delete nothing until a section-by-section merge is checked. Code comments and scripts refer to file names, so update those links in the same change.

## 15. Roadmap

1. **Week 1:** P0-1 to P0-7, with a regression test for each.
2. **Next:** P1-4, P1-1, P1-2, P1-3; measure first-audio latency before and after.
3. **Then:** P1-5, P1-6, P2; test on the RX 580: 30-minute chat, total VRAM, Windows.
4. **Then:** profiling (features 6 and 8), backend plan (5), recommendation (7).
5. **Later:** storage, RAM, diagnosis, background service; pronunciation Phase 4.
