# M2 gate run, 2026-12-09 17:31

Commit 8e92349, first run. Engine mpv-dev-lgpl-x86_64-20261207-git-afd386480c (lock 4e1eaadf7d9a). Windows 26H2 build 26300.10248; AMD Radeon RX 9070 XT, driver 32.0.32015.16001; 2560x1440 at 60 Hz, 100% scale. 26.3 minutes.

**10 passed, 3 failed, 1 for the owner** (of 14).

| Gate | Threshold | Measured | Verdict |
|---|---|---|---|
| B1 | process start to window visible <= 100 ms | median 32.9 ms (n=13) | pass |
| B2 | first frame <= floor and <= 0.5 x VLC | MediaForm 212.5 ms, floor 285.8 ms, VLC 552.3 ms | pass |
| B3 | first frame with an empty shader cache (a fresh install) <= floor's first run + 60 ms | median 351.5 ms (n=5) vs floor 285.8 + 60 ms; without the shipped cache 373.9 ms | fail |
| B5 | CPU playing 1080p30 <= floor + 1.0 ms/s | 37.96 ms/s vs floor 45.52 | pass |
| B6 | CPU paused <= 0.5 ms/s | 0.04 ms/s | pass |
| B7 | CPU idle <= 0.2 ms/s | 0.04 ms/s | pass |
| B8 | private working set idle <= floor + 5 MB; playing <= floor + 20 MB | idle 54.9 vs 51.1 MB; playing 90.8 vs 81.1 MB | pass |
| B9 | 0 frames dropped by the output over 60 s (1080p60 H.264, 2160p60 HEVC 10-bit) | 1080p60 H.264: 0 dropped (d3d11va); 2160p60 HEVC 10-bit: 0 dropped (d3d11va) | pass |
| B10 | after start-up: worst flush() <= 4 ms; input to commit <= 8 ms | flush 6.35 ms (at 2.2 s), input 6.35 ms | fail |
| B11 | interface surfaces at 2560x1440 with everything open <= 16 MB | 5.0 MB | pass |
| B14 | MediaForm.exe <= 1.5 MB | 0.83 MB | pass |
| G2.3 | every interface case passes; the denominator is every case file | ui: 38/39 cases passed | fail |
| G2.4 | the looks checklist of plans/02-ui.md 11 | owner: demo 1 | owner |
| G2.5 | B12 over everyday files, each activity alone (DEC-042): private bytes <= +5 MB after a warm-up of 200 opens (DEC-040), the lowest of five reference readings at each end (DEC-041, DEC-044); handles, GDI, USER flat (+-8); error.log empty. 5 minutes of mixed use finish cleanly (DEC-044) | opens: PASS soak: 200 actions, 200 opens in 80 s after a warm-up of 200 opens: private bytes +1.1 MB, handles +2, GDI +0, USER +0; error.log 0 bytes / window: PASS soak: 417 actions, 0 opens in 150 s after a warm-up of 200 opens and 160 of its own actions: private bytes +1.5 MB, handles -2, GDI +0, USER +0; error.log 0 bytes / mixed use: PASS soak: 814 actions, 125 opens in 312 s, finished; reported, not judged (DEC-044): private bytes +434.8 MB, handles +3, GDI +6, USER +9; error.log 0 bytes | pass |
