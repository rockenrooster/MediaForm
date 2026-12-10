# Third-party notices

MediaForm's own code is under the MIT licence (`LICENSE.txt`). MediaForm.exe is written in Rust and links the Rust
standard library (MIT or Apache-2.0) and these crates statically; this list is made by `scripts\build.ps1` from the
dependency graph.

| Crate | Version | Licence |
|---|---|---|
| `itoa` | 1.0.19 | MIT OR Apache-2.0 |
| `memchr` | 2.8.4 | Unlicense OR MIT |
| `serde` | 1.0.229 | MIT OR Apache-2.0 |
| `serde_core` | 1.0.229 | MIT OR Apache-2.0 |
| `serde_json` | 1.0.157 | MIT OR Apache-2.0 |
| `windows` | 0.101.0 | MIT OR Apache-2.0 |
| `windows-collections` | 0.101.0 | MIT OR Apache-2.0 |
| `windows-core` | 0.101.0 | MIT OR Apache-2.0 |
| `windows-future` | 0.101.0 | MIT OR Apache-2.0 |
| `windows-link` | 0.101.0 | MIT OR Apache-2.0 |
| `windows-numerics` | 0.101.0 | MIT OR Apache-2.0 |
| `windows-reference` | 0.101.0 | MIT OR Apache-2.0 |
| `windows-result` | 0.101.0 | MIT OR Apache-2.0 |
| `windows-strings` | 0.101.0 | MIT OR Apache-2.0 |
| `windows-threading` | 0.101.0 | MIT OR Apache-2.0 |
| `windows-time` | 0.101.0 | MIT OR Apache-2.0 |
| `zmij` | 1.0.23 | MIT |

## The playback engine: `libmpv-2.dll`

`libmpv-2.dll` is mpv's library, built by MediaForm's own recipe (`engine/build/` in this repository) and
distributed as a separate file that MediaForm loads at run time.

- Build: `mediaform-engine-0.42.0-mf2`, mpv commit `afd386480c27e8556e9fdef503a9ca82ab754d4f` with FFmpeg 9.1,
  libplacebo, libass and the libraries they use, configured without any GPL-only or non-free component.
- Licence: GNU Lesser General Public License, version 2.1 or later (`LICENSE.LGPL-2.1.txt`, beside the program).
  Every library inside it is named, with its licence text, in `THIRD-PARTY-ENGINE.txt` (beside the program).
- Corresponding source: every source archive, the patch and the build recipe are published as
  `mediaform-engine-0.42.0-mf2-sources.zip` on the release `engine-0.42.0-mf2`:
  https://github.com/rockenrooster/MediaForm/releases/tag/engine-0.42.0-mf2
- You may replace `libmpv-2.dll` with another build of the same client API (2.7 or later); MediaForm loads
  whichever file is in its folder.
