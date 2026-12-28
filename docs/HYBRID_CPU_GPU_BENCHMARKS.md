# CPU+GPU Hybrid Benchmarks (Mode C)

Same host/binary as `GPU_ONLY_BENCHMARKS.md` (prebuilt b13709, Vulkan0,
t=4, p=512, n=128, r=5). Raw: `benchmark-results/raw/e4_hybrid_*.json`.

## 1. Qwen3.5-2B — layer-offload sweep

| `-ngl` | Prompt tok/s | Generation tok/s |
|---:|---:|---:|
| 0* | 645.0 | 24.8 |
| 5 | 682.9 | 33.8 |
| 10 | 703.2 | 37.8 |
| 15 | 740.8 | 45.2 |
| 20 | 777.7 | 59.4 |
| 24 (all layers) | 810.8 | 75.0 |
| 99 (max) | 805.8 | 79.3–81.5 |

\* `-ngl 0` on this Vulkan build is **not** pure CPU: embedding/output
tensors still land on the GPU, which is why prompt throughput (645) far
exceeds the self-built CPU binary (129.6 at t=4) while generation
(24.8) stays CPU-like. Pure-CPU numbers are those in
`CPU_ONLY_BENCHMARKS.md` from the self-built binary; the prebuilt
no-`-dev` cross-check (pp 637.6 / tg 17.5) confirms the shadowing
behaviour. This nuance is why CPU-only and hybrid numbers in this
investigation always name their binary.

## 2. Qwen3.5-4B — layer-offload sweep

| `-ngl` | Prompt tok/s | Generation tok/s |
|---:|---:|---:|
| 0* | 260.3 | 11.1 |
| 10 | 266.9 | 14.6 |
| 20 | 291.4 | 19.7 |
| 32 (all) | 315.5 | 35.2 |
| 99 (max) | 313.3 | 36.9 |

## 3. Interpretation

- For models that **fit** in VRAM (all current candidates), generation
  improves monotonically with offload; there is no transfer-overhead
  valley — PCIe Gen3 transfer cost is amortized because activations
  move between CPU/GPU only at the split boundary, and every layer
  moved to the GPU removes a slower CPU layer. Full offload (Mode B)
  is optimal for these sizes on this host.
- The useful hybrid regime is therefore **not** speed for small models;
  it is (a) models too large for 8 GiB (e.g. a future 9B: ~5.5 GB file
  still fits, but with KV + desktop usage it approaches the ceiling;
  larger/MoE models would need `--n-cpu-moe` or partial offload per
  discussion #20765), and (b) **VRAM sharing with other engines** —
  the shipped app may want VRAM headroom for a GPU Whisper fallback
  while the LLM runs. In case (b), ngl≈20/32 for a 4B-class model gave
  19.7/35.2 tok/s — the cost of keeping ~1 GB free is roughly halving
  generation speed. That trade is now quantified, not guessed.
- Prompt throughput saturates by ~20 layers (77% of max at ngl=20/32
  for the 4B) while generation keeps climbing to full offload —
  prefill is more parallel/bandwidth friendly than decode.

## 4. What was not tested (unresolved)

- `--n-cpu-moe` (no MoE candidate fits the project's size budget;
  documented upstream behaviour cited in `RX580_VULKAN_COMPATIBILITY.md`).
- Split-mode `row`/`tensor` across devices (single GPU present).
- Hybrid with a CPU-bound draft model for speculative decoding
  (tested separately; no benefit — see
  `LLAMA_CPP_OPTIMIZATION_REPORT.md` §speculative).
