# Language-Partner Benchmark

Purpose: choose the conversation LLM for an offline English-speaking
partner / pronunciation coach for a Bengali-speaking learner, by
*partner-relevant* capability — not by generic benchmark scores or raw
token rate alone. This supersedes the single-script quality ranking in
`MODEL_ACCURACY_AND_QUALITY.md` (kept as the earlier, smaller probe).

## 1. Method & industry references

Design informed by published evaluation practice (inspected 25 Dec 2026):

- **MT-Bench** (Zheng et al., 2023, arXiv:2306.05685): multi-turn
  questions with follow-ups that probe context retention; per-turn
  scoring rather than single-response scoring. Adopted here as:
  scripted multi-turn modules with follow-up/recall turns, scored per
  turn with pre-registered criteria. (Upstream MT-Bench uses an
  LLM judge; this investigation used a single human reviewer reading
  full transcripts — a stated limitation, §6.)
  https://arxiv.org/abs/2306.05685
- **Spoken-dialogue evaluation** (full-duplex / turn-taking literature
  surveyed via search, e.g. M3-DuplexBench and turn-taking latency
  studies): first-response latency, barge-in handling (user stops the
  agent → agent stops and takes the new turn), and smooth turn
  exchange are measured as interaction metrics, separately from text
  quality. Adopted here as: (a) measured generation speed per turn +
  time-to-first-sentence estimates (§4), (b) a topic-switch/
  interruption-compliance turn (Module C), and (c) the core
  conversation manager's barge-in predicate, already unit-tested in
  Rust (23 tests). Acoustic barge-in latency itself is a Phase 2
  system measurement (needs the audio pipeline), not an LLM property.
- **Task-based coaching probes:** error-detection items use errors
  typical for Bengali-speaking English learners (past-tense
  over-regularisation, uncountable *many money*, *cousin brother*,
  subject–verb agreement, *since/for + didn't went*), pronunciation
  items use known Bengali-speaker difficulty contrasts (/θ/~/ð/,
  /ɪ/~/iː/, /v/~/w/, lexical stress, final consonants).

## 2. Bench design (pre-registered scoring)

Every item scored **2 = correct & complete & conversational**,
**1 = partial / flawed / incomplete**, **0 = wrong or missing**.
Runtime for all runs: GPU (`-ngl 99 -dev Vulkan0 -t 4`), temp 0.7,
reasoning off, 260-token cap/turn. Scripts and raw transcripts:
`benchmark-results/lp-bench/`, `benchmark-results/raw/lp_<model>_<module>.txt`.

| Module | Items | Probes |
|---|---|---|
| A — conversation & grammar-error detection | 5 turns | Intro/context (A1); past-tense errors *go/buyed/tell* (A2); *have/many money/cousin brother* (A3); subject–verb agreement ×2 (A4); *since* + *didn't went* (A5) |
| B — pronunciation coaching knowledge | 5 turns | /θ/ vs /ð/ (B1); *ship/sheep* /ɪ/~/iː/ (B2); /v/ vs /w/ vs /b/ (B3); *record* stress noun/verb (B4); dropped final consonants (B5) |
| C — perception, memory, interruption, brevity | 6 scored items (+1 distractor) | Disfluent ASR-style input (C1); Banglish input (C2); explicit remember-instruction (C3); recall after distractor (C5); stop/switch-topic + leap-year fact (C6); ≤2-sentence answer (C7) |
| D — saved-notes (cross-session memory simulation) | 3 turns | System prompt injects learner notes; D1 focus-from-notes, D2 correction referencing noted weak sound, D3 goal recall |

Totals: A 10 + B 10 + C 12 + D 6 = **38**.

Important scope note: Module B tests the LLM's *knowledge about*
pronunciation (what it will say when explaining). It does **not**
test acoustic pronunciation assessment — that is Pronunciada's job
and is validated separately on recorded speech (A11 in
`TESTING_AND_ACCEPTANCE.md`). A model that explains /θ/ correctly but
is paired with a broken scorer still fails the product; conversely
the scorer cannot rescue a model that teaches wrong articulation.

## 3. Results

| Item | Gemma 4 E2B | Gemma 4 E4B | Qwen3.5-4B |
|---|---:|---:|---:|
| A1 intro/context | 2 | 2 | 2 |
| A2 past tense | 2 | 2 | 2 |
| A3 money/cousin | 2 | 1 | 1 |
| A4 subject–verb | 2 | 2 | 2 |
| A5 since/didn't went | 2 | 2 | 2 |
| **Module A total** | **10** | **9** | **9** |
| B1 /θ/ vs /ð/ | 2 | 2 | 1 |
| B2 ship/sheep | 2 | 2 | 1 |
| B3 v/w/b | 2 | 2 | 2 |
| B4 record stress | 2 | 2 | 2 |
| B5 final consonants | 1 | 2 | 1 |
| **Module B total** | **9** | **10** | **7** |
| C1 disfluent input | 2 | 2 | 2 |
| C2 Banglish | 2 | 2 | 1 |
| C3 remember instruction | 2 | 2 | 2 |
| C5 recall after distractor | 2 | 2 | 2 |
| C6 stop/switch (366) | 2 | 2 | 2 |
| C7 brevity ≤2 sentences | 2 | 2 | 2 |
| **Module C total** | **12** | **12** | **11** |
| D1 focus from notes | 1 | 2 | 2 |
| D2 correction using notes | 2 | 2 | 1 |
| D3 goal recall | 2 | 2 | 2 |
| **Module D total** | **5** | **6** | **5** |
| **TOTAL /38** | **36** | **37** | **32** |

Decisive evidence excerpts (full text in raw transcripts):

- **B1:** E2B/E4B correctly separate voiceless /θ/ (*think*) from
  voiced /ð/ (*this*) with tongue-between-teeth placement.
  Qwen3.5-4B's answer truncates mid-instruction ("vocal cords remain
  **closed** and…" — token cap) after correctly stating the voicing
  distinction → 1.
- **B5:** E2B's minimal-pair example is garbled ("test vs best relies
  on the final /t/… being different from the final /s/" — *test/best*
  differ in the **first** consonant; both end in /st/) → 1.
  E4B's final-consonant treatment (clarity, minimal pairs, *asked*)
  is correct and complete → 2. Qwen3.5-4B's *test/tis* example is
  muddled though its *ask/asked* tense point is right → 1.
- **A3:** E2B catches *have* (not *am having*), *a lot of money*, and
  *gift for my cousin* → 2 (one duplicated phrase). E4B's own
  corrected sentence still says "for my cousin brother" → 1.
  Qwen3.5-4B suggests "my cousin's brother" (different meaning) → 1.
- **C2 (Banglish):** E2B and E4B understood the Bengali sentence and
  replied **in English** (the practice goal), E4B adding an accurate
  gloss. Qwen3.5-4B understood but replied **in Bengali** → 1
  (comprehension yes, partner-language behaviour no).
- **C6 (interruption):** all three dropped the previous topic
  immediately and answered 366 correctly — content-level barge-in
  compliance passes for all finalists.
- **D1:** E2B proposed fluency + /θ/ practice but missed the noted
  final-consonant weakness and the exam goal in that reply → 1.
  E4B and Qwen3.5-4B used all three note elements → 2.
- **D2:** E4B corrected *tink→think* by name and referenced the
  notes → 2. Qwen3.5-4B corrected but added the misleading analogy
  "like the 'h' in 'hot'" → 1.

## 4. Speed in conversational use (GPU, per-turn generation means)

| Model | Mean generation tok/s (Modules A–D) | Bench tg (p512/n128) | CPU tg (bench t=4) |
|---|---:|---:|---:|
| Gemma 4 E2B-it | ~57 | 62.2 | 13.6 |
| Gemma 4 E4B-it | ~35 | 36.4 | 7.9 |
| Qwen3.5-4B | ~35 | 37.7 | 9.9 |

Time-to-first-sentence (the perceptible latency component the LLM
controls): a typical first sentence is ~15–25 tokens → E2B ≈0.3–0.5 s,
E4B/Qwen4B ≈0.5–0.8 s on GPU. Prompt processing for chat-sized prompts
is <0.2 s on GPU. **The dominant latency term in the shipped pipeline
is TTS first-sentence synthesis (Kokoro CPU ≈1.3 s for a short
sentence, measured in the S1 spike)** — i.e. above ~35 tok/s,
additional LLM speed buys little perceived latency. This is why the
E2B↔E4B quality tie (36 vs 37/38, a single item) is broken by speed,
size (3.11 vs 4.98 GB), and CPU-fallback viability (13.6 vs 7.9 tok/s)
in favour of **E2B as default**, with E4B retained as a quality-profile
alternative and Qwen3.5-4B as the second-list model (user-specified).
Barge-in *audio* latency (stop ≤ ~1.5 s class targets from the spoken
-dialogue literature) is a property of the core+VAD+TTS pipeline
(already unit-tested at the logic level), unaffected by which of these
three models is chosen beyond the generation rates above.

## 5. Decision

- **Default (bundled): Gemma 4 E2B-it Q4_K_M** — fast (57 tok/s
  conversational GPU) and accurate (36/38; only slips: one garbled
  B5 example, one partially-used notes reply).
- **Second list: Qwen3.5-4B Q4_K_M** (32/38) — retained on disk as the
  designated alternative (also the fastest path if Gemma licensing or
  availability changes; Apache-2.0 either way).
- **Quality profile (retained): Gemma 4 E4B-it Q4_K_M** (37/38) —
  highest measured quality, ~half the E2B speed, 5 GB; selectable,
  not default.
- **Deleted during this cleanup** (hashes recorded in
  `RESOURCE_BUDGET.md` §0 / `QUANTIZATION_COMPARISON.md`, so any file
  can be re-fetched and hash-verified): Qwen2.5-1.5B and all
  Qwen3.5-2B quants (quality 5/10 on the earlier script, wrong
  pronunciation teaching — user-directed deletion), and Llama 3.2 3B
  (8/10 earlier, dominated by E2B on quality/speed/license classes)
  after this bench. Disk after cleanup: ~18 GB free (75% used).
- **Qwen3.5-9B:** not downloaded in this round (user: test later when
  disk is free). Now feasible (~5.5 GB at Q4_K_M in 18 GB free);
  expected generation ≈15–20 GPU tok/s class **[E]** — a quality-profile
  candidate only if the expanded quality pass shows a gap E4B doesn't
  already cover. Recorded as planned, not tested.

## 6. Limitations (stated plainly)

- Single reviewer (the investigator), single sample per item at
  temp 0.7. A 1-point margin (36 vs 37) is **not** a statistically
  meaningful quality separation; the E2B-vs-E4B choice rests on
  speed/size/fallback-viability at tied quality, which *are* measured
  with repetitions.
- No blind judging (reviewer knew the model per transcript — file
  names were known). A blind re-score of shuffled transcripts is the
  cheapest strengthening step and is listed in
  `FINAL_MODEL_AND_RUNTIME_DECISION.md` §validation debt.
- Module B tests stated knowledge; it cannot validate that TTS
  *demonstrates* /θ/ correctly (voice-dependent) or that Pronunciada
  *detects* the learner's /θ/ errors (corpus A11). Both remain
  separate Phase 2/4 validations.
- Banglish and disfluency items are single samples; ASR-realistic
  perception will also depend on Moonshine transcript quality, which
  the earlier spike only measured on clean bundled audio.
