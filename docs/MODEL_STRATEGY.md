# Model Strategy

## 1. Rules (from the brief, non-negotiable)

1. All **default** models are bundled in the installation package.
2. **No** automatic downloads, no runtime package downloads, no Hugging-Face fetching in-app (the PocketPal/Engclaw/Mimora provisioning model is explicitly rejected).
3. Additional models only by **importing a local file** the user already has (Android SAF file picker / desktop file dialog or drag-and-drop).
4. Desktop and Android may ship different sizes for the same slot.
5. Swapping a model never requires redesigning the app — manifest + engine-slot rebinding only.

## 2. Engine slots and default candidates

| Slot | Default (bundled) | Size evidence | Licence (verify per file) | Alternatives (import-only unless noted) |
|---|---|---|---|---|
| LLM (conversation) | Qwen2.5-1.5B-Instruct GGUF Q4_K_M (Android); 3B-class Q4_K_M (desktop) | 1.5B Q4_K_M file listed 1065.6 MB **[D]**; 3B Q4_K_M ~1.9 GB **[E]** | Qwen2.5: Apache-2.0 (verify checkpoint) **[D]** | 0.5B Q4 (min profile), Gemma/Phi/Llama GGUFs (licences vary — Llama Community Licence constraints must be checked) |
| ASR (streaming) | Moonshine tiny int8 via sherpa-onnx | sherpa quantized bundle file 29,858,559 B in a downstream table **[D]**; full 5-file tiny bundle ~119 MB in another integration **[D]** — pin exact bundle | Moonshine MIT upstream **[D]** | Moonshine base int8; whisper.cpp base/small q5 GGML (fallback slot) |
| VAD | Silero VAD (sherpa-onnx module) | small ONNX, shipped with sherpa **[D]** | upstream Silero licence (verify) | — |
| TTS | Kokoro-82M ONNX int8 via sherpa-onnx | int8 92.4 MB / q8f16 86 MB **[D]**; Engclaw ships ~93 MB **[D]** | Apache-2.0 **[D]** | Kokoro fp16 (163 MB [D], desktop quality); Piper voices (later) |
| Pronunciation | Pronunciada 52 MB model + en adapter(s) + judge 3.9 MB | 52 MB **[D]**; judge 3.9 MB **[D]** | Apache-2.0 code; ZIPA CC BY 4.0; check dictionary licences **[D]** | ZIPA-small ONNX direct (fallback scorer path); ZIPA **NC variants forbidden** |
| Wake word (optional, post-v1) | sherpa-onnx KWS model | bundle-dependent **[E]** | per-model (verify) | — |

## 3. Manifest format (per profile)

`models/manifests/*.json` (checked into git; binaries are not):

```json
{
  "profile": "android-minimal",
  "platform": "android-arm64",
  "models": [
    {
      "slot": "llm",
      "engine": "llama.cpp",
      "file": "qwen2.5-1.5b-instruct-q4_k_m.gguf",
      "bytes": 1065600000,
      "sha256": "<pinned at build>",
      "license": "Apache-2.0",
      "licenseFile": "licenses/Qwen2.5.txt",
      "ramBudgetMB": 1600,
      "notes": "Bundled default. Alternatives importable."
    }
  ]
}
```

- `bytes`/`sha256` are filled when the file is pinned at build time. As of this writing hashes are **unpinned** (`verify-models.sh` reports them; the fetch/pin + CI enforcement is Phase 6 work, not yet implemented — see `REVIEW_REPORT_FOR_CLAUDE.md` finding F7).
- Loaded-model state (memory-mapped vs resident) is runtime-only and never persisted as truth.

## 4. Compatibility validation (on import and on first load)

1. **Structural:** GGUF magic/metadata parse (llama.cpp), ONNX graph loads (ONNX Runtime/sherpa), token/vocab files present for sherpa bundles, pronunciation adapter matches model version.
2. **Integrity:** SHA-256 vs manifest (bundled) or recorded-at-import hash (user files); size sanity vs slot budget.
3. **Capability probe:** 1-second silent/synthetic input through ASR (must return empty, not hallucinate text); 1-token LLM generation; 1-word TTS render. Failure → model marked incompatible with reason shown to user.
4. **Licence record:** bundled models ship licence texts in-app (Settings → Licences); imported models record user-asserted source in the import log (for the user's own records; the app does not police user files but never *ships* an unlicenced one).

## 5. Storage management

- Bundled defaults live in the read-only install payload (APK assets extracted to `filesDir` on first run, or memory-mapped from assets where the engine supports it — llama.cpp mmap from file path is the norm **[D]**).
- Imported models live in app-private storage, inventoried in SQLite (`model_imports`) with size/hash/slot; the Settings screen shows per-model size and a delete action. Low-storage guard: import refused if free space < file size + 256 MB margin **[A]**.
- Cache policy: no duplicate copies (assets extracted once, verified, assets payload remains the install artefact). Unused imported models are deletable; the app never auto-deletes a user import.

## 6. Swapping procedure (user-visible)

Settings → Models → per-slot list (bundled default + imports) → select active → engine unloads old, validates new (Section 4), loads. Active selection persists; profile defaults reset to bundled. No restart required except for sherpa bundle swaps that change native module sets (noted in UI if so) **[A]**.

## 7. Build-time provisioning (the only "download" in the ecosystem)

CI/release scripts fetch pinned files by URL+hash into the package staging area. This is a **build** action requiring network on the build machine; the shipped app contains zero download code paths for models. Audit: no `URL`, `HttpURLConnection`, `reqwest`, or HF client in shipped code for model content (telemetry/update checks are also absent by design — no auto-update checks in v1).

## 8. Accent profiles (model-level view)

- `en-US` (v1): US lexicon/G2P, rhotic reference, Kokoro US voice, Pronunciada `en` adapter **[D]**.
- `en-GB` (later): GB lexicon variant, non-rhotic reference, Kokoro GB voice, same engine with GB reference phonemes. No separate "accent classifier" model in v1/v1.x (see `PRONUNCIATION_ENGINE.md` §5).
- The LLM itself is accent-agnostic; the system prompt + TTS voice + scoring reference carry the accent.
