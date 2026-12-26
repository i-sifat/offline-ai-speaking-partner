# Hardware & Environment Audit

Measured on the target host on 25 December 2026, before any benchmark
configuration was changed. Method: `lscpu`, `/proc/cpuinfo`,
`/sys/class/drm`, `dpkg -l`, `free`, hwmon sysfs. Nothing was modified.

## 1. System

| Item | Measured value |
|---|---|
| OS | Cutefish 1.0 (Debian 13 family) |
| Kernel | Linux 6.12.122+deb13-amd64, x86-64, PREEMPT_DYNAMIC |
| Hostname | sifat-pc |

## 2. CPU — AMD Ryzen 7 3700X (Zen 2, "Matisse")

| Property | Value |
|---|---|
| Physical cores / logical threads | 8 / 16 (SMT 2×) |
| Max / min clock (reported) | 4426 MHz / 550 MHz |
| Caches | L1d 256 KiB, L1i 256 KiB, L2 4 MiB (8×512 KiB), L3 32 MiB (2×16 MiB CCD-CCX) |
| Instruction sets confirmed present | AVX, **AVX2**, FMA, F16C, BMI2, SSE4.1/4.2 |
| AVX-512 | **Absent** (Zen 2 has no AVX-512; relevant because some llama.cpp kernels benefit on newer CPUs) |
| AVX-VNNI | Absent (Zen 2) — do not enable `GGML_AVX_VNNI` builds expecting a benefit here |

Thermal sensors (k10temp hwmon2): Tctl ≈43 °C, Tccd1 ≈44 °C at audit time (idle).

## 3. GPU — AMD Radeon RX 580 2048SP (Polaris 20 XL, GCN4)

| Property | Value |
|---|---|
| PCI device | `2b:00.0`, vendor 0x1002, device 0x6fdf, rev ef |
| Variant | 2048SP (mining-era cut-down vs the original 2304SP RX 580 — same Polaris architecture, fewer shader processors) |
| VRAM total (sysfs `mem_info_vram_total`) | 8,589,934,592 bytes = **8 GiB** |
| VRAM used at audit (desktop session) | ~861 MB (7415 MiB free per llama.cpp Vulkan enumeration) |
| Kernel driver | `amdgpu` loaded (14.5 MB module; drm_sched/ttm stack present) |
| Vulkan driver | Mesa **RADV** 25.0.7-2+deb13u1 (`radeon_icd.json` present), Vulkan loader 1.4.309 |
| Effective clocks (pp_dpm_sclk) | levels up to 1074 MHz (idle state was level 3, 1019 MHz) |
| Thermal sensor (amdgpu hwmon1, edge) | ≈42 °C at audit time (idle) |

Known Polaris constraints for llama.cpp/Vulkan (from upstream discussion
#20765 comment by tnymt, inspected 25 Dec 2026): gfx803 — **no FP16
acceleration, no integer dot-product, no cooperative matrices**; Vulkan
compute runs as pure FP32 under RADV. Flash-Attention is therefore
non-accelerated on this card. See `RX580_VULKAN_COMPATIBILITY.md`.

Missing tools (not runtime blockers): `vulkaninfo`, `glslc`, `sensors`,
`/usr/include/vulkan` headers, `cmake` (system). None were installed
system-wide for this investigation (no sudo); the Vulkan benchmark used
the official prebuilt llama.cpp release instead.

## 4. Memory

| Property | Value |
|---|---|
| Total RAM | 23 GiB (≈24 GB installed; OS reserves the rest) |
| At audit | ~4.0 GiB used, ~19 GiB available, 12 GiB in page cache |
| Swap | 11 GiB total, 552 MiB used at audit |
| Speed | Not read from SPD in this audit (would need root/dmidecode); dual-channel bandwidth therefore **assumed** DDR4-class, not measured — CPU generation speed in these benchmarks is memory-bandwidth-bound, so treat cross-machine comparisons accordingly |

## 5. Storage

| Property | Value |
|---|---|
| Filesystem (home) | `/dev/sda4`, 72 GB total |
| Free at audit end | ~14 GB (81% used) — **constraint**: `spikes/models/` holds ~15 GB of GGUF files; further model downloads must be budgeted |
| Model storage location | `spikes/models/*.gguf` (gitignored), hashes recorded in `RESOURCE_BUDGET.md` §0 |

## 6. Software stack used for benchmarks

| Component | Version / build |
|---|---|
| llama.cpp (CPU build, built from source) | commit `4d2408e` ("b1" dev build), GNU 14.2.0, Release, `GGML_NATIVE=ON`, `LLAMA_CURL=OFF`; binaries in `spikes/llama.cpp/build/bin/` |
| llama.cpp (Vulkan build) | **Official prebuilt** release `b13709`, `llama-b13709-bin-ubuntu-vulkan-x64.tar.gz` (29 MB), unpacked under `spikes/llama-vulkan/`; includes `libggml-vulkan.so`, `llama-cli`, `llama-bench` |
| Vulkan device enumeration (verified) | `Vulkan0: AMD Radeon RX 580 2048SP (RADV POLARIS10) (8192 MiB, 7415 MiB free)` via `llama-cli --list-devices` — the GPU is genuinely visible to llama.cpp's Vulkan backend; CPU fallback is therefore detectable and was explicitly excluded in GPU runs by asserting `-ngl` results against this enumeration |
| CMake (for the source CPU build) | pip wheel `cmake` 4.5.1 inside `spikes/venv` (no system install) |

Build-version caveat (methodology): CPU-mode numbers come from the
self-built CPU binary; GPU/hybrid numbers come from the prebuilt Vulkan
binary (different build). Where a cross-check matters (CPU-only on the
prebuilt binary), it is reported separately in
`HYBRID_CPU_GPU_BENCHMARKS.md` so the build difference is never hidden.

## 7. Comparison host in the reference guide (Ryzen 7 7700X)

The DadHacks RX 580 guide (25 Aug 2025) used a Ryzen 7 7700X (Zen 4,
8c/16t, up to 5.4 GHz, AVX-512, DDR5). Differences that affect expected
results on this host (3700X):

| Aspect | 7700X (guide) | 3700X (this host) | Expected impact here |
|---|---|---|---|
| Boost clock | ~5.4 GHz | ~4.43 GHz | Slower CPU prompt-processing and any CPU-resident layers |
| ISA | AVX-512 present | AVX2 only, no AVX-VNNI | No AVX-512 kernel benefit; some kernels slower |
| Memory | DDR5 dual-channel (~80+ GB/s theoretical) | DDR4-class (SP​D not read; ~50 GB/s class) | **Generation is bandwidth-bound → CPU generation tok/s notably lower here** |
| PCIe to GPU | Gen4 x16 | Gen3 x16 (B450-class platform assumed; not audited at chipset level) | Hybrid modes pay more per transfer; full-GPU modes mostly unaffected |
| GPU itself | RX 580 8 GB | RX 580 2048SP 8 GB | Same Vulkan fp32 ceiling; full-offload generation should be broadly similar where GPU-bound; 2048SP has ~11% fewer shaders than the 2304SP card |

Consequence: the guide's Qwen3-30B-A3B figure (~24 tok/s at 20 GPU
layers offloaded) must **not** be expected verbatim here; it is a
reference point for a three-generation-newer CPU platform feeding the
same card. All numbers in this investigation were measured on the
3700X host itself.
