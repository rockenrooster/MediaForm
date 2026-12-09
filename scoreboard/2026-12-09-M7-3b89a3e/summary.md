# M7 local gates, 2026-12-09

Commit 3b89a3e, first run, on the reference PC (Windows 11, AMD Radeon RX 9070 XT).

| Gate | Threshold | Measured | Verdict |
|---|---|---|---|
| G7.1 Update drill | the eight scenarios of plans/03-platform-release.md §11 | 8 of 8 ([2026-12-08-M7-aedd44f](../2026-12-08-M7-aedd44f/summary.md)); the update takes 5.1 s and playback continues | pass |
| G7.2 Portable | dist on another drive, in a path with spaces and non-ASCII characters: --self-check and a clip, with its own engine | pass ([release-3b89a3e](../2026-12-09-release-3b89a3e/summary.md)) | pass |
| G7.3 Installer | install, upgrade over itself, uninstall, all silent; files only in the program folder; registration added and removed; %APPDATA%\MediaForm untouched | installer.txt: 7 program files; registered; upgrade leaves the same files; uninstall removes folder, uninstall entry and Start menu entry; 66 registry keys back to their exact state; UserChoice untouched; %APPDATA%\MediaForm unchanged | pass |
| G7.4 CI | a release workflow run with verifying assets | `.github\workflows\release.yml` written; needs the key (O8) and the repository (O9) | owner |
| G7.5 Privacy | tracked files, history, release binaries | all clean ([release-3b89a3e](../2026-12-09-release-3b89a3e/summary.md)); the release build now rewrites build-machine paths | pass |
| G7.6 Robustness and docs | every row of plans/03 §12 exercised and recorded | 5 rows pass off-screen, 7 need the owner's hands ([2026-12-08-M7-aedd44f](../2026-12-08-M7-aedd44f/summary.md)); README, user guide, architecture and engine notes exist | partly, owner |
