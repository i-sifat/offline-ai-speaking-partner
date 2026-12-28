# Final Model & Runtime Decision

Based *only* on measurements taken on the target host (Ryzen 7 3700X +
RX 580 8 GiB) during this investigation. Prior provisional choices
(Qwen2.5-1.5B default, then Qwen3.5-2B after the speed-only bake-off)
are superseded by this decision, which incorporates the multi-turn
quality test. No model is finally locked until the validation debt in
§5 is discharged — but a clear primary is now justified.

## 1. Decision

**Desktop default (bundled): Gemma 4 E2B-it GGUF, Q4_K_M**
(unsloth/gemma-4-E2B-it-GGUF; file `gemma-4-E2B-it-Q4_K_M.gguf`,
3,106,738,272 bytes, sha256 prefix `740185b21d22ceb8`), run via
llama.cpp in-process with:

- **GPU profile (primary):** Vulkan, `-ngl 99 -dev Vulkan0` (or the
  shipped binding's equivalent), CPU threads 4, **reasoning pinned
  off** for conversation.
- **CPU fallback profile:** self-built CPU binary, `-t 4 -ngl 0`,
  reasoning off. Measured 13.6 tok/s generation (bench) — usable
  turn-taking with ~1.5 s to first sentence.
- **Minimal profile (fallback/small-footprint):** Qwen2.5-1.5B-Instruct
  Q4_K_M (1,117,320,736 bytes) — fastest everywhere (95.3 GPU /
  27.7 CPU tok/s bench) but **not** the coaching voice (see §2).

Manifests updated accordingly: `desktop_default_manifest()` in
`core/src/models.rs` and `models/manifests/desktop-default.json` now
point at Gemma-E2B; the Android-minimal manifest (parked, ADR-013)
points at Qwen2.5-1.5B.

## 2. Why Gemma-E2B over the faster Qwens

The multi-turn script (`MULTI_TURN_CONVERSATION_TESTS.md`) is the
deciding evidence:

- Gemma-E2B: 10/10 — correct gentle corrections, correct grammar
  explanation, **correct** /θ/ articulation coaching for a Bengali
  speaker, exact instruction following.
- Qwen3.5-2B and Qwen2.5-1.5B: 5/10 each, both *teaching wrong
  pronunciation* (voiced/unvoiced /ð/ confusion; Bengali-accented
  /tʃɪŋ/ presented as the target). For a pronunciation coach, a
  fluent-but-wrong explanation is a correctness failure, not a style
  issue. Their speed advantage (22.7/34.3 CPU tok/s; 80/95 GPU) does
  not compensate, because on the GPU profile TTS — not the LLM — is
  the latency bottleneck, and Gemma-E2B's 62.2 GPU tok/s is already
  far above conversational need.
- Qwen3.5-4B (9/10, 2.74 GB, 37.7 GPU tok/s) is the credible
  runner-up: smaller file, near-best quality, but ~40% slower than
  Gemma-E2B on GPU and it failed the T5 ending constraint. It becomes
  the first alternative if Gemma licensing/availability changes.
- Llama 3.2 3B (8/10) is excluded as bundled default: slower than
  Gemma-E2B in both modes (54.4/12.8) under a non-Apache community
  licence, with wrong articulation advice in T4.
- Gemma 4 E4B (4.98 GB, 36.4 GPU tok/s) is excluded as default on
  footprint alone; import-only quality profile.

## 3. Why Q4_K_M

Measured on Qwen3.5-2B across four quants (`QUANTIZATION_COMPARISON.md`):
Q4_K_M was fastest on **both** CPU and GPU; Q3_K_M (smaller) was slower
(dequant overhead), Q8_0 much slower. No quality test separated the
quants (Q4 was used throughout), so the decision rests on: Q4 = best
measured speed/size, with Q8 available import-only if a future quality
pass shows a real gain.

## 4. Runtime configuration (shipped defaults)

See `LLAMA_CPP_OPTIMIZATION_REPORT.md` §13 for the evidence per knob.
Headline settings: in-process llama.cpp (no server subprocess, no
Ollama); mmap load mode; FA auto; KV f16 default (q8_0 opt-in);
batch defaults (ub=64 documented stability fallback); **reasoning
off pinned**; speculative decoding off (measured no benefit);
context bounded by the conversation manager (12 turns) with a
byte-stable system prompt.

## 4b. Expanded language-partner bench (25 Dec 2026, later same day)

At the user's direction, a larger partner-specific bench
(`LANGUAGE_PARTNER_BENCHMARK.md`: grammar-error detection,
pronunciation-coaching knowledge, Banglish/disfluency perception,
in-session memory, interruption/topic-switch, brevity, and
saved-notes grounding; 38 points) was run on Gemma-E2B, Gemma-E4B
(first quality test), and Qwen3.5-4B:

- **Gemma 4 E2B-it: 36/38** (~57 tok/s conversational GPU)
- **Gemma 4 E4B-it: 37/38** (~35 tok/s GPU) — joint-best quality, half the speed, 4.98 GB
- **Qwen3.5-4B: 32/38** (~35 tok/s GPU)

The 1-point E4B margin is within single-sample noise; the decision
therefore stands as: **E2B default** (fast + accurate + viable CPU
fallback), **Qwen3.5-4B second list** (retained on disk), **Gemma-E4B
retained as quality profile**. Deleted after this round (hashes kept
in `RESOURCE_BUDGET.md`): Qwen2.5-1.5B and all Qwen3.5-2B quants
(user-directed; 5/10 quality with wrong pronunciation teaching in the
earlier script), and Llama 3.2 3B (dominated by E2B on quality, both
speed modes, and licence class). Disk after cleanup: ~18 GB free.
Qwen3.5-9B testing is queued for when the user next approves a
download (fits now, but expected only as a quality-profile candidate).

## 5. Validation debt (must be discharged before calling this "final")

1. **Second quality script + blind second reviewer** for Gemma-E2B vs
   Qwen3.5-4B (top-2), including factual-QA and reasoning probes and a
   repetition check over a 15-minute conversation. Current evidence:
   one script, one reviewer, one sample/turn.
2. **Quant quality spot-check:** Gemma-E2B Q4_K_M vs Q8_0 on the
   winning script (does Q8 fix any T4-class errors?).
3. **Long-session soak on GPU profile:** 30-minute conversation with
   temperature logging (hwmon available; not recorded per-run in this
   investigation) and VRAM-watchdog behaviour at the manager's real
   context sizes.
4. **Source Vulkan build parity:** current GPU numbers are from the
   official prebuilt (b13709). If Phase 2 builds Vulkan from source
   (needs glslc + headers), re-run the GPU headline configs and
   confirm parity within noise.
5. **Qwen3.5-9B and speculative CPU-draft/GPU-target split:** not
   tested (disk budget; single-GPU serialization result already
   bounds the likely gain). Listed so nobody assumes they were
   evaluated and rejected on measurement where they were simply not
   run.

## 6. Category record

All ten category winners (A–J) with explanations are in
`PERFORMANCE_COMPARISON.md` §2. In one line each: fastest =
Qwen2.5-1.5B GPU; best quality = Gemma-E2B; best quality/GB (with
quality floor) = Gemma-E2B/Qwen3.5-4B tie, broken for Gemma-E2B;
low-memory = Qwen2.5-1.5B GPU; CPU-only = Qwen2.5-1.5B raw /
Gemma-E2B recommended; GPU-only = as CPU mirror; hybrid = full
offload when it fits, partial only for VRAM sharing (quantified);
overall (H) = Gemma-E2B GPU primary + Qwen2.5-1.5B minimal profile;
Vulkan-failure fallback = Gemma-E2B CPU t=4 (self-built binary);
future-Android small = Qwen2.5-1.5B.
