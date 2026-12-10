# M5 gate run, 2026-12-09 20:24

Commit c520dc3, independent re-run from a clean checkout. Engine mpv-dev-lgpl-x86_64-20261207-git-afd386480c (lock 4e1eaadf7d9a). Windows 26H2 build 26300.10248; AMD Radeon RX 9070 XT, driver 32.0.32015.16001; 2560x1440 at 60 Hz, 100% scale. 28 minutes.

**15 passed, 1 failed, 1 for the owner** (of 17).

| Gate | Threshold | Measured | Verdict |
|---|---|---|---|
| G5.1 | mini player: in and out by key, button and double-click; playback continues; topmost requested; aspect kept; placement restored | ui: 1/1 cases passed | pass |
| G5.2 | B13: hover to picture median <= 150 ms, p95 <= 400 ms, <= 60 MB extra; no thumbnail engine 6 s after leaving | ui: 1/1 cases passed | pass |
| B1 | process start to window visible <= 100 ms | median 31.0 ms (n=13) | pass |
| B2 | first frame <= floor and <= 0.5 x VLC | MediaForm 215.4 ms, floor 300.4 ms, VLC 571.3 ms | pass |
| B3 | first frame with an empty shader cache (a fresh install) <= floor's first run + 60 ms | median 229.9 ms (n=5) vs floor 300.4 + 60 ms; without the shipped cache 361.9 ms | pass |
| B5 | CPU playing 1080p30 <= floor + 1.0 ms/s | 30.34 ms/s vs floor 38.39 | pass |
| B6 | CPU paused <= 0.5 ms/s | 0.03 ms/s | pass |
| B7 | CPU idle <= 0.2 ms/s | 0.04 ms/s | pass |
| B8 | private working set idle <= floor + 5 MB; playing <= floor + 20 MB | idle 54.5 vs 51.3 MB; playing 90.2 vs 81.5 MB | pass |
| B9 | 0 frames dropped by the output over 60 s (1080p60 H.264, 2160p60 HEVC 10-bit) | 1080p60 H.264: 0 dropped (d3d11va); 2160p60 HEVC 10-bit: 0 dropped (d3d11va) | pass |
| B10 | after start-up: worst flush() <= 4 ms; input to commit <= 8 ms | flush 3.10 ms (at 2.3 s), input 1.70 ms | pass |
| B11 | interface surfaces at 2560x1440 with everything open <= 16 MB | 5.0 MB | pass |
| B14 | MediaForm.exe <= 1.5 MB | 0.83 MB | pass |
| G5.4 | B12 over 200 consecutive opens of everyday files (DEC-037) and over the window's activity alone (DEC-042; thumbnails by case 29, B13), each after a warm-up of 200 opens (DEC-040), the lowest of five reference readings at each end (DEC-041, DEC-044); 5 minutes of mixed use finish cleanly (DEC-044) | opens: FAIL soak: 200 actions, 200 opens in 79 s after a warm-up of 200 opens: private bytes +5.7 MB, handles +0, GDI +0, USER +0; error.log 0 bytes / window: PASS soak: 417 actions, 0 opens in 151 s after a warm-up of 200 opens and 160 of its own actions: private bytes +1.3 MB, handles +2, GDI +0, USER +1; error.log 0 bytes / mixed use: PASS soak: 816 actions, 126 opens in 312 s, finished; reported, not judged (DEC-044): private bytes +426.8 MB, handles +2, GDI +6, USER +9; error.log 0 bytes / whole corpus, reported: PASS soak: 200 actions, 200 opens in 82 s after a warm-up of 200 opens: private bytes +4.9 MB, handles +0, GDI +0, USER +0; error.log 0 bytes | fail |
| G5.5a | every action reachable by keyboard; high contrast | ui: 2/2 cases passed | pass |
| G5.5b | the looks checklist at three scales including high contrast | owner: demo 2 | owner |
| G5.3 | every budget of 7 measured on the release build | B1-B11, B13, B14 above; B12 in G5.4; B15-B16: M6 and G1.1 | pass |
