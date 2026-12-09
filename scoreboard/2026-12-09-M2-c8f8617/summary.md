# M2 gate run, 2026-12-09 07:34

Commit c8f8617, first run. Engine mpv-dev-lgpl-x86_64-20261207-git-afd386480c (lock 4e1eaadf7d9a). Windows 26H2 build 26300.9974; AMD Radeon RX 9070 XT, driver 32.0.32015.16001; 2560x1440 at 60 Hz, 100% scale. 43.2 minutes.

**12 passed, 1 failed, 1 for the owner** (of 14).

| Gate | Threshold | Measured | Verdict |
|---|---|---|---|
| B1 | process start to window visible <= 100 ms | median 32.6 ms (n=13) | pass |
| B2 | first frame <= floor and <= 0.5 x VLC | MediaForm 227.2 ms, floor 306.9 ms, VLC 603.2 ms | pass |
| B3 | first frame with an empty shader cache (a fresh install) <= floor's first run + 60 ms | median 223.3 ms (n=5) vs floor 306.9 + 60 ms; without the shipped cache 381.6 ms | pass |
| B5 | CPU playing 1080p30 <= floor + 1.0 ms/s | 33.27 ms/s vs floor 41.71 | pass |
| B6 | CPU paused <= 0.5 ms/s | 0.04 ms/s | pass |
| B7 | CPU idle <= 0.2 ms/s | 0.04 ms/s | pass |
| B8 | private working set idle <= floor + 5 MB; playing <= floor + 20 MB | idle 52.6 vs 51.4 MB; playing 88.5 vs 81.5 MB | pass |
| B9 | 0 frames dropped by the output over 60 s (1080p60 H.264, 2160p60 HEVC 10-bit) | 1080p60 H.264: 0 dropped (d3d11va); 2160p60 HEVC 10-bit: 0 dropped (d3d11va) | pass |
| B10 | after start-up: worst flush() <= 4 ms; input to commit <= 8 ms | flush 2.30 ms (at 2.4 s), input 1.66 ms | pass |
| B11 | interface surfaces at 2560x1440 with everything open <= 16 MB | 5.0 MB | pass |
| B14 | MediaForm.exe <= 1.5 MB | 0.83 MB | pass |
| G2.3 | every interface case passes; the denominator is every case file | ui: 37/37 cases passed | pass |
| G2.4 | the looks checklist of plans/02-ui.md 11 | owner: demo 1 | owner |
| G2.5 | B12 over everyday files (DEC-037): private bytes <= +5 MB after a warm-up of 200 opens (DEC-040), the lowest of eight reference readings at each end (DEC-041); handles, GDI, USER flat (+-8); error.log empty | everyday files: FAIL soak: 1617 actions, 241 opens in 697 s after a warm-up of 200 opens: private bytes +95.7 MB, handles -59, GDI +0, USER +1; error.log 0 bytes / whole corpus, reported: FAIL soak: 1615 actions, 239 opens in 709 s after a warm-up of 200 opens: private bytes +194.8 MB, handles +67, GDI +0, USER +3; error.log 0 bytes | fail |
