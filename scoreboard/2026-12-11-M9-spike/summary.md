# M9 spike S9.1 — photo decoding with WIC — 2026-12-11

Reference machine (PLAN §9): Windows 11 Pro 26300, 32 logical processors, Radeon RX 9070 XT. Codecs present: HEIF
Image Extension 1.2.70, HEVC Video Extensions 2.5.55, WebP 1.2.47, AV1 2.0.35, Raw Image 2.5.49. Release build of
`mfcheck photo-spike` at 8a83be1 plus the spike command; raw output in `photo-spike.txt`.

Test pictures (`tools\corpus\out\photos\spike\`, made with the ffmpeg on PATH; git-ignored): 24 photo-like 24-MP
JPEGs (6000×4000, 4:2:0, about 11 MB each, the size of a camera's), a 24-MP PNG (174 MB, a worst case), a 12-MP
WebP (19 MB) and AVIF (5 MB), and 12-MP HEICs written by WIC's own HEIF encoder from the JPEGs.

## Findings

| Question | Measured | Consequence |
|---|---|---|
| 24-MP JPEG, one decode | whole 122 ms; at 1620×1080 through the decoder's 1/2 scaling 115 ms; at 1/8 (750×500) 85 ms | Most of a JPEG's time is reading its compressed data, which no scaling skips: a smaller size saves only about 30 %. |
| 24-MP JPEGs in parallel, 1920×1080 | 1 thread 9/s, 4 threads 26/s, 8 threads 48/s, 16 threads 80/s; at 1/8: 12, 38, 73, 125/s | Speed comes from decoding several photos at once. 20 a second (the owner's cap) needs about 4 threads here. |
| 12-MP HEIC | whole 214 ms; at 1080p 240 ms; at 1/8 99 ms; in parallel flat: 5/s at 1080p and 12/s at 1/8 with 1 to 16 threads | Windows' HEIF codec decodes one picture at a time. While an arrow is held, HEIC shows the 1/8 decode (about 12 a second here); the sharp picture follows when the key is let go. |
| HEIC at 4K through `IWICBitmapScaler` | 646 ms against 214 ms for the whole picture | The scaler pulls rows from the codec and makes it work several times over: decode into memory first, then scale. |
| Embedded previews (`GetThumbnail`) | JPEG, PNG, WebP: none; HEIC, AVIF: 250×188 in 150–220 ms (made by decoding) | Not a fast path; not used. |
| WebP 12 MP (19 MB), PNG 24 MP (174 MB) | 710 ms, 1.7 s; no scaling in the codec | Heavy files are slow but rare in a folder; they run in parallel with the rest. |

Not measured here: the upload of a decoded picture into a composition surface (WARP or hardware). It is timed in
the app in M9.1 and decides the surface's device then.

## Decisions taken from it (plans/05-photos.md updated)

- A decode pool of 4 threads (fewer on a PC with fewer than 6 logical processors), below normal priority.
- Holding an arrow moves at most 20 photos a second (the owner's cap, 2026-12-11); every photo passed is shown when
  its decode is ready in time, else the newest ready one.
- JPEG: the decoder's own scaling to the smallest power of two that covers the window; quick (1/8) only while a key
  is held and the full one is not ready.
- Codecs without scaling (HEIC, PNG, WebP, TIFF): decode into memory, then scale.
