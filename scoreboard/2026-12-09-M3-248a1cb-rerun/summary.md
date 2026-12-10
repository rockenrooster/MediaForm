# M3 gate run, 2026-12-09 18:59

Commit 248a1cb, independent re-run from a clean checkout. Engine mpv-dev-lgpl-x86_64-20261207-git-afd386480c (lock 4e1eaadf7d9a). Windows 26H2 build 26300.10248; AMD Radeon RX 9070 XT, driver 32.0.32015.16001; 2560x1440 at 60 Hz, 100% scale. 1.4 minutes.

**3 passed, 0 failed, 1 for the owner** (of 4).

| Gate | Threshold | Measured | Verdict |
|---|---|---|---|
| G3.1 | tracks and subtitles through the interface; an external subtitle dropped on the window is added and shown | ui: 2/2 cases passed | pass |
| G3.2 | queue sheet: play, remove, clear, loop, shuffle; rows match the engine's playlist | ui: 1/1 cases passed | pass |
| G3.3 | every setting applies at once and survives a restart; a corrupt settings file falls back to defaults | ui: 3/3 cases passed | pass |
| G3.4 | the looks checklist for flyouts, sheets and the audio view | owner: demo 1 | owner |
