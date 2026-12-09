# Status

**Milestone:** M0–M5 built and gated off-screen; M7's local parts built and drilled; M6, the release and the demos
wait for the owner.
**Updated:** 2026-12-08

The scoreboard (`scoreboard\SUMMARY.md`) lists every gate run; each entry has a `summary.md` with the gate, threshold,
measured value and verdict. `scripts\gate.ps1 <Mn>` makes them.

## Done (with evidence)

- **M0** all gates (scoreboard/2026-12-07-M0*).
- **M1:** player session, reducer, settings, logs, resume (DEC-021), natural order, folder queue of MediaForm's own
  file types (DEC-028). Corpus of 147 rows covering every registered extension or listing it with the reason
  (DEC-025, DEC-030): all pass in software and in hardware decoding. G1.3 by cases 04, 16, 25–28. G1.4 by the debug
  build opening every corpus file (`ui soak --every`). Fuzz: see "Waiting for the owner".
- **M2:** the interface on composition layers; window 35–60 ms, first frame 260 ms by the probe (floor 362 ms;
  DEC-017). UI test driver with 35 cases, off-screen and silent (DEC-011, DEC-018, DEC-023); error.log is now
  watched in the right folder.
- **M3:** flyouts, queue sheet, settings sheet (live, persisted, corrupt or newer file set aside: cases 23, 35),
  subtitles lifted over the bar, chapters, screenshot, resume notice.
- **M4:** single instance (hand-over ~16 ms; first frame of a handed-over 1080p file 24 ms, case 34), media overlay
  (G4.2), taskbar buttons, file types (G4.3) with self-repair for a moved portable copy, power requests.
- **M5:** mini player (G5.1), thumbnails (G5.2), final audio view, motion, high contrast, contrast over white.
- **M7 local** (scoreboard/2026-12-09-M7-3b89a3e): G7.1 update drill 8/8 (update in 5.1 s, playback continues;
  DEC-027); G7.2 portable copy on another drive under a non-ASCII path; G7.3 install, upgrade, uninstall with the
  registry restored exactly; G7.5 privacy clean over tracked files, the history and the release binaries (the
  release build rewrites build-machine paths); G7.6 robustness 5 rows pass, 7 need a person. `scripts\build.ps1`
  (-Zip, -Installer, -Sign; generates THIRD-PARTY-NOTICES.md), `scripts\release.ps1`, `scripts\new-signing-key.ps1`
  (the owner's), `.github\workflows\release.yml`, README with the footprint table, user guide, architecture and
  engine notes.

## Measured against budgets (release build, off-screen)

See the newest M2 and M5 entries in `scoreboard\SUMMARY.md` for the full table. Pass: B1 32 ms; B2 225 ms (floor
298, VLC 571); B4 16 ms / 31 ms; B5 36 ms/s (floor 43); B6 and B7 0.04 ms/s; B9 0 and 0 frames dropped (DEC-031);
B10 worst flush 1.7 ms, input 1.4 ms and B11 5.3 MB (DEC-033); B13 ~40 ms and +57 MB; B14 0.82 MB. Fail, with the
owner: **B3** cold start 378–538 ms against floor + 60 (DEC-031), **B8** memory (DEC-022), **B12** soaks: 10 min
+188 MB, 30 min +67 MB, 200 opens +65 MB, handles flat (DEC-032).

Gate runs: M1 3/4 (G1.2), M2 10/13 at 320a88e (B3, B8, G2.5; the everyday soak passes), M3 3/3, M4 3/3,
M5 10/16 (B3, B8, the G5.4 soaks, G5.3 which needs every budget green, and B10/B11 measured before DEC-033's fix),
M7 4/4 local, release 4/5 (the key); every milestone also has its owner-judged looks or demo gates.

## Waiting for the owner

- **B8 memory** (DEC-022): relax it to about floor + 20 MB idle and + 26 MB playing, or let the interface share the
  video device (changes a locked decision).
- **B3 cold start** (DEC-031): 20–180 ms over across five gate runs (median of five cold starts each); the remedy would be shipping a pre-built shader cache.
- **B12 soak** (DEC-032): the engine keeps about 175 MB for the formats it has met (no growth when they come back);
  the whole-corpus soak grows about +190 MB against 5 MB; a soak over a dozen everyday files grew +19.5 MB once and passed
  at +3.6 MB once. Choose the measure, or ask for the
  renderer to be remade to bound it.
- **G1.2 fuzz** (DEC-029): seeds 1 and 3 pass, seed 2 measures +44.5 MB against +30 MB. Replaying seed 2 after a full
  pass grows +15.4 MB, which matches the graphics driver's own retention per device made; the rest is paid once by
  formats first used after the 60 s warm-up. Accept the replay as the measure, or keep the gate as failing.
- **O8** the signing key (`scripts\new-signing-key.ps1`), then **O9** the repository, push, the secret and the first
  release (`scripts\release.ps1`; G7.4).
- **M6** own engine build: needs a Linux build environment (O7).
- **Demo 1** (sound, lip-sync, look and feel, icon) and **demo 2** (mini player, thumbnails, audio view, motion,
  taskbar buttons and jump list); the looks checklists (G2.4, G3.4, G5.5): captures and the checklist, with the lines
  automated cases already measure marked, are in `scoreboard\2026-12-09-looks-320a88e\checklist.md`.
- **Robustness rows that need a person** (G7.6): driver reset, a too-old engine, the panic message on screen, a pulled
  drive, an unplugged monitor, sleep/lock/remote desktop, a slow network share.
- The Windows 11 Media Player app cannot be installed here (DEC-013); VLC stands in for the head-to-head.
- The engine crash of DEC-024 is worth reporting upstream (mpv).
- **M8:** the owner's library scan, sign-off and version 1.0.
- **Re-verification** from a clean clone (plans/04-quality.md §2) is run once a milestone's failing gates are settled
  with the owner; until then no milestone is declared done.
