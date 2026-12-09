# M2 gate run, 2026-12-09 00:23

Commit ecfab67, first run. Engine mpv-dev-lgpl-x86_64-20261207-git-afd386480c (lock 4e1eaadf7d9a). Windows 26H2 build 26300.9974; AMD Radeon RX 9070 XT, driver 32.0.32015.16001; 2560x1440 at 60 Hz, 100% scale. 33.2 minutes.

**7 passed, 6 failed, 1 for the owner** (of 14).

| Gate | Threshold | Measured | Verdict |
|---|---|---|---|
| B1 | process start to window visible <= 100 ms | median 32.0 ms (n=13) | pass |
| B2 | first frame <= floor and <= 0.5 x VLC | MediaForm 227.1 ms, floor 293.6 ms, VLC 585.2 ms | pass |
| B3 | first frame with an empty shader cache <= floor's first run + 60 ms | median 538.0 ms (n=5) vs floor 293.6 + 60 ms | fail |
| B5 | CPU playing 1080p30 <= floor + 1.0 ms/s | 34.77 ms/s vs floor 44.86 | pass |
| B6 | CPU paused <= 0.5 ms/s | 0.04 ms/s | pass |
| B7 | CPU idle <= 0.2 ms/s | 0.04 ms/s | pass |
| B8 | private working set idle <= floor + 5 MB; playing <= floor + 20 MB | idle 68.4 vs 51.0 MB; playing 104.8 vs 81.0 MB | fail |
| B9 | 0 frames dropped by the output over 60 s (1080p60 H.264, 2160p60 HEVC 10-bit) | 1080p60 H.264: 0 dropped (d3d11va); 2160p60 HEVC 10-bit: 0 dropped (d3d11va) | pass |
| B10 | worst flush() <= 4 ms; input to commit <= 8 ms | flush NaN ms, input NaN ms | fail |
| B11 | interface surfaces at 2560x1440 with everything open <= 16 MB | NaN MB | fail |
| B14 | MediaForm.exe <= 1.5 MB | 0.82 MB | pass |
| G2.3 | every interface case passes; the denominator is every case file | ui: 34/37 cases passed | fail |
| G2.4 | the looks checklist of plans/02-ui.md 11 | owner: demo 1 | owner |
| G2.5 | B12: private bytes <= +5 MB after warm-up; handles, GDI, USER flat (+-8); error.log empty | whole corpus: FAIL soak: 1634 actions, 245 opens in 609 s; after warm-up: private bytes +187.8 MB, handles -3, GDI +0, USER +2; error.log 0 bytes / everyday files (DEC-032): FAIL soak: 1636 actions, 245 opens in 609 s; after warm-up: private bytes +13.7 MB, handles -7, GDI +0, USER -1; error.log 0 bytes | fail |
