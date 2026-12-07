# M0 gates G0.4–G0.6 — 2026-12-07

Reference machine (PLAN §9). Engine lock `mpv-dev-lgpl-x86_64-20261207-git-afd386480c`. Release builds. Every
measurement in this entry ran **off-screen** (DEC-011): MediaForm as the development instance `bench` with
`MEDIAFORM_DEV_OFFSCREEN=1`, mpv from `tools/floor/mpv` (portable config, off-screen geometry), VLC 3.0.21 from a
portable copy in `tools/floor/vlc`; pictures read with `PrintWindow`. First run, same session; the independent
re-run is still owed. G0.2 and G0.3 are in `2026-12-07-M0-spike`.

## G0.4 Corpus

| Check | Threshold | Measured | Pass |
|---|---|---|---|
| Lock written | `corpus.lock.json` | 39 rows (36 play, 3 fail), 0 ungenerated | yes |
| Oracles on ≥ 20 rows | picture, sound, seek, end | all 39 rows through load, facts, picture, seek, subtitles, frames, end and sound: **39/39 pass in software decoding, 39/39 in hardware decoding** (`corpus-sw.json`, `corpus-hw.json`) | yes |

## G0.5 Baselines

`baselines.json` holds every run. Medians:

| | MediaForm | mpv floor | VLC |
|---|---|---|---|
| Process start → first frame in the window (10 alternating runs) | **258.5 ms** (IQR 246–260) | 365.1 ms (335–368) | 636.1 ms (619–669) |
| CPU, playing 1080p30 H.264 | 43.8 ms/s | 51.6 ms/s | 32.7 ms/s |
| Private working set, playing | 94.3 MB | 81.7 MB | 71.2 MB |
| CPU, paused | 3.9 ms/s (spike's 250 ms statistics timer) | 0.04 ms/s | 0.18 ms/s |
| CPU, idle | 3.0 ms/s (same timer) | 0.03 ms/s | 0.00 ms/s |
| Private working set, idle | 58.0 MB | 55.5 MB | 6.6 MB |
| Disk | 98.3 MB (exe 0.41 MB) | 119 MB | 188 MB |

MediaForm's own timing line agrees: window visible 149 ms (median), first frame 246 ms.

**Not measured:** the Windows 11 Media Player. Its Store package cannot be registered on this PC (registering its
file-type associations is denied, AppX event 404; DEC-013). VLC stands in as the opponent until then. Engine
timing with a cold and a warm shader cache is in `2026-12-07-M0-spike/doctor.txt`.

## G0.6 Proxy and targets

| Check | Measured | Pass |
|---|---|---|
| Windows-codec proxy recorded | Media Foundation decodes **28 of 36** playable rows (`mfdecode.json`); not decoded: FLV, H.264 10-bit, VP8+Vorbis (WebM), Theora, ProRes, Opus, Vorbis, WavPack | yes |
| Budgets confirmed | every provisional budget except B15 replaced (DEC-014, plans/04-quality.md §7) | yes |
