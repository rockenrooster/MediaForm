# M9 gate run, 2026-12-11 21:34

Commit 922331e, first run. Engine mediaform-engine-0.42.0-mf2 (lock 6035adb21a23). Windows 26H2 build 26300.10248; AMD Radeon RX 9070 XT, driver 32.0.32029.2010; 2560x1440 at 60 Hz, 100% scale. 1.3 minutes.

**5 passed, 0 failed, 2 for the owner** (of 7).

| Gate | Threshold | Measured | Verdict |
|---|---|---|---|
| G9.1 | held Right through 120 24-MP JPEGs: >= 18 photos a second (cap 20), gaps <= 150 ms, sharp within 300 ms of letting go; 24 HEICs: gaps <= 300 ms, sharp within 600 ms | ui: 2/2 cases passed | pass |
| G9.2 | a handed-over 24-MP JPEG sharp within 250 ms; a cold start's first photo within 400 ms of the process starting | ui: 1/1 cases passed | pass |
| G9.3 | every format the photo view registers that this PC can write, and EXIF orientations 1-8: the red block top-left, grey in the middle; a non-picture gets its sentence | ui: 1/1 cases passed | pass |
| G9.4 | next/previous/ends, zoom about the pointer, pan, turn, slideshow, a chosen set, photo and media switching, a narrow bar | ui: 3/3 cases passed | pass |
| G9.5 | browsing 120 photos twice under +200 MB private; leaving the photo view gives it back to +10 MB | ui: 1/1 cases passed | pass |
| G9.6 | G7.3 with the photo types: install, upgrade, uninstall restore the registry exactly | owner: needs a PC without an installed MediaForm (scripts\test-installer.ps1 refuses otherwise) | owner |
| G9.7 | the photo bar, zoom, turn and the codec sentence | owner: looks | owner |
