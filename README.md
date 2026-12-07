# MediaForm

A fast, light media player for Windows, written in Rust around the mpv engine. Double-click a video or
audio file and it is playing almost at once, in a quiet window with the controls people expect and
nothing else.

**Status:** in development. See [`PLAN.md`](PLAN.md) for the plan and [`docs/STATUS.md`](docs/STATUS.md)
for where the work stands.

## Building

Windows 11 x64, Rust 1.96 (pinned in `rust-toolchain.toml`), Visual Studio Build Tools with the Windows SDK,
7-Zip. From the repository root:

```powershell
scripts\fetch-engine.ps1     # the pinned playback engine into engine\bin
scripts\check.ps1            # format, lint, tests, privacy scan
cargo run -p mf-check -- doctor
```

## Licence

MediaForm's own code is under the MIT licence (`LICENSE`). The playback engine (`libmpv-2.dll`, mpv and
FFmpeg) is a separate library under LGPL-2.1-or-later; see `THIRD-PARTY-NOTICES.md` once releases exist.
