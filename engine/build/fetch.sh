#!/bin/bash
# Fetches the engine's sources into a cache folder and checks each against its SHA-256 in sources.json
# (plans/03-platform-release.md §6.1). A source with no recorded hash yet is recorded (RECORD=1) or refused.
# Usage: fetch.sh <cache dir>
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
cache=${1:?cache dir}
mkdir -p "$cache"
python3 - "$here/sources.json" "$cache" <<'EOF'
import hashlib, json, os, sys, urllib.request
lock_path, cache = sys.argv[1], sys.argv[2]
lock = json.load(open(lock_path, encoding="utf-8"))
record = os.environ.get("RECORD") == "1"
changed = False
for s in lock["sources"]:
    path = os.path.join(cache, s["file"])
    if not os.path.exists(path):
        print(f"fetching {s['name']} {s['version']}", flush=True)
        req = urllib.request.Request(s["url"], headers={"User-Agent": "engine-build"})
        with urllib.request.urlopen(req, timeout=300) as r, open(path + ".part", "wb") as f:
            while chunk := r.read(1 << 20):
                f.write(chunk)
        os.replace(path + ".part", path)
    digest = hashlib.sha256(open(path, "rb").read()).hexdigest()
    if not s["sha256"]:
        if not record:
            sys.exit(f"{s['name']}: no SHA-256 recorded (run once with RECORD=1, then commit sources.json); got {digest}")
        s["sha256"] = digest
        changed = True
        print(f"recorded {s['name']} {digest}")
    elif s["sha256"] != digest:
        sys.exit(f"{s['name']}: SHA-256 mismatch: expected {s['sha256']}, got {digest} ({path})")
    else:
        print(f"ok {s['name']} {s['version']}")
if changed:
    with open(lock_path, "w", encoding="utf-8", newline="\n") as f:
        json.dump(lock, f, indent=2, ensure_ascii=False)
        f.write("\n")
EOF
