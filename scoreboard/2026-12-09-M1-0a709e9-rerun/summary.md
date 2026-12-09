# M1 gate run, 2026-12-09 09:12

Commit 0a709e9, independent re-run from a clean checkout. Engine mpv-dev-lgpl-x86_64-20261207-git-afd386480c (lock 4e1eaadf7d9a). Windows 26H2 build 26300.9974; AMD Radeon RX 9070 XT, driver 32.0.32015.16001; 2560x1440 at 60 Hz, 100% scale. 48.9 minutes.

**3 passed, 1 failed, 0 for the owner** (of 4).

| Gate | Threshold | Measured | Verdict |
|---|---|---|---|
| G1.1 | every row passes in software and in hardware decoding; not covered counts as failed | software: 147 rows: 147 passed, 0 failed, 0 not covered (software decoding) / hardware: 147 rows: 147 passed, 0 failed, 0 not covered (hardware decoding) | pass |
| G1.2 | reducer tests pass; fuzz invariants hold for seeds 1-3 (handles +-16, private bytes +30 MB over the replayed pass, DEC-036; no crash or hang) | cargo test -p mf-core: 23 tests passed, 0 failed / PASS fuzz seed 1: 3801 commands in 611 s (250 renderer remakes, 255 engine restarts); after warm-up: handles +0, private bytes +19.9 MB (settled 78 -> 98 MB); right after each restart: -2.5 MB/min over 124 points, 110–312 MB; fatal engine messages 53 / PASS fuzz seed 2: 3833 commands in 611 s (244 renderer remakes, 236 engine restarts); after warm-up: handles +0, private bytes +22.7 MB (settled 72 -> 95 MB); right after each restart: +15.2 MB/min over 116 points, 104–267 MB; fatal engine messages 96 / PASS fuzz seed 3: 3732 commands in 610 s (289 renderer remakes, 234 engine restarts); after warm-up: handles +2, private bytes +19.2 MB (settled 79 -> 98 MB); right after each restart: +7.5 MB/min over 114 points, 120–241 MB; fatal engine messages 82 | pass |
| G1.3 | natural-order folder queue; queue ends; several files open as exactly that set; 10-minute file resumes within 1 s, 2-minute file does not | ui: 5/6 cases passed | fail |
| G1.4 | debug build opens every corpus file; the blocking-call assertion (plans/01-engine.md 6.4) never fires | PASS every file: 146 opens of 146 files in 28 s, MediaForm still running; D8 assertion never fired; error.log 0 lines | pass |
