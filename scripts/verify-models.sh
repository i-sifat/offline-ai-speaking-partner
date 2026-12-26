#!/usr/bin/env bash
# Sanity-check model manifests: JSON must parse, every slot present,
# and the downloadable slots (llm/asr/tts) must be fully pinned
# (size + SHA-256 + HTTPS URL). The pronunciation slot stays unpinned
# until the Phase 4 adapter ships (no file exists yet).
# This script never downloads anything.
set -u

fail=0
for manifest in models/manifests/*.json; do
  echo "== $manifest"
  python3 - "$manifest" <<'PY' || fail=1
import json, sys
path = sys.argv[1]
data = json.load(open(path))
slots = {m["slot"] for m in data["models"]}
required = {"llm", "asr", "tts", "pronunciation"}
missing = required - slots
if missing:
    print(f"  MISSING SLOTS: {sorted(missing)}")
    sys.exit(1)
for m in data["models"]:
    pinned = bool(m.get("sha256")) and len(m["sha256"]) == 64 and m.get("bytes", 0) > 0
    https = (m.get("download_url") or "").startswith("https://")
    if m["slot"] in {"llm", "asr", "tts"}:
        if not pinned:
            print(f"  UNPINNED downloadable slot {m['slot']}: {m['file']}")
            sys.exit(1)
        if not https:
            print(f"  NON-HTTPS download_url for {m['slot']}: {m.get('download_url')!r}")
            sys.exit(1)
        state = "pinned+https"
    else:
        state = "pinned" if pinned else "UNPINNED (Phase 4, no file yet)"
    print(f"  {m['slot']:14s} {m['file']} [{state}] license={m.get('license','?')}")
PY
done
exit $fail
