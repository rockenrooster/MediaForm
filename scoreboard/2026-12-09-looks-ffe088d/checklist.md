# Visual review, 2026-12-09 (gates G2.4, G3.4, G5.5 — the owner's)

Captures from the interface cases at commit ffe088d (39 of 39 cases passed; the interface draws with WARP, DEC-034, and the bars' scrims are stretched layers, DEC-039), off-screen with test clips only. The
checklist of plans/02-ui.md §11; lines an automated case already measures say so, the rest are for the owner's eyes.

| # | Line | Evidence | Verdict |
|---|---|---|---|
| 1 | Every glyph is the intended picture; no missing-glyph box | all captures, e.g. `12-dpi-200-more-192.png`, `21-queue-sheet-queue.png` | owner |
| 2 | Text crisp at every scale; nothing clipped; long titles end in an ellipsis | `13-…-96.png` (100%), `11-…-144.png` (150%), `12-…-192.png` (200%), `10-narrow-*.png` | owner |
| 3 | Distinct rest, hover, pressed, focused and disabled states | `13-dpi-100-empty-focus-96.png`, `05-bars-hide-paused-bars.png`; hover and pressed are seen live at demo 1 | owner |
| 4 | Over a white frame the transport bar's backing is no lighter than #707070 | case 18 measures it from the capture (`18-contrast-white-white-bars.png`) | pass (case 18) |
| 5 | Hit areas at least 40×40; neighbours do not overlap | case 10's `no-overlap` steps at every width | pass (case 10) |
| 6 | Bars, flyouts and sheets on the 4 grid; equal gaps equal | `21-queue-sheet-queue.png`, `22-settings-settings.png`, `11-dpi-150-tracks-144.png` | owner |
| 7 | Narrow-window rules at 640, 540, 480 and 420 | case 10 (`10-narrow-w*.png`; at 420 the window stops at its minimum, DEC-018) | pass (case 10) |
| 8 | Focus ring visible over white, black and grey | cases 13 and 18 | pass (cases 13, 18) |
| 9 | High contrast: legible, no translucent surface | case 30 (`30-high-contrast-*.png`) | pass (case 30); owner to look |
| 10 | Fullscreen and mini: no stray frame or caption remnants | cases 06 and 24 (`06-fullscreen-fullscreen.png`, `24-mini-mini.png`) | pass (cases 06, 24); owner to look |

Also for demo 1 and 2: the audio view (`31-audio-view-*.png`), thumbnails (`29-thumbnails-thumbnail.png`), the error
view (`09-error-view-error.png`), subtitles lifted over the bar (`20-subtitle-row-subtitle-lifted.png`).

Noticed while preparing this kit: the sheets are translucent, so what is behind them shows faintly: the bar's remaining-
time label beside the version line (`22-settings-settings.png`, lower right), the bar's right-hand buttons under the queue
sheet, and a change of tint where the video gives way to the black letterbox (`21-queue-sheet-queue.png`). For the owner
to judge at demo 1 (more opaque sheets are a one-token change).
