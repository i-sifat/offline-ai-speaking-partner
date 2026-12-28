# TTS Benchmark (Kokoro vs Pocket vs Supertonic)

Question from the user: for spoken replies we need pure native
American voice, natural rhythm/intonation, peak-level emotion, voice
depth, and fast output like a real human. Does a best model already
exist (online benches), and can the RX 580 GPU run TTS after the LLM
turn finishes?

## 1. Pipeline clarification (where the LLM sits)

```
mic audio ──► VAD (Silero) ──► ASR (Moonshine) ──► TEXT ──► LLM (text in/out)
                                                              │
                                   Pronunciada (parallel) ◄───┤ audio+transcript
                                                              ▼
speaker ◄── TTS (per sentence) ◄── core sentence splitter ◄──┘ LLM text
```

The LLM never receives audio. "Um", mispronunciations, and hesitation
reach it only as whatever text ASR produced. Pronunciation scoring is
a parallel acoustic branch (Pronunciada, Phase 4), not an LLM input.
Barge-in (user starts speaking → TTS stops) is detected by VAD in the
platform layer and handled by the core's interrupt predicate — the
LLM is not involved. (See `SYSTEM_ARCHITECTURE.md` §4.)

## 2. Method

Spike via sherpa-onnx's official Python binding (same C++ engine and
model files the Rust adapter uses; shipped app remains Python-free).
Host: Ryzen 7 3700X, CPU, 4 threads. Identical 6 sentences for every
model (neutral / happy / sad / emphasis / question / long), measuring
synthesis wall time and audio duration (RTF = synth/audio; <1.0 means
faster than realtime). The short per-sentence wavs from this first
pass were deleted at the user's request and superseded by the long
demo files in §5b. Raw JSON: `benchmark-results/raw/tts_bench.json`.
Script: `spikes/sherpa/tts_bench.py`.

## 3. Results

| Model | Load | Neutral RTF | Happy | Sad | Emphasis | Question | Long | Mean RTF |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| Kokoro int8 multi-lang (sid 0) | 2.06 s | 1.37 | 1.29 | 1.22 | 1.30 | 1.28 | 1.27 | **~1.29** |
| Pocket TTS int8 (clone of bundled `bria.wav`) | 0.62 s | 0.57 | 0.55 | 0.51 | 0.54 | 0.52 | 0.50 | **~0.53** |
| Supertonic 3 int8 (sid 6, en) | 0.58 s | 0.24 | 0.21 | 0.25 | 0.20 | 0.22 | 0.20 | **~0.22** |

Sentence synthesis times (first-audio upper bound in this
non-streaming spike): Supertonic 0.61–1.17 s, Pocket 1.0–2.2 s,
Kokoro 3.1–6.8 s per test sentence. In the shipped pipeline the
callback/streaming API starts playback before a full sentence is
synthesized, so perceived first-audio latency will be lower than
these full-sentence times — most significantly for Pocket, whose
architecture is frame-streaming by design (upstream claim ~200 ms to
first chunk on a modern laptop **[D, Kyutai]**; not measured here
because the Python spike used whole-sentence generation).

Model sizes on disk (extracted bundles, spike downloads):
Kokoro multi-lang ~183 MB, Pocket int8 ~194 MB, Supertonic-3 int8
~139 MB. All three run fully offline via sherpa-onnx with no Python
in the shipped path (Rust configs exist in the sherpa-onnx crate:
`OfflineTtsKokoroModelConfig`, `OfflineTtsPocketModelConfig`,
`OfflineTtsSupertonicModelConfig`).

## 4. GPU question — measured answer: sherpa TTS has no Vulkan EP here

The user hypothesis (LLM turn ends → GPU is free → run TTS on GPU)
was tested directly: sherpa-onnx config validation accepts
`provider="vulkan"`, but at runtime the library logs
`Unsupported string: vulkan. Fallback to cpu` (`provider.cc`), and a
timed A/B (Kokoro, provider cpu vs vulkan) produced identical sample
counts and times (3.25 s vs 3.29 s) — i.e. **silent CPU fallback**.
CUDA-family providers are likewise unavailable for AMD Polaris.
Conclusion for the *sherpa* route: on this sherpa-onnx build there is
**no GPU TTS path for the RX 580** (upstream `provider.cc` on master
has no Vulkan provider at all — verified by reading the source).
**Update (same day):** GPU TTS *is* possible through the ggml route —
audio.cpp's Vulkan backend ran Supertonic/Pocket/MOSS-Nano/Qwen3-TTS
GGUFs on this RX 580, dramatically faster per sentence. Full
candidate survey (30+ models) in `TTS_CANDIDATE_SURVEY.md`. The
sherpa-CPU architecture below remains valid, for two reasons:

1. Supertonic/Pocket on CPU already synthesize at 2–5× realtime;
   the LLM (GPU) and TTS (CPU) can also *overlap* — TTS synthesizes
   sentence 1 on CPU while the LLM generates sentence 2 on GPU.
2. A future GPU-TTS attempt would need ONNX Runtime's Vulkan EP
   directly (outside sherpa's prebuilt builds) with uncertain model
   coverage — recorded as a research option, not a plan.

Bigger expressive models (Dia 1.6B, F5-TTS, Chatterbox, CosyVoice)
were **not** benched: they require PyTorch-class runtimes (no ROCm
for Polaris; CPU inference at 0.3B–1.6B scale is far slower than the
sherpa candidates above) and would violate the no-Python shipped
constraint that the user otherwise wants kept. If the user later
prioritizes maximum expressiveness over the no-Python rule, the
honest statement is: Python + a 0.3B-class model (F5-TTS) on CPU is
the only plausible member of that family for this host, and it would
still be slower than Supertonic here. Recorded as evaluated-by-
inspection, not measured.

## 4b. Expressiveness & intelligibility (quantitative, measured)

Beyond speed, each generated wav was analysed (`spikes/sherpa/tts_expressiveness.py`,
raw: `benchmark-results/raw/tts_expressiveness.json`): median F0,
F0 range, RMS level and final-rise per sentence type, plus Moonshine
ASR round-trip WER vs the intended text (intelligibility proxy).
Single sample per cell; F0 tracker is a simple autocorrelation
implementation, so treat extreme range values cautiously.

| Model | F0 neutral→happy→sad | RMS sad vs emphasis | Question final-rise | Round-trip WER highlights |
|---|---|---|---|---|
| Kokoro (sid 0) | 151→146→147 Hz — **flat, no differentiation** | −23.2 vs −23.1 dB — identical | **−34 Hz (falls — wrong for a question)** | Worst: neutral 0.286 ("shot-speaking"), happy 0.182 |
| Pocket (clone) | 184→216→191 Hz — happy clearly higher | −18.7 vs −20.9 dB | **+42 Hz (rises — correct)** | Best: mostly 0.00–0.09 |
| Supertonic (sid 6) | 93→101→82 Hz — correct ordering (happy > neutral > sad) | −26.5 (sad, quietest) vs −24.4 (emphasis, loudest) — correct ordering | +27 Hz (rises) | 0.00 except question ("Dhaka"→"docket", an ASR proper-noun error seen in all models) |

Reading: **Kokoro's delivery barely changes with the emotion written
in the text** (pitch/energy nearly constant, questions fall instead
of rise), consistent with it having no emotion control. Pocket and
Supertonic both differentiate (pitch up for happy/emphasis, down and
quieter for sad; rising question intonation), Pocket with the
strongest question rise and Supertonic with the cleanest
energy ordering. These are delivery *proxies* — whether a human
hearer perceives "happy" vs merely "higher" remains the user's
listening verdict (§5), but the proxies already separate the field
and contradict any claim that Kokoro-class read-speech TTS is
expressive.

## 4c. GPU TTS investigation (source-level, 25 Dec 2026)

- sherpa-onnx `provider.cc` on **master** (read directly) supports
  string providers: cpu, cuda, coreml, xnnpack, nnapi, trt, directml,
  spacemit, openvino — **there is no Vulkan provider upstream at
  all**, in any prebuilt or master build. Hence "Unsupported string:
  vulkan. Fallback to cpu" is structural, not a packaging omission.
- Making sherpa TTS run on the RX 580 would require: (1) patching
  sherpa-onnx to add a Vulkan provider (enum + session-options EP
  registration), (2) building ONNX Runtime from source with its
  Vulkan execution provider (needs Vulkan SDK + shaderc/glslang;
  ORT's Vulkan EP has incomplete op coverage, so graph partitioning
  with CPU fallback per-node is likely), and (3) building sherpa-onnx
  against that ORT. Estimated disk for ORT+sherpa builds: well over
  the ~13 GB free here (measured constraint), plus hours of build
  time and real risk that Kokoro/Pocket/Supertonic graphs hit
  unsupported Vulkan ops.
- Benefit ceiling if it worked: Supertonic already synthesizes at
  0.22 RTF on CPU and Pocket at 0.53; GPU offload would save at most
  a few hundred ms per sentence — less than the LLM-side gain
  already captured by running the LLM on the Vulkan GPU while TTS
  runs on CPU in parallel. **Decision: GPU TTS via sherpa is
  documented-but-deferred** (revisit only with ≥20 GB free disk and
  a dedicated build session); CPU TTS + GPU LLM is the shipped
  architecture. (GPU *LLM* via llama.cpp Vulkan is built and
  measured — see `IMPLEMENTATION_STATUS.md` Phase 2.2.)

## 5. Quality — not yet scored by ear (user listening required)

Speed/size are measured above; **naturalness, American-accent purity,
rhythm/intonation, emotional believability, and voice depth are
properties of the wavs, not of these numbers.** No MOS-style score is
claimed in this document. The listening evidence is the long demo in
§5b: the user scoring it 1–5 on (a) native-American naturalness,
(b) emotion match (happy/sad/emphasis/question/story),
(c) voice depth/pleasantness over minutes of speech, is the
testbench's human step — exactly as online TTS benches (e.g. TTS
Arena-style preference voting) rely on listeners, but localized to
this project's accent goal and this learner's ear. Until that
listening pass, **Kokoro remains the documented default by prior
spike, with Supertonic as the speed leader and Pocket as the
voice-cloning option** (clone a chosen native-American reference
voice — rights/licence for any cloned voice must be cleared before
shipping such a profile).

## 5b. Long demo (current listening files)

One continuous 2–3 minute demo per model from an identical
387-word script (`benchmark-results/tts-audio/SCRIPT.txt`:
greetings/questions, happy news, sad empathy, emphasis, a short
story, daily-life/dreams, pronunciation practice, encouragement,
a joke, and closing — sentence-synthesized and concatenated with
0.25 s / 0.6 s pauses). The earlier 18 short clips were deleted at
the user's request. Generator: `spikes/sherpa/tts_long_demo.py`;
raw timings: `benchmark-results/raw/tts_long_demo.json`.

| File | Duration | Sample rate | Synthesis wall | RTF |
|---|---:|---:|---:|---:|
| `kokoro_long_demo.wav` | 143.4 s (2:23) | 24000 Hz | 161.8 s | 1.128 |
| `pocket_long_demo.wav` | 129.3 s (2:09) | 24000 Hz | 63.0 s | 0.488 |
| `supertonic_long_demo.wav` | 163.6 s (2:44) | 44100 Hz | 35.2 s | 0.215 |

All three wavs verified non-silent (RMS 0.05–0.10, peaks 0.61–0.87).
Note the long-demo RTF for Kokoro (1.128) is slightly better than the
short-sentence bench (~1.29) because per-call overhead amortizes.

## 5c. User listening verdict & ZipVoice (25 Dec 2026)

The user listened to the long demos and ranked them:
**1. Supertonic (top), 2. Pocket, 3. Kokoro (last — "I don't like it")**.
Actions taken on that verdict:

- Kokoro bundle + demo wav **deleted** from this host (its Rust
  adapter class remains in `engines-desktop` as an unused alternative;
  the model itself is no longer present or bundled).
- **Supertonic is now the TTS default** in core config
  (`tts_voice = "supertonic-6"`) and in both model manifests
  (bundle `sherpa-onnx-supertonic-3-tts-int8-2026-05-11`,
  145,316,356 bytes extracted). Pocket remains the second option
  (voice-cloning profiles).
- Rust adapters for both were implemented and verified against the
  Python spike (`cargo run --example tts_adapters_spike`):
  Supertonic load 0.59 s, RTF 0.23–0.36; Pocket load 0.55 s,
  RTF 0.56–0.73 on this host.

**ZipVoice** (sherpa-onnx distill int8 zh-en-emilia + vocos 24 kHz,
146 MB bundle) was also benched as the remaining sherpa-native
candidate (clone of its bundled Chinese `news-female` reference):
load 1.8 s, RTF **0.69–1.10** across the six emotion sentences —
slower than Pocket and Supertonic on CPU, and its bundled reference
voices are Chinese speakers, so its English output inherits a
non-American clone timbre. Wavs kept for listening at
`benchmark-results/tts-audio/zipvoice_<label>.wav`; not selected
unless the user prefers its voice after listening. Raw:
`benchmark-results/raw/zipvoice_bench.json`.

**ElevenLabs/ChatGPT-class free models — investigated, not adopted:**
the expressive leaders (Dia 1.6B, F5-TTS, Chatterbox, CosyVoice,
Qwen3-TTS 0.6B/1.7B) all need PyTorch-class runtimes. On this host
that means CPU-only inference (ROCm does not support Polaris; no
Vulkan path in their runtimes), with published/measured CPU RTFs
far worse than Supertonic's 0.22 (e.g. independent measurements put
F5-TTS at ~0.09× realtime on desktop CPU; Chatterbox Turbo ~1.4×
with much higher latency-to-first-audio), plus multi-GB torch
downloads against a ~8 GB free disk, and mixed weight licences
(e.g. F5-TTS weights CC-BY-NC per third-party registries — must be
verified before any shipped use). Qwen3-TTS-0.6B-CustomVoice is the
only member of that family with credible CPU figures (third-party
RTF ~0.5–0.7 on an M1), but it has no sherpa-onnx support and its
official runtime is vLLM/GPU-oriented. **Conclusion:** for a fast,
natural, offline, Python-free shipped app on this hardware,
Supertonic (default) and Pocket (second) are the right choices;
ElevenLabs-class expressiveness is not currently available in this
constraint envelope, and pretending otherwise would be dishonest.
If the user later relaxes the no-Python rule and frees disk, the
first candidate to actually bench is Qwen3-TTS-0.6B on CPU.

## 6. Recommendation (updated after the listening pass, §5c)

- The listening pass is done: **Supertonic is the default voice
  family** (user ranked it top; Kokoro removed). **Runtime update:**
  per the user's Vulkan-priority rule, the shipped TTS path moves
  from sherpa-onnx (CPU-only, no Vulkan EP upstream) to
  **audio.cpp GGUF on Vulkan** — Supertonic-3 GGUF measured at
  generation RTF 0.060 there vs 0.22 sherpa-CPU. Full round-2
  candidate results (Phonon 0.066, Pocket 0.069, MOSS-Nano 0.152,
  Qwen3-TTS-1.7B 0.569, Breeze/Chatterbox/OmniVoice ~1.0–1.2) are in
  `TTS_CANDIDATE_SURVEY.md` §7, with 1-minute listening demos in
  `benchmark-results/tts-audio/*_1min_demo.wav`. Final model lock
  awaits the user's ranking of those demos. This also aligns with the
  quantitative expressiveness results (§4b), which had already
  disqualified Kokoro's *prosody*: flat pitch/energy across emotions
  and falling question intonation. If the user's listening scores
  confirm the proxies, the default
  should move to Pocket or Supertonic on expressiveness grounds
  alone, before speed even enters the argument.
- If Supertonic's emotion/naturalness scores within ~0.5 point of
  Kokoro's in the user's rating, switch the default to Supertonic:
  its 0.22 RTF removes TTS as the pipeline bottleneck entirely.
- Pocket becomes the choice if a specific cloned American voice is
  wanted and its quality scores highest; its 0.53 RTF still fully
  solves the latency problem. Pocket also showed the strongest
  question-intonation rise (+42 Hz) and near-zero round-trip WER.
- Whichever wins, the Rust adapter work is identical in shape
  (new `OfflineTts*ModelConfig` in `engines-desktop`), so the
  listening decision does not block Phase 2 audio/GUI work.
