# M1 gate run, 2026-12-09 15:49

Commit e6abaea, independent re-run from a clean checkout. Engine mpv-dev-lgpl-x86_64-20261207-git-afd386480c (lock 4e1eaadf7d9a). Windows 26H2 build 26300.10248; AMD Radeon RX 9070 XT, driver 32.0.32015.16001; 2560x1440 at 60 Hz, 100% scale. 49 minutes.

**3 passed, 1 failed, 0 for the owner** (of 4).

| Gate | Threshold | Measured | Verdict |
|---|---|---|---|
| G1.1 | every row passes in software and in hardware decoding; not covered counts as failed | software: 147 rows: 147 passed, 0 failed, 0 not covered (software decoding) / hardware: 147 rows: 147 passed, 0 failed, 0 not covered (hardware decoding) | pass |
| G1.2 | reducer tests pass; fuzz invariants hold for seeds 1-3 (handles +-16, private bytes +30 MB over the replayed pass, DEC-036; no crash or hang) | cargo test -p mf-core: 23 tests passed, 0 failed / PASS fuzz seed 1: 3671 commands in 611 s (242 renderer remakes, 249 engine restarts); after warm-up: handles +0, private bytes +18.7 MB (settled 102 -> 120 MB); right after each restart: -3.2 MB/min over 123 points, 134–328 MB; fatal engine messages 51 / PASS fuzz seed 2: 3726 commands in 610 s (237 renderer remakes, 230 engine restarts); after warm-up: handles +0, private bytes +16.9 MB (settled 97 -> 114 MB); right after each restart: +11.0 MB/min over 112 points, 129–246 MB; fatal engine messages 94 / PASS fuzz seed 3: 3598 commands in 610 s (282 renderer remakes, 224 engine restarts); after warm-up: handles +0, private bytes +21.0 MB (settled 99 -> 120 MB); right after each restart: +5.2 MB/min over 110 points, 139–251 MB; fatal engine messages 81 | pass |
| G1.3 | natural-order folder queue; queue ends; several files open as exactly that set; 10-minute file resumes within 1 s, 2-minute file does not | ui: 5/6 cases passed | fail |
| G1.4 | debug build opens every corpus file; the blocking-call assertion (plans/01-engine.md 6.4) never fires | PASS every file: 146 opens of 146 files in 26 s, MediaForm still running; D8 assertion never fired; error.log 0 lines | pass |
