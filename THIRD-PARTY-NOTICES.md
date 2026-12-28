# Third-party notices

MediaForm's own code is under the MIT licence (`LICENSE.txt`). MediaForm.exe is written in Rust and links the Rust
standard library (MIT or Apache-2.0) and these crates statically, as does its JPEG XL decoder `mf_jxl.dll`; this list
is made by `scripts\build.ps1` from the dependency graph.

| Crate | Version | Licence |
|---|---|---|
| `array-init` | 2.1.0 | MIT OR Apache-2.0 |
| `byteorder` | 1.5.1 | Unlicense OR MIT |
| `itoa` | 1.0.19 | MIT OR Apache-2.0 |
| `jxl` | 0.8.0 | BSD-3-Clause |
| `jxl_simd` | 0.8.0 | BSD-3-Clause |
| `jxl_transforms` | 0.8.0 | BSD-3-Clause |
| `memchr` | 2.8.4 | Unlicense OR MIT |
| `num-traits` | 0.2.19 | MIT OR Apache-2.0 |
| `serde` | 1.0.229 | MIT OR Apache-2.0 |
| `serde_core` | 1.0.229 | MIT OR Apache-2.0 |
| `serde_json` | 1.0.157 | MIT OR Apache-2.0 |
| `thiserror` | 2.0.26 | MIT OR Apache-2.0 |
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

## The JPEG XL decoder: `mf_jxl.dll`

`mf_jxl.dll` is a thin layer of MediaForm's own over the `jxl` crates (jxl-rs, https://github.com/libjxl/jxl-rs),
which are under this licence:

```text
Copyright (c) the JPEG XL Project Authors.
All rights reserved.

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are met:

1. Redistributions of source code must retain the above copyright notice, this
   list of conditions and the following disclaimer.

2. Redistributions in binary form must reproduce the above copyright notice,
   this list of conditions and the following disclaimer in the documentation
   and/or other materials provided with the distribution.

3. Neither the name of the copyright holder nor the names of its
   contributors may be used to endorse or promote products derived from
   this software without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS"
AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE
IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE
FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL
DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR
SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER
CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY,
OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
```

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
