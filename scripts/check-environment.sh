#!/usr/bin/env bash
# Reports whether the Phase 0 spike prerequisites are present on this host.
# It changes nothing; it only prints what was found and what is missing.
set -u

echo "== Rust (Phase 1 core) =="
if command -v cargo >/dev/null 2>&1; then
  cargo --version
  rustc --version
else
  echo "MISSING: cargo/rustc — install via https://rustup.rs (Phase 1 cannot build)"
fi

echo "== Java (Android/Gradle builds) =="
if command -v java >/dev/null 2>&1; then
  java -version 2>&1 | head -1
else
  echo "MISSING: java — Android builds and Spike S1/S2 harnesses are blocked"
fi

echo "== Android SDK =="
if [ -n "${ANDROID_HOME:-}" ] && [ -d "${ANDROID_HOME:-}" ]; then
  echo "ANDROID_HOME=${ANDROID_HOME}"
  ls "${ANDROID_HOME}" | head
elif [ -d "$HOME/Android/Sdk" ]; then
  echo "Found ~/Android/Sdk"
else
  echo "MISSING: Android SDK not found (\$ANDROID_HOME unset, ~/Android/Sdk absent)"
fi

echo "== adb devices (Phase 0 spikes need a real target phone) =="
if command -v adb >/dev/null 2>&1; then
  adb devices
else
  echo "MISSING: adb"
fi

echo "== Summary =="
echo "Rust core (Phase 1) needs only cargo. Spikes S1-S3 additionally need"
echo "Java + Android SDK + a connected arm64 Android device."
