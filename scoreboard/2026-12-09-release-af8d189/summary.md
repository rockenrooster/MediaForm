# release gate run, 2026-12-09 05:19

Commit af8d189 (uncommitted changes), first run. Engine mpv-dev-lgpl-x86_64-20261207-git-afd386480c (lock 4e1eaadf7d9a). Windows 26H2 build 26300.9974; AMD Radeon RX 9070 XT, driver 32.0.32015.16001; 2560x1440 at 60 Hz, 100% scale. 1.6 minutes.

**4 passed, 1 failed, 0 for the owner** (of 5).

| Gate | Threshold | Measured | Verdict |
|---|---|---|---|
| check | format, lint, tests, privacy scan of the tracked files | check: all passed | pass |
| key | the update public key is committed (owner action O8) | placeholder: the owner runs scripts\new-signing-key.ps1 | fail |
| build | dist, zip and installer build; static C runtime; --self-check | installer: <repo>\dist\MediaForm-Setup.exe (33.7 MB) | pass |
| G7.5 | privacy scan clean on the history and the release binaries (tracked files: check) | history: privacy scan: clean; binaries: privacy scan: clean | pass |
| G7.2 | the portable folder on another drive, in a path with spaces and non-ASCII characters, passes --self-check and plays a clip with its own engine | other drive: True; self-check exit 0: MediaForm 0.1.0.0: engine mpv v0.42.0-269-gafd386480: ok; first_frame_ms=264.4 capture_ms=11.0 | pass |
