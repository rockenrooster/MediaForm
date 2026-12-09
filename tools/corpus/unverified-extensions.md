# Extensions without a corpus row

plans/03-platform-release.md §4.1: every extension in `crates\mf-core\src\filetypes.rs` has at least one passing
`play` row in `rows.json`, or is listed here with the reason. These stay registered (the engine plays them); the
owner's library scan (M8.2) is where real files of these kinds get checked.

| Extension | Kind | Why there is no row |
|---|---|---|
| `.ape` | Monkey's Audio | FFmpeg has a decoder but no encoder; no sample can be made here. |
| `.tak` | Tom's lossless Audio Kompressor | Decoder only in FFmpeg. |
| `.mpc` | Musepack | Decoder only in FFmpeg. |
| `.dsf`, `.dff` | DSD audio | Decoders only in FFmpeg. |
| `.rm`, `.rmvb` | RealMedia video | FFmpeg can write RealVideo 2.0 in RealMedia, but its muxer leaves out a usable index: FFmpeg's own demuxer reports `read_timestamp() failed in the middle` when seeking in its file, and the engine never finishes a seek in it (the file plays from the start, with sound and picture). Files made by RealProducer carry an index, so the FFmpeg file does not stand for them (DEC-030). |
| `.ra` | RealAudio | FFmpeg's RealAudio 1.0 (14.4) file says its duration is 0 and does not decode after a seek ("Frame too small"); not representative either (DEC-030). |
