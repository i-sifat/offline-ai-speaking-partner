# Resource Budget

**Honesty rule:** columns distinguish **[D]** documented file sizes, **[MU]** upstream-measured on named hardware, and **[E]** estimates derived here. No number below marked [E] may be quoted as a benchmark. Estimates are replaced by on-device measurements at Spike gates S1–S3 and Phase 6 benchmarks.

Target hardware assumptions **[A]**: Android — arm64, 8 GB RAM, Snapdragon 778G/Dimensity 700-class SoC, Android 12+; Desktop — 4-core x86-64 (or Apple Silicon), 8 GB RAM, integrated GPU, no discrete GPU required.

## 0. Measured on the development host (25 Dec 2026, desktop spikes)

Host: AMD Ryzen 7 3700X (8 cores / 16 threads), 23 GB RAM, Linux x86-64.
These are **[M]** measurements from Phase 0 desktop spikes (scripts and
models under `spikes/`, gitignored); they replace estimates **for this
host only** and say nothing about other machines.

| Component | Measured | Notes |
|---|---|---|
| Moonshine tiny int8 ASR (sherpa-onnx, 4 threads) | Load 0.61 s; decode 0.124 s for 6.62 s audio (~53× realtime); 0.328 s for 16.71 s audio | WER 3.9% overall on the model's bundled clear-speech test wavs — **not** accented-speech evidence |
| Kokoro int8 multi-lang TTS (sherpa-onnx, 4 threads) | Load 2.03 s; 5.60 s to synthesize 4.43 s of audio (**1.26× realtime — slower than realtime**); "Hello." 1.37 s for 0.86 s audio | At 8 threads: 1.16–1.47× realtime. First-sentence latency ~1.3 s is usable turn-wise, but gapless streaming needs a faster TTS path (see `IMPLEMENTATION_STATUS.md`) |
| llama.cpp (commit `4d2408e`, CPU, 8 threads) + Qwen2.5-1.5B Q4_K_M GGUF (1,117,320,736 bytes on disk) | Prompt 199–200 tok/s; generation 33.6–34.3 tok/s (two runs) | File hash prefix `6a1a2eb6…` (full recorded in spike notes) |
| Pronunciada (Python binding, desktop) | Internal pipeline 289 ms for a 4.4 s utterance; warm second call 0.07 s; correct transcript prob≈1.000 vs deliberately wrong word prob 0.001 | Clean TTS audio only — accent/human accuracy still requires the user corpus (A11) |

### LLM bake-off measured on this host (25 Dec 2026, all Q4_K_M, 8 threads, `-n 96`, temp 0.7, same prompt)

| Model (GGUF source) | File bytes | Prompt tok/s | Generation tok/s | Default thinking? | Licence |
|---|---|---|---|---|---|
| Qwen2.5-1.5B-Instruct (Qwen official) | 1,117,320,736 | 199–200 | **33.6–34.3** | No | Apache-2.0 |
| Qwen3.5-2B (unsloth) | 1,280,835,840 | 130–136 | **22.7** | Yes — eats a 96-token budget; needs reasoning-off | Apache-2.0 |
| Gemma 4 E2B-it (unsloth) | 3,106,738,272 | 195–247 | 19.3–20.0 | Yes — same note | Apache-2.0 (HF card) |
| Llama 3.2 3B-Instruct (bartowski) | 2,019,377,696 | 95.8 | 11.2 | No | Llama 3.2 Community (not Apache) |
| Qwen3.5-4B (unsloth) | 2,740,937,888 | ~54 | 9.1–9.2 | Yes — same note | Apache-2.0 |
| Gemma 4 E4B-it (unsloth) | 4,977,171,584 | 69–79 | 8.8–9.0 | Yes — same note | Apache-2.0 (HF card) |

SHA-256 prefixes (first 16 hex): Qwen3.5-2B `aaf42c8b7c3cab2b`, Gemma4-E2B
`740185b21d22ceb8`, Gemma4-E4B `85a896a047553e84`, Llama-3.2-3B
`6c1a2b4116103267`, Qwen3.5-4B `00fe7986ff5f6b46`, Qwen2.5-1.5B
`6a1a2eb6d15622bf`. All answered the single test prompt coherently with
reasoning off where applicable; **one prompt is not a quality ranking** —
the multi-turn quality test in Phase 2 decides the final default.
Implication for bundles: the earlier "~1.9 GB 3B desktop default"
estimate is superseded by the Qwen3.5-2B candidate at 1.28 GB.

> **Superseded by the full benchmark mission (25 Dec 2026):** the table
> above is the early llama-cli CPU bake-off. The complete measured
> picture (CPU thread sweep, RX 580 Vulkan GPU/hybrid modes,
> quantization, RAM/VRAM peaks, multi-turn quality) is in
> `PERFORMANCE_COMPARISON.md`, and the resulting decision (Gemma 4 E2B-it
> Q4_K_M primary, reasoning pinned off) is in
> `FINAL_MODEL_AND_RUNTIME_DECISION.md`. Headline GPU numbers
> (llama-bench, ngl 99): Qwen2.5-1.5B 95.3 tok/s, Qwen3.5-2B 80.1,
> Gemma-E2B 62.2, Llama-3.2-3B 54.4, Qwen3.5-4B 37.7, Gemma-E4B 36.4
> generation tok/s — 3.4–4.6× CPU on this host.

## 1. Model file sizes (installed footprint drivers)

| Model | File size | Source |
|---|---|---|
| Qwen2.5-1.5B-Instruct GGUF Q4_K_M | 1065.6 MB | [D] GGUF compression table listing the file |
| Qwen2.5-0.5B-class GGUF (min profile alt.) | ~468 MiB (Q4-class listing) | [D] independent phone benchmark table |
| 3B-class GGUF Q4_K_M (desktop default) | ~1.9 GB | [E] parameter arithmetic; verify exact file |
| Kokoro-82M ONNX int8 | 92.4 MB quantized / 86 MB q8f16; ~93 MB as shipped by Engclaw | [D] onnx-community model card; Engclaw docs |
| Kokoro-82M ONNX fp32 / fp16 | 326 MB / 163 MB | [D] same card |
| Moonshine tiny int8 (sherpa bundle) | 29,858,559 B (single quantized bundle listing) … ~119 MB (full 5-file bundle write-up) | [D] downstream tables — **pin exact bundle in S1** |
| Pronunciada shared model + judge | 52 MB + 3.9 MB | [D] upstream repo |
| ZIPA-small ONNX int8 (fallback path) | int8 export exists; small = 64M params | [D] upstream repo (export formats); exact MB [E] until pinned |
| whisper.cpp reference (fallback only) | tiny 75 MiB … small 466 MiB (fp) / 190 MB (small-q5_1) | [D] upstream README + downstream tables |
| sherpa-onnx native libs (arm64) | tens of MB class | [E] pin AAR in S1; measure `lib/*.so` |
| llama.cpp native lib (arm64) | single-digit–tens of MB class | [E] measure in S2 |

## 2. Android minimal profile — installation footprint [E, arithmetic on D inputs]

| Component | MB |
|---|---|
| App code + sherpa/llama/ORT native libs | 120–200 [E] |
| LLM 1.5B Q4_K_M | ~1066 [D] |
| Moonshine tiny int8 bundle | 30–119 [D range] |
| Kokoro int8 | ~93 [D] |
| Pronunciada 52 + 3.9 | ~56 [D] |
| Lexicon/UI/settings/db seed | ~20 [E] |
| **Total installed** | **≈1.39–1.58 GB** |

With the 0.5B LLM alternative the total falls to **≈0.8–0.9 GB [E]** at a real conversation-quality cost. APK download size ≈ installed size minus extraction slack; Play/App-store-style 150 MB-class limits do not apply to sideloaded/project distribution, but the size must be disclosed to users up front. Desktop default (3B) total ≈ **2.6–3.0 GB [E]**; desktop quality with imported 7–8B models is user-controlled and excluded from the bundled figure.

## 3. Peak RAM [E unless noted]

| Mode | Android minimal | Desktop default |
|---|---|---|
| Idle (no model loaded) | <150 MB app process [E] | <200 MB [E] |
| Listening (VAD+ASR resident) | +100–300 MB [E] | +150–400 MB [E] |
| Thinking (LLM resident, mmap GGUF, 4k ctx) | file 1066 MB mmap; resident PSS typically 60–90% of file + KV ~100–300 MB ⇒ **~1.2–1.6 GB** [E] | 3B: **~2.2–2.8 GB** [E] |
| Speaking (TTS resident) | +150–350 MB [E] | +200–450 MB [E] |
| Scoring transient (Pronunciada resident) | +150–400 MB [E] | +200–500 MB [E] |
| **Worst-case simultaneous** | **~2.5–3.5 GB** — must fit under the Android per-app limit on an 8 GB device with OS reservation; hence aggressive unload policy | **~3.5–5 GB** on 8 GB machines (tight but workable); 16 GB comfortable |

Anchors [D]: whisper.cpp small needs ~852 MB RAM for a 466 MiB model (upstream table) — a reminder that resident RAM ≥ file size for non-mmap engines; llama.cpp mmap behaviour is why the LLM row is bounded by file size. Engclaw's 1.26 GB fp32 phone model + "8 GB practical" guidance **[D]** is the cautionary reference for pronunciation-model residency; Pronunciada's 52 MB model is chosen partly to avoid exactly this.

## 4. Latency budgets (targets [A], to be measured)

| Stage | Android budget | Desktop budget | Basis |
|---|---|---|---|
| Wake → listening ready (models warm) | <1.5 s | <1 s | Lazy-load only missing engines; warm pool reuse |
| ASR partial (streaming) | <300 ms lag | <200 ms | Moonshine streaming design intent [D] |
| ASR final after VAD end-silence | <600 ms | <400 ms | [A] S1 measurement gate |
| LLM first token (1.5B Q4, CPU) | <1.5 s | <1 s (3B) | Community ~9–10 tok/s for 1.5B on mid ARM [D, community]; prompt-prefill dominates first token |
| LLM generation | ≥8 tok/s sustained | ≥15 tok/s | [E] from community range; S2 gate |
| TTS first audio (sentence 1) | <800 ms | <500 ms | Kokoro int8; downstream ~2× realtime on midrange CPU for fp32 build [D, downstream] — int8 Android [A] S1 |
| Pronunciation score per utterance | <500 ms, timeout-degrade | <300 ms | Pronunciada MU: 43 ms M3 Pro / 84 ms iPhone 17 PM (earlier ver.) [MU] — Android target is an [A] discount |
| **Perceived turn latency (end of speech → first reply audio)** | **<2.5 s typical** | **<2 s typical** | [A] — acceptance-tested in Phase 6 |

GPU/NPU acceleration (Adreno OpenCL / Hexagon via llama.cpp Snapdragon backends [D]) may improve LLM/TTS rows on supporting SoCs; CPU fallback is the guaranteed path and the budget basis.

## 5. CPU / battery / thermals

- Sustained 30-min conversation on target-class Android: expect thermal throttling of LLM generation after several minutes of continuous inference [E]. Mitigations: cap llama.cpp threads at physical-performance-core count, pause generation between turns (no speculative prefill), thermal-state backoff (reduce threads → shorten context), screen-off audio-only mode during long replies.
- Battery: no credible documented %/hour figure exists for this exact stack; Phase 6 must measure mAh over a scripted 30-min session and publish with the device named. Until then, battery cost is **[A] unmeasured — do not quote**.
- Desktop: CPU-only default keeps integrated-GPU laptops viable; fan noise under continuous generation is expected and acceptable for a practice tool (disclosed, not hidden).

## 6. Minimum hardware (practical floor)

| | Minimum (degraded profile) | Recommended (default profile) |
|---|---|---|
| Android | arm64, 6 GB RAM, SD778G-class, 3 GB free storage (0.5B profile), Android 11+ | arm64, **8 GB RAM**, SD778G/Dimensity 700+, 4 GB free, Android 12+ |
| Desktop | x86-64 4-core, 8 GB RAM, 4 GB disk (1.5B profile) | 4+ cores / Apple Silicon, 16 GB RAM comfortable, 6 GB disk |

Below these floors the app still installs but models unload aggressively and latency gates (Section 4) are not promised.
