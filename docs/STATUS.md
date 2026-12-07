# Status

**Milestone:** M0–M5 built, M7 local parts built; gates partly measured; several items wait for the owner
**Updated:** 2026-12-07

## Done (with evidence)

- **M0** all gates (scoreboard/2026-12-07-M0*); re-verification run owed.
- **M1:** player session, reducer (unit-tested), settings, logs with `error.log` and a panic hook, resume (written by
  MediaForm, DEC-021), natural order. G1.3 by interface cases 25–28 (10-minute file resumes within 1 s, 2-minute file
  does not, folder siblings in natural order, queue ends). Fuzz (G1.2): found an engine crash (DEC-024), guarded;
  three-seed run in progress.
- **M2:** the interface on composition layers; window 35–60 ms, first frame 260 ms by the probe (floor 362 ms, same
  session; DEC-017). UI test driver `mfcheck ui` with 33 cases, off-screen and silent. Icon drafted (M2.8, for demo 1).
- **M3:** flyouts, queue sheet, settings sheet (live, persisted, corrupt-file fallback), subtitles lifted over the bar,
  chapters, screenshot, resume notice. Cases 19–23.
- **M4:** single instance (hand-over 14 ms), media overlay (`smtc-probe` passes, G4.2), taskbar buttons, file types
  (G4.3 passes: 66 keys restored exactly, UserChoice untouched), power requests (unit-tested).
- **M5:** mini player (G5.1, case 24), thumbnails (G5.2: ~40 ms median, +57 MB, released after 5 s; case 29), final
  audio view (case 31), motion per plans/02-ui.md §3.4, high contrast (case 30), contrast over white (case 18).
- **M7 local:** `scripts\build.ps1` (static CRT check, self-check, zip), installer script (compiles; AppId DEC-020),
  updater ported (trust tests pass; no key yet), README, user guide, architecture and engine notes.
- Automated runs are off-screen (DEC-011, DEC-018) and silent (DEC-023).

## Measured against budgets (this build, off-screen)

| Budget | Result | Verdict |
|---|---|---|
| B1 window | 35–60 ms | pass |
| B2 first frame | 260 ms vs floor 362 ms, ≤ 318 ms | pass |
| B4 hand-over | process 14 ms | pass (first frame of new file: small clip 23 ms; 1080p not yet measured) |
| B5 playing CPU | 58 ms/s vs floor 69 ms/s (before DEC-023, real audio for all) | pass; to re-run silent |
| B8 memory | idle +17.5 MB, playing +24.5 MB over the floor | **fail** — owner question, DEC-022 |
| B13 thumbnails | median ~40 ms, +57 MB | pass |
| B14 exe size | 0.73 MB | pass |

Paused-CPU numbers from the first run were invalid (harness bug, fixed) and are to be re-measured.

## Next (no owner needed)

1. Fuzz verdict for three seeds with the DEC-024 guard; G1.4 (debug-build interface run).
2. Silent re-measurement of start-up, CPU and memory; soaks (10 min G2.5, 30 min + 200 opens G5.4); B10/B11 cases.
3. The ~130-row corpus (G1.1).

## Waiting for the owner

- **B8** memory budget (DEC-022): relax it, or let the interface share the video device (changes a locked decision).
- **M6** own engine build: needs a Linux build environment installed (O7).
- **O8** signing key (`scripts\new-signing-key.ps1`), then **O9** repository, push, CI, releases (M7.4–M7.5).
- **Demo 1** (sound, lip-sync, look and feel, icon) and **demo 2** (mini player, thumbnails, audio view, motion).
- The Windows 11 Media Player app cannot be installed here (DEC-013); VLC stands in for the head-to-head.
- The engine crash of DEC-024 is worth reporting upstream (mpv).
- VLC recent-list cleanup note (DEC-012).
