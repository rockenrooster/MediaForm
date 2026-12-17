# Update drill (G7.1), 2026-12-17

Commit f938d87 (v0.1.0.12 and its STATUS), with `installer\MediaForm.iss` and `scripts\update-drill.ps1` as committed
next (DEC-067: the drill's installers have an AppId of their own). On the reference PC, with MediaForm 0.1.0.12
installed. Raw output beside this file.

| Gate | Threshold | Measured | Verdict |
|---|---|---|---|
| G7.1 Update drill | the eight scenarios of plans/03-platform-release.md §11, and an installed MediaForm left as it was | 8 of 8: stands down without an override; older not offered; changed manifest and another key rejected with nothing downloaded; changed installer refused and removed; an interrupted download cleaned up by the next start; N to N+1 in 4.8 s, playback continues at 120.8 s with settings and resume entries kept. Clean-up removes the drill's uninstall entry and folder. The installed copy's uninstall entry, Start-menu shortcut and file-type registration are the same before and after | pass |

The drill signs with throwaway keys (DEC-027) and serves the manifest at `releases/latest/download/` (DEC-066).
