#!/usr/bin/env bash
# Build the Windows distributable (no model bytes inside) by
# cross-compiling from Linux with MinGW-w64 (x86_64-pc-windows-gnu).
#
# Contents of dist/speaking-partner-<ver>-windows-x64.zip:
#   speaking-partner-desktop.exe      crt-static release binary
#   audiocpp.dll, ggml*.dll           audio.cpp runtime (v0.9.9
#                                     portable Vulkan package, flat
#                                     beside the exe: LoadLibrary by
#                                     full path + DLL search finds deps)
#   msvcp140*.dll, vcruntime140*.dll,
#   vcomp140.dll                      MSVC runtime for audiocpp.dll
#   sherpa-onnx-*.dll, onnxruntime*.dll  legacy sherpa runtime
#   models/                           empty; filled by `models download`
#   README.md, LICENSES/, BUILD_INFO.txt (incl. PE import table)
#
# NOT bundled (from the GPU driver / Windows itself): vulkan-1.dll
# loader, d3d12/dxgi system DLLs. MinGW runtime is statically linked
# (crt-static), so no libstdc++/libgcc DLLs are needed either.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
VERSION="$(grep -m1 '^version' Cargo.toml | sed 's/.*"\(.*\)".*/\1/')"
PKG="speaking-partner-${VERSION}-windows-x64"
OUT="$ROOT/dist/$PKG"
MINGW_BIN="$ROOT/spikes/tools/mingw/usr/bin"
LINKBIN="/tmp/opencode/mingw-bin"
SDK_TAG="v0.9.9"

# --- 1. no-space symlink bin dir for MinGW tools -------------------
# (gcc driver finds cc1/as/ld relative to its own path; plain names
#  `as`/`ld` must resolve to MinGW's, and host tools must keep
#  resolving to /usr/bin — hence B comes before system dirs in PATH
#  but contains only prefixed tool names, plus LINKBIN symlinks.)
mkdir -p "$LINKBIN"
for t in gcc g++ c++ ld as ar ranlib strip objcopy nm dlltool windres addr2line; do
  ln -sfn "$MINGW_BIN/x86_64-w64-mingw32-$t" "$LINKBIN/x86_64-w64-mingw32-$t"
  ln -sfn "$MINGW_BIN/x86_64-w64-mingw32-$t" "$LINKBIN/$t"
done

# --- 2. fake Windows Vulkan SDK ------------------------------------
# build.rs (llama-cpp-sys, Windows branch) expects $VULKAN_SDK/Lib
# with vulkan-1 import lib. We synthesize it: headers from the Linux
# SDK + SPIRV headers, glslc symlink (host binary), and a
# dlltool-generated import lib from the Linux loader's exports.
WSDK="$ROOT/spikes/tools/vulkan-sdk-win"
if [ ! -f "$WSDK/Lib/libvulkan-1.a" ]; then
  mkdir -p "$WSDK/Include" "$WSDK/Lib" "$WSDK/Bin"
  cp -r spikes/tools/vulkan-sdk/include/vulkan "$WSDK/Include/"
  cp -r spikes/tools/vulkan-sdk/include/vk_video "$WSDK/Include/" 2>/dev/null || true
  cp -r spikes/tools/vulkan/usr/include/spirv "$WSDK/Include/"
  ln -sfn "$ROOT/spikes/tools/vulkan-sdk/bin/glslc" "$WSDK/Bin/glslc"
  { echo 'LIBRARY "vulkan-1.dll"'; echo 'EXPORTS';
    nm -D --defined-only spikes/tools/vulkan/usr/lib/x86_64-linux-gnu/libvulkan.so.1 \
      | awk '{print $3}' | grep '^vk' | sed 's/@.*//' | sort -u; } > "$WSDK/Lib/vulkan-1.def"
  PATH="$LINKBIN:$MINGW_BIN:/usr/bin:/bin" x86_64-w64-mingw32-dlltool \
    -d "$WSDK/Lib/vulkan-1.def" -l "$WSDK/Lib/libvulkan-1.a" -D vulkan-1.dll
  cp "$WSDK/Lib/libvulkan-1.a" "$WSDK/Lib/vulkan-1.lib"
fi

# --- 3. audio.cpp Windows runtime (audiocpp.dll + ggml dlls) -------
ADIR="$ROOT/spikes/tools/win-audiocpp"
if [ ! -f "$ADIR/pkg/libs/audiocpp.dll" ]; then
  mkdir -p "$ADIR"
  curl -sL -o "$ADIR/lib.zip" \
    "https://github.com/0xShug0/audio.cpp/releases/download/${SDK_TAG}/audio-${SDK_TAG}-lib-windows-x64-vulkan-portable.zip"
  python3 -c "import zipfile; zipfile.ZipFile('$ADIR/lib.zip').extractall('$ADIR/pkg')"
fi

# --- 4. cross build -------------------------------------------------
export PATH="$MINGW_BIN:$ROOT/spikes/venv/bin:$HOME/.cargo/bin:/usr/local/bin:/usr/bin:/bin"
export LD_LIBRARY_PATH="$ROOT/spikes/tools/vulkan/usr/lib/x86_64-linux-gnu:${LD_LIBRARY_PATH:-}"
export CC_x86_64_pc_windows_gnu="$LINKBIN/x86_64-w64-mingw32-gcc"
export CXX_x86_64_pc_windows_gnu="$LINKBIN/x86_64-w64-mingw32-g++"
export AR_x86_64_pc_windows_gnu="$LINKBIN/x86_64-w64-mingw32-ar"
export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER="$LINKBIN/x86_64-w64-mingw32-gcc"
# NOTE: target-specific env name (x86_64_pc_windows_gnu) is parsed by
# the cmake crate; the generic CMAKE_TOOLCHAIN_FILE must NOT be set
# or ggml's vulkan-shaders-gen host subproject breaks (env leaks
# into its ABI try_compile and kills compiler detection).
export CMAKE_TOOLCHAIN_FILE_x86_64_pc_windows_gnu="$ROOT/spikes/tools/mingw-w64-x86_64.cmake"
export VULKAN_SDK="$WSDK"
export LIBCLANG_PATH="$ROOT/spikes/tools/llvm/usr/lib/llvm-19/lib"
export BINDGEN_EXTRA_CLANG_ARGS="'-I$ROOT/spikes/tools/llvm/usr/lib/llvm-19/lib/clang/19/include'"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-/tmp/opencode/win-target}"
export RUSTFLAGS="-C target-feature=+crt-static"

rustup target add x86_64-pc-windows-gnu >/dev/null 2>&1 || true

echo "== pass 1: cargo build (llama static libs land in the target dir;"
echo "   the final GNU-ld link then needs a --start-group rescan pass)"
cargo build --release -p speaking-partner-desktop \
  --target x86_64-pc-windows-gnu --features audiocpp,gpu,mic,gui || true

LL="$(ls -dt "$CARGO_TARGET_DIR"/x86_64-pc-windows-gnu/release/build/llama-cpp-sys-2/*/out/lib 2>/dev/null | head -1)"
[ -n "$LL" ] || { echo "ERROR: llama out/lib not found after pass 1" >&2; exit 1; }
echo "== pass 2: relink with --start-group over $LL"
# NOTE: no -L here: cargo already passes the *current* build's
# out/lib dirs; the hash dir changes whenever RUSTFLAGS change.
# ggml archives install without the lib prefix (ggml.a), hence -l:.
export RUSTFLAGS="-C target-feature=+crt-static -C link-arg=-Wl,--start-group -C link-arg=-l:libllama.a -C link-arg=-l:ggml.a -C link-arg=-l:ggml-base.a -C link-arg=-l:ggml-cpu.a -C link-arg=-l:ggml-vulkan.a -C link-arg=-l:libllama-common.a -C link-arg=-Wl,--end-group -C link-arg=-lm"
cargo build --release -p speaking-partner-desktop \
  --target x86_64-pc-windows-gnu --features audiocpp,gpu,mic,gui

REL="$CARGO_TARGET_DIR/x86_64-pc-windows-gnu/release"
EXE="$REL/speaking-partner-desktop.exe"
[ -f "$EXE" ] || { echo "ERROR: $EXE missing" >&2; exit 1; }

# --- 5. assemble zip ------------------------------------------------
echo "== assembling $PKG"
rm -rf "$OUT"
mkdir -p "$OUT/models" "$OUT/LICENSES"
cp "$EXE" "$OUT/speaking-partner-desktop.exe"
cp "$ADIR/pkg/libs/"*.dll "$OUT/"
cp "$ADIR/pkg/LICENSE" "$OUT/LICENSES/audio.cpp-APACHE-2.0.txt"
for f in "$REL"/sherpa-onnx-*.dll "$REL"/onnxruntime*.dll; do
  [ -e "$f" ] && cp -P "$f" "$OUT/" || true
done
cp /usr/share/common-licenses/Apache-2.0 "$OUT/LICENSES/workspace-APACHE-2.0.txt" 2>/dev/null || true

cat > "$OUT/models/README-models.txt" <<'TXT'
This folder is empty in the distributable by design.
Run:  ..\speaking-partner-desktop.exe models download
(or tap "Download default voices" in the GUI) to fetch the pinned
model files here. Downloads are verified by SHA-256 before use.
After the one-time download the app runs fully offline.
TXT

cat > "$OUT/README.md" <<'MD'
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
MD

{
  echo "package: $PKG"
  echo "built: $(date -u +%FT%TZ)"
  echo "target: x86_64-pc-windows-gnu (MinGW-w64 cross from Linux, crt-static)"
  echo "audiocpp runtime: ${SDK_TAG} windows-x64-vulkan-portable (github releases)"
  echo "audiocpp.dll sha256: $(sha256sum "$ADIR/pkg/libs/audiocpp.dll" | cut -d' ' -f1)"
  echo "--- PE imports of speaking-partner-desktop.exe ---"
  "$LINKBIN/x86_64-w64-mingw32-objdump" -p "$OUT/speaking-partner-desktop.exe" \
    | grep -E 'DLL Name' || true
  echo "--- bundled files ---"
  ls -l "$OUT"
} > "$OUT/BUILD_INFO.txt"

echo "== zipping"
mkdir -p dist
python3 - "$OUT" "$PKG" <<'PY'
import os, sys, zipfile
out, pkg = sys.argv[1], sys.argv[2]
dst = os.path.join("dist", pkg + ".zip")
with zipfile.ZipFile(dst, "w", zipfile.ZIP_DEFLATED, compresslevel=6) as z:
    for root, _, files in os.walk(out):
        for f in files:
            full = os.path.join(root, f)
            z.write(full, os.path.relpath(full, "dist"))
print(dst)
PY
(cd dist && sha256sum "$PKG.zip" > "$PKG.zip.sha256")
ls -lh "dist/$PKG.zip"
echo "== must contain NO model weights"
python3 - "$PKG" <<'PY'
import sys, zipfile
names = zipfile.ZipFile(f"dist/{sys.argv[1]}.zip").namelist()
bad = [n for n in names if n.endswith((".gguf", ".onnx", ".safetensors"))]
print("\n".join(names[:30]))
if bad:
    print("ERROR: model weights in package:", bad); sys.exit(1)
print("OK: no .gguf/.onnx/.safetensors in package")
PY
