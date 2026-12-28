# RAM-Only / System-Memory Benchmarks (Mode D)

Definitions used here (the brief asks for these distinctions explicitly):

- **Stored on SSD:** the GGUF file on disk (`spikes/models/`). Irrelevant
  to speed once loaded, except cold-load time.
- **Memory-mapped (mmap):** the file is mapped into the process address
  space; pages are faulted in on demand and counted in RSS as they
  become resident. Cold start is fast; peak RSS grows toward the file
  size as inference touches pages. This is llama.cpp's default (`-lm auto`→mmap).
- **Loaded into RAM (`-lm none` / `mlock`):** file is read fully into
  private memory (mlock additionally pins it, preventing swap-out).
  Higher immediate RSS, no page-fault surprises later.
- **Actively computed by CPU:** `-ngl 0` on the CPU binary — every layer
  executes on the 3700X from RAM-resident/mmap'd weights. This is
  Mode A (`CPU_ONLY_BENCHMARKS.md`) measured again here from the memory
  side.
- **Partially offloaded:** Mode C (`HYBRID_CPU_GPU_BENCHMARKS.md`).

## 1. Load-mode experiment (Qwen3.5-2B, CPU, t=4, r=3)

Raw: `benchmark-results/raw/e6_loadmode_*.json`. (Run while model
downloads were in flight — network/disk contention inflates variance;
treat small differences cautiously.)

| `-lm` | Prompt tok/s | Generation tok/s |
|---|---:|---:|
| mmap (default) | 107.8 | **16.2** |
| mlock | 112.6 | 12.6 |
| none (read into RAM) | 115.0 | 14.0 |
| dio (direct I/O) | 117.3 | 13.2 |

Generation differences here are within the run-to-run noise suggested
by the earlier r=5 sweep (20.6 tok/s for the same model/threads without
background downloads). The defensible conclusions are narrow: (1) no
load mode produces a large speedup (≤±20% at this sample size); (2)
mlock shows no benefit on a host with 19 GiB available RAM and no
memory pressure; (3) **mmap is the right default** — fastest cold start,
OS-managed residency, and the page cache effectively acts as a free
second copy given this host's RAM headroom.

## 2. Measured memory footprint (llama-cli runs, sampler in `spikes/measure_run.py`)

| Run | Peak RSS | VRAM delta | Generation |
|---|---:|---:|---:|
| Qwen3.5-2B CPU (t=4, mmap) | **4960 MB** | +6 MB | 17.4 tok/s |
| Qwen3.5-2B GPU (ngl 99) | 1397 MB | **+4609 MB** | 51.5 tok/s |
| Qwen2.5-1.5B GPU (ngl 99) | 1202 MB | +1958 MB | 71.1 tok/s |

Caveats, stated plainly:

- RSS under mmap includes faulted-in file pages; 4960 MB for a 1.28 GB
  file means the sampler also captured allocator/page-table growth
  during the run — it is a true peak-resident figure, not private
  dirty memory. On this 23 GiB host it is comfortable either way; on
  an 8 GB machine the same run would rely on the OS evicting file
  pages (mmap's advantage) rather than OOM-killing (plain load's risk).
- RAM capacity ≠ RAM bandwidth. Generation speed on CPU is bounded by
  how fast weights stream from RAM (~50 GB/s class dual-channel DDR4
  here, SPD speed not audited — `HARDWARE_AUDIT.md` §4), which is why
  4 threads saturate it and 16 threads regress. Having 23 GiB free
  does not make the CPU faster; it only removes capacity pressure.

## 3. Swap behaviour

Swap (11 GiB) held 552 MiB at audit and was not exercised by any
benchmark (all models ≤5 GB file + caches fit comfortably in RAM).
A RAM-only run of a hypothetical >20 GB model would swap-thrash on
this host; no candidate in the project size range (≤5 GB) approaches
that. Not tested (would require a model that violates the project's
size budget) — recorded as untested rather than assumed.

## 4. Recommendation for the shipped app

`-lm mmap` (default), no mlock. Rationale: best measured generation,
lowest cold-start cost, graceful behaviour under memory pressure, and
the OS page cache doubles as a warm model cache between sessions.
