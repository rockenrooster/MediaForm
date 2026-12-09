# M1 gate run, 2026-12-09 02:50

Commit 774a16c, first run. Engine mpv-dev-lgpl-x86_64-20261207-git-afd386480c (lock 4e1eaadf7d9a). Windows 26H2 build 26300.9974; AMD Radeon RX 9070 XT, driver 32.0.32015.16001; 2560x1440 at 60 Hz, 100% scale. 46.6 minutes.

**4 passed, 0 failed, 0 for the owner** (of 4).

| Gate | Threshold | Measured | Verdict |
|---|---|---|---|
| G1.1 | every row passes in software and in hardware decoding; not covered counts as failed | software: 147 rows: 147 passed, 0 failed, 0 not covered (software decoding) / hardware: 147 rows: 147 passed, 0 failed, 0 not covered (hardware decoding) | pass |
| G1.2 | reducer tests pass; fuzz invariants hold for seeds 1-3 (handles +-16, private bytes +30 MB over the replayed pass, DEC-036; no crash or hang) | cargo test -p mf-core: 23 tests passed, 0 failed / PASS fuzz seed 1: 3834 commands in 611 s (251 renderer remakes, 258 engine restarts); after warm-up: handles +0, private bytes +19.7 MB (settled 77 -> 96 MB); right after each restart: -8.5 MB/min over 125 points, 109–324 MB; fatal engine messages 54 / PASS fuzz seed 2: 3840 commands in 610 s (244 renderer remakes, 237 engine restarts); after warm-up: handles +0, private bytes +20.2 MB (settled 75 -> 95 MB); right after each restart: +14.0 MB/min over 117 points, 107–267 MB; fatal engine messages 96 / PASS fuzz seed 3: 3739 commands in 610 s (289 renderer remakes, 234 engine restarts); after warm-up: handles +0, private bytes +21.2 MB (settled 77 -> 99 MB); right after each restart: +6.5 MB/min over 114 points, 118–267 MB; fatal engine messages 82 | pass |
| G1.3 | natural-order folder queue; queue ends; several files open as exactly that set; 10-minute file resumes within 1 s, 2-minute file does not | ui: 6/6 cases passed | pass |
| G1.4 | debug build opens every corpus file; the blocking-call assertion (plans/01-engine.md 6.4) never fires | PASS every file: 146 opens of 146 files in 29 s, MediaForm still running; D8 assertion never fired; error.log 0 lines | pass |
