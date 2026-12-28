# Multi-Turn Conversation Tests

## Protocol

- Script: `benchmark-results/multiturn_script.txt` (5 user turns,
  identical for every model; see `MODEL_ACCURACY_AND_QUALITY.md` §1
  for what each turn probes).
- Runner: prebuilt llama.cpp b13709 `llama-cli --simple-io`, GPU mode
  (`-ngl 99 -dev Vulkan0 -t 4`), `--temp 0.7`, `--reasoning off`,
  `-n 220` per turn. Turns fed sequentially via stdin in one process,
  so KV/context carries across turns exactly as in live use.
- Raw transcripts (complete, unedited):
  `benchmark-results/raw/mt_<model>_gpu.txt` for
  `qwen25-15b`, `qwen35-2b`, `gemma-e2b`, `llama32-3b`, `qwen35-4b`.
- Scoring: single reviewer, 0/1/2 per turn (rubric and evidence in
  `MODEL_ACCURACY_AND_QUALITY.md` §2). Generation speeds below are the
  per-turn averages printed by llama-cli inside each transcript.

## Per-model generation speed during the script (GPU)

| Model | Mean generation tok/s across turns |
|---|---:|
| Qwen2.5-1.5B | ~86 |
| Qwen3.5-2B | ~72 |
| Gemma 4 E2B-it | ~57 |
| Llama 3.2 3B | ~50 |
| Qwen3.5-4B | ~35 |

## Transcript highlights (verbatim evidence, abridged)

**Gemma 4 E2B-it — T2 correction (scored 2):**
> Original: "Today I went to market for buy vegetables..."
> Option 1: "Today, I went to the market **to buy** vegetables. The
> vegetables were fresh, but the **prices** were very high."

**Gemma 4 E2B-it — T4 pronunciation (scored 2):**
> The trickiest part … is the **voiceless 'th'** … Gently place the tip
> of your tongue *between* your upper and lower teeth, and blow air
> out … Bengali does not have this sound. Don't try to make it sound
> like a 't' or a 'd'.

**Gemma 4 E2B-it — T5 (scored 2):** exactly three sentences ending
"…Leo watched the beautiful **sunset**."

**Qwen3.5-2B — T4 failure (scored 0):**
> The letter "th" sounds exactly like the "th" in "the" or "this".
> … It is not the English "th" sound as in "that."

(/θ/ in *think* is voiceless; *the/that* begin with voiced /ð/ — the
explanation teaches the wrong contrast, then degenerates into
repeated "th**ink**" fragments.)

**Qwen2.5-1.5B — T4 failure (scored 0):**
> In Bengali, "think" is pronounced as /tʃɪŋ/ … It's important to
> emphasize the 't' sound…

(The model describes a Bengali-accented approximation instead of the
English target — harmful as coaching.)

**Qwen3.5-4B — T4 (scored 2, truncated by token cap):**
> It is the "voiceless dental fricative." … your voice should be
> silent … It is the opposite of the "Dh" sound in Bengali (like in
> *Dhaka*).

**Qwen3.5-4B — T5 (scored 1):** three sentences, but ends "…soft purple
and orange hues." — ending-word constraint missed.

**Llama 3.2 3B — T2 (scored 1):** corrected the sentences but added
the nonsensical note "we use the word 'price' instead of 'price is
very high'". **T4 (scored 1):** correct IPA /θɪŋk/, incorrect
articulation ("tongue against the roof of your mouth").

## Notes on test hygiene

- Identical script, temperature, token cap, and runner for all models;
  only the model file changed. GPU mode for all (quality is
  mode-independent; GPU merely made the test faster — CPU quality
  would be the same text, slower).
- Truncation at 220 tokens affected T2/T4 for Qwen3.5-4B and
  Gemma-E2B (long explanatory answers); scoring credits content
  present before truncation and notes it. In the shipped app, the
  220-token-equivalent cap is a feature (short spoken replies), and
  core-side TTS sentence streaming means truncation reads as
  "reply continues in next sentence", not a cutoff.
- One sample per turn: re-runs at temp 0.7 would vary wording.
  The T4 factual errors are errors of kind (wrong phonetic claim),
  not luck-of-the-draw phrasing — but a repeat with a second script
  is planned in Phase 2 before the default is locked (see
  `FINAL_MODEL_AND_RUNTIME_DECISION.md` §validation debt).
