# 00 — Research and evidence

Part of [`PLAN.md`](../PLAN.md). Reference only: what was read, measured and verified on **2026-12-07** while the plan was written. Labels: **[measured]** on the reference machine; **[verified]** read in source or in the binary; **[reported]** stated by a project or a news site; **[estimate]** judgement.

Re-check anything here before relying on it for a new decision: versions move.

## 1. The engine: mpv and libmpv

### 1.1 Release state

- mpv **0.42.0** was released in early November 2026 [reported: Phoronix, Ubuntu Handbook]. Its release notes list "D3D11 render API backend for libmpv" among the highlights, and under Features/New: "libmpv: add D3D11 render API backend" [verified: `RELEASE_NOTES` on master].
- mpv 0.41.0 added `--d3d11-output-mode` and `--d3d11-composition-size` [verified: `DOCS/interface-changes.rst`].
- Other 0.42 items that matter here: `hwdec_d3d11va: support 4:4:4 and high bit depth zero-copy formats`; `osdep/win32/smtc` fixes; `input/dnd: move built-in drag and drop handling to mpv client` with a new `--input-builtin-drag-and-drop`; `loadfile` gained a `play` flag and `append-play` is now deprecated; `--tls-verify` on by default.

### 1.2 The render API (`include/mpv/render.h`, `render_d3d11.h`) [verified]

- Backends: `MPV_RENDER_API_TYPE_D3D11` = `"d3d11"`, `"opengl"`, `"sw"`.
- Parameter ids used by this plan: `MPV_RENDER_PARAM_API_TYPE` = 1, `ADVANCED_CONTROL` = 10, `NEXT_FRAME_INFO` = 11, `BLOCK_FOR_TARGET_TIME` = 12, `SKIP_RENDERING` = 13, `SW_SIZE` = 17, `SW_FORMAT` = 18, `SW_STRIDE` = 19, `SW_POINTER` = 20, `D3D11_INIT_PARAMS` = 21, `D3D11_FBO` = 22, `RENDERER` = 23. Copy the numbers from the vendored header, not from this file.
- `MPV_RENDER_PARAM_RENDERER`: `"gpu-next"` (recommended) or `"gpu"`. If omitted, `gpu-next` is used when it initialises on the backend, else `gpu`.
- `mpv_d3d11_init_params { void *device; }` (an `ID3D11Device*`; libmpv adds its own reference). `mpv_d3d11_fbo { void *tex; }` (an `ID3D11Texture2D*` on the same device, `D3D11_BIND_RENDER_TARGET`, `D3D11_USAGE_DEFAULT`, not multisampled, not an array, not mipmapped; BGRA8, RGBA8, R10G10B10A2 and RGBA16F are supported; **sRGB formats are not**).
- "mpv renders with the immediate context of the device and does not restore its state." "Any thread may call the mpv_render_* functions with this backend … Other threads must not use the immediate context while an mpv_render_* function runs."
- "d3d11va decodes on the device passed in `mpv_d3d11_init_params` from mpv's decoder thread, and mpv enables multithread protection on the device for it. A device created with `D3D11_CREATE_DEVICE_SINGLETHREADED` does not support this."
- General rules: create the render context before playback starts; only one per core; free it before the core is destroyed; the render thread must not call other libmpv functions or wait on a thread that does; the update callback must not call libmpv at all.
- In the `gpu-next` render backend the target is treated as an SDR monitor: "There is no display to take a color space from and none to hint one to" (`video/out/gpu_next/libmpv_gpu_next.c`). HDR output therefore needs the embedder to describe the target through options: backlog.
- The software backend takes a size, a format (`"bgr0"` and friends), a stride and a pointer per render call; it is documented as simple and slow, which is fine for thumbnail-sized frames.

### 1.3 Composition mode (fallback F2) [verified: `video/out/d3d11/context.c`, `w32_common.c`, `DOCS/man/options.rst`, `input.rst`]

- `--d3d11-output-mode=composition` creates a swap chain with no window. The size comes from `--d3d11-composition-size=<WxH>`, read again on reconfiguration.
- The property `display-swapchain` returns the swap chain's address as an int64. It is the VO's raw pointer (`vo->display_swapchain`), set at VO initialisation and cleared at uninitialisation; the property does not add a reference. An embedder must take its own reference at once and must expect the object to be replaced whenever the VO is recreated.
- In this mode mpv's window code is skipped entirely and the target colour space is reported as unknown.

### 1.4 Window embedding (fallback F3) [verified: `video/out/w32_common.c`]

- With `--wid=<HWND>` mpv creates a `WS_CHILD | WS_VISIBLE` window inside the given parent and sizes it to the parent's client area.
- mpv disables its own child window when embedded (`EnableWindow(w32->window, 0)`), so mouse input reaches the parent.
- `IDCompositionDevice::CreateTargetForHwnd(hwnd, topmost = TRUE, …)` displays a visual tree above a window's child windows [reported: Microsoft's documentation of the parameter]. That is what would let the same interface layer sit over an embedded mpv window.

### 1.5 Options, commands and properties named in the plan [verified to exist in the 0.42 manual]

Options: `vo`, `hwdec` (default `no`; `auto` = `auto-safe`), `config`, `load-scripts`, `osc`, `load-stats-overlay`, `load-commands`, `load-auto-profiles`, `load-select`, `load-context-menu`, `load-positioning`, `ytdl`, `input-default-bindings`, `input-builtin-drag-and-drop`, `input-media-keys`, `input-vo-keyboard`, `input-cursor`, `media-controls` ("Default: yes (except for libmpv)"), `terminal`, `msg-level`, `idle`, `keep-open`, `force-window`, `autocreate-playlist=<no|filter|same>`, `directory-filter-types`, `save-position-on-quit`, `watch-later-dir`, `watch-later-options`, `resume-playback`, `audio-display`, `audio-client-name`, `volume`, `volume-max`, `mute`, `speed`, `pause`, `start`, `loop-file`, `loop-playlist`, `shuffle`, `sub-auto`, `sub-pos`, `sub-visibility`, `slang`, `alang`, `screenshot-dir`, `screenshot-format`, `screenshot-template`, `image-display-duration`, `gpu-shader-cache` (default yes), `gpu-shader-cache-dir`, `video-timing-offset`, `video-sync`, `hr-seek`, `demuxer-readahead-secs`, `cache`, `vd-lavc-skipframe`, `vd-lavc-fast`, `sws-fast`, `load-unsafe-playlists`, `use-filedir-conf`, `d3d11va-zero-copy`, `stop-screensaver`, `aid`, `sid`, `vid`.

Commands: `loadfile <url> [<flags> [<index> [<options>]]]` (flags `replace`, `append`, `insert-next`, `insert-at`, `play`, combinable as `append+play`), `loadlist`, `playlist-next`, `playlist-prev`, `playlist-play-index`, `playlist-remove`, `playlist-move`, `playlist-clear`, `playlist-shuffle`, `playlist-unshuffle`, `seek <target> [<flags>]`, `frame-step`, `frame-back-step`, `stop`, `quit`, `set`, `add`, `cycle`, `cycle-values`, `sub-add`, `audio-add`, `video-reload`, `rescan-external-files`, `screenshot`, `screenshot-to-file`, `screenshot-raw [<flags> [<format>]]` (returns a node map with `w`, `h`, `stride`, `format` and a byte-array `data`; default format `bgr0`), `write-watch-later-config`, `delete-watch-later-config`.

Properties: `time-pos`, `duration`, `percent-pos`, `pause`, `core-idle`, `idle-active`, `eof-reached`, `seeking`, `paused-for-cache`, `seekable`, `media-title`, `filename`, `path`, `metadata`, `chapter`, `chapters`, `chapter-list`, `track-list`, `current-tracks/...`, `playlist`, `playlist-pos`, `playlist-count`, `volume`, `mute`, `speed`, `aid`, `sid`, `vid`, `video-params`, `video-out-params`, `dwidth`, `dheight`, `audio-params`, `hwdec-current`, `vo-configured`, `current-vo`, `current-ao`, `frame-drop-count`, `decoder-frame-drop-count`, `mistimed-frame-count`, `vo-delayed-frame-count`, `estimated-vf-fps`, `container-fps`, `estimated-frame-number`, `audio-device`, `audio-device-list`, `file-format`, `file-size`, `mpv-version`, `mpv-configuration`, `ffmpeg-version`, `libass-version`, `display-swapchain`, `window-id`.

`--save-position-on-quit` saves on quit and when `loadfile` replaces the playlist, but **not** when moving to the next playlist entry. The manual documents this.

### 1.6 What mpv's own Windows integration does [verified: `osdep/win32/smtc.cpp`, `osdep/w32_register.c`]

- Built-in SMTC creates its own hidden window (class title "mpv smtc"), calls `ISystemMediaTransportControlsInterop::GetForWindow`, publishes status, title, artist, album, thumbnail (through `StorageFile.GetThumbnailAsync`) and timeline, and handles the buttons. It is off by default for libmpv. This plan implements the same in Rust (D12) and keeps `media-controls=no`; the file is a useful reference for which engine properties feed which SMTC fields.
- `--register` writes `Software\Classes\Applications\<exe>` (with `SupportedTypes`), per-type ProgIDs with `shell\open\command`, `Software\Clients\Media\<name>\Capabilities` and `Software\RegisteredApplications`, under HKLM when elevated and HKCU otherwise. `plans/03-platform-release.md` §4 follows the same shape with MediaForm's names.

## 2. Prebuilt engine binaries [measured]

| | |
|---|---|
| Source | `zhongfly/mpv-winbuild`, release `2026-12-07-afd386480c` |
| Asset | `mpv-dev-lgpl-x86_64-20261207-git-afd386480c.7z` |
| URL | `https://github.com/zhongfly/mpv-winbuild/releases/download/2026-12-07-afd386480c/mpv-dev-lgpl-x86_64-20261207-git-afd386480c.7z` |
| Size / SHA-256 | 29,387,140 bytes / `9be6211ccbe3eb44a1debcfe88de46f02976b142b152a0c661cc42f9b551d6a0` (matches the digest GitHub reports for the asset) |
| mpv | `v0.42.0-269-gafd386480`, commit `afd386480c27e8556e9fdef503a9ca82ab754d4f`; FFmpeg from git `8f9c58449` (per the release's asset names) |
| Contents | `libmpv-2.dll` 102,654,464 bytes; `libmpv.dll.a`; `include\mpv\client.h`, `render.h`, `render_gl.h`, `stream_cb.h`. **No `render_d3d11.h`.** |
| In the DLL | The exports `mpv_render_context_create/render/update/report_swap/set_update_callback/free` and the string "Texture was not created with D3D11_BIND_RENDER_TARGET", which exists only in the D3D11 render backend. Strings for gpu-next, libplacebo, shaderc, libass, uchardet, lcms2, LuaJIT, libcurl, libbluray, Vulkan are present. |

- The same release also offers GPL packages, `x86_64-v3` variants, a matching stand-alone `mpv-x86_64-…7z` (the floor for measurements) and FFmpeg-only packages. `shinchiro/mpv-winbuild-cmake` publishes equivalent GPL builds daily (`mpv-dev-x86_64-20261207-git-afd386480c.7z`, 30.6 MB).
- Both are nightlies of git master. Old releases are pruned, exact dependency commits live in CI logs that expire, and the "lgpl" label was not audited here. That is acceptable for development and is why public releases use MediaForm's own build (D4, M6).
- Not checked: whether the LGPL build's FFmpeg is LGPL-2.1 or LGPL-3 (`--enable-version3`), and which optional libraries are really linked rather than merely named in strings. `mfcheck doctor` prints the engine's `mpv-configuration` and enabled-feature list to settle it (G0.2).

## 3. The reference machine [measured]

- Windows 11 Pro 10.0.26300; Radeon RX 9070 XT, driver 32.0.32015.16001; 2560×1440 at 60 Hz.
- Rust 1.96.0 (2026-05-25), Cargo 1.96.0; toolchains `stable`, `1.94.1`, `1.96.0` for `x86_64-pc-windows-msvc`.
- crates.io on this date: `windows` 0.101.0, `windows-sys` 0.101.0, `embed-resource` 3.0.12, `libmpv2` 7.0.1 (not used), `libloading` 0.9.1 (not used).
- On PATH: ffmpeg, ffprobe, 7z, gh, winget, wsl. Not on PATH: mpv, cl, docker, podman, ISCC (Inno Setup 6 is installed per user).
- `Get-AppxPackage Microsoft.ZuneMusic` returns nothing: the Windows 11 Media Player app is not installed. Installed codec packages: `Microsoft.HEVCVideoExtension` 2.5.48.0 (and `HEVCVideoExtensions` 2.4.151.0), `Microsoft.AV1VideoExtension` 2.0.35.0, `Microsoft.VP9VideoExtensions` 1.2.48.0, `Microsoft.MPEG2VideoExtension` 1.2.32.0. No `WebMediaExtensions`.
- The legacy `wmplayer.exe` exists. Current handlers: `.mp4` → `VLC.mp4`, `.mkv` → `mplayerc64.mkv`, `.mp3` → `WMP11.AssocFile.MP3`, `.flac` → `WMP11.AssocFile.FLAC`.
- The Store id expected for the Windows 11 Media Player app is `9WZDNCRFJ3PT` [estimate from memory]; verify with `winget search "Windows Media Player" --source msstore` before installing.

## 4. The owner's own patterns this plan reuses

| What | Where (sibling folders on the development PC) |
|---|---|
| Updater specification | `..\FastTaskMgr\updater.md` |
| Updater in Rust: WinHTTP, CNG signature check, trust tests | `..\FastTaskMgr\rust\crates\ftm-core\src\update\` (`mod.rs`, `crypto.rs`, `http.rs`) and `..\FastTaskMgr\rust\crates\ftm-core\tests\update_trust.rs` |
| Workspace profile, static CRT, pinned toolchain, `build.rs` (icon, version, manifest, delay-loaded DLLs), application manifest | `..\FastTaskMgr\rust\` |
| Inno Setup script with silent relaunch | `..\FastTaskMgr\installer\FastTaskMgrRust.iss` |
| Release workflow on tag push, signing secret, release notes from the changelog | `..\FastTaskMgr\.github\workflows\release.yml` |
| A self-built LGPL engine bundle: container build, lock file, fail-closed fetch script, generated notices, sources published as a release | `..\MediaVerifier\plans\17-bundled-ffmpeg.md`, `..\MediaVerifier\deps\ffmpeg\`, `..\MediaVerifier\scripts\Get-FfmpegBundle.ps1`, `..\MediaVerifier\THIRD-PARTY-NOTICES.md` |
| Signing-key script | `..\MediaVerifier\scripts\New-UpdateSigningKey.ps1` |
| Measuring and screenshot scripts | the owner's `csharp-to-rust` Claude skill, `scripts\measure-app.ps1` and `scripts\capture-window.ps1` (vendored into `tools\measure\` in M0.1) |
| Native Win32 UI lessons (window procedure pattern, re-entrancy, DPI, dark mode, crash classes, start-up tricks) | the same skill's `references\native-ui.md`, `rust-on-windows.md`, `verification.md`, `build-and-release.md` |

FastTaskMgr's measured footprint with this approach: 55–75 ms to first frame and about 5 MB private memory, with an exe under 1 MB [reported in the skill's notes].

## 5. Decisions considered and declined

| Option | Why not |
|---|---|
| A player core in Rust on FFmpeg's libraries | Owner decision. Several times the work, with a long tail of sync, seeking and subtitle bugs that mpv has already paid for. |
| Windows codecs only (Media Foundation) | Owner decision. Cannot meet "any format"; it would have the opponent's limits. |
| The OpenGL render API | Needs ANGLE or copy-back decoding to use D3D11VA on Windows; no path to HDR; superseded by the D3D11 backend. |
| A GUI framework (egui, Slint, iced, a WebView) | Start-up and memory cost; none solves controls-over-GPU-video better than composition does. |
| Drawing the controls into the video swap chain with Direct2D | Couples interface repaints to video frames and shares a graphics device with the engine, which does not restore device state. Separate composition layers avoid both. |
| The `libmpv2` bindings crate | Link-time dependency on an import library, and it predates the D3D11 render API. |
| mpv's built-in media-key support | Off by default for libmpv, tied to optional C++/WinRT build support, and it cannot raise our window. |

## 6. Sources

- mpv repository, master at `afd386480c` (2026-12-07): `RELEASE_NOTES`, `include/mpv/render.h`, `include/mpv/render_d3d11.h`, `include/mpv/client.h`, `video/out/d3d11/libmpv_d3d11.c`, `video/out/gpu_next/libmpv_gpu_next.c`, `video/out/d3d11/context.c`, `video/out/d3d11/hwdec_d3d11va.c`, `video/out/w32_common.c`, `osdep/win32/smtc.cpp`, `osdep/w32_register.c`, `DOCS/man/options.rst`, `DOCS/man/input.rst`, `DOCS/interface-changes.rst` — <https://github.com/mpv-player/mpv>
- <https://github.com/zhongfly/mpv-winbuild/releases> and <https://github.com/shinchiro/mpv-winbuild-cmake/releases>
- <https://phoronix.com/news/MPV-0.42-Released>, <https://ubuntuhandbook.org/index.php/2026/11/mpv-0-42-0-released-right-click-menu-wayland/>, <https://www.fosslinux.com/163570/mpv-0-42-released-dvd-menus-hdr-wayland.htm>
- <https://sources.debian.org/src/mpv/0.41.0-2/DOCS/interface-changes.rst>
