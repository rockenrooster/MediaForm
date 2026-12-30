# Architecture

How MediaForm is put together, for whoever works on it next. The plan (`PLAN.md`, `plans/`) says why; this says
where things are.

## Crates

| Crate | What it holds | Rules |
|---|---|---|
| `mf-engine` | The libmpv loader (`loader.rs`, version and symbol checks), hand-written FFI (`sys.rs`), nodes, the safe `Handle`, render contexts | All mpv `unsafe` lives here |
| `mf-core` | Engine options, the `Player` session, the pure `PlayerState` reducer, settings, resume policy, logs, natural order, power policy, the updater's logic and trust checks | No `unsafe`, no window |
| `mf-win` | Windows helpers for both programs: the video device and off-screen target, wide strings, CNG (SHA-256, RSA), WinHTTP | `unsafe` underneath, safe to call |
| `mf-app` | `MediaForm.exe`: the window, composition, the interface, Windows integration | One `App` on the UI thread |
| `mf-jxl` | `mf_jxl.dll`: the `jxl` crate behind two C functions, loaded with the first JPEG XL picture (`stills.rs`, DEC-070) | Built to unwind (`--profile jxl`), so a damaged file is an error and not a crash |
| `mf-thumbs` | `mf_thumbs.dll`: Explorer's thumbnail handler for `filetypes::own_thumbnails`; runs `MediaForm.exe --thumbnail` for the picture (DEC-072) | No decoder and no engine in it; its class id never changes |
| `mf-check` | `mfcheck.exe`: doctor, corpus oracles, fuzz, first-frame probe, the off-screen interface runner, smtc-probe | Never touches the owner's desktop or speakers |

## Threads

- **UI thread** (`app.rs`): the window procedure, input, layout and drawing. After start-up it makes only
  asynchronous engine calls (the `Player` asserts this in debug builds); replies come back as events.
- **Engine start thread** (`engine.rs`): loads `libmpv-2.dll`, creates and initialises the core while the window
  is being made, then hands the `Player` over with `ENGINE_READY`.
- **Render thread** (`video.rs`): owns the video D3D11 device, the composition swap chain (flip-sequential, three
  buffers) and the render context; calls only `mpv_render_context_*`. Never waits on the UI thread.
- **Interface device worker** (`app.rs::ensure_renderer`): makes the interface's D3D11 device and Direct2D after the
  window is shown (DEC-017).
- **Thumbnail worker** (`thumbs.rs`): a second, software-rendering core that exists only while the seek bar is
  hovered and 5 s after.
- **File-system askers** (`app.rs::ask`, `smtc.rs`): short-lived threads for every question the UI thread must not
  wait on, because a share that does not answer holds a call for minutes (DEC-066): what an opened folder's
  tree holds and where a shortcut leads, the photos beside a photo opened alone, why a file failed, a picture for the
  clipboard, the media overlay's picture. Answers come back as
  `TASK_DONE` 5 (6 for the picture) and are dropped when something newer replaced what they were for.
- Engine callbacks only post messages (`msg.rs`); so do the media-overlay events (`smtc.rs`).

## The window

Win32 with a custom frame (`frame.rs`): no system menu (DEC-015), the frame extended over the client area for Mica,
`WM_NCHITTEST` codes for the caption buttons so Windows offers snap layouts. One `RefCell<App>` is borrowed per
message; window operations that would re-enter are deferred (`win::defer`).

## Drawing

Two graphics devices (PLAN D5): the engine draws video into a composition swap chain on its device; the interface
draws with its own device into DirectComposition surfaces (`gfx.rs`), one per layer (`Layer`), redrawn only when
dirty. Layers are stacked by `Stack` with explicit neighbours. Animations run in the compositor (`Gfx::fade`,
`slide`, `scale`). High contrast maps every colour onto the system's (`gfx::mapped`).

`views.rs` lays out and draws each layer from a read-only `Ctx`; `ui.rs` holds tokens, glyphs, fonts, control ids
and the interaction state.

## State

`mf-core::state::reduce(state, event) -> effects` is pure and unit-tested; the app applies effects (opening,
resume notices, failures, the media overlay, taskbar, power requests). `settings.json` is read tolerantly and
written atomically (flushed to the disk before the rename); a save writes only what this window changed since it
last loaded or saved, over the file as it is now, so windows open side by side keep each other's changes (DEC-066).

## Windows integration

Single instance (`instance.rs`: mutex, message-only window, `WM_COPYDATA` hand-over carrying the launch's creation time, bursts grouped by launch time and folded into one queue, DEC-043, DEC-068);
media overlay (`smtc.rs`); taskbar buttons (`taskbar.rs`); file types per user (`platform.rs`, recorded and undone
exactly); updater (`updates.rs` over `mf_core::update`).

## Testing

`scripts\check.ps1` (fmt, clippy, tests, privacy scan) before every commit. `mfcheck corpus` runs every corpus row
through the oracles; `mfcheck ui run tests\ui` drives an off-screen, silent development instance through JSON cases
by posted input and its state dump (`--jobs N`: N cases at a time; those that measure run alone afterwards); `mfcheck fuzz` hammers the engine; `tools\measure\baselines.ps1` compares
start-up, CPU and memory with the mpv floor and VLC, all off-screen and silent (DEC-011, DEC-023). `scripts\gate.ps1`
runs a milestone's gates into a scoreboard entry. `scripts\update-drill.ps1` installs a build into a temporary folder
and updates it from `mfcheck update-host` (DEC-027); `scripts\test-installer.ps1` and `scripts\test-robustness.ps1`
cover the installer and the failure paths.

Development instances (`MEDIAFORM_DEV=<name>`) have their own folders and single-instance slot (screenshots go to
`screenshots` in their data folder) and never touch the registry or check for updates. Switches that only they honour:

| Switch | Effect |
|---|---|
| `MEDIAFORM_DEV_OFFSCREEN=1` | the window lives beyond every monitor and never takes focus (DEC-011) |
| `MEDIAFORM_DEV_AUDIO=1` | real audio output (off-screen instances are otherwise silent, DEC-023) |
| `MEDIAFORM_DEV_DPI`, `MEDIAFORM_DEV_HC` | a display scale; high-contrast colours |
| `MEDIAFORM_DEV_NO_UI=1` | no interface device (memory diagnosis, DEC-022) |
| `MEDIAFORM_DEV_ENGINE_LOG=<level>` | more of the engine's log |
| `MEDIAFORM_DEV_UPDATE_URL`, `MEDIAFORM_DEV_UPDATE_KEY` | the update drill's host (`http://127.0.0.1:<port>`) and public key |
| `MEDIAFORM_DEV_FORCE_WARP=1` | both D3D11 devices on WARP, as on a PC without a usable GPU |
| `MEDIAFORM_DEV_UI_HARDWARE=1` | the interface device on the GPU instead of WARP (comparison, DEC-034) |
| `MEDIAFORM_DEV_COMPACT=1` | every heap compacted before each state dump (memory diagnosis, DEC-041) |
| `MEDIAFORM_DEV_HANDOVER_DELAY_MS=<ms>` | a later launch waits this long before it hands over (case 38, DEC-043) |
| `MEDIAFORM_DEV_PANIC=1` | a panic shortly after start, to test the panic path |
| `--update-now` | check, download and install without a window (the drill) |

`MEDIAFORM_BUILD_VERSION` overrides `VERSION` at build time; only the drill's N+1 build uses it.
