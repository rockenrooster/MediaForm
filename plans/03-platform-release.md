# 03 — Windows integration, build, engine build, release

Part of [`PLAN.md`](../PLAN.md). Work packages: M0.1 (build files), all of M4, M6 and M7.

MediaForm is public: everything here assumes strangers will download the result. Nothing is pushed, published or uploaded without the owner's approval at that moment (PLAN §0 rule 10, §7 O9).

## 1. Single instance (M4.1)

- A named mutex `Local\MediaForm.Instance` (with `.<name>` appended for a development instance) decides who is first. The check happens before anything else is loaded.
- The first instance creates a message-only window (class `MediaForm.Ipc`) **before** its main window, engine or graphics, so a second launch a few milliseconds later can find it. The second instance retries `FindWindowExW(HWND_MESSAGE, …)` every 20 ms for up to 2 s; if it never appears, it runs as an independent instance.
- Hand-over: the second instance turns its arguments into absolute paths (relative ones against its own current directory), calls `AllowSetForegroundWindow(<first pid>)`, and sends one `WM_COPYDATA`: `dwData` = a fixed magic number, data = a flags word followed by the UTF-16 paths, each NUL-terminated, then an empty string. Then it exits with code 0. **This path must not load the engine, Direct3D, Direct2D or COM** (they are delay-loaded, §5.2) and has its own budget (`plans/04-quality.md` §7).
- The receiver validates before use: correct magic, size under 1 MB, well-formed UTF-16, every path absolute. Anything else is ignored and logged.
- **Bursts.** Selecting twenty files in Explorer and pressing Enter starts twenty processes. The receiver collects paths whose launches started within 1.5 s of the first or 1 s of the last (DEC-043, DEC-068), and 250 ms after the latest arrival opens them as one set (`plans/01-engine.md` §7.1). The process that became the first instance has already started playing its own file; when a burst follows, it runs `playlist-clear` (which keeps the playing entry and drops the folder siblings the engine queued) and appends the rest in natural path order. If its engine is still starting, the set waits for it; if its file has not loaded yet, that file is asked for again without its folder, because the engine adds the folder only when it opens the file (DEC-069).
- A single forwarded path replaces what is playing; with the `--append` flag it is added to the queue.
- The window is restored if minimised and brought to the foreground.
- **Closing.** Stopping the engine takes up to a second or two, and a file handed over meanwhile would be lost. A window that closes takes nothing in any more, saves, and then gives its slot up (the message-only window and the mutex) before it stops its engine. A launch that waits lets go of its own handle on the mutex each time it asks, so it notices: the first to ask becomes the instance, and the others hand over to it. A file taken in just before the close, but not opened yet, opens in a new instance; not while an installer replaces the program, when it goes to the top of the recent files (DEC-069).
- Setting "Open files in the window that is already open" off: no mutex check; every launch is its own instance.
- No argument and an instance exists: just activate it.

## 2. Media keys and the Windows media overlay (M4.2)

Implemented with the `windows` crate (PLAN D12); `osdep/win32/smtc.cpp` in the mpv repository is a good reference for which engine properties feed which field.

- Created lazily on the first loaded file, never on the start-up path. `ISystemMediaTransportControlsInterop::GetForWindow(<main window>)`.
- Enabled buttons follow state: play, pause, stop always; next and previous when the queue or chapters allow.
- `PlaybackStatus`: Playing, Paused, Stopped (ended), Closed (idle).
- `DisplayUpdater`: type Music or Video; title, artist, album title; thumbnail from the file's shell thumbnail (`StorageFile.GetThumbnailAsync`, 240) fetched on a task thread. Call `Update()` once per change set.
- Timeline properties on load, on seek, on pause and every 5 s while playing; position-change requests seek.
- Events (`ButtonPressed` and the others) arrive on thread-pool threads: post a message to the UI thread and do nothing else there.
- Identity: `SetCurrentProcessExplicitAppUserModelID("MediaForm.App")` early. The overlay shows the app's name and icon when a Start-menu shortcut carries the same id (the installer creates it) or the registration of §4 has run; a bare portable copy may show a generic name, which is acceptable and documented.
- Probe for the gate: `mfcheck smtc-probe` uses `GlobalSystemMediaTransportControlsSessionManager` to find MediaForm's session, read its title, artist and status, and send it pause and play.

## 3. Taskbar (M4.3)

- After the `TaskbarButtonCreated` message: `ITaskbarList3::ThumbBarAddButtons` with previous, play/pause and next. Icons are the interface's own glyphs rendered into 32-bit icons at the small-icon size for the current DPI. Update on state change; clicks arrive as `WM_COMMAND` with `THBN_CLICKED`.
- `SHAddToRecentDocs` for every file the user opens (not for folder siblings queued automatically). With the file types registered, Windows then offers "Recent" in the taskbar jump list without any jump-list code.
- No progress bar on the taskbar button in version 1.

## 4. File types (M4.4)

### 4.1 One table

`mf-core\filetypes.rs` holds one table of extensions with their kind. Registration, the Open dialog's filter, drag-and-drop classification and the "same kind" wording all read it.

- Video (start from): `mp4 m4v mkv webm mov avi wmv asf flv f4v mpg mpeg m1v m2v vob ts m2ts mts mxf ogv ogm 3gp 3g2 divx rm rmvb dv nut wtv`
- Audio (start from): `mp3 m4a m4b aac flac wav ogg oga opus wma ape wv mka ac3 eac3 dts mlp tta tak mpc aiff aif amr au caf dsf dff spx ra mp2`
- Subtitle files are recognised for dropping (`plans/01-engine.md` §7.1) and never registered. Playlists open when dropped and are not registered in version 1. Images: `plans/05-photos.md` §4 (registered since M9, DEC-057).
- Every extension in the table must have at least one passing corpus row or be listed in `tools\corpus\unverified-extensions.md` with the reason (no encoder available to make a sample).

### 4.2 What registration writes (HKCU only)

One list of (key, value, data) entries drives **both** registering and removing, so removal deletes exactly what registration wrote and nothing else.

| Key under `HKCU\Software` | Content |
|---|---|
| `Classes\MediaForm.Video`, `Classes\MediaForm.Audio` | Friendly type name; `DefaultIcon`; `shell\open\command` = `"<exe>" "%1"`; `shell\enqueue` ("Add to MediaForm queue") = `"<exe>" --append "%1"` |
| `Classes\Applications\MediaForm.exe` | `FriendlyAppName`; `shell\open\command`; `SupportedTypes\.<ext>` for every extension |
| `Classes\.<ext>\OpenWithProgids` | A value named after the matching identifier |
| `MediaForm\Capabilities` | `ApplicationName`, `ApplicationDescription`, `FileAssociations\.<ext>` = identifier |
| `RegisteredApplications` | `MediaForm` = `Software\MediaForm\Capabilities` |
| `Microsoft\Windows\CurrentVersion\App Paths\MediaForm.exe` | The exe path |
| `Classes\AppUserModelId\MediaForm.App` | `DisplayName` (and an icon reference if the overlay needs one: verify) |
| `MediaForm` | `RegisteredExe`, `RegisteredVersion` (the marker) |

Then `SHChangeNotify(SHCNE_ASSOCCHANGED, …)`.

- **Never** write under `Explorer\FileExts\.<ext>\UserChoice`, and never try to make MediaForm the default by any other route. After registering, Settings offers "Choose defaults in Windows Settings", which opens `ms-settings:defaultapps?registeredAppUser=MediaForm` (plain `ms-settings:defaultapps` if that fails).
- Command line: `MediaForm.exe --register` and `--unregister` do this without a window and return an exit code. The installer and the Settings buttons both use them.
- Self-repair: after the first frame, on a task thread, if the marker names a different exe path than the one running (a portable copy was moved) and this is not a development instance, register again quietly.
- Development instances never register.
- Gate G4.3 checks the round trip by exporting the touched keys before and after.

## 5. Build

### 5.1 Workspace files (M0.1)

As in `..\FastTaskMgr\rust\`, at the repository root:

```toml
# Cargo.toml
[workspace]
resolver = "3"
members = ["crates/mf-engine", "crates/mf-core", "crates/mf-app", "crates/mf-check"]

[workspace.package]
edition = "2024"
publish = false

[workspace.dependencies]
serde = { version = "1", features = ["derive"] }
serde_json = "1"
windows = "0.101"          # features are listed per crate, only what is used

[profile.release]
opt-level = "s"            # starting point; M5.6 measures "s" against 3 and records the choice
lto = "fat"
codegen-units = 1
panic = "abort"
strip = true
debug = false

[profile.dev]
panic = "abort"
```

`.cargo\config.toml`: the static C runtime for `x86_64-pc-windows-msvc` (`-C target-feature=+crt-static`). `rust-toolchain.toml`: channel `1.96.0`, target `x86_64-pc-windows-msvc`. `VERSION`: one line, `0.1.0.0`, LF ending; package versions stay `0.0.0` and `build.rs` reads `VERSION`.

Cargo and rustup read their config from the **current directory**: run every cargo command from the repository root.

### 5.2 `crates\mf-app\build.rs` and manifest

Follow the owner's pattern (`build-and-release.md` in the `csharp-to-rust` skill; FastTaskMgr's `ftm-app\build.rs`): embed the icon and a `VERSIONINFO` block from `VERSION`; embed `app.manifest` (common controls 6, `asInvoker`, Windows 10/11 compatibility id, `PerMonitorV2`, long-path aware); export `APP_VERSION`.

**Delay-load every DLL the forwarding path and the first moments do not need**, so a second launch that only hands over a path loads almost nothing: start with `d3d11`, `dxgi`, `d2d1`, `dwrite`, `dcomp`, `dwmapi`, `uxtheme`, `windowscodecs`, `shell32`, `shlwapi`, `ole32`, `oleaut32`, `combase`, `propsys`, `advapi32`, `bcrypt`, `crypt32`, `winhttp`, `powrprof`, `version`. Check the exe's real import table and adjust; `mfcheck doctor --imports <exe>` lists which DLLs are loaded at process start and which are delayed.

### 5.3 Command-line surface of `MediaForm.exe`

`MediaForm.exe [--append] [paths…]`, `--version`, `--self-check`, `--register`, `--unregister`, `--thumbnail <file> <size>` (for `mf_thumbs.dll`, DEC-072), and for development instances only `--gallery`, `--dump`. The switches that print attach to the parent console. Unknown switches starting with `--` are an error with exit code 2; everything else is a path, including names that begin with a single dash.

`--self-check` prints `ok` or `FAIL` per named check and exits non-zero on any failure: data folders writable; settings round trip; engine found, loads, version accepted; D3D11 device (hardware, else WARP, reported); render context creation; composition device; text and icon fonts present.

### 5.4 Scripts

| Script | Does |
|---|---|
| `scripts\check.ps1` | `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `privacy-scan.ps1` on tracked files. Says loudly when engine-backed tests were skipped because `engine\bin` is missing. Run before every commit. |
| `scripts\gate.ps1 <Mn>` | Runs a milestone's gates in order and writes a scoreboard entry (`plans/04-quality.md` §2). |
| `scripts\dev.ps1` | Builds and runs a development instance (`MEDIAFORM_DEV=dev`). |
| `scripts\fetch-engine.ps1` | `plans/01-engine.md` §2.2. |
| `scripts\build.ps1` | §5.5. |
| `scripts\privacy-scan.ps1` | §5.6. |

### 5.5 `scripts\build.ps1` → `dist\win-x64\`

1. Read `VERSION` (increment the fourth part unless `-NoIncrement`; CI passes `-Version` from the tag).
2. `fetch-engine.ps1`; `cargo build --release --locked -p mf-app`.
3. Refuse an exe that imports the C runtime dynamically (search the exe for `vcruntime` and `api-ms-win-crt-`), as FastTaskMgr's script does.
4. Run `MediaForm.exe --self-check` and `--version`.
5. Assemble a clean folder:

```
dist\win-x64\
  MediaForm.exe
  libmpv-2.dll
  LICENSE.txt
  THIRD-PARTY-NOTICES.md
  engine\                 engine.json and the engine's licence texts
  build-info.json         { "version", "commit", "date", "engine": { "name", "sha256" } }
```

No `.pdb`, `.obj`, logs or caches. `mfcheck.exe` and `tools\` stay out.

6. `-Zip`: `artifacts\MediaForm-<version>-windows-x64.zip`. `-Installer`: §7. `-Sign`: the update manifest and signature (§8). Each artifact gets a `.sha256` file.

### 5.6 Privacy scan

`scripts\privacy-scan.ps1` builds its patterns **at run time from the environment** (the current user name, the user-profile path, the computer name), so the patterns themselves never appear in the repository, and adds: e-mail-like strings (with a small allowlist file for addresses that are meant to be public) and absolute paths under any `\Users\` folder.

- Default: scans every tracked and staged file (`git ls-files`).
- `-Binaries <dir>`: scans files as ASCII and UTF-16LE.
- Compiled Rust embeds source paths in panic messages. Remove them from release builds with Cargo's `trim-paths` profile setting if the pinned toolchain has it stable, otherwise with `--remap-path-prefix` (passed through `cargo --config` so the static-CRT flag is not lost). CI-built binaries carry only runner paths (PLAN D21); the scan runs there too.
- Owner media file names: test tools write them only under `scoreboard\local\`. The scan cannot know them, so the rule is structural: no tool writes a path outside the repository into a tracked file.

## 6. The engine build (M6)

Why: the prebuilt is a third party's nightly carrying far more than a player needs; MediaForm's public releases should ship an engine whose sources, build commands and licences are known and published. The model is MediaVerifier's FFmpeg bundle: read `..\MediaVerifier\plans\17-bundled-ffmpeg.md` and `..\MediaVerifier\deps\ffmpeg\` first and copy their shape.

### 6.1 Recipe (`engine\build\`)

A shell script run inside a pinned public container image that already contains a MinGW-w64 cross toolchain (start with the image MediaVerifier uses; pin it by digest in the lock). It builds, statically, in this order:

1. **FFmpeg** at a pinned release tag, LGPL-2.1 (no `--enable-gpl`, `--enable-version3` or `--enable-nonfree`): `--disable-autodetect --disable-network --disable-everything --disable-programs --disable-doc --disable-avdevice --enable-static --disable-shared`, then every decoder, demuxer, parser and bitstream filter; the D3D11VA and DXVA2 hardware accelerators; protocol `file` only; encoders `png` and `mjpeg` (screenshots); the few filters the engine itself inserts (deinterlacing, scaling, format conversion, rotation and flipping, resampling); zlib and dav1d as the only external libraries (software AV1 needs dav1d).
2. **libplacebo** with the Direct3D 11 backend and shaderc/SPIRV-Cross, without Vulkan, OpenGL and demos (the versions mpv requires: check `meson.build` at the pinned commit).
3. **libass** with its FreeType, FriBidi and HarfBuzz dependencies (DirectWrite provides fonts on Windows; no fontconfig).
4. **mpv** at the pinned commit: libmpv only, no command-line player, `gpl` off, Direct3D 11 and WASAPI on; Lua, JavaScript, Vulkan, OpenGL, discs, archives, libcurl, rubberband, lcms2, VapourSynth, the built-in media controls and every other optional feature off. Take the exact option names from `meson.options` at the pinned commit.

Rules: every source is fetched by tag or commit and checked against a recorded SHA-256; the configure and meson command lines are written into `engine.json`; nothing is auto-detected from the image beyond what the recipe names.

A container runtime is needed. The reference machine has WSL but no Docker or Podman on PATH: check inside WSL first; ask the owner before installing one; or do the repository step of M7.5 first and iterate through the workflow.

### 6.2 Output and publishing

- `mediaform-engine-<mpv version>-mf<n>-win64.zip`: `libmpv-2.dll`, `engine.json` (component versions and commits, command lines, file hashes, image digest), `LICENSE.LGPL-2.1.txt`, `THIRD-PARTY.txt` (every linked library with its licence text).
- `mediaform-engine-<mpv version>-mf<n>-sources.zip`: the exact source archives and `engine\build\` as used.
- Workflow `.github\workflows\engine.yml`, started by hand: build in the pinned image; verify on a Windows runner (`mfcheck doctor`, then the corpus in software decoding; hosted runners have no GPU, so hardware rows run on the reference machine); publish both archives as release `engine-<mpv version>-mf<n>` with `--latest=false`; open a pull request (or print the values) updating `engine\engine.lock.json`.
- `fetch-engine.ps1` then reads MediaForm's own release. The prebuilt remains available as a second lock file for comparison runs only.

### 6.3 What is knowingly dropped

`engine\dropped.md` lists everything the prebuilt could do that the own build cannot, each with a reason: network protocols, disc navigation, archives, tracker and game-music formats that need extra libraries, teletext and ARIB captions, ICC colour management, the statistics overlay. The owner reads the list before G6.2 is declared passed; any corpus row that stops passing must be on it.

### 6.4 Licence audit (gate G6.4)

- The engine's enabled-feature list contains no `gpl`. FFmpeg's recorded configure line contains none of `--enable-gpl`, `--enable-version3`, `--enable-nonfree`.
- `THIRD-PARTY.txt` names every library that `engine.json` says was linked, with licence text.
- The sources archive rebuilds the same file list with the same configuration in a second run.

## 7. Installer (M7.2)

`installer\MediaForm.iss` for Inno Setup 6 (`%LOCALAPPDATA%\Programs\Inno Setup 6\ISCC.exe`; `build.ps1` locates it), modelled on `..\FastTaskMgr\installer\FastTaskMgrRust.iss` with these differences:

- A fixed `AppId` GUID, generated once, recorded in `docs/decisions.md`, never changed.
- **Per user:** `PrivilegesRequired=lowest`, `DefaultDirName={localappdata}\Programs\MediaForm`. No elevation prompt, so silent updates are silent.
- Installs the whole of `dist\win-x64\`. `Compression=lzma2/ultra64`, `SolidCompression=yes`.
- Start-menu shortcut carrying `AppUserModelID: "MediaForm.App"`; optional desktop shortcut task (unchecked).
- A task, checked by default: "Make MediaForm available for media files (you choose the defaults in Windows Settings)" → `[Run]` `MediaForm.exe --register` hidden.
- `CloseApplications=yes`; the `[Run]` pair that relaunches after interactive and after silent installs, as FastTaskMgr does.
- `[UninstallRun]` `MediaForm.exe --unregister`. Uninstall removes the program folder only; `%APPDATA%\MediaForm` stays (say so on the last page).
- Output `artifacts\MediaForm-Setup.exe`.

## 8. Updater (M7.3)

**Specification:** the owner's `..\FastTaskMgr\updater.md`. Follow it section by section: the state model, the check logic, the manifest validation list, the download and install flow, the error wording, "what not to change". **Reference implementation:** `..\FastTaskMgr\rust\crates\ftm-core\src\update\` and its tests `tests\update_trust.rs`: port them into `mf-core\src\update\`. Differences for MediaForm are listed here and nowhere else.

| | FastTaskMgr Rust | MediaForm |
|---|---|---|
| Repository | `rockenrooster/FastTaskMgr` | `rockenrooster/MediaForm` |
| Channel | Tags `rust-v…`, never marked latest; looks up recent tags | The repository's latest release, tags `vX.Y.Z.W`. Engine releases (`engine-…`) are published with `--latest=false`, and any release whose tag is not a four-part version is ignored. |
| Assets | `FastTaskMgrRust-Setup.exe` and its manifest and signature | `MediaForm-Setup.exe`, `MediaForm-Setup.exe.manifest.json`, `MediaForm-Setup.exe.manifest.sig` |
| Check | Asks the releases API, then fetches the assets it lists | Fetches the manifest and its signature from `github.com/rockenrooster/MediaForm/releases/latest/download/`, no API: anonymous API calls are limited to 60 an hour per address and every start checks (DEC-053, DEC-066). Only the signed manifest names the release; the release page link is made from its tag. |
| Signature | RSA SHA-256 PKCS#1 v1.5, verified with Windows CNG | The same algorithm with **MediaForm's own key** (§9) |
| Install scope | Machine-wide, elevated | Per user, no elevation |
| After the update | Relaunch | Relaunch and continue: before starting the installer, write `updates\continue.json` (path, position, paused); the next start consumes and deletes it |

Behaviour:

- One lazy check 5 s after the first frame or the empty view, at most once in 24 hours (time stamp in settings), plus "Check now". Never on the start-up path. Duplicate checks share the one in flight.
- Fail closed: a newer release with a missing, malformed or wrongly signed manifest shows a sentence in Settings and enables nothing.
- Nothing is downloaded or installed without the user's click. An available update shows a small dot on the "more" button and a row in Settings.
- Download to `%APPDATA%\MediaForm\updates\MediaForm-Setup.exe.download`, hashing while streaming; verify size and SHA-256; rename; verify again before running `/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /CLOSEAPPLICATIONS`; exit. The next start deletes the installer, and a download that was cut off; if the installer still runs then, the start after that does (DEC-069).
- Never offers a downgrade.
- Stands down: a development instance (unless `MEDIAFORM_DEV_UPDATE_URL` points it at the drill's local host); the setting "Check automatically" off (the button still works). A portable copy checks and offers "Install MediaForm" (`CanInstall`), as `updater.md` describes.
- The request carries a `User-Agent` of `MediaForm/<version>` and nothing else about the user or machine.

Tests: the ported trust tests (valid manifest accepted; any changed byte in manifest or signature rejected; another key rejected; wrong asset name, tag, size, hash or URL rejected; downgrade refused), plus the drill of §11. No test talks to the real GitHub.

## 9. Keys (M7.4, owner action O8)

`scripts\new-signing-key.ps1`, after `..\MediaVerifier\scripts\New-UpdateSigningKey.ps1`, run **once** by the owner:

1. Creates an RSA-3072 key pair. Refuses to run if a key already exists.
2. Private key: PEM into `keys\` (git-ignored) as the offline copy, and into the repository's Actions secret `MEDIAFORM_UPDATE_SIGNING_PRIVATE_KEY_PEM` with `gh secret set` once the repository exists. It prints a reminder to back the file up off the PC.
3. Public key: `crates\mf-core\src\update\public_key.pem`, committed and compiled in.

An app only trusts the key it was built with: never generate a second key after a build has been installed. `build.ps1 -Sign` fails if the private key does not match the committed public key; CI fails if the secret is missing.

## 10. Release script and CI (M7.4, M7.5)

`scripts\release.ps1 -Version x.y.z.w`, as FastTaskMgr's: refuse unless the tree is clean and `gate.ps1 release` passes; write `VERSION`; promote the changelog's Unreleased notes to `## x.y.z.w - <date>`; commit; tag `vx.y.z.w`; **ask before pushing**.

`.github\workflows\release.yml`, after `..\FastTaskMgr\.github\workflows\release.yml`: on a `v*` tag or by hand → check out the tag → install the pinned toolchain → install Inno Setup → `fetch-engine.ps1` (from MediaForm's engine release) → `build.ps1 -Version … -NoIncrement -Zip -Installer -Sign` → `--self-check` (the runner has no GPU: WARP must pass) → `privacy-scan.ps1 -Binaries dist,artifacts` → create the release with the changelog section as notes and the installer, manifest, signature, zip and `.sha256` files as assets.

First publication (M7.5), each step only with the owner's go-ahead: licence and notices in place → `privacy-scan.ps1` clean on the whole history → `gh repo create rockenrooster/MediaForm --public` → push `main` → set the signing secret → run the engine workflow and commit its lock → tag `v0.1.0.0` → verify the release as `build-and-release.md` §8 describes (download the assets into an empty folder, compare the installer's hash with the manifest).

## 11. `scripts\update-drill.ps1`

Runs entirely in temporary folders with a development instance, a local HTTP listener standing in for the release host, and the local copy of the signing key. A hidden `--update-now` (development instances only) runs check → download → install without the window.

| Scenario | Must happen |
|---|---|
| Version N installed, N+1 published | Silent update; relaunch; `--version` reports N+1; under 60 s end to end |
| One byte changed in the manifest | Rejected; nothing downloaded; the status says the update could not be verified |
| One byte changed in the installer | Rejected after hashing; the temporary file is deleted |
| Manifest signed with another key | Rejected |
| An older version published | Not offered |
| Download interrupted (process killed) | No partial file left after the next start; a retry succeeds |
| A development instance with no override | No request is made |
| Settings and a resume position present before the update | Identical afterwards; the file that was playing continues |
| MediaForm installed on the PC | Its uninstall entry, Start-menu shortcut and file-type registration are the same afterwards: the drill's installers are built with `/DDrill` (an AppId of their own, no shortcuts, no file-type steps; DEC-067) |

All eight pass for gate G7.1.

## 12. Robustness (M7.6)

| Situation | Required behaviour |
|---|---|
| `libmpv-2.dll` missing, truncated or too old | One plain sentence, "Copy details", clean exit; `--self-check` names it |
| No hardware D3D11 device | WARP for the interface; video on WARP with a notice in the log; never a crash |
| GPU driver restarted while playing | `plans/01-engine.md` §5.3; the interface device recovers too (`plans/02-ui.md` §3.3) |
| `settings.json` unreadable or from a newer version | Defaults are used, the bad file is renamed aside once, a toast says so |
| The file is deleted or its drive removed while playing | The failure sentence; the queue moves on; no hang |
| The monitor is unplugged while fullscreen | The window lands on a remaining monitor, still fullscreen and correct |
| Sleep and resume, lock and unlock, remote-desktop connect | Playback pauses or continues as the engine decides; no crash; the window repaints |
| A panic anywhere | `error.log` gets the message and location; a message box says where the log is; the process exits |
| Closing while loading a slow network file | The window closes at once; the process exits within 3 s |
| Windows shuts down, restarts or signs out (`WM_ENDSESSION`) | What closing saves is saved before the message returns, settings first; nothing else changes. Cancelled: nothing happens |
| An installer closes the program (`ENDSESSION_CLOSEAPP`, Windows' Restart Manager) | It closes as usual, by itself, and does not start again by itself |

## 13. Power and display (M4.5)

- `SetThreadExecutionState` on the UI thread: display and system required while video is playing and the window is not minimised; system required while audio is playing; cleared when paused, ended or idle.
- `WM_DISPLAYCHANGE` and `WM_DPICHANGED`: re-fit fullscreen and mini; rebuild metrics.
- Audio devices: the engine follows the default device; Settings re-reads `audio-device-list` when opened.

## 14. Licence and notices (M7.5)

- `LICENSE`: MIT for MediaForm's own code (owner action O6 confirms the wording and the copyright line).
- `THIRD-PARTY-NOTICES.md`: generated by `build.ps1` from the Rust dependency list (`cargo metadata`) and the engine's `engine.json` and `THIRD-PARTY.txt`, in MediaVerifier's format: a component table, then the engine section explaining that the engine is a separate DLL under LGPL-2.1-or-later, where its exact sources are published, and that it may be replaced.
- Replaceability is real: MediaForm loads whatever `libmpv-2.dll` sits beside it if it passes the version check; About shows "engine: custom" when its hash differs from `build-info.json`.
- `README.md` has a short privacy section: no telemetry; the only network request is the update check to GitHub; logs stay on the PC; how to turn the check off.
