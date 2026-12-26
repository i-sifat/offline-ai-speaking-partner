# Benchmark Commands Log

Exact commands behind the raw outputs in `raw/` (paths relative to the
repository root `offline-ai-speaking-partner/`). Host: Ryzen 7 3700X +
RX 580 2048SP 8 GiB. CPU binary: `spikes/llama.cpp/build/bin/llama-bench`
(self-built commit 4d2408e). Vulkan binary:
`spikes/llama-vulkan/llama-b13709/llama-bench` (prebuilt b13709).

## E1 CPU thread sweep
```
spikes/llama.cpp/build/bin/llama-bench -m spikes/models/Qwen3.5-2B-Q4_K_M.gguf \
  -p 512 -n 128 -r 5 -t 1,2,4,6,8,10,12,16 -ngl 0 -o json
```

## E2 CPU all models (t=4,8)
Per model (qwen2.5-1.5b, Qwen3.5-4B, Llama-3.2-3B, gemma-4-E2B, gemma-4-E4B, all `-Q4_K_M.gguf`):
```
spikes/llama.cpp/build/bin/llama-bench -m spikes/models/<MODEL>.gguf \
  -p 512 -n 128 -r 5 -t 4,8 -ngl 0 -o json
```

## E3 GPU max (all models)
```
spikes/llama-vulkan/llama-b13709/llama-bench -m spikes/models/<MODEL>.gguf \
  -p 512 -n 128 -r 5 -t 4 -ngl 99 -dev Vulkan0 -o json
```
Device assertion before runs:
```
spikes/llama-vulkan/llama-b13709/llama-cli --list-devices
# Vulkan0: AMD Radeon RX 580 2048SP (RADV POLARIS10) (8192 MiB, 7415 MiB free)
```

## E4 Hybrid sweeps
Qwen3.5-2B ngl ∈ {0,5,10,15,20,24,99}; Qwen3.5-4B ngl ∈ {0,10,20,32,99};
otherwise as E3. Plus prebuilt CPU-only cross-check (no `-dev`, `-ngl 0`, t=4).

## E5 Optimizations (Qwen3.5-2B, GPU)
```
... -fa on | -fa off | -fa on -ctk q8_0 -ctv q8_0 | -ub 64 | -ub 2048   (bench, as E3)
... -d 4096 [-fa on|off] [-ctk q8_0 -ctv q8_0]                          (bench depth, r=3)
```
Sampling (llama-cli GPU, n=96): `--temp 0` / `--temp 0.7` /
`--temp 0.7 --top-k 20 --top-p 0.8 --min-p 0.05` /
`--temp 0.7 --repeat-penalty 1.1`, all with `--reasoning off --simple-io`.

## E6 Load modes (Qwen3.5-2B, CPU t=4, r=3)
```
spikes/llama.cpp/build/bin/llama-bench ... -lm mmap|mlock|none|dio ...
```

## E7 Quantizations (Qwen3.5-2B Q3_K_M / Q5_K_M / Q8_0)
As E2/E3 per quant file in `spikes/models/`.

## E8 RAM/VRAM sampler
```
spikes/venv/bin/python spikes/measure_run.py <llama-cli command...>
```
Runs: Qwen3.5-2B CPU t=4; Qwen3.5-2B GPU ngl99; Qwen2.5-1.5B GPU ngl99
(all `-n 128 --temp 0.7 --simple-io`, 2B with `--reasoning off`).

## Speculative decoding test
```
# GPU baseline + speculative (prebuilt), and CPU speculative (self-built):
llama-cli -m spikes/models/Qwen3.5-4B-Q4_K_M.gguf \
  [--spec-draft-model spikes/models/Qwen3.5-2B-Q4_K_M.gguf] \
  -ngl 99 -dev Vulkan0 -t 4 -n 128 --temp 0.7 --simple-io --reasoning off
```

## Multi-turn quality test
```
(cat benchmark-results/multiturn_script.txt; echo /exit) | \
  spikes/llama-vulkan/llama-b13709/llama-cli -m spikes/models/<MODEL>.gguf \
  -t 4 -ngl 99 -dev Vulkan0 --temp 0.7 --simple-io --reasoning off -n 220
```
Models: qwen2.5-1.5b, Qwen3.5-2B, gemma-4-E2B, Llama-3.2-3B, Qwen3.5-4B
(all Q4_K_M). Raw: `raw/mt_<model>_gpu.txt`.

## Downloads (spike artefacts, `spikes/models/`)
- Qwen2.5-1.5B: huggingface.co/Qwen/Qwen2.5-1.5B-Instruct-GGUF (qwen2.5-1.5b-instruct-q4_k_m.gguf)
- Gemma 4 E2B/E4B, Qwen3.5-2B/4B (+Q3/Q5/Q8 quants of the 2B): unsloth/*-GGUF repos
- Llama 3.2 3B: bartowski/Llama-3.2-3B-Instruct-GGUF
- llama.cpp Vulkan prebuilt: github releases b13709 `llama-b13709-bin-ubuntu-vulkan-x64.tar.gz`
Hashes (16-hex prefixes) are recorded in `../RESOURCE_BUDGET.md` §0 and
`../QUANTIZATION_COMPARISON.md`.
