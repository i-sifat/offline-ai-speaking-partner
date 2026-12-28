# Offline AI Speaking Partner
 
Practise spoken English with an AI that runs on your own PC. Talk or type, and it answers in text and voice.
 
Tested and tuned on the **AMD RX 580 (Polaris)** with Vulkan. After the first model download, it works without internet.
 
## Highlights (RX 580 2048SP 8 GB)
 
| What | Result |
|---|---|
| Default chat model (Gemma 4 E2B) | 45.8 tokens/sec in the app, 62.2 in `llama-bench` |
| GPU against CPU (same model, `llama-bench`) | About 4.6 times faster on GPU |
| Default voice (Supertonic 3) | About 16 times faster than real time |
| Speech to text (Moonshine Small) | 3.9% word error rate in a small test |
 
## Features
 
| Feature | What you can do |
|---|---|
| Voice chat | Speak and hear the reply |
| Type to talk | Type when you don't want to speak |
| Offline | Your chat stays on your PC |
| Model choice | Gemma E2B, Gemma E4B or Qwen3.5 4B (window app) |
| Voice choice | Pick a voice model and voice, and preview it |
| GPU or CPU | Switch between Vulkan and CPU |
| Replay and save | Play a reply again or save it as audio |
| History | Reopen old chats or export them as text |
| Safe download | Model files are checked before use |
 
## Chat model speed
 
Answer speed in tokens per second (a token is a small piece of a word). Higher is better.
 
| Model (Q4_K_M) | RX 580 | Ryzen 7 3700X CPU | In the app |
|---|---|---|---|
| Gemma 4 E2B | 62.2 | 13.6 | Default |
| Gemma 4 E4B | 36.4 | 7.9 | Yes |
| Qwen3.5 4B | 37.7 | 9.9 | Yes |
| Qwen2.5 1.5B | 95.3 | 27.7 | Tested only |
| Qwen3.5 2B | 80.1 | 20.6 | Tested only |
| Llama 3.2 3B | 54.4 | 12.8 | Tested only |
| Qwen3.5 9B | 23.3 | 5.9 | Tested only |
 
## Voice speed
 
How many times faster than real time. Above 1 means speech is made faster than it plays.
 
| Voice model | RX 580 | CPU | Note |
|---|---|---|---|
| Supertonic 3 | 16x | 4.9x | Default |
| Phonon 40M | 15x | 4.9x | Non-commercial licence |
| PocketTTS English | 14x | 3.8x | |
| MOSS-TTS-Nano | 6.6x | 4.0x | |
| Qwen3-TTS 1.7B | 1.8x | 0.46x | |
| Breeze TTS 2 | 0.98x | 0.33x | Check licence |
| OmniVoice | 0.86x | 0.14x | |
| Chatterbox Turbo | 0.85x | 0.34x | |
 
Test PC: Ryzen 7 3700X, RX 580 2048SP 8 GB, 23 GB RAM, Linux. Your speed may be different. The speech-to-text test used only 3 clear audio clips.
 
## Build and run
 
You need these Linux packages: `cmake`, `pkg-config`, `libclang-dev`, `libvulkan-dev`, `glslc`, `spirv-headers`, `libasound2-dev`, `libwayland-dev`, `libxkbcommon-dev`, `libfontconfig1-dev`.
 
```sh
cargo build --release -p speaking-partner-desktop --features audiocpp,gpu,mic,gui
```
 
Also put the `libaudiocpp` library (audio.cpp v0.9.9) in a `lib/` folder beside the program.
 
```sh
speaking-partner-desktop models download   # first time, about 3.4 GiB
speaking-partner-desktop gui               # window app
speaking-partner-desktop loop --source mic # terminal chat
```
 
No GPU? Add `--backend cpu --llm-backend cpu`.
 
## Not ready yet
 
* No benchmark test inside the app.
* No automatic switch to CPU if Vulkan fails.
* No pronunciation score.
* No echo cancellation, so use headphones.
* Windows build is not recorded as tested on a real PC.
* Other graphics cards are not tested.
 
## More
 
* [Audit report](docs/audit/AUDIT_REPORT.md)
* [RX 580 Vulkan notes](docs/RX580_VULKAN_COMPATIBILITY.md)
* [Voice model survey](docs/TTS_CANDIDATE_SURVEY.md)
* [All documents](docs/)
 
