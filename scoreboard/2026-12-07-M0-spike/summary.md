# M0 gates G0.2 and G0.3 — 2026-12-07

Reference machine (PLAN §9): Windows 11 Pro 26300, Radeon RX 9070 XT (driver 32.0.32015.16001), 2560×1440 at
60 Hz. Engine lock `mpv-dev-lgpl-x86_64-20261207-git-afd386480c` (libmpv-2.dll SHA-256 `25d731c8…`). Release
build of `MediaForm.exe` (development instance `spike`), run by `tools/probe/spike.ps1`; `mfcheck doctor`.
First run, same session. Re-verification in a fresh session is still owed (plans/04-quality.md §2).

## G0.2 Engine

| Check | Threshold | Measured | Pass |
|---|---|---|---|
| Lock reproduced | bit for bit | `fetch-engine.ps1` verified archive and DLL hashes | yes |
| Version | mpv ≥ 0.42, client API ≥ 2.7 | `v0.42.0-269-gafd386480`, client API 2.7 | yes |
| FFI layout | all four checks | node round trip, property event, command result, end-file event | yes |
| Render context | D3D11 created, renderer reported | `gpu-next` on FL12_1 | yes |
| Features recorded | — | `-Dgpl=false`; FFmpeg `N-129635-g8f9c58449`; feature list in `doctor.txt` | yes |

Timing breakdown (doctor): DLL load 31 ms; create + options + initialise 11 ms; video device 35 ms (warm) /
79 ms (cold); render context 56 ms (warm) / 190 ms (cold); first frame after `loadfile` 35 ms with a warm
shader cache, 265 ms with an empty one.

## G0.3 Video path

| Check | Threshold | Measured | Pass |
|---|---|---|---|
| 1080p60 H.264, 60 s | 0 frames dropped by the output, GPU decoding | 3,458 frames in 57.6 s; `frame-drop-count` 0, `decoder-frame-drop-count` 0, `vo-delayed-frame-count` 0; `d3d11va` | yes |
| 2160p60 HEVC 10-bit, 60 s | same | 3,465 frames in 57.8 s; all three counters 0; `d3d11va` (P010) | yes |
| Translucent overlay composed over video | visible in a screenshot | `spike-overlay.png` (local capture): rounded translucent panel with text over 4K video | yes |
| 50 resizes + 20 fullscreen toggles | picture oracle still passing | picture correct after the storm, 0 drops during it | yes |
| Screenshot method | one chosen | `PrintWindow` with `PW_RENDERFULLCONTENT` captures the composition layers and the swap chain, window need not be in front; a screen copy also works | chosen: PrintWindow |
| D5 | confirmed or fallback recorded | **confirmed**: render API, D3D11 backend, `gpu-next`, MediaForm's composition swap chain | yes |

Finding during the spike: with a 2-buffer flip-model swap chain, `Present(1)` waits for a vblank whenever the
next buffer is still on screen; the engine waits for `report_swap` and silently halved 4K60 to 30 fps (1,815
frames in 60 s, every drop counter at 0). Three buffers fix it (DEC-006).

Start-up (spike window, not yet optimised; development instance, warm cache): window 136–251 ms, first frame
229–466 ms after process start, first frame 63–189 ms after `loadfile`. Private memory while playing: 233 MB
(1080p), 373 MB (2160p HEVC 10-bit). Both are compared with the floor in G0.5.
