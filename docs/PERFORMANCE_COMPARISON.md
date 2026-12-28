# Performance Comparison — Final Table

Host: Ryzen 7 3700X + RX 580 8 GiB, 23 GiB RAM (`HARDWARE_AUDIT.md`).
Methodology: llama-bench p=512/n=128/r=5 for pp/tg columns (CPU:
self-built b`4d2408e`; GPU/hybrid: prebuilt b13709 Vulkan0), except rows
marked (cli) which are llama-cli conversational measurements.
Quality: 5-turn script score /10 (`MODEL_ACCURACY_AND_QUALITY.md`).
TTFT: estimated from measured prompt+first-token behaviour for a
~30-token chat prompt (cli runs); labelled (est.) where derived rather
than directly timed.

## 1. Master table

| Model | Quant | Mode | Threads | GPU layers | Prompt tok/s | Gen tok/s | TTFT (est.) | RAM peak | VRAM delta | Quality | Disk size |
|---|---|---|---|---|---:|---:|---|---:|---:|---:|---:|
| Qwen2.5-1.5B | Q4_K_M | CPU | 4 | 0 | 143.9 | 27.7 | ~0.4 s | —¹ | 0 | 5/10 | 1,117,320,736 |
| Qwen2.5-1.5B | Q4_K_M | GPU | 4 | 99 | 861.2 | 95.3 | ~0.2 s | 1202 MB² | +1958 MB² | 5/10 | 1,117,320,736 |
| Qwen3.5-2B | Q4_K_M | CPU | 4 | 0 | 129.6 | 20.6 | ~0.5 s | 4960 MB² | 0 | 5/10 | 1,280,835,840 |
| Qwen3.5-2B | Q4_K_M | GPU | 4 | 99 | 826.9 | 80.1 | ~0.3 s | 1397 MB² | +4609 MB² | 5/10 | 1,280,835,840 |
| Gemma 4 E2B-it | Q4_K_M | CPU | 4 | 0 | 288.4 | 13.6 | ~0.8 s | —¹ | 0 | **10/10** | 3,106,738,272 |
| Gemma 4 E2B-it | Q4_K_M | GPU | 4 | 99 | 1708.1 | 62.2 | ~0.3 s | —¹ | —¹ | **10/10** | 3,106,738,272 |
| Llama 3.2 3B | Q4_K_M | CPU | 4 | 0 | 69.4 | 12.8 | ~1.0 s | —¹ | 0 | 8/10 | 2,019,377,696 |
| Llama 3.2 3B | Q4_K_M | GPU | 4 | 99 | 411.1 | 54.4 | ~0.4 s | —¹ | —¹ | 8/10 | 2,019,377,696 |
| Qwen3.5-4B | Q4_K_M | CPU | 4 | 0 | 52.3 | 9.9 | ~1.5 s | —¹ | 0 | 9/10 | 2,740,937,888 |
| Qwen3.5-4B | Q4_K_M | GPU | 4 | 99 | 319.1 | 37.7 | ~0.6 s | —¹ | —¹ | 9/10 | 2,740,937,888 |
| Gemma 4 E4B-it | Q4_K_M | CPU | 4 | 0 | 77.6 | 7.9 | ~1.8 s | —¹ | 0 | n/t³ | 4,977,171,584 |
| Gemma 4 E4B-it | Q4_K_M | GPU | 4 | 99 | 467.9 | 36.4 | ~0.7 s | —¹ | —¹ | n/t³ | 4,977,171,584 |
| Qwen3.5-2B | Q3_K_M | CPU | 4 | 0 | 119.8 | 18.4 | — | —¹ | 0 | n/t | 1,107,149,056 |
| Qwen3.5-2B | Q3_K_M | GPU | 4 | 99 | 778.3 | 75.1 | — | —¹ | —¹ | n/t | 1,107,149,056 |
| Qwen3.5-2B | Q5_K_M | CPU | 4 | 0 | 122.4 | 18.2 | — | —¹ | 0 | n/t | 1,435,238,656 |
| Qwen3.5-2B | Q5_K_M | GPU | 4 | 99 | 818.9 | 75.1 | — | —¹ | —¹ | n/t | 1,435,238,656 |
| Qwen3.5-2B | Q8_0 | CPU | 4 | 0 | 91.9 | 10.3 | — | —¹ | 0 | n/t | 2,012,012,800 |
| Qwen3.5-2B | Q8_0 | GPU | 4 | 99 | 821.9 | 58.1 | — | —¹ | —¹ | n/t | 2,012,012,800 |
| Qwen3.5-2B | Q4_K_M | Hybrid (ngl 10/24) | 4 | 10/24 | 703/811 | 37.8/75.0 | — | —¹ | —¹ | 5/10 | 1,280,835,840 |
| Qwen3.5-4B | Q4_K_M | Hybrid (ngl 20/32) | 4 | 20/32 | 291/316 | 19.7/35.2 | — | —¹ | —¹ | 9/10 | 2,740,937,888 |

¹ Not sampled for every row (sampler runs were taken for the finalist
configurations; bench-only rows rely on the finalist deltas as the
planning figures and say so). ² llama-cli sampler runs
(`benchmark-results/raw/e8_ram_*.json`). ³ n/t = quality not tested
for that row (single-prompt coherence only).

Hybrid rows are included to quantify the VRAM-sharing trade
(`HYBRID_CPU_GPU_BENCHMARKS.md`), not as recommended defaults.

## 2. Category winners

**A. Fastest configuration** — Qwen2.5-1.5B GPU (95.3 tok/s bench;
~86 tok/s conversational). Wins on speed alone; fails coaching
explanations (T4 0/2). Speed winner ≠ project winner.

**B. Best conversational quality** — Gemma 4 E2B-it (10/10 on the
script, incl. the only fully correct pronunciation coaching), at
62.2 tok/s GPU / 13.6 tok/s CPU.

**C. Best quality per GB** — With a quality floor of ≥8/10 (below
which coaching explanations become unreliable), Gemma-E2B
(10/10 ÷ 3.11 GB) and Qwen3.5-4B (9/10 ÷ 2.74 GB) are effectively tied;
Gemma-E2B wins the tie on T4 correctness margin and higher generation
speed, Qwen3.5-4B wins on footprint. Without a quality floor the
metric would spuriously crown Qwen2.5-1.5B (5/10 ÷ 1.12 GB) — that
reading is rejected in `FINAL_MODEL_AND_RUNTIME_DECISION.md`.

**D. Best low-memory configuration** — Qwen2.5-1.5B GPU: smallest
measured VRAM delta (+1958 MB) and RAM peak (1202 MB), smallest file.
Among quality-passing models: Gemma-E2B on CPU (no VRAM) at 13.6 tok/s.

**E. Best CPU-only configuration** — Fastest: Qwen2.5-1.5B t=4
(27.7 tok/s). Recommended (quality-adjusted): **Gemma-E2B t=4**
(13.6 tok/s, 10/10 quality) — the Vulkan-failure fallback (see I).

**F. Best GPU-only configuration** — tie-break by purpose: fastest
Qwen2.5-1.5B (95.3); project choice Gemma-E2B (62.2 tok/s, 10/10).
Both fit fully in 8 GiB at bench contexts (`GPU_ONLY_BENCHMARKS.md`).

**G. Best CPU+GPU hybrid configuration** — Full offload dominates for
every fitting model (monotonic curves, no transfer valley). Hybrid
is the winner only under a VRAM-sharing constraint: e.g. Qwen3.5-4B
at ngl=20 retains 19.7 tok/s while freeing ~1 GB-class VRAM vs full
offload — quantified trade, not a default.

**H. Best overall for this project** — **Gemma 4 E2B-it Q4_K_M, GPU
ngl99, reasoning pinned off, CPU fallback t=4**, with Qwen2.5-1.5B as
the minimal/fallback profile. Full reasoning:
`FINAL_MODEL_AND_RUNTIME_DECISION.md`.

**I. Best fallback if Vulkan fails** — Self-built CPU binary, Gemma-E2B
at `-t 4` (13.6 tok/s bench; ~1.5 s to first sentence conversationally),
Qwen2.5-1.5B at `-t 4` (27.7 tok/s) when even that is too slow for the
device. Note the self-built CPU binary measured +18% generation vs the
prebuilt on this Zen 2 host (`LLAMA_CPP_OPTIMIZATION_REPORT.md` §12).

**J. Best small model for future Android deployment** — Qwen2.5-1.5B
Q4_K_M (1.12 GB file) is the only candidate in the practical
phone-footprint class tested; Gemma-E2B (3.11 GB) and everything ≥3B
are disqualified on size alone for that future profile. Android remains
deferred (ADR-013); this row exists so the future profile starts from
measurement, not preference.

## 3. Cross-cutting conclusions

1. The RX 580 is transformative on this host: 3.4–4.6× generation over
   CPU for every candidate, with the card's FP32 Vulkan path fully
   utilized and no stability incidents at tested sizes.
2. TTS (Kokoro CPU, ~1.26× realtime) — not the LLM — is the latency
   bottleneck of the GPU profile (see earlier spike notes).
3. Reasoning-off pinning (Gemma/Qwen3.5 families) matters more to
   perceived latency than any token-rate difference among the top
   three models.
4. Q4_K_M is the measured sweet spot quant on this hardware
   (`QUANTIZATION_COMPARISON.md` mixture: Q3 slower, Q8 much slower).
