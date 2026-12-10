#!/usr/bin/env python3
"""Packages MediaForm's engine (plans/03-platform-release.md §6.2) from build.sh's output folder.

Writes THIRD-PARTY.txt (every linked library with its licence text: from the built sources, or fetched by version from
upstream; a linked package missing from third-party.json, or a text that cannot be had, fails the run), engine.json
(component versions and commits, source hashes, the image digest, the command lines, the linked packages, the
features, file hashes), then mediaform-engine-<mpv>-mf<n>-win64.zip and mediaform-engine-<mpv>-mf<n>-sources.zip.
Usage: package.py <output dir> <cache dir>
"""
import hashlib
import json
import os
import sys
import urllib.request
import zipfile

HERE = os.path.dirname(os.path.abspath(__file__))


def sha256(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def fetch(urls, version):
    errors = []
    for url in urls:
        url = url.replace("{version}", version)
        try:
            req = urllib.request.Request(url, headers={"User-Agent": "engine-build"})
            with urllib.request.urlopen(req, timeout=60) as r:
                return r.read().decode("utf-8", "replace"), url
        except Exception as e:  # noqa: BLE001 - every failure is reported together
            errors.append(f"{url}: {e}")
    raise SystemExit("could not fetch a licence text:\n  " + "\n  ".join(errors))


def third_party(out, table, linked):
    sections = []

    def files_text(entry):
        return "\n\n".join(open(os.path.join(out, f), encoding="utf-8", errors="replace").read() for f in entry["files"])

    def add(title, licence, text, source):
        sections.append(f"{'=' * 78}\n{title}\nLicence: {licence}\nSource of this text: {source}\n{'=' * 78}\n\n{text.strip()}\n")

    for key, entry in table["built"].items():
        add(entry["name"], entry["licence"], files_text(entry), "the source archive built (see engine.json)")
    unknown = []
    done = set()
    for name, version in linked:
        entry = table["packages"].get(name)
        while entry is not None and "same" in entry:
            name = entry["same"]
            entry = table["packages"].get(name)
        if entry is None:
            unknown.append(name)
            continue
        if "built" in entry or name in done:
            continue
        done.add(name)
        text, url = fetch(entry["urls"], version)
        add(f"{entry['name']} {version}", entry["licence"], text, url)
        for extra in entry.get("with", []):
            e = table["extra"][extra]
            text, url = fetch(e["urls"], "")
            add(e["name"], e["licence"], text, url)
    if unknown:
        raise SystemExit("linked packages missing from third-party.json: " + ", ".join(unknown))
    for key, entry in table["always"].items():
        if "files" in entry:
            add(entry["name"], entry["licence"], files_text(entry), "the source archive built (FFmpeg's COPYING.LGPLv2.1)")
        else:
            text, url = fetch(entry["urls"], "")
            add(entry["name"], entry["licence"], text, url)
    header = ("MediaForm's engine (libmpv-2.dll) is built from the sources and with the commands recorded in engine.json.\n"
              "It contains the following software, each under its own licence. The engine as a whole is distributed under\n"
              "the GNU Lesser General Public License, version 2.1 or later (LICENSE.LGPL-2.1.txt); the corresponding\n"
              "sources and the build recipe are published beside it (mediaform-engine-*-sources.zip).\n\n")
    with open(os.path.join(out, "THIRD-PARTY.txt"), "w", encoding="utf-8", newline="\n") as f:
        f.write(header + "\n".join(sections))


def main():
    out, cache = sys.argv[1], sys.argv[2]
    lock = json.load(open(os.path.join(HERE, "sources.json"), encoding="utf-8"))
    table = json.load(open(os.path.join(HERE, "third-party.json"), encoding="utf-8"))
    linked = [tuple((line.split() + [""])[:2]) for line in open(os.path.join(out, "linked-packages.txt")) if line.strip()]
    third_party(out, table, linked)

    mpv = next(s for s in lock["sources"] if s["name"] == "mpv")
    release = f"engine-0.42.0-mf{lock['revision']}"
    commands = [line.rstrip("\n") for line in open(os.path.join(out, "commands.txt"), encoding="utf-8") if line.strip()]
    features = [line.strip() for line in open(os.path.join(out, "mpv-features.txt"), encoding="utf-8") if ":" in line]
    files = {}
    for name in ["libmpv-2.dll", "LICENSE.LGPL-2.1.txt", "THIRD-PARTY.txt"]:
        p = os.path.join(out, name)
        files[name] = {"size": os.path.getsize(p), "sha256": sha256(p)}
    engine = {
        "name": "MediaForm engine",
        "release": release,
        "mpvVersion": "0.42.0",
        "mpvCommit": mpv["version"],
        "revision": lock["revision"],
        "image": lock["image"],
        "sources": [{k: s[k] for k in ("name", "version", "url", "sha256")} for s in lock["sources"]],
        "patches": lock.get("patches", []),
        "commands": commands,
        "linkedPackages": [{"name": n, "version": v} for n, v in linked],
        "features": features,
        "files": files,
    }
    with open(os.path.join(out, "engine.json"), "w", encoding="utf-8", newline="\n") as f:
        json.dump(engine, f, indent=2, ensure_ascii=False)
        f.write("\n")

    base = f"mediaform-engine-0.42.0-mf{lock['revision']}"
    with zipfile.ZipFile(os.path.join(out, base + "-win64.zip"), "w", zipfile.ZIP_DEFLATED) as z:
        for name in ["libmpv-2.dll", "engine.json", "LICENSE.LGPL-2.1.txt", "THIRD-PARTY.txt"]:
            z.write(os.path.join(out, name), name)
    with zipfile.ZipFile(os.path.join(out, base + "-sources.zip"), "w", zipfile.ZIP_DEFLATED) as z:
        for s in lock["sources"]:
            z.write(os.path.join(cache, s["file"]), "sources/" + s["file"])
        for folder, dirs, names in os.walk(HERE):  # not sorted(): pruning dirs only works while walking
            dirs[:] = sorted(d for d in dirs if d not in ("out", "__pycache__"))  # build output is not source
            for name in sorted(names):
                p = os.path.join(folder, name)
                z.write(p, "engine/build/" + os.path.relpath(p, HERE).replace(os.sep, "/"))
    for z in (base + "-win64.zip", base + "-sources.zip"):
        p = os.path.join(out, z)
        print(f"{z}: {os.path.getsize(p):,} bytes, sha256 {sha256(p)}")


if __name__ == "__main__":
    main()
