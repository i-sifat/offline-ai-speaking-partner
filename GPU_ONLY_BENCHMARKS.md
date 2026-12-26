# GPU-Only / Maximum-Offload Benchmarks (Mode B)

Hardware: RX 580 2048SP 8 GiB (Polaris/gfx803, RADV 25.0.7, FP32-only
compute — see `HARDWARE_AUDIT.md`). Binary: official prebuilt llama.cpp
b13709 `bin-ubuntu-vulkan-x64`. Device pinned explicitly with
`-dev Vulkan0`; enumeration verified before every run
(`Vulkan0: AMD Radeon RX 580 2048SP (RADV POLARIS10) (8192 MiB, 7415 MiB free)`).
`-ngl 99` = maximum offload. Raw JSON: `benchmark-results/raw/e3_gpu_*.json`.

## 1. Results (llama-bench, p=512, n=128, r=5, t=4)

| Model (Q4_K_M) | File bytes | Prompt tok/s | Generation tok/s | vs CPU t=4 generation |
|---|---:|---:|---:|---:|
| Qwen2.5-1.5B-Instruct | 1,117,320,736 | 861.2 | **95.3** | 27.7 → 95.3 (**3.4×**) |
| Qwen3.5-2B | 1,280,835,840 | 826.9 | **80.1** | 20.6 → 80.1 (**3.9×**) |
| Gemma 4 E2B-it | 3,106,738,272 | 1708.1 | 62.2 | 13.6 → 62.2 (**4.6×**) |
| Llama 3.2 3B-Instruct | 2,019,377,696 | 411.1 | 54.4 | 12.8 → 54.4 (**4.3×**) |
| Qwen3.5-4B | 2,740,937,888 | 319.1 | 37.7 | 9.9 → 37.7 (**3.8×**) |
| Gemma 4 E4B-it | 4,977,171,584 | 467.9 | 36.4 | 7.9 → 36.4 (**4.6×**) |

All six models fit fully in the 8 GiB card (largest: Gemma4-E4B,
4.98 GB file + KV at bench context). Therefore "GPU-only" here is
honest for these candidates at bench context sizes: `-ngl 99` offloads
every layer and the achieved generation numbers are GPU-bound (CPU
utilization during GPU runs was low; e.g. llama-cli GPU run user-time
5.4 s vs 24.7 s CPU run for the same prompt/work).

## 2. Cross-check with llama-cli (short conversational prompt, n=96–128)

Bench prompt numbers (512 tokens, large batches) must not be expected
for short chat prompts. Measured conversational generation (GPU):
Qwen3.5-2B 51.5–52.9 tok/s, Qwen2.5-1.5B 71.1 tok/s (single runs, see raw
`e8_ram_*.json` perf lines), Qwen3.5-4B 30.3 tok/s. GPU mode remains
~3× CPU in conversational use. Prompt tok/s in cli at these tiny prompt
sizes is dominated by template/startup overhead and is not comparable
to bench pp — TTFT for the project is therefore budgeted from cli
measurements (prompt ≈20–40 tokens ⇒ <0.2 s prefill on GPU), not bench pp.

Anomaly recorded and resolved: a micro test with `llama-completion`
(n=8) superficially suggested ngl99 slower than ngl0; at 8 tokens the
measurement is startup noise. The n=96/128 cli runs and r=5 bench runs
agree GPU ≫ CPU. The micro test is discarded as evidence.

## 3. VRAM behaviour

Measured during llama-cli runs (sysfs `mem_info_vram_used`, delta vs
pre-run desktop baseline ~730–760 MB):

| Run | Peak VRAM delta |
|---|---:|
| Qwen3.5-2B GPU (ngl 99) | **+4609 MB** |
| Qwen2.5-1.5B GPU (ngl 99) | **+1958 MB** |

The 2B model's VRAM delta (4.6 GB) is much larger than its 1.28 GB file:
Vulkan compute buffers, shader pipelines, and the default large context
KV allocation dominate. Practical consequence: on this 8 GiB card with a
desktop session using ~0.8 GB, Qwen3.5-2B leaves ~2.8 GB headroom —
enough, but `ctx` growth (KV) and any future second GPU consumer
(e.g. GPU Whisper) must be budgeted against the *delta*, not the file
size. RTX-class assumptions ("model size ≈ VRAM") do not hold for
ggml-Vulkan buffer allocation on Polaris.

## 4. Stability

No hangs, DeviceLost errors, or crashes occurred across all GPU runs at
the tested sizes (prompt ≤512 bench tokens, cli ctx default, ubatch
512 default). The documented Polaris lockup-timeout hazard
(`RX580_VULKAN_COMPATIBILITY.md` §1.7) was not triggered; long-context
prefill at large ubatch remains the risk scenario and is why ubatch=64
is documented as the stability fallback (measured cost: prompt −17%,
generation unchanged — `LLAMA_CPP_OPTIMIZATION_REPORT.md`).
