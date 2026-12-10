# History rewrite of 2026-12-09

Before the repository was first published, every commit's author and committer e-mail was replaced by the owner's
GitHub no-reply address (DEC-048). Contents are unchanged (each commit's tree is the same), but every commit hash changed.
Scoreboard entries, SUMMARY.md and docs\decisions.md written before then name the old short hashes; this table maps them.

| Old | New | Commit |
|---|---|---|
| 1c54473 | d785cd6 | M0.1-M0.2: workspace skeleton, engine loader and doctor |
| c229f5c | 124713b | M0.3: video path spike passes G0.3 |
| e032566 | 8ae68e4 | M0.4: test corpus and oracles, 39 rows pass in software and hardware decoding |
| 90fbed0 | 60d8f7b | M0.5-M0.7: off-screen baselines, Windows-codec proxy, confirmed budgets |
| 067dfa0 | fe300bd | M2: the interface - custom frame, bars, flyouts, sheets, input map, modes |
| ce8b494 | 050b9f8 | Show the window before the interface's renderer exists (DEC-017) |
| 91b852b | 69e044b | UI test driver, single instance, and the fixes its cases found |
| 0d8a43b | e189252 | Media keys and overlay, taskbar buttons, power requests (M4.2, M4.3, M4.5) |
| e58b1bf | 0699c93 | M3 cases: tracks, subtitles, queue sheet, settings; subtitle lift; fixes |
| 5c817a7 | be81483 | Mini player case (G5.1) and the hover fix it found; status update |
| 0745801 | 4a0245b | Thumbnails, high contrast, resume fix, frame fix, fuzz, icon, build and installer scripts |
| a7894d4 | ebca6d6 | File-type gate G4.3 and the two registration bugs it found; build zip; fuzz baseline; B8 evidence |
| 4d9b4af | 23b3c14 | Automated runs are silent (DEC-023); soak mode for the interface runner |
| 63ea3be | fbd6ed7 | Final audio view, motion, fit-driven transport row, updater, UI budgets |
| 85338c3 | 6d4cfbe | Guard frame steps against an engine crash (DEC-024); docs; status |
| c184e76 | 8de83e4 | Corpus grows to 132 rows; G1.1 passes in software and hardware decoding |
| 4ccf4cf | 806ec11 | Fuzz reads settled memory; gate.ps1 and dev.ps1; folder queue uses MediaForm's file types |
| aedd44f | c5c510e | Update drill (G7.1 passes), release and key scripts, release workflow, robustness run |
| 75a82a3 | 263413c | Every registered extension covered or listed; self-repair; installer test; docs |
| 8f56ae5 | 1f74ff8 | M1 gate run: G1.1, G1.3, G1.4 pass; G1.2 fails on fuzz seed 2 (DEC-029) |
| ecfab67 | 5daf48c | Soak measured in a reference state; B9 in the app; B3 and B12 findings |
| fb34bd6 | e4a0881 | Cases 17, 32, 33 fixed for their first real run; STATUS |
| 320a88e | 03ffc5e | B11 and B10 pass; M2-M5 gate runs recorded; README footprint |
| 3b89a3e | dacb941 | Release binaries carry no build-machine paths; M2 re-run; release-gate fixes |
| 40fa389 | 8ca8115 | M7 local gates recorded; generated third-party notices; STATUS |
| 6427931 | 8895f3f | Visual review kit for the owner (G2.4, G3.4, G5.5) |
| f351a9a | eb5367f | STATUS: point to the visual review kit |
| 763509c | de830f0 | STATUS: B3 and B12 figures across all runs |
| 774a16c | c363229 | Interface on WARP (B8), shipped shader cache (B3), replay fuzz and everyday soak |
| 766d3d2 | 7a73a48 | Shutdown watchdog; robustness rows for a too-old engine, a stalled and a vanishing source |
| af8d189 | 9df1871 | Bars' scrims stretched by the compositor (B10 margin with WARP); M1 4/4; reverify.ps1 |
| 5bf7f5b | 47d6c61 | Soak fixes: settings applied, window in the reference state, 200-open warm-up, reading sets |
| c8f8617 | a3e280c | STATUS: interim, while M2 and M5 re-run after the soak fixes |
| 0a709e9 | 05b4cae | Scoreboard: M2, M5 and release at c8f8617 |
| dacfaaa | 15a8f58 | M1 re-verification from a clean clone: 3/4 (G1.3 case 16); reverify keeps every entry |
| e6abaea | 0909e73 | Bursts grouped by launch time; soaks at most 5 minutes; B12 per activity |
| 8e92349 | 8b7fbf3 | Bursts: membership is the 1.5 s from the first launch; case 39 |
| 3c70a8f | 7dd7bf1 | M1 re-verified (4/4 from a clean clone); M4 3/3; shipped shader cache merged |
| 248a1cb | 1cd943b | Gates at 3c70a8f: M2 13/13, M5 16/16, release 4/5 (the key); STATUS, README |
| 6f4645e | 7c26ec2 | Re-verifications at 248a1cb: M3 and M4 pass; M2 lacked the comparison players |
| c520dc3 | 7592c3e | Re-verification clones on the repository's drive; M2 re-run at 6f4645e failed B2 |
| f7d0dd8 | 4ddb487 | M2 re-verified 13/13; M5 re-run failed one soak reading; opens soak takes seven readings |
| ffe088d | 23b30c8 | M5 re-verified 16/16 from a clean clone; STATUS |
| 235c045 | d65ae8a | Visual review kit refreshed at ffe088d (39/39 cases) |
| 1ec7de5 | 0ff493c | privacy-scan: read a PNG's text chunks, not its pixel data |
| 2b76026 | db782f9 | architecture: hand-overs carry their launch time (DEC-043) |
| 2b24f65 | e51415b | The update-signing public key (O8) |
| ed884a0 | 7f663d4 | privacy allowlist: the pixel-data pseudo-address quoted in 1ec7de5's message |
