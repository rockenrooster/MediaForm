# Changelog

All notable changes to MediaForm are documented here. Each version's section is its release notes.

## Unreleased

## 0.1.0.16 - 2026-12-30

- **Thumbnails in Explorer** for the pictures Windows cannot show by itself: JPEG XL, Photoshop, Targa, JPEG 2000, OpenEXR, Radiance HDR, DDS, QOI, PCX, SGI, PPM and its relatives. They come with the file types (Settings → **Register MediaForm for media files**, or the installer's option) and go with them. A type that another program already draws is left to it.

## 0.1.0.15 - 2026-12-27

- **JPEG XL pictures** (`.jxl`) open as photos, with nothing to install: MediaForm brings its own decoder. Transparency, wide colours and turned pictures are right; of an animated one the first picture shows.
- **More picture formats** open as photos too: JPEG 2000, Photoshop, Targa, OpenEXR, Radiance HDR, DDS textures, QOI, PCX, SGI, PPM and its relatives, and cursors. They can be browsed, zoomed, turned and copied as every other photo.
- **More camera RAW files:** Canon CRW, Nikon NRW, Sony SR2 and SRF, Hasselblad 3FR and FFF, Phase One IIQ, Leica RWL, Kodak, Mamiya, Minolta, Epson, Leaf and Sigma.
- A JPEG XL picture whose name ends in another photo type, such as `.jpg`, is recognised and shown.
- A film that MediaForm is started with has the window from the first moment. On a slow or busy PC MediaForm could go back to the start view while the film was still opening.

## 0.1.0.14 - 2026-12-27

### Your place and your settings

- Shutting down, restarting or signing out of Windows while MediaForm is open keeps your place in the film, the volume, the recent files and the window's position. Before, all of it was lost.
- A crash or a power cut costs at most a minute of your place in a film: it is saved every minute and whenever you pause. Before, a film that had been resumed lost its place altogether.
- Short clips always start at the beginning. They went on where they were left when another file had been opened in the same window. For the same reason, an opened season folder could go on at an episode you had only looked into; it now goes on at the right one.
- Removing the film that plays from the queue keeps your place in it.
- An installer that is run while MediaForm is open closes it properly, with your place kept.
- A window that was maximised and then closed while minimised opens maximised again.

### Opening files

- A file opened in the moment the last window closes now opens. Before, nothing happened.
- A video opened or dropped together with its subtitle file plays with those subtitles. The subtitle file became a queue item of its own, often the first, and failed.
- Several files opened at once while MediaForm starts on a busy PC are the queue, all of them and nothing else. Other files of the folder could end up in it.
- Videos and photos selected together in Explorer play the videos. A photo among them stopped the queue for good, and if it came first the videos never played.
- Subtitles opened while no video is open say what to do, and leave what plays alone.
- A recent file on a network share that does not answer no longer freezes the window.
- When a file cannot be played after another one, the message names the right file and shows in full, over several lines if it is long, and the controls of the film before it are gone. They stayed on screen and did nothing.
- In a short window the start view shows as many recent files as fit, below the update message; the last ones ran out of the window.

### Full screen and the mini player

- Going straight from full screen to the mini player, or the other way, and then back gives you your window as it was. It came back without a frame, as large as the screen or as small as the mini player.
- Full screen no longer stays above every other window after the mini player.
- The mini player opens where you last left it on any monitor; before, only on the one the main window is on.
- The mini player takes the shape of each video. After an upright clip, the next one played in a tall window with black bars.
- The mini player's right-click menu works, and so does "Start over" there. Both ignored every click.
- A photo opened while the mini player shows opens in the normal window. It gave a black mini window with buttons that did nothing.
- The mini player shows music: the album cover, or a note with the title and the artist. It was an empty dark box.
- The mouse pointer disappears together with the controls over a film. A pointer at rest stayed on the picture.

### Keyboard

- Space pauses again after you have used Tab and then the mouse. It pressed the button Tab had reached, although nothing showed that any more: often it muted the sound.
- Holding a key no longer switches things on and off many times a second: Space, F, M, N and all others that switch something act once. Seeking, volume, speed, frames and photos still run on.
- Alt+Enter switches full screen.
- C brings back the subtitles that were showing, not the first in the list; the first time, the ones the file marks as its default. In a file without subtitles, C and V say so.
- Turning the volume up while muted unmutes for good; the next start was muted again.
- End does nothing in a file whose length is not known; it jumped to the start.
- Settings and the queue work with the keyboard: the arrows, Page Up and Down, Home and End go through all rows, Enter or Space uses one, and Delete takes a file out of the queue. The arrows changed the volume, and Tab reached only the rows in view.

### Menus and messages

- Menus with more rows than fit scroll with the wheel and the arrow keys. A film with many subtitle tracks hid the last ones and "Add subtitle file…", a small window hid Settings, and the wheel changed the volume.
- The title of a menu page ("‹ Speed") goes back when you click it.
- Clicks no longer go through an open panel or menu to the buttons under it. A click beside the queue's buttons could open the speed menu, and the lower part of the panel's close button could play a file.
- Messages are as wide as their text, also for Japanese or Chinese titles. Names that are cut off in the queue, a menu or the recent files show in full when the mouse rests on them.
- Tracks are named as you know them: SRT, PGS, VobSub, AC-3, E-AC-3, TrueHD and so on.
- "Show subtitles automatically" takes effect at once, also for the film that plays; it waited for the next start.
- In high contrast, the row under the mouse is marked in menus and in Settings.

### Photos and upright clips

- Photos have a menu of their own on a right-click and under More: copy, show in folder, turn, actual size, slideshow, full screen. The film's menu came up, and its Speed and Loop changed the player in the background.
- The controls over a photo hide like those over a film, also during a slideshow, and come back when you move the mouse, zoom or turn.
- Upright clips from a phone: the mini player has their shape, and seek-bar previews, copied pictures and screenshots are no longer lying on their side.

### Music

- From one song to the next the view changes once, to the new cover. It flickered between the old picture, a note and the new cover in the size of the window.
- A song whose album cover is damaged shows the note. It got the last picture of the film before it as its cover.
- In a minimised window the next song starts at once; there was a gap of a quarter of a second.

### Speed and size

- Music uses about a third of the processor time it did while the window shows, and large album covers no longer make the window stutter when you pause or resize it.
- Songs with large covers need half the memory they did.
- Dropping or opening thousands of files at once no longer holds up the window: 20,000 files are sorted in less than a tenth of a second instead of more than a whole one.
- In a queue of more than 65,536 files every row plays its own file.
- The installer of an update (17 MB) is deleted once it has done its work.

## 0.1.0.13 - 2026-12-21

- Opening a file no longer queues the folders beside it. After the last file, playback ran on into them, or ended with a message such as "“Extras” is empty" instead of the Replay button.
- Opening a folder queues the videos and music of all its sub-folders at once, each folder's own files first. Hidden folders, such as a drive's recycle bin, stay out. Folders that hold only photos open in the photo viewer, sub-folders included.
- An animated GIF opens alone. It brought the photos of its folder into the queue, and playback stayed on the first of them.
- Very large folders and selections open at once. 6,000 files were not all in the queue after 50 seconds; now it takes about one.
- A file that is still downloading says so, with a Try again button (or Space) that plays it once it is complete.
- Ctrl+C copies the video frame, the album cover or the photo on screen (also under More).
- A shortcut dropped on MediaForm opens what it points to.
- Many files selected in Explorer stay one queue on a busy PC; the later ones could replace the earlier ones.
- After a file could not be played, the play button no longer shows a pause sign.

## 0.1.0.12 - 2026-12-17

- A folder or a photo on a network share that does not answer no longer freezes the window (it could for minutes), and whatever you open meanwhile opens at once.
- When a file cannot be played, the message names the right file and says when it was not found, is empty, or could not be read; before, a file that failed at once was often called "The file", or given the name of the file before it.
- The Windows media overlay shows the cover picture of what plays.
- The mini player can be resized by dragging its top or bottom edge.
- Settings survive a power cut right after they were saved. With "Open files in the window that is already open" off, each window keeps the changes the others made, and recent files from all of them.
- The update check reads the latest release's signed manifest directly instead of asking GitHub's API, which allows 60 requests an hour per network and could make the check fail.

## 0.1.0.11 - 2026-12-16

- Opening or dropping a folder plays its videos and music. Before, pictures in it, such as an album's cover.jpg, joined the queue, and playback stopped on the picture for good.
- A folder that holds only photos opens in the photo viewer.
- Screenshots of several frames within the same second are all saved, for example when stepping frame by frame; before, only the first was. The message after a screenshot now says whether it was saved.
- MediaForm no longer looks for program libraries in the folder of the file it opens, and Windows no longer shows "insert a disk" messages for files on an empty card reader or disc drive.

## 0.1.0.10 - 2026-12-16

- The seek bar can be used as soon as a file starts playing. Before, it could stay grey and ignore the mouse for a while (with music files, always) until something else happened, such as a pause.
- Moving the mouse onto the hidden controls shows the seek bar's time and preview at once, and the bar shows where playback is now instead of jumping there a moment later. Paused after the controls had hidden, the bar shows where playback stopped.
- Leaving a long video with Next, Previous or by closing the window while the controls were hidden remembers where you were again; before, the spot could be forgotten. Previous restarts the current file past its first 3 seconds also when the controls were hidden, and the Windows media overlay keeps the right time.
- Opening a file no longer holds up the window for about 70 ms while Windows adds it to the recent files.
- Music playing with the window minimised uses about a third of the processor time it did.

## 0.1.0.9 - 2026-12-15

- When the last file has played, the picture dims and a large Replay button appears in the middle. After a queue of several files it says "End of queue", and Replay plays the queue again from the start.
- New setting: Play the next file automatically (on by default). Turned off, every file stops at its end and offers "Next: …".
- When the queue moves on to the next video by itself, its name shows for a moment.
- The controls now always come back when a video ends; before, they could stay hidden. The seek bar now shows the end.

## 0.1.0.8 - 2026-12-13

- Music with cover art that is not square (a wide video still, a tall poster) shows the picture in its own shape; before, it was squeezed into a square.

## 0.1.0.7 - 2026-12-13

- While a video plays, the controls fade 1.75 seconds after the mouse stops moving, where before they waited 2.5 seconds.

## 0.1.0.6 - 2026-12-13

- Video and music keep playing smoothly while other programs keep the processor busy: MediaForm now asks Windows to run it ahead of ordinary programs. Under a full load in testing, a 1080p60 video dropped no frames, where before it dropped about one frame in sixteen.

## 0.1.0.5 - 2026-12-11

- Photos: MediaForm opens photos in its own view. A folder becomes a strip in name order; hold an arrow and it runs through them like a film, up to 20 a second. Zoom with the wheel or + and −, drag to move around, R to turn the view, and S for a slideshow (Settings → Photos sets its pace). JPEG, PNG, HEIC, WebP, AVIF, TIFF, BMP, JPEG XR, icons and camera RAW, through Windows' own decoders; a missing Microsoft Store extension is named with a link to it. Photo types are registered with the others (Windows Settings still decides the default).

## 0.1.0.4 - 2026-12-11

- When the graphics driver restarts or updates itself during playback, the picture comes back by itself within moments, at the same place and paused or not as it was. Before, the video stayed black until MediaForm was started again.
- A file continued after an update no longer also shows "Resumed from".

## 0.1.0.3 - 2026-12-10

- A file opened into a window that started without one (double-clicked in Explorer, dropped, or chosen with Open file) plays and shows its picture; before, it stayed on loading. A music file's cover shows in that case too.

## 0.1.0.2 - 2026-12-10

- Double-clicking different files in quick succession opens each one at once; only a multi-selection opened together becomes one queue.
- When an update is out, a banner says so: Install now downloads it, checks its signature, closes MediaForm, installs it and opens it again where you were. Later hides it until the next start; What's new opens the release notes.
- The window without a file has a Settings button beside Open file.
- Scrolling Settings past its end no longer scrambles the rows.

## 0.1.0.1 - 2026-12-10

- The update check runs each time MediaForm starts instead of once a day.

## 0.1.0.0 - 2026-12-10

First release. A fast, light media player for Windows on the mpv engine, meant to replace the Windows 11 Media Player app for everyday playback.

- Plays the common video and audio formats (H.264, HEVC, AV1, VP9, MPEG-2/4, ProRes, WMV; AAC, MP3, FLAC, Opus, WAV, WMA, AC-3 and more, in MP4, MKV, WebM, MOV, AVI, TS and others), decoding on the graphics card where it can.
- One quiet window: several files become a queue in natural name order, and optionally a single file brings its folder along; long files resume where you stopped.
- Subtitles (embedded, next to the video, or dropped on the window), audio tracks, chapters, speed, loop and shuffle, screenshots.
- Seek-bar previews, a mini player, full screen, always on top, the Windows media overlay and media keys, taskbar buttons.
- File types registered per user at install; Windows Settings decides the default player, MediaForm never takes it.
- Built-in updater: once a day it asks GitHub for a newer version and shows a dot on More; it installs only when you click Download and install, after checking the installer against MediaForm's signature, and playback continues where it was.
- Runs on MediaForm's own LGPL build of the mpv engine (`engine-0.42.0-mf2`): 45 MB, its first picture about 30 % sooner and about 40 % less memory than the prebuilt engine.
- Installer (per user, no administrator rights) or a portable zip. The installer is not Authenticode-signed, so Windows SmartScreen may warn on first run: More info, then Run anyway.
