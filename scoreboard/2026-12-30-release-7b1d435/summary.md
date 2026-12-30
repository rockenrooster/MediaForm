# release gate run, 2026-12-30 16:46

Commit 7b1d435, first run. Engine mediaform-engine-0.42.0-mf2 (lock 6035adb21a23). Windows 26H2 build 26300.10251; AMD Radeon RX 9070 XT, driver 32.0.32031.5009; 2560x1440 at 60 Hz, 100% scale. 20 minutes.

**5 passed, 0 failed, 0 for the owner** (of 5).

| Gate | Threshold | Measured | Verdict |
|---|---|---|---|
| check | format, lint, tests, privacy scan of the tracked files | check: all passed | pass |
| key | the update public key is committed (owner action O8) | present | pass |
| build | dist, zip and installer build; static C runtime; --self-check | installer: <repo>\dist\MediaForm-Setup.exe (17.9 MB) | pass |
| G7.5 | privacy scan clean on the history and the release binaries (tracked files: check) | history: privacy scan: clean; binaries: privacy scan: clean | pass |
| G7.2 | the portable folder on another drive, in a path with spaces and non-ASCII characters, passes --self-check and plays a clip with its own engine | other drive: True; self-check exit 0: MediaForm 0.1.0.16: engine mpv v0.42.0-mf2-gafd386480c: ok; first_frame_ms=599.5 capture_ms=141.7 | pass |
