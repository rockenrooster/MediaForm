# M1 gate run, 2026-12-09 16:42

Commit 8e92349, independent re-run from a clean checkout. Engine mpv-dev-lgpl-x86_64-20261207-git-afd386480c (lock 4e1eaadf7d9a). Windows 26H2 build 26300.10248; AMD Radeon RX 9070 XT, driver 32.0.32015.16001; 2560x1440 at 60 Hz, 100% scale. 48.9 minutes.

**4 passed, 0 failed, 0 for the owner** (of 4).

| Gate | Threshold | Measured | Verdict |
|---|---|---|---|
| G1.1 | every row passes in software and in hardware decoding; not covered counts as failed | software: 147 rows: 147 passed, 0 failed, 0 not covered (software decoding) / hardware: 147 rows: 147 passed, 0 failed, 0 not covered (hardware decoding) | pass |
| G1.2 | reducer tests pass; fuzz invariants hold for seeds 1-3 (handles +-16, private bytes +30 MB over the replayed pass, DEC-036; no crash or hang) | cargo test -p mf-core: 23 tests passed, 0 failed / PASS fuzz seed 1: 3788 commands in 611 s (250 renderer remakes, 254 engine restarts); after warm-up: handles +0, private bytes +17.1 MB (settled 90 -> 107 MB); right after each restart: -5.5 MB/min over 124 points, 122–307 MB; fatal engine messages 53 / PASS fuzz seed 2: 3813 commands in 611 s (241 renderer remakes, 238 engine restarts); after warm-up: handles +0, private bytes +15.8 MB (settled 78 -> 94 MB); right after each restart: +13.1 MB/min over 118 points, 110–236 MB; fatal engine messages 97 / PASS fuzz seed 3: 3811 commands in 610 s (294 renderer remakes, 237 engine restarts); after warm-up: handles +0, private bytes +17.9 MB (settled 80 -> 98 MB); right after each restart: +3.8 MB/min over 117 points, 118–232 MB; fatal engine messages 81 | pass |
| G1.3 | natural-order folder queue; queue ends; several files open as exactly that set; 10-minute file resumes within 1 s, 2-minute file does not | ui: 6/6 cases passed | pass |
| G1.4 | debug build opens every corpus file; the blocking-call assertion (plans/01-engine.md 6.4) never fires | PASS every file: 146 opens of 146 files in 27 s, MediaForm still running; D8 assertion never fired; error.log 0 lines | pass |
