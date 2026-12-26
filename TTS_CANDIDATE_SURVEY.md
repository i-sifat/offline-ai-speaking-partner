# TTS Candidate Survey — 20+ Models, Vulkan Verdicts, Bench Results

No sugar-coating: every row states the execution path that was
actually verified (source-read or measured on this host: Ryzen 7
3700X + RX 580 8 GiB, RADV). "Vulkan-capable" means the model runs
through ggml's Vulkan backend (audio.cpp / llama.cpp family) on this
exact GPU — verified by running it, not by README claims alone.
Bench method: identical 6 emotion sentences; audio.cpp CLI per-sentence
invocations (wall includes process start + model load — labelled
`incl_load` where relevant); sherpa numbers are from
`TTS_BENCHMARK.md`. User listening verdicts are recorded where given.

## 1. Sherpa-onnx native families (CPU-only on this host — no Vulkan EP upstream)

Source-verified: sherpa-onnx `provider.cc` (master, read 25 Dec 2026)
supports cpu/cuda/coreml/xnnpack/nnapi/trt/directml/spacemit/openvino
only. **No Vulkan provider exists upstream**; `provider="vulkan"`
silently falls back to CPU (measured, `TTS_BENCHMARK.md` §4c).

| # | Model | Size (bundle) | Measured CPU RTF | Verdict |
|---|---|---:|---:|---|
| 1 | **Supertonic 3 int8** | 139 MB | 0.22 | **User top choice — current default** (sherpa route) |
| 2 | **Pocket TTS int8** | 194 MB | 0.53 | User #2 — kept (clone profiles) |
| 3 | Kokoro-82M int8 multi | 183 MB | 1.29 | User rejected (flat prosody) — **deleted** |
| 4 | ZipVoice distill int8 | 146 MB + vocos 52 MB | 0.7–1.1 | User rejected voice — **deleted** |
| 5 | Matcha-TTS (en_US sherpa) | ~50–100 MB class | not benched | Older quality class; CPU-only; skip unless free |
| 6 | Kitten TTS Nano/Mini | ~25–100 MB class | not benched | Tiny/fast, low quality class; skip |
| 7 | Piper / VITS en_US voices | ~20–120 MB per voice | not benched | Very fast, robotic; emergency fallback only |
| 8 | MMS-TTS en | ~150 MB class | not benched | Mid quality, CPU-only; skip |
| 9 | MeloTTS (community sherpa ports) | ~100 MB class | not benched | Not in sherpa 2.0.4 family list; skip |

## 2. GGML / audio.cpp Vulkan-capable (verified running on RX 580 where marked BENCHED)

Runtime: official audio.cpp v0.9.9 prebuilt
(`audio-v0.9.9-bin-ubuntu-x64-vulkan-portable`), device verified:
`Vulkan0 RX 580 2048SP (RADV POLARIS10)`. GGUF packages from
`audio-cpp/audio.cpp-gguf` on Hugging Face.

| # | Model (GGUF) | Size | Vulkan on RX 580? | Measured (this host) |
|---|---|---:|---|---|
| 10 | **Supertonic-3 Q8_0** | 193 MB | **Yes — BENCHED** | Wall 0.67–0.76 s/sentence **incl. load**; RTF-incl 0.13–0.25 (vs sherpa CPU synth-only RTF 0.22) |
| 11 | **PocketTTS English Q8_0** (+alba embedding) | 128 MB + 6 MB | **Yes — BENCHED** | Wall 0.34–0.50 s/sentence incl. load; RTF-incl 0.12–0.18 — fastest wall of all candidates |
| 12 | **MOSS-TTS-Nano-100M Q8_0** | 193 MB | **Yes — BENCHED** | Wall 0.70–1.00 s/sentence incl. load; RTF-incl 0.20–0.35; 48 kHz output |
| 13 | **Qwen3-TTS-0.6B-Base Q8_0** | 1991 MB | **Yes — BENCHED** | Wall ~17 s/sentence incl. load; marginal-generation RTF ≈0.55 (long−question delta); CPU marginal ≈2.1. Wavs saved for listening (`gguf_qwen3tts_*_vulkan.wav`) |
| 14 | Qwen3-TTS-1.7B-CustomVoice Q8_0 | 2817 MB | Same runtime — capable | Not downloaded (disk). The emotion-instruct flagship; first candidate if disk is freed |
| 15 | MOSS-TTS-Local-v1.5 Q8_0 | ~6.0 GB (upstream GGUF) | Same runtime — capable | Not downloaded (disk). 48 kHz stereo, parity-verified port (mudler/moss-tts.cpp) |
| 16 | MOSS-TTS-Realtime GGUF | ~1 GB class | Same runtime — capable | Not benched (Nano covers the family probe) |
| 17 | MOSS-TTS-Delay (8B) GGUF | multi-GB | Same runtime — capable | Not benched (size/speed class wrong for realtime partner) |
| 18 | Higgs Audio v3 TTS 4B GGUF | ~4 GB class | Same runtime — capable (upstream claims <6 GB VRAM Vulkan optimisation) | Not downloaded (disk) |
| 19 | Breeze-TTS-2 GGUF Q4_0 | 3795 MB | Same runtime — capable | Not downloaded (disk). Inline `(laugh)` acting cues per upstream |
| 20 | OmniVoice GGUF Q8_0 | 1350 MB | Same runtime — capable | Not downloaded (disk). 646-language clone/design claims unverified here |
| 21 | Chatterbox-Turbo GGUF Q8_0 | 699 MB | Same runtime — capable | Not downloaded yet — fits current disk; next bench candidate (emotion/paralinguistic tags upstream) |
| 22 | NeuTTS-2E GGUF (orig precision) | 3016 MB | Same runtime — capable | Not downloaded (disk). Upstream CPU RTF claim 0.55 (1 thread, vendor page) |
| 23 | Gradium Phonon 40M EN Q8_0 | 95 MB | Same runtime — capable | Not downloaded yet — cheapest next probe |
| 24 | F5-TTS GGUF (audio.cpp community) | size TBD | Same runtime — capable | Not downloaded. (Python F5-TTS measured ~0.09× realtime by third parties on desktop CPU; GGUF/ggml path is the only viable one here) |
| 25 | CosyVoice3 / IndexTTS2 / Fish-Audio-S2 / VibeVoice-1.5B / VoxCPM2 GGUF | 1–6 GB class | Same runtime — capable | Not downloaded (disk). All have GGUF packages in the audio.cpp collection listed 25 Dec 2026 |
| 26 | Kokoro GGUF (audio.cpp) | ~100 MB class | Same runtime — capable | **Skipped deliberately**: same voice the user rejected via sherpa; GPU speed does not fix prosody |

## 3. Speech-LM via llama.cpp (Vulkan LM + separate codec)

| # | Model | Vulkan path | Status |
|---|---|---|---|
| 27 | Orpheus-TTS (0.4B/1.5B/3B GGUF) | LM backbone is Llama-arch GGUF → llama.cpp Vulkan works for token generation; SNAC codec decode is a separate (CPU) step. Upstream llama.cpp support issue #12476 open; the Rust `rlx-orpheus` crate explicitly uses CPU parity on Vulkan/wgpu (GPU decode pending). | Capable in principle; no turnkey runtime benched. Medium effort, uncertain payoff vs Pocket/Supertonic already fast |
| 28 | CSM-1B GGUF (BricksDisplay) | Llama-3.2-1B backbone via llama.cpp + Mimi codec file | Same class as Orpheus; not benched |
| 29 | MOSS-TTS via mudler/moss-tts.cpp (own ggml port, MIT) | ggml Vulkan option exists in its CMake | Alternative runtime to audio.cpp for the same MOSS weights; audio.cpp already verified, so this adds no new capability |

## 4. Python/PyTorch-only (no usable Vulkan path on Polaris — evaluated, not benched)

| # | Model | Why excluded on this host |
|---|---|---|
| 30 | Dia 1.6B (Nari) | Torch CUDA-oriented; no ROCm for Polaris; CPU inference impractical for realtime |
| 31 | Spark-TTS 0.5B | Torch/Triton GPU numbers (RTF 0.136 on NVIDIA); CPU ~realtime at best, no Vulkan path |
| 32 | GPT-SoVITS / CosyVoice (original) / IndexTTS (original) | PyTorch GPU stacks; same Polaris wall |
| 33 | XTTS-v2 (original Coqui) | Python GPU; note audio.cpp has a community GGUF port (row in §2 family list) if ever wanted |
| 34 | Sesame CSM original / Parler-TTS / StyleTTS2 |Research Python stacks, CUDA-oriented |

## 5. liga-voice.cpp note (prebuilt Vulkan mega-binary)

`ArifiLabs/llama-voice.cpp` v0.7.3 ships a Linux Vulkan prebuilt
claiming ggml-Vulkan TTS engines (Breeze-TTS-2, OmniVoice, Qwen3-TTS,
Kokoro "22.8× RT" GPU). License is **MITNC-1.0** (non-commercial
carve-out), stars/repo maturity are low (20 stars), and its speed
claims are vendor-measured on unknown hardware. audio.cpp (same
ggml-Vulkan technology, far more mature, models verified above) is
the reliable path; llama-voice.cpp is recorded as an ecosystem data
point, not a candidate, unless audio.cpp somehow fails on a specific
model.

## 6. Conclusions

1. **Vulkan TTS on this RX 580 is real via ggml/audio.cpp** — and
   already measured: Pocket GGUF (0.34–0.50 s/sentence *including*
   load), Supertonic GGUF (~0.7 s), MOSS-Nano (~0.7–1.0 s). These
   leave sherpa-CPU TTS far behind on wall-clock per sentence.
2. **Qwen3-TTS-0.6B (Vulkan) works but is not fast** in absolute
   terms (marginal RTF ≈0.55; ~17 s per CLI invocation mostly load).
   Its value would be emotion-instruct quality — the saved wavs
   (`gguf_qwen3tts_*_vulkan.wav`) are for the user's ears; no
   quality claim is made from numbers alone. The 1.7B CustomVoice
   is the stronger instruct candidate if disk is freed.
3. **Default remains Supertonic** (user's ear #1; sherpa CPU RTF
   0.22, GGUF Vulkan even faster wall-clock). Pocket (user #2) is
   the fastest GGUF-Vulkan option measured. The shipped engine
   choice between sherpa-Supertonic and audio.cpp-GGUF-Supertonic is
   now a *runtime integration* decision (Rust sherpa adapter exists
   and works; audio.cpp would need its own FFI/server integration),
   not a quality/speed question — GGUF-Vulkan wins wall-clock,
   sherpa wins integration simplicity today.
4. Next bench candidates when disk allows (in order):
   Chatterbox-Turbo GGUF (699 MB), Gradium-Phonon EN (95 MB),
   Qwen3-TTS-1.7B-CustomVoice (2817 MB, emotion instruct),
   OmniVoice Q8 (1350 MB), Breeze-TTS-2 Q4 (3795 MB, acting cues).
   Current disk after this survey: ~5.8 GB free — only the first
   two fit without deleting something else.

## 7. Round 2 measured (25 Dec 2026, all on RX 580 via audio.cpp Vulkan batch mode)

Batch mode loads the model once per invocation set; RTF below is
audio.cpp's own per-line generation RTF (load excluded), CPU numbers
in `benchmark-results/raw/batch_<tag>.json`. User rule applied:
**sherpa TTS is deprecated as the shipped path** (no Vulkan EP
upstream); shipped TTS runtime = ggml/audio.cpp Vulkan. Model
selection among the fast group is by the user's listening of the
1-minute demos (`benchmark-results/tts-audio/*_1min_demo.wav`,
identical script `SCRIPT_1MIN.txt`), with speed as the tiebreak
priority the user set ("fast will get always priority").

| Model (GGUF, audio.cpp) | Vulkan gen RTF | CPU gen RTF | 1-min demo wall | Notes |
|---|---:|---:|---|---|
| Supertonic-3 Q8 | **0.060** | 0.205 | 5.1 s / 72.0 s audio | User's earlier ear #1 (sherpa voice) |
| Phonon 40M EN Q8 | 0.066 | 0.203 | 4.9 s / 70.2 s | 95 MB tiny; **CC BY-NC 4.0** (40m) — personal use ok, commercial ship blocked; 31M Apache variant exists |
| PocketTTS EN Q8 | 0.069 | 0.262 | 4.4 s / 60.4 s | User's earlier #2 (sherpa clone); GGUF voice `alba` here — different voice, needs fresh listen |
| MOSS-TTS-Nano Q8 | 0.152 | 0.252 | 11.3 s / 73.0 s | 48 kHz; 100M class |
| Qwen3-TTS 1.7B CustomVoice Q8 (Ryan + instruct) | 0.569 | 2.19 | 45.7 s / 78.5 s | Emotion-instruct flagship; needs `--speaker` |
| Qwen3-TTS 0.6B Base Q8 (clone) | ~2.7 wall/audio incl. load (batch demo 185 s / 68.6 s) | — | — | Per-line metrics not parsed for this run; clearly slower than 1.7B Vulkan path observed |
| Breeze-TTS-2 Q4_0 | 1.02 | 3.03 | 70.8 s / 69.3 s | Acting cues upstream; licence of GGUF weights to verify |
| Chatterbox-Turbo Q8 | 1.17 (most lines ~0.9) | 2.93 | 63.1 s / 62.8 s | |
| OmniVoice Q8 (audio.cpp) | 1.16 | 6.91 | 73.9 s / 63.6 s | |

llama-voice.cpp (built from source, Vulkan, MITNC code licence)
measured separately: Kokoro-82M GGML-Vulkan wall 0.76 s incl. load
for a 2.11 s sentence (voice rejected by user regardless of speed);
its Qwen3-TTS 1.7B demo wall 53.5 s / 87.3 s audio (0.61 incl.
per-sentence loads); its OmniVoice engine-internal RTF 0.50 for the
probe sentence. Its Breeze-TTS-2 engine was not separately benched
(the audio.cpp Breeze numbers above stand; llama-voice Breeze pack
is Breeze-NC licensed). Conclusion: llama-voice's runtimes are real
and fast, but audio.cpp covers the same models with a cleaner
license/maintenance profile — **audio.cpp GGUF Vulkan is the
shipped TTS runtime path**; sherpa adapters remain in-tree as
fallbacks only.

Speed ranking (Vulkan, generation RTF): Supertonic ≈ Phonon ≈
Pocket (0.06–0.07) ≫ MOSS-Nano (0.15) ≫ Qwen3-1.7B (0.57) ≫
Breeze/Chatterbox/OmniVoice (~1.0–1.2). The final default among
the top group is the user's listening verdict on the 1-minute
demos; the Rust adapter will then be built against audio.cpp's
flat C-API (`include/moss_tts_capi.h`-style dlopen/FFI pattern
applies to audiocpp's C ABI) for the chosen model.

## 8. User listening scores + profile registry (25 Dec 2026, round 3)

Scores from the 1-minute demos (user, /10): Breeze 9, Qwen3-TTS
(1.7B demo) 9, OmniVoice 8.5, MOSS-Nano 8.5, Chatterbox 8 —
"almost all are similar". Earlier round: Supertonic #1, Pocket #2,
Kokoro last (removed). Per the user's instruction, **all TTS models
are kept with adapters and are user-selectable in the app**
(model + voice), ordered by measured RTF. The registry lives in
core (`models::tts_profiles()`, tested): Supertonic GGUF (10 sid
voices), Phonon (default voice; CC-BY-NC warning), Pocket GGUF
(25 named voices, default `alba`), MOSS-Nano, Qwen3-TTS 1.7B
(9 named speakers, default Ryan), Breeze, OmniVoice, Chatterbox,
Qwen3-TTS 0.6B-clone, plus legacy sherpa Supertonic/Pocket profiles.
A generic `AudioCppTts`/`AudioCppMoonshineAsr` FFI adapter
(`engines-desktop/src/audiocpp_adapter.rs`, feature `audiocpp`)
serves every GGUF profile through audio.cpp's C-API; verified:
Supertonic in-process RTF 0.064 (long sentence), Moonshine decode
0.55 s for 44.85 s audio. Kokoro (adapter + all model files) and
the sherpa Moonshine ASR adapter/bundle were removed: Kokoro by
ear verdict, sherpa ASR after the bench below.

**ASR bench (sherpa vs audio.cpp GGUF, same bundled test wavs):**
sherpa Moonshine tiny int8 CPU — WER 3.9%, decode 0.08–0.35 s;
audio.cpp Moonshine Tiny Q8 Vulkan — WER 6.5%; audio.cpp Moonshine
Small Q8 Vulkan — **WER 3.9%** (ties sherpa accuracy, corrects
"Prynne" on the 8 kHz file), wall 0.31–0.52 s/file incl. load.
Decision: **audio.cpp Moonshine GGUF is the ASR path** (same ggml
Vulkan runtime as LLM/TTS); sherpa ASR bundle deleted. Raw:
`benchmark-results/raw/asr_bench.json`.
