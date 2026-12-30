# MediaForm user guide

## Opening media

- Double-click a file MediaForm is registered for, drag files onto the window, or press **Ctrl+O** (**Ctrl+Shift+O**
  for a folder). Several files become the queue, in name order.
- A file opened while MediaForm is already open plays in that window. Selecting many files in Explorer and pressing
  Enter puts exactly those files in the queue. "Add to MediaForm queue" in Explorer's menu adds instead of replacing.
- With **Queue the other files in the folder** on (Settings), one file brings the rest of its folder along (not the
  folders beside it).
- A folder brings the videos and music of all its sub-folders, each folder's own files first, and goes on at the file
  you stopped in. A folder of photos opens as photos.
- A file that is still downloading or copying says so: **Try again**, or **Space**, plays it once it is complete.

## Playing

The controls appear when the mouse moves and fade after 1.75 seconds while a video plays. Click the
picture to pause, double-click it for full screen. The seek bar shows a preview of the frame under the pointer.
**Subtitles and audio** (the CC button) lists the tracks and lets you add a subtitle file; dropping a subtitle file
on a playing video adds it too, and a video and its subtitles can be dropped or opened together. **Speed**, the **queue**
(loop, shuffle, remove, clear) and **More** (always on top, screenshot, copy picture, show in folder, Settings) are on the
right. **Ctrl+C** copies the frame, cover or photo on screen, to paste elsewhere.

In an open menu, the queue or Settings, the arrow keys, **Page Up** and **Page Down**, **Home** and **End** move, **Enter**
chooses and **Esc** closes; **Delete** takes a file out of the queue. See the README for every key.

## When a file ends

The queue plays on by itself, and a video shows the name of what plays next for a moment. When the last file has
played, the picture dims and a **Replay** button appears in the middle; after a queue of several files ("End of
queue") it plays the queue again from the start. Switch off **Play the next file automatically** in Settings to stop
after every file instead; the button **Next: …** then plays the next one.

## Picking up where you stopped

Files of five minutes or more reopen where you stopped, with "Resumed from 12:34 · Start over"; shorter ones, and films
seen to their last minute, start at the beginning. Your place is also kept when Windows shuts down, and while a film plays
it is saved every minute and whenever you pause, so even a crash or a power cut costs little. Switch this off in Settings
under **Remember where I stopped**.

## Music

Files without a picture show their cover (or a music note) with title, artist and album; the controls stay visible.

## Photos

Open a photo (JPEG, JPEG XL, PNG, HEIC, WebP, AVIF, TIFF, BMP, JPEG XR, JPEG 2000, Photoshop, Targa, OpenEXR, Radiance
HDR, DDS, QOI, PCX, PPM, icons, camera RAW) and the photos of its folder become a strip in name order; open several and exactly those are the strip. **Left** and **Right** (or the bar's arrows)
move one photo, **Home** and **End** to the ends; hold an arrow and they run past like a film, up to 20 a second.

- **Zoom:** the mouse wheel zooms around the pointer, **+** and **−** around the middle, **1** shows actual pixels,
  **0** fits the photo to the window (or click the zoom level on the bar). Drag a zoomed photo, or use the arrows, to
  move around it; **Page Up** and **Page Down** still go to the previous and next photo.
- **Turn:** **R** turns the view a quarter clockwise, **Shift+R** back. The file itself is never changed.
- **Slideshow:** **S**, **Space** or the bar's slideshow button; the next photo comes every 4 seconds (2, 4, 8 or 15
  in Settings → Photos), the screen stays on, and **Esc** ends it.
- **Menu:** a right-click, or **More** on the bar: copy the photo, show it in its folder, turn, zoom, full screen.

The bar hides after a moment, as over a film; move the mouse to bring it back.

HEIC (iPhone photos), AVIF and camera RAW need free Microsoft Store extensions that Windows usually has; when one is
missing, MediaForm says which and offers its Store page. JPEG XL needs nothing. Of an animated JPEG XL the first picture
shows, and of a Photoshop file the flattened picture it holds. Animated GIFs play like short videos.

Explorer shows thumbnails of the pictures Windows cannot read by itself (JPEG XL, Photoshop, Targa, OpenEXR and the like)
once MediaForm is registered for media files. If another program already makes them for a type, that one stays.

## Mini player

**Ctrl+M** or the mini-player button: a small window that stays on top. Move it by dragging; double-click or press
**Esc** to go back. It opens where you last left it, on any of your monitors, and takes the shape of each video. Music shows
its cover, or its title. A photo opens in the normal window.

## Making MediaForm the default

Settings → **Register MediaForm for media files** adds MediaForm to Windows' list of players and photo viewers.
Windows then asks, or choose it under **Choose defaults in Windows Settings**. MediaForm never makes itself the
default. **Remove registration** takes everything back out exactly. If you move a portable copy to another folder, it
registers its new place by itself the next time it plays something.

## Updates

Each time it starts, MediaForm asks GitHub whether a newer version exists. When one does, a banner under the title bar
says so: **Install now** downloads it, checks it against MediaForm's signature, closes MediaForm, installs it quietly
and opens it again where playback was; **Later** hides the banner until the next start; **What's new** opens the
release notes. During playback the banner shows and hides with the controls. The same update is offered in Settings
(a dot on **More** points to it), and nothing is downloaded until you choose to install. The check can be turned off
in Settings.

## Where things are kept

Settings, resume positions and logs: `%APPDATA%\MediaForm`. Screenshots: `Pictures\MediaForm`. The program:
`%LOCALAPPDATA%\Programs\MediaForm` (installer) or any folder (portable zip). Uninstalling leaves your settings.

If MediaForm ever stops because of an internal error, it says so and names the file with the details
(`%APPDATA%\MediaForm\logs\error.log`); nothing is sent anywhere.
