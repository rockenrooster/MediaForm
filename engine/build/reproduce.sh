#!/bin/bash
# Gate G6.1 (plans/04-quality.md §6, M6): two runs of the recipe from the lock, each from an empty work folder, give
# the same file list, configuration and feature list. Also reports whether libmpv-2.dll came out bit for bit equal.
# Usage: reproduce.sh <base dir>   (writes <base>/run1 and <base>/run2; prints PASS or FAIL)
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
base=${1:?base dir}
mkdir -p "$base"
for n in 1 2; do
  rm -rf "$base/run$n" "$base/work$n"
  WORK="$base/work$n" bash "$here/run.sh" "$base/run$n" > "$base/run$n.log" 2>&1 || { echo "FAIL run $n: $(tail -5 "$base/run$n.log")"; exit 1; }
  rm -rf "$base/work$n"
done
fail=0
same() {
  if cmp -s "$base/run1/$1" "$base/run2/$1"; then echo "same   $1"; else echo "DIFFER $1"; fail=1; fi
}
list() { (cd "$base/run$1" && find . -type f ! -name '*.zip' | sort); }
if [[ "$(list 1)" == "$(list 2)" ]]; then echo "same   file list ($(list 1 | wc -l) files)"; else echo "DIFFER file list"; fail=1; fi
same commands.txt
same mpv-features.txt
same linked-packages.txt
same THIRD-PARTY.txt
a=$(sha256sum "$base/run1/libmpv-2.dll" | cut -c1-64); b=$(sha256sum "$base/run2/libmpv-2.dll" | cut -c1-64)
if [[ $a == "$b" ]]; then echo "info   libmpv-2.dll bit for bit equal ($a)"; else echo "info   libmpv-2.dll differs in its bytes ($a / $b); the gate compares files, configuration and features"; fi
if ((fail)); then echo "FAIL G6.1 reproducible"; exit 1; fi
echo "PASS G6.1 reproducible: two runs from the lock give the same file list, configuration and feature list"
