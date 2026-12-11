# MediaForm user guide

## Opening media

- Double-click a file MediaForm is registered for, drag files onto the window, or press **Ctrl+O** (**Ctrl+Shift+O**
  for a folder). Several files become the queue, in name order.
- A file opened while MediaForm is already open plays in that window. Selecting many files in Explorer and pressing
  Enter puts exactly those files in the queue. "Add to MediaForm queue" in Explorer's menu adds instead of replacing.
- With **Queue the other files in the folder** on (Settings), one file brings the rest of its folder along.

## Playing

The controls appear when the mouse moves and fade after two and a half seconds while a video plays. Click the
picture to pause, double-click it for full screen. The seek bar shows a preview of the frame under the pointer.
**Subtitles and audio** (the CC button) lists the tracks and lets you add a subtitle file; dropping a subtitle file
on a playing video adds it too. **Speed**, the **queue** (loop, shuffle, remove, clear) and **More** (always on top,
screenshot, show in folder, Settings) are on the right. See the README for every key.

## Picking up where you stopped

Files of five minutes or more reopen where you stopped, with "Resumed from 12:34 · Start over". Switch this off in
Settings under **Remember where I stopped**.

## Music

Files without a picture show their cover (or a music note) with title, artist and album; the controls stay visible.

## Mini player

**Ctrl+M** or the mini-player button: a small window that stays on top. Move it by dragging; double-click or press
**Esc** to go back.

## Making MediaForm the default

Settings → **Register MediaForm for media files** adds MediaForm to Windows' list of players. Windows then asks, or
choose it under **Choose defaults in Windows Settings**. MediaForm never makes itself the default. **Remove
registration** takes everything back out exactly. If you move a portable copy to another folder, it registers its new
place by itself the next time it plays something.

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
