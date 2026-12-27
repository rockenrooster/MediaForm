# 04 — Scoreboard, corpus, budgets and gates

Part of [`PLAN.md`](../PLAN.md). Work packages: M0.4–M0.7, M1.5–M1.6, M2.7, M5.6, M8. Every milestone's exit refers to §6 here.

## 1. What is measured, and against what

| Axis | Question | Measured by | Compared with |
|---|---|---|---|
| Formats | Does every kind of file play, look right and sound right? | The corpus and its oracles (§3) | Windows' own codecs on this PC (the proxy for the Windows 11 Media Player) |
| Start-up | How long from launch to the first picture? | The first-frame probe and the app's own timing line (§4, §5) | Windows 11 Media Player, VLC, and `mpv.exe` (the floor) |
| Memory and CPU | What does playing, pausing and idling cost? | `measure-app.ps1` (§4.3) | the same three |
| Smoothness | Are frames dropped? Is the interface on time? | Engine counters; the dev profile | budgets (§7) |
| Disk | How big is it? | File sizes | the same players |
| Stability | Does anything leak, hang or crash? | Soak, fuzz, `error.log` | zero |
| Interface | Does every control do what the plan says, and look as specified? | `mfcheck ui`, the screenshot checklist | `plans/02-ui.md` |

Two comparisons are always reported: against the **floor** (how much MediaForm adds to the engine) and against the **opponents** (the product claim). Sound, lip-sync, motion and looks are the owner's to judge (PLAN §0 rule 3).

## 2. Scoreboard

- `scripts\gate.ps1 <Mn>` runs the milestone's gates and writes `scoreboard\<yyyy-MM-dd>-<Mn>-<short commit>\`: `summary.md` (one table: gate, threshold, measured, pass or fail), `results.json`, and the raw output of every tool.
- `scoreboard\SUMMARY.md` has one line per gate run, newest first. `scoreboard\baselines.json` holds the opponents' and the floor's numbers with player versions, the date, and the clip hashes.
- Anything containing a path outside the repository (the owner's media, user-profile paths) goes to `scoreboard\local\`, which is git-ignored; the committed summary carries counts only.
- A gate entry records: the commit, the engine lock's name and hash, Windows build, GPU driver version, display mode, and whether the run was the first or the independent re-run.
- **Re-verification:** before a milestone is declared done, run its gate script once more in a fresh session from a clean checkout (`git clone` of the local repository into a temporary folder, `fetch-engine.ps1` pointed at the existing cache) and commit that entry too.

## 3. The corpus

### 3.1 Generation and the lock

- `tools\corpus\rows.json` describes every row: id, class, the ffmpeg arguments that create it, and its expectations. `tools\corpus\make-corpus.ps1` creates the files under `tools\corpus\out\` (git-ignored) with the ffmpeg on PATH, and writes `tools\corpus\corpus.lock.json`: per row the file's SHA-256, size and probed facts, plus ffmpeg's version line.
- **The lock is the denominator.** Rows may be added (the denominator grows). A row is never removed or reclassified except by the owner, recorded in `docs/decisions.md`.
- A row whose encoder is missing from the local ffmpeg is recorded in the lock as `ungenerated` on the day the lock is first written and listed in `tools\corpus\unverified-extensions.md`; it is reported in every summary as "not covered", separately from pass and fail.
- Files are tiny and synthetic: 3 seconds, 320×240 unless the row is about size, generated from the fixed sources of §3.2. Nothing from the owner's library is ever copied into the repository.

### 3.2 Sources

- **Picture:** top half solid colour A `(32, 96, 192)`, bottom half solid colour B `(192, 96, 32)`. Rows about rotation or flipping state where A must end up.
- **Sound:** a 440 Hz sine on the left and 660 Hz on the right at −12 dBFS (mono rows: 440 Hz). A second audio track, where a row has one, carries 880 Hz.
- **Subtitles:** one cue, "MEDIAFORM", from 1.0 s to 2.5 s.

### 3.3 Oracles

Run by `mfcheck corpus`. Every row is played through the same engine options the app uses, with the differences listed here.

| Oracle | How | Pass |
|---|---|---|
| Loads | `FILE_LOADED` within 5 s | yes |
| Facts | duration, track counts and kinds, languages and titles, chapter count, tags | duration within 0.2 s; the rest exact (tags compared as UTF-8) |
| Picture | Offscreen D3D11 render (`plans/01-engine.md` §5.5); read the centres of the two halves at 25% and 75% of the duration | each within ±16 per channel of the expected colour (HDR rows: correct half is bluer, neither is black) |
| Frames | Count rendered frames during real-time playback | at least 90% of duration × frame rate |
| Sound | `ao=pcm` writing a WAV; a Goertzel filter per channel | duration within 5%; the expected frequency dominates each channel; level above −30 dBFS |
| Seek | Seek to 50%, exact and keyframe | `PLAYBACK_RESTART` within 2 s; position within 0.1 s (exact) or 1.0 s (keyframe); the picture oracle still passes |
| End | Play to the end | `END_FILE` with reason EOF; no error-level engine message |
| Track switch | Select the second audio track | the sound oracle now finds 880 Hz |
| Subtitles | Render 1.5 s with the subtitle track on and off | the lower third differs by more than a threshold; an external file next to the video appears as an external track |
| Cover | Audio rows with embedded art | `current-tracks/video/albumart` is true |
| Fails cleanly | Rows of class `fail` | an error is reported within 5 s; no crash, no hang, no partial state left |

Video rows run twice: `hwdec=no`, and `hwdec=auto`. A row's `hw` expectation (which decoder name must appear in `hwdec-current`) is filled in from the first run on the reference machine in M0.4 and then locked.

One smoke test outside the corpus plays a clip through the real audio device (`current-ao` is `wasapi`, no error); that the sound reaches the speakers correctly is for demo 1.

### 3.4 Rows (about 130; `rows.json` is the authority)

| Family | Rows |
|---|---|
| H.264 | 8-bit 4:2:0 in mp4, mkv, mov, ts, flv, avi; 10-bit; 4:4:4; interlaced; odd size (322×242); anamorphic (720×480, 4:3); rotated 90° (mp4 display matrix); variable frame rate |
| HEVC | 8-bit and 10-bit in mp4, mkv, ts; HDR10 metadata (PQ, BT.2020) |
| AV1, VP9, VP8 | AV1 8- and 10-bit in mp4, mkv, webm; VP9 8- and 10-bit in webm, mkv; VP8 in webm |
| Older and professional video | MPEG-1, MPEG-2 (mpg, ts, vob; interlaced), MPEG-4 Part 2 (avi, mp4), MS-MPEG4v3, WMV2 with WMA (asf, wmv), Theora (ogv), H.263 (3gp), FLV1, MJPEG (avi, mov), ProRes, DNxHD (mov, mxf), FFV1, HuffYUV, DV, Cinepak, raw video, animated GIF |
| Audio only | MP3 (constant, variable), AAC (m4a, raw adts), FLAC (16-bit 44.1 kHz, 24-bit 96 kHz, 24-bit 192 kHz), ALAC, Opus (ogg, webm), Vorbis, WAV (u8, s16, s24, s32, float, a-law, µ-law, MS ADPCM), AIFF, WMA, AC-3, E-AC-3, DTS, TrueHD, MLP, MP2, WavPack, TTA, AMR, Matroska audio; mono, 5.1 and 7.1 layouts |
| Tracks and text | two audio tracks; SRT and ASS tracks in mkv; `mov_text` in mp4; a bitmap subtitle track; an external `.srt` and `.ass` beside the video; chapters in mkv and mp4; tags with accented, CJK and emoji text; MP3, FLAC and M4A with embedded cover art |
| Paths | spaces; `# % & '` in the name; CJK and emoji names; a 300-character path; a `\\?\` path |
| Partial | an mkv cut at 60% (must play to the cut and end, class `play`) |
| Fail cleanly | zero-byte `.mp4`; a text file named `.mkv`; an mp4 cut before its index; a path that does not exist; a file held open exclusively by the test |

### 3.5 Other test media (`tools\corpus\out\perf\`, generated, git-ignored)

| Clip | Use |
|---|---|
| `startup-magenta-1080p30-h264.mp4` (10 s, solid `#FF00FF`, silent AAC) | The first-frame probe |
| `perf-1080p30-h264.mp4`, `perf-1080p60-h264.mp4`, `perf-2160p60-hevc10.mkv`, `perf-2160p30-av1.mkv` (3 minutes of moving test pattern each) | CPU, memory, dropped frames |
| `perf-audio.flac` (3 minutes) | Audio-only cost |
| `sync-flash-beep.mp4` (a white flash and a beep once a second, with a counter) | Demo 1: the owner judges lip-sync |
| `white.mp4`, `black.mp4`, `grey.mp4` | The contrast and focus-ring checks of `plans/02-ui.md` §11 |

### 3.6 The owner's library (M8.2)

`mfcheck scan <folder> --seconds 2` tries every media file under a folder the owner names: loads, picture or sound present, no error. The list of failures with paths goes to `scoreboard\local\`; the committed summary has totals by extension only.

## 4. Baselines and the head-to-head

### 4.1 Players

| Player | How it is started for a measurement |
|---|---|
| MediaForm | A development instance (`MEDIAFORM_DEV=bench`), release build |
| `mpv.exe` (the floor) | The stand-alone build from the same upstream release as the engine lock, kept in `tools\floor\` (git-ignored, hash recorded): `mpv.exe --no-config --hwdec=auto <file>` |
| Windows 11 Media Player | Installed in M0.5 (PLAN §7 O1). Started with `IApplicationActivationManager::ActivateForFile` and its app id (find it with `Get-StartApps`); `mfcheck activate` does this and returns the process id. Open it once by hand first so first-run screens are out of the way; if one blocks playback, ask the owner to dismiss it. |
| VLC | `vlc.exe --ignore-config --no-qt-privacy-ask --no-one-instance <file>` (reads and writes none of the owner's VLC settings) |

**Never change an installed player's settings, defaults or library, and never leave one running.** Record each player's exact version with the results.

### 4.2 Start-up: the first-frame probe

`mfcheck firstframe` works for any player because it watches the screen, not the program:

1. Check that the primary monitor currently shows almost no magenta (under 0.1% of sampled pixels); otherwise refuse to run.
2. Start the player with the magenta clip and start the clock at process creation (or at the activation call).
3. Capture the primary monitor repeatedly (GDI `BitBlt` into a memory bitmap; note the capture's own duration in the result) and sample a grid.
4. Stop when at least 2% of sampled pixels are within ±24 per channel of `#FF00FF`. Report milliseconds. Time out at 15 s as a failure.
5. Close the player; wait 2 s.

Method: each player is run once unmeasured (warm), then ten measured runs **alternating** between players; report the median and the interquartile range. MediaForm's own `dev-timing.log` line (§5.2) is reported beside the probe's figure; the two should agree within the capture interval, and a disagreement is a finding.

A second figure for MediaForm and the floor only: the same with an **empty shader cache** (delete the cache folder first), reported as "first run".

Audio start-up across players is not measured in version 1 (the probe cannot hear); MediaForm's own `first_audio_ms` is reported.

### 4.3 Playing, paused, idle

With `tools\measure\measure-app.ps1` in attach mode, window sized to 1280×720 with `SetWindowPos` for every player: 8 s warm-up, 30 s measured, three alternating runs, medians.

| State | Clip |
|---|---|
| Playing, bars hidden | each `perf-*` video clip |
| Paused for 5 s, bars hidden | `perf-1080p30-h264.mp4` |
| Idle, nothing loaded | — |
| Playing audio, window minimised | `perf-audio.flac` |

Metrics: CPU ms per second (cycle counter), private working set, private bytes, handles, threads, GDI and USER objects. For the packaged player, sum over all processes of its package. For MediaForm and the floor also the engine's `frame-drop-count`, `decoder-frame-drop-count`, `mistimed-frame-count` and `hwdec-current`. GPU engine utilisation per process is recorded as information, not gated.

### 4.4 Disk

MediaForm: `MediaForm.exe`, `dist\win-x64\`, the installer. Windows 11 Media Player: its package folder plus the codec extension packages it needs for the corpus. VLC: its install folder. Reported as measured, including when MediaForm is the larger.

### 4.5 The Windows-codec proxy

`mfcheck mfdecode` opens every corpus row with a Media Foundation source reader and tries to decode some video and audio samples. The count, and the list by family, stand in for "what the Windows 11 Media Player can play here". In M8 spot-check ten rows in the real app (five the proxy passed, five it failed) and record whether the app agrees.

## 5. Tools

### 5.1 `mfcheck.exe`

| Command | Purpose |
|---|---|
| `doctor [--imports <exe>]` | Engine and graphics facts, the FFI layout check, the start-up timing breakdown (`plans/01-engine.md` §3, §8) |
| `play <file>` | One file through every applicable oracle, as JSON |
| `corpus [--hw] [--filter …]` | The whole lock; totals over the full denominator |
| `mfdecode` | §4.5 |
| `fuzz --seconds N --seed S` | Random command sequences against the real engine with the offscreen renderer: load, seek, pause, next, tracks, speed, stop, resize the target, tear down and recreate. Invariants: no crash; progress within 5 s of every command; after the final stop, handles within ±16 and private bytes within +30 MB of the starting values; `error.log` empty |
| `scan <folder>` | §3.6 |
| `firstframe`, `activate` | §4.1, §4.2 |
| `ui run <cases>` | §5.3 |
| `shot <window>` | A screenshot by the method chosen in M0.3 |
| `smtc-probe` | `plans/03-platform-release.md` §2 |
| `record <file>` | Records an engine event trace for the reducer tests |

### 5.2 Development-instance instrumentation

- `dev-timing.log`, one line per start: `window_ms`, `first_frame_ms` (or `first_audio_ms`), `cpu_ms`, `private_kb`, `working_set_kb`, and the breakdown `engine_load_ms`, `engine_init_ms`, `device_ms`, `render_ctx_ms`, `loadfile_ms`. All from process creation time (`GetProcessTimes`), as in the owner's `verification.md`.
- `MEDIAFORM_DEV_PROFILE=1`: every 10 s, where the UI thread's time went, by label (`dev::time("draw_transport", || …)`), and the count and worst duration of `flush()`.
- `MEDIAFORM_DEV_DPI`: lay out at another scale.
- `--dump` and `--gallery`: `plans/02-ui.md` §5.4.

### 5.3 `mfcheck ui`

Cases are JSON files in `tests\ui\`: `launch` (with a clip), `wait` (a value in the dump equals something, with a timeout), `click <control>`, `drag <control> <from> <to>`, `key`, `wheel`, `drop <files>` (a constructed `WM_DROPFILES`), `second-launch <args>`, `expect`, `shot`, `close`. Controls are found by name through the dump.

`--jobs N` runs N cases at a time, each worker as a development instance of its own (`uitest`, `uitest2`, …), and prints the same lines and total. A case that measures time, memory or load says `"alone": true` and runs by itself once the others are done; with the name of a group instead (`"alone": "frames"`) it runs beside the cases of that group, which is harder on it, and again by itself if it fails there. `mfcheck` tests the `MediaForm.exe` beside itself, wherever Cargo builds (`CARGO_TARGET_DIR`), with the engine copied beside it; on a drive that cannot serve several loads of a program at once (a StableBit pool, as on the reference machine) it keeps to one job.

Input is **posted to the window** by default, so a run does not take over the mouse. A small set of cases marked `real-input` uses `SendInput` for what posting cannot reach (dragging the window, the caption buttons, snap). Those need the window in the foreground; `gate.ps1` runs them last and says so.

Minimum case list for G2.3 (grows in M3–M5): play and pause by button, key and click; seek by click, drag and keys; volume by slider, wheel and keys; mute; previous and next; every key in the input map; bars hide after 1.75 s and return on movement; cursor hidden with them; fullscreen by key, button and double-click (window rectangle equals the monitor's); always on top; open by dialog-free paths (argument, drop, second launch); the error view on a `fail` row; narrow-window rules at four widths; three DPI scales.

### 5.4 Vendored measuring scripts

`tools\measure\measure-app.ps1` and `capture-window.ps1` are copies of the owner's scripts from the `csharp-to-rust` skill (`%USERPROFILE%\.claude-alt\skills\csharp-to-rust\scripts\`), with a header line naming their origin. Their button-clicking options do not apply (MediaForm's controls are drawn, not child windows); use `mfcheck ui` for interaction and these for start-up, steady state and soak.

## 6. Gates

A gate passes only with its numbers in a scoreboard entry (§2). "Budget" refers to §7.

### M0

| Gate | Command | Pass |
|---|---|---|
| G0.1 Skeleton | `scripts\check.ps1` on a clean clone | Format, lint and tests pass; the stub exe imports no C runtime DLL; the privacy scan is clean |
| G0.2 Engine | `scripts\fetch-engine.ps1`; `mfcheck doctor` | The lock is reproduced bit for bit; version ≥ 0.42 and client API ≥ 2.7; the layout check passes; a D3D11 render context is created and reports the renderer in use; the feature list and FFmpeg version are recorded |
| G0.3 Video path | The spike window and its script | 1080p60 H.264 and 2160p60 HEVC 10-bit play 60 s each with 0 frames dropped by the output and GPU decoding engaged; a translucent overlay is visibly composed over the video in a screenshot; 50 resizes and 20 fullscreen toggles leave the picture oracle passing; a screenshot method is chosen; D5 is confirmed or a fallback rung is recorded with its numbers |
| G0.4 Corpus | `make-corpus.ps1`; `mfcheck corpus` | The lock is written; at least 20 rows run through the picture, sound, seek and end oracles |
| G0.5 Baselines | The §4 runs | Start-up, playing, paused, idle and disk figures for the Windows 11 Media Player, VLC and the floor are in `baselines.json` with versions; the engine timing breakdown is recorded with cold and warm shader cache |
| G0.6 Proxy and targets | `mfcheck mfdecode`; PLAN §7 O2 | The proxy count is recorded; every *provisional* budget in §7 is replaced by a number the owner has confirmed |

### M1

| Gate | Command | Pass |
|---|---|---|
| G1.1 Corpus | `mfcheck corpus`; `mfcheck corpus --hw` | 100% of `play` rows pass every applicable oracle in software decoding; 100% of rows with an `hw` expectation pass with that decoder engaged; 100% of `fail` rows fail cleanly |
| G1.2 State and fuzz | `cargo test -p mf-core`; `mfcheck fuzz --seconds 300` with three seeds | All reducer traces pass; the fuzz invariants hold for all three seeds |
| G1.3 Queue and resume | The engine-backed tests of `plans/01-engine.md` §12 | Folder siblings queue in natural order; ends behave as specified; several files open as exactly that set; a 10-minute file resumes within 1 s of where it stopped; a 2-minute file does not resume |
| G1.4 No blocking calls | Debug-build corpus run | The assertion of `plans/01-engine.md` §6.4 never fires |

### M2

| Gate | Command | Pass |
|---|---|---|
| G2.1 Start-up | §4.2 for MediaForm, the floor and the opponents | Budgets B1–B4 |
| G2.2 Cost | §4.3 | Budgets B5–B9, B11 |
| G2.3 Interaction | `mfcheck ui run tests\ui` | Every case passes; the denominator is every case file |
| G2.4 Looks | Gallery and live captures at three scales | Every line of the checklist in `plans/02-ui.md` §11 is ticked, with the captures committed (they show only test clips) |
| G2.5 Soak | `measure-app.ps1 -Mode soak -Minutes 10` while a script opens files, seeks, toggles fullscreen and resizes | Budget B12; `error.log` empty |

Then owner demo 1.

### M3

| Gate | Pass |
|---|---|
| G3.1 Tracks and subtitles | The track-switch and subtitle oracles pass through the interface (UI cases select tracks by flyout row); an external subtitle dropped on the window is added and shown |
| G3.2 Queue | UI cases: click to play, remove, clear, loop modes, shuffle; the sheet's rows match the engine's playlist after each |
| G3.3 Settings | Every setting changes behaviour at once and survives a restart; a corrupt settings file falls back to defaults |
| G3.4 Looks | The checklist again for flyouts, sheets and the audio view |

### M4

| Gate | Pass |
|---|---|
| G4.1 Single instance | Twenty launches within one second leave one window whose queue holds exactly those twenty files; budget B4 for the hand-over; with the setting off, two windows |
| G4.2 Media keys | `mfcheck smtc-probe` finds the session with the right title, artist and status, and pauses and resumes playback through it |
| G4.3 File types | `--register` then `--unregister` returns the touched registry keys to their exact prior state; while registered, Windows lists MediaForm among the handlers for `.mkv` and `.flac`; nothing under `UserChoice` was written |
| G4.4 Shell | Unit tests for the power-state logic; taskbar buttons and the jump list checked by the owner at demo 2 (they cannot be queried) |

### M5

| Gate | Pass |
|---|---|
| G5.1 Mini player | UI cases: enter and leave by key, button and double-click; playback uninterrupted; topmost; aspect kept through resize; placement restored |
| G5.2 Thumbnails | Budget B13; no thumbnail engine exists 6 s after the pointer leaves the bar |
| G5.3 Performance | Every budget in §7 measured on the release build |
| G5.4 Soak | 30 minutes mixed use and 200 consecutive file opens: budget B12 |
| G5.5 Looks and keyboard | The checklist at three scales including high contrast; a UI case reaches and activates every control with the keyboard alone |

Then owner demo 2.

### M6

| Gate | Pass |
|---|---|
| G6.1 Reproducible | Two runs of the recipe from the lock give the same file list, configuration and feature list |
| G6.2 Parity | Every corpus row that passed with the prebuilt passes with the own build, except rows listed in `engine\dropped.md` and accepted by the owner |
| G6.3 Footprint | Engine size within budget B15; start-up and playing cost not worse than the prebuilt by more than 5% |
| G6.4 Licence | The audit of `plans/03-platform-release.md` §6.4 |

### M7

| Gate | Pass |
|---|---|
| G7.1 Update drill | All eight scenarios of `plans/03-platform-release.md` §11 |
| G7.2 Portable | `dist\win-x64\` copied to a folder with spaces and non-ASCII characters on another drive runs `--self-check` and plays a clip; the exe imports no C runtime DLL |
| G7.3 Installer | Install, upgrade over itself and uninstall, all silent: files only under the program folder; registration added and removed; `%APPDATA%\MediaForm` untouched by uninstall |
| G7.4 CI | A release workflow run produces assets whose manifest signature verifies with the committed public key and whose installer hash matches the manifest |
| G7.5 Privacy | `privacy-scan.ps1` is clean on every tracked file, the whole history, and the release binaries |
| G7.6 Robustness and docs | Every row of `plans/03-platform-release.md` §12 exercised and recorded; README, user guide and architecture notes exist |

### M8

| Gate | Pass |
|---|---|
| G8.1 Scoreboard | Every suite run on the release build; every budget green or explicitly accepted by the owner |
| G8.2 Head-to-head | The comparison table (formats, start-up, memory, CPU, disk) is in the README with the date, versions and method |
| G8.3 Sign-off | The owner has used it as the default player and signs off 1.0 |

## 7. Budgets

Reference machine, release build, warm start unless stated, medians. *Provisional* numbers are placeholders until G0.6 replaces them with numbers derived from the M0 measurements; the **form** of each budget (what is compared with what) is fixed now.

| # | Budget | Target |
|---|---|---|
| B1 | Process start → window visible | ≤ 100 ms (set 2026-12-07 from M0.5; the spike measured 149 ms, DEC-014) |
| B2 | Process start → first video frame (1080p H.264, warm shader cache) | ≤ the floor's median **and** ≤ 0.5 × the opponent's (VLC stands in until the Windows 11 Media Player can be installed, DEC-013). M0.5: floor 365 ms, VLC 636 ms, so ≤ 318 ms |
| B3 | The same with an empty shader cache | reported; ≤ the floor's first-run figure + 60 ms |
| B4 | Second launch handing over a file: forwarding process lifetime; hand-over → first frame of the new file | ≤ 30 ms; ≤ 250 ms |
| B5 | CPU while playing 1080p30 with GPU decoding, bars hidden | ≤ floor + 1.0 ms per second (M0.5: floor 51.6 ms/s) |
| B6 | CPU while paused, bars hidden | ≤ 0.5 ms per second |
| B7 | CPU while idle (nothing loaded, window visible) | ≤ 0.2 ms per second |
| B8 | Private working set: idle; playing 1080p30 | ≤ floor + 5 MB; ≤ floor + 20 MB (M0.5: the floor itself idles at 55.5 MB and plays at 81.7 MB, so the planned 40 MB idle figure is below the engine's own floor, DEC-014) |
| B9 | Frames dropped by the output over 60 s: 1080p60 H.264 and 2160p60 HEVC 10-bit | 0 |
| B10 | UI thread: worst `flush()`; time from input to commit for hover and drag | ≤ 4 ms; ≤ 8 ms |
| B11 | Interface surface memory at 2560×1440 with everything open | ≤ 16 MB |
| B12 | Soak: growth in private bytes; handles, GDI and USER objects | ≤ 5 MB after warm-up; flat (±8) |
| B13 | Thumbnails on a local 1080p file: hover → picture; extra memory while active | median ≤ 150 ms, 95th percentile ≤ 400 ms; ≤ 60 MB |
| B14 | `MediaForm.exe` size | ≤ 1.5 MB |
| B15 | Engine DLL size: prebuilt (reported); own build | about 103 MB as measured; ≤ 45 MB *provisional* |
| B16 | Formats | 100% of the corpus lock's `play` rows; the proxy's count reported beside it |

If the floor itself misses a product claim (for example the engine alone starts slower than half the opponent's time), report it plainly: that is an engine fact, not something to hide by changing the test.

## 8. Reporting

- The README's "Footprint" section carries the head-to-head table with the date, the versions of every player, the machine, and one paragraph on method. Figures are quoted as measurements of a specific build on a specific day.
- Regressions are named, not averaged away.
- `docs/STATUS.md` links the newest scoreboard entry for the current milestone.
