# The playback engine

MediaForm plays media through libmpv (`libmpv-2.dll`), loaded at run time from the program's folder.

## Which build

`engine\engine.lock.json` pins it: the "lgpl" variant of the zhongfly/mpv-winbuild archive
`mpv-dev-lgpl-x86_64-20261207-git-afd386480c` (mpv v0.42.0-269-gafd386480, client API 2.7), with the archive's
and the DLL's sizes and SHA-256. `scripts\fetch-engine.ps1` reproduces `engine\bin\` from the lock and fails closed
on any mismatch. The DLL is never committed. A different engine is a new lock entry and a full corpus run, never a
silent swap. MediaForm's own, smaller and licence-audited build is milestone M6 (waiting for the owner, PLAN §7 O7).

## How MediaForm uses it

- Options set before `mpv_initialize` are in `mf-core/src/options.rs` (no config files, no scripts, no on-screen
  controller, `vo=libmpv`, idle, keep-open, the watch-later folder, screenshots, subtitles).
- Rendering: the render API with the D3D11 backend and the `gpu-next` renderer, drawing into MediaForm's own
  composition swap chain; `d3d11va` hardware decoding on that device (DEC-005, DEC-006).
- Seeking in MPEG-TS and MPEG-PS uses `hr-seek-demuxer-offset=1.0` (DEC-010).
- Resume positions are written by MediaForm with `write-watch-later-config` while the file is still open; the
  engine's own save on quit is switched off before quitting (DEC-021).
- Frame steps are held back until a file has started: a backward step during start-up with `d3d11va` crashes this
  engine build (DEC-024, reproduced with `mfcheck fuzz --repro`).
- Automated runs use the null audio output (DEC-023).

## Facts come from the pinned sources

The headers in `engine\include\mpv\`, mpv's manual and source at commit `afd386480c`, and the `windows` crate's own
documentation for its pinned version (AGENTS.md rule 10). Every engine return code is checked.
