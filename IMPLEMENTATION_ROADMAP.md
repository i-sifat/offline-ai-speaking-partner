# Implementation Roadmap

Phased, spike-gated. **No phase starts until its gate passes.** Indicative durations assume one focused engineer; spikes are timeboxed — a failed spike triggers the ADR fallback, not schedule slip by assertion.

```mermaid
flowchart LR
    P0["Phase 0<br/>Spikes S1–S3"] --> P1["Phase 1<br/>Rust core + fakes"]
    P1 --> P2["Phase 2<br/>Android shell + sherpa loop"]
    P2 --> P3["Phase 3<br/>llama.cpp conversation"]
    P3 --> P4["Phase 4<br/>Pronunciation scoring"]
    P4 --> P5["Phase 5<br/>Background + desktop"]
    P5 --> P6["Phase 6<br/>Hardening + benchmarks"]
```

## Phase 0 — Engine spikes on real target hardware (gate for everything)

| Spike | Question | Method | Pass criterion | Fail → fallback |
|---|---|---|---|---|
| **S1** sherpa-onnx Android | Moonshine tiny/base streaming + Silero VAD + Kokoro int8 latency/size/RAM on target phone? | Kotlin demo app from upstream AAR; 20 scripted utterances incl. user's accented speech; measure partial latency, WER spot-check, first-audio TTS latency, PSS | ASR final <600 ms budget [A]; WER usable for conversation; TTS first audio <800 ms | Zipformer streaming ASR; whisper.cpp base-q5 as default (ADR-006) |
| **S2** llama.cpp Android | NDK build + GGUF (1.5B Q4_K_M) tok/s, TTFT, 30-min thermal curve? | Build pinned llama.cpp for arm64-v8a; JNI/Kotlin harness; scripted 30-min soak | ≥8 tok/s sustained pre-throttle; thermal behaviour characterised | AAR wrapper (ADR-004); 0.5B default profile |
| **S3** Pronunciada Android | Does the 52 MB model run via ONNX Runtime in Kotlin/JNI and match desktop reference outputs? | Port minimal pipeline (or C++ via JNI); score fixed sample files; diff vs Python reference scores | Scores match reference within tolerance; <500 ms/utterance on target SoC [A] | ZIPA-small + Rust GOP scorer (ADR-007) — Phase 4 rescoped |

**Exit:** ADR-006/007/009 checkpoints finalised with measurements; `RESOURCE_BUDGET.md` [E] rows replaced by [M] (measured here).

## Phase 1 — Rust core with fake engines (~2–3 weeks after spikes)

- Workspace skeleton per `REPOSITORY_STRUCTURE.md`; `core` traits + `ConversationManager` state machine; correction policy; memory truncation; SQLite store; model registry/manifest/validation with fake files.
- UniFFI surface frozen (≤15 turn-level functions); Kotlin stub generated.
- Golden tests: scripted fake-engine conversations (barge-in, empty turn, timeout-degrade).
- **Gate:** `cargo test` green; state machine covers all transitions in `SYSTEM_ARCHITECTURE.md` §4.

## Phase 2 — Android shell: listen → transcribe → speak loop (~3–4 weeks)

- Compose UI (conversation screen), `ConversationService` (microphone FGS), `AudioRecord`/`AudioTrack` path, sherpa adapters (ASR/VAD/TTS) wired to core traits. Text-only LLM stub (canned replies) to isolate speech loop.
- Permissions flows (mic, notifications), airplane-mode verification (no `INTERNET` permission).
- **Gate:** push-to-talk + open-mic conversation with canned replies on target device; latency within S1 ranges.

## Phase 3 — Real conversation via llama.cpp (~3 weeks)

- `LlmEngine` JNI adapter; streaming tokens → sentence queue → Kokoro; barge-in; context/memory policy; model profile selection + Settings → Models (bundled default active).
- **Gate:** 15-min free conversation on target phone; perceived latency <2.5 s typical [A]; no OOM/thermal crash.

## Phase 4 — Pronunciation coaching (~4–5 weeks, longest pole)

- Pronunciation adapter per S3 outcome; en-US lexicon/G2P tables (+licence record); alignment→scores→feedback selection; prosody DSP (F0/rate/pauses); drill mode (target sentence) + free mode; session summary; replay reference/user audio.
- User-corpus benchmark v1: 100+ utterances (phoneme-balanced script + free speech), blind human ratings, engine agreement computed.
- **Gate:** agreement metrics published internally (correlation + per-phone precision/recall); feedback copy calibrated to measured precision (no claims beyond evidence).

## Phase 5 — Background invitations + desktop app (~4 weeks, parallelisable after Phase 3)

- Android: exact-alarm invitations, notification-tap session start, boot reschedule, battery-exemption UX, force-stop honesty copy.
- Desktop: GUI spike decision (egui vs iced), cpal audio, engine adapters (Rust bindings), daemon mode + notifications + opt-in autostart. Same core tests green on desktop.
- **Gate:** invitation→conversation works on Android 12/14/15 emulators + target device; desktop Linux build converses end-to-end offline.

## Phase 6 — Hardening & acceptance (~3 weeks)

- Full acceptance suite (`TESTING_AND_ACCEPTANCE.md`): airplane-mode audit, 30-min Android soak (thermal/RAM/battery measured), model-swap drills, memory-pressure behaviour, install-size verification against manifests.
- Corpus expansion + human-rating round 2; score-threshold retuning; en-GB profile scaffolding (lexicon variant + GB Kokoro voice) — **scoring validation for en-GB deferred** until en-US passes.
- Packaging: signed Android artefact, Linux `.deb`/AppImage, Windows installer; licence screen complete; user guide.
- **Gate:** every acceptance criterion measured and recorded; any miss is a published limitation, not a silent gap.

## Explicitly deferred (post-v1)

Wake-word mode (Android: FGS-bound only; desktop: opt-in daemon), British-accent *validated* scoring, expressive/emotion TTS, diarization/multi-speaker, additional languages, voice cloning, accounts/sync (permanent non-goal), in-app anything-downloads (permanent non-goal).

## Dependencies between phases

S1→Phase 2 engine choices · S2→Phase 3 profile · **S3→Phase 4 scope** · Phase 1 core freeze→Phases 2–5 (parallel shells) · Phase 4 corpus→Phase 6 thresholds. Desktop (Phase 5) must not fork core logic — it consumes Phase 1's crate as-is.
