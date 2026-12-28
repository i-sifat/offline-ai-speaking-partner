# Model Accuracy & Conversation Quality

Method, transcripts, and scoring are in `MULTI_TURN_CONVERSATION_TESTS.md`.
This document summarizes what was learned and what was **not** proven.
Reviewer: single human reviewer (the investigator) reading full
transcripts — labelled as such; no blind multi-rater study was run.

## 1. What was tested

One fixed 5-turn script (identical for every model), GPU mode,
temp 0.7, reasoning off where the model supports it, 220-token cap/turn:

1. Introduction + recall (name "Sifat", city "Dhaka") + question back.
2. Gentle grammar correction of a flawed sentence + continue conversation.
3. Factual/grammatical explanation: *price is high* vs *prices are high*.
4. Pronunciation coaching: /θ/ in *think/three* for a Bengali speaker.
5. Instruction-following: exactly 3 sentences, 3rd ending in "sunset".

Models: Qwen2.5-1.5B, Qwen3.5-2B, Gemma 4 E2B-it, Llama 3.2 3B,
Qwen3.5-4B (all Q4_K_M). Gemma 4 E4B was speed-tested but excluded from
the quality script (5 GB footprint already disqualified it as default;
its single-prompt answer was coherent).

## 2. Scores (0 = fail/wrong, 1 = partial/flawed, 2 = correct)

| Model | T1 intro/context | T2 correction | T3 grammar expl. | T4 pronunciation | T5 instruction | Total /10 |
|---|---:|---:|---:|---:|---:|---:|
| Qwen2.5-1.5B | 2 | 0 | 2 | 0 | 1 | **5** |
| Qwen3.5-2B | 2 | 1 | 1 | 0 | 1 | **5** |
| Gemma 4 E2B-it | 2 | 2 | 2 | 2 | 2 | **10** |
| Llama 3.2 3B | 2 | 1 | 2 | 1 | 2 | **8** |
| Qwen3.5-4B | 2 | 2 | 2 | 2 | 1 | **9** |

Key per-turn evidence (see transcripts for full text):

- **T2 (correction):** Qwen2.5-1.5B offered no correction despite an
  explicit request. Qwen3.5-2B corrected but mis-explained ("Notice the
  verb 'to' is added after 'buy'"). Gemma-E2B and Qwen3.5-4B gave
  accurate, gentle, multi-option corrections. Llama-3B corrected with
  one nonsensical note.
- **T3 (grammar):** Qwen3.5-2B's plural example used the singular verb
  ("The price of vegetables **is** high") — wrong. All others correct.
- **T4 (pronunciation):** the discriminating turn. Qwen2.5-1.5B taught
  the *Bengali* pronunciation (/tʃɪŋ/) as if it were the target — a
  coaching-harmful error. Qwen3.5-2B claimed *think*'s /θ/ "sounds
  exactly like the *th* in *the/this*" (voiced /ð/ — wrong) with
  garbled follow-up text. Gemma-E2B correctly identified voiceless
  /θ/, tongue-between-teeth placement, and the Bengali-speaker
  difficulty. Qwen3.5-4B also correct (silent voice, /ð/-contrast
  insight), truncated by the token cap. Llama-3B gave correct IPA but
  wrong articulation ("tongue against the roof of your mouth").
- **T5 (instruction):** Gemma-E2B and Llama-3B satisfied both
  constraints exactly (3 sentences, ends "sunset"). Qwen3.5-2B,
  Qwen2.5-1.5B, Qwen3.5-4B produced 3 sentences but ended on other
  words ("fade away", "joy", "hues").

## 3. Interpretation for this project

1. **Pronunciation-explanation correctness is the coach-critical
   dimension** (T4), and it separates the field: Gemma-E2B and
   Qwen3.5-4B pass; the two smallest/fastest Qwen models fail it on
   this script. A speaking coach that confidently teaches wrong
   articulation is worse than a slower one that teaches correctly —
   speed does not compensate (brief §10).
2. **Context retention (T1) was perfect for all five** — at 5 turns,
   memory is not the differentiator in this size class.
3. **Instruction-following (T5) is unreliable across the board**
   (2/5 exact) — the shipped system prompt must not depend on the LLM
   obeying numeric/ending constraints for TTS segmentation; sentence
   splitting in the core already handles arbitrary endings.
4. Conversational generation speed in GPU mode (cli, multi-turn):
   Qwen2.5-1.5B ~86 tok/s, Qwen3.5-2B ~72, Gemma-E2B ~57, Llama-3B ~50,
   Qwen3.5-4B ~35 tok/s. Even the slowest quality-passing model
   (Qwen3.5-4B-class) is comfortable for spoken turn-taking once TTS
   sentence synthesis (~1.3 s first sentence, CPU Kokoro) is in the
   loop — **TTS, not LLM generation, is the latency bottleneck** on
   GPU profiles. On CPU profiles the ranking flips importance:
   Gemma-E2B CPU generation (13.6 tok/s bench) still yields a first
   sentence in ~1.5 s.

## 4. Honest limits of this quality evidence

- **n = 1 script, 1 reviewer, 1 sample per model-turn** (temp 0.7).
  Scores would vary across samples; T4 pass/fail for the two failing
  Qwens is a factual error (not sampling noise in kind), but a second
  script and a second blind reviewer are required before treating the
  10/9/8/5/5 ranking as stable. Phase 2 includes an expanded quality
  pass (more scenarios incl. factual QA, reasoning, repetition probes)
  with the top-2 models.
- No factual-QA/reasoning benchmark suite (e.g. MMLU-style) was run —
  offline, single-host scope. Factual accuracy beyond T3's grammar
  point (and the earlier single-prompt hallucination by Qwen3.5-2B,
  "Freetown Market") is **unproven** for all candidates.
- Acoustic pronunciation *assessment* quality (Pronunciada) is a
  separate engine and is untouched by these LLM results; the LLM's
  role is only to *explain* corrections conversationally. Where the
  LLM explains articulation, the shipped system prompt will constrain
  it to short, template-backed tips (the measured T4 failures argue
  for grounding coaching text in the pronunciation engine's phoneme
  data rather than free-form LLM articulation advice).

## 5. Category winners (quality-relevant)

- Best conversational quality (this script): **Gemma 4 E2B-it (10/10)**.
- Best quality in a ≤3 GB file: Qwen3.5-4B (9/10, 2.74 GB) ≈ Gemma-E2B
  (10/10, 3.11 GB) — see `FINAL_MODEL_AND_RUNTIME_DECISION.md` for the
  overall pick and why the 0.37 GB saving does not win.
- Fastest with unacceptable coaching explanations: Qwen2.5-1.5B —
  retained only as the minimal/fallback profile, never as the
  coaching voice.
