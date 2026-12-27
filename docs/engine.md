# The playback engine

MediaForm plays media through libmpv (`libmpv-2.dll`), loaded at run time from the program's folder.

## Which build

`engine\engine.lock.json` pins MediaForm's own build (DEC-050): `mediaform-engine-0.42.0-mf2` (mpv commit afd386480c,
client API 2.7), published as the release `engine-0.42.0-mf2` with its sources archive, with the archive's and the
DLL's sizes and SHA-256. `scripts\fetch-engine.ps1` reproduces `engine\bin\` from the lock (the DLL, its licence,
`THIRD-PARTY.txt` and `engine.json`) and fails closed on any mismatch. The DLL is never committed. A different engine
is a new lock entry and a full corpus run, never a silent swap.

The prebuilt MediaForm was developed on, the "lgpl" variant of the zhongfly/mpv-winbuild archive
`mpv-dev-lgpl-x86_64-20261207-git-afd386480c` (mpv v0.42.0-269-gafd386480), keeps its own lock,
`engine\engine.prebuilt.lock.json`; gate M6 fetches it into `engine\prebuilt\` to compare against
(`scripts\fetch-engine.ps1 -Lock engine\engine.prebuilt.lock.json -Bin engine\prebuilt`).

MediaForm's own build (M6, DEC-049) is made by `engine\build\`: in WSL with Podman, `run.sh <output dir>` fetches the
sources pinned in `sources.json` (checked against their SHA-256), applies the hash-checked patches in `patches\`, and
builds FFmpeg (LGPL 2.1), libass, libplacebo (Direct3D 11) and libmpv in a pinned public cross-build image with no
network; `package.py` writes `THIRD-PARTY.txt`, `engine.json` and the engine and sources archives; `reproduce.sh`
checks two clean runs (G6.1). `scripts\gate.ps1 M6` runs every M6 gate. What it leaves out is in `engine\dropped.md`.
It is 43 MB against the prebuilt's 98 MB and reaches the first picture about a quarter sooner.

## How MediaForm uses it

- Options set before `mpv_initialize` are in `mf-core/src/options.rs` (no config files, no scripts, no on-screen
  controller, `vo=libmpv`, idle, keep-open, the watch-later folder, screenshots, subtitles).
- Rendering: the render API with the D3D11 backend and the `gpu-next` renderer, drawing into MediaForm's own
  composition swap chain; `d3d11va` hardware decoding on that device (DEC-005, DEC-006).
- Seeking in MPEG-TS and MPEG-PS uses `hr-seek-demuxer-offset=1.0` (DEC-010).
- Resume positions are written and deleted by MediaForm alone, with `write-watch-later-config` and
  `delete-watch-later-config` while the file is still open; the engine's own saving (`save-position-on-quit`) is never on
  (DEC-021, DEC-069).
- Frame steps are held back until a file has started: a backward step during start-up with `d3d11va` crashes this
  engine build (DEC-024, reproduced with `mfcheck fuzz --repro`).
- Automated runs use the null audio output (DEC-023).

## Facts come from the pinned sources

The headers in `engine\include\mpv\`, mpv's manual and source at commit `afd386480c`, and the `windows` crate's own
documentation for its pinned version (AGENTS.md rule 10). Every engine return code is checked.
