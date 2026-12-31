#!/usr/bin/env bash
# Build the Windows distributable (no model bytes inside) by
# cross-compiling from Linux with MinGW-w64 (x86_64-pc-windows-gnu).
#
# Why cross/MinGW and not MSVC: parallel MSVC builds kept dying in
# pdb races inside ggml's vulkan-shaders-gen ExternalProject (C1041)
# on every generator and flag combination we tried, because the
# ExternalProject's nested cmake picks its own compiler and flags.
# gcc writes no pdbs, so the whole failure class is gone here.
#
# Source paths are env-overridable so the same script runs on CI
# (system packages) and on the dev host (extracted .debs in spikes/):
#   MINGW_USR_BIN      dir holding x86_64-w64-mingw32-* tools
#   HOST_GLSLC         host glslc binary
#   HOST_VULKAN_HEADERS dir containing the vulkan/ headers
#   HOST_SPIRV_HEADERS  dir containing unified1/ spirv headers
#   HOST_VULKAN_SO     host libvulkan.so.1 (export list for dlltool)
#   SPIRV_CMAKE_DIR    prefix with the SPIRV-Headers cmake config
#   CARGO_TARGET_DIR   cargo target dir (default /tmp/opencode/win-target)
#
# Contents of dist/speaking-partner-<ver>-windows-x64.zip:
#   speaking-partner-desktop.exe      crt-static release binary
#   audiocpp.dll, ggml*.dll           audio.cpp v0.9.9 portable Vulkan runtime
#   msvcp140*.dll, vcruntime140*.dll,
#   vcomp140.dll                      MSVC runtime for audiocpp.dll
#   models/README-models.txt          models download on first run
#   README.md, LICENSES/, BUILD_INFO.txt
# NOT bundled: vulkan-1.dll (the GPU driver ships it).
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
VERSION="$(grep -m1 '^version' Cargo.toml | sed 's/.*"\(.*\)".*/\1/')"
PKG="speaking-partner-${VERSION}-windows-x64"
OUT="$ROOT/dist/$PKG"
SDK_TAG="v0.9.9"
CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-/tmp/opencode/win-target}"

MINGW_USR_BIN="${MINGW_USR_BIN:-$ROOT/spikes/tools/mingw/usr/bin}"
HOST_GLSLC="${HOST_GLSLC:-$ROOT/spikes/tools/vulkan-sdk/bin/glslc}"
HOST_VULKAN_HEADERS="${HOST_VULKAN_HEADERS:-$ROOT/spikes/tools/vulkan-sdk/include}"
HOST_SPIRV_HEADERS="${HOST_SPIRV_HEADERS:-$ROOT/spikes/tools/vulkan/usr/include/spirv}"
HOST_VULKAN_SO="${HOST_VULKAN_SO:-$ROOT/spikes/tools/vulkan/usr/lib/x86_64-linux-gnu/libvulkan.so.1}"
SPIRV_CMAKE_DIR="${SPIRV_CMAKE_DIR:-$ROOT/spikes/tools/vulkan/usr}"

# --- 1. no-space symlink dir for the prefixed cross tools --------
CROSS_BIN=/tmp/opencode/mingw-bin
mkdir -p "$CROSS_BIN"
for t in gcc g++ c++ ld as ar ranlib strip objcopy nm dlltool windres addr2line; do
  ln -sfn "$MINGW_USR_BIN/x86_64-w64-mingw32-$t" "$CROSS_BIN/x86_64-w64-mingw32-$t"
done

# --- 1b. compiler wrapper that adds the Windows 10 define ----------
# ggml-cpu.c guards the power-throttling block behind
# _WIN32_WINNT >= 0x0602 but MinGW only declares the needed
# THREAD_POWER_THROTTLING_* symbols when _WIN32_WINNT >= 0x0A00.
# cmake overrides CMAKE_C_FLAGS on the command line so toolchain
# file settings are ignored; a wrapper is the only reliable channel.
mkdir -p /tmp/opencode/mingw-wrap
# Some MinGW-w64 headers (Ubuntu 24.04) lack THREAD_POWER_THROTTLING_STATE
# even with _WIN32_WINNT=0x0A00, so declare it for ggml-cpu.c only.
cat > /tmp/opencode/mingw-wrap/ggml_shim.h <<'SHIM'
#include <windows.h>
#ifndef THREAD_POWER_THROTTLING_CURRENT_VERSION
#define THREAD_POWER_THROTTLING_CURRENT_VERSION 1
#define THREAD_POWER_THROTTLING_EXECUTION_SPEED 0x1
typedef struct _THREAD_POWER_THROTTLING_STATE {
    ULONG Version;
    ULONG ControlMask;
    ULONG StateMask;
} THREAD_POWER_THROTTLING_STATE;
#endif
SHIM
cat > /tmp/opencode/mingw-wrap/x86_64-w64-mingw32-gcc <<'WRAP'
#!/bin/sh
real=/tmp/opencode/mingw-bin/x86_64-w64-mingw32-gcc
for a in "$@"; do
  case "$a" in
    *ggml-cpu/ggml-cpu.c)
      exec "$real" -D_WIN32_WINNT=0x0A00 -include /tmp/opencode/mingw-wrap/ggml_shim.h "$@" ;;
  esac
done
exec "$real" -D_WIN32_WINNT=0x0A00 "$@"
WRAP
chmod +x /tmp/opencode/mingw-wrap/x86_64-w64-mingw32-gcc

# --- 2. fake Windows Vulkan SDK (headers + dlltool import lib) ---
# The llama build script wants $VULKAN_SDK/Lib with a vulkan-1 import
# library. We synthesize it: Linux SDK headers + SPIRV headers, the
# host glslc, and an import lib generated from libvulkan.so.1's
# exported symbols.
WSDK="$ROOT/spikes/tools/vulkan-sdk-win"
mkdir -p "$WSDK/Include" "$WSDK/Lib" "$WSDK/Bin" "$WSDK/TC"
rm -rf "$WSDK/Include/vulkan" "$WSDK/Include/vk_video" "$WSDK/Include/spirv"
cp -r "$HOST_VULKAN_HEADERS/vulkan" "$WSDK/Include/"
cp -r "$HOST_VULKAN_HEADERS/vk_video" "$WSDK/Include/" 2>/dev/null || true
mkdir -p "$WSDK/Include/spirv"
cp -r "$HOST_SPIRV_HEADERS/unified1" "$WSDK/Include/spirv/"
ln -sfn "$HOST_GLSLC" "$WSDK/Bin/glslc"
{
  echo 'LIBRARY "vulkan-1.dll"'
  echo 'EXPORTS'
  nm -D --defined-only "$HOST_VULKAN_SO" | awk '{print $3}' | grep '^vk' | sed 's/@.*//' | sort -u
} > "$WSDK/Lib/vulkan-1.def"
PATH="$CROSS_BIN:$MINGW_USR_BIN:/usr/bin:/bin" x86_64-w64-mingw32-dlltool \
  -d "$WSDK/Lib/vulkan-1.def" -l "$WSDK/Lib/libvulkan-1.a" -D vulkan-1.dll
cp "$WSDK/Lib/libvulkan-1.a" "$WSDK/Lib/vulkan-1.lib"
# the final relink asks for -lvulkan, which wants this exact name
cp "$WSDK/Lib/libvulkan-1.a" "$WSDK/Lib/libvulkan.a"

# keep the cross-bin on PATH ahead of /usr/bin
export PATH="/tmp/opencode/mingw-wrap:$PATH"

# Cross toolchain for the cmake crate (target-specific env name so
# the generic one never leaks into ggml's host-side subproject).
cat > "$WSDK/TC/cross.cmake" <<EOF
set(CMAKE_SYSTEM_NAME Windows)
set(CMAKE_SYSTEM_PROCESSOR AMD64)
set(CMAKE_C_COMPILER /tmp/opencode/mingw-wrap/x86_64-w64-mingw32-gcc)
set(CMAKE_CXX_COMPILER $CROSS_BIN/x86_64-w64-mingw32-g++)
set(CMAKE_RC_COMPILER $CROSS_BIN/x86_64-w64-mingw32-windres)
set(CMAKE_FIND_ROOT_PATH_MODE_PROGRAM NEVER)
set(CMAKE_FIND_ROOT_PATH_MODE_LIBRARY BOTH)
set(CMAKE_FIND_ROOT_PATH_MODE_INCLUDE BOTH)
set(CMAKE_FIND_ROOT_PATH_MODE_PACKAGE BOTH)
list(APPEND CMAKE_PREFIX_PATH "$SPIRV_CMAKE_DIR")
set(Vulkan_LIBRARY "$WSDK/Lib/vulkan-1.lib" CACHE FILEPATH "" FORCE)
set(Vulkan_INCLUDE_DIR "$WSDK/Include" CACHE PATH "" FORCE)
set(Vulkan_GLSLC_EXECUTABLE "$WSDK/Bin/glslc" CACHE FILEPATH "" FORCE)
# MinGW-w64 headers only declare the Windows 10 power-throttling APIs
# (THREAD_POWER_THROTTLING_STATE) when _WIN32_WINNT is >= 0x0A00;
# ggml-cpu.c guards that block with >= 0x0602, so without this the
# cross build fails to compile. Windows 10/11 is the floor anyway.
set(CMAKE_C_FLAGS_INIT "-D_WIN32_WINNT=0x0A00")
set(CMAKE_CXX_FLAGS_INIT "-D_WIN32_WINNT=0x0A00")
EOF

# --- 3. audio.cpp Windows runtime (audiocpp.dll + ggml dlls) -----
ADIR="$ROOT/spikes/tools/win-audiocpp"
if [ ! -f "$ADIR/pkg/libs/audiocpp.dll" ]; then
  mkdir -p "$ADIR"
  curl -fsSL -o "$ADIR/lib.zip" \
    "https://github.com/0xShug0/audio.cpp/releases/download/${SDK_TAG}/audio-${SDK_TAG}-lib-windows-x64-vulkan-portable.zip"
  echo "dc7f26aae76fb0bb75e70c136e607ad21b472e71d5abb80aa5266b2ce05d8935  $ADIR/lib.zip" | sha256sum -c -
  python3 -c "import zipfile; zipfile.ZipFile('$ADIR/lib.zip').extractall('$ADIR/pkg')"
fi

# --- 4. cross build ------------------------------------------------
export PATH="$MINGW_USR_BIN:$ROOT/spikes/venv/bin:$HOME/.cargo/bin:/usr/local/bin:/usr/bin:/bin"
# the dev-host glslc build needs the extracted libshaderc next to it
if [ -d "$ROOT/spikes/tools/vulkan/usr/lib/x86_64-linux-gnu" ]; then
  export LD_LIBRARY_PATH="$ROOT/spikes/tools/vulkan/usr/lib/x86_64-linux-gnu:${LD_LIBRARY_PATH:-}"
fi
# dev host has no system llvm; CI uses the distro libclang
if [ -d "$ROOT/spikes/tools/llvm/usr/lib/llvm-19/lib" ]; then
  export LIBCLANG_PATH="$ROOT/spikes/tools/llvm/usr/lib/llvm-19/lib"
  export BINDGEN_EXTRA_CLANG_ARGS="'-I$ROOT/spikes/tools/llvm/usr/lib/llvm-19/lib/clang/19/include'"
fi
export CC_x86_64_pc_windows_gnu="/tmp/opencode/mingw-wrap/x86_64-w64-mingw32-gcc"
export CXX_x86_64_pc_windows_gnu="$CROSS_BIN/x86_64-w64-mingw32-g++"
export AR_x86_64_pc_windows_gnu="$CROSS_BIN/x86_64-w64-mingw32-ar"
export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER="$CROSS_BIN/x86_64-w64-mingw32-gcc"
export CMAKE_TOOLCHAIN_FILE_x86_64_pc_windows_gnu="$WSDK/TC/cross.cmake"
export VULKAN_SDK="$WSDK"
export CARGO_TARGET_DIR
export RUSTFLAGS="-C target-feature=+crt-static"

rustup target add x86_64-pc-windows-gnu >/dev/null 2>&1 || true

echo "== pass 1: build everything, the final link will miss the archives"
cargo build --release -p speaking-partner-desktop \
  --target x86_64-pc-windows-gnu --features audiocpp,gpu,mic,gui,tinyasr || true

echo "== pass 2: relink with the static archives rescanned"
export RUSTFLAGS="-C target-feature=+crt-static -C link-arg=-Wl,--start-group -C link-arg=-l:libllama.a -C link-arg=-l:ggml.a -C link-arg=-l:ggml-base.a -C link-arg=-l:ggml-cpu.a -C link-arg=-l:ggml-vulkan.a -C link-arg=-l:libllama-common.a -C link-arg=-Wl,--end-group -C link-arg=-lmsvcrt -C link-arg=-lmingwex -C link-arg=-static-libgcc -C link-arg=-static-libstdc++ -C link-arg=-lstdc++ -C link-arg=-lgomp -C link-arg=-lkernel32 -C link-arg=-ladvapi32 -C link-arg=-L$WSDK/Lib -C link-arg=-lvulkan"
cargo build --release -p speaking-partner-desktop \
  --target x86_64-pc-windows-gnu --features audiocpp,gpu,mic,gui,tinyasr

REL="$CARGO_TARGET_DIR/x86_64-pc-windows-gnu/release"
EXE="$REL/speaking-partner-desktop.exe"
[ -f "$EXE" ] || { echo "ERROR: $EXE missing after pass 2" >&2; exit 1; }

# --- 5. assemble the package --------------------------------------
echo "== assembling $PKG"
rm -rf "$OUT"
mkdir -p "$OUT/models" "$OUT/LICENSES"
cp "$EXE" "$OUT/speaking-partner-desktop.exe"
cp "$ADIR/pkg/libs/"*.dll "$OUT/"
# safety net if anything still dynamically links the MinGW runtime
for dll in libstdc++-6.dll libgcc_s_seh-1.dll libwinpthread-1.dll libgomp-1.dll; do
  src="$("$CROSS_BIN/x86_64-w64-mingw32-gcc" -print-file-name="$dll")"
  if [ -f "$src" ]; then cp "$src" "$OUT/"; echo "bundled mingw runtime: $dll"; fi
done
cp "$ADIR/pkg/LICENSE" "$OUT/LICENSES/audio.cpp-APACHE-2.0.txt"
cp /usr/share/common-licenses/Apache-2.0 "$OUT/LICENSES/workspace-APACHE-2.0.txt" 2>/dev/null || true
# ggml scores the variants it finds; x64 fits every x86_64 cpu, so
# the rest is dead weight in the package
for f in "$OUT"/ggml-cpu-*.dll; do
  case "$f" in
    *ggml-cpu-x64.dll|*ggml-cpu-haswell.dll) ;;
    *) rm -f "$f" ;;
  esac
done

printf 'This folder is empty in the distributable by design.\r\nRun:  ..\\speaking-partner-desktop.exe models download\r\n(or tap "Download default voices" in the GUI) to fetch the pinned\r\nmodel files here. Downloads are verified by SHA-256 before use.\r\nAfter the one-time download the app runs fully offline.\r\n' > "$OUT/models/README-models.txt"
cp scripts/PACKAGE_README_WINDOWS.md "$OUT/README.md" 2>/dev/null || true

{
  echo "package: $PKG"
  echo "built: $(date -u +%FT%TZ)"
  echo "target: x86_64-pc-windows-gnu (MinGW-w64 cross from Linux, crt-static)"
  echo "audiocpp runtime: ${SDK_TAG} windows-x64-vulkan-portable (github releases)"
  echo "audiocpp.dll sha256: $(sha256sum "$ADIR/pkg/libs/audiocpp.dll" | cut -d' ' -f1)"
  echo "--- PE imports of speaking-partner-desktop.exe ---"
  "$CROSS_BIN/x86_64-w64-mingw32-objdump" -p "$OUT/speaking-partner-desktop.exe" \
    | grep -E 'DLL Name' || true
  echo "--- bundled files ---"
  ls -l "$OUT"
} > "$OUT/BUILD_INFO.txt"

# --- 6. zip, checksum, weights check ------------------------------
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
