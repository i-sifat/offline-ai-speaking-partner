# Speaking Partner — offline AI English speaking partner (Linux)

A fully offline conversational English practice partner with a
pronunciation-coach design: speak naturally, get a spoken reply, and
(once the Phase 4 scorer lands) quiet corrections after each reply.
No account, no telemetry. The app itself is offline; the **one-time
model download** below needs internet once.

## First run (one-time model download, ~3.4 GiB)

    ./speaking-partner-desktop models download     # minimal set
    ./speaking-partner-desktop models list         # see all sets
    ./speaking-partner-desktop models verify       # check files

Or open the GUI (`./speaking-partner-desktop gui`), tap **Voices**,
then **Download default voices**. Every file is verified by
SHA-256 against the pinned catalog before it is used; a corrupt
download is discarded automatically.

## Run

    ./speaking-partner-desktop gui                 # minimal orb UI
    ./speaking-partner-desktop loop --source mic   # CLI conversation
    ./speaking-partner-desktop voices              # TTS profiles/TTS voices

## System requirements

- Linux x86_64, ~4 GiB free RAM for the default profile (more with
  the optional 4B/9B-class LLMs), ~4 GiB disk for the minimal models.
- For GPU inference: a Vulkan 1.1+ driver (`libvulkan.so.1`, e.g.
  Mesa RADV). Tuned and tested on AMD Polaris (RX 580 8 GiB):
  KV cache defaults to Q8_0 (half the KV RAM of F16), `RADV_PERFTEST=nogttspill`
  is set automatically if unset (stops silent VRAM->system-memory
  spill collapse), threads default to the measured generation sweet
  spot. Override with `SPEAKING_PARTNER_KV_CACHE=f16|q4_0`,
  `GGML_VK_VISIBLE_DEVICES=<n>` to pick a specific GPU.
- Microphone + speakers/headphones for conversation (headphones
  give clean barge-in).

## Offline guarantees

After the one-time download, no network is used at runtime: models
run locally (llama.cpp for the LLM, audio.cpp GGUF for ASR/TTS),
there is no telemetry and no usage reporting.

## Licenses

The app is Apache-2.0 (see LICENSES/). Model files keep their own
upstream licenses, shown by `models list` per file (e.g. Gemma
Apache-2.0, Supertonic BigScience OpenRAIL-M, Pocket CC BY 4.0,
Phonon CC BY-NC 4.0 — personal/research only). Check each file's
license before commercial use.
