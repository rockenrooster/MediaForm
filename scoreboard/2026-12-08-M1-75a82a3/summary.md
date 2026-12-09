# M1 gate run, 2026-12-08 22:58

Commit 75a82a3, first run. Engine mpv-dev-lgpl-x86_64-20261207-git-afd386480c (lock 4e1eaadf7d9a). Windows 26H2 build 26300.9974; AMD Radeon RX 9070 XT, driver 32.0.32015.16001; 2560x1440 at 60 Hz, 100% scale. 32 minutes.

**3 passed, 1 failed, 0 for the owner** (of 4).

| Gate | Threshold | Measured | Verdict |
|---|---|---|---|
| G1.1 | every row passes in software and in hardware decoding; not covered counts as failed | software: 147 rows: 147 passed, 0 failed, 0 not covered (software decoding) / hardware: 147 rows: 147 passed, 0 failed, 0 not covered (hardware decoding) | pass |
| G1.2 | reducer tests pass; fuzz invariants hold for seeds 1-3 (handles +-16, private bytes +30 MB, no crash or hang) | cargo test -p mf-core: test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s / PASS fuzz seed 1: 1884 commands in 310 s (123 renderer remakes, 126 engine restarts); after warm-up: handles +0, private bytes +20.1 MB (settled 60 -> 80 MB); right after each restart: +7.6 MB/min over 100 points, 101–205 MB; fatal engine messages 26 / FAIL fuzz seed 2: 1881 commands in 311 s (120 renderer remakes, 116 engine restarts); after warm-up: handles +0, private bytes +42.8 MB (settled 35 -> 78 MB); right after each restart: +18.7 MB/min over 91 points, 107–257 MB; fatal engine messages 47 / PASS fuzz seed 3: 1856 commands in 310 s (144 renderer remakes, 116 engine restarts); after warm-up: handles +1, private bytes +28.7 MB (settled 50 -> 79 MB); right after each restart: +4.3 MB/min over 99 points, 73–219 MB; fatal engine messages 34 | fail |
| G1.3 | natural-order folder queue; queue ends; several files open as exactly that set; 10-minute file resumes within 1 s, 2-minute file does not | ui: 6/6 cases passed | pass |
| G1.4 | debug build opens every corpus file; the blocking-call assertion (plans/01-engine.md 6.4) never fires | PASS every file: 146 opens of 146 files in 18 s, MediaForm still running; D8 assertion never fired; error.log 0 lines | pass |
