# 05 — Photos

Part of [`PLAN.md`](../PLAN.md). Milestone M9. The owner asked for it on 2026-12-11 (DEC-057): "I want all these. and
make sure that holding arrow key though a folder goes through the images really fast (loading many images a sec like
a movie almost)". It replaces the version-1 rule that images open only when dropped and are never registered
(`plans/03-platform-release.md` §4.1).

## 1. What the owner gets

- **Photos open in MediaForm.** Image types are registered like the media types: MediaForm is offered for them, and
  Windows Settings decides the default (MediaForm never takes it, as for video).
- **A folder is a film strip.** Opening one photo makes the photos of its folder the list, in natural name order;
  Left/Right go to the previous and next, Home/End to the first and last. Opening several photos makes exactly those
  the list. Videos and music in the folder are not part of a photo list.
- **Holding an arrow runs through the folder like a movie**, at most 20 photos a second (the owner's cap,
  2026-12-11: "that will be capped at 20 per sec, but do some light optimization anyways"). Each photo passed is
  shown when its decode is ready in time; the picture never waits for a slow one (§3.3).
- **Zoom, pan, rotate, slideshow.** Wheel and Ctrl+wheel zoom about the pointer, `+`/`-` zoom about the centre, `0`
  fits, `1` shows actual pixels; dragging pans when zoomed; `R`/`Shift+R` turn the view a quarter (the file is never
  changed); `S`, `Space` or the bar's button start and stop a slideshow (2, 4, 8 or 15 s a photo in Settings, default
  4; the first photo again after the last; the screen stays on), and Esc ends it and full screen in one press.
- **HEIC (iPhone photos), WebP, AVIF, camera RAW** through the decoders Windows has (§4). A photo whose decoder is
  missing gets one plain sentence naming what to install, with a link to it.

## 2. Not in scope

Editing, saving, deleting, renaming, copying, printing, sharing, metadata panels, albums, face or date grouping,
thumbnail strips. Animated GIF and animated WebP keep playing through the engine, as videos (they are films).

## 3. How it works

### 3.1 No engine

Except for the formats only the engine can decode (§4, DEC-070): each such picture gets a core of its own, without a
window or sound, for the few milliseconds it takes (`stills.rs`). The player's own core never sees a photo.

Still images do not go through mpv: a file load there costs a demuxer, a decoder and often a video-chain restart per
picture, and it cannot decode a JPEG at a fraction of its size. Photos are decoded by WIC (Windows Imaging Component,
already used for covers, PLAN D17: no image crate) on worker threads and shown by the interface.

### 3.2 Decoding

- A pool of 4 decode threads (2 on a PC with fewer than 6 logical processors) at normal priority, each with its own WIC
  factory (MTA): below normal, Windows 11 ran them on the efficiency cores and a 24-MP JPEG took up to 860 ms instead
  of 92 (M9.1). Four threads decode about 40 such JPEGs a second at 1080p here: twice the cap.
- Decode **at the size it will be shown**: the frame's `IWICBitmapSourceTransform` scales inside the decoder when it
  can (JPEG: 1/2, 1/4, 1/8), then `IWICBitmapScaler` (Fant) to the exact size. A JPEG's time is mostly reading its
  compressed data, so this saves about 30 %, not more (S9.1). Codecs without scaling (HEIC, PNG, WebP, TIFF) decode
  into memory first and are scaled from there: a scaler pulling rows from the HEIF codec took three times as long.
  EXIF orientation is applied in the same step. The result is 8-bit premultiplied BGRA through `IWICFormatConverter`;
  an embedded colour profile is converted to sRGB (`IWICColorTransform`) so Display-P3 phone photos look right.
- **Two qualities.** *Quick*: the decoder's 1/8 (JPEG 85 ms against 115 ms for 24 MP; HEIC 99 ms against 240 ms).
  *Full*: the window's size. While a key is held, a photo whose full decode is not ready in time shows quick; the full
  one replaces it when the key is let go. Embedded previews are not used: none in JPEGs, and WIC makes HEIC's by
  decoding (150–220 ms).
- HEIC decodes one picture at a time whatever the number of threads (Windows' HEIF codec; S9.1: 5 a second at
  1080p, 12 at 1/8), so a held arrow through HEICs runs at the codec's pace with quick pictures.
- Decoding failures carry WIC's code; "component not found" for a known extension names the missing Windows codec.

### 3.3 Prefetch and cache

- A held arrow steps at most 20 times a second (key repeats in between are dropped), and only to a photo that has a
  picture ready; a step that would land on one still decoding waits for it, so the strip never jumps over photos it
  could have shown and never runs ahead of the decoder by more than the prefetch window.
- The list's neighbours are decoded ahead in the direction of travel (4 ahead, 1 behind; while a key is held, 8
  ahead). Jobs for photos that left the window are cancelled before they start. HEIC and AVIF, whose codec takes one
  picture at a time in no particular order: 1 ahead while held, and the current photo's sharp picture alone before
  any neighbour (otherwise it waited behind them: over 600 ms after letting go, M9.1).
- A held arrow's steps are booked on a 50-ms schedule and a timer takes the step that falls between two key repeats
  (stepping only on repeats every 33 ms gave 15 a second, M9.1).
- Decoded pictures are kept in a cache bounded by bytes (128 MB, or 4 full pictures at the screen's size if more),
  least recently shown first out. Leaving the photo view empties it.
- The current photo's job always runs first.

### 3.4 Showing

- One composition layer (`photo`) below the bars, above the background: a surface holding the decoded picture at the
  size decoded, placed by a 2-D transform (fit, zoom, pan, rotation). Zooming and panning change only the transform:
  Windows' compositor scales on the GPU, nothing is redrawn. After zooming stops for 150 ms a sharper decode at the
  zoomed size (up to the full image) replaces the surface when more pixels would show.
- The surface is drawn on the interface device (WARP, DEC-034) if the spike shows the upload of a 4K picture within
  8 ms; otherwise on a hardware device of its own. Decided by S9.1.
- The video layer, the engine's picture and the audio view are hidden in the photo view; the engine is stopped
  (`stop`) when a photo list replaces media, and a media file replaces the photo view.

### 3.5 The interface

- The photo bar replaces the transport bar: previous, next, "3 of 120" and the file name; zoom out, the zoom
  percentage (click: fit), zoom in; rotate; slideshow; fullscreen; More (the photo menu, `plans/02-ui.md` §7.1, which a
  right-click opens too). Same tokens, sizes, hover and pressed states as the transport bar; it hides like the video
  bars. Steps, also the slideshow's, leave it hidden; zoom, turn and the slideshow's start and end show it, and a photo
  that cannot be shown keeps it.
- Keys (§1) plus PageUp/PageDown (previous/next even when zoomed), the arrows pan a tenth of the window when zoomed
  in, F/F11/double-click fullscreen. A narrow window drops the zoom group, then the turn button, from the bar.
- The title bar shows the file name; the taskbar and media overlay show nothing for photos (no playback).
- Settings gains "Slideshow interval" (2, 4, 8, 15 s).

## 4. Formats and registration

- `filetypes.rs` gains the image kind: `jpg jpeg jpe jfif png bmp dib gif tif tiff webp heic heif hif avif jxr wdp ico`
  are registered. Camera RAW (`dng cr2 cr3 nef arw orf rw2 raf pef srw`) opens when chosen or dropped and is not
  registered (Windows Photos and the camera makers' tools are better homes).
- `gif` and `webp` are looked at when opened: more than one frame goes to the engine (a film), one frame is a photo.
- HEIC/HEIF need Microsoft's "HEIF Image Extensions" and "HEVC Video Extensions"; AVIF needs "AV1 Video Extension";
  RAW needs "Raw Image Extension". All are WIC codecs from the Microsoft Store; MediaForm installs nothing.
- Formats Windows has no decoder for (owner, 2026-12-27, DEC-070) are decoded by MediaForm: `jxl` by `mf_jxl.dll`; `jp2
  j2k tga qoi dds exr hdr ppm pgm pbm pnm pcx` by the engine, and, opened but not registered, `psd pam pfm sgi j2c jpc
  jpf jpx`. `cur` and 15 more camera RAW extensions go to Windows' decoders. SVG is not among them.
- Thumbnails in Explorer (owner, 2026-12-30, DEC-072) for `jxl` and the engine's types, `psd` and the others that are not
  registered included: `mf_thumbs.dll`, registered per user with the file types, only where no other program has a handler.
- Registration and its exact removal follow `plans/03-platform-release.md` §4 (a `MediaForm.Image` ProgID next to the
  video and audio ones); G7.3 covers it again.

## 5. Corpus

`tools\corpus\make-photos.ps1` makes `tools\corpus\out\photos\formats\` with the ffmpeg on PATH (JPEG, PNG 8- and
16-bit, BMP, TIFF, WebP lossy and lossless, AVIF, an icon) and WIC's own encoders through `mfcheck photo-convert`
(HEIC, JPEG XR), the formats MediaForm decodes itself in `more\` (case 118), the same picture stored turned for each EXIF orientation 1–8 (the APP1 block written by the script),
a text file named `.jpg` and a JPEG cut short. Each picture is grey with a red block in its top-left corner, so
orientation and colour are checked from pixels of the composed window (case 58). Not covered: progressive JPEG
(ffmpeg writes baseline only), camera RAW (nothing here writes it), and the missing-codec sentence (every codec is
installed on the reference PC; the decision is `decoder_installed`, which asks WIC for a decoder of the extension).
Browsing folders (`make-photos.ps1`): 120 24-MP JPEGs (photo-like content: gradients and grain, about 11 MB each) and
24 12-MP HEICs written by WIC's HEIF encoder.

## 6. Gates (M9)

| Gate | Threshold | How |
|---|---|---|
| S9.1 Spike | Report: WIC decode times (full, scaled, quick) per format; threads vs throughput (the surface upload is timed in M9.1) | `mfcheck photo-spike`; done, `scoreboard\2026-12-11-M9-spike` |
| G9.1 Movie browsing | Holding Right for 5 s through 120 24-MP JPEGs in a 1920×1080 window shows ≥ 18 different photos a second (cap 20; median of 3 runs) and the last one sharp within 300 ms of letting go; through 24 12-MP HEICs (Windows' codec decodes one at a time: about 11 a second, quick) it never stalls longer than 300 ms and the last is sharp within 600 ms; photos read from the file cache (the corpus drive here is a slow pooled one) | case + dump counters |
| G9.2 First photo | A handed-over 24-MP JPEG is sharp within 250 ms (M9.1: 114 ms); a cold start with one shows it within 400 ms of the process starting (M9.1: 130 ms) | case 56 |
| G9.3 Formats | Every row in `photos.json` shows with the right orientation and the colour patch within ΔE 3 (rows whose codec is missing must show the codec sentence instead) | `mfcheck photos` |
| G9.4 Interaction | Cases: next/previous/ends, holding, zoom about the pointer, pan limits, rotate, slideshow, a list of chosen files, a mixed folder, a broken file, photo ↔ video switching | `tests\ui\5x-*.json` |
| G9.5 Memory | Browsing all 200 photos twice stays under +200 MB private over the idle window, and leaving the photo view returns within +10 MB of where it started | case + dump |
| G9.6 Registration | G7.3 again with the image types: install, upgrade, uninstall restore the registry exactly | `scripts\test-installer.ps1` |
| G9.7 Looks | The photo bar, zoom, rotation and the missing-codec sentence | owner |

## 7. Work packages

| Package | Size | What |
|---|---|---|
| M9.0 Spike | S | S9.1; picked the thread count (done). |
| M9.1 Photo view | M | Image kind, photo list (folder or chosen files), WIC decode at window size with orientation and colour, the photo layer, next/previous, hand-over and drop into the photo view, photo ↔ media switching. |
| M9.2 Movie browsing | M | Decode pool, quick/full, prefetch, cache, key-repeat path; G9.1, G9.2, G9.5. |
| M9.3 Zoom, pan, rotate, slideshow | M | Transforms, sharper decode when zoomed, the photo bar, Settings row; G9.4. |
| M9.4 Formats and registration | M | Corpus and `mfcheck photos` (G9.3), codec sentences, registration and installer (G9.6), docs. |
