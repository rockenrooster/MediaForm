//! The engine session: observers, the event pump, and asynchronous commands (plans/01-engine.md
//! §6–§7). After start-up the UI thread only uses the asynchronous calls (PLAN D8); the synchronous
//! ones are reachable through `blocking`, which asserts in debug builds when called on that thread.

use std::path::Path;
use std::thread::ThreadId;

use mf_engine::{Event, Handle, MpvError, Node};

use crate::props::{ALL, Prop};

/// Reply ids at or above this value belong to commands; below it, to observed properties.
const FIRST_REPLY: u64 = 1000;

/// The most events one `drain` returns, so a flood (thousands of queued files) leaves room for input and painting.
/// A caller that got this many asks again: the engine signals only new events, not ones still waiting.
pub const DRAIN_MAX: usize = 4096;

pub struct Player {
    handle: Handle,
    next_reply: u64,
    ui_thread: Option<ThreadId>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenMode {
    /// Stop what is playing and play this.
    Replace,
    /// Add to the end of the queue.
    Append,
}

impl Player {
    /// Wraps a started core and registers the observers.
    pub fn new(handle: Handle) -> Result<Player, MpvError> {
        for p in ALL {
            handle.observe_property(p as u64, p.name(), p.format())?;
        }
        Ok(Player {
            handle,
            next_reply: FIRST_REPLY,
            ui_thread: None,
        })
    }

    /// From now on, synchronous calls on the current thread are a bug (checked in debug builds).
    pub fn bind_ui_thread(&mut self) {
        self.ui_thread = Some(std::thread::current().id());
    }

    fn on_ui_thread(&self) -> bool {
        self.ui_thread == Some(std::thread::current().id())
    }

    /// A synchronous call. Not for the UI thread after start-up.
    pub fn blocking<T>(&self, f: impl FnOnce(&Handle) -> T) -> T {
        debug_assert!(
            !self.on_ui_thread(),
            "blocking engine call on the UI thread (PLAN D8)"
        );
        f(&self.handle)
    }

    /// A synchronous call that is known to return at once (reading a cached property, development
    /// dumps). Use sparingly and say why.
    pub fn blocking_allowed<T>(&self, _why: &str, f: impl FnOnce(&Handle) -> T) -> T {
        f(&self.handle)
    }

    /// A clone of the handle for another thread (the render thread, the thumbnail worker).
    pub fn handle_for_thread(&self) -> Handle {
        self.handle.clone()
    }

    /// The events waiting now, at most `DRAIN_MAX` (never blocks).
    pub fn drain(&mut self) -> Vec<Event> {
        let mut out = Vec::new();
        while let Some(ev) = self.handle.wait_event(0.0) {
            out.push(ev);
            if out.len() >= DRAIN_MAX {
                break;
            }
        }
        out
    }

    fn reply(&mut self) -> u64 {
        self.next_reply += 1;
        self.next_reply
    }

    /// An asynchronous command; a failure arrives later as a command reply with an error.
    pub fn command(&mut self, args: &[&str]) -> u64 {
        let id = self.reply();
        let _ = self.handle.command_async(id, args);
        id
    }

    pub fn set(&mut self, name: &str, value: Node) -> u64 {
        let id = self.reply();
        let _ = self.handle.set_property_async(id, name, &value);
        id
    }

    pub fn set_str(&mut self, name: &str, value: &str) -> u64 {
        self.set(name, Node::str(value))
    }

    /// Asks for a property; the value arrives as `Event::GetPropertyReply`.
    pub fn request(&mut self, name: &str) -> u64 {
        let id = self.reply();
        let _ = self.handle.get_property_async(id, name, mf_engine::Format::Node);
        id
    }

    pub fn request_position(&mut self) -> u64 {
        let id = self.reply();
        let _ = self
            .handle
            .get_property_async(id, "time-pos", mf_engine::Format::Double);
        id
    }

    /// Opens files. With more than one file the queue is exactly those files (the folder is not
    /// added); with one, the folder's files of the same kind are queued when the setting is on.
    pub fn open(&mut self, paths: &[String], mode: OpenMode) {
        let Some(first) = paths.first() else { return };
        let several = paths.len() > 1;
        match mode {
            OpenMode::Replace => {
                // A file the user opens plays, also from pause (DEC-019).
                self.set("pause", Node::Flag(false));
                self.load(first, "replace", several);
                for p in &paths[1..] {
                    self.command(&["loadfile", p, "append"]);
                }
            }
            OpenMode::Append => {
                for p in paths {
                    self.load(p, "append+play", false);
                }
            }
        }
    }

    /// Opens one file without the others of its folder, whatever the setting says.
    pub fn open_alone(&mut self, path: &str) {
        self.set("pause", Node::Flag(false));
        self.load(path, "replace", true);
    }

    /// `loadfile`; `alone`: without the files of its folder. Those are only ever files: the engine would queue the
    /// folder's sub-folders too, and run on into them after its last file (DEC-068). A file of a type MediaForm does not
    /// queue (an animated GIF) comes alone: the engine would bring the folder's pictures along, and stay on the first.
    fn load(&mut self, path: &str, how: &str, alone: bool) {
        let options = if alone || crate::filetypes::kind_of(path).is_none() {
            "directory-mode=ignore,autocreate-playlist=no"
        } else {
            "directory-mode=ignore"
        };
        self.command(&["loadfile", path, how, "-1", options]);
    }

    /// Opens the files of a folder (`filetypes::expand`) as one list: the engine starts at the file it kept a position
    /// for, so a season goes on where it was left. Returns the command's reply id: `list` can go then, and a folder that
    /// replaces plays from pause only then (`set_pause`). Any sooner, a file that has ended would pause again before the
    /// engine, which reads the list beside its other work, has put the folder in its place.
    pub fn open_folder(&mut self, files: &[String], mode: OpenMode, list: &Path) -> Option<u64> {
        let how = match mode {
            OpenMode::Replace => "replace",
            OpenMode::Append => "append+play",
        };
        self.load_list(files, how, list)
    }

    /// Opens many chosen files: the first plays, as with `open`, and the rest follow as one list.
    pub fn open_many(&mut self, files: &[String], mode: OpenMode, list: &Path) -> Option<u64> {
        if mode == OpenMode::Append {
            return self.load_list(files, "append+play", list);
        }
        self.open_alone(files.first()?);
        self.load_list(&files[1..], "append", list)
    }

    /// One `loadlist` instead of a `loadfile` each. The engine reports its whole queue again after every change: 6,000
    /// files added one by one were not all in after 50 s. The list goes through a file because the engine keeps the list's address
    /// with every entry, and as a `file://` address because it would otherwise note a resume point for the list's own
    /// folders. `None`: the list could not be written, and the files went one by one.
    fn load_list(&mut self, files: &[String], how: &str, list: &Path) -> Option<u64> {
        let mut text = String::from("#EXTM3U\n");
        for f in files {
            text.push_str(f);
            text.push('\n');
        }
        if let Err(e) = std::fs::write(list, text) {
            crate::log::warn(&format!("the queue's list could not be written: {e}"));
            if how == "replace" {
                self.set("pause", Node::Flag(false));
            }
            for (i, f) in files.iter().enumerate() {
                self.load(f, if i == 0 { how } else { "append" }, true);
            }
            return None;
        }
        let address = format!("file://{}", list.to_string_lossy().replace('%', "%25"));
        Some(self.command(&["loadlist", &address, how]))
    }

    pub fn set_pause(&mut self, pause: bool) {
        self.set("pause", Node::Flag(pause));
    }

    pub fn seek_absolute(&mut self, seconds: f64, exact: bool) -> u64 {
        let t = format!("{:.3}", seconds.max(0.0));
        self.command(&[
            "seek",
            &t,
            if exact {
                "absolute+exact"
            } else {
                "absolute+keyframes"
            },
        ])
    }

    /// Exact: with long keyframe intervals a keyframe seek can land several seconds away (DEC-019).
    pub fn seek_relative(&mut self, delta: f64) -> u64 {
        let t = format!("{delta:.3}");
        self.command(&["seek", &t, "relative+exact"])
    }

    pub fn seek_percent(&mut self, percent: f64) -> u64 {
        let t = format!("{:.3}", percent.clamp(0.0, 100.0));
        self.command(&["seek", &t, "absolute-percent+exact"])
    }

    pub fn set_volume(&mut self, volume: f64) {
        self.set("volume", Node::Double(volume.clamp(0.0, 100.0).round()));
    }

    pub fn set_mute(&mut self, mute: bool) {
        self.set("mute", Node::Flag(mute));
    }

    pub fn set_speed(&mut self, speed: f64) {
        self.set("speed", Node::Double(speed));
    }

    /// Moving through the queue plays the new item, also from pause (DEC-019).
    pub fn next(&mut self) {
        self.set("pause", Node::Flag(false));
        self.command(&["playlist-next"]);
    }

    pub fn prev(&mut self) {
        self.set("pause", Node::Flag(false));
        self.command(&["playlist-prev"]);
    }

    pub fn play_index(&mut self, index: usize) {
        self.set("pause", Node::Flag(false));
        let i = index.to_string();
        self.command(&["playlist-play-index", &i]);
    }

    pub fn frame_step(&mut self, forward: bool) {
        self.command(&[if forward { "frame-step" } else { "frame-back-step" }]);
    }

    pub fn set_track(&mut self, kind: &str, id: Option<i64>) {
        let prop = match kind {
            "audio" => "aid",
            "sub" => "sid",
            _ => "vid",
        };
        match id {
            Some(i) => self.set(prop, Node::Int64(i)),
            None => self.set_str(prop, "no"),
        };
    }

    pub fn set_hwdec(&mut self, on: bool) {
        self.set_str("hwdec", if on { "auto" } else { "no" });
    }

    pub fn stop(&mut self) {
        self.command(&["stop"]);
    }

    pub fn observes(&self, p: Prop) -> bool {
        ALL.contains(&p)
    }

    /// Per-container settings applied once a file has loaded (`file-format` known).
    pub fn apply_format_quirks(&mut self, file_format: &str) {
        let offset = seek_offset_for(file_format);
        self.set("hr-seek-demuxer-offset", Node::Double(offset));
    }
}

/// MPEG transport and program streams have no index: their demuxers land on the keyframe *after*
/// the target, so an exact seek could not decode back to it. Asking them for a point one second
/// earlier fixes that (G1.1 corpus rows `h264-ts`, `mpeg1-mpg`, `mpeg2-mpg`); other containers seek
/// precisely and keep exact seeks fast.
pub fn seek_offset_for(file_format: &str) -> f64 {
    let f = file_format.to_ascii_lowercase();
    if f == "mpegts" || f == "mpeg" || f.starts_with("mpegts,") || f == "mpegps" || f == "vob" {
        1.0
    } else {
        0.0
    }
}
