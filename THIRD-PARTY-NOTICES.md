# Third-party notices

MediaForm's own code is under the MIT licence (`LICENSE.txt`). MediaForm.exe is written in Rust and links the
Rust standard library and these crates statically: `windows`, `windows-core` and their support crates
(MIT or Apache-2.0), `serde` and `serde_json` (MIT or Apache-2.0).

## The playback engine: `libmpv-2.dll`

`libmpv-2.dll` is mpv's library build, distributed unmodified as a separate file that MediaForm loads at run time.

- Build: `mpv-dev-lgpl-x86_64-20261207-git-afd386480c` from the `zhongfly/mpv-winbuild` project
  (the "lgpl" variant, which leaves out every GPL-only component).
- mpv version `v0.42.0-269-gafd386480`, commit `afd386480c27e8556e9fdef503a9ca82ab754d4f`.
- Licence: GNU Lesser General Public License, version 2.1 or later. The library contains FFmpeg and other libraries
  under the LGPL and permissive licences; their notices and the corresponding source are published by the build
  project and by mpv (https://github.com/mpv-player/mpv) and FFmpeg (https://ffmpeg.org).
- You may replace `libmpv-2.dll` with another build of the same client API (2.7 or later); MediaForm loads
  whichever file is in its folder.

<!-- ponytail: this file names the engine build as a whole. The per-library notices are generated from MediaForm's
own engine build in M6.3 (plans/03-platform-release.md §6); until then the prebuilt's project is the reference. -->