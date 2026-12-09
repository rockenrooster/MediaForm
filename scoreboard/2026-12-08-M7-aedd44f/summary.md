# M7 local gates, 2026-12-08

Commit aedd44f, first run, on the reference PC (Windows 11, AMD Radeon RX 9070 XT). Raw output beside this file;
temporary-folder paths are shortened to `%TEMP%`.

| Gate | Threshold | Measured | Verdict |
|---|---|---|---|
| G7.1 Update drill | all eight scenarios of plans/03-platform-release.md §11 | 8 of 8 (`scripts\update-drill.ps1`): stands down without an override; older not offered; changed manifest and another key rejected with nothing downloaded; changed installer refused after hashing with nothing left; a cut-off download removed by the next start; N to N+1 installed and relaunched in 5.1 s, the file continuing at 120.8 s with settings and resume entries unchanged; uninstalled and cleaned | pass |
| G7.2 Portable | dist copied to another drive, spaces and non-ASCII path: --self-check and a clip | run by `scripts\gate.ps1 release` | to run |
| G7.3 Installer | install, upgrade over itself, uninstall, silent | silent install and upgrade-by-update exercised by the drill (into a temporary folder, without file types); the registration path is G4.3 | partly |
| G7.4 CI | a release workflow run with verifying assets | `.github\workflows\release.yml` written; needs the repository (O9) and the key (O8) | owner |
| G7.5 Privacy | tracked files, history, release binaries | tracked files and history clean (`privacy-scan.ps1`, `-History`); binaries in `gate.ps1 release` | partly |
| G7.6 Robustness | every row of plans/03 §12 exercised and recorded | 5 rows pass off-screen (`scripts\test-robustness.ps1`); 7 need the owner's hands (driver reset, too-old engine, panic box on screen, pulled drive, unplugged monitor, sleep or lock, slow network share) | partly |

The drill signs with a throwaway key (DEC-027); the owner's key (O8) is still to be made.
