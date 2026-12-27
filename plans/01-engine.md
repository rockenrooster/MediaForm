# 01 — The playback engine

Part of [`PLAN.md`](../PLAN.md). Work packages: M0.2, M0.3, all of M1, M2.3, M5.2 (§10 here).

The engine is libmpv. MediaForm never decodes, synchronises or mixes anything itself. This subplan is the contract between MediaForm and the engine. **Where this file and the vendored headers or the manual disagree, the headers and the manual at the pinned commit win**; record the difference in `docs/decisions.md`.

## 1. Crates

| Crate | Contents | `unsafe` |
|---|---|---|
| `mf-engine` | `loader.rs` (find and load the DLL, resolve symbols), `sys.rs` (raw declarations), `handle.rs` (owned core handle, typed option/command/property calls, event iterator), `node.rs` (`mpv_node` ↔ a Rust `Node` enum), `render.rs` (render context for D3D11 and for the software backend) | Yes, and only here for anything mpv |
| `mf-core` | `player.rs` (session: options, observers, command API), `state.rs` (the reducer), `queue.rs`, `resume.rs`, `settings.rs`, `paths.rs`, `log.rs`, `update\` (M7) | Forbidden (`#![forbid(unsafe_code)]`) |

`mf-engine` takes raw pointers for the D3D11 device and texture (`*mut c_void`) so that it does not depend on the `windows` crate's COM types; `mf-app` and `mf-check` pass them in.

## 2. Getting and pinning the engine

### 2.1 `engine\engine.lock.json`

```json
{
  "name": "mpv-dev-lgpl-x86_64-20261207-git-afd386480c",
  "source": "zhongfly/mpv-winbuild",
  "urls": [
    "https://github.com/zhongfly/mpv-winbuild/releases/download/2026-12-07-afd386480c/mpv-dev-lgpl-x86_64-20261207-git-afd386480c.7z"
  ],
  "sha256": "9be6211ccbe3eb44a1debcfe88de46f02976b142b152a0c661cc42f9b551d6a0",
  "sizeBytes": 29387140,
  "mpvVersion": "v0.42.0-269-gafd386480",
  "mpvCommit": "afd386480c27e8556e9fdef503a9ca82ab754d4f",
  "dll": { "name": "libmpv-2.dll", "sizeBytes": 102654464, "sha256": "25d731c8be2539b2400207d3fa872fd5a36b4d5e9aa930cd2282de1f9c9e16b1" },
  "minClientApi": "2.7"
}
```

These values were measured on 2026-12-07 (`plans/00-research.md` §2). **The verified archive is already in `engine\cache\`** (placed there when the plan was written, with a `.gitignore` containing `*`), so M0.2 can run offline; keep it. If the cache is ever lost and the URL is gone, take the newest `mpv-dev-lgpl-x86_64-*` asset from the same project, record the new values and the reason in `docs/decisions.md`, and continue: at M0 nothing depends on the exact build. After M0.3 the build is frozen; changing it means a new lock entry and a full corpus run.

### 2.2 `scripts\fetch-engine.ps1`

Modelled on `..\MediaVerifier\scripts\Get-FfmpegBundle.ps1`:

1. If `engine\bin\.lock-sha256` equals the lock's `sha256`, do nothing.
2. Use `engine\cache\<name>.7z` if present, else download the first URL that answers. From M7.5 the first URL is MediaForm's own release mirror.
3. Verify size, then SHA-256. On any mismatch stop, extract nothing, and never try another source silently.
4. Extract with 7-Zip into a temporary folder, verify the DLL's size and hash, then replace `engine\bin\` in one move and write the marker.
5. Keep the archive in `engine\cache\` for good (nightlies are pruned upstream).

`engine\bin\` and `engine\cache\` are git-ignored. Downloaded archives are untrusted until verified: verify before extracting, and extract into an empty folder.

### 2.3 Headers

`engine\include\mpv\` holds `client.h`, `render.h`, `render_d3d11.h`, `stream_cb.h` from the mpv repository **at `mpvCommit`** (the prebuilt package omits `render_d3d11.h`; fetch all four from `https://raw.githubusercontent.com/mpv-player/mpv/<mpvCommit>/include/mpv/`). They are committed: they are small, permissively licensed (see each header's notice) and they are the source of truth for `sys.rs`.

### 2.4 Finding and loading the DLL at run time

Search order: `MEDIAFORM_ENGINE_DIR` (if set), then the folder of `MediaForm.exe`. In debug builds only, also `engine\bin` under the workspace root, so `cargo run` works. Never the current directory and never PATH.

- Load with `LoadLibraryExW(<full path>, NULL, LOAD_WITH_ALTERED_SEARCH_PATH)`.
- Resolve every symbol in §3 with `GetProcAddress` into one struct of function pointers. A missing symbol is a load failure naming the symbol.
- Check `mpv_client_api_version()`: major must equal 2 and minor must be ≥ 7.
- Failure produces `EngineError::{NotFound, LoadFailed(code), MissingSymbol(name), TooOld(found)}`; the app shows one plain sentence and a "Copy details" button, and exits cleanly. Never panic on a bad DLL.
- The loaded library is never unloaded.

## 3. FFI surface (`sys.rs`)

Transcribe from the vendored headers by hand. Keep the header's names. Every function is `extern "C"`.

| Group | Functions |
|---|---|
| Core | `mpv_client_api_version`, `mpv_error_string`, `mpv_free`, `mpv_create`, `mpv_initialize`, `mpv_terminate_destroy`, `mpv_free_node_contents` |
| Options | `mpv_set_option`, `mpv_set_option_string` |
| Commands | `mpv_command`, `mpv_command_node`, `mpv_command_async`, `mpv_command_node_async`, `mpv_abort_async_command` |
| Properties | `mpv_set_property`, `mpv_set_property_string`, `mpv_set_property_async`, `mpv_get_property`, `mpv_get_property_string`, `mpv_get_property_async`, `mpv_observe_property`, `mpv_unobserve_property` |
| Events | `mpv_wait_event`, `mpv_wakeup`, `mpv_set_wakeup_callback`, `mpv_request_log_messages`, `mpv_request_event`, `mpv_event_name` |
| Render | `mpv_render_context_create`, `mpv_render_context_set_parameter`, `mpv_render_context_get_info`, `mpv_render_context_set_update_callback`, `mpv_render_context_update`, `mpv_render_context_render`, `mpv_render_context_report_swap`, `mpv_render_context_free` |

Types to declare: `mpv_handle` and `mpv_render_context` (opaque), `mpv_format`, `mpv_node` with its union, `mpv_node_list`, `mpv_byte_array`, `mpv_event`, `mpv_event_id`, `mpv_event_property`, `mpv_event_log_message`, `mpv_event_start_file`, `mpv_event_end_file`, `mpv_end_file_reason`, `mpv_event_command`, `mpv_render_param`, `mpv_render_param_type`, `mpv_render_frame_info`, `mpv_d3d11_init_params`, `mpv_d3d11_fbo`, the error codes.

**Layout check.** There is no C compiler in the loop, so prove the declarations at run time. `mfcheck doctor` must: set and read back `user-data/mediaform/selftest` with a nested node (map → array → string, int64, double, flag); observe a property and read the resulting `mpv_event_property`; run `loadfile` on a missing path and read `mpv_event_end_file` (reason ERROR, a negative error code); request log messages and read one `mpv_event_log_message`. Any mismatch fails gate G0.2.

**Rules for the safe layer**

- Strings into mpv are UTF-8 with a terminating NUL (`CString`); paths are converted from `OsStr` to UTF-8, and a path that is not valid Unicode is an error shown to the user, not a panic.
- Memory mpv returns is freed with `mpv_free` (strings) or `mpv_free_node_contents` (nodes), exactly once. `mpv_event` data is valid only until the next `mpv_wait_event`: convert to owned Rust values immediately.
- Every `int` result is turned into `Result<_, MpvError>`; `MpvError` carries the code and `mpv_error_string`'s text. Never discard one: log it at least.
- `Handle` is `Send + Sync` (the client API is thread-safe). `RenderContext` is `Send` but not `Sync`.

## 4. Start-up options

Set with `mpv_set_option_string` between `mpv_create` and `mpv_initialize`, in this order, each result checked. An option the engine rejects is logged with its name and the error text; only the ones marked **must** abort start-up.

| Option | Value | Why |
|---|---|---|
| `config` | `no` | No user or system mpv config, input config or scripts (D9). **must** |
| `load-scripts` | `no` | Nothing is loaded from script folders. **must** |
| `osc`, `load-stats-overlay`, `load-commands`, `load-auto-profiles`, `load-select`, `load-context-menu`, `load-positioning` | `no` | The engine's own interface pieces stay off. If the engine was built without Lua some of these do not exist: tolerate "option not found". |
| `ytdl` | `no` | No link resolver; avoids probing for external programs at start. |
| `input-default-bindings`, `input-builtin-drag-and-drop`, `input-media-keys` | `no` | MediaForm owns input (D9). |
| `media-controls` | `no` | MediaForm implements SMTC itself (D12). |
| `terminal` | `no` | No console output. |
| `msg-level` | `all=warn` | Quiet; see §8 for logging. |
| `vo` | `libmpv` | Required by the render API. **must** |
| `hwdec` | `auto` (setting off → `no`) | GPU decoding where the engine considers it safe. |
| `idle` | `yes` | The core stays alive with nothing loaded. **must** |
| `keep-open` | `yes` | The last file of the queue stops on its last frame instead of unloading, so the window does not flash to empty and "replay" is possible. `always` (every item stops) while "Play the next file automatically" is off (DEC-063). |
| `force-window` | `no` | There is no engine window. |
| `autocreate-playlist` | `same` (setting off → `no`) | Folder siblings become the queue (D10). |
| `directory-filter-types` | `video,audio` | For a folder the engine opens itself (a tree too large to read in 2 s): its videos and music, never its pictures, archives or playlists (DEC-065, DEC-068). |
| `save-position-on-quit` | `no` | Only MediaForm writes resume entries, §7.4: with this on, the engine writes one of its own whenever a file is replaced, stopped or quit (DEC-069). |
| `resume-playback` | `yes` (setting off → `no`) | Files open at the entry kept for them. |
| `watch-later-dir` | `<data>\watch_later` | Resume positions live with our settings (D11). |
| `watch-later-options` | `start` | Only the position is remembered; volume, tracks and the rest come from settings. |
| `gpu-shader-cache-dir` | `<local data>\shader_cache` | Compiled shaders survive between runs; without a fixed folder the first frame of every run pays for shader compilation. |
| `audio-client-name` | `MediaForm` | The name in Windows' volume mixer. |
| `volume`, `mute` | from settings | |
| `volume-max` | `100` | A plain 0–100 slider. |
| `screenshot-dir`, `screenshot-format`, `screenshot-template` | `<Pictures>\MediaForm`, `png`, `%F-%wH.%wM.%wS.%wT` | Milliseconds: the engine refuses a name that exists, so frames of one second need their own (DEC-065). |
| `sub-auto` | `fuzzy` | Subtitle files named like the video are loaded. |
| `image-display-duration` | `inf` | An image stays until the user moves on. |
| `load-unsafe-playlists`, `use-filedir-conf` | `no` | Already the defaults; set explicitly because media folders are untrusted. |

After `mpv_initialize`: `mpv_request_log_messages("warn")`, register the wake-up callback, register the observers of §6.2, create the render context (§5), and only then issue the first `loadfile`.

`slang` and `alang` are left at the engine's defaults (it follows the system language). `video-sync` stays `audio`. Do not set renderer quality options: the engine's defaults are the product's defaults.

## 5. The video path (D5)

### 5.1 Objects and who owns them

| Object | Created by | Notes |
|---|---|---|
| D3D11 device | Render thread | Hardware adapter, feature level 11_0 or higher, flags `BGRA_SUPPORT | VIDEO_SUPPORT`. **Not** `SINGLETHREADED`. Used by the engine and the swap chain only; the interface has its own device (D7). |
| Render context | Render thread | `API_TYPE = "d3d11"`, `D3D11_INIT_PARAMS { device }`, `RENDERER = "gpu-next"`. `ADVANCED_CONTROL` is left off. |
| Composition swap chain | Render thread | `IDXGIFactory2::CreateSwapChainForComposition`: `B8G8R8A8_UNORM`, flip model, 2 buffers, alpha mode ignore, usage render-target output, size = the video area in physical pixels. |
| Video visual | UI thread | `SetContent(swap chain)`; the render thread hands the pointer over with a posted message. All DirectComposition calls stay on the UI thread. |

### 5.2 The render loop

```
events: update (set by the engine's update callback), resize, visibility, quit

loop:
    wait for any event
    if quit: break
    if size changed: release back-buffer references; ResizeBuffers(w, h); redraw = true
    flags = mpv_render_context_update(ctx)
    if (flags & MPV_RENDER_UPDATE_FRAME) or redraw:
        if hidden:   mpv_render_context_render(ctx, [SKIP_RENDERING = 1])     # keeps timing, no GPU work
        else:        tex = swapchain.GetBuffer(0)
                     mpv_render_context_render(ctx, [D3D11_FBO { tex }])
                     swapchain.Present(1, 0)
                     mpv_render_context_report_swap(ctx)
                     if this is the first frame since the video (re)started: post "video ready" to the UI thread
```

- The update callback does one thing: `SetEvent`. It must not call libmpv, lock, allocate or log.
- The render thread calls nothing from libmpv except `mpv_render_context_*`, and never waits on the UI thread. The UI thread never waits on the render thread except at shutdown.
- `mpv_render_context_render` blocks until the frame's display time by default; that is the engine's A/V synchronisation at work. Leave it.
- "Hidden" means minimised, or the video visual is not shown (audio view). The UI thread sets an atomic flag.
- Resize: the UI thread writes the new size into an atomic and sets the resize event; it does not wait. Until the new frame arrives the compositor shows the old buffer. M2.3 accepts a brief gap at the growing edge; M5.4 replaces it with a scale transform on the video visual (stretch, then snap when the resized frame is presented).
- Letterboxing, rotation, aspect and zoom are the engine's business: the swap chain always covers the whole video area and the engine draws black bars inside it.

### 5.3 Device loss

`Present` or `ResizeBuffers` returning `DXGI_ERROR_DEVICE_REMOVED` or `DEVICE_RESET`: free the render context, release the swap chain and device, create all three again, hand the new swap chain to the UI thread, then ask the core to restart video with `set vid auto` (if video does not return, reload the current file at the current position). Log it. The player must not crash or hang; a short black flash is acceptable. Exercised in M7.6.

### 5.4 Shutdown order

1. UI thread: stop accepting input; send `stop` (async).
2. Signal quit to the render thread and join it. Before exiting, the render thread calls `mpv_render_context_free`, then releases the swap chain and the device.
3. `mpv_terminate_destroy` (this one call is allowed to block; do it after the window is hidden).
4. Tear down the composition tree and the window.

Freeing the render context after the core, or destroying the core while the render thread is inside `render`, is undefined behaviour. `mfcheck fuzz` includes start/stop cycles to catch ordering mistakes.

### 5.5 Offscreen variant (`mfcheck`)

The same code with a plain `ID3D11Texture2D` render target instead of a swap chain, and no `Present`. After a render the test copies the texture to a staging texture and reads pixels (the picture oracle, `plans/04-quality.md` §3.3). This must be the same `render.rs` path the app uses, selected by a parameter, not a copy.

## 6. State model

### 6.1 `PlayerState` (owned by the UI thread, rebuilt only by `state::reduce`)

```
phase:        Starting | Idle | Loading | Playing | Paused | Ended | Failed(reason)
media:        path, title, kind (Video | Audio | Image), duration, seekable
position:     seconds (polled, §6.3), buffering, seeking
tracks:       audio[], subtitle[], video[]  (id, title, language, codec, channels, default, selected, external)
              current audio id, current subtitle id (or none), cover_only (video track is cover art)
chapters:     [(time, title)]
queue:        entries[(id, path, title)], index, loop_mode (Off | One | All), shuffled
audio:        volume 0–100, muted
speed:        f64
video:        display width/height, hwdec in use (text)
metadata:     title, artist, album (for the audio view and SMTC)
```

`reduce(state, EngineEvent) -> (state, [Effect])` is pure. Effects are things like "show toast", "save settings", "update SMTC". The app applies effects; tests assert on them.

### 6.2 Observed properties

Registered once with `mpv_observe_property`, each with its own id. Formats: flag for booleans, double or int64 for numbers, node for structures, string otherwise.

`pause`, `idle-active`, `core-idle`, `eof-reached`, `seeking`, `paused-for-cache`, `seekable`, `duration`, `media-title`, `path`, `metadata`, `track-list`, `chapter-list`, `playlist`, `playlist-pos`, `volume`, `mute`, `speed`, `aid`, `sid`, `vid`, `loop-file`, `loop-playlist`, `shuffle`, `dwidth`, `dheight`, `hwdec-current`, `vo-configured`, `current-tracks/video/albumart`.

Events handled: `START_FILE`, `FILE_LOADED`, `END_FILE` (reason and error), `PLAYBACK_RESTART`, `VIDEO_RECONFIG`, `PROPERTY_CHANGE`, `GET_PROPERTY_REPLY`, `COMMAND_REPLY`, `LOG_MESSAGE`, `SHUTDOWN`, `QUEUE_OVERFLOW` (log it; then re-read every observed property).

The event pump: the wake-up callback posts one `WM_APP` message to the main window (coalesced with an atomic "posted" flag); the UI thread then calls `mpv_wait_event(handle, 0)` until it returns `NONE`. The callback itself does nothing else.

### 6.3 Position

`time-pos` is **not** observed: it changes every frame and would wake the UI thread sixty times a second for nothing. While something on screen shows the position (transport bar visible, mini player hover, audio view) a 100 ms timer requests it with `mpv_get_property_async`; while playback runs and nothing shows it (bars hidden over video, the window minimised) it is requested once a second, because the resume policy, previous and SMTC read it then (DEC-064); while paused, not at all. Each change of rate also requests it at once. SMTC's timeline is updated every 5 s and on seek and pause.

### 6.4 No blocking calls (D8)

In `mf-core`, the synchronous wrappers (`set_option`, `get_property`, `command`) are visible only to the start-up and shutdown modules and to `mf-check`. The API the app sees is asynchronous. A debug assertion fires if a synchronous call is made on the UI thread after start-up (the UI thread registers its id). Gate G1.4.

## 7. Commands and queue rules

### 7.1 Opening

| Action | Engine command |
|---|---|
| Open one file (command line, dialog, double-click, drop of one file) | `loadfile <path> replace -1 directory-mode=ignore`. With `autocreate-playlist=same` the engine queues the folder's files of the same kind; without the option it would queue the folder's sub-folders too (DEC-068). Playback starts at the opened file. |
| Open several files, or a burst of launches (`plans/03-platform-release.md` §1) | First: `loadfile <p0> replace` with `autocreate-playlist` forced to `no` for this load (a per-file option in `loadfile`'s options argument; if the engine does not honour it per file, set the property to `no` before the load and restore it after `FILE_LOADED`); the rest: `loadfile <pN> append`. A burst is folded in around the file that plays (`playlist-clear` keeps it); if that one has not loaded yet it is asked for again alone, because the engine would add its folder's files only then (DEC-069). The queue is exactly what was opened, in natural order of path. G1.3 tests this. |
| Open a folder | MediaForm reads the tree on a worker (`filetypes::expand`: videos and music, each folder's own files first, hidden folders left out, at most 2 s and 10,000 files, the rest as folders for the engine) and hands it over as one list: `loadlist file://<list> replace`, which starts at the file with a saved position. The list file is deleted when the engine answers. A tree of photos and nothing else to play opens in the photo view. More than 32 chosen files go the same way after the first (DEC-068). |
| Drop while playing | Same as open (replace). Holding Shift appends: `loadfile <p> append`. |
| Files of several kinds together | Sorted in one place, however they come (`filetypes::Opening::sort`, DEC-069): with media among them the media plays and photos are left out; without media, photos open in the photo view. |
| Subtitles (`.srt`, `.ass`, `.ssa`, `.sub`, `.vtt`, `.sup`, `.idx`) | `sub-add <path> cached`, which shows a file that is loaded already (by its name) instead of adding it twice; several one after the other, and the first shown. With just one video in the set they are added to it once it has loaded, and to no other file; with more than one, `sub-auto` finds each its own by name. Alone they join the video that is open or on its way; without one, a message says "Open a video first, then its subtitles", and what plays goes on. |

Paths are passed as absolute paths, in the form the engine reports them back (`paths::plain`: backslashes, no `\\?\` unless the path is too long without it). A second instance resolves relative paths against **its own** current directory before forwarding.

### 7.2 Transport

| Action | Command |
|---|---|
| Play/pause | `set pause yes|no` (toggle from state, not `cycle`, so repeated clicks cannot desynchronise) |
| Replay at end | `seek 0 absolute` then `set pause no`; after the last item of a queue of several, `playlist-play-index 0` (DEC-063) |
| Step back / forward | `seek -10 relative` / `seek 30 relative`; arrow keys `seek ±5 relative` |
| Seek bar click and drag | While dragging: `seek <t> absolute+keyframes`, **coalesced**: at most one seek outstanding; remember only the newest target and send it when `PLAYBACK_RESTART` arrives. On release: one `seek <t> absolute` (exact). |
| Frame step | `frame-step` / `frame-back-step` |
| Previous / next | `playlist-prev` / `playlist-next`. Previous within the first 3 s goes to the previous item; later it restarts the current one (`seek 0 absolute`). At the ends without looping: a toast, no wrap. |
| Chapter | `add chapter ±1` |
| Volume, mute, speed | `set volume <0–100>`, `set mute yes|no`, `set speed <x>` (steps 0.25, 0.5, 0.75, 1, 1.25, 1.5, 2, 3, 4) |
| Loop | Off: `loop-file=no`, `loop-playlist=no`. One: `loop-file=inf`. All: `loop-playlist=inf`. |
| Shuffle | `playlist-shuffle` / `playlist-unshuffle` |
| Tracks | `set aid <id>`, `set sid <id|no>` |
| Screenshot | `screenshot video` (the frame without subtitles or interface) |

### 7.3 End of file and errors

- `END_FILE` with reason EOF on the last entry: `keep-open` holds the last frame; `eof-reached` becomes true → phase `Ended` (the play button becomes replay).
- Reason ERROR: phase `Failed` with a message from §8; if the queue has a next entry, show the message as a toast and move on after 2 s; never loop on a queue where every entry fails (stop after one full pass of failures).
- Reason STOP or QUIT: no message.

### 7.4 Resume

- The engine opens a file at the position its entry in `watch_later\` names, and deletes the entry once the file has loaded. MediaForm alone writes entries (`write-watch-later-config`; DEC-021, DEC-069).
- The policy (`mf_core::resume`): only files of 5 minutes or more, and only past their first 60 s and before their last. Every way of leaving a file asks it once: another open or hand-over, a folder's list, next and previous, a row of the queue, removing the playing row, photos, the media overlay's and the taskbar's buttons, closing the window, Windows ending the session. It writes the entry, or deletes it when the position is not worth one.
- So that a crash or a power cut costs a minute at most, the entry is also written while the file plays: as soon as its position is worth it, when playback pauses, and once a minute. It is deleted when the position no longer is (started over, or into the last minute), and when the file has played to its end and the queue moves on by itself.
- Closing and the end of the session write before they return, and ask the engine itself for the position. A file that is still loading has no position yet: its entry stays.
- After a resumed load (position > 0 at `FILE_LOADED` and a resume file existed), show "Resumed from 12:34 · Start over"; "Start over" is `seek 0 absolute`.
- The setting "Remember where I stopped" turns all of this off and clears `watch_later\`.

## 8. Errors and logging

- `mpv_request_log_messages("warn")`. Log messages arrive as events; write them to `logs\mediaform.log` with the engine's prefix. Two files of 2 MB, rotated. File paths appear in logs; logs never leave the PC and the diagnostics copy (Settings → About → Copy details) contains versions and counters only, no paths.
- User-facing failure text, mapped from the `END_FILE` error code and the last error-level log line: file not found; cannot be opened (permissions, in use); not a media file or damaged; nothing playable inside (no audio or video the engine can decode); audio device could not be opened. Each is one plain sentence with the file name. The raw engine text is in the log, not on screen.
- `mfcheck doctor` prints: engine version, `mpv-configuration`, the enabled-feature list (request log level `v` during initialisation and capture the "List of enabled features" line), `ffmpeg-version`, `libass-version`, client API version, adapter name, the render backend and renderer in use, the decoders offered for hardware decoding, and the timing breakdown: DLL load, `mpv_create`, option set, `mpv_initialize`, device creation, render-context creation, first frame of a test clip with a cold and a warm shader cache.

## 9. The fallback ladder for D5

Run in M0.3 only as far as needed. Each step keeps the interface layer and everything in `mf-core` unchanged; only `mf-app\video.rs` and `mf-engine\render.rs` differ.

| | Video layer | Take it when | Costs and cautions |
|---|---|---|---|
| **D5** | Render API, D3D11 backend, `gpu-next`, our composition swap chain | default | — |
| **F1** | Same, with `RENDERER = "gpu"` | `gpu-next` fails to initialise, crashes, or drops frames where `gpu` does not | The older renderer; still GPU decoding without copy-back. |
| **F2** | The engine's own composition swap chain: `vo=gpu-next`, `gpu-context=d3d11`, `d3d11-output-mode=composition`, `d3d11-composition-size=WxH`; read `display-swapchain` and set it as the video visual's content | The render API path is unusable in both renderers | No render thread of ours. The property is a raw pointer with no reference added and it changes whenever the VO is recreated: `AddRef` immediately, re-read on `VIDEO_RECONFIG` and when `vo-configured` changes, and never touch it after `vo-configured` goes false. Resize by setting `d3d11-composition-size`. The offscreen test path is lost: the picture oracle would have to capture the window instead. |
| **F3** | An engine-owned child window: a child `HWND` of ours passed as `wid`, with the composition target created `topmost` so the interface sits above it | F2 also fails | The most travelled path in other players. The engine's window lives on another thread; it disables itself so input reaches us. Live resize shows more lag. Mica cannot show through where the child window is. |

If all four fail, stop and ask (PLAN §0 rule 13). Record the chosen rung, the evidence, and the numbers in `docs/decisions.md` and `docs/engine.md`.

## 10. The thumbnail engine (M5.2)

A second core in the same process, created the first time the seek bar is hovered over a local video file and destroyed 5 s after the pointer leaves the bar or when the file changes.

- Options: everything in §4 that disables features, plus `vo=libmpv`, `hwdec=no`, `aid=no`, `sid=no`, `pause=yes`, `hr-seek=no`, `cache=no`, `demuxer-readahead-secs=0`, `vd-lavc-skipframe=nonkey`, `vd-lavc-fast=yes`, `sws-fast=yes`, `audio-display=no`, `autocreate-playlist=no`, `save-position-on-quit=no`, `resume-playback=no`.
- Render context: `API_TYPE = "sw"`. Per render: `SW_SIZE` (240 logical px wide scaled for DPI, height from the video's aspect, both even), `SW_FORMAT = "bgr0"`, `SW_STRIDE` (a multiple of 64), `SW_POINTER` (a 64-byte-aligned buffer owned by the worker).
- Protocol: the UI thread writes the newest hover time into an atomic and signals the worker. The worker sends `seek <t> absolute+keyframes` (coalesced exactly like §7.2), waits for the update callback, renders, and posts the pixel buffer to the UI thread, which copies it into a Direct2D bitmap for the tooltip. Requests are never queued: only the newest matters.
- Budget: `plans/04-quality.md` §7. If reading the software render target proves too slow or unreliable in the M5.2 spike, the fallback keeps the same core and context but calls `mpv_render_context_render` with `SKIP_RENDERING` (so frames are consumed) and takes the picture with `screenshot-raw video bgr0` (a node with `w`, `h`, `stride`, `data`), scaled by Direct2D. Record which was used.
- Not for audio files, images, or files where `seekable` is false.

## 11. Pitfalls checklist

1. Render context created before the first `loadfile`; freed before `mpv_terminate_destroy`; one per core.
2. Nothing but `SetEvent` / `PostMessage` inside the engine's two callbacks.
3. The render thread calls only `mpv_render_context_*`.
4. The video device is not created single-threaded and is not used by anything of ours while `render` runs.
5. The render target is not an sRGB format and has the render-target bind flag (a swap-chain back buffer does).
6. Release every reference to the back buffer before `ResizeBuffers`.
7. `mpv_event` payloads are copied before the next `mpv_wait_event`.
8. Node and string results are freed once, with the right function.
9. Options that do not exist in a given engine build are tolerated and logged, except the **must** ones.
10. Paths go in as absolute UTF-8; long paths work because the manifest declares long-path awareness (test it: the corpus has a 300-character path).
11. A queue overflow event means property changes were lost: re-read everything.
12. Do not call `cycle pause` from two places; set explicit values from state.
13. Do not keep `time-pos` observed "for convenience".

## 12. Tests owned by this subplan

- Unit: node round-trips; error mapping; the reducer against recorded traces (`tests\traces\*.json`, recorded once from the real engine by `mfcheck record`); queue and resume policy tables.
- Engine-backed (need `engine\bin`, marked so `check.ps1` skips them when the engine is absent and says so loudly): doctor's layout check; load-play-seek-end on three corpus files; start/stop fifty times; open-while-loading; the thumbnail protocol against a keyframe-sparse file.
- The corpus and fuzz suites and their gates are in `plans/04-quality.md`.
