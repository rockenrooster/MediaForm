# MediaForm

A fast, light media player for Windows, written in Rust around the mpv engine. Double-click a video or audio
file and it is playing almost at once, in a quiet window with the controls people expect and nothing else. It is
meant to replace the Windows 11 Media Player app for everyday playback, not to replace VLC or MPC-HC.

**Status:** first release, 0.1.0.0: download the installer or the portable zip from the [releases](https://github.com/rockenrooster/MediaForm/releases).
See [`PLAN.md`](PLAN.md) for the plan, [`docs/STATUS.md`](docs/STATUS.md) for where the work stands and `scoreboard\` for the measured results.

## What it does

- Plays the formats in the test corpus (`tools\corpus\rows.json`) with the graphics card decoding where it can:
  H.264, HEVC (also 10-bit), AV1, VP8/VP9, MPEG-1/2/4, Theora, WMV, ProRes, MJPEG; AAC, MP3, FLAC, Opus, Vorbis,
  WAV, WMA, ALAC, AC-3, WavPack; in MP4, MKV, WebM, MOV, AVI, FLV, TS, MPG, OGG, ASF and more.
- One window: open a file and it replaces what is playing; several files become a queue in natural name order;
  with "Queue the other files in the folder" on, a single file brings its folder along.
- Remembers where you stopped in files of five minutes or more ("Resumed from 12:34 · Start over").
- Subtitles (embedded, or a matching file next to the video, or dropped on the window), audio tracks, chapters,
  speed, loop and shuffle, screenshots to `Pictures\MediaForm`.
- Seek-bar previews, a mini player, full screen, always on top, the Windows media overlay and media keys, taskbar
  buttons, per-user file-type registration (Windows Settings decides the default; MediaForm never takes it).
- Photos: a folder becomes a strip you can hold an arrow through at up to 20 photos a second; zoom, pan, turn and
  slideshow; JPEG, PNG, HEIC, WebP, AVIF, TIFF, BMP, JPEG XR, icons and camera RAW through Windows' own decoders.
- Light on the machine: the program is under 1 MB; it shows its window in about 60 ms and the first frame of a
  1080p video in about 260 ms on the reference PC.

## Keys

| Key | Action |
|---|---|
| Space, K, click on the picture | Play / pause |
| Double-click on the picture, F, F11 | Full screen |
| ← / → | Back / forward 5 s (Shift: previous / next chapter) |
| J / L | Back 10 s / forward 30 s |
| , / . | Previous / next frame |
| Home / End, 0–9 | Start / near the end, 0%–90% |
| ↑ / ↓, mouse wheel | Volume |
| M | Mute |
| [ / ] / Backspace | Slower / faster / normal speed |
| N / P, Page Down / Page Up | Next / previous in the queue |
| C, V, A | Subtitles on/off, next subtitle track, next audio track |
| Ctrl+O, Ctrl+Shift+O | Open file, open folder |
| Q or Ctrl+L, Ctrl+, | Queue, Settings |
| Ctrl+M, Ctrl+T, Ctrl+S | Mini player, always on top, screenshot |
| Esc | Close a panel, leave full screen or the mini player |

## Privacy

MediaForm sends nothing anywhere except one update check each time it starts to GitHub (`api.github.com`, with the user agent
`MediaForm/<version>` and nothing about you or your PC), which you can switch off in Settings. Recent files,
resume positions and logs stay in `%APPDATA%\MediaForm`.

## Footprint

Measured on 2026-12-09 on one PC (Windows 11 Pro, AMD Radeon RX 9070 XT), release build, everything off-screen and
silent; the raw figures are in `scoreboard\2026-12-09-M2-3c70a8f\`.

| | MediaForm 0.1.0.0 | mpv 0.42 (the engine alone) | VLC 3.0.24 |
|---|---|---|---|
| Start to first picture, 1080p H.264 | 222 ms (239 ms on a fresh install) | 288 ms | 557 ms |
| CPU while playing 1080p30 (GPU decoding) | 35.0 ms/s | 48.1 ms/s | 31.1 ms/s |
| CPU while paused / idle | 0.03 / 0.04 ms/s | 0.11 / 0.03 ms/s | 3.24 / 3.33 ms/s |
| Private memory idle / playing | 55 / 90 MB | 51 / 81 MB | 7 / 70 MB |
| On disk | 102 MB | 119 MB | 188 MB |
Method: each player starts ten times in turn with a warm-up; the first picture is found by watching the window's
own pixels; CPU and memory are 30-second averages after a warm-up, with sound decoded but sent to a null output.
MediaForm's own corpus of 147 test files (every format it registers) plays in full with and without GPU decoding.
The interface draws with Windows' software device so that the GPU's memory and threads go to the video
(`docs\decisions.md`, DEC-034); a shader cache ships with the program so that a fresh install starts as fast as a
warm one (DEC-035). The Windows 11 Media Player could not be installed on the test PC (DEC-013).
## Building

Windows 11 x64, Rust 1.96 (pinned in `rust-toolchain.toml`), Visual Studio Build Tools with the Windows SDK, 7-Zip;
Inno Setup 6 for the installer. From the repository root:

```powershell
scripts\fetch-engine.ps1     # the pinned playback engine into engine\bin (fails closed on any mismatch)
scripts\check.ps1            # format, lint, tests, privacy scan
scripts\build.ps1 -Zip       # dist\win-x64 and the portable zip (-Installer: the setup; -Sign: its signed manifest)
scripts\dev.ps1 clip.mkv     # build and run a development instance
cargo run -p mf-check -- doctor
cargo run -p mf-check -- ui run tests\ui    # the interface cases, off-screen and silent
```

Measuring and testing (everything automated runs off-screen and silent):

```powershell
scripts\gate.ps1 M1          # a milestone's gates, written to scoreboard\<date>-M1-<commit>\
tools\corpus\make-corpus.ps1 # the test files (needs ffmpeg), then: cargo run -p mf-check -- corpus [--hw]
scripts\update-drill.ps1     # the updater end to end against a local stand-in for GitHub
scripts\test-installer.ps1   # install, upgrade and uninstall, silently
scripts\test-robustness.ps1  # engine missing, no GPU, a panic, bad settings
```

Releasing (the owner): `scripts\new-signing-key.ps1` once, then `scripts\release.ps1 -Version x.y.z.w`, which
asks before it pushes; the tag starts `.github\workflows\release.yml`.

## Licence

MediaForm's own code is under the MIT licence (`LICENSE`). The playback engine (`libmpv-2.dll`, mpv and FFmpeg)
is a separate library under LGPL-2.1-or-later; see [`THIRD-PARTY-NOTICES.md`](THIRD-PARTY-NOTICES.md).
