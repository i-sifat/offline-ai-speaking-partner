# Risk Register

Likelihood/Impact: L/M/H. Owners are roles in a solo/small-team project (Architect = author).

| # | Risk | L | I | Evidence / trigger | Mitigation | Contingency / migration |
|---|---|---|---|---|---|---|
| R1 | Pronunciada has no maintained Kotlin/Android path; integration stalls | H | H | Only Python/C++/WASM documented; iPhone timing MU but no Android binding found [D] | Spike S3 **before** committing Phase 4; budget fallback time | ZIPA-small ONNX + Rust GOP scorer (ADR-007 fallback) behind same trait |
| R2 | Moonshine WER too high on user's accented English → garbage transcripts → garbage scoring/LLM turns | M | H | Moonshine optimised for speed over max accuracy [D]; Engclaw uses it display-only [D] | S1 benchmark on user's recordings; confidence gating; context repair | whisper.cpp base/small fallback profile (ADR-006); Zipformer streaming alternative in sherpa |
| R3 | 1.5B LLM conversation quality inadequate (repetition, drift) | M | M | Small-model class limits; community tok/s ≠ quality [E] | S2 quality check with real conversation scripts; system-prompt + sampling controls | Importable 3B on Android (RAM-gated), profiles per device |
| R4 | RAM ceiling on 8 GB Android when ASR+LLM+TTS+Pronunciada resident | M | H | Sum of [E] residencies ≈2.5–3.5 GB vs per-app limits (RESOURCE_BUDGET §3) | Lazy load/unload policy; scoring transient only; mmap LLM | 0.5B profile; score-after-reply scheduling; reduce ctx |
| R5 | Thermal throttling over 30-min sessions degrades tok/s below usable | M | M | Continuous CPU LLM inference on phones throttles [E] | Thread caps, thermal backoff ladder, audio-only mode | Session-length guidance; GPU/NPU offload where available |
| R6 | Android background restrictions / OEM battery killers break invitations or mic FGS | H | M | Typed-FGS + bg-start rules API 31–35 [D]; OEM killers notorious | Design within rules (ADR-010); exemption UX; honest copy | Degrade to in-app reminders; desktop-companion invitations |
| R7 | sherpa-onnx version/model licence landmines (non-Apache conversions) | M | M | Release notes warn some models not Apache-2.0 [D] | Pin version + per-model licence manifest; CI licence check | Swap affected model components (trait isolation) |
| R8 | ZIPA non-commercial variants contaminate the model supply chain | L | H | `ns` variants CC BY-NC-SA [D] | Allow-list only CC BY 4.0 checkpoints by hash | n/a — exclusion enforced in manifest review |
| R9 | UniFFI async/callback friction; `.so` loading/name pitfalls | M | M | Documented loader-name failure mode [D] | Tiny UniFFI surface; turn-level (not stream-level) calls | Collapse to hand JNI for same functions (ADR-003) |
| R10 | llama.cpp NDK build maintenance burden (backends, ABI matrix) | M | M | Many backends (CPU/GPU/NPU) [D] | CPU-first; pinned commit; CI build per ABI | Maintainable AAR wrapper fallback (ADR-004) |
| R11 | Small-community upstream risk (Pronunciada/ZIPA/sherpa-model authors) | M | M | <100 stars on niche projects [D] | Vendor pinned weights+hashes; trait isolation; no runtime fetch | Fallback paths per ADR-005/006/007 |
| R12 | ASR-error propagation makes free-speech scoring misleading | H | M | Scoring needs transcript [D]; ASR≠intended text | Drill mode as accuracy reference; confidence-weighted feedback; UI honesty | Restrict strong claims to drill + high-confidence turns |
| R13 | Installation size (~1.5 GB Android) deters sideload/update | M | L | Arithmetic on [D] sizes | Publish size upfront; 0.5B min profile; no duplicate copies | Split-profile distribution (feature delivery = download = forbidden… so: separate minimal APK artefact) |
| R14 | Kokoro prosody monotony undermines "natural companion" feel | M | L | Sentence-TTS, no emotion control [D] | Sentence chunking with varied phrasing via LLM punctuation; speed control | Piper/expressive model later behind TTS trait |
| R15 | Lexicon/G2P licence (CMUdict-derived data) mishandled | L | M | Dictionary licences propagate (cf. Pronunciada CC BY-SA dicts [D]) | Record licence in `models/licenses/` before shipping; prefer permissively-licensed subset | espeak-ng-generated reference phones (GPL — check!) or build own G2P rules |
| R16 | Barge-in self-triggering (TTS heard by mic) | M | M | Acoustic feedback without good AEC [E] | AEC enablement, VAD+energy gating, headset guidance [A] | Push-to-talk mode toggle (no open mic during playback) |

## Top-3 project-killers (watch list)

1. **R1 (Pronunciada Android)** — decided by Spike S3 with a pre-built fallback; do not start Phase 4 UI around Pronunciada-specific APIs.
2. **R2 (Moonshine accuracy on this user)** — decided by Spike S1 on real recordings, not vendor WER tables.
3. **R4+R5 (RAM/thermal envelope)** — decided by S1/S2 measurements on the actual target phone; profile definitions follow measurements, not vice versa.
