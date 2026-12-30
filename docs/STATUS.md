# Status

**Milestone:** M0 and M1 done. M2–M5 built, with every measured gate passing at 3c70a8f and again in their clean-clone
re-verifications (M3, M4 at 248a1cb; M2 at c520dc3; M5 at f7d0dd8); each also has a gate only the owner can judge (the
demos and looks), and is declared done when the owner has judged it. M6 done: MediaForm runs on its own engine,
revision 2 (2026-12-10-M6-0f2ad0c 5/5, G6.2b accepted; DEC-051), published as the release `engine-0.42.0-mf2`;
M7 done in its automated parts: v0.1.0.16 is published on GitHub with the installer, the portable zip and the signed
update manifest. What remains needs the owner: the gates M1–M5 re-run on the own engine (when the PC is free), the
demos and looks, and the robustness rows that need hands. M9 (photos, the owner's request of 2026-12-11, DEC-057) is built:
the photo view, browsing, zoom, pan, turn, slideshow, formats and registration (M9.1–M9.4); its measured gates are
in the scoreboard (2026-12-11-M9-922331e), it shipped in v0.1.0.5, and the registration test (G9.6) and the looks
(G9.7) wait for the owner.
**Updated:** 2026-12-30

The scoreboard (`scoreboard\SUMMARY.md`) lists every gate run; each entry has a `summary.md` with the gate, threshold,
measured value and verdict. `scripts\gate.ps1 <Mn>` makes them; `scripts\reverify.ps1 <Mn>` re-runs one from a clean
clone. The owner delegated decisions for this run of the plan; those taken under it are DEC-034 to DEC-059 (DEC-044
is the owner's own: no automated soak longer than 5 minutes; DEC-048 records the owner's choice of commit e-mail).

## Done (with evidence)

- **M0** all gates (scoreboard/2026-12-07-M0*).
- **M1** (2026-12-09-M1-774a16c 4/4; clean-clone re-verification 2026-12-09-M1-8e92349-rerun 4/4): player session,
  reducer, settings, logs, resume (DEC-021), natural order, folder queue of MediaForm's own file types (DEC-028).
  Corpus of 147 rows covering every registered extension or listing it with the reason (DEC-025, DEC-030): all pass
  in software and in hardware decoding. Fuzz over a replayed pass within +30 MB (DEC-036). G1.3 by cases 04, 16,
  25–28; G1.4 by the debug build opening every corpus file. Three earlier re-verifications failed case 16 (a stalled
  launch split an Explorer selection); bursts are now grouped by launch time (DEC-043; cases 38, 39).
- **M2** (2026-12-09-M2-3c70a8f, 13/13 + looks for the owner): the interface on composition layers, drawn with WARP
  while the video keeps the GPU (DEC-034); 117 interface cases, off-screen and silent (40-42: quick double-clicks on different files open each at once, DEC-054; 43-46: Settings from the empty window, the update banner, Settings scrolling, DEC-055; 47-48: a window that started empty plays and shows the cover of what it opens next; 49-50: the video comes back after a simulated driver restart, DEC-056; 51-58: photos, M9; 59: covers keep their shape, DEC-062; 60-63: the end of playback, DEC-063; 64-67: the seek bar ready at once and the position known while the bars hide, DEC-064; 68-69: folders and screenshots, DEC-065; 70: a share that does not answer, DEC-066; 71-77: folders, shortcuts, unfinished downloads, the clipboard, large queues, a slow selection and GIFs, DEC-068); B12 by 200 opens and by the
  window's activity alone, mixed use judged on a clean finish (DEC-040 to DEC-042, DEC-044).
- **M3** (2026-12-09-M3-fb34bd6, 3/3 + looks; its cases also pass in every M2 run): flyouts, queue sheet, settings
  sheet (corrupt or newer file set aside), subtitles lifted over the bar, chapters, screenshot, resume notice.
- **M4** (2026-12-09-M4-8e92349, 3/3 + demo): single instance (hand-over ~14 ms; a handed-over 1080p file's first
  frame ~34 ms), media overlay, taskbar buttons, file types with self-repair for a moved portable copy, power requests.
- **M5** (2026-12-09-M5-3c70a8f, 16/16 + demo 2): mini player, thumbnails, final audio view, motion, high contrast,
  contrast over white; every budget measured on the release build (G5.3).
- **M6** (revision 1: 2026-12-10-M6-c4364b9 5/5, clean-clone re-verification 2026-12-10-M6-030a203-rerun 5/5, the
  first run at 90a69c2 failed G6.3 under outside load; revision 2, the one shipped: 2026-12-10-M6-0f2ad0c 5/5, first
  frame 147 ms against 211 ms, playing CPU +2.3 %; G6.2b accepted by the owner on 2026-12-10):
  `engine\build\` builds libmpv-2.dll in WSL with Podman, in a digest-pinned image with no network (DEC-049). Corpus
  147/147 in software and hardware decoding; reproducible files, configuration and features (G6.1); LGPL only (G6.4);
  44.93 MB against the prebuilt's 102.65 MB (B15); first frame 150 ms against 217 ms, playing CPU −1.9 %, private
  working set 55 MB against 91 MB (G6.3). `.github\workflows\engine.yml` builds it on GitHub by hand. Revision 2
  builds libiconv and FriBidi from pinned sources, so its sources archive is complete; MediaForm's lock pins it and
  the release `engine-0.42.0-mf2` holds its two archives (DEC-050, DEC-051).
- **M7 local** (2026-12-09-M7-3b89a3e; release gate 2026-12-09-release-3c70a8f 4/5, the missing one the key; at 3c70a8f
  also the installer test 3/3 with the shader cache checked, the update drill 9/9 and robustness 8 + 5 for the owner): G7.1 update drill 9/9 (DEC-027); G7.2
  portable copy on another drive under a non-ASCII path; G7.3 install, upgrade, uninstall with the registry restored
  exactly; G7.5 privacy clean over tracked files, the history and the release binaries; G7.6 robustness 9 rows pass
  off-screen (DEC-038; the ninth, a simulated video device loss, DEC-056). `scripts\build.ps1` (-Zip, -Installer, -Sign; notices generated; the shipped shader cache,
  DEC-035, DEC-045), `scripts\release.ps1`, `scripts\new-signing-key.ps1` (the owner's),
  `.github\workflows\release.yml`, README with the footprint table, user guide, architecture and engine notes.
- **M9** (plans/05-photos.md; spike scoreboard/2026-12-11-M9-spike): photos open in their own view, decoded by WIC
  on 4 threads and never by the engine; a folder is the list; a held arrow runs at the 20-a-second cap; zoom about the
  pointer, pan, turn, slideshow; every registered format this PC can write and EXIF orientations 1–8 checked from
  pixels (cases 51–58, DEC-058, DEC-059). Waiting for the owner: G9.6 (the installer test with photo types needs a PC
  without an installed MediaForm) and G9.7 (looks).

## Measured against budgets (release build, off-screen; M2 at 3c70a8f)

B1 32 ms; B2 222 ms (floor 288, VLC 557); B3 a fresh install 239 ms (362 without the shipped cache; DEC-035,
DEC-045); B4 14 ms / 34 ms; B5 35 ms/s (floor 48); B6 and B7 0.04 ms/s; B8 idle 54.6 MB and playing 90.4 MB against
the floor's 51.4 and 80.9 (DEC-034); B9 0 and 0 frames dropped; B10 worst flush 2.5 ms, input 1.9 ms (DEC-039); B11
5.0 MB; B12 200 opens +2.0 MB, the window's activity +0.5 MB; B13 ~40 ms and +57 MB; B14 0.83 MB. All pass.

## Waiting for the owner

- **Demo 1** (sound, lip-sync, look and feel, icon) and **demo 2** (mini player, thumbnails, audio view, motion,
  taskbar buttons and jump list); the looks checklists (G2.4, G3.4, G5.5): captures and the checklist, with the lines
  automated cases already measure marked, are in `scoreboard\2026-12-09-looks-ffe088d\checklist.md`. M2–M5 are
  declared done after these (their clean-clone re-verifications have passed).
- **O8** done: the signing key exists (private copy in `keys\`, git-ignored, in the owner's own backups) and is the
  repository secret `MEDIAFORM_UPDATE_SIGNING_PRIVATE_KEY_PEM`. **O9** done: the repository is public and the owner
  had v0.1.0.0 to v0.1.0.14 released from 2026-12-10 to 27 (release gate 5/5 before each; installer test 3/3 on the own engine; G7.4: the
  release workflow built, signed and published each; the published installer matches its manifest, whose signature
  verifies with the committed key). A release run takes about 1.5 minutes (dependencies cached from main by
  `build-cache.yml`). The owner allows a release without asking when a fix is proven (reproduced, a case failing
  before and passing after, the suite and the release gate green).
- **Gates on the own engine** (M1–M5): the owner released without them for now. M1 at 0f0a23f failed one row while
  AMD's driver updated itself (DEC-052). The chain runs when the owner says the PC is free: VLC, measured in M2 and
  M5, takes focus by design and now runs only while nobody uses the PC (DEC-052).
- **Robustness rows that need a person** (G7.6): the panic message on screen, a real GPU driver reset (recovery is
  built and passes simulated in cases 49 and 50, DEC-056), a pulled drive, an
  unplugged monitor, sleep/lock/remote desktop.
- **B2 against VLC** (DEC-046): measured with both players on the repository's drive, MediaForm is 0.40 × VLC; against
  a VLC installed on C: it is about 0.51, at the edge of the 0.5 target. The owner may want to settle the comparison.
- **Long use** is the owner's own testing (DEC-044); the automated mixed-use soak runs 5 minutes and reports memory.
- Decisions taken under the delegation that the owner may want to revisit: the interface on WARP (DEC-034), the
  shipped shader cache (DEC-035, DEC-045), the replayed fuzz pass (DEC-036), the everyday set (DEC-037), B12 for mixed
  use measured per activity (DEC-042), bursts grouped by launch time within 1.5 s unless Explorer shows a double-click (DEC-043,
  DEC-054), VLC measured only while
  nobody uses the PC because it takes focus by design (DEC-052).
- The Windows 11 Media Player app cannot be installed here (DEC-013); VLC stands in for the head-to-head.
- The engine crash of DEC-024 is worth reporting upstream (mpv).
- **Playback under load** (DEC-060, released in v0.1.0.6): MediaForm now runs at Above Normal priority; under a full
  synthetic CPU load the 1080p60 file dropped 186 and 152 frames before and 0 after. The owner checks it by ear and
  eye under their own load.
- **Bars hide after 1.75 s** (DEC-061, the owner's request), released in v0.1.0.7.
- **Covers keep their shape** (DEC-062, the owner's request), released in v0.1.0.8: corpus row 148 `cover-wide-mp3` (a
  16:9 cover) and case 59.
- **When an item ends** (DEC-063, the owner's choices of 2026-12-14), released in v0.1.0.9: the replay card over the dimmed
  picture ("Replay" or "End of queue"), Replay after a queue of several plays it again from its first item, the setting
  "Play the next file automatically" (off: every item stops and the card offers "Next: …"), and "Now playing: <title>"
  when the queue moves on to a video by itself. Found on the way: bars that came back at the end of a video without any
  input were not drawn (seen off-screen); they now appear at once, and case 60 checks their pixels. Cases 60-63. The
  owner judges the card's looks and how the end feels on screen.
- **The seek bar and the position** (DEC-064, the owner's report of 2026-12-16), released in v0.1.0.10: the seek bar works as
  soon as a file has loaded (it could stay grey for a while, for sound files always, until a pause or similar laid the
  bars out); a movement that brings the bars back hovers the seek bar at once; the position is asked for once a second
  while playback runs unseen and at once whenever its rate changes (leaving a long video with the bars hidden lost its
  resume point, previous did not restart, a pause showed where playback was when the bars hid, the media overlay's
  timeline went back); the recent-files call (about 70 ms) left the UI thread. A minimised window playing sound uses
  5.5 ms/s of CPU instead of 16.1. Off-screen test instances no longer add their files to the owner's recent files.
  Cases 64-67 fail at 0a2ed34 and pass after; the whole suite passed 66/67 (53, photo timing, below). Release gate 5/5
  (2026-12-16-release-4dca902); the owner judges the hover on screen.
- **The review** (DEC-065, the owner's request of 2026-12-16: a review of the whole program, and the release of what
  it found with high confidence), released in v0.1.0.11: an opened or dropped folder queues its videos and music only
  (`directory-filter-types=video,audio`; an album's `cover.jpg` had joined the queue and would hold it for good), and a
  folder of photos alone opens in the photo view; screenshot names end in milliseconds and the toast follows the
  engine's reply; at start MediaForm hardens its library search and error mode as mpv's own program does. Case 68 fails
  at 4dca902 and passes after; case 69 and a unit test (a planted library) pass. The suite passed 68/69 before the
  harness cleared old screenshots (69 met its own earlier file), then 68 and 69 passed twice each. Release gate 5/5
  (2026-12-16-release-a92ef9c); the published manifest's signature verifies and its hash matches the installer.
  `scripts\release.ps1` could never run (its `Git` helper called itself); fixed, not run by an agent (it is the
  owner's).
- **The review's other findings** (DEC-066, the owner's request of 2026-12-17: fix the seven DEC-065 left open), released
  in v0.1.0.12: nothing on the UI thread waits for the file system any more (an opened folder, the photos beside a
  photo, why a file failed; a dead share held the window 272 s on this PC), and an open that replaces one still being
  looked into goes ahead; failures name the file of their queue entry (a file that failed at once was called "The
  file", or by the name of the one before); a full drain of engine events posts another wake-up; engine log lines go
  out in one write per batch; settings are flushed before the rename and a save writes only this window's changes;
  the update check reads `releases/latest/download/` instead of the API; the mini player's top and bottom edges
  resize it; the media overlay shows the file's shell thumbnail. Case 70 and the overlay probe fail on v0.1.0.11 and
  pass after; unit tests for the rest. The route was checked against a local host with throwaway keys, and the update
  drill passed with it once DEC-067 let it run here (next item). Not checked on screen: the mini player's edges, the overlay's picture. Release gate
  5/5 (2026-12-17-release-dc88501; its one cold portable run took 640 ms to the first frame, where five runs each gave
  medians of 198 and 207 ms against 181 and 211 for v0.1.0.11); the published manifest's signature verifies, its hash
  matches the installer, and `releases/latest/download/` serves it.
- **The update drill runs beside an installed MediaForm** (DEC-067): its installers have an AppId of their own, no
  shortcuts and no file-type steps (`installer\MediaForm.iss /DDrill`), and it checks that the installed copy's
  uninstall entry, Start-menu shortcut and file-type registration are the same afterwards. G7.1 10/10 at f938d87 with
  0.1.0.12 installed (scoreboard/2026-12-17-update-drill-f938d87); this is also the first drill run of the update route
  of DEC-066.
- **What real use showed** (DEC-068, the owner's request of 2026-12-21: more optimisations, ideas and bug fixes), released
  in v0.1.0.13. From the installed copy's own log, each reproduced first: one file no longer queues the folders beside
  it (playback ran on into them); an opened folder queues its whole tree, and a very large queue goes to the engine as
  one list (6,001 files: about a second, not all in after 50 s before); an animated GIF no longer brings the folder's
  pictures along; a failure says when a file is still downloading and offers Try again; a folder is no longer called
  empty or in use; a large Explorer selection stays one queue on a busy PC. New: Ctrl+C copies the frame, cover or
  photo, and dropped shortcuts are followed. The log is quiet while all is well. Cases 71, 73 to 77 fail on v0.1.0.12 and
  pass after; 72 (a season goes on where it was left) passes on both. The 69 cases without a time in them pass (51
  once ran out of its 3 s in a parallel run and then passed 17 of 17). Release gate 5/5 (2026-12-21-release-44173ca);
  the published manifest's signature verifies, its hash matches the installer, and `releases/latest/download/` serves
  it. Timed cases 32, 39, 52, 53, 56 and 76 (all pass on v0.1.0.14): the PC was 55 to 80 % busy with other work, and
  v0.1.0.12 missed the same limits; alternating runs of both builds showed no difference beyond the noise (HEIC gap 418
  to 632 ms against 422 to 680), and 76 passed 3 of 3 against 0 of 3 for v0.1.0.12. Not checked by hand: pasting a
  copied picture.
- **The review of 2026-12-26** (DEC-069, the owner's request: optimisations, ideas and bug fixes, an adversarial audit, then the
  release), released in v0.1.0.14; the 47 points are in `CHANGELOG.md`. Cases 78 to 117 are new; those for a fault failed
  before its fix. On the shipped `dist` build all 117 pass, the timed ones included. The audit read the whole difference
  again and attacked the finished build (23 cases of its own, probes for closing and shutting down, settings from
  v0.1.0.13 and back, 5,440 random actions, memory by activity); its valid findings are fixed. Update drill 10/10,
  robustness 9/9, release gate 5/5 (2026-12-27-release-6428a66). The published manifest's signature verifies, its hash
  matches the installer, `releases/latest/download/` serves it, and the program in the published zip passes 59 cases.
  *Faster tests:* the 77 cases of v0.1.0.13 took 408 s; the 117 of now take 148 s, on the same limits. *Not checked:*
  sound, looks and motion, real monitors and a real shutdown of Windows (its messages were sent by hand), and that the
  pointer vanishes on the screen (test windows are off-screen). Known and left: two presses of N within about 20 ms can
  count as one; a queue of tens of thousands of files that are all gone keeps the window busy until it is through.
- **JPEG XL and other picture formats** (DEC-070, the owner's request of 2026-12-27), released in
  v0.1.0.15 with the owner's word. The published manifest's signature verifies, its hash and size match the installer,
  `releases/latest/download/` serves it, and the program in the published zip passes its self-check, JPEG XL included.
  (Its build-info says "dirty", as v0.1.0.14's does: GitHub's build rewrites `THIRD-PARTY-NOTICES.md` with the same text.) Release gate 5/5 (2026-12-27-release-008e204); case 118 is new. The owner was
  using the PC, so everything ran on one processor: 111 of the 118 cases pass there, and case 51 when run alone. 32, 52, 53,
  55 and 56 miss their time limits on one processor, as v0.1.0.13 does under the same condition: rerun them when the PC
  is free. Case 117 (a damaged cover) failed 2 of 6 times there, but the cover was right each time: the program had gone
  back to the start view while its first film opened (DEC-071). Fixed; 117 passes 20 of 20 and all 113 cases without
  the five speed cases pass on one processor. Case 119 is new. *Not checked:* camera RAW files
  of the 15 added types (none here), looks, the installer on a PC without MediaForm.
- **Thumbnails in Explorer** (DEC-072, the owner's request of 2026-12-30), released in v0.1.0.16 with the
  owner's word; the published manifest's signature verifies, its hash and size match the installer, and the program in the
  published zip passes its self-check and `mfcheck thumbs`: `mf_thumbs.dll` for
  JPEG XL and the types the engine decodes. `mfcheck thumbs` 32 of 32 by their pixels (28 pictures, 4 that are none);
  through Explorer's own service, registered for a moment on this PC, a `.jxl` and a `.tga` had no thumbnail before and the
  right one after. Registration round trip clean over 107 keys (G4.3), update drill 11/11, with the library held by another process
  during the update and the uninstall. *Not checked:* how they look in an Explorer window, the installer test (G7.3) on
  a PC without MediaForm. Release gate 5/5 (2026-12-30-release-7b1d435). 115 of the 119 interface cases pass on a PC 80 to
  98 % busy with other work; 90 passed 6 of 6 afterwards, and the speed cases 32, 53 and 56 miss their limits on v0.1.0.15
  just as on this version (three alternating runs each): rerun them when the PC is free.
- **Case 14 failed once** (2026-12-13, then passed 3/3): its Q closed the app with exit code 0. The app reads Ctrl from
  the real keyboard (`GetKeyState`) and Ctrl+Q closes, so a Ctrl pressed on the PC during a run is the likely cause;
  not confirmed. Keep the keyboard free during UI runs.
- **Photo timing cases 52 and 56 are unsteady on this PC** (2026-12-14 and 15): 52 (held browsing) failed with gaps of
  540 to 1247 ms against 150, also with the build of v0.1.0.7, and passed alone (67 ms); 56 (first photo) failed twice,
  then passed. A hung test encode (ffmpeg, AMD AV1, started 2026-12-12) was running all along; not confirmed as the
  cause. Rerun both when the PC is quiet. 53 (held HEIC browsing) is unsteady the same way: on 2026-12-16 it failed
  once in the whole suite (342 ms against 300) and once in 4 runs alone, on 0a2ed34 as on the DEC-064 build.
- **M8:** the owner's library scan, sign-off and version 1.0.
