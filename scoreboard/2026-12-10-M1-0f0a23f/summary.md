# M1 gate run, 2026-12-10 10:34

Commit 0f0a23f, first run. Engine mediaform-engine-0.42.0-mf2 (lock 6035adb21a23). Windows 26H2 build 26300.10248; AMD Radeon RX 9070 XT, driver 32.0.32029.2010; 2560x1440 at 60 Hz, 100% scale. 46.5 minutes.

**3 passed, 1 failed, 0 for the owner** (of 4).

| Gate | Threshold | Measured | Verdict |
|---|---|---|---|
| G1.1 | every row passes in software and in hardware decoding; not covered counts as failed | software: 147 rows: 146 passed, 1 failed, 0 not covered (software decoding) / hardware: 147 rows: 147 passed, 0 failed, 0 not covered (hardware decoding) | fail |
| G1.2 | reducer tests pass; fuzz invariants hold for seeds 1-3 (handles +-16, private bytes +30 MB over the replayed pass, DEC-036; no crash or hang) | cargo test -p mf-core: 24 tests passed, 0 failed / PASS fuzz seed 1: 3867 commands in 611 s (253 renderer remakes, 259 engine restarts); after warm-up: handles +0, private bytes +6.7 MB (settled 72 -> 79 MB); right after each restart: -5.1 MB/min over 126 points, 89–259 MB; fatal engine messages 58 / PASS fuzz seed 2: 3765 commands in 611 s (239 renderer remakes, 234 engine restarts); after warm-up: handles +0, private bytes +2.5 MB (settled 70 -> 72 MB); right after each restart: +7.6 MB/min over 116 points, 72–191 MB; fatal engine messages 96 / PASS fuzz seed 3: 3756 commands in 610 s (289 renderer remakes, 235 engine restarts); after warm-up: handles +0, private bytes +3.2 MB (settled 72 -> 76 MB); right after each restart: +4.0 MB/min over 118 points, 92–197 MB; fatal engine messages 82 | pass |
| G1.3 | natural-order folder queue; queue ends; several files open as exactly that set; 10-minute file resumes within 1 s, 2-minute file does not | ui: 6/6 cases passed | pass |
| G1.4 | debug build opens every corpus file; the blocking-call assertion (plans/01-engine.md 6.4) never fires | PASS every file: 146 opens of 146 files in 27 s, MediaForm still running; D8 assertion never fired; error.log 0 lines | pass |
