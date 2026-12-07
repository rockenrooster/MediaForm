# Status

**Milestone:** M0 done; M1–M4 largely built, gates partly measured · **Updated:** 2026-12-07

## Done

- M0 (all gates; re-verification run owed): engine, video path, corpus 39/39 sw+hw, off-screen baselines, proxy,
  budgets (DEC-001…DEC-014).
- M1 parts: player session, observed properties, reducer with tests, error wording, log file with `error.log` and a
  panic hook, settings with tolerant loading, resume policy, natural path order (unit-tested).
- M2: the interface on composition layers — custom frame and caption buttons, auto-hiding bars, seek bar, volume,
  transport, flyouts, sheets, toasts, centre acknowledgement, empty/error/audio views, fullscreen, mini player, the
  input map; the renderer attached after the window is shown (DEC-017): window 35–60 ms, first frame 260 ms (probe,
  floor 362 ms same session).
- M2.7: `mfcheck ui run tests\ui` — 23 JSON cases, all passing, fully off-screen (posted input, state dump,
  PrintWindow PNGs). What it cannot see is listed in DEC-018.
- M3: tracks/speed/loop/more/context flyouts, queue sheet (play, remove, loop, shuffle, clear), settings sheet
  (applied live, persisted), subtitle auto-load setting, subtitles lifted over the bar, chapter ticks and keys,
  screenshot, resume notice, replay state. Cases 19–23.
- M4.1 single instance (hand-over process 14 ms; bursts folded into one queue; separate windows with the setting
  off), M4.2 media keys/overlay (`mfcheck smtc-probe` passes), M4.3 taskbar buttons (owner check), M4.4 registration
  code (`--register`/`--unregister`, not yet run: G4.3 pending), M4.5 power requests (unit-tested).
- Contrast over a white frame (checklist item 4) measured by case 18.

## Next

- M5: mini player cases (G5.1), seek-bar thumbnails (spike first), final audio view, motion, high contrast,
  performance pass and soak.
- M1 remainder: fuzz (G1.2), engine-backed queue/resume tests (G1.3), the ~130-row corpus (G1.1), the
  no-blocking assertion run (G1.4), `scripts\gate.ps1`.
- M2 remainder: icon (M2.8), gallery, cost budgets B5–B11 measured on this build, 10-minute soak (G2.5).
- M7 local parts: build script, installer, updater port, release script (publishing waits for the owner).

## Open questions for the owner

- The Windows 11 Media Player app cannot be installed on this PC: registering its file types is denied (DEC-013).
  If you want the head-to-head against it, the locked file-association keys need looking at; until then VLC stands in.
- Earlier test runs (before DEC-011) added the test clip to your VLC recent list; it was removed again. If that list
  was full, VLC dropped its oldest entry (DEC-012).
- M6 (own engine build) needs a Linux build environment (WSL or a container runtime): installing one needs your
  approval (PLAN §7 O7).
- Publishing steps (repository, push, releases) will be asked for at M7.5.
- Demo 1 (sound, lip-sync, look and feel, icon) is waiting for you.
