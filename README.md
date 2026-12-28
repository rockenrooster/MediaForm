<p align="center">
  <img src="docs/images/icon.png" width="96" alt="MediaForm">
</p>

<h1 align="center">MediaForm</h1>

<p align="center">
  <b>A fast, light media player for Windows.</b><br>
  Double-click a video, song or photo and it is showing almost at once, in a quiet window with the controls you expect and nothing else.
</p>

<p align="center">
  <a href="https://github.com/rockenrooster/MediaForm/releases/latest"><img alt="Download the latest release" src="https://img.shields.io/github/v/release/rockenrooster/MediaForm?label=download&color=e8607a"></a>
  <img alt="Windows 10 and 11" src="https://img.shields.io/badge/Windows-10%20%7C%2011-7a5cff">
  <a href="LICENSE"><img alt="MIT licence" src="https://img.shields.io/badge/licence-MIT-3fb1a3"></a>
</p>

<p align="center">
  <img src="docs/images/player.jpg" width="860" alt="MediaForm playing a video, paused at 0:39, with the controls bar along the bottom">
</p>

MediaForm is written in Rust around the mpv playback engine. It is meant to replace the Windows 11 Media Player app
for everyday playback, not VLC or MPC-HC: the program is under 1 MB, its window shows in about 60 ms, and the first
frame of a 1080p video in about a quarter of a second.

## Install

1. Download **`MediaForm-Setup.exe`** from the [latest release](https://github.com/rockenrooster/MediaForm/releases/latest)
   and run it. It installs for your user only (no administrator rights). Prefer no installer? The
   `MediaForm-<version>-windows-x64.zip` is portable: unzip it anywhere and run `MediaForm.exe`.
2. To open your videos and music with it, go to Windows **Settings > Apps > Default apps** and pick MediaForm for the
   file types you want. The installer offers MediaForm for video and audio files; Windows decides the default, and
   MediaForm never takes it by itself.

> Windows may say "Windows protected your PC" the first time, because the installer is not signed with a paid
> certificate. Click **More info**, then **Run anyway**.

MediaForm checks for a new version when it starts and offers it in a banner; updates are verified against the
project's signing key before they are installed.

## What it does

- **Plays almost everything** with the graphics card decoding where it can: H.264, HEVC (also 10-bit), AV1, VP8/VP9,
  MPEG-1/2/4, Theora, WMV, ProRes, MJPEG; AAC, MP3, FLAC, Opus, Vorbis, WAV, WMA, ALAC, AC-3, WavPack; in MP4, MKV,
  WebM, MOV, AVI, FLV, TS, MPG, OGG, ASF and more.
- **One window.** Open a file and it replaces what is playing; several files become a queue in natural name order.
  With "Queue the other files in the folder" on, a single file brings its folder along. The queue plays on by itself
  unless "Play the next file automatically" is off; at its end a Replay button plays it again.
- **Remembers where you stopped** in files of five minutes or more ("Resumed from 12:34 · Start over").
- **Subtitles** (embedded, a matching file next to the video, or dropped on the window), audio tracks, chapters, speed,
  loop and shuffle, and screenshots to `Pictures\MediaForm`.
- **Seek-bar previews**, a mini player, full screen, always on top, the Windows media overlay and media keys, and
  taskbar buttons.
- **Music** shows its cover, title, artist and album.
- **Photos:** a folder becomes a strip you can hold an arrow through at up to 20 photos a second; zoom, pan, turn and
  slideshow. JPEG, PNG, HEIC, WebP, AVIF, TIFF, BMP, JPEG XR, icons and camera RAW through Windows' own decoders;
  JPEG XL, JPEG 2000, Photoshop, Targa, OpenEXR, Radiance HDR, DDS, QOI and more through MediaForm's.

<table>
  <tr>
    <td><img src="docs/images/seek-preview.jpg" alt="Hovering over the seek bar shows a preview of the frame at 1:08"></td>
    <td><img src="docs/images/tracks.jpg" alt="The Subtitles and audio menu: the audio track, subtitles off, and Add subtitle file"></td>
  </tr>
  <tr>
    <td align="center">Seek-bar previews</td>
    <td align="center">Subtitles and audio tracks</td>
  </tr>
  <tr>
    <td><img src="docs/images/music.jpg" alt="A song playing: its cover art with the title, artist and album beside it"></td>
    <td><img src="docs/images/photos.jpg" alt="A photo shown full size, photo 3 of 6 in its folder, with zoom and slideshow buttons"></td>
  </tr>
  <tr>
    <td align="center">Music with its cover</td>
    <td align="center">Photos, one folder at a time</td>
  </tr>
</table>

More in the [user guide](docs/user-guide.md).

## Keys

| Key | Action |
|---|---|
| Space, K, click on the picture | Play / pause |
| Double-click on the picture, F, F11, Alt+Enter | Full screen |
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
| Ctrl+M, Ctrl+T | Mini player, always on top |
| Ctrl+S, Ctrl+C | Save a screenshot, copy the picture (frame, cover or photo) |
| Esc | Close a panel, leave full screen or the mini player |
| ↑ / ↓, Enter, Delete | In an open menu or panel: move, choose, remove from the queue |

Photos have their own keys (zoom, turn, slideshow): see the [user guide](docs/user-guide.md#photos).

## Privacy

MediaForm sends nothing anywhere except one update check each time it starts to GitHub (it reads the latest release's
signed manifest from `github.com`, with the user agent `MediaForm/<version>` and nothing about you or your PC), which you
can switch off in Settings. Recent files,
resume positions and logs stay in `%APPDATA%\MediaForm`.

## How light it is

Measured on 2026-12-09 on one PC (Windows 11 Pro, AMD Radeon RX 9070 XT), release build, everything off-screen and
silent; the raw figures are in `scoreboard\2026-12-09-M2-3c70a8f\`.

| | MediaForm 0.1.0.0 | mpv 0.42 (the engine alone) | VLC 3.0.24 |
|---|---|---|---|
| Start to first picture, 1080p H.264 | 222 ms (239 ms on a fresh install) | 288 ms | 557 ms |
| CPU while playing 1080p30 (GPU decoding) | 35.0 ms/s | 48.1 ms/s | 31.1 ms/s |
| CPU while paused / idle | 0.03 / 0.04 ms/s | 0.11 / 0.03 ms/s | 3.24 / 3.33 ms/s |
| Private memory idle / playing | 55 / 90 MB | 51 / 81 MB | 7 / 70 MB |
| On disk | 102 MB | 119 MB | 188 MB |

Method: each player starts ten times in turn with a warm-up; the first picture is found by watching the window's own
pixels; CPU and memory are 30-second averages after a warm-up, with sound decoded but sent to a null output.
MediaForm's own corpus of 147 test files (every format it registers) plays in full with and without GPU decoding.
The interface draws with Windows' software device so that the GPU's memory and threads go to the video
(`docs\decisions.md`, DEC-034); a shader cache ships with the program so that a fresh install starts as fast as a
warm one (DEC-035). The Windows 11 Media Player could not be installed on the test PC (DEC-013).

Where the work stands: [`docs/STATUS.md`](docs/STATUS.md); the plan: [`PLAN.md`](PLAN.md); every measured result:
`scoreboard\`.

<details>
<summary><b>Build from source</b></summary>

Windows 11 x64, Rust (pinned in `rust-toolchain.toml`), Visual Studio Build Tools with the Windows SDK, 7-Zip;
Inno Setup 6 for the installer. From the repository root:

```powershell
scripts\fetch-engine.ps1     # the pinned playback engine into engine\bin (fails closed on any mismatch)
scripts\check.ps1            # format, lint, tests, privacy scan
scripts\build.ps1 -Zip       # dist\win-x64 and the portable zip (-Installer: the setup; -Sign: its signed manifest)
scripts\dev.ps1 clip.mkv     # build and run a development instance
cargo run -p mf-check -- doctor
cargo build --release
cargo run --release -p mf-check -- ui run tests\ui --jobs 6    # the interface cases, off-screen and silent
```

Measuring and testing (everything automated runs off-screen and silent):

```powershell
scripts\gate.ps1 M1          # a milestone's gates, written to scoreboard\<date>-M1-<commit>\
tools\corpus\make-corpus.ps1 # the test files (needs ffmpeg), then: cargo run -p mf-check -- corpus [--hw]
scripts\update-drill.ps1     # the updater end to end against a local stand-in for GitHub
scripts\test-installer.ps1   # install, upgrade and uninstall, silently
scripts\test-robustness.ps1  # engine missing, no GPU, a panic, bad settings
```

Releasing (the owner): `scripts\new-signing-key.ps1` once, then `scripts\release.ps1 -Version x.y.z.w`, which asks
before it pushes; the tag starts `.github\workflows\release.yml`.

</details>

## Licence

MediaForm's own code is under the MIT licence (`LICENSE`). The playback engine (`libmpv-2.dll`, mpv and FFmpeg) is a
separate library under LGPL-2.1-or-later; see [`THIRD-PARTY-NOTICES.md`](THIRD-PARTY-NOTICES.md).
