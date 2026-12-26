# Pronunciation Engine

The most technically delicate component. Four distinct problems are kept separate throughout this design — conflating them is how projects end up claiming "pronunciation scoring" from a phoneme transcript.

## 1. The four layers (do not conflate)

| Layer | Question it answers | Example output | Typical method |
|---|---|---|---|
| **Transcription (ASR)** | "What words were said?" | `"I tink it is fifty"` | Moonshine/Whisper (sherpa/whisper.cpp) |
| **Phone recognition** | "What sounds were produced, frame by frame?" | `/aɪ t ɪ ŋ k ɪ t ɪ z f ɪ f t i/` | ZIPA / wav2vec2 phone model (CTC posteriors) |
| **Alignment** | "Which audio span corresponds to which expected phone?" | `/θ/→[0.42–0.51s] …` | Forced alignment (sherpa-onnx FA, Pronunciada lattice aligner, or CTC segmentation) |
| **Scoring** | "Would a human rater accept each phone/word?" | `/θ/: 0.18 reject; word *think*: 0.31` | GOP/calibrated lattice scoring (Pronunciada) or fitted head (Engclaw-style) |

**Hard rule:** a phone sequence alone is **not** a pronunciation score. Evidence: on Pronunciada's published six-language learner benchmark, ZIPA-phone-based ranking scored 62.1% vs Pronunciada's calibrated lattice+judge system at 83.9% **[MU: https://github.com/moglearn/pronunciada]**. The UI therefore never displays raw phone mismatch counts as grades.

## 2. Selected v1 pipeline (free conversation mode)

```mermaid
flowchart TB
    A["User audio (16 kHz)"] --> ASR["Moonshine streaming ASR<br/>sherpa-onnx → transcript T, confidence"]
    ASR --> INT["Intended-text resolution<br/>T + conversation context → intended words"]
    INT --> REF["Reference phonemes<br/>lexicon/G2P en-US (stress-marked)"]
    A --> PRON["Pronunciada/ZIPA ONNX<br/>phone posteriors + adapter"]
    REF --> ALN["Lattice alignment<br/>allowed variants (reduction, flapping, ...)"]
    PRON --> ALN
    ALN --> CAL["Calibration<br/>per-phoneme/word/sentence acceptance 0–1"]
    CAL --> FB["Feedback selection (Rust)<br/>severity × repetition × policy"]
    A --> DSP["Prosody DSP (Rust)<br/>F0, energy, rate, pauses"]
    DSP --> FB
```

Notes:

- **Intended text** in conversation is the ASR transcript *as corrected by context* (the LLM saw the same transcript). ASR errors therefore propagate into scoring — unavoidable in free speech, and the reason drill mode (known target sentence) is the accuracy reference. Pronunciada itself states scoring needs a transcript **[D]**.
- **Allowed variants** matter for American English: flap `/t/` in *city*, vowel reduction in unstressed syllables, `-ed` allomorphs. The lexicon/alignment layer encodes variants so normal connected-speech processes are not scored as errors (Pronunciada's lattice does this via dictionaries + language rules **[D]**; Engclaw instead compares against `espeak-ng` phones + a Kokoro reference with DTW **[D]** — our design does not use a TTS-reference DTW in v1 because alignment-to-text is cheaper and accent-parameterisable).
- **Calibration:** Pronunciada outputs acceptance probabilities calibrated against human ratings **[D]**. Our Rust layer maps those to UI states with thresholds tuned on the user's own benchmark corpus (Section 6), not on upstream demo thresholds.

## 3. GOP and posterior-based scoring (the fallback path)

If Spike S3 (Pronunciada on Android) fails, the fallback computes Goodness of Pronunciation from ZIPA-small CTC posteriors:

```
GOP(p) = log P(p | acoustics, alignment span) − max_q log P(q | acoustics, alignment span)
```

with per-phone normalization constants fitted on the user corpus. This is the classical approach (wav2vec2-phone GOP systems and OpenPronounce-style pipelines follow this family **[D: https://github.com/Halleck45/OpenPronounce]**). It is fully implementable in Rust + ONNX ZIPA-small-int8, at expected lower accuracy than Pronunciada's judge network — quantified in benchmarks before any claim is made.

## 4. What is ML vs deterministic DSP

| Feature | Method | Notes |
|---|---|---|
| Phone identity / substitution / deletion | ML (ZIPA posteriors via Pronunciada) | Core scorer |
| Word accuracy | ML (calibrated aggregation) | — |
| Lexical stress placement | Lexicon (reference) + ML/DSP evidence (duration/intensity/F0) | Report only above confidence floor |
| Sentence stress / prominence | DSP (energy/F0/duration prominence) + reference expectation | Descriptive, not graded harshly |
| Intonation contour | DSP F0 extraction (autocorrelation/YIN-class, pure Rust) vs expected contour class (statement fall, question rise) | Curve display + coarse class match |
| Speech rate, articulation rate | DSP (syllable nuclei counting on energy/F0) | Compare to TTS reference rate band |
| Pauses (count, placement, duration), filled pauses | DSP/VAD segmentation | Placement vs syntax is heuristic — labelled as such |
| Rhythm (stress-timing approximation) | DSP inter-stress intervals | Descriptive only in v1 |

This split mirrors the investigated systems: Engclaw draws pitch/energy curves from DSP alongside ML phone scoring **[D]**; Mimora adds prosody (pitch+energy) to its phoneme/acoustic scores **[D]**.

## 5. Accent analysis (en-US now, en-GB later)

- **Reference-based, not classifier-based:** scoring is always against the *selected target profile's* phoneme inventory — rhotic en-US (pronouncing post-vocalic `/r/`) vs non-rhotic en-GB. The same audio legitimately scores differently under the two profiles; the UI says so.
- **Vowel/consonant differences** surface as per-phone substitutions (e.g. `/æ/` vs `/ɑ/` in *cat/cot* contexts) via the phone posteriors — no separate accent model needed for coaching feedback.
- **No accent verdict** ("you sound British") is produced in v1/v1.x. Cross-profile score deltas are shown descriptively if the user runs both profiles. A learned accent classifier is a later, separately-validated feature.

## 6. Validation requirement (no claim without recordings)

Pronunciation accuracy claims require the benchmark in `TESTING_AND_ACCEPTANCE.md`: the user's own recordings across a phoneme-balanced script set + free-speech samples, human-rated blind, scored by correlation/agreement with the engine. Upstream numbers (Pronunciada's 163-comparison study **[MU]**, Engclaw's speechocean762-fitted head **[D]**) justify *trying* the engine; they do not transfer automatically to this user, microphone, or Android SoC.

## 7. Latency posture

Pronunciada reports 43 ms/sentence median on M3 Pro CPU and (earlier version) 84 ms on iPhone 17 Pro Max **[MU upstream]**. On target-class Android the budget is **<500 ms per typical utterance** **[A]**, enforced by timeout-degradation in the conversation manager (Section 4 of `SYSTEM_ARCHITECTURE.md`). ZIPA-small fallback is expected to be faster but less accurate **[E]**.
