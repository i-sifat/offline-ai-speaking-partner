# Offline AI Speaking Partner

An app for practising spoken English with a local AI. You speak, it writes down your words, gives a reply and reads the reply aloud. Everything runs on your own PC. Internet is needed only once, to download the models.

The main target is running local models on an **AMD RX 580 using Vulkan**.

It is still under development. Please read **Current problems** before you try it.

The desktop window (`gui`) has a dark voice-first layout: a reactive
orb, a live waveform, a transcript panel, and a settings sidebar
(models, voices, devices, performance, downloads, history).

## How it works

Microphone or WAV file → speech to text (Moonshine) → language model (llama.cpp) → text to speech (audio.cpp) → speaker or WAV file.

## Current status

| Feature | Status |
|---|---|
| One turn from a WAV file (`file`) | Implemented |
| Conversation loop in terminal (`loop`) | Implemented |
| Window app (`gui`) | Implemented (orb, waveform, transcript, settings sidebar) |
| Model download with size and SHA-256 check | Implemented |
| Choice of TTS model and voice | Implemented |
| Choice of language model | Not implemented. The app always loads Gemma 4 E2B |
| Vulkan GPU or CPU | You select it yourself (`--backend`, `--llm-backend`) |
| Automatic fallback to CPU | Not implemented |
| Pronunciation checking | Prosody runs; the scoring adapter is pending |
| Saving chat history | Implemented in the GUI (export TXT, reopen from History) |

## Benchmarks

Test PC: **Ryzen 7 3700X, RX 580 2048SP 8 GB** (not the 2304SP card), 23 GB RAM, Linux, Mesa RADV.

These numbers come from the files in `benchmark-results/`. They were recorded before and not run again during the latest review.

### Language models

Measured with `llama-bench` (512 prompt tokens, 128 generated, 5 runs). CPU uses 4 threads. **Prefill** means reading the prompt. **Decode** means writing the answer. Speed inside the app is lower than in `llama-bench`.

| Model | Quantization | Backend | Hardware | Tokens/sec (prefill / decode) | Status |
|---|---|---|---|---|---|
| Gemma 4 E2B-it | Q4_K_M | Vulkan | RX 580 | 1708 / 62.2 | App default |
| Gemma 4 E2B-it | Q4_K_M | CPU | 3700X | 288 / 13.6 | App default on CPU |
| Gemma 4 E4B-it | Q4_K_M | Vulkan | RX 580 | 468 / 36.4 | Can download, app cannot select it |
| Gemma 4 E4B-it | Q4_K_M | CPU | 3700X | 78 / 7.9 | Same as above |
| Qwen3.5-4B | Q4_K_M | Vulkan | RX 580 | 319 / 37.7 | Can download, app cannot select it |
| Qwen3.5-4B | Q4_K_M | CPU | 3700X | 52 / 9.9 | Same as above |
| Qwen3.5-2B | Q4_K_M | Vulkan | RX 580 | 827 / 80.1 | Tested only |
| Qwen3.5-2B | Q4_K_M | CPU | 3700X | 130 / 20.6 | Tested only |
| Qwen2.5-1.5B | Q4_K_M | Vulkan | RX 580 | 861 / 95.3 | Tested only |
| Qwen2.5-1.5B | Q4_K_M | CPU | 3700X | 144 / 27.7 | Tested only |
| Llama 3.2 3B | Q4_K_M | Vulkan | RX 580 | 411 / 54.4 | Tested only |
| Llama 3.2 3B | Q4_K_M | CPU | 3700X | 69 / 12.8 | Tested only |
| Qwen3.5-9B | Q4_K_M | Vulkan | RX 580 | 175 / 23.3 | Tested only |
| Qwen3.5-9B | Q4_K_M | CPU | 3700X | 28 / 5.9 | Tested only |

For Gemma 4 E2B inside the app, `docs/IMPLEMENTATION_STATUS.md` reports 45.8 tokens/sec on Vulkan and about 17 on CPU. No raw log is saved for these.

### Memory use

| Run | Peak RAM | Extra VRAM |
|---|---|---|
| Qwen3.5-2B, CPU | 4960 MB | 6 MB |
| Qwen3.5-2B, Vulkan | 1397 MB | 4609 MB |
| Qwen2.5-1.5B, Vulkan | 1202 MB | 1958 MB |

VRAM use can be much bigger than the model file. Memory use of Gemma 4, and of all three models (speech, language, voice) loaded together, is **not measured**.

### Text to speech

RTF = time taken to make the audio ÷ length of the audio. Lower is better. Below 1.0 means faster than real time. Model loading time is not included.

| Model (all Q8_0 unless written) | RTF Vulkan | RTF CPU | Note |
|---|---|---|---|
| Supertonic 3 (default) | 0.060 | 0.205 | |
| Phonon 40M | 0.066 | 0.203 | Non-commercial licence |
| PocketTTS English | 0.069 | 0.262 | |
| MOSS-TTS-Nano | 0.152 | 0.252 | |
| Qwen3-TTS 1.7B | 0.569 | 2.19 | |
| Breeze TTS 2 (Q4_0) | 1.02 | 3.03 | Check licence |
| OmniVoice | 1.16 | 6.91 | |
| Chatterbox Turbo | 1.17 | 2.93 | |
| Qwen3-TTS 0.6B clone | 2.70* | Not benchmarked | *Includes loading, so do not compare. The app gives no reference voice for cloning |

### Speech to text

Moonshine Streaming Small Q8 on Vulkan: word error rate 3.9%, 0.31–0.52 s per file including loading. This was only 3 clean clips (77 words), so real speech with an accent may give a different result.

## Build

Linux packages needed: `cmake`, `pkg-config`, `libclang-dev`, `libvulkan-dev`, `glslc`, `spirv-headers`, `libasound2-dev`, `libwayland-dev`, `libxkbcommon-dev`, `libfontconfig1-dev`.

```sh
cargo test
cargo build --release -p speaking-partner-desktop --features audiocpp,gpu,mic,gui
```

You also need the `libaudiocpp` library (audio.cpp v0.9.9). Put it in a `lib/` folder beside the program, or set `AUDIOCPP_LIB_PATH`.

## Use

```sh
speaking-partner-desktop models download        # default set, about 3.4 GiB
speaking-partner-desktop models verify
speaking-partner-desktop voices
speaking-partner-desktop file input.wav         # 16-bit PCM WAV
speaking-partner-desktop loop --source mic
speaking-partner-desktop file input.wav --backend cpu --llm-backend cpu
```

Use headphones. There is no echo cancellation.

## Current problems

- Windows package build still fails in CI at the final link stage
  (undefined `ggml_*` symbols when relinking the cross build). The
  MinGW compile of `ggml-cpu.c` itself passes with the shim in
  `scripts/package-windows.sh` (from `docs/audit/P0-7-windows-mingw.patch`
  of the December 2026 audit). No Windows test result is recorded yet.
- `--llm-backend vulkan` on a build without the `gpu` feature runs on CPU without telling you.
- There is no `LICENSE` file in the repository, although `Cargo.toml` says Apache-2.0. Model files have their own licences.
- Settings include the selected TTS model/voice and backend, but the
  LLM is always Gemma 4 E2B and there is no automatic CPU fallback
  if Vulkan initialization fails.

Full details and fix plan: [`docs/audit/AUDIT_REPORT.md`](docs/audit/AUDIT_REPORT.md).

## More documents

- [Implementation status](docs/IMPLEMENTATION_STATUS.md)
- [Final model decision](docs/FINAL_MODEL_AND_RUNTIME_DECISION.md)
- [RX 580 Vulkan notes](docs/RX580_VULKAN_COMPATIBILITY.md)
- [TTS survey](docs/TTS_CANDIDATE_SURVEY.md)
- [All other documents](docs/)
- [Old research proposal](docs/RESEARCH_PROPOSAL.md)
