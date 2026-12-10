# M4 gate run, 2026-12-09 19:02

Commit 248a1cb, independent re-run from a clean checkout. Engine mpv-dev-lgpl-x86_64-20261207-git-afd386480c (lock 4e1eaadf7d9a). Windows 26H2 build 26300.10248; AMD Radeon RX 9070 XT, driver 32.0.32015.16001; 2560x1440 at 60 Hz, 100% scale. 1.6 minutes.

**3 passed, 0 failed, 1 for the owner** (of 4).

| Gate | Threshold | Measured | Verdict |
|---|---|---|---|
| G4.1 | twenty launches make one queue of exactly those files; separate windows with the setting off; B4: forwarding process <= 30 ms, hand-over to first frame <= 250 ms | ui: 3/3 cases passed; process lifetime worst median 14.4 ms; first frame worst 32.4 ms | pass |
| G4.2 | the media overlay shows the session, title, artist and status, and pauses and resumes through it | PASS smtc-probe: session found; title "Corpus Title", artist "Corpus Artist"; paused and resumed from outside | pass |
| G4.3 | --register then --unregister restores the touched keys exactly; listed as a handler; UserChoice untouched | PASS G4.3: registration and removal leave the registry as it was | pass |
| G4.4 | power-state unit tests; taskbar buttons and jump list checked by the owner | 3 tests passed, 0 failed; owner: demo 2 | owner |
