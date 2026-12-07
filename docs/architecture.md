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
written atomically.

## Windows integration

Single instance (`instance.rs`: mutex, message-only window, `WM_COPYDATA` hand-over, bursts folded into one queue);
media overlay (`smtc.rs`); taskbar buttons (`taskbar.rs`); file types per user (`platform.rs`, recorded and undone
exactly); updater (`updates.rs` over `mf_core::update`).

## Testing

`scripts\check.ps1` (fmt, clippy, tests, privacy scan) before every commit. `mfcheck corpus` runs every corpus row
through the oracles; `mfcheck ui run tests\ui` drives an off-screen, silent development instance through JSON cases
by posted input and its state dump; `mfcheck fuzz` hammers the engine; `tools\measure\baselines.ps1` compares
start-up, CPU and memory with the mpv floor and VLC, all off-screen and silent (DEC-011, DEC-023).
