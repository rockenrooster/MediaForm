# MediaForm — Implementation Plan

**Version** 1.0 · **Date** 2026-12-07 · **Written for** the implementing agent (one agent, sequential sessions, no subagents)

| Subplan | Covers |
|---|---|
| [`plans/00-research.md`](plans/00-research.md) | Evidence behind the decisions: what was read, measured and verified on 2026-12-07. Reference only. |
| [`plans/01-engine.md`](plans/01-engine.md) | The playback engine: getting and pinning libmpv, the FFI surface, start-up options, the render loop, the state model, commands, fallbacks. |
| [`plans/02-ui.md`](plans/02-ui.md) | The window, the composition tree, the UI kit, every view and interaction, the design tokens, the mini player, seek-bar thumbnails. |
| [`plans/03-platform-release.md`](plans/03-platform-release.md) | Windows integration (single instance, media keys, taskbar, file types), build, the engine build, installer, updater, keys, CI, licence. |
| [`plans/04-quality.md`](plans/04-quality.md) | Scoreboard, test corpus and its oracles, baselines, performance budgets, the gates for every milestone, tools. |

---

## 0. How to use this plan

Read §1–§4 here, then the subplans the current milestone names (§6). Work one work package at a time. `plans/00-research.md` is reference, not required reading.

**Rules. Each one exists because it addresses a way this kind of project fails.**

1. **The scoreboard is the only proof.** A milestone is done only when its gates (`plans/04-quality.md` §6) were measured on the reference machine and the raw output is committed under `scoreboard/`. "Should pass" and partial runs do not count.
2. **Never shrink a denominator.** Report results over the full locked list of test files and cases. Items that crash, hang, time out or cannot run count as failures.
3. **You cannot hear, and you cannot watch motion.** You can open screenshots. Whether audio sounds right, lips match voices, motion is smooth and the interface is beautiful is the owner's judgement at the demos in §7. Report what was measured, say what is unverified, prepare what the owner needs, and ask.
4. **Spike before building.** Milestone M0 proves every risky assumption cheaply. A failed spike takes its documented fallback or triggers a stop-and-ask, never a workaround nobody recorded.
5. **One milestone at a time, one work package per session slice.** A slice is roughly 500–2,000 lines with a concrete test oracle. State lives in the repository, not in a conversation: update `docs/STATUS.md` at the end of every session (done, next, open questions) and `docs/decisions.md` for every decision made or changed.
6. **No subagents.** The plan is sequenced for a single agent. Do not fan work out.
7. **Keep `main` green and small.** Every work package lands building, formatted, clippy-clean, with its tests (`scripts\check.ps1`). Commit per work package. No remote and no push until the owner approves it in M7 (rule 10).
8. **Do not relax targets or skip gates.** If a gate fails, spend at most two focused remediation cycles, then stop and report with evidence. Targets marked *provisional* are confirmed or corrected with the owner after the first measured run; any target changes only with the owner's agreement, recorded in `docs/decisions.md`.
9. **Stay lazy.** Build what this plan names and nothing speculative: no plugin or scripting system, no media library or database, no second UI toolkit, no user-facing config files, no network features, no internationalisation, no telemetry. Where a simplification has a known ceiling, mark it with a `ponytail:` comment naming the ceiling and the upgrade path.
10. **Nothing leaves this PC without the owner.** No repository creation, push, release, upload or installation of other software except where §7 records the owner's approval, and ask again at the moment of acting. MediaForm will be public, so committed files and release binaries must never contain the owner's name, e-mail, user-profile paths or the names of their media files. Results that mention such things go under `scoreboard\local\` and `docs\LOCAL.md`, both git-ignored.
11. **Engine and API facts come from the pinned sources, not from memory.** mpv's Direct3D 11 render backend is weeks old and the `windows` crate is at 0.101; your recollection of either is probably out of date. Read the headers vendored in `engine\include\`, mpv's manual at the pinned commit, and the crate's own documentation. Check every mpv return code.
12. **DevFolder rules apply** (`..\.claude\CLAUDE.md` on the development PC): small focused changes; no destructive commands unless asked; a manual backup (`Backup_pre-<topic>-<yyyyMMdd-HHmmss>\`, git-ignored, source only, never `target\`, `engine\bin\`, `engine\cache\`, `dist\`, `artifacts\` or corpus output) before major or potentially breaking changes; interfaces human-readable and space-efficient with clear, high-contrast hover and pressed states; measure before optimising. **Signing keys:** once a build has been released, never change the installer `AppId` or the update signing key, never let a build or script generate a key as a side effect, and keep a git-ignored copy of the key in `keys\` (§4.4, `plans/03-platform-release.md` §9). **GameSync is opt-in and this project has not opted in** (owner decision, §1.3): do not add `GAMESYNC.md`, `gamesync.toml` or a `.gamesync` stand-down.
13. **Stop and ask** when: a locked decision in §3 turns out wrong; a target needs changing; a spike and its fallbacks all fail; an owner action in §7 is blocking; anything would delete owner data or change how the owner's installed players behave.

---

## 1. What MediaForm is

MediaForm is a media player for Windows, written in Rust: double-click a video or audio file and it is playing almost at once, in a quiet, good-looking window with the controls people expect and nothing else.

### 1.1 Goals, in priority order

| # | Goal | Owner's words |
|---|---|---|
| 1 | Plays everything | "Should be able to play any format audio or video file." |
| 2 | Fast | "meant as a Fast, Lightweight replacement for modern Windows 11 media player app." |
| 3 | Light | same sentence: memory, CPU, and honestly reported disk use |
| 4 | Simple and beautiful | "Simple and beautiful UI/UX" |
| 5 | Small in scope | "not meant to replace VLC or MPC-HC or other advanced tools." |
| 6 | Rust | "Rust based media player for Windows." |

### 1.2 Who it is for

Someone who opens media from Explorer and wants it to just play. On the owner's PC today `.mp4` opens in VLC, `.mkv` in MPC and `.mp3`/`.flac` in the legacy Windows Media Player; MediaForm should be good enough to take over all of them. What follows from that:

- Opening a file is the main path. Everything on it is measured: process start to the first video frame, and a second file handed to the running window.
- The controls must be obvious without a manual: play, seek, volume, next, subtitles, fullscreen. Everything else stays one click further away or out.
- Nothing to configure before it is useful.

### 1.3 Owner decisions taken (2026-12-07)

| Question | Decision |
|---|---|
| Decoding engine | **libmpv**: a Rust app and interface around the mpv/FFmpeg engine, shipped as one DLL. A player core written in Rust on FFmpeg, and a Windows-codecs-only player, were both declined. |
| Audience | **Public on GitHub** (`rockenrooster/MediaForm`): public repository, CI-built releases, an updater that reads GitHub Releases, an open-source licence and third-party notices. |
| Baseline | **Install the Windows 11 Media Player app** with winget for the head-to-head (it is not on the PC today); also measure VLC and `mpv.exe` (the engine's own floor). |
| Extras in version 1 | **Built-in updater, mini player, seek-bar thumbnails.** HDR output was not selected: backlog. |
| GameSync | **None for this project.** |
| Plan shape | Executed by another coding agent, **no subagents**; subplans allowed. |

### 1.4 Non-goals for version 1

- A music or video library, collections, ratings, playlists as files to manage. The only list is the current queue.
- Network streams (web links, internet radio, YouTube), casting, DLNA, discs with menus. Files on network shares are ordinary files and work.
- Filters, shaders, equalisers, per-file profiles, user scripts, `mpv.conf`. People who want those have mpv, VLC and MPC-HC.
- HDR passthrough (HDR video is tone-mapped to SDR and looks correct), ARM64, other platforms, languages other than English.
- A screen-reader interface. Keyboard operation is complete; UI Automation is a recorded gap (§10).

---

## 2. Reality check

Labels: **[measured]** done on the reference machine on 2026-12-07; **[verified]** read in the pinned source or binary; **[reported]** stated by the project or a third party; **[estimate]** our judgement. Details and sources: `plans/00-research.md`.

### 2.1 The opponent

- The Windows 11 **Media Player** app (package `Microsoft.ZuneMusic`) is **not installed** on the reference machine [measured]. M0 installs it (owner approved) and measures it; until then every number about it is an estimate.
- It plays what Windows' own codecs (Media Foundation) decode. On this PC the HEVC, AV1, VP9 and MPEG-2 extensions are installed and the Web Media Extensions (Ogg, Vorbis, Theora) are not [measured]. It does not decode APE, TAK, Musepack, WavPack, RealMedia, FLV-era codecs or DTS/TrueHD without add-ons, and it has no ASS subtitle renderer [estimate; M0 measures a proxy: what Media Foundation decodes of our test corpus].
- It is a packaged WinUI app; start-up of such apps is typically over a second [estimate; M0 measures].

### 2.2 The engine

- mpv **0.42.0** (2026-11) added a **Direct3D 11 backend to libmpv's render API**, and lets the embedder pick the modern `gpu-next` renderer [verified]. This is what makes one cleanly composed window possible on Windows without OpenGL and without embedding a foreign child window.
- A current LGPL build of `libmpv-2.dll` exists as a prebuilt download: **102.7 MB** on disk, 29.4 MB compressed, mpv `v0.42.0-269-gafd386480` [measured]. It contains the D3D11 render backend [verified in the binary]. Its development package does not ship `render_d3d11.h` [measured]; the header is taken from the mpv repository at the same commit.
- The same engine as a stand-alone program (`mpv.exe`) is the **floor**: MediaForm cannot start faster or use less memory than the engine itself needs. Every budget is therefore stated twice: against the floor (our overhead) and against the opponent (the product claim).

### 2.3 Honest reachability

| Axis | Reachable? | Reasoning |
|---|---|---|
| Plays everything | **Yes, decisively** | The engine is FFmpeg. The corpus gate (`plans/04-quality.md` §3) proves it file by file. |
| Start-up | **Very likely** | Native window in tens of milliseconds; the engine loads in parallel. The risk is first-run shader compilation, handled by a shader cache (`plans/01-engine.md` §4). |
| Memory, CPU | **Likely against the opponent; bounded by the floor** | Our own overhead is a small exe, a few megabytes of interface surfaces and no per-frame work on the UI thread. Paused and idle must cost nothing. |
| Disk | **Honest answer: not small with the prebuilt engine** | About 100 MB, nearly all of it the engine, because it carries far more than a player needs. M6 builds MediaForm's own trimmed engine (target ≤ 45 MB, *provisional*). "Lightweight" is claimed for start-up, memory and CPU; disk is reported as measured. |
| Beautiful | **The owner decides** | `plans/02-ui.md` is specific down to pixels and milliseconds so that the first demo is close; taste is settled at the demos. |

---

## 3. Decisions already made

Locked unless §0 rule 13 applies. Evidence is in `plans/00-research.md`.

| # | Decision | Why |
|---|---|---|
| D1 | Windows 11 x64 is the target and the only tested system. Windows 10 22H2 is best effort: nothing may crash there, looks may degrade (no Mica, older icon font). One process. | The app replaces a Windows 11 app; the reference machine is Windows 11. |
| D2 | Stable Rust, pinned to **1.96.0** (`rust-toolchain.toml`), edition 2024, resolver 3, MSVC target with the **static C runtime**, `panic = "abort"`. | The owner's FastTaskMgr set-up; the exe must start on a clean Windows. |
| D3 | Engine: **libmpv from mpv ≥ 0.42**, loaded at run time from `libmpv-2.dll` beside the exe. No link-time dependency and no bindings crate: `mf-engine` declares the ~40 functions it uses by hand. | The D3D11 render API is newer than the bindings crates; loading at run time lets the window appear before the engine and lets a missing or damaged DLL produce a clear message instead of a loader error. |
| D4 | Engine binary: development uses the **pinned LGPL prebuilt** (`engine\engine.lock.json`: URL, size, SHA-256, mpv commit), fetched by script, never committed. **Public releases ship MediaForm's own engine build** (M6), with its sources published beside it. | The prebuilt gets work started today. The owner's standard for a public app (MediaVerifier's FFmpeg bundle) is a self-built, minimal, LGPL-2.1 engine with published sources. |
| D5 | Video path: **libmpv render API, Direct3D 11 backend, `gpu-next` renderer, drawing into a composition swap chain that MediaForm owns.** Fallbacks, in order: F1 the `gpu` renderer on the same backend; F2 mpv's own composition swap chain (`d3d11-output-mode=composition`); F3 an embedded mpv window (`wid`) under a topmost composition target. The M0.3 spike decides; the interface layer is identical in all four. | The method mpv recommends; GPU decoding with no copy to system memory; MediaForm owns the swap chain's lifetime, size and (later) HDR mode. Details: `plans/01-engine.md` §5, §9. |
| D6 | Interface: **no GUI framework.** A Win32 window, a **DirectComposition** visual tree, and **Direct2D/DirectWrite** drawing into composition surfaces, through the `windows` crate. | The owner's measurements on FastTaskMgr (native: 55–75 ms to first frame, ~5 MB) and the same judgement here: a framework gives back much of the start-up and memory win. Composition also solves the hard problem of this app: translucent, animated controls over GPU video, with fades that cost the app no CPU. |
| D7 | The interface and the video never share a thread or a graphics device. The UI thread draws controls into small surfaces only when they change; a render thread does nothing but ask the engine for frames and present them. The compositor (DWM) combines them. | Playing video needs no work from the UI thread; a busy UI can never drop a video frame; a paused player is idle. |
| D8 | After start-up the UI thread never makes a blocking engine call. It sends asynchronous commands and receives events; engine events are drained on the UI thread when the engine's wake-up callback posts a message. | A slow disk or network share must never freeze the window. |
| D9 | MediaForm handles all input and draws all controls. The engine's own key bindings, on-screen controller, console, menus, scripts, config files, media-key handling and link resolver are switched off. | One source of behaviour; nothing loads code or settings from places the user did not choose. |
| D10 | The queue is the engine's playlist. Opening one file queues the other files of the same kind in its folder, in natural order (`autocreate-playlist=same`). | "Next" works the way Explorer users expect, with no library. |
| D11 | State lives in `%APPDATA%\MediaForm\` (settings, resume positions, logs, update downloads) and `%LOCALAPPDATA%\MediaForm\` (shader cache). The program folder is never written at run time. `MEDIAFORM_DEV=<name>` gives a development instance its own folders, single-instance slot and title, and no automatic update checks. | Clean updates and uninstalls; tests never touch an installed copy. |
| D12 | Media keys and the Windows media overlay (SMTC), taskbar buttons and file-type registration are implemented by MediaForm, not by the engine's built-in equivalents. | They must not depend on optional engine build features, and they need MediaForm's window and identity. |
| D13 | File types are registered **per user** (HKCU) by the installer and by a button in Settings, and removed the same way. MediaForm never writes Windows' protected default-app choice; it opens Default Apps for the user to pick it. | The only supported way on Windows 10/11; works for a portable copy too. |
| D14 | Updater: the owner's `updater.md` flow, ported from the FastTaskMgr Rust implementation: an RSA-signed manifest verified with Windows CNG, WinHTTP for transport, GitHub Releases as the host, a per-user Inno Setup installer so updates need no elevation. No HTTP or crypto crates. | "Like my other apps"; proven code; nothing added to the exe. |
| D15 | Version is four-part `X.Y.Z.W` in `VERSION`; tags are `vX.Y.Z.W`; `CHANGELOG.md` sections are the release notes. | Matches the owner's other apps. |
| D16 | Licence: MediaForm's own code **MIT** (the owner confirms, §7 O6). The engine stays a separate, replaceable DLL under LGPL-2.1-or-later; `THIRD-PARTY-NOTICES.md` is generated from the engine build. | Matches MediaVerifier; keeps the LGPL terms simple to meet. |
| D17 | Dependencies: `windows`, `serde`, `serde_json`, and `embed-resource` at build time. Anything more needs a line in `docs/decisions.md` saying what it replaces and what it costs in size and start-up. No async runtime, no windowing, GUI, image, HTTP, crypto or logging crates. | Start-up time and exe size are goals 2 and 3; Windows already provides all of these. |
| D18 | A headless checker, `mfcheck.exe`, shares the engine and core crates with the app. Every scoreboard number comes from it or from the measuring scripts in `tools\`. | Tests and gates never need a person at the window. |
| D19 | Dark interface only in version 1, using the system accent colour, with the Windows 11 Mica backdrop wherever no video is showing. | A player is video-first; one theme done well beats two done half. |
| D20 | English only. No telemetry. The only network use is the update check. | Scope; a public app that plays private media should be visibly quiet. |
| D21 | Public release binaries are built by CI only. Local builds are for testing. | CI builds carry no local paths or machine details. |

---

## 4. Architecture

### 4.1 Components

```
MediaForm.exe  (crate mf-app; no framework)
│
├─ UI thread ───────────────────────────────────────────────────────────────┐
│    Win32 window and message loop, input, layout                           │
│    UI kit: layers → Direct2D/DirectWrite → composition surfaces           │
│    Views: top bar, transport bar, flyouts, queue and settings sheets,     │
│           toasts, empty and audio views, mini player                      │
│    Platform: single instance, media keys (SMTC), taskbar, file types      │
│          │ async commands                       ▲ events (posted message) │
├─ mf-core ─ player state machine, queue rules, settings, resume, logging, updater
├─ mf-engine ─ run-time loader and FFI for libmpv-2.dll (the only mpv `unsafe`)
│          │                                                                │
├─ Render thread ─ D3D11 device + composition swap chain;                   │
│    waits for the engine's "new frame" signal → render → present           │
└─ Thumbnail worker (only while the seek bar is hovered) ───────────────────┘

DirectComposition tree (combined by Windows, not by us):
    video visual (the swap chain)  →  scrims  →  bars  →  sheets  →  flyouts and tooltips

libmpv-2.dll ── demuxing, decoding (GPU via D3D11VA), audio output (WASAPI),
                subtitles, A/V sync, the renderer that fills our swap chain

mfcheck.exe (crate mf-check) ── the same mf-core and mf-engine, headless:
                corpus runs, doctor, timing, fuzz, Media Foundation proxy
```

`mf-core` has no window, no Direct3D and no `unsafe`; it is driven by events and commands, so its state machine is tested with recorded event traces and with the real engine headless.

### 4.2 Start-up, the measured path

```
process start
 ├─ read the command line and the dev switches
 ├─ another instance running? → hand it the paths and exit   (never loads the engine)
 ├─ engine worker:  load libmpv-2.dll → create → set options → initialise
 ├─ render thread:  create the D3D11 device → (engine ready) create the render context
 ├─ UI thread:      create the window and composition tree, show it        ← "window" time
 ├─ engine + render context ready → loadfile <path>
 └─ first frame rendered and presented, video visual attached              ← "first frame" time
```

The three branches run in parallel. A development instance writes both times, with CPU time and memory, to `dev-timing.log` (`plans/04-quality.md` §5).

### 4.3 Repository layout (created in M0)

```
MediaForm\
  PLAN.md  plans\  AGENTS.md  CLAUDE.md  README.md  CHANGELOG.md  VERSION  LICENSE
  THIRD-PARTY-NOTICES.md  Prompt.md (the owner's brief)
  Cargo.toml  rust-toolchain.toml  rustfmt.toml  .cargo\config.toml  .gitignore  .gitattributes
  crates\mf-engine   loader, raw FFI (sys.rs), safe handle, render context, node conversion
  crates\mf-core     player state machine, commands, queue, settings, resume, logs, update\
  crates\mf-app      MediaForm.exe: win\ gfx\ ui\ views\ platform\ video.rs main.rs, app.manifest, build.rs
  crates\mf-check    mfcheck.exe
  engine\            engine.lock.json, include\ (vendored mpv headers), build\ (M6);
                     bin\ and cache\ are git-ignored
  assets\            icon sources and the script that builds the .ico
  installer\         MediaForm.iss
  scripts\           check.ps1 gate.ps1 dev.ps1 fetch-engine.ps1 build.ps1 release.ps1
                     new-signing-key.ps1 update-drill.ps1 privacy-scan.ps1
  tools\             corpus\ (generator, corpus.lock.json; out\ git-ignored), measure\ (vendored
                     measuring scripts), probe\ (first-frame and activation helpers), uitest\
  scoreboard\        committed results, baselines.json, SUMMARY.md; local\ is git-ignored
  docs\              STATUS.md decisions.md architecture.md engine.md user-guide.md;
                     LOCAL.md is git-ignored (machine-specific notes)
  keys\              git-ignored (.gitignore containing *)
  .github\workflows\ release.yml (M7), engine.yml (M6)
```

### 4.4 Names that never change once a build has been installed

| | |
|---|---|
| Product and window class prefix | `MediaForm` |
| Executable | `MediaForm.exe` |
| App user model id | `MediaForm.App` |
| File-type identifiers | `MediaForm.Video`, `MediaForm.Audio` |
| Settings folder | `%APPDATA%\MediaForm` |
| Installer `AppId` | a GUID generated once in M7.2 and recorded in `docs/decisions.md` |
| Update signing key | generated once in M7.4 (§7 O8); an app only trusts the key it was built with |
| Release tags and assets | `vX.Y.Z.W`; `MediaForm-Setup.exe` (+ `.manifest.json`, `.manifest.sig`), `MediaForm-<version>-windows-x64.zip` |

Crates `mf-engine`, `mf-core`, `mf-app` (binary `MediaForm`), `mf-check` (binary `mfcheck`). Environment switches `MEDIAFORM_DEV`, `MEDIAFORM_DEV_DPI`, `MEDIAFORM_DEV_PROFILE`, `MEDIAFORM_ENGINE_DIR`.

### 4.5 Where things live on disk

| What | Where | Notes |
|---|---|---|
| Program | `%LOCALAPPDATA%\Programs\MediaForm\` (installer) or any folder (portable zip) | `MediaForm.exe`, `libmpv-2.dll`, notices, `build-info.json`. Never written at run time. |
| Settings, resume positions, logs, update downloads | `%APPDATA%\MediaForm\` | `settings.json`, `watch_later\`, `logs\`, `error.log`, `updates\`. Survives updates and uninstall. |
| Shader cache | `%LOCALAPPDATA%\MediaForm\shader_cache\` | Rebuilt when missing; safe to delete. |
| Development instance | the same two folders with `.<name>` appended | Set by `MEDIAFORM_DEV`; `scripts\dev.ps1` uses `dev`. |
| Screenshots | `Pictures\MediaForm\` | Created on first use. |

---

## 5. Milestones at a glance

| | Milestone | The owner can… | Main subplans |
|---|---|---|---|
| M0 | Foundations and spikes | (nothing yet) read a spike report: the video path is proven, the opponents are measured, targets are numbers | 01, 04 |
| M1 | Player core, headless | run one command over the whole test corpus and see every file play | 01, 04 |
| M2 | The window | double-click a file and watch it in a real window with transport controls and fullscreen | 02 |
| M3 | Tracks, queue, panels | pick audio and subtitle tracks, see the queue, change settings, play music with its cover | 02 |
| M4 | Windows integration | make it the default player; use media keys; open twenty files into one window | 03 |
| M5 | Extras and polish | use the mini player and seek-bar thumbnails; everything animates and measures within budget | 02, 04 |
| M6 | The engine build | (nothing visible) a smaller, licence-clean engine built from pinned sources | 03 |
| M7 | Release engineering | install it from GitHub and have it update itself | 03 |
| M8 | Head-to-head and 1.0 | see the measured comparison and sign off version 1.0 | 04 |
| M9 | Photos (owner, 2026-12-11, DEC-057) | open photos, run through a folder by holding an arrow, zoom, pan, rotate, slideshow, HEIC | 05 |

Sizes below: **S** about one session slice, **M** two or three, **L** four to six. A work package larger than L must be split before starting.

---

## 6. Milestone detail

Gate ids (G0.1 …) are defined with their exact commands and thresholds in `plans/04-quality.md` §6.

### 6.1 M0 — Foundations and spikes

Purpose: prove every risky assumption cheaply, and replace estimates with measurements, before building on them.

| WP | Size | What |
|---|---|---|
| M0.1 Repository skeleton | S | `git init` (branch `main`); Cargo workspace with the four crates as stubs; pinned toolchain, static CRT config, release profile; `app.manifest` and `build.rs` after the owner's FastTaskMgr pattern (`plans/03-platform-release.md` §5); `scripts\check.ps1` (fmt, clippy with warnings denied, tests); `.gitignore` and `.gitattributes`; `docs\STATUS.md`, `docs\decisions.md`, `docs\LOCAL.md`; the measuring scripts vendored into `tools\measure\` (`plans/04-quality.md` §5.4). Before the first `git add`, check that `git status` lists nothing from `engine\bin`, `engine\cache`, `keys` or `scoreboard\local`. |
| M0.2 Engine: fetch, load, doctor | M | `engine\engine.lock.json` and `scripts\fetch-engine.ps1` (fails closed on any size or hash mismatch); headers vendored into `engine\include\`; `mf-engine`: loader, `sys.rs`, safe handle; `mfcheck doctor` prints versions, the engine's enabled features, and a timing breakdown of every start-up step (`plans/01-engine.md` §2–§3). |
| M0.3 Video-path spike | L | A throw-away window: composition swap chain, render thread, D3D11 render context with `gpu-next`, one translucent overlay visual with text above the video. Play 1080p60 H.264 and 2160p60 HEVC 10-bit with GPU decoding; resize and fullscreen storms; find a screenshot method that captures both layers. Walk the fallback ladder only as far as needed and record the outcome as D5 confirmed or replaced (`plans/01-engine.md` §5, §9). |
| M0.4 Corpus and oracles, first cut | M | `tools\corpus\make-corpus.ps1` generates the synthetic files with ffmpeg and writes `corpus.lock.json`; `mfcheck corpus` runs the picture, sound, seek and end-of-file oracles on at least twenty rows (`plans/04-quality.md` §3). |
| M0.5 Baselines | M | Install the Windows 11 Media Player app with winget (§7 O1) and record its version; fetch the matching `mpv.exe` for the floor; build `tools\probe` (first-frame probe that works for any player; activation helper for the packaged app). Measure start-up, playing and paused CPU, memory and disk size for the Windows 11 Media Player, VLC and the floor, without changing any installed player's settings (`plans/04-quality.md` §4). |
| M0.6 Windows-codec proxy | S | `mfcheck mfdecode`: which corpus files Windows' own codecs decode on this PC. |
| M0.7 Targets | S | Replace every *provisional* budget in `plans/04-quality.md` §7 with a number derived from M0.5, and confirm them with the owner (§7 O2). |

**Exit:** gates G0.1–G0.6; `docs/decisions.md` records each spike's outcome and any fallback taken.

### 6.2 M1 — Player core, headless

Purpose: everything about playing media that does not need a window, with the scoreboard running from the start.

| WP | Size | What |
|---|---|---|
| M1.1 Engine session | M | `mf-core::Player`: start-up options, observed properties, the event pump, typed commands, error mapping, orderly shutdown (`plans/01-engine.md` §4, §6–§8). |
| M1.2 State machine | M | `PlayerState` as a pure reducer over engine events; recorded-trace tests for load, play, pause, seek, end of file, error, track change, queue change. |
| M1.3 Queue and resume | M | Open-replace and open-append rules, folder siblings, next and previous at the ends, loop modes, resume positions with their policy (`plans/01-engine.md` §7). |
| M1.4 Settings, logs, panics | S | `settings.json` with defaults and tolerant loading; a size-capped log; the panic hook that writes `error.log`; development-instance folders. |
| M1.5 Offscreen renderer for tests | M | `mfcheck` renders through the same D3D11 path into an offscreen texture and reads pixels back, so the picture oracle tests the real video path, with and without GPU decoding. |
| M1.6 Full corpus and fuzz | M | The complete corpus (about 130 rows) with all oracles; `mfcheck fuzz` (random command sequences against the real engine); the Media Foundation proxy run for comparison. |

**Exit:** gates G1.1–G1.4. `mfcheck corpus` is green over the whole locked list.

### 6.3 M2 — The window

Read `plans/02-ui.md` §1–§8 in full first.

| WP | Size | What |
|---|---|---|
| M2.1 Window and frame | M | The window class and procedure pattern, custom title area with working resize borders, snap layouts and maximise, per-monitor DPI, dark frame, Mica, placement saved and restored (`plans/02-ui.md` §2). |
| M2.2 Graphics and UI kit | L | Composition device and tree, Direct2D/DirectWrite set-up, layers with invalidation, text and icon drawing, the widgets (icon button, slider, label, tooltip, toast), focus and keyboard traversal, animations, the dev gallery (`plans/02-ui.md` §3–§5). |
| M2.3 Video layer | M | The spike's render thread hardened: resize protocol, hidden and minimised behaviour, device loss, shutdown order (`plans/01-engine.md` §5). |
| M2.4 Transport and top bars | M | Seek bar with hover time and live seeking, play/pause, skip, previous/next, volume, time labels, title, caption buttons; auto-hide with the pointer (`plans/02-ui.md` §6). |
| M2.5 Opening files | S | Command line, the Open dialog, drag and drop (files and folders), the empty view with recent files, the loading and error views. |
| M2.6 Input map and fullscreen | S | Every key, wheel and click binding in `plans/02-ui.md` §8; fullscreen; always on top. |
| M2.7 UI test driver | M | The state and layout dump of a development instance, `tools\uitest` (click and drag controls by name, send keys, assert state), the screenshot gallery script (`plans/04-quality.md` §5). |
| M2.8 Icon | S | A drafted app icon built by script into `assets\MediaForm.ico`; the owner approves or replaces it at demo 1. |

**Exit:** gates G2.1–G2.5 and owner demo 1 (§7 O3).

### 6.4 M3 — Tracks, queue, panels

| WP | Size | What |
|---|---|---|
| M3.1 Flyouts | M | The flyout component with pages; audio tracks, subtitles (including "Add subtitle file…"), speed, loop, the "more" menu and the right-click menu (`plans/02-ui.md` §7.1). |
| M3.2 Queue sheet | M | The side sheet: list, current item, click to play, remove, clear, loop and shuffle (`plans/02-ui.md` §7.2). |
| M3.3 Settings sheet | M | Every setting in `plans/02-ui.md` §7.3, applied live and persisted; About with versions and licences. |
| M3.4 Subtitles and chapters | S | Automatic loading of matching subtitle files, subtitles lifted while the transport bar is visible, chapter ticks on the seek bar and chapter keys. |
| M3.5 Audio view, first version | S | For files without video: the cover (drawn by the engine) or a placeholder, with title, artist and album; controls stay visible. |
| M3.6 Screenshot, resume notice, end of queue | S | Screenshot to `Pictures\MediaForm`; "Resumed from 12:34 · Start over"; the replay state at the end. |

**Exit:** gates G3.1–G3.4.

### 6.5 M4 — Windows integration

Read `plans/03-platform-release.md` §1–§4 first.

| WP | Size | What |
|---|---|---|
| M4.1 Single instance | M | Mutex, the forwarding message, burst coalescing (twenty files selected in Explorer become one queue), foreground activation, the "open in the same window" setting. |
| M4.2 Media keys and overlay | M | SMTC through the `windows` crate: status, title, artist, album, thumbnail, timeline, buttons. |
| M4.3 Taskbar | S | Thumbnail toolbar (previous, play/pause, next), progress state, jump list of recent files. |
| M4.4 File types | M | Per-user registration and removal, the Settings buttons, self-repair when a portable copy moves, the Default Apps deep link. |
| M4.5 Power and display | S | Keep the display on while video plays and the system awake while audio plays; nothing while paused. Monitor and DPI changes, audio-device changes. |

**Exit:** gates G4.1–G4.4.

### 6.6 M5 — Extras and polish

| WP | Size | What |
|---|---|---|
| M5.1 Mini player | M | The third window mode: small, topmost, aspect-locked, minimal hover controls (`plans/02-ui.md` §9). |
| M5.2 Seek-bar thumbnails | L | A second, software-decoding engine instance that exists only while the seek bar is hovered, rendering small frames through the software render API (`plans/02-ui.md` §10, `plans/01-engine.md` §10). Spike first; the fallback is documented there. |
| M5.3 Audio view, final | M | Blurred, darkened cover as the backdrop, the cover with rounded corners, typography; the engine's picture hidden behind it (`plans/02-ui.md` §7.4). |
| M5.4 Motion and resize polish | M | Every animation in `plans/02-ui.md` §3.4 at its specified timing; reduced-motion setting honoured; video stretched rather than gapped during live resize. |
| M5.5 High contrast and keyboard pass | S | System colours in high-contrast mode; every action reachable and visibly focused by keyboard alone. |
| M5.6 Performance pass and soak | M | Every budget in `plans/04-quality.md` §7 measured; the thirty-minute soak and the 200-file run; fixes within two cycles. |

**Exit:** gates G5.1–G5.5 and owner demo 2 (§7 O5).

### 6.7 M6 — The engine build

Read `plans/03-platform-release.md` §6 first. Confirm §7 O7 with the owner before starting.

| WP | Size | What |
|---|---|---|
| M6.1 Build recipe | L | A scripted, pinned cross-build of `libmpv-2.dll` in a public container image: FFmpeg with decoders, demuxers and parsers but no network, no encoders beyond screenshots, LGPL-2.1 only; mpv with D3D11, `gpu-next`, WASAPI, libass and the software renderer, and without Lua, Vulkan, OpenGL, discs or scripts. Modelled on MediaVerifier's FFmpeg bundle. |
| M6.2 Workflow and lock | M | `.github\workflows\engine.yml` (run by hand): build, verify on Windows with `mfcheck`, package with `engine.json`, notices and source archives, publish as release `engine-<mpv>-mf<n>`; `fetch-engine.ps1` reads it. Runs only once the repository exists (M7.5); until then the recipe is exercised locally in WSL. |
| M6.3 Parity and audit | M | Corpus parity against the prebuilt, start-up and size comparison, the licence audit, generated `THIRD-PARTY-NOTICES.md`. |

**Exit:** gates G6.1–G6.4. If the recipe cannot be made to pass in two cycles, stop and ask (§8).

### 6.8 M7 — Release engineering

| WP | Size | What |
|---|---|---|
| M7.1 Build and dist | S | `scripts\build.ps1` → `dist\win-x64\` with `build-info.json`, the static-CRT check, the self-check, the zip. |
| M7.2 Installer | S | `installer\MediaForm.iss`: per-user, silent-capable, closes and relaunches the app, registers and unregisters file types by calling the exe. |
| M7.3 Updater | M | `mf-core::update` ported from FastTaskMgr with the differences in `plans/03-platform-release.md` §8; the update section of Settings; trust tests ported. |
| M7.4 Keys, release script, drill | M | `new-signing-key.ps1` (§7 O8), `release.ps1`, `update-drill.ps1` against a local mock of the release host. |
| M7.5 Repository and CI | M | Licence, README, notices, the privacy scan; with the owner's approval (§7 O9): create `rockenrooster/MediaForm`, push, add the signing secret, run the engine workflow, then the release workflow on a first tag. |
| M7.6 Robustness | M | Engine missing or damaged, device loss, unreadable settings, a file deleted while playing, a display removed while fullscreen, a clean exit under every one of them. |
| M7.7 Documentation | S | `README.md` (what it is, footprint numbers, keys, privacy), `docs\user-guide.md`, `docs\architecture.md`, `docs\engine.md`. |

**Exit:** gates G7.1–G7.6.

### 6.9 M8 — Head-to-head and 1.0

| WP | Size | What |
|---|---|---|
| M8.1 Full scoreboard | M | Every suite on the release build, against the then-current Windows 11 Media Player, VLC and the floor; raw output committed. |
| M8.2 Real-library scan | S | `mfcheck scan` over a folder the owner names (§7 O4); counts committed, file names kept local. |
| M8.3 Failure fixes | M | Classify every failed budget, file and complaint from the demos; fix the top classes; at most two cycles. |
| M8.4 Version 1.0 | S | Footprint table in the README, owner sign-off (§7 O10), tag, release through CI. |

**Exit:** gates G8.1–G8.3.

### 6.10 M9 — Photos

Added by the owner on 2026-12-11 (DEC-057), built before M8's sign-off. Scope, design, gates and work packages:
[`plans/05-photos.md`](plans/05-photos.md). Photos are decoded by WIC and shown by the interface, not by the engine.

---

## 7. Owner actions

Things only the owner can do or approve. Ask for each when it is first needed; do not block earlier work on it.

| # | Action | Needed by |
|---|---|---|
| O1 | Windows 11 Media Player app: **approved 2026-12-07** to install with winget for the head-to-head. Confirm once more before running the install; record the version; never make it a default handler; it can be removed after M8. | M0.5 |
| O2 | Confirm the budgets once M0 has turned them into numbers. | M0.7 |
| O3 | **Demo 1:** does it sound right; are picture and sound in step (a flash-and-beep clip is prepared); does the window look and feel right; approve or replace the icon. | end of M2 |
| O4 | Name a folder of real media for the library scan. Optional; results stay on the PC. | M8.2 |
| O5 | **Demo 2:** mini player, thumbnails, the audio view, motion. | end of M5 |
| O6 | Licence for MediaForm's own code: MIT unless the owner says otherwise. | M7.5 |
| O7 | Engine for public releases: MediaForm's own build (the default, as MediaVerifier does) or, if that proves impractical, the third-party prebuilt with mirrored sources. | start of M6 |
| O8 | Run `scripts\new-signing-key.ps1` once: the private key goes into the repository's Actions secret and an offline backup, never into the repository. | M7.4 |
| O9 | Approve, each at its moment: creating the public repository, the first push, each workflow run that publishes, each release. | M7.5 onwards |
| O10 | Sign off version 1.0 after reading the scoreboard summary. | M8.4 |

---

## 8. Risks and pivots

| Risk | Sign | Response |
|---|---|---|
| The D3D11 render backend is weeks old and misbehaves | M0.3 fails: dropped frames, wrong colours, crashes on resize, GPU decoding not engaged | The fallback ladder F1 → F2 → F3 in `plans/01-engine.md` §9. The interface layer does not change. |
| First-run shader compilation makes the first start slow | First frame over budget only when the cache folder is empty | Shader cache in a fixed folder (D11); measure cold-cache and warm-cache starts separately; if cold is still poor, try `gpu` renderer for the first seconds only as an experiment recorded in decisions. |
| A 100 MB engine DLL slows the first start after boot or install | Cold start far above warm start | Measure and report honestly; the engine loads off the UI thread so the window still appears at once; M6's smaller engine is the real fix. |
| The prebuilt engine download disappears (nightlies are pruned) | `fetch-engine.ps1` fails on a fresh machine | The archive is kept for good in `engine\cache\`; from M7.5 it is mirrored as a release asset of our own repository. Never switch to another build silently: a new build is a new lock entry and a full corpus run. |
| The own-engine build is a toolchain swamp | M6.1 not passing after two cycles | Stop and ask (O7): ship the prebuilt with complete notices and mirrored sources, or delay the public release. Nothing else in the plan depends on M6. |
| Hand-built controls look amateur | Owner's reaction at demo 1 | The tokens and metrics in `plans/02-ui.md` are specific so the first attempt is close; budget one remediation slice per demo; the dev gallery makes iteration quick. |
| Custom window frame bugs (resize borders, maximise, snap layouts, multi-monitor DPI) | G2.3 cases fail; the owner notices at once | `plans/02-ui.md` §2 lists the known traps and a simpler fallback for each. |
| Screenshots do not capture the composited window | M0.3 capture test fails | Fallback capture by screen region (window must be visible); the spike picks one method and the test tools use only that. |
| Sound or lip-sync is wrong and no test notices | Owner at demo 1 | The sound oracle proves decoding, not the speakers. Demo 1 includes a flash-and-beep clip; the engine's own sync statistics are logged. |
| Scope creep toward "just one more feature" | Work packages growing; new settings appearing | §1.4 is the boundary. New ideas go to §10. |
| Personal data in a public repository or binary | The privacy scan finds a user name, a home path or a media file name | Rule 10; `scripts\privacy-scan.ps1` is part of `check.ps1` from M0.1 and of the release gate; public binaries come from CI only (D21). |
| One agent, long project | Lost context between sessions | `docs/STATUS.md` every session; small commits; every decision in `docs/decisions.md`. |

---

## 9. Environment (reference machine)

| | |
|---|---|
| OS | Windows 11 Pro (build 26300), x64 |
| CPU / RAM | AMD Ryzen 9 5950X (16 cores, 32 threads), 64 GB |
| GPU / display | AMD Radeon RX 9070 XT (driver 32.0.32015.16001); 2560×1440 at 60 Hz |
| Tools present | Rust 1.96.0 and Cargo 1.96.0 (`stable-x86_64-pc-windows-msvc`), Git 2.54, GitHub CLI, winget, 7-Zip 26.06 (`C:\Program Files\7-Zip\7z.exe`), ffmpeg and ffprobe (on PATH), Inno Setup 6 (`%LOCALAPPDATA%\Programs\Inno Setup 6\ISCC.exe`, not on PATH), WSL |
| Not present | Docker or Podman on PATH (M6 runs its container build in WSL or in CI); `mpv.exe`; the Windows 11 Media Player app |
| Players installed | VLC (`C:\Program Files\VideoLAN\VLC\vlc.exe`), MPC, the legacy Windows Media Player. Current defaults: `.mp4` → VLC, `.mkv` → MPC, `.mp3` and `.flac` → legacy Windows Media Player. **Do not change them or these players' settings.** |
| Windows codec add-ons | HEVC, AV1, VP9 and MPEG-2 video extensions installed; Web Media Extensions not installed |
| Quirks | Several `git.exe` and a non-MSVC `link.exe` are on PATH (prefer `C:\Program Files\Git\cmd\git.exe`; Cargo finds the MSVC linker itself). Cargo reads `.cargo\config.toml` and `rust-toolchain.toml` from the current directory, so run every cargo command from the repository root. Sibling projects referred to by this plan sit next to this folder: `..\FastTaskMgr` (updater reference, installer and build patterns), `..\MediaVerifier` (engine-bundle build and notices). More machine-specific notes belong in `docs\LOCAL.md`. |

Every measurement in the scoreboard runs on this machine with nothing else heavy running, the display on, and the window on the primary monitor.

---

## 10. Backlog (after 1.0, not before)

- HDR output: an scRGB swap chain with `target-trc=scrgb`, interface colours scaled to the SDR white level (declined for version 1).
- Network streams and "Open link" (the own engine build disables network protocols; this would re-enable them).
- UI Automation provider for screen readers.
- Acrylic (live blur) behind the transport bar through Windows.UI.Composition.
- Drag to reorder the queue; save and open playlist files.
- "Fit window to video" option; remember per-file audio and subtitle choices.
- Split update downloads so an unchanged engine is not downloaded again.
- Light theme. ARM64 build. Languages.
- A hidden `mpv.conf` escape hatch for people who know what it is.
- Authenticode signing, a winget manifest.
