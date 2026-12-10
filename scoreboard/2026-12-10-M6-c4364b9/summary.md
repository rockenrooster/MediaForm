# M6 gate run, 2026-12-10 02:08

Commit c4364b9, first run. Engine mpv-dev-lgpl-x86_64-20261207-git-afd386480c (lock 4e1eaadf7d9a). Windows 26H2 build 26300.10248; AMD Radeon RX 9070 XT, driver 32.0.32015.16001; 2560x1440 at 60 Hz, 100% scale. 33.5 minutes.

**5 passed, 0 failed, 1 for the owner** (of 6).

| Gate | Threshold | Measured | Verdict |
|---|---|---|---|
| G6.1 | two runs of the recipe from the lock give the same file list, configuration and feature list | PASS G6.1 reproducible: two runs from the lock give the same file list, configuration and feature list | pass |
| G6.2 | every corpus row that passed with the prebuilt passes with the own build (rows in engine\dropped.md excepted: none) | software: 147 rows: 147 passed, 0 failed, 0 not covered (software decoding) / hardware: 147 rows: 147 passed, 0 failed, 0 not covered (hardware decoding) | pass |
| G6.2b | the owner reads engine\dropped.md (what the own build does not do) | owner | owner |
| B15 | engine DLL size: own build <= 45 MB (provisional) | 44.93 MB (44,933,120 bytes); prebuilt 102.65 MB | pass |
| G6.3 | B15; start-up and playing cost not worse than the prebuilt by more than 5 % | first frame median: prebuilt 216.9 ms, own 149.7 ms (-31.0%) (n=10) / playing 1080p30 CPU median: prebuilt 43.65 ms/s, own 42.83 ms/s (-1.9%) (rounds=10; prebuilt 35.5 42.0 44.4 44.8 44.8 44.0 42.3 43.6 43.6 40.9; own 39.0 41.5 45.5 46.2 46.6 45.6 40.2 42.8 40.6 41.9) | pass |
| G6.4 | no gpl among the engine's features; FFmpeg configured without --enable-gpl, --enable-version3, --enable-nonfree; THIRD-PARTY.txt names every linked library; the second run rebuilt the same files (G6.1) | features: d3d-hwaccel d3d11 dos-paths dxgi-debug-d3d11 ffmpeg ffnvcodec glob glob-win32 iconv libass libplacebo shaderc spirv-cross wasapi win32 win32-desktop win32-threads zlib / linked: dav1d, freetype2, fribidi, harfbuzz, libass, libplacebo, shaderc, spirv-cross-c, spirv-cross-c-shared, zlib / all named in THIRD-PARTY.txt | pass |
