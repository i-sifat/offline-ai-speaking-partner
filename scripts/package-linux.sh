#!/usr/bin/env bash
# Build the Linux distributable (no model bytes inside).
#
# Contents of dist/speaking-partner-<ver>-linux-x86_64.tar.zst:
#   speaking-partner-desktop          release binary ($ORIGIN/lib rpath)
#   lib/libaudiocpp.so*, libggml*.so* audio.cpp runtime (dlopen'ed)
#   models/                           empty; filled by `models download`
#   README.md, LICENSES/, BUILD_INFO.txt
#
# The binary finds libaudiocpp via its candidate search
# (<exe>/lib/libaudiocpp.so); libaudiocpp finds its ggml deps via a
# patchelf'ed $ORIGIN RUNPATH. No LD_LIBRARY_PATH needed at runtime.
# libvulkan.so.1 remains a system dependency (Mesa/RADV) — see README.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
VERSION="$(grep -m1 '^version' Cargo.toml | sed 's/.*"\(.*\)".*/\1/')"
PKG="speaking-partner-${VERSION}-linux-x86_64"
OUT="$ROOT/dist/$PKG"
PATCHELF="$ROOT/spikes/tools/patchelf/usr/bin/patchelf"
[ -x "$PATCHELF" ] || PATCHELF="$(command -v patchelf || true)"

export PATH="$ROOT/spikes/tools/alsa/usr/bin:$ROOT/spikes/venv/bin:$ROOT/spikes/tools/vulkan-sdk/bin:$HOME/.cargo/bin:$PATH"
export LD_LIBRARY_PATH="$ROOT/spikes/tools/alsa/usr/lib/x86_64-linux-gnu:$ROOT/spikes/audio-cpp/libpkg/libs:$ROOT/target/release:$ROOT/spikes/tools/llvm/usr/lib/x86_64-linux-gnu:$ROOT/spikes/tools/vulkan/usr/lib/x86_64-linux-gnu:${LD_LIBRARY_PATH:-}"
export PKG_CONFIG_PATH="/tmp/opencode/alsa-root/lib/pkgconfig:/tmp/opencode/gui-sysroot/lib/pkgconfig"
export LIBCLANG_PATH="$ROOT/spikes/tools/llvm/usr/lib/llvm-19/lib"
export BINDGEN_EXTRA_CLANG_ARGS="'-I$ROOT/spikes/tools/llvm/usr/lib/llvm-19/lib/clang/19/include'"
export VULKAN_SDK="$ROOT/spikes/tools/vulkan-sdk"
export CMAKE_PREFIX_PATH="$VULKAN_SDK:$ROOT/spikes/tools/vulkan/usr"
export RUSTFLAGS='-C link-arg=-Wl,-rpath,$ORIGIN/lib'

echo "== cargo build --release (audiocpp,gpu,mic,gui)"
cargo build --release -p speaking-partner-desktop --features audiocpp,gpu,mic,gui,tinyasr

echo "== assembling $PKG"
rm -rf "$OUT"
mkdir -p "$OUT/lib" "$OUT/models" "$OUT/LICENSES"
cp target/release/speaking-partner-desktop "$OUT/"
# audio.cpp runtime (dlopen'ed; needs libggml*.so beside it)
cp -P spikes/audio-cpp/libpkg/libs/libaudiocpp.so* "$OUT/lib/"
cp -P spikes/audio-cpp/libpkg/libs/libggml*.so* "$OUT/lib/"
cp spikes/audio-cpp/libpkg/LICENSE "$OUT/LICENSES/audio.cpp-APACHE-2.0.txt"
cp /usr/share/common-licenses/Apache-2.0 "$OUT/LICENSES/workspace-APACHE-2.0.txt" 2>/dev/null || true

# ggml scores the variants it finds and x64 fits every x86_64 cpu,
# so the other eleven builds are just dead weight in the package
find "$OUT/lib" -name 'libggml-cpu-*.so*' ! -name 'libggml-cpu-x64.so*' ! -name 'libggml-cpu-haswell.so*' ! -name 'libggml-cpu-zen4.so*' -delete

# upstream libs ship with symbol tables we don't need at runtime
find "$OUT/lib" -type f -name '*.so*' -exec strip --strip-all {} +

if [ -n "$PATCHELF" ]; then
  "$PATCHELF" --set-rpath '$ORIGIN' "$OUT/lib/libaudiocpp.so"
  echo "patchelf: libaudiocpp.so RUNPATH=\$ORIGIN"
else
  echo "WARNING: patchelf not found; libaudiocpp ggml deps may need LD_LIBRARY_PATH=\$PWD/lib" >&2
fi

cat > "$OUT/models/README-models.txt" <<'TXT'
This folder is empty in the distributable by design.
Run:  ../speaking-partner-desktop models download
(or tap "Download default voices" in the GUI) to fetch the pinned
model files here. Downloads are verified by SHA-256 before use.
After the one-time download the app runs fully offline.
TXT

cat > "$OUT/README.md" <<'MD'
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
MD

{
  echo "package: $PKG"
  echo "built: $(date -u +%FT%TZ)"
  echo "rustc: $(rustc --version)"
  echo "features: audiocpp,gpu(vulkan),mic,gui"
  echo "--- dynamic deps (system libraries NOT bundled) ---"
  ldd "$OUT/speaking-partner-desktop" 2>&1 || true
  echo "--- bundled libs ---"
  ls -l "$OUT/lib"
} > "$OUT/BUILD_INFO.txt"

echo "== tarring"
mkdir -p dist
tar -I 'zstd -19' -cf "dist/$PKG.tar.zst" -C dist "$PKG"
(cd dist && sha256sum "$PKG.tar.zst" > "$PKG.tar.zst.sha256")
ls -lh "dist/$PKG.tar.zst"
echo "== contents (must contain NO model weights)"
tar -t --zstd -f "dist/$PKG.tar.zst" | head -40
if tar -t --zstd -f "dist/$PKG.tar.zst" | grep -E '\.gguf$|\.onnx$|\.safetensors$'; then
  echo "ERROR: model weights leaked into the distributable" >&2
  exit 1
fi
echo "OK: no .gguf/.onnx/.safetensors in package"
