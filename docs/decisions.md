# Decisions

Every decision made or changed while building MediaForm, newest last. PLAN.md §3 holds the locked
decisions; this file records how they were carried out and anything decided since.

## 2026-12-07

**DEC-001 — Standing go-ahead from the owner.** The owner set the goal "implement the plan to completion.
you are allowed to make decisions yourself. stop when you cannot proceed further." Consequences:
- Owner actions that are decisions are taken by the agent and recorded here: confirming budgets (O2),
  the licence (O6: MIT, as in PLAN D16), the engine for public releases (O7), the icon (O3, part).
- Actions that publish or are outward-facing still wait for the owner at the moment of acting
  (O9: creating the public repository, pushing, publishing releases; setting GitHub secrets), as do
  judgements only a person can make (listening and watching at the demos, O3/O5).
- Installing the Windows 11 Media Player app with winget for the head-to-head was approved explicitly
  on 2026-12-07 (O1).

**DEC-002 — A fifth crate, `mf-win`.** Windows code needed by both `MediaForm.exe` and `mfcheck.exe`
(the video D3D11 device and offscreen target, wide strings, later WinHTTP, CNG and registry helpers)
lives in `crates/mf-win`. `mf-core` stays free of `unsafe` and of Windows calls; the updater's rules
live in `mf-core` and its transport and signature check in `mf-win`.

**DEC-003 — Engine pinned.** `engine/engine.lock.json` pins the LGPL prebuilt
`mpv-dev-lgpl-x86_64-20261207-git-afd386480c` (mpv `v0.42.0-269-gafd386480`, FFmpeg
`N-129635-g8f9c58449`, `-Dgpl=false`). The archive is kept in `engine/cache/`; `scripts/fetch-engine.ps1`
reproduces `engine/bin/` bit for bit. Headers vendored from the same commit.

**DEC-004 — Engine smoke results (G0.2 evidence).** `mfcheck doctor` on the reference machine: DLL load
31 ms; create + options + initialise 11 ms; all FFI layout checks pass (node round trip, property event,
command result, end-file event); D3D11 device FL12_1 on the RX 9070 XT; `gpu-next` render context
created; hardware decoding engaged as `d3d11va` (zero-copy on our device); first frame 265 ms after
`loadfile` with an empty shader cache and 35 ms with a warm one.

**DEC-005 — Dev profile.** Dependencies build at `opt-level = 1` in the dev profile so engine-backed tests
and the windowed app are usable in debug builds. Release settings are unchanged (PLAN §5.1 of
plans/03-platform-release.md).

**DEC-006 — Three swap-chain buffers.** With two, `Present(1)` blocks for a vblank whenever the next buffer
is still on screen; the engine's VO thread waits for `report_swap` and 4K60 fell to 30 fps with every drop
counter at 0. Three buffers (one shown, one queued, one drawn) give a full 60 fps on 1080p60 and 2160p60
(scoreboard `2026-12-07-M0-spike`). The render thread logs updates, frames and presents every 5 s.

**DEC-007 — Screenshot method.** `PrintWindow` with `PW_RENDERFULLCONTENT` captures the composition layers
and the video swap chain, and works when the window is not in front; the test tools use it
(`tools/probe/WinProbe.cs`). G0.3 passed: D5 is confirmed as planned (render API, D3D11, `gpu-next`,
MediaForm's own composition swap chain); no fallback rung was needed.

**DEC-008 — Spike code kept.** The M0.3 spike was written as the start of the real `MediaForm.exe` (window
plumbing, composition, render thread, engine start-up) rather than thrown away; M2 replaces its overlay with
the interface.

**DEC-009 — Corpus source and oracle details.** The test picture has a small white square moving along the top
edge (an `overlay` of a 16×16 source), away from the colour sample points: Theora drops identical frames and the
fully static picture produced a 3-frame file. Every video row is encoded with a keyframe each second (`-g 25`).
The seek helper waits for the engine's seek event before its restart event, so a restart left from loading is
not mistaken for the seek's. The end oracle's no-error rule covers the final play-through only, as written in
plans/04-quality.md §3.3. Hardware expectations (`hw`) were recorded from the first hardware run.

**DEC-010 — Seeking in containers without an index.** MPEG-TS and MPEG-PS demuxers land on the keyframe after
the target, so an exact seek could not decode back to it. `mf_core::player::seek_offset_for` sets the engine's
`hr-seek-demuxer-offset` to 1 s for those containers only (other containers keep fast exact seeks); the app and
the oracle apply it after `FILE_LOADED`. ASF's index has one entry per second, so a keyframe seek to 1.5 s can
land 1.46 s early; the `wmv2-wmv` row records a 2 s keyframe tolerance with that reason. Exact seeks in ASF
are precise.
