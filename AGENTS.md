# MediaForm — instructions for agents

**Read [`PLAN.md`](PLAN.md) before doing anything else.** It is the implementation plan this repository is built from: decisions, architecture, milestones and measured gates. The subplans in [`plans/`](plans/) hold the detail for each area; [`plans/00-research.md`](plans/00-research.md) is the evidence and is reference only. Then read `docs/STATUS.md` (once it exists) to see where the work stands.

MediaForm is a fast, light media player for Windows, written in Rust around the libmpv engine. It will be a public project on GitHub.

## Rules that are never relaxed (PLAN.md §0)

1. **The scoreboard is the only proof.** A milestone is done only when its gates (`plans/04-quality.md` §6) were measured on the reference machine and the raw results are committed under `scoreboard/`.
2. **Never shrink a denominator.** Crashed, hung, timed-out, skipped and missing items count as failures. The corpus lock is the denominator.
3. **You cannot hear, and you cannot watch motion.** You can open screenshots. Sound, lip-sync, smoothness and looks belong to the owner at the demos in PLAN.md §7; prepare what they need and ask.
4. **Spike before building.** A failed spike takes its documented fallback or a stop-and-ask, never an unrecorded workaround.
5. **One milestone at a time, one work package per session, no subagents.** Keep state in the repository: update `docs/STATUS.md` at the end of every session and `docs/decisions.md` for every decision.
6. **Keep `main` green:** `scripts\check.ps1` passes before every commit. Commit per work package.
7. **Do not relax targets or skip gates.** Two focused remediation cycles, then stop and report with evidence. Provisional targets are settled with the owner after the first measured run.
8. **Stay lazy.** Build what the plan names. No plugin or scripting system, media library, database, second UI toolkit, user-facing config files, network features or extra crates. Mark deliberate simplifications with a `ponytail:` comment naming the ceiling and the upgrade path.
9. **Nothing leaves this PC without the owner.** No repository creation, push, release, upload or installation of other software without the owner's approval at that moment. Committed files and release binaries never contain the owner's name, e-mail, user-profile paths or media file names; such material goes under `scoreboard\local\` and `docs\LOCAL.md` (both git-ignored). `scripts\privacy-scan.ps1` is part of `check.ps1`.
10. **Engine and API facts come from the pinned sources, not from memory:** the headers in `engine\include\`, mpv's manual at the pinned commit, and the `windows` crate's own documentation for the pinned version. Check every engine return code.
11. **Stop and ask** when a locked decision (PLAN.md §3) proves wrong, a target needs changing, a spike and its fallbacks all fail, an owner action is blocking, or anything would delete owner data or change how the owner's installed players behave.

## DevFolder rules that apply here

From the DevFolder's `CLAUDE.md` (one level up on the development PC): small focused changes; no destructive commands unless asked; a manual backup (`Backup_pre-<topic>-<yyyyMMdd-HHmmss>\`, git-ignored, source only: never copy `target\`, `engine\bin\`, `engine\cache\`, `dist\`, `artifacts\` or corpus output into it) before major or potentially breaking changes; interfaces human-readable and space-efficient with clear, high-contrast hover and pressed states; measure before optimising.

**Signing keys.** Once a build has been released: never change the installer `AppId` or the update signing key, and never let a build or script generate a key as a side effect. The key is created once by the owner (`scripts\new-signing-key.ps1`); a git-ignored copy stays in `keys\`.

**GameSync.** GameSync is opt-in and MediaForm has not opted in (owner decision, 2026-12-07). Do not add `GAMESYNC.md`, `gamesync.toml` or any GameSync behaviour unless the owner asks.

## Things to know

- **Three threads that must not be confused.** The UI thread draws controls and never makes a blocking engine call after start-up. The render thread calls only `mpv_render_context_*` and never waits on the UI thread. The engine's callbacks do nothing but signal. Details and the pitfalls list: `plans/01-engine.md` §5, §6.4, §11.
- **Two graphics devices.** The engine draws video with one D3D11 device into a composition swap chain; the interface draws with another into composition surfaces; Windows combines them. Do not draw interface into the video swap chain.
- **`mf-core` has no `unsafe` and no window.** All mpv `unsafe` lives in `mf-engine`. Keep it that way.
- **The engine binary is never committed.** `scripts\fetch-engine.ps1` reproduces `engine\bin\` from `engine\engine.lock.json` and fails closed on any mismatch. A different engine build is a new lock entry and a full corpus run, never a silent swap.
- **Development instances.** `MEDIAFORM_DEV=<name>` gives separate data folders, a separate single-instance slot, the test hooks, and no update checks. Never test with, or change the settings of, an installed copy or any other player on the PC.
- **Run cargo from the repository root** (Cargo and rustup read their config from the current directory). The toolchain is pinned; the C runtime is linked statically.
- **Sibling projects used as references** (next to this folder on the development PC): `..\FastTaskMgr` (updater, installer, build patterns), `..\MediaVerifier` (engine bundle build, notices). They are references to read, not code to edit.
- **Reference machine and its quirks:** PLAN.md §9.

## Repository map (created in milestone M0)

`crates/mf-engine` (libmpv loader and FFI), `crates/mf-core` (player state, queue, settings, updater), `crates/mf-app` (`MediaForm.exe`: window, composition, UI kit, views, Windows integration), `crates/mf-thumbs` (`mf_thumbs.dll`, Explorer's thumbnails), `crates/mf-check` (`mfcheck.exe`, headless checks), `engine/` (lock, vendored headers, build recipe; `bin/` and `cache/` git-ignored), `assets/`, `installer/`, `scripts/`, `tools/` (corpus generator, measuring scripts), `tests/ui/`, `scoreboard/` (`local/` git-ignored), `docs/`, `keys/` (git-ignored).

## Commands (once M0 has created them)

```powershell
scripts\check.ps1                 # format, lint, tests, privacy scan: before every commit
scripts\fetch-engine.ps1          # put the pinned engine into engine\bin
scripts\dev.ps1                   # build and run a development instance
scripts\gate.ps1 M1               # a milestone's full gate run, written to scoreboard\
cargo run -p mf-check -- doctor   # engine and graphics facts, start-up timing breakdown
cargo run -p mf-check -- corpus   # every test file through every oracle
cargo run -p mf-check -- thumbs   # Explorer thumbnails, every type MediaForm draws (build mf-app, mf-jxl, mf-thumbs first)
scripts\build.ps1 -Zip            # dist\win-x64 and the portable zip
scripts\update-drill.ps1          # G7.1; scripts\test-installer.ps1 G7.3; scripts\test-robustness.ps1 G7.6
```

`scripts\new-signing-key.ps1` and `scripts\release.ps1` are the owner's to run, never an agent's.
