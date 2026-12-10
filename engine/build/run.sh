#!/bin/bash
# Builds MediaForm's engine (plans/03-platform-release.md §6): fetches and verifies the sources, then runs build.sh
# in the pinned image with no network. Run inside WSL (or any Linux with Podman or Docker).
# Usage: run.sh <output dir>   (env: CACHE, WORK, STAGES; KEEP_WORK=1 keeps the work folder for another stage run)
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
out=${1:?output dir}
cache=${CACHE:-$HOME/mf-engine/cache}
work=${WORK:-$HOME/mf-engine/work}
engine=$(command -v podman || command -v docker)
image=$(python3 -c "import json,sys; print(json.load(open(sys.argv[1]))['image'])" "$here/sources.json")
revision=$(python3 -c "import json,sys; print(json.load(open(sys.argv[1]))['revision'])" "$here/sources.json")
bash "$here/fetch.sh" "$cache"
"$engine" image exists "$image" 2>/dev/null || "$engine" pull -q "$image"
if [[ -z ${STAGES:-} && -z ${KEEP_WORK:-} ]]; then rm -rf "$work"; fi
mkdir -p "$work" "$out"
if [[ -z ${STAGES:-} ]]; then rm -rf "${out:?}"/*; fi
"$engine" run --rm --network=none \
  -v "$cache":/sources:ro -v "$here":/recipe:ro -v "$out":/out -v "$work":/work \
  -e STAGES="${STAGES:-}" -e IMAGE="$image" -e REVISION="$revision" \
  "$image" bash /recipe/build.sh
# Licences, engine.json and the two archives (on the host: fetching licence texts needs the network).
if [[ -z ${STAGES:-} || " $STAGES " == *" package "* ]]; then python3 "$here/package.py" "$out" "$cache"; fi
