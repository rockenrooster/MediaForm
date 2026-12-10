# M2 gate run, 2026-12-09 19:05

Commit 248a1cb, independent re-run from a clean checkout. Engine mpv-dev-lgpl-x86_64-20261207-git-afd386480c (lock 4e1eaadf7d9a). Windows 26H2 build 26300.10248; AMD Radeon RX 9070 XT, driver 32.0.32015.16001; 2560x1440 at 60 Hz, 100% scale. 18.7 minutes.

**2 passed, 1 failed, 1 for the owner** (of 4).

| Gate | Threshold | Measured | Verdict |
|---|---|---|---|
| B1-B8 | baselines.ps1 runs | exit 1 | fail |
| G2.3 | every interface case passes; the denominator is every case file | ui: 39/39 cases passed | pass |
| G2.4 | the looks checklist of plans/02-ui.md 11 | owner: demo 1 | owner |
| G2.5 | B12 over everyday files, each activity alone (DEC-042): private bytes <= +5 MB after a warm-up of 200 opens (DEC-040), the lowest of five reference readings at each end (DEC-041, DEC-044); handles, GDI, USER flat (+-8); error.log empty. 5 minutes of mixed use finish cleanly (DEC-044) | opens: PASS soak: 200 actions, 200 opens in 81 s after a warm-up of 200 opens: private bytes +2.4 MB, handles +2, GDI +0, USER +0; error.log 0 bytes / window: PASS soak: 417 actions, 0 opens in 151 s after a warm-up of 200 opens and 160 of its own actions: private bytes +0.9 MB, handles +0, GDI +0, USER +0; error.log 0 bytes / mixed use: PASS soak: 815 actions, 125 opens in 312 s, finished; reported, not judged (DEC-044): private bytes +428.2 MB, handles +3, GDI +6, USER +9; error.log 0 bytes | pass |
