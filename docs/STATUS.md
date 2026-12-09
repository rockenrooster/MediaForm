# Status

**Milestone:** M0–M5 built and gated off-screen; M2 and M5 gates re-running after the soak fixes (DEC-040, DEC-041);
M1's clean-clone re-verification next; M7's local parts built and drilled. What remains after that is the owner's: the
demos and looks, the signing key, the repository and the first release, M6's build environment, and the robustness
rows that need hands.
**Updated:** 2026-12-09

The scoreboard (`scoreboard\SUMMARY.md`) lists every gate run; each entry has a `summary.md` with the gate, threshold,
measured value and verdict. `scripts\gate.ps1 <Mn>` makes them; `scripts\reverify.ps1 <Mn>` re-runs one from a clean
clone. The owner delegated decisions for this run of the plan; those taken under it are DEC-034 to DEC-041.

## Done (with evidence)

- **M0** all gates (scoreboard/2026-12-07-M0*).
- **M1** (scoreboard/2026-12-09-M1-774a16c, 4/4): player session, reducer, settings, logs, resume (DEC-021), natural order,
  folder queue of MediaForm's own file types (DEC-028).
  Corpus of 147 rows covering every registered extension or listing it with the reason (DEC-025, DEC-030): all pass
  in software and in hardware decoding. Fuzz over a replayed pass: +19.7, +20.2, +21.2 MB against +30 (DEC-036).
  G1.3 by cases 04, 16, 25–28; G1.4 by the debug build opening every corpus file.
- **M2** (scoreboard/2026-12-09-M2-af8d189, 13/13 + looks for the owner): the interface on composition layers, drawn
  with WARP while the video keeps the GPU (DEC-034); 37 interface cases, off-screen and silent; the everyday soak
  +1.3 MB (DEC-037), though that soak ran with the folder queue on (DEC-041); re-running.
- **M3** (2026-12-09-M3-fb34bd6, 3/3 + looks): flyouts, queue sheet, settings sheet (corrupt or newer file set aside),
  subtitles lifted over the bar, chapters, screenshot, resume notice.
- **M4** (2026-12-09-M4-fb34bd6, 3/3 + demo): single instance (hand-over ~16 ms; a handed-over 1080p file's first
  frame ~31 ms), media overlay, taskbar buttons, file types with self-repair for a moved portable copy, power requests.
- **M5** (2026-12-09-M5-af8d189: 15 pass, G5.4 failed for the reasons of DEC-040 and DEC-041; re-running): mini
  player, thumbnails, final audio view, motion, high contrast, contrast over white.
- **M7 local** (2026-12-09-M7-3b89a3e and later runs): G7.1 update drill 8/8 (DEC-027); G7.2 portable copy on another
  drive under a non-ASCII path; G7.3 install, upgrade, uninstall with the registry restored exactly; G7.5 privacy clean
  over tracked files, the history and the release binaries; G7.6 robustness 8 rows pass off-screen (DEC-038).
  `scripts\build.ps1` (-Zip, -Installer, -Sign; notices generated; the shipped shader cache, DEC-035),
  `scripts\release.ps1`, `scripts\new-signing-key.ps1` (the owner's), `.github\workflows\release.yml`, README with the
  footprint table, user guide, architecture and engine notes.

## Measured against budgets (release build, off-screen; M2 at af8d189)

B1 34 ms; B2 232 ms (floor 315, VLC 604); B3 a fresh install 224 ms (377 without the shipped cache; DEC-035);
B4 16 ms / 31 ms; B5 36 ms/s (floor 45); B6 and B7 0.04 ms/s; B8 idle 52.5 MB and playing 89.5 MB against the floor's
51.3 and 81.2 (DEC-034); B9 0 and 0 frames dropped; B10 worst flush 2.9 ms, input 1.8 ms (DEC-039); B11 5.0 MB;
B12 (being re-measured after DEC-040 and DEC-041: scratch runs give 200 opens +0.2 MB and 30 minutes -40.6 MB);
B13 ~40 ms and +57 MB; B14 0.83 MB.

## Waiting for the owner

- **Demo 1** (sound, lip-sync, look and feel, icon) and **demo 2** (mini player, thumbnails, audio view, motion,
  taskbar buttons and jump list); the looks checklists (G2.4, G3.4, G5.5): captures and the checklist, with the lines
  automated cases already measure marked, are in `scoreboard\2026-12-09-looks-320a88e\checklist.md`. M2–M5 are
  declared done after these, each with its clean-clone re-verification (`scripts\reverify.ps1`).
- **O8** the signing key (`scripts\new-signing-key.ps1`), then **O9** the repository, push, the secret and the first
  release (`scripts\release.ps1`; G7.4 CI).
- **M6** own engine build: needs a Linux build environment installed (O7).
- **Robustness rows that need a person** (G7.6): the panic message on screen, a GPU driver reset, a pulled drive, an
  unplugged monitor, sleep/lock/remote desktop.
- Decisions taken under the delegation that the owner may want to revisit: the interface on WARP (DEC-034), the
  shipped shader cache (DEC-035), the replayed fuzz pass (DEC-036), the everyday soak as B12's measure (DEC-037).
- The Windows 11 Media Player app cannot be installed here (DEC-013); VLC stands in for the head-to-head.
- The engine crash of DEC-024 is worth reporting upstream (mpv).
- **M8:** the owner's library scan, sign-off and version 1.0.
