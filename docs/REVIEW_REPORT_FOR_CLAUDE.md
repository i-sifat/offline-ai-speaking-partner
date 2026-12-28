# Review Report — Standalone Offline AI Speaking Partner

**Purpose:** independent evaluation of this repository's architecture,
code, structure, and experimental evidence. The author (a previous AI
agent session, Dec 2026) asks the reviewer to be brutally honest:
find bugs, weak design points, and over-claims. Known issues are
listed in §5 so the reviewer can verify them rather than rediscover
only the easy ones — but the reviewer should look for more.

**Zip contents:** source code (`core/`, `engines-desktop/`), all
Markdown docs (root `*.md` incl. the architecture set 01–15 + bench
reports), model manifests (`models/manifests/`), spike bench scripts
(`spikes/**/*.py`, `spikes/*.sh` text only), raw bench results
(`benchmark-results/raw/*.json|txt|md`, `tts-audio/SCRIPT*.txt`),
and this report. **Excluded deliberately:** model weights (GGUF/ONNX
binaries, ~20 GB), wav audio demos (regenerable via spike scripts),
Rust `target/`, vendored clones under `spikes/llama.cpp`,
`spikes/llama-voice/src`, extracted SDKs under `spikes/tools/`,
Python venvs, and prebuilt binaries. Hashes/sizes of the excluded
models are recorded in `RESOURCE_BUDGET.md` §0 and
`TTS_CANDIDATE_SURVEY.md`.

## 1. What this project is

A fully offline, no-cloud, no-Python-at-runtime English speaking
partner + pronunciation coach for desktop (Linux first), with a
shared Rust core, native inference engines linked in-process, and
bundled models (no runtime downloads). Hard constraints are listed
in `README.md` §5. Android is designed (`ANDROID_IMPLEMENTATION.md`)
but deferred (ADR-013, desktop-only v1).

## 2. Architecture in one diagram

```mermaid
flowchart TB
    MIC[Microphone / WAV file] --> ASR[ASR: audio.cpp Moonshine GGUF]
    ASR --> CORE[core::ConversationManager]
    CORE --> LLM[LLM: Gemma 4 E2B via llama-cpp-2, Vulkan]
    CORE --> TTS[TTS: selectable profile via audio.cpp GGUF]
    CORE --> PRON[Pronunciation: stub (Phase 4)]
    CORE --> STORE[(SQLite)]
    TTS --> SPK[Speaker]
```

Platform shells (desktop GUI/mic) do not exist yet — see §5.

## 3. Repository map

| Path | Role |
|---|---|
| `core/` | Platform-independent Rust: conversation state machine, engines traits, model registry + TTS profiles, pronunciation feedback selection, prosody DSP, SQLite store |
| `engines-desktop/` | Desktop adapters: audio.cpp C-API FFI (primary), sherpa-onnx legacy adapters, llama-cpp-2 adapter (feature-gated) |
| `models/manifests/` | JSON model manifests (hashes unpinned — finding F7) |
| `benchmark-results/` | Raw bench outputs (JSON/txt) + bench scripts' inputs; wav demos excluded from zip |
| `spikes/` (scripts only in zip) | One-off bench/spike programs (Python sherpa benches, audio.cpp bench harness, llama-voice demo maker) |
| `*.md` (root) | Docs 01–15 + bench reports + this report. `IMPLEMENTATION_STATUS.md` is the living status log — read it first |

## 4. Verified measurements (dev host: Ryzen 7 3700X, RX 580 8 GiB, 23 GiB RAM)

All numbers below were measured on this host; methods and raw outputs
are in the linked docs. Nothing here is extrapolated.

- **LLM (Gemma 4 E2B Q4_K_M):** CPU 13.6–17.4 tok/s depending on
  build variant; **Vulkan (llama-cpp-2 release) 45.8 tok/s**,
  prompt+first ~0.05 s. Language-partner quality 36/38 (script in
  `LANGUAGE_PARTNER_BENCHMARK.md`).
- **TTS (audio.cpp GGUF, Vulkan, generation RTF):** Supertonic 0.060,
  Phonon 0.066, Pocket 0.069, MOSS-Nano 0.152, Qwen3-TTS-1.7B 0.569,
  Breeze ~1.0, Chatterbox ~0.9–1.2, OmniVoice 1.16. Sherpa-onnx TTS
  is CPU-only upstream (no Vulkan provider in `provider.cc` — read
  directly) and was deprecated for TTS by project rule.
- **ASR:** audio.cpp Moonshine Small GGUF (Vulkan) WER 3.9% on
  bundled test wavs = sherpa Moonshine tiny accuracy; chosen as ASR.
- **User listening verdicts:** Supertonic #1, Pocket #2, Kokoro last
  (removed — flat prosody, robotic); round-2 scores: Breeze 9,
  Qwen3-TTS 9, OmniVoice 8.5, MOSS-Nano 8.5, Chatterbox 8 (all /10,
  single reviewer = the user, 1-minute demos).

## 5. Known bugs, weaknesses, and open risks (author-found — verify these)

- **F1 — Llama adapter is a spike, not the final design**
  (`engines-desktop/src/llama_adapter.rs`): raw-completion prompt
  (no chat template), greedy sampling only, and a **fresh
  `llama_context` per `generate()` call** (no persistent KV session;
  the core re-prompts full history every turn, O(n²) over a long
  session). Reasoning-off for thinking models is currently achieved
  *by accident* (raw prompt does not trigger template thinking), not
  by an explicit template pin. Needs: chat template + explicit
  reasoning control + temperature/top-p chain + persistent context.
- **F2 — Unbounded history/storage growth.** `ConversationManager`
  keeps every turn in a `Vec` forever (prompt window is truncated,
  the Vec is not); SQLite store has no retention/pruning.
- **F3 — Interrupted-turn inconsistency.** On barge-in, the in-memory
  history stores the partially-spoken reply but the SQLite store
  skips the turn entirely — memory and DB diverge after interruptions.
- **F4 — Prosody DSP is heuristic and partly wasteful.**
  `estimate_f0` is computed twice per frame in `prosody::analyze`;
  syllable-rate is an energy-peak heuristic never validated against
  human counts; the F0 tracker showed octave artifacts in the TTS
  bench (e.g. implausible 294 Hz ranges). Treat all prosody outputs
  as unvalidated coaching aids.
- **F5 — Pronunciation is a stub.** `UnavailablePronunciation`
  returns an error and the core degrades to unscored turns (by
  design). The reference-phoneme table in
  `pronunciation::lexicon_en_us` is a ~17-word hand table plus a
  crude letter-to-sound fallback explicitly documented as not a
  validated G2P. No acoustic scoring exists yet (Phase 4).
- **F6 — No audio/UI layer yet.** There is no microphone capture,
  speaker playback, VAD endpointing, daemon, or GUI in the repo.
  The "desktop app" is engine adapters + examples only. Barge-in is
  unit-tested at the core-logic level only (predicate between TTS
  sentences), never with real audio.
- **F7 — Model pinning/packaging is incomplete.** Manifest hashes
  are empty (unpinned); `scripts/verify-models.sh` now reports this
  but nothing enforces it. There is no CI (.github absent), no
  installer packaging, and native-library location/rpath for a
  shipped binary is unsolved (dev builds rely on
  `spikes/audio-cpp/libpkg/libs` + `LD_LIBRARY_PATH`).
- **F8 — Build reproducibility is fragile.** Default `cargo test`
  needs network (sherpa-onnx-sys downloads its archive at build
  time). The `llama-cpu` feature additionally needs libclang +
  cmake (on the dev host: apt-downloaded .debs extracted locally,
  quoted `BINDGEN_EXTRA_CLANG_ARGS` because the workspace path
  contains a space, pip-cmake in PATH). The `audiocpp` feature
  needs `AUDIOCPP_LIB_DIR`. None of this is captured in a
  container/CI recipe yet.
- **F9 — FFI surface needs audit.** `audiocpp_adapter.rs` is
  hand-written FFI over ~20 C functions. Handles are documented
  not-thread-safe; the wrapper is `Send` but not `Sync` (Cell
  marker) and relies on the app serializing calls — nothing enforces
  that. Error paths free handles correctly by inspection, but there
  is no fuzz/leak testing, and one real bug class was already found
  and fixed during development (static-static link collision
  between sherpa-onnx-sys and llama-cpp-sys → shared sherpa linking;
  see `IMPLEMENTATION_STATUS.md`).
- **F10 — Evidence quality limits.** Quality rankings rest on
  single-reviewer, single-sample tests (user listening scores are
  from one pass; LLM quality script is one 5-turn script, revisited
  by a 38-point bench but still one reviewer, no blind judging).
  ASR WER is on 77 bundled words of clean speech — not the user's
  accented speech. Several licence notes in manifests/profiles say
  "verify before shipping" (Supertonic/Pocket bundles, Breeze,
  Phonon 40M is CC-BY-NC) — unresolved legal homework, tracked in
  the profiles themselves.
- **F11 — Legacy sherpa TTS adapters remain compiled in** while
  sherpa TTS is deprecated as the shipped path. They are profiles
  in the registry and fallbacks by design, but a reviewer may judge
  this as dead weight / confused engine story. Decide: delete or
  keep as explicit fallback.
- **F12 — Minor:** `ConversationManager::last_prosody_hint()` is a
  stub returning `None` (kept for API symmetry, not used);
  `cargo` edition is 2021 with no declared MSRV; `examples/` in
  engines-desktop require env vars documented only in
  `IMPLEMENTATION_STATUS.md`.

Fixed during the pre-zip self-audit (verify): stereo downmix in
`AudioCppTts` now averages channels instead of taking channel 0;
android/desktop JSON manifests synced to the GGUF entries (they had
drifted to a deleted Qwen2.5 sherpa entry); `scripts/verify-models.sh`
added (docs previously claimed scripts that did not exist).

## 6. Questions for the reviewer

1. Is the core/engines split (traits in core, platform adapters
   separate) the right shape, or should audio.cpp FFI live behind
   the same trait object the core already uses without the
   `Send`-but-not-`Sync` caveat?
2. Llama adapter: persistent session context design (self-referential
   model/context lifetimes in Rust) — recommended pattern?
3. Chat-template + reasoning-off pinning for Gemma/Qwen3 thinking
   models via llama-cpp-2: correct API usage?
4. TTS profile registry: is encoding RTF/licence/user-score into
   shipped code wise, or should profiles be config data only?
5. Packaging: best practice for shipping audio.cpp shared libs +
   ggml Vulkan libs + sherpa shared libs in one Linux binary
   (rpath, static vs shared, per-engine link conflicts like F9)?
6. Test strategy gaps: what would you add before calling Phase 2
   done (audio loop test with synthetic mic input? FFI leak checks?
   long-session soak)?
7. Anything in the docs that *overclaims* relative to the code/data?
   (The author tried to label [Measured]/[Estimate] everywhere —
   please check.)

## 7. Rebuild instructions (dev host recipe)

```bash
export PATH="$HOME/.cargo/bin:$PATH"          # rustup toolchain
cargo test                                    # core + sherpa adapters (default)
# audio.cpp adapter (needs the lib archive extracted at spikes/audio-cpp/libpkg/libs):
LD_LIBRARY_PATH="$PWD/spikes/audio-cpp/libpkg/libs:$PWD/target/debug" \
  cargo run -p speaking-partner-engines-desktop --features audiocpp --example audiocpp_spike
# llama adapter CPU (needs libclang + cmake on PATH; see IMPLEMENTATION_STATUS.md Phase 2.2):
LIBCLANG_PATH=<llvm-lib-dir> BINDGEN_EXTRA_CLANG_ARGS="'-I<clang-include-dir>'" \
  cargo run -p speaking-partner-engines-desktop --features llama-cpu --example llama_spike
bash scripts/verify-models.sh
```

Model files are not in this zip; URLs, exact byte sizes, and SHA-256
prefixes are recorded in `RESOURCE_BUDGET.md` §0,
`TTS_CANDIDATE_SURVEY.md`, and `benchmark-results/COMMANDS.md`.
