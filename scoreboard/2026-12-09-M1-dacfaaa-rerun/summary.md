# M1 gate run, 2026-12-09 10:03

Commit dacfaaa, independent re-run from a clean checkout. Engine mpv-dev-lgpl-x86_64-20261207-git-afd386480c (lock 4e1eaadf7d9a). Windows 26H2 build 26300.9974; AMD Radeon RX 9070 XT, driver 32.0.32015.16001; 2560x1440 at 60 Hz, 100% scale. 48.8 minutes.

**3 passed, 1 failed, 0 for the owner** (of 4).

| Gate | Threshold | Measured | Verdict |
|---|---|---|---|
| G1.1 | every row passes in software and in hardware decoding; not covered counts as failed | software: 147 rows: 147 passed, 0 failed, 0 not covered (software decoding) / hardware: 147 rows: 147 passed, 0 failed, 0 not covered (hardware decoding) | pass |
| G1.2 | reducer tests pass; fuzz invariants hold for seeds 1-3 (handles +-16, private bytes +30 MB over the replayed pass, DEC-036; no crash or hang) | cargo test -p mf-core: 23 tests passed, 0 failed / PASS fuzz seed 1: 3675 commands in 610 s (243 renderer remakes, 248 engine restarts); after warm-up: handles +0, private bytes +17.7 MB (settled 81 -> 99 MB); right after each restart: -3.6 MB/min over 123 points, 114–314 MB; fatal engine messages 49 / PASS fuzz seed 2: 3725 commands in 611 s (235 renderer remakes, 229 engine restarts); after warm-up: handles +0, private bytes +18.8 MB (settled 77 -> 96 MB); right after each restart: +9.5 MB/min over 111 points, 109–218 MB; fatal engine messages 94 / PASS fuzz seed 3: 3632 commands in 611 s (284 renderer remakes, 226 engine restarts); after warm-up: handles +0, private bytes +19.6 MB (settled 79 -> 98 MB); right after each restart: +5.8 MB/min over 110 points, 120–241 MB; fatal engine messages 81 | pass |
| G1.3 | natural-order folder queue; queue ends; several files open as exactly that set; 10-minute file resumes within 1 s, 2-minute file does not | ui: 5/6 cases passed | fail |
| G1.4 | debug build opens every corpus file; the blocking-call assertion (plans/01-engine.md 6.4) never fires | PASS every file: 146 opens of 146 files in 27 s, MediaForm still running; D8 assertion never fired; error.log 0 lines | pass |
