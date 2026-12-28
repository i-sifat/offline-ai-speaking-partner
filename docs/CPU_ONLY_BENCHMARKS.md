# CPU-Only Benchmarks (Mode A)

Host: Ryzen 7 3700X (8c/16t, AVX2, no AVX-512/VNNI), 23 GiB RAM, Linux 6.12.
Binary: self-built llama.cpp commit `4d2408e`, Release, `GGML_NATIVE=ON`
(AVX2/FMA/F16C/BMI2 detected in `system_info`). Tool: `llama-bench`
(`-p 512 -n 128 -r 5` unless stated; prompt/generation reported
separately — never blended). Raw JSON: `benchmark-results/raw/e1_*.json`,
`e2_cpu_*.json`.

## 1. Thread sweep — Qwen3.5-2B Q4_K_M (E1)

| Threads | Prompt tok/s | Generation tok/s | Note |
|---:|---:|---:|---|
| 1 | 35.0 | 11.4 | |
| 2 | 68.1 | 17.2 | |
| **4** | 129.6 | **20.6** | **Generation peak** |
| 6 | 174.8 | 19.1 | |
| 8 | 212.7 | 17.5 | Prompt peak zone |
| 10 | 213.4 | 18.1 | Within noise of 8 |
| 12 | 214.2 | 17.5 | |
| 16 | 209.2 | **12.8** | SMT threads actively hurt generation (−38% vs t=4) |

Reading: prompt processing (compute-bound, batched) scales to ~8 threads;
generation (memory-bandwidth-bound, one token at a time) saturates at
4 threads on this 8-core Zen 2 with dual-channel DDR4. Using all 16 SMT
threads is counterproductive. **CPU default for this project: `-t 4` for
generation latency; `-t 8` only helps long-prompt prefill.** A two-phase
thread setting (batch threads > generation threads) is supported by
llama.cpp (`-tb`/`-tbd` family) and is a Phase 2 configuration candidate —
not benchmarked as a pair here (recorded as unresolved, see
`LLAMA_CPP_OPTIMIZATION_REPORT.md`).

Methodology cross-check (llama-cli, short conversational prompt):
Qwen3.5-2B at t=4 measured 16.7 gen tok/s vs llama-bench's 20.6 at the
same thread count. The tools differ (bench: 512-token synthetic prompt,
128 generated; cli: ~30-token chat prompt, 96 generated, template
overhead). Both are reported in this investigation under their own
methodology labels; neither number is substituted for the other.

## 2. All candidate models on CPU (E2, t=4 and t=8, r=5)

| Model (Q4_K_M) | File bytes | t=4 pp / tg | t=8 pp / tg |
|---|---:|---:|---:|
| Qwen2.5-1.5B-Instruct | 1,117,320,736 | 143.9 / **27.7** | 248.1 / 25.2 |
| Qwen3.5-2B | 1,280,835,840 | 129.6 / 20.6 | 212.7 / 17.5 |
| Gemma 4 E2B-it | 3,106,738,272 | 288.4 / 13.6 | 421.2 / 13.7 |
| Llama 3.2 3B-Instruct | 2,019,377,696 | 69.4 / 12.8 | 124.7 / 12.3 |
| Qwen3.5-4B | 2,740,937,888 | 52.3 / 9.9 | 89.6 / 9.0 |
| Gemma 4 E4B-it | 4,977,171,584 | 77.6 / 7.9 | 139.9 / 7.6 |

(pp = prompt tok/s, tg = generation tok/s; stddev ≤1.9 tok/s in all rows,
full values in raw JSON.)

Observations:

- Generation peaks at t=4 for every model; t=8 only improves prompt
  throughput. The shipped CPU fallback profile should therefore use
  `-t 4` (or batch/generation split threads).
- Gemma 4 E2B's prompt speed (288–421 tok/s) is anomalously high —
  consistent with its hybrid sliding-window/per-layer-embedding
  architecture doing less work per prompt token. Generation (13.6) is
  unremarkable.
- CPU-only ranking by generation: Qwen2.5-1.5B > Qwen3.5-2B > Gemma-E2B ≈
  Llama-3B > Qwen3.5-4B > Gemma-E4B. Quality-adjusted CPU ranking differs
  (see `MODEL_ACCURACY_AND_QUALITY.md`): Gemma-E2B is the best-quality
  CPU-only choice at a still-usable 13.6 tok/s.

## 3. CPU affinity

Not swept separately: llama-bench's default affinity with `-t 4` on an
otherwise idle 8-core host already keeps generation threads on physical
cores in practice; explicit `-C` masks were not measured to beat it.
Recorded as an unresolved micro-optimization (expected ≤ few %).

## 4. Context-size effect on CPU

Via llama-bench depth simulation (GPU build, §E5-depth): generation
drops ~10–15% at 4096-token depth vs empty context. The same physics
applies on CPU (larger KV working set). The shipped conversation manager
bounds context (12 turns) precisely to avoid this tax and the
re-processing cliff described in `RX580_VULKAN_COMPATIBILITY.md` §1.5.
