# Status

**Milestone:** M0 done (re-verification run owed) → M1/M2 · **Updated:** 2026-12-07

## Done

- M0.1 Repository skeleton: workspace (`mf-engine`, `mf-core`, `mf-win`, `mf-app`, `mf-check`), pinned toolchain,
  static CRT, `scripts/check.ps1`, `scripts/privacy-scan.ps1`, docs.
- M0.2 Engine: lock, fetch script, vendored headers, `mf-engine`, `mfcheck doctor` (G0.2 pass).
- M0.3 Video path: D5 confirmed; 1080p60 and 2160p60 HEVC 10-bit at full frame rate with no drops (G0.3 pass,
  `scoreboard/2026-12-07-M0-spike`).
- M0.4 Corpus: 39 rows, all oracles, 39/39 in software and hardware decoding (G0.4 pass).
- M0.5 Baselines, off-screen: MediaForm 258 ms to first frame vs floor 365 ms and VLC 636 ms (G0.5 pass except the
  Windows 11 Media Player, which cannot be installed here: DEC-013).
- M0.6/M0.7 Windows-codec proxy 28/36; budgets confirmed (DEC-014).
- Testing runs off-screen (owner request; DEC-011). Comparison players are isolated copies in `tools/floor/`.
- M1 parts already in place: player session, observed properties, reducer with tests, error wording, log file,
  settings file with tolerant loading, resume policy.

## Next

- M2: the interface (`crates/mf-app/src/ui.rs` and `views.rs` are written, not yet wired), custom frame, input map.
- M1 remainder: queue rules and resume in the app, fuzz, the full ~130-row corpus, gate script.

## Open questions for the owner

- The Windows 11 Media Player app cannot be installed on this PC: registering its file types is denied (DEC-013).
  If you want the head-to-head against it, the locked file-association keys need looking at; until then VLC stands in.
- Earlier test runs (before DEC-011) added the test clip to your VLC recent list; it was removed again. If that list
  was full, VLC dropped its oldest entry (DEC-012).
- Publishing steps (repository, push, releases) will be asked for at M7.5.
