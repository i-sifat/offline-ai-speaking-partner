# Testing & Acceptance

Measurable criteria only. "Works well" is not a criterion; every row is pass/fail with a recorded method. Latency/memory figures are measured on the named target devices and stored with raw logs in `tests/corpus/results/`.

## 1. Acceptance criteria

| # | Criterion | Method | Pass threshold |
|---|---|---|---|
| A1 | **Complete offline operation** | Airplane mode, fresh install, full session (listen→reply→score→summary); plus static audit: no `INTERNET` permission (Android) / no network calls in shipped code paths | Session completes; zero network syscalls observed; manifest assertion in CI |
| A2 | **No runtime downloads** | Grep/CI audit of shipped artefacts for download code paths; import-model flow uses file picker only | No model-fetch code paths; imported files verified by hash |
| A3 | **Model swapping** | Swap LLM (bundled↔imported GGUF), ASR (Moonshine↔whisper fallback where imported), TTS voice (en-US↔en-GB voice) without reinstall/rebuild | New model active in-session after validation; old model unloaded; settings persist across restart |
| A4 | **Desktop conversation latency** | Scripted 20-turn conversation, end-of-speech→first-reply-audio timed | Median <2.0 s on reference desktop [A] |
| A5 | **Android conversation latency** | Same script on target phone (named SoC/RAM/Android version) | Median <2.5 s; p90 <4 s [A] |
| A6 | **30-minute Android stability** | Continuous conversation soak, screen-on and screen-off halves | No crash/OOM/kill; completed 30 min; thermal curve + tok/s decay recorded |
| A7 | **Memory usage** | PSS sampling (Android `dumpsys`/profiler; desktop `/proc`/Activity Monitor) per mode | Within `RESOURCE_BUDGET.md` §3 bands; no monotonic leak over soak ([E] bands replaced by measured) |
| A8 | **Thermal stability** | Device skin/battery temperature + SoC thermal zones during A6 | No thermal shutdown; throttling characterised and disclosed |
| A9 | **Battery consumption** | `batterystats` mAh over A6 | Measured and published (no pre-set pass number — recorded as the product's real cost) |
| A10 | **ASR accuracy** | WER on user corpus (scripted + free), per engine profile | Reported per profile; Moonshine-vs-whisper decision evidenced, not asserted |
| A11 | **Pronunciation scoring precision** | Blind human ratings vs engine (Section 2) | Pre-registered metrics met or claims reduced to match (Section 2.3) |
| A12 | **TTS intelligibility** | 50-sentence comprehension check: listener (or ASR round-trip WER as proxy + human spot-check) transcribes Kokoro output | ≥95% word intelligibility on clean sentences [A]; round-trip WER reported |
| A13 | **Background reliability** | 20 scheduled invitations over 3 days on target device; boot-reschedule test; airplane-mode-invariant | ≥18/20 delivered (OEM killer variance documented); post-boot reschedule works |
| A14 | **Installation footprint** | Measured artefact + installed sizes vs manifest arithmetic | Within ±10% of `RESOURCE_BUDGET.md` §2 or budget revised with reason |
| A15 | **Startup time** | Cold start to listening-ready (warm models, and cold models) | Cold <5 s, warm <1.5 s on target hardware [A] |
| A16 | **Crash safety** | Kill mid-turn (process kill during LLM/TTS/scoring) | Restart recovers to consistent state; ≤1 turn lost |

## 2. Pronunciation benchmark protocol (the user's own voice)

### 2.1 Corpus

- **Speakers:** primarily the intended user (the product is personal); optionally 2–3 additional speakers for generality checks (claims still scoped to tested speakers).
- **Scripted set:** ~120 sentences, phoneme-balanced for en-US, deliberately targeting known L1-interference risks for Bengali speakers (e.g. `/θ–ð/` vs `/t–d/`, `/v–w–b/`, `/æ–e/`, `/z–ʒ/`, final consonant clusters, `-ed` allomorphs, stress-shift pairs like *REcord/reCORD*) — final list built with the user, recorded on the actual target devices/mics.
- **Free set:** ~30 spontaneous answers (30–60 s each) transcribed by a human (ground-truth intended text), rated per word.
- **Ground truth:** two human raters (blind to engine scores) mark per-word accept/reject and flag the differing phone; disagreements adjudicated; inter-rater agreement reported (Cohen's κ).

### 2.2 Metrics

- Per-phoneme precision/recall/F1 for "error flagged" vs human flags.
- Word-level agreement (% words where engine accept/reject == human).
- Sentence-score correlation (Spearman) vs mean human rating.
- Calibration curve: engine probability bins vs empirical human-acceptance rate (Pronunciada outputs probabilities [D] — verify they are calibrated *for this user*, else fit isotonic/Platt mapping in Rust).
- Stratify by mode: drill (known text) vs free (ASR-derived text) — free-mode metrics will be lower (R12); published separately, never blended.

### 2.3 Claims discipline

- Thresholds are pre-registered before scoring the corpus (target: word-level agreement ≥80% in drill mode [A]; if missed, the shipped UI copy and correction policy are weakened to match measured precision — e.g. "possible issue, listen & compare" instead of assertive verdicts).
- Upstream results (Pronunciada's 163-comparison learner study [MU]; Engclaw's speechocean762-fitted head [D]) are cited as prior evidence only, never as this product's measured accuracy.

## 3. Test layers

| Layer | What | Where |
|---|---|---|
| Unit | Core state machine, correction policy, prosody DSP (synthetic signals), manifest validation | `tests/core` (fake engines) |
| Golden | Fixed audio fixtures → expected transcripts/scores envelopes (regression on engine updates) | `tests/golden` |
| Instrumented | Android permissions/FGS/alarms/audio-focus flows (API 26/31/34/35 matrix) | `tests/android` |
| On-device benchmarks | S1–S3 harnesses → Phase 6 acceptance (A4–A9, A15) | `benches/` + scripts, raw logs kept |
| Human benchmark | Section 2 protocol | `tests/corpus` (excluded from app packages) |
| Static audits | No-`INTERNET` manifest check, no-download-code grep, licence-manifest completeness, model-hash CI | `.github/workflows` |

## 4. Regression discipline

Any engine/model version change (sherpa-onnx pin bump, Moonshine checkpoint, Kokoro file, Pronunciada/ZIPA weights, GGUF default) re-runs: golden audio set, WER spot-check, pronunciation corpus subset, latency spot-check. Manifest hash changes without corpus re-validation are CI-blocked.
