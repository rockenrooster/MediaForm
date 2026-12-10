# M6 gate run, 2026-12-10 02:45

Commit 030a203, independent re-run from a clean checkout. Engine mpv-dev-lgpl-x86_64-20261207-git-afd386480c (lock 4e1eaadf7d9a). Windows 26H2 build 26300.10248; AMD Radeon RX 9070 XT, driver 32.0.32015.16001; 2560x1440 at 60 Hz, 100% scale. 34.6 minutes.

**5 passed, 0 failed, 1 for the owner** (of 6).

| Gate | Threshold | Measured | Verdict |
|---|---|---|---|
| G6.1 | two runs of the recipe from the lock give the same file list, configuration and feature list | PASS G6.1 reproducible: two runs from the lock give the same file list, configuration and feature list | pass |
| G6.2 | every corpus row that passed with the prebuilt passes with the own build (rows in engine\dropped.md excepted: none) | software: 147 rows: 147 passed, 0 failed, 0 not covered (software decoding) / hardware: 147 rows: 147 passed, 0 failed, 0 not covered (hardware decoding) | pass |
| G6.2b | the owner reads engine\dropped.md (what the own build does not do) | owner | owner |
| B15 | engine DLL size: own build <= 45 MB (provisional) | 44.93 MB (44,933,120 bytes); prebuilt 102.65 MB | pass |
| G6.3 | B15; start-up and playing cost not worse than the prebuilt by more than 5 % | first frame median: prebuilt 239.7 ms, own 164.3 ms (-31.5%) (n=10) / playing 1080p30 CPU median: prebuilt 35.22 ms/s, own 35.94 ms/s (+2.1%) (rounds=10; prebuilt 35.1 34.7 33.9 33.6 34.2 35.2 36.4 35.5 35.7 40.1; own 34.9 34.9 34.6 35.4 35.9 35.2 36.6 36.7 36.8 36.1) | pass |
| G6.4 | no gpl among the engine's features; FFmpeg configured without --enable-gpl, --enable-version3, --enable-nonfree; THIRD-PARTY.txt names every linked library; the second run rebuilt the same files (G6.1) | features: d3d-hwaccel d3d11 dos-paths dxgi-debug-d3d11 ffmpeg ffnvcodec glob glob-win32 iconv libass libplacebo shaderc spirv-cross wasapi win32 win32-desktop win32-threads zlib / linked: dav1d, freetype2, fribidi, harfbuzz, libass, libplacebo, shaderc, spirv-cross-c, spirv-cross-c-shared, zlib / all named in THIRD-PARTY.txt | pass |
