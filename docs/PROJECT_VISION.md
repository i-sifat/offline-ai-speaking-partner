# Project Vision

## 1. Product statement

A personal AI speaking partner that lives entirely on the user's own device: it converses naturally, speaks aloud, and quietly coaches pronunciation — American English first, British English later — without an account, a server, or an internet connection.

## 2. User experience principles

### 2.1 Conversation first, correction second

The partner behaves like a conversational companion, not an examiner.

- The user speaks freely; the partner listens (VAD-segmented turns), transcribes, replies in context, and speaks the reply.
- Pronunciation feedback never interrupts mid-sentence. It is delivered as (a) a short spoken or on-screen note **after** the turn when a salient, repeated error occurs, (b) an end-of-conversation summary, or (c) an on-demand "check that" drill.
- The conversation manager decides *whether* to correct based on error severity, repetition, and user setting (`CorrectionPolicy`: `off | gentle | strict`), not on every phoneme mismatch.

### 2.2 Two ways to start

1. **Manual start** — tap/launch and speak.
2. **Scheduled invitation** — the app shows a local notification at a user-chosen time ("Ready for a chat?"). Tapping it opens the conversation. On Android this is a notification + foreground microphone service started *after* the user's tap (or via a user-requested exact alarm where the platform allows it); it is never an invisible always-on microphone. See `ANDROID_IMPLEMENTATION.md`.

### 2.3 Continuous, context-aware conversation

- Multi-turn context is held in a bounded local conversation memory (recent turns + a rolling summary), stored only on-device.
- The LLM streams tokens; TTS begins at the first sentence boundary so perceived latency is lower than full-reply latency. Barge-in (user speaks while TTS plays) stops playback and discards the unfinished reply segment.

### 2.4 Coaching without humiliation

- Feedback names the specific sound/word ("`th` in *think* sounded like `t`") rather than a bare grade, and offers a replayable reference (TTS) and a minimal-pair example.
- Scores are presented as coaching aids with calibrated confidence, never as exam grades. This honesty is a product feature, copied from the candour of Engclaw ("Scores are an aid, not an exam") **[Documented: https://github.com/pikann/engclaw]** and Pronunciada's calibrated acceptance probabilities **[Documented: https://github.com/moglearn/pronunciada]**.

## 3. Target accent strategy

| Phase | Accent | Mechanism |
|-------|--------|-----------|
| v1 | American English (`en-US`) | US lexicon/G2P (CMU-style), rhotic reference phoneme set, US Kokoro voice |
| v1.x | British English (`en-GB`) as a *selectable profile*, not a classifier | GB lexicon variant (non-rhotic), GB Kokoro voice, same scoring engine with GB reference phonemes |
| Later | Accent *detection* | Out of scope until a validated accent model exists; vowel/consonant/rhoticity features are reported descriptively, not as an accent verdict |

Rationale: Kokoro ships American and British voices in one 82M model **[Documented: https://huggingface.co/hexgrad/Kokoro-82M]**, and Engclaw/Mimora both treat American/British as reference-phoneme variants rather than separate ML accent classifiers **[Documented: https://github.com/pikann/engclaw , https://github.com/vikonix/Mimora]**. A separate "accent score" ML model is not justified by any investigated offline model.

## 4. What "continuous feedback" means concretely

Per user utterance, the pronunciation engine returns:

- **Phoneme-level**: per-phoneme acceptance probability (0–1) against the *intended* transcript (ASR hypothesis corrected by the conversation context), with substitutions/deletions/insertions classified.
- **Word level**: worst words, with the differing phoneme pairs.
- **Stress**: lexical stress mismatch (from lexicon + duration/intensity cues) — reported only when confidence is adequate.
- **Prosody (deterministic DSP)**: F0 contour statistics, speech rate (syllables/sec), pause count/duration, filled-pause count. These are computed, not ML-classified, and displayed as curves/numbers (the approach used by Engclaw's pitch/energy curves and Mimora's prosody component) **[Documented]**.
- **Fluency trend**: rolling per-session aggregates so the user sees habits ("final `-ed` dropped in 7 of 9 opportunities") rather than per-sentence nagging.

## 5. Non-goals

- No general voice assistant (no smart-home control, no web search, no tool calling in v1).
- No languages other than English in v1 (Mandarin/Spanish modes in Engclaw/Mimora are explicitly not copied).
- No accounts, sync, telemetry, ads, subscriptions, or analytics — ever, by design.
- No model downloads at runtime. Users may *import* a model file they already have locally (file picker / SAF / drag-drop); the app never fetches one.
- No Electron, no React Native, no Flutter, no Python interpreter, no external server process (including `llama-server` subprocesses and Ollama) in the shipped runtime.

## 6. Success definition

The project succeeds if a user on a modest Android phone and a modest desktop can, in airplane mode, hold a 30-minute spoken conversation with sub-second-to-few-second turn latency, receive understandable spoken replies, and get pronunciation feedback that agrees with human raters on *their own* recordings at a measured, published accuracy — within the storage/RAM budgets in `RESOURCE_BUDGET.md`. Anything beyond that is scope growth and must re-enter through an ADR (`TECHNOLOGY_DECISIONS.md`).
