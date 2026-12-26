# llama.cpp Optimization Report

Each optimization below follows the required discipline: what it
changes, why it might help, controlled measurement on this host
(Ryzen 7 3700X + RX 580, llama.cpp CPU build `4d2408e` / prebuilt Vulkan
b13709), and keep/reject. Raw outputs in `benchmark-results/raw/`.

## 1. Thread count (CPU) — KEEP `-t 4` generation / `-t 8` prefill ceiling

Prompt processing scales to 8 threads (212 tok/s); generation peaks at
4 (20.6 tok/s) and collapses at 16 SMT threads (12.8). Mechanism:
generation is RAM-bandwidth-bound; extra threads add contention.
**Kept:** generation threads = 4. Batch/prefill threads = 8 is the
measured prompt peak; llama.cpp's separate batch-thread setting
(`-tb`) implementing exactly this split was not paired-benchmarked —
**unresolved micro-test for Phase 2**, expected gain is prompt-latency
only on long prompts (≥512 tokens), negligible for chat turns (~30
tokens). Affinity masks (`-C`) not swept (idle host; ≤few % expected).

## 2. GPU layer offload (`-ngl`) — KEEP full offload when the model fits

Monotonic generation gains to full offload for both swept models
(`HYBRID_CPU_GPU_BENCHMARKS.md`). The single-device rule applies
(one Vulkan device exists here). **Kept:** `-ngl 99 -dev Vulkan0` as
the GPU profile; partial offload reserved for VRAM-sharing/larger-model
cases with its measured cost disclosed.

## 3. Flash Attention (`-fa on/off/auto`) — NO SPEED EFFECT; keep `auto`, revisit at long context

GPU bench (Qwen3.5-2B): on 82.4, off 82.7, auto 81.5 tok/s generation —
identical within noise. At 4096 depth: FA-on prompt 689 vs FA-off
777 tok/s (FA **slower**), generation 71.0 vs 73.6. Mechanism: Polaris
has no coopmat/fp16 fast path, so Vulkan FA is non-accelerated
(discussion #20765). FA's real value is enabling quantized KV types
and reducing KV memory at long context. **Kept:** `auto` (build
default); do not force-on for speed. Revisit only if context >8k is
ever adopted (not planned; manager bounds context).

## 4. KV-cache quantization (`-ctk/-ctv q8_0`) — KEEP available, no speed claim

At bench and 4096-depth contexts: generation 81.1 (q8) vs 81.5 (f16)
tok/s — no speed change. Its benefit is VRAM capacity at long context
(half the KV bytes), its cost is a small quality risk. **Kept as a
profile option** for large-context/quality builds; default f16 at the
project's bounded context sizes (≤ ~2k tokens ⇒ KV ≤ a few hundred MB
even in f16). The earlier spike note that q8 KV *requires* FA in
current builds is respected: q8 runs here included `-fa on`.

## 5. Batch / micro-batch (`-b`, `-ub`) — keep defaults; `-ub 64` documented as stability fallback

`-ub 64`: prompt 708.6 vs 851.3 tok/s (−17%), generation unchanged
(82.5). `-ub 2048`: no change. Defaults (b=2048, ub=512) are optimal
for speed here. `-ub 64` remains the documented mitigation if the
Polaris lockup-timeout hazard ever triggers at long-context prefill
(larger submissions ⇒ longer kernel lockup); it costs prefill speed
only. Kernel-param mitigation (`amdgpu.lockup_timeout`) **not applied**
— major system change requiring explicit user approval.

## 6. Sampling parameters — small effect here, contrary to the guide anecdote

llama-cli GPU runs (Qwen3.5-2B, n=96, single rep each — indicative only):

| Sampling | Generation tok/s |
|---|---:|
| greedy (`--temp 0`) | 52.4 |
| temp 0.7 (defaults) | 42.7 |
| temp 0.7 + top-k 20 + top-p 0.8 + min-p 0.05 | 49.9 |
| temp 0.7 + repeat-penalty 1.1 | 45.6 |

Spread ≤20% and partially confounded by output-length/EOS variance
(single reps — labelled as such). The DadHacks observation (~10 tok/s
loss on a 24 tok/s MoE hybrid run) did **not** reproduce at this
magnitude on this hardware/config. **Kept:** project sampling
(temp 0.7, top-p 0.92-class defaults) chosen for conversational
quality; no speed-motivated sampling restrictions. A 5-rep sampling
sweep is recorded as optional future work, not a blocker.

## 7. Reasoning/thinking pin (the largest total-latency lever found)

Gemma 4 (E2B/E4B) and Qwen3.5 (2B/4B) templates enable thinking by
default; a 96-token budget is consumed entirely by the thinking trace
(no user-visible answer). `--reasoning off` restored immediate answers
at full generation speed (e.g. Gemma-E2B: 19.3 tok/s CPU with a correct
3-sentence answer vs zero visible output). **Kept (mandatory):** the
shipped `LlmEngine` pins reasoning-off for spoken conversation
(llama.cpp `--reasoning off` equivalent). This one setting mattered
more than every other optimization combined for perceived latency.

## 8. Speculative decoding — REJECTED for v1 (measured no benefit)

Qwen3.5-4B target + Qwen3.5-2B draft (same-family vocab):
GPU 30.5 vs 30.3 tok/s baseline (**+0.7%**, noise); CPU 7.7 tok/s vs
~9.9 baseline (**slower**). On a single GPU both models serialize
through the same FP32 Polaris pipes, so draft+verify cannot overlap;
on CPU the draft competes for the same bandwidth. Acceptance-rate
stats were not exposed in the tested CLI output (grep found none) —
the speed result alone is decisive for rejection. Revisit only with
a CPU-draft/GPU-target split on a future config (untested).

## 9. Prompt caching / prefix stability — KEEP by design rule

No speed number was taken (requires server mode); the mechanism is
documented upstream (#20765): KV reuse is prefix-exact. The shipped
conversation manager therefore keeps the system prompt byte-stable,
appends dynamic content last, truncates old turns from the front of
history (never mid-system-prompt), and uses no timestamps in the
prefix. Expected saving: full re-prefill (~0.5 s GPU / ~2 s CPU per
long prompt) avoided on every continuation turn.

## 10. Context size — KEEP bounded (manager-enforced)

Depth test: generation falls ~10–15% at 4096-token depth vs empty
context (GPU: 81 → ~70 tok/s) and KV VRAM grows linearly. The
project's 12-turn bounded context (≈1–2k tokens worst case) keeps
both costs negligible. Summarization-based memory (rolling summary)
is a Phase 2+ conversation-manager feature, explicitly not a
llama.cpp flag.

## 11. Load mode / mmap / mlock — KEEP mmap default

Measured in `RAM_ONLY_BENCHMARKS.md`: no load mode beats mmap beyond
noise; mlock shows no benefit without memory pressure. **Kept:** mmap.

## 12. Build variants — PARTIALLY RESOLVED

- Self-built CPU (GNU 14.2, Release, GGML_NATIVE=ON) vs official
  prebuilt (b13709): CPU generation for Qwen3.5-2B at t=4 measured
  20.6 (self-built bench) vs 17.5 (prebuilt bench, ngl0) tok/s —
  self-built ≈18% faster for CPU generation on this Zen 2 host
  (prebuilt targets generic x64 + zen4 variants; dispatch chooses
  suboptimal kernels here). **Implication:** ship a self-built CPU
  binary for the CPU fallback profile; prebuilt is acceptable for
  Vulkan (GPU-bound).
- A source **Vulkan build** with local flags was not produced (needs
  `glslc` + Vulkan headers; not installed, no sudo). The prebuilt
  Vulkan binary was used instead. Expected difference: small
  (GPU-bound paths identical shaders); recorded as unresolved.
- `-DGGML_AVX_VNNI` (DadHacks recipe): **not applicable** — Zen 2 has
  no AVX-VNNI (audit §2). Enabling it would be a no-op or a build
  risk; explicitly not used.
- OpenMP: the prebuilt binary reports OPENMP=1 in system_info; the
  self-built CPU binary's thread scaling ( §1) is already measured —
  no separate OpenMP experiment was run (unresolved, expected nil:
  llama.cpp's own thread pool is the mechanism measured).

## 13. Summary of kept configuration

| Setting | Shipped value | Measured basis |
|---|---|---|
| Backend profile A (GPU) | prebuilt Vulkan, `-ngl 99 -dev Vulkan0`, CPU threads 4 | 3–5× CPU generation (§2) |
| Backend profile B (CPU fallback) | self-built, `-t 4`, `-ngl 0` | generation peak (§1) |
| Reasoning | **off** (pinned) | §7 — largest perceived-latency win |
| Flash Attention | auto | §3 — no measured effect on Polaris |
| KV cache | f16 default; q8_0 optional profile | §4 |
| Batch/ubatch | defaults; ub=64 documented stability fallback | §5 |
| Load mode | mmap | §11 |
| Speculative | **off (rejected)** | §8 |
| Context | manager-bounded ≈12 turns, stable prefix | §9–10 |
