# Desktop Implementation

Rust desktop application reusing the shared core. Linux first (development platform), Windows/macOS packaging following the same core — the three-platform release shape Engclaw proves users expect **[D: https://github.com/pikann/engclaw]**, without Electron.

## 1. Shape

| Layer | Choice | Rationale |
|---|---|---|
| Core | Same Rust `core` crate as Android | One conversation/scoring/registry implementation |
| Engines | sherpa-onnx via Rust/C-API bindings; llama.cpp via Rust bindings; `ort` crate for Pronunciada/ZIPA | In-process, same models/manifests as Android (larger default LLM) |
| Audio | `cpal` capture/playback; device enumeration; 16 kHz mono f32 normalization at the edge | Cross-platform, no OS audio server dependency beyond the platform's own stack |
| GUI | **Decide by spike:** `egui` (immediate mode, single binary, no webview) vs `iced` (retained, widget-rich) vs Tauri (webview — **rejected**: reintroduces a JS web stack for marginal gain) | Smallest reliable surface wins; conversation UI is mostly text + buttons + waveform, not a document editor |
| Background | Optional `--daemon` mode: same binary, headless core host + scheduler + tray/notification; GUI attaches to it locally (in-process channels, no network socket) | Scheduled invitations on desktop without a server process |

## 2. Background operation (desktop)

- **Scheduler:** core-owned reminder store (SQLite) polled by a timer thread; fires OS notifications (Linux: D-Bus notifications via `notify-rust`; Windows: toast via platform APIs; macOS: `UNUserNotificationCenter` via bindings) **[A — per-OS crates verified in spike]**. Notification click → raise/focus window + start session.
- **Autostart:** opt-in only (`.desktop` entry / registry `Run` key / LaunchAgent), off by default, with an in-app toggle. Autostart launches the daemon (no mic access until a session starts).
- **Wake word (desktop, optional):** unlike Android, a desktop daemon *can* listen continuously for a sherpa-onnx KWS wake word while running — but it is opt-in, shows a persistent tray/menubar indicator while listening, and is **off in the default profile** (privacy + CPU). This is the honest desktop/Android asymmetry: desktop permits it, Android (background rules) generally does not.
- **Audio device management:** device selection persisted per-profile; default-device changes mid-session trigger re-open, not a crash; missing mic → specific error state in UI.

## 3. Conversation UX (desktop)

Identical core events as Android (transcript, reply stream, scores, correction chips). Desktop extras: keyboard push-to-talk (hold Space), click-to-replay reference/user audio per word, waveform + F0 curve view (from core prosody DSP), exportable session transcript (local file only).

## 4. Packaging

| Platform | Artefact | Notes |
|---|---|---|
| Linux | `.deb` + AppImage | AppImage bundles native libs + models; `.deb` installs to `/opt` with models under the app dir, user data in `~/.local/share/…` |
| Windows | `.exe` installer (unsigned initially, documented SmartScreen UX like Mimora's) **[D]** | Models + `.dll`s beside the executable or under Program Files payload |
| macOS | `.dmg` (Apple Silicon first; Intel only if engine builds cover it — note Engclaw's Intel-Mac limitation was an `onnxruntime-node` artefact, not inherent to ONNX) **[D]** | Notarisation deferred; documented Gatekeeper steps |

All packages carry the `desktop-default` manifest (bundled 3B-class LLM). No artefact performs update checks or downloads in v1 (manual reinstall = new installer; user SQLite + imported models survive because they live outside the install dir and are detected on upgrade) **[A]**.

## 5. Resource posture

Desktop default target: 8 GB RAM machines comfortable, 4 GB machines degraded-but-working (0.5B/1.5B import profile + aggressive unloading). GPU acceleration (Vulkan/Metal llama.cpp backends, sherpa execution providers) is opportunistic with CPU fallback — never required. Budgets in `RESOURCE_BUDGET.md`.

## 6. Testing hooks

Core-shared tests run once (fake engines). Desktop-specific: audio device absence, notification permission denial (macOS), autostart toggle correctness, daemon↔GUI channel behaviour, installer smoke test in a clean VM/container per platform.
