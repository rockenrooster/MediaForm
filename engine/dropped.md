# What MediaForm's own engine does not do (plans/03-platform-release.md §6.3)

The prebuilt engine (`mpv-dev-lgpl-x86_64-20261207-git-afd386480c`) could do more than MediaForm's own build
(`engine\build\`). Everything it drops is listed here with the reason and what a user would notice. Every corpus row
passes on the own build in software and in hardware decoding (147 of 147 each), so no row is dropped. The owner reads
this list before gate G6.2 is declared passed.

| Dropped | In the prebuilt as | Why | What a user notices |
|---|---|---|---|
| Network streams (HTTP, HTTPS, FTP, RTSP, RTMP, HLS, YouTube via yt-dlp) | `libcurl`, FFmpeg network protocols, `ytdl` | MediaForm plays local files only (PLAN §0 rule 8: no network features); a file can never cause network access | URLs cannot be opened (MediaForm never offered it) |
| Discs (DVD and Blu-ray navigation, audio CD) | `libbluray`, `dvdnav`, `cdda` | Not a MediaForm feature | `dvd://`, `bd://` and `cdda://` do not open; ripped files do |
| Archives (playing files inside ZIP, RAR, 7z) | `libarchive` | Not a MediaForm feature | Files must be extracted first |
| Scripting (Lua, JavaScript), the on-screen controller, the statistics overlay, user scripts and C plugins | `luajit`, `javascript`, `cplugins` | MediaForm draws its own interface; no plugin or scripting system (PLAN §0 rule 8) | Nothing: MediaForm never loaded scripts |
| Other video outputs and back-ends: OpenGL, ANGLE, Vulkan, Direct3D 9 decoding interop, SDL, sixel | `gl*`, `egl-angle*`, `vulkan`, `vk-khr-display`, `d3d9-hwaccel`, `sdl2-gamepad`, `sixel` | MediaForm renders through Direct3D 11 only (PLAN D5) | Nothing |
| Vendor decoders outside D3D11VA: CUDA/NVDEC, VAAPI on Windows, AMD AMF | `cuda-hwaccel`, `cuda-interop`, `vaapi*`, `amf` | D3D11VA covers NVIDIA, AMD and Intel on Windows | Nothing on supported GPUs; anything D3D11VA cannot decode falls back to software |
| ICC colour management | `lcms2` | Optional in the plan's list of drops | Colours are not corrected for a calibrated monitor's ICC profile |
| Subtitle code-page guessing | `uchardet` | Not in the plan's list of features to keep | A subtitle file in a legacy 8-bit code page (for example Windows-1251 or Shift-JIS) that is not UTF-8 may show wrong characters; UTF-8 and UTF-16 subtitles, and subtitles inside video files, are unaffected |
| JPEG through libjpeg; image scaling through zimg | `jpeg`, `zimg`, `zimg-st428` | FFmpeg's own MJPEG encoder and scaler do the same jobs | Nothing |
| VapourSynth filters, `subrandr` subtitles, `libavdevice` capture devices, SIMD `vector` extensions, debug build info | `vapoursynth`, `subrandr`, `libavdevice`, `vector`, `debug`, `build-date` | Not used by MediaForm | Nothing |
| Formats that need extra libraries: tracker music (MOD, XM, IT, S3M), game music (NSF, SPC, VGM), JPEG XL (MediaForm has a decoder of its own, `mf_jxl.dll`), teletext, ARIB captions | FFmpeg built with `libopenmpt`, `libgme`, `libjxl`, `libzvbi`, `libaribcaption` and others | Each is another library and licence for formats outside a media player's everyday use | Those files do not open, or their teletext or ARIB captions do not show |

Kept: every FFmpeg decoder, demuxer, parser and bitstream filter that needs no extra library; D3D11VA and DXVA2;
AV1 in software through dav1d; zlib; libass with DirectWrite fonts; libplacebo with Direct3D 11; WASAPI; iconv for
subtitle code pages given explicitly.
