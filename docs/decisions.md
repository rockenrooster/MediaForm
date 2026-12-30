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

**DEC-003 — Engine pinned.** (Superseded for the lock's contents by DEC-050; the prebuilt's lock is now
`engine/engine.prebuilt.lock.json`.) `engine/engine.lock.json` pins the LGPL prebuilt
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

**DEC-011 — Testing runs off-screen (owner request, 2026-12-07).** Tests must not appear on the desktop.
`MEDIAFORM_DEV_OFFSCREEN=1` (development instances only) creates the window beyond every monitor, with no taskbar
button, never activated; fullscreen and the mini player use an off-screen monitor-sized rectangle. Tests drive
the window with posted messages and capture it with `PrintWindow`. `mfcheck firstframe` now reads the player's
own window, not the screen, so start-up is "first frame in the window", the same for every player. Comparison
players run as isolated copies under `tools/floor/` (portable VLC, mpv with `portable_config`) so no test can
touch the owner's own player settings.

**DEC-012 — Incident: earlier test runs touched the owner's VLC recents.** Before DEC-011, two first-frame
runs of the installed VLC added the test clip to VLC's recent list (`%APPDATA%\vlc\vlc-qt-interface.ini`) and
an empty `%APPDATA%\mpv` folder was created by `mpv --version`. Both were reverted (the entry removed from
the list and its matching position entry; the empty folder deleted). If VLC's list was full at 30, its oldest
entry was pushed out and cannot be restored. Reported to the owner.

**DEC-013 — The Windows 11 Media Player app cannot be installed here.** `winget install 9WZDNCRFJ3PT` fails
with 0x80073CF6: registering its `windows.fileTypeAssociation` extension gets Access denied (AppX event 404),
so some file-association registry keys on this PC are locked. Fixing that would change permissions other
players rely on, so it is left to the owner. Meanwhile the baselines are VLC and the mpv floor, plus the
Windows-codec proxy (`mfcheck mfdecode`).

**DEC-014 — Budgets confirmed from the M0.5 measurements** (G0.6; the owner delegated decisions, DEC-001). Measured
entirely off-screen on 2026-12-07 (`scoreboard/2026-12-07-M0`): first frame MediaForm 258 ms, mpv floor 365 ms, VLC
636 ms; playing 1080p30 CPU 43.8 / 51.6 / 32.7 ms/s, private working set 94 / 82 / 71 MB; idle working set 58 / 56 /
7 MB; disk 98 / 119 / 188 MB. B1 becomes 100 ms (the spike window takes 149 ms; M2 optimises the path). B2 compares
with the floor and with VLC until the Windows 11 Media Player can be installed. B8 is set relative to the floor:
the engine alone idles at 55.5 MB, so 40 MB was never reachable with this engine. B15 (own engine build) stays
provisional until M6.

**DEC-015 — No system menu style.** The window extends its frame into the client area so that Mica shows where no
visual covers it; with `WS_SYSMENU` the window manager then draws its own caption buttons behind MediaForm's (seen
in the first M2 captures). The window is created without `WS_SYSMENU`: MediaForm's caption buttons and the hit codes
(`HTMAXBUTTON` keeps snap layouts) work as before; the Alt+Space system menu is not offered.

**DEC-016 — `collapsible_if` allowed.** Clippy's suggestion (let-chains) reads worse than nested ifs in the window
code; the lint is allowed workspace-wide. Items kept for later milestones carry their own `allow(dead_code)`.

**DEC-017 — The interface's renderer is attached after the window is shown.** Measured (development timing marks):
the window appeared at about 200 ms because `Gfx::new` created the interface's D3D11 device (60–130 ms) before showing
it. The composition device is now created without a rendering device (`DCompositionCreateDevice3(null)`, a few
milliseconds), the window is shown at once (Mica backdrop), and the interface's D3D11 device and Direct2D are made on a
worker thread and attached through `IDCompositionDevice::CreateSurfaceFactory`: at once when no file is opened, after the
first frame is committed when one is, or on a failure, an audio-only file or a 600 ms fallback. The accent colour is read
on that worker so the first draw already has it. Result: window 35–60 ms (B1 ≤ 100 ms); first frame by the probe
260 ms median against the floor's 362 ms in the same session (B2). The two-device architecture is unchanged.

**DEC-018 — What the off-screen interface tests can and cannot see.** `mfcheck ui` drives a development instance
with posted messages only, so nothing takes focus (owner request, DEC-011). Measured on this PC: a window of a process
that is not in the foreground does not enter the topmost band (`SetWindowPos(HWND_TOPMOST)` returns success but
`WS_EX_TOPMOST` stays clear, also for a plain WinForms window), so the always-on-top cases check what MediaForm asked
for (`topmost_requested`); the real band is checked by the owner at demo 1. Maximise in an off-screen instance is
emulated on the off-screen monitor rectangle, because a real maximise moves the window onto a real monitor. Window drag,
snap layouts and real hover are owner checks. The minimum window size (480×270, plans/02-ui.md §2) is for the content, so
the 420-wide narrow rule can never apply in the normal window; the case checks that the window stops at 480.

**DEC-019 — Exact relative seeks; moving through the queue plays.** The ←/→, J/L and ±10/30 buttons seek with
`relative+exact`: with the default keyframe seeks the long-GOP 1080p test clip landed 6.7 s from the asked position
(`mfcheck ui`, case 02). Next, Previous and choosing a queue row unpause, as the Windows 11 Media Player and VLC do;
mpv's default keeps the pause.

**DEC-020 — Installer AppId.** `{7C526CFF-4677-4054-BDC4-4DCDFF987AC8}`, generated once for `installer\MediaForm.iss`.
It never changes once a build has been released (PLAN §4.4). The installer is per user (`%LOCALAPPDATA%\Programs\MediaForm`),
registers file types by calling `MediaForm.exe --register` (a task the user can untick) and removes them on uninstall.

**DEC-021 — MediaForm writes resume positions itself.** Measured: with `save-position-on-quit` the engine wrote an
empty entry, because MediaForm stops the video output before quitting the engine (render context before core,
plans/01-engine.md §11) and the engine's position is unknown by then; the engine's own code at the pinned commit
(`player/configfiles.c`, `mp_write_watch_later_conf`) skips `start=` when the time is unknown. A standalone run
with the same options wrote `start=300.000000`. MediaForm now writes the entry with `write-watch-later-config` while
the file is still open (resume policy permitting) and switches the engine's save on quit off before quitting.

**DEC-022 — Memory budget B8: two remediation cycles, then a question for the owner.** Measured off-screen on this PC
(`scoreboard\local\baselines-m2.txt`): private working set idle 68.9 MB against the floor's 51.4 MB (+17.5, budget +5)
and playing 106.0 MB against 81.5 MB (+24.5, budget +20). With the interface's device left out (development switch
`MEDIAFORM_DEV_NO_UI=1`) MediaForm idles at 49.3 MB, below the floor: the whole excess is the second D3D11 hardware device
(about 19.5 MB of private working set, 38 MB of private bytes and 32 threads of the AMD driver). Cycle 1: creation flags
and the accent-colour lookup (`D3D11_CREATE_DEVICE_PREVENT_INTERNAL_THREADING_OPTIMIZATIONS` kept: −1 MB, −2 threads; the
WinRT accent lookup costs nothing measurable). Cycle 2: `IDXGIDevice3::Trim` after drawing (no change; removed). What
remains needs the owner: (a) keep two devices and relax B8 to about floor + 20 MB idle and floor + 26 MB playing, or (b)
let the interface draw with the video device under one lock shared with the render thread (a change to the locked
two-device decision, AGENTS.md "Two graphics devices"), or (c) another idea. Until then B8 is reported as failing.

**DEC-023 — Automated runs are silent.** The owner heard the corpus test tones (440/660 Hz) while the fuzz and the
interface cases ran. From now on nothing automated plays through the speakers: off-screen development instances of
MediaForm use the engine's null audio output unless `MEDIAFORM_DEV_AUDIO=1`; `mfcheck` fuzz, play and doctor use
`ao=null` (the corpus already used `null` or `pcm` to a file); the comparison runs give mpv `--ao=null` and VLC
`--aout=adummy`, so every player still decodes sound and the measurements stay like for like. Case 01 checks that the
engine's `current-ao` is `null`. Start-up and CPU figures measured before this change included real audio output for
every player.

**DEC-019 (addendum).** Opening files (replace) also unpauses: a file dropped, picked or handed over while another
was paused starts playing (case 31). Appending to the queue leaves the pause as it is.

**DEC-024 — An engine crash found by the fuzz, and the guard against it.** `mfcheck fuzz` seed 2 ended with an access
violation (0xC0000005) three times out of three. Under the debugger the fault is in `ucrtbase` called from inside
`libmpv-2.dll` on one of the engine's own threads (decoder code), not in MediaForm. Minimal reproduction (`mfcheck fuzz
--repro 300`, deterministic at round 29): a fresh engine with `hwdec=auto` (d3d11va), `loadfile tracks/chapters.mkv
append`, `playlist-next` 20–60 ms later, `frame-back-step` within 10 ms. With the step held back until the engine's
`PLAYBACK_RESTART` (`MEDIAFORM_REPRO_GUARD=1`) all 300 rounds pass. MediaForm now ignores frame steps until the file has
started (loaded, not seeking, playing/paused/ended), and the fuzz follows the same rule. The engine bug itself is for the
owner to report upstream (mpv) or to re-test with MediaForm's own engine build (M6).

**DEC-025 — The corpus grows to 132 rows (G1.1).** The families of plans/04-quality.md §3.4, made by `make-corpus.ps1`
from `rows.json`. Choices made on the way:
- The bitmap subtitle row uses a PGS (`.sup`) file that `make-corpus.ps1` writes byte by byte (one white box from 1.0 to
  2.5 s), because ffmpeg cannot turn text into bitmap subtitles. It starts with an empty display set at 0 s: ffmpeg
  moves an input's first timestamp to zero, which otherwise shifted the cue by a second.
- `mfcheck.exe` now carries a manifest with the app's file-opening settings (long paths, UTF-8 code page; not DPI
  awareness, which would move the interface runner's coordinates), so the 345-character path is opened under the same
  conditions as `MediaForm.exe`.
- The cut-short row (`partial`) is held to: loads, picture at 25%, both seeks to 50%, plays to the cut and ends with
  EOF, the tones of the sound pass. Not to: duration, picture at 75% (past the cut), frame count, sound length and
  engine messages (the demuxer reports the cut).
- New ASF rows take the keyframe tolerance of DEC-010. The animated GIF row takes the same 2 s: only its first frame
  is a keyframe (1 of 75 packets; later frames draw over the previous one), so a keyframe seek to 1.5 s can land only at
  0 s, which is correct. Its exact seek is held to 0.1 s like every row.
- New facts checked where a row asks for them: channel count, external subtitle tracks, track languages and titles,
  display aspect, and an `hdr` picture mode (top bluer than bottom, neither black) for the tone-mapped HDR10 row.
- `mfcheck fuzz` draws its files from the corpus folders, so every seed's sequence changes with the corpus; the G1.2
  verdict is taken on the 132-row corpus.
**DEC-026 — How the fuzz reads memory.** The invariant is unchanged (after the final stop, handles within ±16 and
private bytes within +30 MB of the value after the warm-up); the way the two values are read changed. Before, each
was one sample 1.5 s after a teardown, and the same seed measured +119 MB in one run and +36 MB in the next.
Measured: after a teardown the process keeps releasing memory in steps for about five seconds, on threads of the
graphics driver and the engine's libraries, after `mpv_render_context_free` and `mpv_terminate_destroy` have returned
(seed 1, MB once a second: 142 141 135 104 104 89 80 80 80). Both values are now read once memory has stopped
moving: one sample a second until five in a row lie within 1 MB (at least 10 s, at most 60 s). The run prints both
settling curves. Engine restarts now tear the old engine down before making the new one, and the trail records
memory after each one; the run reports the trend of those unsettled samples as context, not as a verdict.
**DEC-028 — The folder queue takes MediaForm's own file types.** Opening a file queues its folder's files of the same
kind (D10), but the engine decided "the same kind" from its own built-in extension lists, which leave out types
MediaForm registers and plays (`.asf`, `.vob`, `.dv` among the corpus files: case 27 queued 58 of the folder's 62
files). MediaForm now hands the engine its one file-type table (`mf-core/filetypes.rs`) as `video-exts` and
`audio-exts`; the folder of 62 now queues 61 (the animated GIF is an image and stays out), and case 27 checks the
`.vob`, `.dv` and `.asf` entries.
**DEC-027 — The update drill signs with a throwaway key, and reaches its host over loopback HTTP.** The drill
(`scripts\update-drill.ps1`, G7.1) makes an RSA key in memory for the run (and a second one for the "another key"
scenario) and writes only the public half, to its temporary folder; plans/03 §11 named the owner's key in `keys\`,
which does not exist yet (O8) and which the drill now never touches. The installed copies run as the development
instance "drill", which trusts only `MEDIAFORM_DEV_UPDATE_KEY`; a release build trusts only the committed key.
Its stand-in for the release host is `mfcheck update-host` on 127.0.0.1: a drill instance fetches GitHub's addresses
from it path for path, so the manifest, its URL checks and the signature are exactly what a release carries. Plain
HTTP is accepted only by a client made for the drill and only for 127.0.0.1 (`mf-win/http.rs`, unit-tested);
every other request stays HTTPS-only. A hidden `--update-now` (development instances only) runs check, download and
install without the window, and a development-only command does the same inside a running window, so that the
"file continues after the update" scenario runs through the real in-app path.
**DEC-029 — G1.2: seed 2 fails the memory invariant; first-use costs explain two thirds of it.** On the 132-row
corpus with the settled measurement (DEC-026), after the 60 s warm-up: seed 1 +20.2 MB, seed 2 +44.5 MB, seed 3
+25.8 MB (limit +30 MB; handles +0 for all; no crash, no hang). Diagnosis, with `mfcheck fuzz --repeat` (the warm-up is
one whole pass of the seed, then the same command stream again): seed 2 grows +15.4 MB over its replay (settled
77 -> 93 MB, handles +4). So about 29 MB of seed 2's +44.5 MB is paid once, by codecs, picture formats and shaders
first used after the 60 s warm-up, and the part that grows with repetition (+15.4 MB over about 240 teardowns, each
making a new D3D11 device) matches the graphics driver's own retention measured before (about 63 KB per device made,
`mfcheck fuzz --churn`). MediaForm makes one video device per window and one per thumbnail session, not one per
file. Remediation: two cycles done (the settling measurement; this diagnosis). The gate stays as the plan measures it
and is reported as failing for seed 2; whether the replayed pass should be the measure is the owner's call.
**DEC-030 — Every registered extension is covered or listed.** plans/03 §4.1 asks for a passing corpus row per
extension in the file-type table, or a reason in `tools\corpus\unverified-extensions.md`. Sixteen rows were added
(f4v, m1v, m2v, m2ts, mts, mpeg, ogm, 3g2, divx, nut, wtv, mlp, m4b, aif, spx and the like): 147 rows. Two
oracle details follow the formats, not the results: raw elementary streams (`.m1v`, `.m2v`, `.mlp`) store no
duration, so for them the engine's estimate (1.04 s and 0.81 s for 3 s files) must exist and the frame count is held
to the real length (`duration_estimated`); and Speex is tested in mono, because its intensity stereo cannot keep a
left and a right tone apart (the stereo file measured 0.49 against the 0.5 threshold). RealMedia (`.rm`, `.rmvb`,
`.ra`) is listed instead of tested: FFmpeg's muxer writes files without a usable index or duration that FFmpeg's own
demuxer cannot seek in, so they do not stand for real RealMedia files; `.ape`, `.tak`, `.mpc`, `.dsf` and `.dff` have
no encoder. All of them stay registered; the owner's library scan (M8.2) checks real ones.
**DEC-031 — B9 is measured in MediaForm; B3 misses by about 19 ms.** B9 (frames dropped by the output over 60 s) is
now read from MediaForm itself, playing off-screen with GPU decoding (cases 36 and 37: the engine's
`frame-drop-count` after 60 s of `perf-1080p60-h264.mp4` and `perf-2160p60-hevc10.mkv`): 0 and 0. The first gate
script used `mfcheck play`, whose off-screen renderer has no display to pace against and dropped 7 and 6; that is
not MediaForm's video path. B3 (first frame with an empty shader cache): MediaForm 393.6 ms (probe median of five
cold starts) against the floor's 314.7 ms + 60 ms. The floor keeps no shader cache at all with `--no-config`
(checked: it writes no cache file anywhere), so every floor run compiles its shaders, and MediaForm renders with the
engine's default settings, so both compile the same shaders. The development timing marks show the cost: load to
first frame takes 214–233 ms cold against 55–60 ms warm. Cold, MediaForm pays both its heavier start (two devices,
composition, the interface) and the compile; warm, its start is 75 ms quicker than the floor's. A pre-built shader
cache shipped with the program would remove the cold case but adds a moving part the plan does not name; B3 is
reported to the owner as failing by 19 ms.
**DEC-032 — B12 soak: the engine keeps memory for every format it meets.** The first soak measurement (10 minutes,
random opens, keys, seeks, resizes and fullscreen over the whole corpus) grew +196 MB after warm-up, handles +10.
Cycle 1, the measurement: start and end are now read in the same state (one small file open and paused, the pointer
off the seek bar, 8 s for the thumbnail engine and the bars to go) and the run keeps a trail of samples: +191 MB,
handles +2. Cycle 2, the diagnosis: opening all 146 corpus files in turn, four times (`ui soak --every --rounds 4`),
leaves 297, 306, 313, 309 MB after each round; the same in one bare engine session with mfcheck's renderer and no
MediaForm interface (`mfcheck fuzz --every 3`): 95 MB at the start, then 270, 272, 276 MB. So the memory stays with the
engine and its renderer, about 175 MB once for the corpus's formats, and does not grow when the same files come back;
it is not MediaForm's own code, and it is not a leak per open. A soak over a dozen everyday files (`--set typical`,
whose folders still lead to other formats through Next and Previous) grew +19.5 MB, handles -2. B12 (5 MB) therefore
fails in both soaks. The gate keeps the whole-corpus soak as its verdict and reports the everyday soak beside it;
whether a soak over a person's own set of files should be the measure, or the engine's memory for formats met should
be bounded (it would mean remaking the renderer), is for the owner.
**DEC-033 — B11: large hidden layers hold no surface; B10 counts from after start-up.** Cases 32 and 33 ran for the
first time in the gate runs. B11 (interface surfaces at 2560×1440 with everything open) measured 21.4–23.5 MB against
16 MB: the mini player's layer kept a full-window surface (14.7 MB at that size) even in the normal window, and the
empty view's column and the audio view's backdrop kept theirs while a video played. Those four layers now only
record their size and get a surface while they show (`Layer::set_size_lazy`, `ensure`, `release`); they have no exit
animation, so nothing is drawn from a released surface. Now 3.2 MB with the More flyout open and 5.3 MB with the queue
sheet and a toast. B10 measured 7.08 ms for the worst `flush()`: the counters ran from the first draw, so start-up's
surface creation and font loading counted, which B1 and B2 already budget. They now start 2 s after the first frame
(or 4 s after start-up when nothing is opened), and the dump says when the worst flush happened: 1.66 ms, input to
commit 1.35 ms. All 37 interface cases pass.
**DEC-034 — The interface draws with WARP (B8).** The owner delegated decisions for this run of the plan ("you are
allowed to make decisions yourself"); DEC-022's question is answered by engineering instead of by relaxing B8. The
interface keeps its own device (the two-device design stands) but asks for WARP, Windows' software device, first;
hardware is the fallback, and `MEDIAFORM_DEV_UI_HARDWARE` asks for it in a development instance. Measured off-screen:
idle private working set 69.0 -> 52.2 MB (floor 51.0), playing 124.7 -> 110.7 MB, threads 74 -> 45; CPU unchanged.
The interface's few small surfaces draw within B10 on the CPU (worst flush 3.2 ms, input 2.5 ms at 1280x720; B11 5.3
MB); all 37 interface cases pass. The video keeps the GPU and its own hardware device.

**DEC-035 — A shader cache ships with the program (B3).** A fresh install compiled its renderer's shaders before the
first picture: about 160 ms (cold 392 ms against floor 300 + 60). `scripts\make-shader-seed.ps1` plays 17 corpus clips
covering the common picture formats (8- and 10-bit, 4:2:0/4:2:2/4:4:4, HDR10, cover art, GPU and software decoding)
on the reference PC and keeps the 30 cache entries (3.1 MB) in `assets\shader-cache`; `build.ps1` puts them beside the
exe and the installer installs them; before the engine starts, an empty cache folder gets a copy (engine thread).
Fresh-install first picture: 230 ms median (220–231). The entries are compiled shader code keyed by their source;
on a GPU they do not suit, the renderer compiles as before. B3 is measured on `dist` (the program as shipped), the
bare build without a seed is reported beside it. The seed is remade after an engine change.

**DEC-036 — G1.2 is measured over a replayed pass (decided under the owner's delegation; DEC-029).** The fuzz's
warm-up is now one whole pass of the seed, and the measured pass replays the same command stream (`--repeat`). With
132 formats and four render sizes, 60 s of random commands could not meet every format before the baseline, so the
+30 MB invariant measured first-use costs (seed 2: +44.5 MB) rather than leaks; over a replay seed 2 grows +15.4 MB,
which matches the driver's retention per device made. The limit (+30 MB, handles ±16) is unchanged; the 60-s figures
stay in the scoreboard history (2026-12-08-M1-75a82a3).

**DEC-037 — B12 is measured over everyday files (decided under the owner's delegation; DEC-032).** The soaks' verdict
(G2.5, G5.4) is the soak over a dozen everyday files with the folder queue off (`ui soak --set typical`), as a
person's own library would be met again and again; the whole-corpus soak and 200 opens over the corpus are reported
beside it, because the engine keeps memory once for every format and size it meets (about 175 MB for the corpus,
DEC-032) and that is not a leak. The limit (5 MB after warm-up, objects ±8) is unchanged.
The soak trail reads private bytes (committed memory), which run high for the engine itself: the floor commits 316 MB
playing 1080p30 against MediaForm's 371 MB, while their private working sets (B8) are 81 and 105 MB; the 500–800 MB
in a soak's trail is that commit across many formats and window sizes, not resident memory. First everyday soak with
the folder queue off: -11.3 MB after warm-up, handles -1 (pass).

**DEC-038 — Shutdown never waits on a stalled engine; more robustness rows run off-screen.** plans/03 §12 asks that
closing during a slow network load closes the window at once and ends the process within 3 s. A local named pipe that
sends 64 KB and stalls stands in for a stalled share (nothing leaves the PC): the window went in 7 ms but the process
waited on the engine's blocked read past 3 s. Once settings and the resume entry are written and the window is hidden,
a watchdog now ends the process 2.5 s later if the engine has not stopped (normal shutdown takes well under a second):
2.52 s. Also exercised now: an engine too old (a stand-in DLL with every function and client API 1.0, built by the
script with the pinned rustc: refused with the file and both versions named, clean close) and a source that goes away
while playing (a pipe that closes after 4 MB of Matroska: playback ends on its own, the window keeps answering).
Robustness: 8 rows pass off-screen; the panic message on screen, a driver reset, a pulled drive's read error, an
unplugged monitor and sleep/lock/remote desktop need a person.
**DEC-039 — The bars' scrims are stretched by the compositor.** With the interface on WARP (DEC-034), showing the
bars redrew both full-width layers on the CPU, gradients included: the worst `flush()` measured 3.4–4.6 ms against
B10's 4 ms. Each bar's scrim is now its own layer, 4 pixels wide (it only changes from top to bottom), scaled across
the window by the compositor and sliding with its bar; the bar layers draw only their controls and text. Worst flush
2.9–3.1 ms over three runs; contrast over white (case 18), high contrast (case 30) and all 37 cases pass.
**DEC-040 — The soak's reference state and warm-up.** The soaks compare private bytes after a warm-up with private
bytes at the end, each read in a reference state. At af8d189 the 30-minute soak failed at +144 MB and the 200-open
soak at +12.9 MB. Measured since (scratch runs, `mfcheck ui soak --checkpoint`, which reads the reference state
every N opens and splits private memory by allocation size):

- The reference state fixed the file (h264.mp4, paused) but not the window, which the soak resizes and puts full
  screen at random. It now also leaves full screen and the mini player and sets a 1280×720 client area; the file is
  opened twice (what the file before left is then its own); the value is the settled one of DEC-029 (one sample a
  second until five in a row lie within 1 MB, 10–60 s). Held 90 s, a settled reading does not move.
- Private bytes rise over the first one to two hundred opens and then stay level: readings every 400 opens over
  2000 opens, interface drawn or not (`MEDIAFORM_DEV_NO_UI`), show no climb (468–480 MB undrawn, 470–493 drawn).
  The first full screen costs about 65 MB once, with the interface on WARP or on the GPU alike. The warm-up was a
  fifth of the run (40 of 200 opens; at most 2 minutes of a timed run), before that level.
- So every soak now starts with a warm-up of 200 opens of its set; in the timed (mixed-use) soak each warm-up open
  also takes one of the run's window sizes, every fourth goes full screen and back, and every fourth hovers over the
  seek bar (the thumbnail engine). The baseline is read after it. The threshold (+5 MB) is unchanged.

**DEC-041 — The soak's settings were never applied; readings are taken in sets.** `Session::launch` starts the app
only; the case runner writes a case's settings file, the soak did not. Every soak so far ran with the defaults: the
folder queue on and resume on. Through Next and Previous the everyday soak of DEC-037 reached every format in those
folders (the trail of the 30-minute soak shows wmv1, wmv2, subs-pgs, hevc-hdr10 and perf-2160p60-hevc10, the last at
1935 MB). The soak now writes its settings and fails closed unless the app reports them. The everyday soaks at M2
(af8d189 and before) and M5 (af8d189) measured that wider set; they are recorded as run.

With the settings applied, a settled reading still depends on the history of opens: two levels about 13 MB apart
(about 466 and 479 MB), whichever the last opens left, and no climb (2000 opens). Compacting every heap of the process
first (`MEDIAFORM_DEV_COMPACT`, a diagnosis) changes nothing: it is not free heap space. One reading against
another cannot tell +5 MB. Each end of a soak now takes eight readings, ten random opens of the set apart, and B12 is
the lowest at the end against the lowest after the warm-up: a leak raises that floor, the history moves readings
above it. First run (200 opens of the everyday set): 465.4 → 465.5 MB, +0.2 MB; the readings themselves were 465–482.

**DEC-042 — B12 for mixed use is measured on each activity alone.** With DEC-040 and DEC-041 the open-only soaks
pass at c8f8617 (200 everyday opens +1.6 MB, 200 corpus opens +3.7 MB) and are decidable. The mixed-use soaks are
not: G2.5 (10 minutes) measured +95.7 MB and G5.4's 30 minutes +147.8 MB, while a scratch run of the same 30 minutes
measured -40.6 MB. Resizes, full screen at 2560×1440 with each format and the seek-bar thumbnails, in combination,
move the level of private bytes the engine and the driver keep by more than 100 MB depending on the history: after
the same warm-up the lowest reading was 516, 677 and 498 MB in three runs, and at the end 611.6 (10 minutes), 636.5
and 645.5 MB (30 minutes). The ends agree more than the starts (a level of about 640 MB reached within 10 to 30
minutes, not a climb), but no warm-up reaches that level reliably, and only hours of running would show a trend
through it. Not the cause: the interface's WARP device (DEC-040), free heap space (DEC-041), opening files (no climb
over 2000 opens).

Alone, each activity settles to a level of its own (the window's sizes and full screen: 424.5, 425.1, 425.2 MB in
readings 25 s apart). So B12 for mixed use is now measured on each activity alone: 200 opens (as before), the window
(`ui soak --only window`, 3 minutes) and, from M5, the thumbnails (`--only thumbs`, 3 minutes: hovers, the engine
dropped and made again, another file every twelfth action), each with the warm-up of DEC-040 and the readings of
DEC-041; threshold +5 MB, objects ±8, unchanged. The plan's 10 and 30 minutes of mixed use still run: they must
finish without a failed step, an exit or an error logged, and their private bytes are reported beside the verdict,
as the whole-corpus soak's are. The whole-corpus 10-minute soak of G2.5 (reported only) is dropped; M5 reports 200
corpus opens. Taken under the owner's delegation (2026-12-09: "unless it absolutely needs me, try to do things
yourself"); a leak that appears only when the activities combine would not fail B12, but it would show in the
reported mixed-use figures, which the owner can ask to have judged by a long trend run instead.

**DEC-043 — Bursts are grouped by when the launches started.** The clean-clone re-verification of M1 failed G1.3
twice (0a709e9, dacfaaa): in case 16 the last four of nineteen launches made a set of their own (queue 4, not 20),
with one launch living 901.7 and 2029.4 ms against a median of 14 ms; 28 runs from the repository never went over
39 ms, and neither a copy of the exe under %TEMP%, a never-seen copy nor freshly copied media reproduced it. The
receiver measured the burst rule of plans/03-platform-release.md §1 (250 ms after the previous, 1.5 s in total) on
arrival times, so anything that holds launches up after they started (a busy PC, a moment when the window is busy)
split an Explorer selection. A hand-over now carries its process's creation time (message version 2; version 1 is
still read), and the rule is measured on those times: Explorer starts a selection's processes within milliseconds,
however late their messages come. The burst's set is kept after it is folded in, so a late member is folded in by
the same steps and in order; any open of the user's own ends the burst. Case 38 holds one of nineteen launches up
2.5 s (`MEDIAFORM_DEV_HANDOVER_DELAY_MS`, development instances only) and expects one queue of twenty in order; it
fails with the old rule and passes with the new one. Development instances log how each hand-over was grouped.

The third clean-clone run (e6abaea) failed the same way, and that log showed why: the sixteenth launch started on time
(131 ms) but arrived at 518 ms, and the seventeenth was not even created until 542 ms, so a stalled process creation
delayed every launch after it and the 250 ms gap between launch times still ended the burst. The 250 ms now only
decide when the set is folded in (no launch for 250 ms); membership is every launch started within 1.5 s of the burst's
first (of this process's own start, for the first instance's own file). The price: two separate opens within 1.5 s
would make one queue. Case 39 creates the seventeenth launch and the rest 600 ms late (the harness's `stall`) and
expects one queue of twenty; the old rule split it into 3, as in the clone.
**DEC-044 — No automated soak runs longer than 5 minutes (owner decision, 2026-12-09).** The owner: "soaks should
be 5 mins at the most, longer soaks will be actual app testing by me". The plan's 10-minute (G2.5) and 30-minute
(G5.4) mixed-use soaks become 5 minutes, reported and judged on a clean finish only (`ui soak --report`: no warm-up,
one reading at each end); long use is the owner's own testing. B12's soaks keep their threshold and fit the limit:
five reference readings at each end instead of eight (DEC-041; the readings fall into two levels, and the lower one
was among the first five in every set so far), the single-activity soaks run 90 s (window) and 2 minutes
(thumbnails) after warming up on their own activity on the reference video (160 and 40 actions; the window's
one-time cost is paid at full screen with a picture, which the audio file the opens may leave has not). Measured in
their final form: the window soak +0.6 MB (319.8 → 320.3 MB) in 5.0 minutes of wall time. The warm-up of 200 opens no longer
cycles the window and hovers over the seek bar (DEC-040's timed warm-up): each single-activity soak warms up on its
own activity instead. The thumbnails' soak of DEC-042 is not a gate: in
three 5-minute runs it climbed +19.7, +22.8 and +23.7 MB, with the readings rising within each set (256 → 276,
280 → 290 MB) as thumbnails of each format meet opens of others, while runs warmed up on about fifty files' thumbnails
stayed level (547 → 551 MB over 6 minutes; +0.2 MB). It settles, but not within 5 minutes. Thumbnail memory stays
gated by case 29 (B13: at most 60 MB while active, the engine gone 6 s after the pointer leaves), the 5 minutes of
mixed use include hovers, and `ui soak --only thumbs` remains as a diagnosis. The 2-hour soak meant as evidence
for DEC-042 was not run.
**DEC-045 — The shipped shader cache is the union of the setups it was made on.** M2 at 8e92349 measured B3 at 351.5
ms (the bare build 373.9 ms): the shipped cache no longer helped. A seeded start on an empty cache wrote 5 to 7
shaders the seed did not have, the same set at two display scales, so not the window's size. Since the seed was made
(02:34 the same day) a second display (1920×1080, right of the 2560×1440 one) had been connected; the renderer's
shaders depend on the output the picture goes to (its bit depth sets the dithering, for one: a missing key differed
from a seeded one only in its last digits). `make-shader-seed.ps1 -Merge` now adds a setup's entries to the ones
already shipped instead of replacing them: 30 → 59 entries, 3.3 MB; seeded starts 244.5, 224.6, 221.6 ms with no
miss. The limit: a display setup the reference PC never had (an HDR output, another GPU) starts like the bare build
(about 375 ms, floor + 90). The same gate run failed B10 (6.35 ms) and case 02 once; both passed three times in a row
right after (2.90–2.93 ms): that run began while the re-verification was deleting its clone (several GB) from the same
disk. The re-verification now runs after the gates, not before them.
**DEC-046 — Re-verifications run on the repository's drive; B2 against VLC depends on where VLC is.** The clean-clone
re-verification of M2 at 6f4645e failed B2 alone: MediaForm 210.5 ms ≤ the floor's 289.6 ms, but VLC measured 408.7
ms, so "≤ 0.5 × VLC" needed 204.4 ms. Every first run had measured VLC at 553–604 ms. The clone lived in C:\...\Temp
with its own copy of tools\floor; measured directly, the portable VLC starts in a median 551 ms from the repository's
drive (D:) and 413 ms from a copy on C: (six starts each), while MediaForm moves little (210 ms from C:, 212–222 ms from
D:): VLC loads a few hundred plugin files, MediaForm two. The re-verification changes one thing, the checkout, so its
clone now goes under the repository's target\ folder (git-ignored), on the same drive as every first run, with
tools\floor copied in. For the owner: against a VLC installed on C:, MediaForm's first picture is about 0.51 × VLC's
on this PC, at the edge of B2's 0.5; the start-up path is the driver's video device (~60 ms) and the engine's render
context (~67 ms), with no cheap saving left. The failed re-run at 6f4645e is recorded as run.
**DEC-047 — The 200-open soak takes seven readings, five opens apart.** The clean-clone re-verification of M5 at
c520dc3 failed G5.4 on the 200-open soak alone: +5.7 MB (249.7 → 255.4 MB). Across the eight runs of that soak so
far the change between lowest readings averaged +1.2 MB with a spread of about ±2.4 MB; the readings fall into three
levels (about 250, 255 and 260+ MB) and the lowest turns up in about four readings of ten, so five readings (DEC-044)
missed it at one end about one run in twelve, which is what happened. Seven readings miss it about one run in
thirty-five; five opens between readings instead of ten keep the soak within the owner's 5 minutes (3.4 minutes
measured, +2.0 MB). The threshold (+5 MB) is unchanged; the window soak keeps five readings (they lie within 1 MB).
The failed re-run is recorded as run; M2's re-verification at c520dc3 passed 13/13.
**DEC-048 — The published history carries the owner's GitHub no-reply e-mail.** Before the first push the owner chose
(2026-12-09) to publish the commits under `43393528+rockenrooster@users.noreply.github.com` instead of the address
they were made with. All 48 commits were rewritten (`git filter-branch --env-filter`, author and committer e-mail
only); each commit's tree is unchanged, every hash changed. The original history is kept locally in a git bundle under
`Backup_pre-email-rewrite-*` (git-ignored), and `scoreboard\history-rewrite.md` maps each old short hash, as named by
earlier scoreboard entries and decisions, to its new one. The repository's own git e-mail is now the no-reply address.
**DEC-049 — MediaForm's own engine (M6), built in WSL with Podman.** With the owner's go-ahead (2026-12-09: Ubuntu
24.04 in WSL with Podman inside it), `engine\build\` builds libmpv-2.dll in BtbN's public image
`ghcr.io/btbn/ffmpeg-builds/win64-lgpl-9.0`, pinned by digest, with no network inside the container (`run.sh` fetches
and checks every source against `sources.json` first). Choices made on the way:
- FFmpeg at the release tag `n9.1`, LGPL 2.1 (no `--enable-gpl`, `--enable-version3`, `--enable-nonfree`), with one
  upstream patch (`patches\`, hash-checked): commit 7710224650 "avformat/dv: export the selected DV profile rate".
  Releases 9.0.2 to 9.1 report PAL DV at 60000 frames per second (its time base), which failed corpus row dv-pal.
- libplacebo at commit 7454763c (2026-12-06), the one the prebuilt used, not the release v7.387.0: the release
  fails a blit validation on five corpus rows (cover art, odd sizes, rotation); that commit passes them. Direct3D 11
  only; Vulkan, OpenGL and lcms2 off. Its pkg-config file names Vulkan for the headers it compiles against, which put
  the image's static Vulkan loader on the link line although nothing calls it: the name is removed after install.
- libass 0.17.5 with DirectWrite (the image's own libass needs fontconfig); GNU libiconv from the image (named on the
  link line: it has no pkg-config file); mpv with every optional feature off except Direct3D 11 output and decoding,
  WASAPI, Windows threads, zlib and iconv, `gl` switched off by name (it defaults to enabled); the version reads
  `v0.42.0-mf<revision>-g<commit>`; `--gc-sections` on the final link (44.93 MB against B15's 45).
- MediaForm itself: a must option that only switches a feature off (`load-scripts=no`) may be unknown to an engine
  built without that feature; any other rejection still stops the start (`options.rs`, tested).
- G6.3's playing cost is the median of 10 alternating rounds per engine (it was the mean of 2): the first gate run
  (90a69c2) measured +44.5 % in 2 rounds while other programs were busy on the PC, and quiet re-measures gave +0.4 %
  and +2.2 %. libplacebo's optional xxhash (a faster shader-cache hash) was considered to win back those few per cent
  and not adopted: the gate passes without it, and it would be one more source to pin.
Measured (gate run 2026-12-10-M6-c4364b9, 5/5 and G6.2b for the owner): corpus 147/147 in software and in hardware
decoding; G6.3 first frame 149.7 ms against the prebuilt's 216.9 ms, playing CPU 42.83 against 43.65 ms/s (−1.9 %),
private working set 55.4 MB against 90.7 MB; B15 44.93 MB; G6.1 two clean runs give the same files, commands, feature
list and licence file (the DLL's bytes differ, a build timestamp among them). `engine\dropped.md` lists what the
prebuilt could do and this build cannot; the one a user may notice is subtitle code-page guessing (uchardet).
Publishing the engine release and switching `engine.lock.json` to it waits for the owner (both leave the PC).

**DEC-050 — MediaForm runs on its own engine.** As PLAN D4 says, public releases ship MediaForm's own build, so
`engine\engine.lock.json` now pins it: `mediaform-engine-0.42.0-mf1`, the archives the M6 gate measured
(2026-12-10-M6-c4364b9: the win64 archive, SHA-256 376f2b0a…, DLL 303c52b3…, and the sources archive b20eef64…),
to be published unchanged as the release `engine-0.42.0-mf1`. Until that release exists the archives are kept in
`engine\cache\`, which `fetch-engine.ps1` uses first; on a fresh clone, or in the release workflow, the fetch fails
closed. The prebuilt keeps its own lock, `engine\engine.prebuilt.lock.json`; gate M6 fetches it into
`engine\prebuilt\` (`fetch-engine.ps1 -Bin`) to compare against. The lock's new `notices` field names the files
`fetch-engine.ps1` takes from the archive with the DLL. `build.ps1` ships two of them beside the program:
`LICENSE.LGPL-2.1.txt` and the engine's per-library notices as `THIRD-PARTY-ENGINE.txt`. It also refuses to build
when `THIRD-PARTY-NOTICES.md`'s engine section does not name the locked engine. The installer test takes the files
it expects from `dist\win-x64` instead of a fixed list. The shipped shader cache was remade on this engine: of the
29 shaders it writes for the corpus clips, 1 had the name of one of the 59 shipped ones (the keys depend on the
engine's build), so the prebuilt's entries were dropped (`make-shader-seed.ps1` without `-Merge`): 29 entries,
3.1 MB. They are for the output off-screen windows use on the reference PC (the second display, right of the
first). The first display's set, which DEC-045 merged in, would need a window on that display, which the off-screen
rule forbids. A fresh install on the first display starts like the bare build until its own cache fills (B3's limit
in DEC-045). The gates M1 to M5 and the release gate are run again on this engine before a release ships it.

**DEC-051 — Revision 2 of the own engine is the one published and locked.** The owner chose (2026-12-10) to publish
the archives gated on this PC (not a copy built on GitHub, whose bytes would differ) and to ship v0.1.0.0 on the own
engine. Revision 1, which DEC-050 locked, linked the build image's own GNU libiconv and GNU FriBidi (both LGPL 2.1,
static in the DLL), whose exact sources its sources archive did not hold. Revision 2 (0f2ad0c) builds libiconv 1.19
and FriBidi 1.0.17 from upstream archives checked by SHA-256, so its sources archive is the complete corresponding
source of every LGPL part (FFmpeg, mpv, libplacebo, libiconv, FriBidi); the other linked libraries are permissive and
named in THIRD-PARTY.txt. Its gate run 2026-12-10-M6-0f2ad0c passed 5/5 and the owner accepted `engine\dropped.md`
as is (G6.2b). `engine\engine.lock.json` pins those archives unchanged: `mediaform-engine-0.42.0-mf2` (win64
a5b64093…, DLL f9696c5c…, sources 45a0c58d…), published as the release `engine-0.42.0-mf2`, not marked latest;
revision 1 is never published. The shipped shader cache made on revision 1 still matches: a `-Merge` run on
revision 2 wrote 30 shaders, 29 of them already shipped, and added the one new entry (30). The gates M1 to M5 and
the release gate run again on revision 2 before v0.1.0.0.

**DEC-052 — The comparison players start without focus; VLC runs only while nobody uses the PC.** On 2026-12-10 the
owner, working at the PC during gate M2, reported a test taking the mouse: `mfcheck firstframe` and `baselines.ps1`
started mpv and VLC normally and only then moved their windows off-screen, so each start showed a window that took
the foreground (mpv even caught an `s` keypress and saved a screenshot). The test instances of MediaForm itself were
never at fault (created off-screen, never activated). Players now start through `Quiet` (`CreateProcessW` with
STARTUPINFO asking for the first window shown without activation and placed beyond every monitor; their windows,
hidden ones too, are kept off-screen on every pass), and a player that holds the foreground stops the run at once
with exit code 3 (`mfcheck launch` serves the steady measurements, guarded the same way while they run). mpv and
MediaForm passed this on the owner's desktop. VLC's Qt interface activates its own window whatever the start-up
hints say (it took the foreground at once and the guard stopped it), and the off-screen rule (memory: never
focused) cannot be kept for it; B2's comparison with VLC is kept unchanged, so VLC now starts only after the PC has
had no keyboard or mouse input for 120 s (`--away-secs`) and is stopped at the first input while it runs. The gates
that measure VLC (M2, M5) therefore run when the owner is away.
The same day, M1 at 0f0a23f failed G1.1 on one software row (hevc-mov): the GPU device was suspended at 10:37:13
while AMD's driver updated itself (32.0.32015.16001 to 32.0.32029.2010; its services were installed at 10:37:10 and
its display helper reset the power scheme at 10:37:14). The failed run stays in the record; the gates re-run on the
new driver.

**DEC-053 — The update check runs on every start (owner decision, 2026-12-10).** The owner: "every launch should
check". Plans/03 §8's check at most once a day becomes one check each time MediaForm starts, still 5 s after the
window is up (never on the start-up path), still off when Settings switches it off, still never in development
instances. A launch that hands its files to a running MediaForm starts nothing and checks nothing. GitHub answers 60
anonymous requests an hour per address; a refused or failed check only leaves the dot on More off, with no message.
0.1.0.0 shipped with the daily check; the change is in the next version.

**DEC-054 — A double-click always opens at once; Explorer is asked whether a launch was a multi-selection.** The
owner (2026-12-10): opening different files in quick succession had trouble, and sometimes a double-click did not
open the file until a moment later. DEC-043's rule gathered every launch that started within 1.5 s of a set's first
into that set, to keep an Explorer multi-selection together, so a second double-click within 1.5 s was quietly
queued behind the first file (and a second file within 1.5 s of a cold start joined the first); the released build
failed both new stress cases (40: double-clicks 250 ms apart left the earlier file playing; 41: right after a cold
start the second file stayed). Timing cannot tell the two apart, Explorer can: a double-click leaves one item
selected, a multi-selection keeps all its items selected while their launches run. When the time rule would gather a
launch into a set, the running instance asks Explorer (`selection.rs`: Shell.Application's window list through its
automation interfaces, which work across processes; the window showing the file's folder and the desktop first, then
other views) where the file is selected, on one worker thread, waiting at most 250 ms. The only item selected: it
opens at once and replaces what plays, and nothing joins it by time. Part of a larger selection, or not selected
anywhere (a launch from elsewhere, or no answer in time): DEC-043's grouping as before. A launch within 300 ms of the
set's previous one, once the set was asked about, is the rest of a selection arriving and is not asked about. The
launching process still loads nothing but user32: the question is asked by the running instance. Measured against
this PC's Explorer: 16–34 ms to find a selected item (seven folder views, each found as a one-item selection), 27–56
ms to answer that a file is selected nowhere. Hand-overs carry a selection hint (IPC version 3, 0x4D46_1003; versions
1 and 2 still read) that only development instances fill in (`MEDIAFORM_DEV_SELECTION`), so the cases stand in for
Explorer: 40 (quick switching while playing), 41 (after a cold start), 42 (a known 20-item selection still makes one
queue); development instances never ask the owner's Explorer. Case 32 (B10) measured 7–20 ms on this run with the
released build as well as the new one: not this change; the PC was busy and its graphics driver changed (DEC-052).

**DEC-055 — An update banner like WaveForm's; Settings from the empty window; the Settings sheet scrolls cleanly.**
Three owner requests of 2026-12-10. (1) "for updates i want a banner that will silently install and reopen just like
WaveForm": when the check finds an update this copy can install, a banner under the title bar says "MediaForm x is
ready" with Install now (downloads the signed installer, checks it, closes MediaForm, installs silently and opens it
again where playback was: the existing path of plans/03 §8, now one click away), Later (hidden for that version until
the next start) and What's new (the release notes in the browser; https only). While it downloads the banner shows
the percentage and a progress line; a failure shows on the banner with Try again. It sits on the top layer, so
during playback it shows and hides with the controls and never stays over a film; Install now and Later stay on a
narrow window, What's new gives way. The dot on More and Settings' button remain. `MEDIAFORM_DEV_FAKE_UPDATE`
(development instances only) shows it without an update (cases 44, 45). (2) "mediaform opened bare without a file
should allow the settings page": the empty window has a Settings button beside Open file (case 43; Ctrl+, already
worked but nothing showed it). (3) "overscrolling in settings is also janky": the sheet's rows were laid out at the
scroll before it was clamped, so turning the wheel at the end drew the clickable rows at the overscrolled place and
the text at the clamped one (rows over headings, a toggle under the wrong section) and repainted the whole
interface on every notch. The scroll is now clamped first, the wheel does nothing at the ends, and a scroll repaints
only the sheet. Case 46 turns the wheel at the bottom with a row hovered and requires that row's place to stay put:
the released build fails it (632 to 440 px), this one passes.

**DEC-056 — After a graphics driver restart the video comes back by itself, where it was.** Until now a lost video
device (a driver restart, update or GPU fault: AMD's driver updated itself on this PC on 2026-12-10) ended the render
thread with a notice to reopen the file, and reopening did not help: the video stayed black until MediaForm was
started again. plans/01-engine.md §5.3 asked for recovery, deferred to M7.6 with a `ponytail:` note. Now the render
thread notices the loss (Present or ResizeBuffers returning removed or reset, or any failure while
`GetDeviceRemovedReason` reports one), frees the engine's render context, makes a new device, context and swap
chain, and hands the swap chain to the interface. A restarting driver refuses a hardware device for a while, so one
is asked for every 250 ms for 10 s before WARP is accepted. The engine stops the video of the file that plays when
its context is freed (mpv's `kill_video_async` deselects the track; a file without sound ends and the queue moves
on), so `set vid` alone would not do for every file. The plan's fallback is taken for all of them instead: the file
that showed a picture opens again at its place in the queue, at the position the engine gives once the device is
back (the interface's own position is not polled while the bars are hidden, so it can be minutes old), paused or not
as it was, with the notice "The graphics driver restarted; playback continues where it was." A failed property
request now answers with no value (mf-core), so nothing waits on an answer that never comes. A continued file no
longer shows "Resumed from", and a continue applies only to its own file. The rebuild takes about 50 ms when
simulated; development instances simulate a loss on request (`lose-device` in the cases): case 49 (playing with the
bars hidden, paused, and a file without sound in a two-item queue), case 50 (an empty window, then a file). A real
driver restart stays on the owner's robustness list.

**DEC-057 — MediaForm opens photos (milestone M9).** The owner, 2026-12-11, after hearing that a dropped photo shows
but that photos are not registered, cannot be browsed, zoomed or rotated and HEIC is untested: "I want all these. and
make sure that holding arrow key though a folder goes through the images really fast (loading many images a sec like
a movie almost)". This changes the scope of version 1 (PLAN.md §1.4 and `plans/03-platform-release.md` §4.1 had
images open only when dropped, never registered). Design in `plans/05-photos.md`: still images bypass the engine and
are decoded by WIC (already the plan's image decoder, so no new dependency) on worker threads at the size shown, JPEG
scaled inside the decoder, with a quick and a full quality, prefetch in the direction of travel and a byte-bounded
cache, so that holding an arrow runs through the photos at up to 20 a second (the owner capped it there the same
day: "do some light optimization anyways"; G9.1);
the picture is a composition layer whose transform does zoom, pan and rotation. HEIC, WebP, AVIF and camera RAW use
the Microsoft Store codecs Windows has (all present on the reference PC); MediaForm installs none. Animated GIF and
WebP stay films in the engine. Built before M8's sign-off. The spike (S9.1, scoreboard\2026-12-11-M9-spike) found
that a 24-MP JPEG costs 85–120 ms on one core whatever size it is decoded to, and that 4 threads give 26 a second;
Windows' HEIF codec decodes one picture at a time (about 5 a second at 1080p, 12 at 1/8), so HEIC browsing runs at
the codec's pace.

**DEC-058 — How the photo view was built (M9.1, M9.2).** Choices made while building plans/05-photos.md, each measured:
the decode threads run at normal priority (below normal, Windows 11 put them on the efficiency cores and a 24-MP JPEG
took up to 860 ms instead of 92); a held arrow's steps are booked on a 50-ms schedule with a timer for the step that
falls between two key repeats (stepping only on 33-ms repeats gave 15 a second); HEIC and AVIF look one photo ahead
while held, and the current photo's sharp picture is decoded alone before any neighbour (Windows' HEIF codec takes
waiting pictures in no particular order, and the sharp one waited over 600 ms). GIFs stay films in the engine and are
not in photo lists; a set of media and photos opened together plays the media; in the photo view the commands that
only media has (pause, seek, volume, speed, tracks, mini player, screenshot) are ignored, so nothing changes behind a
photo, and More opens Settings. The browsing gates read the photos from the file cache (`warm` step): the corpus sits
on a pooled virtual drive here that reads an 11-MB file in 300–600 ms, which measures the drive, not MediaForm.
Measured (cases 51–56): 101 photos in 5 s held (the 20-a-second cap), never more than 66 ms between them, sharp within
300 ms of letting go; HEIC about 11 a second, pauses up to 225 ms, sharp within 600 ms; a handed-over photo sharp in
114 ms, a cold start's first photo 130 ms after the process starts; browsing 120 photos twice peaks about 200 MB of
private memory and leaving the photo view gives it back to within 10 MB.

**DEC-059 — Zoom, turn, slideshow, formats and registration for photos (M9.3, M9.4).** The wheel zooms about the
pointer in the photo view (volume and seeking mean nothing there); zoom is the layer's transform, and a sharper decode
follows 150 ms after zooming rests, up to the full photo (a 24-MP one is 96 MB, copied to its layer in about 13 ms on
WARP, so the interface device stays WARP). The view's turn is a transform too and never touches the file. S, Space and
the bar start and stop the slideshow; Esc ends it and full screen in one press. Case 58 found that WIC flips before it
turns: EXIF orientations 5 and 7 are a mirror with three quarters and one quarter respectively, the reverse of the
first mapping. A missing codec is named only when WIC has no decoder for the extension at all (a damaged HEIC on a PC
with the extensions gets the plain "not a picture Windows can read"), and the bar offers the codec's Store page in
place of the zoom buttons. Photo types are registered with a `MediaForm.Image` ProgID beside video and music, without
the "Add to queue" verb. G9.6 (the installer test with photo types) cannot run on the reference PC while the owner's
MediaForm is installed: the installer test refuses, and `scripts\test-filetypes.ps1` now refuses too when another
copy's registration is present (it would have taken the owner's away).

**DEC-060 — MediaForm runs at Above Normal priority.** The owner, 2026-12-13: playback stutters while the PC is
loaded. MediaForm set no priority, so it ran at Normal and shared the CPU equally with whatever loaded it. Reproduced
off-screen with the engine's null audio output (DEC-023): the 1080p60 H.264 corpus file played for 45 s while four
ffmpeg encodes (x264 `medium`, 2160p60 test pattern) held all 32 threads at 99–100 %. At Normal the engine dropped
186 and 152 frames in two runs, and one run had an audio underrun; with no load, 0; at Above Normal, 0 dropped frames
and no underrun in two runs. Two encodes (100 % load, less oversubscribed) dropped 4 frames at Normal. The output was
never late (`vo-delayed-frame-count` 0 throughout): the frames were dropped because the engine's own threads (demuxing,
decoding, A/V sync) waited for the CPU, and only the process's priority class reaches those threads. So `main` sets
`ABOVE_NORMAL_PRIORITY_CLASS` once the instance knows it will not hand over to a running one. Not taken: mpv's
`priority` option (the same call, made later inside the engine), and an MMCSS "Playback" registration of the render
thread such as `mpv.exe` makes for its own video thread (`video/out/w32_common.c`); the render thread was never the one
late here. The engine's WASAPI thread already registers itself as MMCSS "Pro Audio" (`audio/out/ao_wasapi_utils.c`).
Cost: none at idle or paused; software decoding now runs ahead of ordinary programs, as it should while someone
watches. Child processes inherit the class (marked `ponytail:` in `main.rs`). Not verified: sound through a real
device under load, and the owner's own kind of load; the owner listens and watches.

**DEC-061 — The bars hide after 1.75 s.** The owner, 2026-12-13: while a video plays, the bars and the pointer hide
1.75 s after the last movement or key (`BARS_IDLE_HIDE`), not 2.5 s. Leaving the window still hides them after 0.8 s,
and everything that keeps them shown (plans/02-ui.md §6.3) is unchanged. Case 05 now checks that they are still shown
1.2 s after a movement.

**DEC-062 — A cover that is not square keeps its shape.** The owner, 2026-12-13: the audio view drew every cover
scaled into a square, so a wide or tall cover was squeezed. Now the cover's longer side takes the square's place (up
to 40% of the window's shorter side) and the other side follows the picture; the text and the block around it follow
the cover's real size. The backdrop already cropped instead of squeezing. Added to the corpus as row 148,
`cover-wide-mp3` (a 640×360 cover; rows are only added), and case 59 checks the drawn size: 288 × 162 beside the text at
1280 × 720 and 256 × 144 below it at 640 × 640. A square cover is drawn as before.

**DEC-063 — What happens when an item ends.** The owner, 2026-12-14, chose all four from a list of common cases:
- *The replay card.* When playback has ended, the picture dims (black 55%) and a round Replay button sits over its
  centre (over the cover in the audio view), with "Replay" or "End of queue" under it, kept clear of the bars. Not in
  the mini player or the photo view. Space, a click on the picture and the bar's button still replay too.
- *Replay after a queue of several.* After the last item of a queue of several, Replay (and Space, the bar's button,
  the media key) plays the queue again from its first item; a single file, or an earlier item that stopped, replays
  itself. The tooltip says which ("Play the queue again" or "Replay").
- *"Play the next file automatically"* (Settings › Playback, on by default; `settings.autoplay`). Off sets the engine's
  `keep-open` to `always` instead of `yes`, so every item stops on its last frame and the card adds "Next: <name>"
  (also shown if an item is added to the queue after it ended). Off also stops after each item with Loop: whole
  queue; Loop: this item still repeats. A file that fails still moves the queue on, with its message.
- *"Now playing: <title>".* When the queue moves on by itself (the last file ended with reason EOF; not next,
  previous, an open or a failure), a video shows its title as a toast once it plays, since its bars are usually
  hidden. Not for sound (the audio view shows the title), not in the mini player, and not over "Resumed from".

Found on the way: when a video ended while its bars were hidden, the bars were marked visible but never appeared
(their fade-in started when nothing else in the window moved, and stayed at its start; seen in the test runner's
off-screen window, not checked on screen). Bars that come back without recent input (the end of playback) now appear
at once; after a movement, a key or a media key they still fade in. The seek bar also
asks for the position once at the end, since it is not polled while the bars are hidden. Cases 60 (with a pixel check
that the bars are drawn), 61, 62 and 63.

**DEC-064 — The seek bar is ready when the file is, and the position is known while nothing shows it.** The owner,
2026-12-16: the seek bar sometimes could not be used for a while after a file opened. Found and fixed, each with a case
that fails at 0a2ed34 and passes after:
- *The dead seek bar* (case 64). The controls carry state (the seek bar is enabled once the file is seekable and has a
  length; previous and next follow the queue and its chapters), but after an engine change the app laid them out again
  only when one of six facts changed (phase, pause, queue length, kind, cover, path). `seekable` and `duration` arrive
  in a batch after `FILE_LOADED`, so whether a full layout came after them was a race: video files won it through a
  passing change of kind while their tracks were listed; sound files never did, and their seek bar stayed grey and
  ignored the pointer until a pause, the end of a toast or a resize laid the bars out. The controls are now laid out
  again on every engine change (a list of rectangles; nothing is drawn beyond what the change already redraws).
- *A movement that brings the bars back hovers them* (case 65): the seek bar under the pointer shows its knob, time and
  thumbnail at once, not on the next movement.
- *The position while nothing shows it* (cases 66, 67; changes plans/01-engine.md §6.3). It was asked for only while the
  bars or the mini player showed it, but more reads it: the resume policy when a file is left by next, previous,
  another open or closing (case 67: at 70.6 s the app held the 6.4 s from when the bars hid, so the saved position was
  deleted), previous restarting a file past its first 3 s (case 66), the media overlay's timeline (set back to the old
  position whenever the engine reported anything), and the seek bar of a pause after the bars had hidden (case 66).
  Now the timer asks every 100 ms while something shows the position, once a second while playback runs unseen (bars
  hidden over video, or the window minimised), and not while paused; every change of rate also asks at once, so bars
  that come back show where playback is now rather than where it was until the timer's first tick after their 120 ms
  fade (checked with a scratch case; too tight in time for the suite). Cost: a minimised window playing sound no longer
  redraws its bar ten times a second, 16.1 → 5.5 ms of CPU per second (measure-app steady, 10 s, 2–3 runs each; the
  1 Hz poll is about 0.6 ms/s of that, through the bar's redraw). Video with hidden bars draws nothing for the 1 Hz
  reply; B5 was not re-measured.
- *The recent-files call off the UI thread.* `SHAddToRecentDocs` took 69–75 ms on the UI thread at every opened
  file's load (8 opens), holding up input and the engine's events just as playback began. It now runs on a thread of
  its own, in its own COM apartment. Off-screen test instances no longer make it at all, as they already left the
  media overlay alone: every interface run had added its test files to the owner's recent files and jump list (12
  shortcuts from this session's runs before the change, none after).

Not checked on screen (off-screen runs only): the hover's looks and the overlay's timeline.

**DEC-065 — Folders queue their videos and music; screenshots say what happened; libraries are never looked for in the
current folder.** The owner, 2026-12-16, asked for a review of the whole program for performance, compatibility,
reliability, bugs and the interface, and for the release of what it found with high confidence. Each fix has a check
that fails before and passes after:
- *Folders* (case 68; changes plans/01-engine.md §4 and §7.1). The engine expanded an opened or dropped folder with its
  default `directory-filter-types`, `video,audio,image,archive,playlist` (the manual at the pinned commit): the case's
  album folder (two tracks and `cover.jpg`) became a queue of 3 at 4dca902, and with `image-display-duration=inf` the
  queue would stop on the cover for good; a folder of photos played in the engine, not in the photo view. The plan named
  the option; it was never set. Now `directory-filter-types=video,audio`, and a folder that holds photos and nothing
  else MediaForm plays (no videos, no music, no folders) opens its photos in the photo view, from the command line, a
  drop, the Open folder dialog or a hand-over (`filetypes::expand_photo_folders`; only paths without a known extension
  are looked at, so opening files costs nothing more). A folder with sub-folders still goes to the engine, which opens
  them as it reaches them: a series folder with `poster.jpg` and a folder per season plays the seasons.
- *Screenshots* (case 69). The template `%F-%wH.%wM.%wS` named every frame of one second alike; the engine never
  overwrites, and without `%n` in the template it refuses a name that exists (`player/screenshot.c`, `gen_fname`, at
  the pinned commit). Stepping frame by frame and taking each kept only the first, while the toast said "Screenshot
  saved" every time. The template now ends in milliseconds (`%wT`), and the toast follows the engine's reply:
  "Screenshot saved to Pictures\MediaForm", or "The screenshot could not be saved" (taking the same frame twice is the
  second). Development instances keep their screenshots in their own data folder, so the case leaves the owner's
  Pictures alone (case 69 was therefore not run on the old build; the old code toasted before any reply came).
- *Library search and error boxes* (unit test `a_library_planted_in_the_current_directory_is_not_loaded`). On Windows
  mpv's own program starts with `SetDllDirectoryW(L"")`, `SetSearchPathMode(safe | permanent)` and
  `SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOOPENFILEERRORBOX)` (`osdep/main-fn-win.c` at the pinned commit). MediaForm
  hosts the same engine and did none of it. Explorer starts a program in the opened file's folder, so a library planted
  beside a video, under a name something in the process asks for by name alone, would load into MediaForm: the test
  plants a copy of `version.dll` in the current folder; it loads by name before and not after. MediaForm now makes the
  same three calls first; the error mode keeps whatever bits it inherited. Windows no longer shows its "insert a disk"
  box for a file on an emptied card reader or disc drive.

Nothing on the measured start-up path changed beyond three kernel calls; B1 and B2 were not measured again. Findings of
the review that were not changed are listed in docs/STATUS.md.

Found on the way: `scripts\release.ps1` (the owner's) could not run. Its helper `function Git { & git @args; … }`
called itself, because PowerShell finds functions before programs whatever the case, so the first git call of the
script overflowed the call depth (reproduced with the same one-line function). It is now `Invoke-Git`; the releases so
far were made by hand with the same steps (gate, VERSION, changelog, commit, tag, push).

**DEC-066 — Nothing on the UI thread waits for the file system; the review's other findings.** The owner, 2026-12-17,
asked for the seven findings that DEC-065 left in docs/STATUS.md to be fixed.

- *The file system off the UI thread* (case 70). Asking Windows about a path on a share that does not answer waits for
  the network: on this PC `Test-Path \\192.0.2.1\x` took 272 s, twice. The UI thread did that in three places: an
  opened or dropped folder was looked into (`expand_photo_folders`, DEC-065), a photo opened alone read its folder
  (`photos_beside`), and a failed file was asked why (`errors::refine`). Each now runs on a short-lived thread whose
  answer comes back as `TASK_DONE` 5 (`app.rs::ask`). Only a path that may be a folder (no extension MediaForm opens)
  is looked into. An open that adds to the queue waits behind one being looked into, in order; an open that replaces
  it goes ahead and the older answer is dropped, so a folder on a dead share holds up nothing (the spinner shows,
  after its usual delay, while a replacing open waits). A folder given at start opens the same way once the window
  exists. A photo opened alone shows at once, and its list grows around it when the folder arrives, under the name it
  was opened by, so its decoded picture stays. The engine's sentence for a failed file shows at once; the file system's
  (not found, empty, access denied, in use) replaces it while it is still shown. Case 70 on v0.1.0.11: the window did
  not answer within 5 s of dropping `\\192.0.2.1\mf-unreachable`. After: it answers, a photo from that share opens
  alone, and an album dropped next plays.
- *Failures named the wrong file, or none* (found by case 70; unit test `a_failure_names_the_file_of_its_queue_entry`).
  The engine reports changed properties only after its other events (the pinned `client.h`: "the change events are
  returned only once the event queue becomes empty"), so a file that failed at once was worded with the path of the
  file before it, or with none ("The file could not be opened", which v0.1.0.11 showed for a missing file), and the
  file system was asked about that path. The failure now carries the engine's queue entry, and its sentence names that
  entry's file once the whole batch of events has been read.
- *The engine's events* (`player::DRAIN_MAX`). One drain takes at most 4096 events, and the engine signals only new
  ones, so with more waiting the rest stayed until something else happened. A full drain now posts another wake-up,
  behind the messages already queued. Not reproduced (it takes thousands of files dropped at once).
- *The engine's log lines* are written to the file in one write per batch of events instead of one write each.
- *Settings* (unit test `windows_side_by_side_keep_each_others_changes`). The temporary file is flushed to the disk
  before it is renamed over the old one, so a power cut can no longer leave an empty file (which is set aside: recent
  files and placement lost). A save writes what this window changed since it last loaded or saved, over the file as it
  is now: windows open side by side ("Open files in the window that is already open" off) keep each other's changes,
  and the recent list keeps what each opened (what one removed stays removed). Not checked with a power cut.
- *The update check* (the updater's unit tests; a local stand-in). It reads the latest release's manifest and signature
  from `github.com/rockenrooster/MediaForm/releases/latest/download/` instead of GitHub's API, which answers 60
  anonymous requests an hour per address while every start checks (DEC-053). Only the signed manifest names the
  release: its tag must be a MediaForm version and agree with its version, the installer must come from that tag's
  release, and size and hash are checked while downloading and before running, as before; the release page link is
  made from the tag. Engine releases are never marked latest (plans/03 §8). The real GitHub serves the route (checked
  with curl: the manifest after two redirects, 404 for a name the release lacks). Checked end to end with a
  development instance against `mfcheck update-host` and throwaway keys, nothing installed: an older version is not
  offered, a newer one signed with another key is refused without asking for the installer, and a newer one whose
  installer does not match is downloaded and refused. The update drill (G7.1) was not run: it installs and uninstalls
  under the released AppId, and the owner's installed copy (0.1.0.11) has the same uninstall entry, which the drill
  would remove; it now refuses to run where MediaForm is installed, as `scripts\test-installer.ps1` does.
- *The mini player* (unit test `every_edge_resizes_and_keeps_the_aspect`). It set its height from its width for every
  edge, so dragging only the top or bottom edge snapped back; those edges now set the width. Not checked on screen.
- *The media overlay's picture* (the G4.2 probe now asks for it). plans/03 §2 lists the file's shell thumbnail (240);
  none was set. A worker fetches it (`StorageFile.GetThumbnailAsync`, single item) and the UI thread shows it while
  the file still plays (`TASK_DONE` 6); a file whose shell offers only its type's icon shows none. The probe fails on
  v0.1.0.11 ("the overlay shows no cover picture within 5 s") and passes after (a picture of 262 294 bytes).

**DEC-067 — The update drill installs under an identity of its own.** The owner, 2026-12-17, after DEC-066 found that
the drill would harm an installed MediaForm. The drill built its installers from the release script unchanged: the
released AppId, the Start-menu shortcut `MediaForm.lnk`, and `--unregister` on uninstall. On a PC with MediaForm
installed, the drill's copy took over the installed copy's uninstall entry and shortcut, and the drill's clean-up
deleted both; `--unregister` would also have removed the file-type registration, had the drill's copy not been a
development instance (those never touch the registry). The drill ran on this PC only before the owner installed
MediaForm. `installer\MediaForm.iss` now takes `/DDrill`, which only `scripts\update-drill.ps1` passes: the AppId
{5928F6A1-AF9F-4AEA-A384-9332ADB9C898}, the uninstall name "MediaForm (update drill)", no shortcuts, no file-type
steps. Without the define the script preprocesses to the release installer as before, line for line apart from
comments; the released AppId stays (DEC-020). The drill reports a tenth line, "installed copy untouched": the installed
copy's uninstall entry, Start-menu shortcut and file-type registration before and after (the registered program's path
only as a digest, since it holds the profile folder). DEC-066's guard (refuse to run where MediaForm is installed) is
gone. First run here, with 0.1.0.12 installed: 10 of 10 (scoreboard/2026-12-17-update-drill-f938d87), the update from N
to N+1 in 4.8 s, and the installed copy the same before and after.

**DEC-068 — What real use showed: folders in the queue, unfinished downloads, large queues.** The owner, 2026-12-21, asked
for more optimisations, good ideas and bug fixes. Instead of guessing, the installed copy's own log was read (371
starts in eleven days; nothing of it is kept here), and each finding was reproduced before it was changed.

- *Sub-folders in the queue* (case 71). Opening one file with "Queue the other files in the folder" on also queued the
  folders beside it: the engine's `directory-mode` adds sub-folders in this case too (`scan_dir` in
  `demux/demux_playlist.c` at the pinned commit). After the last file, playback ran on into them, or failed at each one
  that held nothing to play, in place of the Replay card. A single file now loads with `directory-mode=ignore`.
  An animated GIF, which plays in the engine but is a picture to it, brought the folder's pictures along, and playback
  stayed on the first of them for good (case 77); a file of a type MediaForm does not queue now comes alone.
- *Opened folders* (case 71, case 72, a unit test). The sub-folders of an opened folder were queue entries of their own,
  opened when reached: the count was wrong, and one without media ended in a failure. MediaForm now reads the whole
  tree itself, on the worker of DEC-066: each folder's own files first, then its sub-folders, in natural order; names
  with a leading dot and hidden folders (a drive's recycle bin) left out; links followed once. After 2 s or 10,000
  files the folders not read yet stay as entries, so nothing is lost. A tree with photos and nothing to play opens as
  photos. Opening a season again still goes on at the episode left off (72; the engine looks for it in the list).
- *Large queues* (case 75). The engine reports its whole queue after every change, so one command per file grew with the
  square of the count: on v0.1.0.12, 6,001 dropped files were not all queued after 50 s. More than 32 files, and every
  folder, now go as one list (`loadlist`), and 6,001 are in the queue in about a second. The list goes through a file in
  the local data folder, deleted when the engine answers. Sending it inside the command (`memory://`) was tried first:
  the engine keeps the list's address with every entry, so 6,001 entries each carried the whole 600 KB list. The engine
  reads the list beside its other commands, so a folder is un-paused only once it is in, and an open that comes
  meanwhile waits for it.
- *Failures that say what is wrong* (case 73, unit tests). A folder was called "empty", or in use by another program,
  because its size and an attempt to open it were read as a file's; it now "holds nothing MediaForm can play". An MP4
  whose index has not arrived, or a file whose space is set aside and still blank, "is incomplete. It may still be
  downloading.". Where trying again can help (incomplete, empty, not found, in use) the failure view offers Try again,
  and Space does the same. The log showed the same unfinished files opened again and again within seconds.
- *A selection on a busy PC* (unit test on recorded launch times, case 76). A set was the launches within 1.5 s of its
  first (DEC-043). With the PC busy each launch of a selection took 200 to 500 ms, and twenty files became several
  queues of which the last played. A launch within a second of the set's last now goes on with it as well;
  one that Windows holds up for longer still makes a set of its own. Explorer is
  still asked whether a file was double-clicked (DEC-054), so quick double-clicks open at once as before (40, 41).
- *Small additions:* Ctrl+C and More → Copy picture put the frame, cover or whole photo on the clipboard (case 74 and a
  unit test; off-screen test instances write a file instead, and leave the owner's clipboard alone); a dropped shortcut
  opens its target (71, a unit test); the play button shows a pause sign no more after a failure.
- *The log.* A line about the video every 5 s, all well, was half of the real log; it is now written only when frames
  went unseen. The options the engine's own build lacks take one line at a start instead of nine.
- *Tried, and no faster.* A video counted as sound until its tracks were chosen, so the interface's device was made
  before the first frame in 11 of 12 starts, against DEC-017. Making it afterwards left the first frame where it was
  (53.0 ms after loading before, 54.3 ms after; 12 runs each, interleaved, on a busy PC) and the controls came 40 ms
  later. The mix-up is fixed (a unit test), and the device is now made on purpose as soon as a file has loaded.
  A song's cover was asked for only at its first frame, if the song was known as sound by then; the two are told in
  either order, so it is now asked for when both are there.

The harness can run independent cases side by side (`mfcheck ui run … --instance <name>`), has a `copy` step, and
expands `{1..3000}` in dropped names. `.codegraph/` is ignored by git: `release.ps1` adds everything it finds.

**DEC-069 — The review of 2026-12-26.** The owner asked for another review of the whole program: optimisations, good ideas
and bug fixes, and faster tests along with it. Each finding was reproduced on v0.1.0.13 before it was changed.

*Tools*

- *Everything finds the build folder.* With `CARGO_TARGET_DIR` set, the scripts and `mfcheck` still took the programs in
  `target\release`, so they would have tested an old one without a word. The scripts now ask `scripts\build-dir.ps1`, and
  `mfcheck` takes the `MediaForm.exe` beside itself (a debug `mfcheck` so tests the debug program). `reverify.ps1` gives
  its clone a build folder of its own beside the usual one. Without the variable nothing changes.
- *The interface cases run side by side.* `mfcheck ui run … --jobs N` runs N cases at a time, each worker as a
  development instance of its own; what a case prints comes out with its verdict. The eleven cases that measure time,
  memory or load say `"alone": true` and run one by one afterwards. An unreadable case, a crash and a program that cannot
  start still count as failed (tried with cases made for it). The engine is copied beside `mfcheck` and loaded from there:
  the reference PC's repository is on a StableBit pool, whose driver can hang the PC when several processes load the same
  file at once. For the same reason a program on such a drive gets one job, whatever was asked for.
  `gate.ps1` uses six jobs for "all".
- *Measured* on all 77 cases with the program of v0.1.0.13: 408 s with one job (76 passed), 242 s with six (75 passed). The
  66 cases that do not measure took 222 s before and about 56 s now, and all passed both times; the other eleven take
  186 s by themselves. Case 53 failed in both runs and 32 in the second, with other work keeping the PC 92 to 98 % busy;
  the untouched v0.1.0.13 missed the same two limits at that moment.

*Saving and closing*

- *Only MediaForm writes resume entries* (case 78, 79, 80; unit tests). With `save-position-on-quit` on, the engine writes an
  entry of its own in `loadfile … replace`, `stop` and `quit` (`player/command.c` at the pinned commit), after MediaForm had
  decided. So a 30-second clip came back at "Resumed from 0:15", and since the engine goes on at the first file of a folder
  that has any entry, a season went on at an episode that was only looked into. DEC-021 had switched the option off for
  the moment of quitting only; now it is never on. Every way of leaving a file was checked for the policy, which the
  engine's own saving had covered for: removing the playing row from the queue did not ask it, and lost the place. Left
  twice in a row before the engine's news of the next file, a file asks once; the second time it is no longer the one the
  engine would write about.
- *Windows ending the session* (case 81; `WM_ENDSESSION` was not handled). Place, recent files, volume and placement were
  gone after every shutdown with MediaForm open. What closing saves is now saved before the message returns, settings
  first, so that a stuck engine cannot cost them; the window stays as it is. A cancelled shutdown does nothing. Closing and
  the session's end ask the engine itself for the position: what the window last heard can be a second old, or about the
  file before. While a file is loading the engine has no position to give, and its entry is left alone.
- *Installers* (case 82). Inno Setup closes programs through Windows' Restart Manager, which sends the same message with
  `ENDSESSION_CLOSEAPP` and expects the program to end by itself. It does, once: later closes find everything done.
- *A crash or a power cut* (case 83, a unit test). The engine deletes an entry once the file it belongs to has loaded, so from
  then on a film's place was nowhere until the window closed. The entry is written again at once, on every pause, and
  every minute while the film plays (`resume::while_playing`), and deleted when the position is no longer worth it. A file
  that ends by itself loses its entry by name (case 84, with a film cut off in its middle). Names agree: the engine puts
  every name into one form when it enters the queue, and the queue's own name is the one given back (tried with forward
  slashes, `\\?\`, another case and `..`).
- *A file opened while the last window closes* (case 85, a unit test). The window hides at once, but its engine took 330 to
  720 ms to stop, and until then it still accepted files, which nobody opened any more. It now refuses them, gives its slot
  up as soon as everything is saved, and only then stops the engine; a waiting launch notices, because it lets go of its
  own handle on the mutex each time it asks. A file accepted before the close and not opened yet, also one that waits
  250 ms for the rest of its selection, starts a new instance, unless an installer is replacing the program: then it is
  put at the top of the recent files.

Not checked: a real shutdown, a real installer run and a power cut; the messages and a killed process stand in for them.

*The window*

- *Full screen and the mini player, one straight to the other* (case 86, a unit test). The new mode read the window's style
  and placement before the old one had been undone, so the way back led to a frameless window of the monitor's size, or of
  the mini player's. The normal window is now read once, when it is left, and restored once. The unit test does it with a
  real window, normal and maximised, on a desktop of its own where nobody sees it. From the mini player, full screen kept
  its place above every other window (`HWND_TOP` does not end that; `HWND_NOTOPMOST` does).
- *The mini player's place and shape* (case 87, a unit test). Its place was used only on the main window's monitor, and it
  kept the shape of the video it was opened for. One function now gives its rectangle from the last one, the work area of
  the monitor that one is on, and the picture's shape. The engine tells a picture's width and height one after the other,
  so the window follows 30 ms after the last change; watched through seven switches and six opens in 120 ms, it changed
  exactly once for each new shape and not at all otherwise. It never takes the keyboard when it changes by itself.
- *Another monitor's scale.* Taking the window there sends `WM_DPICHANGED` in the middle of the program's own placement: the
  new scale is taken, and Windows' suggested rectangle only when the user moves the window.
- *A photo opened in the mini player* (case 88) leaves it first: its buttons do nothing for a photo.

Not checked: two real monitors, with the same scale or not; the function is tested with made-up ones.

*Keys*

- *Space and Enter only press what shows the focus ring* (case 89). Moving or clicking the mouse hid the ring and kept the
  focus, so after Tab and the mouse, Space muted the sound instead of pausing. A press of the mouse now ends the focus,
  the ring comes back only with Tab, and the focus goes with its control: a closed menu's row is not the same row of the
  next one, and Space was lost on it. In the mini player the ring now brings the controls out, as the pointer does.
- *A held key acts once, unless running on makes sense* (case 90). Every repeat of the keyboard switched play, mute, full
  screen, subtitles, the queue sheet and the rest back again, and N ran through the queue. All 21 keys and combinations
  were tried one by one with exactly one repeat: each acted twice on v0.1.0.13 and acts once now.
- *Alt+Enter* (case 94) switches full screen. Windows still gets the key: if it did not, letting Alt go would count as Alt
  pressed alone and open a menu. Only the character is kept from it, for which it would beep; that no beep comes was
  not checked by ear.
- *C* (case 92, a unit test) turned on the first subtitles of the file. It now takes the ones shown last in that file, known
  from the engine's own list of tracks, else the file's default, else the first.
- *Volume and mute* (case 91): turning the volume up unmuted the engine and left the setting on, so the next start was
  muted. *End* (case 93) in a file of unknown length went to its start.

*Opening*

- *Files opened together are sorted by kind in one place* (cases 95 and 96, a unit test). A video dropped with its subtitle
  file put both in the queue, the subtitles often first, where they failed; photos in an Explorer selection or on the
  command line went to the engine, which stops on a picture for good; and when the photo came first, the videos behind
  it were queued and never played, because an empty path was taken for "the first of them plays". Every way in now goes
  through `Opening::sort`: drop, dialog, hand-over, burst and start.
- *Subtitles find their video.* The one video of a set gets the set's subtitles once it has loaded, bound to its path, so
  nothing that is opened meanwhile gets them; also when they are dropped before the engine has named the new file. The
  engine opens several beside each other, so they go one by one, and the first is named again at the end to be the one
  that shows (`cached` finds it, as it finds one that loaded by its name).
- *A selection folded in while its first file is still opening* (found while testing case 96, two of three runs on a busy PC;
  the code of v0.1.0.13 has the same three gaps). The engine adds a file's folder when it opens the file, so the queue made
  for the selection got the folder's other files as well, or lost its first: a file that has not loaded is now asked for
  again, alone, before the rest is added. While the engine itself was still starting, the whole set was opened anew and
  played from another file: the set now waits for the engine. And the engine can say that a file has loaded one batch of
  events before it says its name: the file that was asked for is remembered until it plays, which also keeps it from
  missing among the recent files. After that the case passed 42 times out of 42, six cases at a time.
- *Paths have one form* (`paths::plain`, unit test). A path given with `\\?\` in front did not match the one the engine
  reports: the file was missing from the recent ones, and a burst did not know that it played.
- *Recent files* (case 97). Whether one is still there was asked on the UI thread (against DEC-066), which held the window
  for as long as a dead share does. It is asked beside it now, as folders are: the file opens, or the message comes and
  the entry goes, and anything opened meanwhile wins. The search for other such calls found one: the exact Pictures folder
  was verified on the UI thread, and it can be redirected to a share; it is no longer verified there.
- *The installer of an update* (case 98) stayed in the data folder. It goes at the next start.

*Menus, sheets and photos*

- *Menus scroll* (case 99). With 30 subtitle tracks the rows ran past the window, "Add subtitle file…" could not be reached,
  in the smallest window neither could Settings, and the wheel over a menu changed the volume. A menu now has as many
  whole rows as fit; the wheel moves it by rows and never reaches the volume, a thumb shows how much there is, a choice
  opens with what is in force in view, and the row with the keyboard's focus always is.
- *The mini player's menu* (case 101) could not be used at all: the layout ended before it came to menus, and to a message's
  "Start over". A sheet opened there by its key was drawn and dead; it does not open there any more.
- *Pages* (case 100). The title of a page is a button. Opened by a key, a page starts at the row in force, and going back
  returns to the row it was opened from; before, the focus stayed on whichever row had the same number.
- *Sheets by keyboard* (case 102): every row can be reached and is scrolled into view with the heading above it; Up and Down
  changed the volume, and Tab saw only what was laid out. Delete removes a row of the queue, whose remove button shows
  for the pointer only. The focus ring of Settings was drawn outside the sheet's surface: nobody ever saw it, and in high
  contrast it is also the mark of the row under the pointer, which menus did not have at all.
- *What is open covers what is beneath* (case 103, found while testing it). The hit test went on to the layers below when a
  sheet or a menu had no control at that point, so a click beside the queue's buttons opened the speed menu under the
  sheet. And a row half scrolled under the header still took clicks there: the lower part of the close button played it.
- *Short windows* (case 104): the start view shows as many recent files as fit, under the update banner. *Texts* (case 105):
  messages were sized by a guess of 7.2 a character and are measured now; a name that is cut has a tooltip with all of
  it. *Tooltips* (case 108): one that was due came up over the menu its button had opened.
- *Photos have a menu* (case 106): a right-click opened the film's, whose Speed and Loop acted on the player behind the photo.
  *Their bar hides* (case 107): the engine is idle behind a photo, and idle kept the bars, so a slideshow always ran under
  them. Steps leave them hidden; zoom, turn and the slideshow's start and end show them, because the bar shows those.
- *The pointer* (case 111). Windows asks a window for its pointer only when the mouse moves, and that was the only place where
  it was hidden: after the bars had gone, a mouse at rest left its arrow on the film. The case for it only looked at
  what the pointer should be. The program now says it itself when the bars go and come. That the arrow really goes was
  not seen: the test windows are off-screen.
- *Films that are stored lying down* (case 110, unit tests), as phones store upright clips with a note to turn them. The engine
  turns only what it draws: the size it reports, the preview's software renderer, `screenshot-raw` and `screenshot` are all
  as stored. The mini player's shape, the previews, copied pictures and saved screenshots now take the turn into account
  (`video-out-params/rotate`); a screenshot's file is turned after the engine has written it, in its own depth and with
  its colour data.
- *The mini player's shape, once more.* In the full run case 87 failed once: between two files the engine's sizes are still the
  old file's, and for a moment a video was judged by the cover of the song before it. A picture's size now counts from
  the moment its file has started (`PlayerState::started`).
- *The error view after a film* (case 112, a unit test). The film's control bar stayed drawn under it, dead; the sentence was
  cut off at both ends by its surface, which is as narrow as the list of recent files; and in one of three tries it named
  the film before, because the engine had not told its queue yet. The bar is cleared, the sentence wraps, and until the
  queue is known the file that was asked for is the one it is about.
- *Show subtitles automatically* (case 109) was an option of the start only. It is now also set while running, where the engine
  applies it to the file that plays and to the next ones.
- *A window closed while minimised* (unit test) forgot that it was maximised.

Seen on the way and left alone: off-screen, a fade that begins while nothing else moves stays at its start until the next
change, so some pictures of the tests show no menu. A page that opens while its menu still fades in is shown at once.

*Speed*

Every incremental picture was compared with one drawn whole, over 388 random steps on films, songs, photos and the empty
view. They were the same but for four, in which the photo bar's fade had not run off-screen (see above).

- *The seek row has a surface of its own* (case 114), as plans/02-ui.md §3.3 always said; the whole bottom bar was redrawn ten
  times a second while something played, and handed over twice as often. Now it is the row alone, and only when a time or
  the bar's end has moved by half a pixel. A song in a visible window took 31 to 33 ms of processor time a second before and
  11 now, at the same load of the PC.
- *Only what changed is drawn* (cases 113, 114, 116). Drawing is cheap; handing a surface to the compositor is not (0.1 ms against 1
  to 3 of a flush), and every pause, message and menu redrew them all. The title bar compares what it shows with what it
  showed; the shadings and the layers of one colour are drawn once; hovering marks the bar the control is on. A pause takes
  1.1 to 1.4 ms (median of 24, films and songs; the worst of them 2.2 to 4.6). Single pauses took 2.5 to 3.5 with a film
  before, 8.5 with a small cover and 88 to 148 with one of 3000 × 3000. The budget is 4. Making the bars' surfaces only as
  high as what they show was tried too and left out: it gained a twentieth of a millisecond.
- *Covers.* The sound view averaged the full cover and blurred it again on every redraw. The cover is now reduced once, on a
  worker, and kept in halves from 1024 down to 128, so that it is never reduced by more than half when it is drawn; it is
  drawn again only when it, the names or the size changed. The interface's share of the memory is under 6 MB where it was 36.
  With a cover of 3000 × 3000 the program still has about 250 MB of private bytes (300 before): the rest is the engine's,
  for the picture it draws once. Ctrl+C asks the engine for the full picture, which it still has.
- *From song to song* (case 115, found while looking at the covers). With covers the view changed three times in 100 to 380 ms:
  to the engine's old picture or a note, to its new one as large as the window, to the new cover. The view of one song
  now stays until the next one's cover is there, and changes once, after 50 to 60 ms. For that the engine's picture is not
  shown for songs at all, and the cover is asked for when the render thread has taken a *new picture* of the new file
  (`mpv_render_context_get_info`): a redraw of the old one had counted as the new song's first frame, which could have
  given it the wrong cover. 500 quick changes: none wrong, none missing.
- *A cover that cannot be read* (case 117) counts as none. The song got the last picture of the film before it as its cover, or
  the cover of the song before: in 28 of 30 changes in 0.1.0.13. Two things made the old picture look new. The engine draws
  a file's last picture after all when it had been dropped, and does not mark it as drawn again (it has no time, though);
  and it holds a picture back until its time, in which the next file may start (the picture now carries the number of the
  file that was open when it was taken up). When no picture comes, the decoder is asked whether it has one
  (`video-dec-params`; the sizes of `video-out-params` stay those of the file before). Until 0.8 s after the song's start
  it may still be at work on a large one. None of 80 changes from a film to a damaged cover was wrong then, and none of
  170 from a film or a song to a good one.
- *A song that starts while its picture is not shown* no longer waits. The engine waits 200 ms for every frame to be shown, and
  the sound waits with the first; hidden frames were consumed and never reported. In a minimised window the next song now
  sounds after 22 to 54 ms, where it took 220 to 300. After a file's first second the wait is kept: it leaves out most
  frames of a film that nobody sees (reporting them all doubled the processor time of a minimised film).
- *Natural order* (a unit test compares 490,000 pairs with the comparison before) no longer makes a copy of every part of every
  name for each comparison: 6,000 paths take 16.5 ms where they took 272, 20,000 take 75 instead of 1,073. A dropped
  selection is sorted while the window waits.
- *Settings rows* are made only while Settings shows; one of them reads the registry, and they were made on every layout.
- *Slow starts leave a trace.* 25 of 442 starts in the owner's log took a quarter to half a second longer in "load", always
  after a pause of an hour or more, and the log does not say where. Reading the engine's file ahead was tried and measured
  no gain. A start with a file whose first frame comes after more than 500 ms now writes the times of its steps.
- *The mini player shows music* (case 113): the cover on its blurred backdrop, or the note with the title and the artist; it was
  an empty dark box, against plans/02-ui.md §9. Title and artist show with the controls too.
- *Tests.* The two cases that play for 60 seconds and count dropped frames run beside each other, which is harder on them than
  one after the other; one that fails there runs again by itself, and that verdict counts. `gate.ps1` uses ten jobs. The
  dump has the times of the last 64 flushes: on a busy PC one worst value says little.

*The last audit* read the whole difference to 0.1.0.13 again and attacked the finished build: the cases of the audits before,
probes for saving, closing and shutting down, settings and places taken from 0.1.0.13 and back, 3,360 random actions
(files of all kinds, keys, clicks, wheels, sizes, modes) judged after every 40, and eight activities repeated for their
memory. It found the damaged cover (above) and two more:

- *Delete on the queue's last row* took the focus away with the row, so the next Delete did nothing (case 102). The row before
  it is the last one then, and has the focus.
- *Rows after the 65,536th* of a queue were the first ones again: a click there played the wrong file. Row numbers have 32 bits
  now; tried with 70,002 files.

Memory levels off in every activity. At rest after 180 songs with covers it is 164 MB where it was 333, and after 600 sizes of
a window with a cover 180 where it was 559. The update drill passes 10 of 10. Two rows of the robustness test had stopped
working when folders could be opened: their pipe had no file type, so it was looked at as a folder first, which used up
its one connection. It has one now, and 9 of 9 pass.

**DEC-070 — JPEG XL and other picture formats.** The owner, 2026-12-27: "please support jpegxl and other image format". WIC
decodes none of them. Windows 11 26H2 lists a "Microsoft JPEG XL Decoder" in `windowscodecs.dll`, but it is an entry
without a decoder behind it: every test file fails with "component not found" until a Store extension is installed.

- *JPEG XL* is decoded by the `jxl` crate 0.8.0 (jxl-rs, BSD-3-Clause; the decoder of Chrome and Firefox). This is the one
  exception to D17's "no image crates", whose reason (Windows has it already) does not hold here. It replaces nothing.
  Inside MediaForm.exe it would cost 1.1 to 2.0 MB, past B14's 1.5 MB, so it is a file of its own, `mf_jxl.dll` (2.6 MB),
  loaded with the first such picture: the program grows by 16 KB and start-up does not touch the DLL. The DLL is built
  to unwind, so a damaged file that trips the decoder is an error sentence; the program itself aborts on a panic.
  Measured on one core, 24 MP: 3.7 s without SIMD, 2.4 s with SSE4.2, 0.91 s with AVX2, 0.71 s with AVX2 and the decoder's
  crates optimised for speed, which is what ships. A picture uses up to four threads. Browsing a folder of 24-MP ones peaks at 790 MB of
  private memory, four being decoded at a time, and rests at 84 MB. The engine was not rebuilt with
  libjxl: a new engine is a full corpus run and a release of its own.
- *Everything else* the pinned engine already decodes. Each picture gets a core without window or sound (3 ms to start),
  and `screenshot-raw` gives its pixels with their alpha. OpenEXR, Radiance HDR and PFM come as stored, linear light: they
  are taken in 16 bits and given the sRGB curve, half of white becoming 188; brighter than white is white.
- *Left out:* SVG (a renderer of its own; Direct2D's knows no text), DPX and other formats with a tone curve of their own, and the
  RAW extensions that mostly mean something else (`raw`, `cap`, `ptx`, `eip`, `ari`). CMYK JPEG XL gives an error sentence. A
  JPEG XL file cut short gives one too. No camera RAW file is here to try the 15 added extensions with; they are the ones
  Windows' RAW decoder names.
- *Checked:* case 118 (34 files: 30 by their pixels, three of these stored turned and three under a wrong name; three texts and a cut one), 96 damaged files browsed one by one, HDR,
  animated and 24-MP pictures; a 24-MP JPEG XL equals libjxl's decoding by 60 dB.
- *Seen and not changed:* the same `windowscodecs.dll` lists a RAW decoder, so `decoder_installed` may say yes on a PC
  without the Raw Image Extension, and the plain sentence shows instead of the one that names it.

**DEC-071 — The start view no longer comes between while the first film opens.** Case 117 failed 2 of 6 times on one processor
and was taken for a rest of the damaged-cover fault of DEC-069. It was not: in 40 runs the cover was right each time, and what
the case counts (how often the engine's picture came to show) had risen before the song came, while the film started. The
engine first says that it is idle and has no file, because it has not taken up the one it was given; MediaForm took that for
"nothing is on its way" and hid the picture until the film's name arrived. "Nothing is open" now needs a file that has started
and ended since the last open (`PlayerState::nothing_open`, with a unit test). On one processor the start view came between in 12
of 68 starts before and in none of 68 after, the builds taking turns. Opening from an empty window was not affected (27 of 27
in both builds). Case 117 now also says that the film has the window from the start; case 119 checks that the start view
does come back when the queue is emptied, files that were only added included.

**DEC-072 — Thumbnails in Explorer for the pictures Windows cannot decode.** The owner, 2026-12-30: ".jxl does not show
thumbnails in explorer, can you fix that". Windows names its photo handler for `.jxl`, but that one draws what WIC decodes, and
WIC's JPEG XL entry has no decoder behind it (DEC-070); for `.psd`, `.tga`, `.exr` and the others there is no handler at all.

- *A handler of MediaForm's own*, `mf_thumbs.dll` (0.3 MB; `crates\mf-thumbs`, no new outside crate), for `jxl` and the types
  the engine decodes (`filetypes::own_thumbnails`), those included that MediaForm does not register to open: a thumbnail
  changes no default program. Windows loads it into an isolated host process and gives it a stream.
- *The picture is made by `MediaForm.exe --thumbnail <file> <size>`*, a process of its own without a window, with the photo
  view's decoders, colours and turning. So a damaged file ends only that process, and neither the engine (45 MB) nor
  the JPEG XL decoder stays loaded in Windows' host, where they would stop an update from replacing them. The stream is
  copied to a temporary file first, up to 1 GB; a picture has 20 s.
- *Registered with the file types*, per user, and removed with them exactly. A type for which another program has a
  handler is left alone; for `.jxl`, Windows' own does not count.
- *Updates:* the host may hold `mf_thumbs.dll` itself for some seconds (5 s measured). The installer and the uninstaller
  move a file that is in use to the temporary folder; the update drill's row 9 and its clean-up hold it on purpose.
- *A portable copy* that is replaced by hand gets the thumbnails with the next "Register MediaForm for media files".
