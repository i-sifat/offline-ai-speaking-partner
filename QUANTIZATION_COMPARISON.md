# Quantization Comparison

Experiment: Qwen3.5-2B at four quantization levels (the only model
quantized at multiple levels in this investigation — other candidates
were tested at Q4_K_M only, the project's default quant). All files from
the same source repo (unsloth/Qwen3.5-2B-GGUF), same benchmarks
(llama-bench p=512 n=128 r=5; CPU t=4 self-built, GPU ngl99 prebuilt).
Raw: `benchmark-results/raw/e7_quant_*.json`.

## 1. Measured results

| Quant | File bytes | CPU pp / tg (tok/s) | GPU pp / tg (tok/s) | sha256 prefix |
|---|---:|---:|---:|---|
| Q3_K_M | 1,107,149,056 | 119.8 / 18.4 | 778.3 / 75.1 | `8b049f98461020b7` |
| **Q4_K_M** | **1,280,835,840** | 129.6 / **20.6** | 826.9 / **80.1** | `aaf42c8b7c3cab2b` |
| Q5_K_M | 1,435,238,656 | 122.4 / 18.2 | 818.9 / 75.1 | `1885b3a9195f8cc0` |
| Q8_0 | 2,012,012,800 | 91.9 / 10.3 | 821.9 / 58.1 | `1b04acba82481755` |

## 2. Findings

1. **Lower bits are not faster on this hardware.** Q3_K_M is the
   smallest file but generation is slower than Q4_K_M on both CPU
   (−11%) and GPU (−6%): dequantization overhead eats the bandwidth
   saving at these sizes. The common assumption "Q3 = fastest" is
   measured false here.
2. **Q4_K_M is the speed/size sweet spot** for this model: fastest in
   both modes, second-smallest file.
3. **Q8_0 is dramatically slower on CPU** (10.3 vs 20.6 tok/s — twice
   the bytes streamed per token from RAM) and still slower on GPU
   (58.1 vs 80.1), for a quality gain that is theoretical at this
   scale (unmeasured in conversation quality; see §3).
4. **Q5_K_M** sits between: −12% CPU generation vs Q4 for +12% size.
   Prompt throughput is nearly quant-independent on GPU (778–827
   tok/s) because prefill is compute-parallel and less bandwidth-bound.

## 3. Quality degradation (honest limits)

Quant-specific conversation quality was **not** separately scored:
the multi-turn test (`MULTI_TURN_CONVERSATION_TESTS.md`) ran Q4_K_M for
every model. For 2B-class models the step Q8→Q4 typically costs little
perplexity-visible quality; Q3 typically costs more, especially for
precise explanatory text (exactly our coaching use). Those are
literature priors, not measurements from this investigation, and are
labelled as such. Given Q3 is also slower here, there is no trade-off
left to justify it: **Q4_K_M is the project default quant.** Q2/Q6/IQ
variants were not downloaded (disk budget: host at 87% during the
investigation) and remain untested — recorded as unresolved, with the
expectation (labelled **[E]**) that they follow the same pattern:
Q6_K between Q5 and Q8 in size/speed; Q2_K too lossy for coaching text.

## 4. Recommendation

Ship Q4_K_M for all bundled profiles. Offer Q8_0 only as an import-only
"maximum quality" option for users with disk/RAM headroom, with the
measured speed cost disclosed in Settings. Do not ship Q3_K_M.
