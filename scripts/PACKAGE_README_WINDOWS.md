# Speaking Partner — offline AI English speaking partner (Windows)

A fully offline conversational English practice partner. No account,
no telemetry. The app itself is offline; the **one-time model
download** below needs internet once.

## First run (one-time model download, ~3.4 GiB)

    speaking-partner-desktop.exe models download
    speaking-partner-desktop.exe models list
    speaking-partner-desktop.exe models verify

Or open the GUI (`speaking-partner-desktop.exe gui`), tap **Voices**,
then **Download default voices**. Every file is verified by
SHA-256 against the pinned catalog before it is used.

## Run

    speaking-partner-desktop.exe gui
    speaking-partner-desktop.exe loop --source mic
    speaking-partner-desktop.exe voices

## System requirements

- Windows 10/11 x64. **No Python, Rust, or compilers needed** — this
  is a single native executable plus the DLLs sitting beside it.
- GPU inference (TTS/ASR via audio.cpp Vulkan, LLM via llama.cpp
  Vulkan) needs a Vulkan 1.1+ driver (AMD/NVIDIA/Intel). Tuned and
  tested on AMD Polaris (RX 580 8 GiB): KV cache defaults to Q8_0,
  threads default to the measured generation sweet spot. Override
  with `SPEAKING_PARTNER_KV_CACHE=f16|q4_0`.
- Microphone + speakers/headphones.

## Offline guarantees

After the one-time download, no network is used at runtime.

## Licenses

App: Apache-2.0 (LICENSES/). Model files keep their upstream
licenses, shown by `models list` per file.
