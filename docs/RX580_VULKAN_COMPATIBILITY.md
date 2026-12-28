# RX 580 + Vulkan Compatibility Notes

Sources inspected 25 Dec 2026 (read directly, not paraphrased blindly):

- llama.cpp discussion **#20765** "Questions about llama.cpp parameters
  in a Vulkan Backend" (weskinthewest, i3-10100 + RX 580 2048SP;
  replies by Naster17, tnymt, aivisionslab-studios):
  https://github.com/ggml-org/llama.cpp/discussions/20765
- DadHacks guide, 4 Aug 2025 (Ryzen 7700X + RX 580):
  https://dadhacks.org/2025/08/04/running-large-language-models-on-cheap-old-rx-580-gpus-with-llama-cpp-and-vulkan/
- AIVisionsLab RX 580 guide repo (RX 580 2048SP, Xeon E5-2690 v3):
  https://github.com/aivisionslab-studios/rx580-local-ai-guide

Host-specific verification (this machine): `llama-cli --list-devices`
from the official prebuilt Vulkan build (b13709) reports
`Vulkan0: AMD Radeon RX 580 2048SP (RADV POLARIS10) (8192 MiB, 7415 MiB free)`.
The card is usable by llama.cpp's Vulkan backend on this host. See
`HARDWARE_AUDIT.md` for the full audit.

## 1. What the sources agree on (applied as hypotheses, then measured here)

1. **`-ngl 99` is the single biggest lever** when the model fits in
   8 GB: without explicit offloading many builds leave layers on CPU.
   (Discussion #20765, both replies.) → Tested here as GPU-max mode.
2. **Use a single Vulkan device.** Splitting across a weak iGPU +
   RX 580 (`--device Vulkan0,Vulkan1`) is generally slower due to
   cross-device sync (#20765). This host's 3700X has no iGPU, so the
   RX 580 is the only Vulkan device — confirmed by enumeration.
3. **Polaris (gfx803) compute is FP32-only in practice:** no FP16
   acceleration, no integer dot-product, no cooperative matrices under
   RADV (#20765). Flash-Attention exists but is non-accelerated on
   gfx8 — it may save KV VRAM more than it saves time; benchmark both
   ways (done in `LLAMA_CPP_OPTIMIZATION_REPORT.md`).
4. **KV-cache quantization** (`-ctk q8_0 -ctv q8_0`) is the usual
   VRAM/quality balance point on 8 GB; `q4_0` saves more at quality
   cost. Flash-Attention is effectively required for quantized KV to
   take effect in current builds (#20765).
5. **Prefix stability / cache re-processing:** llama.cpp reuses KV
   only for the longest unchanged prompt prefix; dynamic content early
   in the prompt (timestamps, reordered tools) forces reprocessing.
   `--cache-reuse N` mitigates small divergences. Relevant to our
   conversation manager: the system prompt must stay byte-stable.
6. **MoE on 8 GB:** `-ngl 99` + `--n-cpu-moe N` (experts on CPU,
   attention/shared on GPU) beats the automatic fit-allocator spilling
   to RAM/NVMe (measured by aivisionslab: ~13 tok/s vs 5.6–6.6 tok/s on
   Qwen3.5-35B-A3B). `--override-tensor exps=CPU` — a CUDA-side trick —
   measured **−9% (Windows) / −11% (Linux/RADV)** on Vulkan and is
   explicitly not used here.
7. **Stability hazard (not applied here):** long Polaris submissions
   can hit the kernel compute lockup timeout (60 s default), producing
   `DeviceLost` hangs. The documented mitigations are kernel params
   `amdgpu.lockup_timeout=600000` and `amdgpu.gpu_recovery=0`, plus a
   smaller `--ubatch-size` (256 → 64) to keep submissions short
   (ggml-org/llama.cpp#21724, via #20765). **This investigation did not
   modify kernel parameters** (major system change — deferred to user
   approval). Mitigation used instead: bounded prompt/generation
   sizes in benchmarks, watching for hangs; none occurred at the
   tested sizes (recorded per-experiment if they do).

## 2. What the guides claim (treated as prior evidence, not copied)

- DadHacks (7700X): Qwen3-30B-A3B UD-Q4_K_XL at 20 GPU layers ≈24 tok/s
  (`prompt eval 23.2 tok/s`, `eval 24.06 tok/s`); observation that
  adding sampler parameters (temp/top_p/top_k) appeared to cost
  ~10 tok/s — **unverified anecdote**; tested properly here in
  `LLAMA_CPP_OPTIMIZATION_REPORT.md` §sampling.
- AIVisionsLab (Xeon E5-2690 v3, same 2048SP card): Qwen3-4B Q4_K_M on
  Linux/RADV ≈35 tok/s full offload; Mistral-7B Q4_K_M 17–18 tok/s.
  These are expectations to compare against, on a much weaker CPU —
  full-GPU generation should be in a similar band on this host if
  GPU-bound.
- DadHacks build recipe (`-DGGML_VULKAN=ON -DGGML_AVX2=ON ...`) is
  Debian-oriented and requires `glslc` + `libvulkan-dev`, neither of
  which is installed system-wide here. This investigation used the
  official prebuilt Vulkan release to avoid system modification;
  build-flag experiments that need a source Vulkan build are listed
  as unresolved in `LLAMA_CPP_OPTIMIZATION_REPORT.md`.

## 3. Host-specific risks to watch during benchmarks

- Desktop session already occupies ~800 MB VRAM → usable budget is
  ~7.4 GiB, not 8 GiB. Models above ~7 GB (none of the 1.5B–4B Q4
  candidates; Gemma4-E4B at 4.98 GB + KV is the largest) plus KV cache
  at large contexts can cross into CPU spill silently — hybrid runs
  therefore always log the achieved offload (layer count) rather than
  trusting `-ngl 99` blindly.
- A hang/DeviceLost would present as a stalled process; benchmark
  commands run with timeouts and raw stderr preserved.
- RADV 25.0.7 vs the guides' newer Mesa (26.x in AIVisionsLab Linux
  test): shader/kernel performance may differ; all results here are
  for the installed driver stack.
