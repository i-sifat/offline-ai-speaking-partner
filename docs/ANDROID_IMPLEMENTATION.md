# Android Implementation

Native Kotlin (Jetpack Compose UI) + UniFFI Rust core + sherpa-onnx AAR + llama.cpp `.so`. No React Native, no Flutter, no WebView shell.

## 1. Modules

| Package | Responsibility |
|---|---|
| `ui/` | Compose screens: conversation (mic button, live transcript, reply text, correction chips), session summary, history, settings (accent profile, correction policy, models, storage), licence viewer |
| `service/` | `ConversationService` (foreground, type `microphone`), invitation scheduling (`AlarmManager` + `BroadcastReceiver`), `BootReceiver` reschedule |
| `audio/` | `AudioRecord` capture (16 kHz mono preferred config, fallback chain), `AudioTrack` playback, `AcousticEchoCanceler`/`NoiseSuppressor` where supported, audio-focus + ducking handling |
| `bridge/` | UniFFI-generated Kotlin bindings + adapters to `engines-android` (sherpa Kotlin API, llama JNI, ONNX Runtime pronunciation) |
| `platform/` | Permission flows, battery-optimisation exemption UX, storage/import (SAF), notification channels |

## 2. Permissions (manifest + runtime)

```xml
<uses-permission android:name="android.permission.RECORD_AUDIO"/>
<uses-permission android:name="android.permission.FOREGROUND_SERVICE"/>
<uses-permission android:name="android.permission.FOREGROUND_SERVICE_MICROPHONE"/>
<uses-permission android:name="android.permission.POST_NOTIFICATIONS"/>
<uses-permission android:name="android.permission.SCHEDULE_EXACT_ALARM"/>
<uses-permission android:name="android.permission.RECEIVE_BOOT_COMPLETED"/>
<!-- NO INTERNET permission in v1: a permission-level guarantee of offline operation -->
```

- `RECORD_AUDIO`: requested at conversation start with rationale; the mic service must not start without it granted.
- `POST_NOTIFICATIONS` (API 33+): requested when the user enables scheduled invitations.
- Exact alarms (API 31+/33+): `SCHEDULE_EXACT_ALARM`/`USE_EXACT_ALARM` according to targetSdk; if denied, fall back to inexact alarms + in-app reminder and tell the user. When the **user themselves** requested the exact alarm, starting the FGS from it is a documented exemption path **[D: https://developer.android.com/develop/background-work/services/fgs/restrictions-bg-start]**.
- **No `INTERNET` permission** — the strongest possible offline guarantee; the OS enforces it. (Build-time model fetching happens outside the app.)

## 3. Foreground microphone service rules (API 34/35 typed services)

- Since Android 14 (API 34) every foreground service must declare a type; `microphone` requires `RECORD_AUDIO` granted **and** `FOREGROUND_SERVICE_MICROPHONE`, plus a visible notification **[D: https://developer.android.com/about/versions/14/changes/fgs-types-required , https://developer.android.com/develop/background-work/services/fgs/service-types]**.
- Background FGS starts are restricted (Android 12+): allowed from visible activity, notification tap, high-priority FCM (not used — no network), boot-completed receivers (narrow cases), and the documented exact-alarm-user-request case above **[D]**. The design therefore starts the service from: (1) in-app button, (2) invitation-notification tap, or (3) user-scheduled exact alarm. It never tries to start a mic service invisibly from background.
- API 35 tightens `dataSync` durations — not applicable; we use only the `microphone` type and stop promptly at session end **[D: https://developer.android.com/develop/background-work/services/fgs/changes]**.
- The service shows an ongoing notification with Stop action; stopping ends the session cleanly (core receives `end_session`).

## 4. Scheduled invitations

```mermaid
flowchart LR
    S["User sets schedule<br/>(in-app)"] --> R["ReminderStore (Rust core SQLite)"]
    R --> A["AlarmManager<br/>exact if granted, else inexact"]
    A --> N["Notification: 'Ready for a chat?'"]
    N -->|tap| F["Start ConversationService<br/>(microphone FGS)"]
    F --> C["Conversation in Rust core"]
```

- Force-stop behaviour: if the user force-stops the app, alarms/services are cancelled by the system until the next launch — the app states this plainly in Settings and re-registers schedules on launch + `BOOT_COMPLETED` **[D, platform behaviour]**.
- OEM battery savers (Xiaomi/Oppo/Vivo/Samsung aggressive killers) are handled with the standard exemption-request UX (`ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS`) plus honest copy that a "restricted" battery profile may delay invitations. This is a platform reality, not a bug to be "solved" with hacks.

## 5. Wake word (post-v1, constrained)

- Only as an opt-in mode **while the microphone FGS is already running** (i.e. during/around an active session the user started), using sherpa-onnx KWS. An always-on, screen-off, reboot-surviving wake word is **not** promised: Android 12+ background mic-start restrictions and FGS-type rules make it unreliable/impossible without violating policy **[D]**. If ever shipped, it ships with battery-cost disclosure and a one-tap disable.

## 6. Audio path

```mermaid
flowchart LR
    M["AudioRecord<br/>48k/16k mono"] --> RS["Resample → 16 kHz f32"]
    RS --> VAD["Silero VAD (sherpa)"]
    VAD --> ASR["Moonshine streaming (sherpa)"]
    ASR --> CORE["Rust core"]
    CORE --> LL["llama.cpp JNI"]
    LL --> TTS["Kokoro (sherpa)"]
    TTS --> AT["AudioTrack"]
    AT -. barge-in: VAD speech .-> CORE
```

- AEC/NS: enable platform effects when the device offers them; always apply VAD gating so TTS playback (even with imperfect AEC) does not self-trigger turns. Headset use is recommended in first-run guidance **[A]**.

## 7. Packaging

- Single APK variant per ABI strategy: `arm64-v8a` only for release (size discipline), `x86_64` for emulator/debug. sherpa-onnx ships per-ABI `.so` in its AAR **[D]**; llama.cpp built for the same ABIs via NDK/CMake (Spike S2).
- Bundled models in `assets/models/` per `android-minimal` manifest; first launch extracts/verifies (SHA-256) to `filesDir/models/`. APK size target: see `RESOURCE_BUDGET.md`.
- minSdk: 26 (Android 8) recommended for platform FGS/notification maturity vs reach; **targetSdk: latest stable** (typed-FGS compliance is mandatory there anyway). Emulator testing covers API 26/31/34/35 permission flows.

## 8. Memory/thermal behaviour

- `ComponentCallbacks2.onTrimMemory`: unload pronunciation model → truncate LLM context → drop TTS cache, in that order.
- 30-minute conversation thermal soak is an acceptance gate (`TESTING_AND_ACCEPTANCE.md`); CPU-first llama.cpp inference with thread-count capped by `availableProcessors` heuristic + thermal-state backoff **[A]**.

## 9. Testing hooks

Instrumented tests: permission-denied flows, FGS start/stop from each entry point, exact-alarm fallback, boot reschedule, airplane-mode full-session (no `INTERNET` permission makes network failure structural, verified by manifest assertion in CI).
