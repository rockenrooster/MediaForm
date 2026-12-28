//! `PlayerState` and the pure reducer that rebuilds it from engine events (plans/01-engine.md §6).

use mf_engine::{EndReason, Event, Node};

use crate::props::Prop;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Phase {
    /// The engine has not reported yet.
    #[default]
    Starting,
    /// Nothing loaded.
    Idle,
    Loading,
    Playing,
    Paused,
    /// The last item finished; its last frame stays on screen.
    Ended,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum MediaKind {
    #[default]
    Video,
    Audio,
    Image,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum LoopMode {
    #[default]
    Off,
    One,
    All,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Track {
    pub id: i64,
    pub kind: String,
    pub title: String,
    pub lang: String,
    pub codec: String,
    pub channels: i64,
    pub default: bool,
    pub selected: bool,
    pub external: bool,
    pub albumart: bool,
    pub image: bool,
    pub forced: bool,
}

impl Track {
    /// "English · E-AC-3 5.1", "Track 2 · SRT (external)".
    pub fn label(&self) -> String {
        let mut name = if !self.title.is_empty() {
            self.title.clone()
        } else if !self.lang.is_empty() {
            crate::lang::name(&self.lang)
        } else {
            format!("Track {}", self.id)
        };
        if !self.title.is_empty() && !self.lang.is_empty() {
            let lang = crate::lang::name(&self.lang);
            if !self.title.to_lowercase().contains(&lang.to_lowercase()) {
                name = format!("{name} ({lang})");
            }
        }
        let mut detail = crate::format::codec(&self.codec);
        if self.kind == "audio" && self.channels > 0 {
            let ch = match self.channels {
                1 => "mono".to_string(),
                2 => "stereo".to_string(),
                6 => "5.1".to_string(),
                8 => "7.1".to_string(),
                n => format!("{n} ch"),
            };
            detail = format!("{detail} {ch}");
        }
        let mut s = if detail.is_empty() {
            name
        } else {
            format!("{name} · {detail}")
        };
        if self.external {
            s.push_str(" (external)");
        }
        if self.forced {
            s.push_str(" (forced)");
        }
        s
    }
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Chapter {
    pub time: f64,
    pub title: String,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct QueueEntry {
    pub id: i64,
    pub path: String,
    pub title: String,
    pub current: bool,
}

impl QueueEntry {
    /// The title, or the file name without its folder.
    pub fn display(&self) -> String {
        if !self.title.is_empty() {
            return self.title.clone();
        }
        file_name(&self.path)
    }
}

/// The last path component of a path or URL, or the whole text.
pub fn file_name(path: &str) -> String {
    path.rsplit(['\\', '/'])
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or(path)
        .to_string()
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Metadata {
    pub title: String,
    pub artist: String,
    pub album: String,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct PlayerState {
    pub phase: Phase,
    pub path: String,
    /// `path` is that of the file that started last. The engine tells it a little later, on a busy PC even after the file
    /// has loaded; until then it is the path of the file before.
    pub path_told: bool,
    /// A file has started and not ended yet.
    pub file_open: bool,
    pub media_title: String,
    pub kind: MediaKind,
    pub duration: f64,
    pub seekable: bool,
    pub position: f64,
    pub buffering: bool,
    pub seeking: bool,
    pub paused: bool,
    pub idle: bool,
    pub eof: bool,
    pub tracks: Vec<Track>,
    pub aid: Option<i64>,
    pub sid: Option<i64>,
    pub vid: Option<i64>,
    /// The subtitles shown last in this file, also while they are off.
    last_sub: Option<i64>,
    pub chapters: Vec<Chapter>,
    pub chapter: Option<i64>,
    pub queue: Vec<QueueEntry>,
    pub queue_pos: Option<usize>,
    pub loop_mode: LoopMode,
    pub loop_file: bool,
    pub loop_playlist: bool,
    pub shuffle: bool,
    pub volume: f64,
    pub muted: bool,
    pub speed: f64,
    /// Playback of this file has started: what the engine told of its picture is about this file, not the one before.
    pub started: bool,
    /// The picture as it is stored; `picture_size` is how it shows.
    pub width: i64,
    pub height: i64,
    /// How far the picture is turned to be shown, in degrees clockwise.
    pub rotate: i64,
    pub hwdec: String,
    pub vo_configured: bool,
    pub albumart: bool,
    pub metadata: Metadata,
    /// The last failure: the engine's error code and the queue entry it was about (`failure` words it).
    pub error: Option<(i32, i64)>,
    /// Incremented each time a new file starts loading.
    pub file_serial: u64,
    /// The file finished loading (`FILE_LOADED`) and playback has started at least once.
    pub loaded: bool,
    /// This file started by itself because the one before it played to its end (not by next, previous or an open):
    /// the app names it once (DEC-063) and clears this.
    pub auto_started: bool,
    /// The last file ended by playing to its end; read by the next `START_FILE`.
    ended_at_eof: bool,
}

/// Something the app should do because of a state change.
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    /// A new file started loading.
    FileStarted,
    /// The file loaded; its facts are known.
    FileLoaded,
    /// Playback (re)started after load or seek.
    PlaybackRestarted,
    /// The file could not be played: the engine's error code and the queue entry (`PlayerState::failure` words it).
    Failed {
        code: i32,
        entry_id: i64,
    },
    /// The queue reached its end.
    QueueEnded,
    /// This queue entry played to its end, and the queue moves on by itself.
    PlayedToEnd {
        entry_id: i64,
    },
    /// Something visible changed.
    Changed,
    /// The engine is shutting down.
    Shutdown,
    LogLine {
        level: String,
        text: String,
    },
    CommandFailed {
        reply: u64,
        error: i32,
    },
    PropertyReply {
        reply: u64,
        name: String,
        value: Node,
    },
    /// A command finished, with its result if it has one (for example `screenshot-raw`).
    CommandResult {
        reply: u64,
        value: Node,
    },
}

impl PlayerState {
    /// The sentence for a failure and the file it is about: the file of the queue entry the engine named; when the queue
    /// does not hold it, because the engine tells the queue later than its events, the file that was `asked` for last, or
    /// the current path.
    pub fn failure(&self, code: i32, entry_id: i64, asked: Option<&str>) -> (String, String) {
        let entry = self.queue.iter().find(|e| e.id == entry_id);
        let path = entry.map(|e| e.path.as_str()).or(asked).unwrap_or(&self.path);
        let path = path.to_string();
        (crate::errors::end_file_message(code, &path), path)
    }

    pub fn new() -> PlayerState {
        PlayerState {
            volume: 100.0,
            speed: 1.0,
            idle: true,
            ..Default::default()
        }
    }

    /// The last item of a queue of several has played to its end: replay starts the queue again (DEC-063).
    pub fn queue_finished(&self) -> bool {
        let n = self.queue.len();
        self.phase == Phase::Ended && n > 1 && self.queue_pos.is_none_or(|p| p + 1 >= n)
    }

    /// Nothing is open, and what was opened after the file of number `since` is over. Until the engine takes a file up it
    /// says that it is idle, which is no news of that file: taken for it, the start view came between on a busy PC.
    pub fn nothing_open(&self, since: u64) -> bool {
        self.phase == Phase::Idle && self.path.is_empty() && !self.file_open && self.file_serial > since
    }

    /// This file is sound with a cover. Not before its own tracks are known: they are forgotten when a file starts, while
    /// what kind of file it is stays that of the file before until then.
    pub fn has_cover(&self) -> bool {
        self.kind == MediaKind::Audio && self.tracks_of("video").any(|t| t.albumart && t.selected)
    }

    /// The picture's width and height as it shows: a phone stores a portrait clip lying on its side, with a note to turn
    /// it. (0, 0) until the engine has told them.
    pub fn picture_size(&self) -> (i64, i64) {
        if self.rotate % 180 == 90 {
            (self.height, self.width)
        } else {
            (self.width, self.height)
        }
    }

    pub fn has_video(&self) -> bool {
        self.vid.is_some() && !self.albumart && self.width > 0
    }

    pub fn current_track(&self, kind: &str) -> Option<&Track> {
        let id = match kind {
            "audio" => self.aid?,
            "sub" => self.sid?,
            _ => self.vid?,
        };
        self.tracks.iter().find(|t| t.kind == kind && t.id == id)
    }

    /// What turning the subtitles on shows: the ones shown last in this file, else the ones the file marks as its
    /// default, else the first. None in a file without subtitles.
    pub fn subtitles_on(&self) -> Option<i64> {
        let first = |f: &dyn Fn(&Track) -> bool| self.tracks_of("sub").find(|t| f(t)).map(|t| t.id);
        first(&|t| Some(t.id) == self.last_sub)
            .or_else(|| first(&|t| t.default))
            .or_else(|| first(&|_| true))
    }

    pub fn tracks_of(&self, kind: &str) -> impl Iterator<Item = &Track> {
        self.tracks.iter().filter(move |t| t.kind == kind)
    }

    /// The title to show: the tag title for audio when present, else the engine's media title, else
    /// the file name.
    pub fn display_title(&self) -> String {
        if !self.metadata.title.is_empty() {
            return self.metadata.title.clone();
        }
        if !self.media_title.is_empty() && self.media_title != file_name(&self.path) {
            return self.media_title.clone();
        }
        let name = file_name(&self.path);
        match name.rfind('.') {
            Some(i) if i > 0 => name[..i].to_string(),
            _ => name,
        }
    }

    fn recompute_phase(&mut self) {
        if self.phase == Phase::Failed && self.idle {
            return;
        }
        self.phase = if self.idle && self.path.is_empty() {
            Phase::Idle
        } else if self.idle {
            if self.phase == Phase::Failed {
                Phase::Failed
            } else {
                Phase::Idle
            }
        } else if !self.loaded {
            Phase::Loading
        } else if self.eof {
            Phase::Ended
        } else if self.paused {
            Phase::Paused
        } else {
            Phase::Playing
        };
    }

    fn recompute_kind(&mut self) {
        // The engine reports a file's tracks before it has chosen among them, and an empty list between files. Neither
        // says "sound only": taken for it, every video began as a song (its layout, and the interface's device made
        // while the first frame was being prepared). What was known before stays until a track is chosen.
        if !self.tracks.iter().any(|t| t.selected) {
            return;
        }
        let video = self.tracks.iter().find(|t| t.kind == "video" && t.selected);
        self.kind = match video {
            Some(t) if t.image && !t.albumart => MediaKind::Image,
            Some(t) if !t.albumart => MediaKind::Video,
            _ => MediaKind::Audio,
        };
    }

    fn recompute_loop(&mut self) {
        self.loop_mode = if self.loop_file {
            LoopMode::One
        } else if self.loop_playlist {
            LoopMode::All
        } else {
            LoopMode::Off
        };
    }
}

fn opt_id(v: &Node) -> Option<i64> {
    match v {
        Node::Int64(i) => Some(*i),
        Node::String(s) => s.parse().ok(),
        _ => None,
    }
}

fn loop_on(v: &Node) -> bool {
    match v {
        Node::Flag(b) => *b,
        Node::String(s) => s != "no",
        Node::Int64(n) => *n != 0,
        _ => false,
    }
}

/// Applies one engine event. Pure: the same events always give the same state.
pub fn reduce(s: &mut PlayerState, ev: &Event) -> Vec<Effect> {
    let mut fx = Vec::new();
    match ev {
        Event::StartFile { .. } => {
            s.loaded = false;
            s.eof = false;
            s.error = None;
            s.position = 0.0;
            s.duration = 0.0;
            s.chapters.clear();
            s.tracks.clear();
            s.last_sub = None;
            s.metadata = Metadata::default();
            s.file_serial += 1;
            s.file_open = true;
            s.path_told = false;
            s.started = false;
            s.phase = Phase::Loading;
            s.auto_started = std::mem::take(&mut s.ended_at_eof);
            fx.push(Effect::FileStarted);
        }
        Event::FileLoaded => {
            s.loaded = true;
            s.recompute_phase();
            fx.push(Effect::FileLoaded);
        }
        Event::PlaybackRestart => {
            s.seeking = false;
            s.loaded = true;
            s.started = true;
            s.recompute_phase();
            fx.push(Effect::PlaybackRestarted);
        }
        Event::EndFile {
            reason: EndReason::Error,
            error,
            entry_id,
            ..
        } => {
            s.file_open = false;
            s.error = Some((*error, *entry_id));
            s.phase = Phase::Failed;
            s.ended_at_eof = false;
            fx.push(Effect::Failed {
                code: *error,
                entry_id: *entry_id,
            });
        }
        Event::EndFile { reason, entry_id, .. } => {
            s.file_open = false;
            s.ended_at_eof = *reason == EndReason::Eof;
            if s.ended_at_eof {
                fx.push(Effect::PlayedToEnd { entry_id: *entry_id });
            }
        }
        Event::Shutdown => fx.push(Effect::Shutdown),
        Event::LogMessage { level, text, prefix } => fx.push(Effect::LogLine {
            level: level.clone(),
            text: format!("[{prefix}] {}", text.trim_end()),
        }),
        Event::CommandReply { reply, error, .. } if *error < 0 => fx.push(Effect::CommandFailed {
            reply: *reply,
            error: *error,
        }),
        Event::CommandReply { reply, result, .. } => fx.push(Effect::CommandResult {
            reply: *reply,
            value: result.clone(),
        }),
        Event::GetPropertyReply {
            reply,
            name,
            value,
            error,
        } => {
            if *error >= 0 {
                if name == "time-pos"
                    && let Some(p) = value.as_f64()
                {
                    s.position = p.max(0.0);
                }
            }
            // A request the engine could not answer (nothing playing, for one) is answered with no value, so that
            // whoever asked is not left waiting.
            fx.push(Effect::PropertyReply {
                reply: *reply,
                name: name.clone(),
                value: if *error >= 0 { value.clone() } else { Node::None },
            });
        }
        Event::PropertyChange { reply, value, .. } => {
            if let Some(prop) = Prop::from_id(*reply) {
                apply_property(s, prop, value, &mut fx);
                fx.push(Effect::Changed);
            }
        }
        _ => {}
    }
    fx
}

fn apply_property(s: &mut PlayerState, prop: Prop, v: &Node, fx: &mut Vec<Effect>) {
    match prop {
        Prop::Pause => {
            s.paused = v.as_bool().unwrap_or(false);
            s.recompute_phase();
        }
        Prop::IdleActive => {
            let was_idle = s.idle;
            s.idle = v.as_bool().unwrap_or(false);
            if s.idle && !was_idle && s.phase != Phase::Failed {
                s.loaded = false;
            }
            s.recompute_phase();
        }
        Prop::EofReached => {
            let eof = v.as_bool().unwrap_or(false);
            if eof && !s.eof {
                fx.push(Effect::QueueEnded);
            }
            s.eof = eof;
            s.recompute_phase();
        }
        Prop::Seeking => s.seeking = v.as_bool().unwrap_or(false),
        Prop::PausedForCache => s.buffering = v.as_bool().unwrap_or(false),
        Prop::Seekable => s.seekable = v.as_bool().unwrap_or(false),
        Prop::Duration => s.duration = v.as_f64().unwrap_or(0.0).max(0.0),
        Prop::MediaTitle => s.media_title = v.as_str().unwrap_or("").to_string(),
        Prop::Path => {
            s.path = v.as_str().unwrap_or("").to_string();
            s.path_told = !s.path.is_empty();
        }
        Prop::Metadata => {
            let get = |keys: &[&str]| {
                for (k, val) in v.as_map() {
                    if keys.iter().any(|want| k.eq_ignore_ascii_case(want))
                        && let Some(t) = val.as_str()
                        && !t.trim().is_empty()
                    {
                        return t.trim().to_string();
                    }
                }
                String::new()
            };
            s.metadata = Metadata {
                title: get(&["title"]),
                artist: get(&["artist", "album_artist", "albumartist", "author"]),
                album: get(&["album"]),
            };
        }
        Prop::TrackList => {
            s.tracks = v
                .as_array()
                .iter()
                .map(|t| Track {
                    id: t.get_i64("id").unwrap_or(0),
                    kind: t.get_str("type").unwrap_or("").to_string(),
                    title: t.get_str("title").unwrap_or("").to_string(),
                    lang: t.get_str("lang").unwrap_or("").to_string(),
                    codec: t.get_str("codec").unwrap_or("").to_string(),
                    channels: t
                        .get_i64("demux-channel-count")
                        .or_else(|| t.get("audio-channels").as_i64())
                        .unwrap_or(0),
                    default: t.get_bool("default").unwrap_or(false),
                    selected: t.get_bool("selected").unwrap_or(false),
                    external: t.get_bool("external").unwrap_or(false),
                    albumart: t.get_bool("albumart").unwrap_or(false),
                    image: t.get_bool("image").unwrap_or(false),
                    forced: t.get_bool("forced").unwrap_or(false),
                })
                .collect();
            let shown = s.tracks_of("sub").find(|t| t.selected).map(|t| t.id);
            s.last_sub = shown.or(s.last_sub);
            s.recompute_kind();
        }
        Prop::ChapterList => {
            s.chapters = v
                .as_array()
                .iter()
                .map(|c| Chapter {
                    time: c.get_f64("time").unwrap_or(0.0),
                    title: c.get_str("title").unwrap_or("").to_string(),
                })
                .collect();
        }
        Prop::Chapter => s.chapter = v.as_i64().filter(|c| *c >= 0),
        Prop::Playlist => {
            s.queue = v
                .as_array()
                .iter()
                .map(|e| QueueEntry {
                    id: e.get_i64("id").unwrap_or(0),
                    path: e.get_str("filename").unwrap_or("").to_string(),
                    title: e.get_str("title").unwrap_or("").to_string(),
                    current: e.get_bool("current").unwrap_or(false),
                })
                .collect();
        }
        Prop::PlaylistPos => s.queue_pos = v.as_i64().filter(|p| *p >= 0).map(|p| p as usize),
        Prop::Volume => s.volume = v.as_f64().unwrap_or(s.volume),
        Prop::Mute => s.muted = v.as_bool().unwrap_or(false),
        Prop::Speed => s.speed = v.as_f64().unwrap_or(1.0),
        Prop::Aid => s.aid = opt_id(v),
        Prop::Sid => s.sid = opt_id(v),
        Prop::Vid => {
            s.vid = opt_id(v);
            s.recompute_kind();
        }
        Prop::LoopFile => {
            s.loop_file = loop_on(v);
            s.recompute_loop();
        }
        Prop::LoopPlaylist => {
            s.loop_playlist = loop_on(v);
            s.recompute_loop();
        }
        Prop::Shuffle => s.shuffle = v.as_bool().unwrap_or(false),
        Prop::Dwidth => s.width = v.as_i64().unwrap_or(0),
        Prop::Dheight => s.height = v.as_i64().unwrap_or(0),
        Prop::Rotate => s.rotate = v.as_i64().unwrap_or(0),
        Prop::HwdecCurrent => s.hwdec = v.as_str().unwrap_or("").to_string(),
        Prop::VoConfigured => s.vo_configured = v.as_bool().unwrap_or(false),
        Prop::AlbumArt => {
            s.albumart = v.as_bool().unwrap_or(false);
            s.recompute_kind();
        }
        Prop::CoreIdle => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prop(p: Prop, v: Node) -> Event {
        Event::PropertyChange {
            reply: p as u64,
            name: String::new(),
            value: v,
        }
    }

    #[test]
    fn load_play_pause_end() {
        let mut s = PlayerState::new();
        reduce(&mut s, &prop(Prop::IdleActive, Node::Flag(true)));
        assert_eq!(s.phase, Phase::Idle);
        reduce(&mut s, &prop(Prop::Path, Node::str("C:\\v\\a.mkv")));
        reduce(&mut s, &prop(Prop::IdleActive, Node::Flag(false)));
        let fx = reduce(&mut s, &Event::StartFile { entry_id: 1 });
        assert!(fx.contains(&Effect::FileStarted));
        assert_eq!(s.phase, Phase::Loading);
        reduce(&mut s, &Event::FileLoaded);
        reduce(&mut s, &Event::PlaybackRestart);
        assert_eq!(s.phase, Phase::Playing);
        reduce(&mut s, &prop(Prop::Pause, Node::Flag(true)));
        assert_eq!(s.phase, Phase::Paused);
        reduce(&mut s, &prop(Prop::Pause, Node::Flag(false)));
        let fx = reduce(&mut s, &prop(Prop::EofReached, Node::Flag(true)));
        assert!(fx.contains(&Effect::QueueEnded));
        assert_eq!(s.phase, Phase::Ended);
        assert_eq!(s.display_title(), "a");
        // One file is replayed; the end of a queue of several starts it again; an earlier item that stopped at its
        // end (autoplay off) is replayed.
        assert!(!s.queue_finished());
        s.queue = vec![QueueEntry::default(), QueueEntry::default()];
        s.queue_pos = Some(1);
        assert!(s.queue_finished());
        s.queue_pos = Some(0);
        assert!(!s.queue_finished());
    }

    fn end(reason: EndReason) -> Event {
        Event::EndFile {
            reason,
            error: 0,
            entry_id: 1,
            insert_id: 0,
            insert_count: 0,
        }
    }

    #[test]
    fn a_file_that_follows_one_played_to_its_end_started_by_itself() {
        let mut s = PlayerState::new();
        reduce(&mut s, &Event::StartFile { entry_id: 1 });
        assert!(!s.auto_started);
        // Played to its end: the queue moved on by itself.
        assert_eq!(
            reduce(&mut s, &end(EndReason::Eof)),
            [Effect::PlayedToEnd { entry_id: 1 }]
        );
        reduce(&mut s, &Event::StartFile { entry_id: 2 });
        assert!(s.auto_started);
        // Next, previous or an open stop the file first.
        assert_eq!(reduce(&mut s, &end(EndReason::Stop)), []);
        reduce(&mut s, &Event::StartFile { entry_id: 3 });
        assert!(!s.auto_started);
        // After a failure the queue also moves on, but the failure is what is shown.
        reduce(&mut s, &end(EndReason::Error));
        reduce(&mut s, &Event::StartFile { entry_id: 4 });
        assert!(!s.auto_started);
    }

    #[test]
    fn failure_is_reported_and_sticky_while_idle() {
        let mut s = PlayerState::new();
        reduce(&mut s, &prop(Prop::Path, Node::str("x.mp4")));
        reduce(&mut s, &prop(Prop::IdleActive, Node::Flag(false)));
        reduce(&mut s, &Event::StartFile { entry_id: 1 });
        let fx = reduce(
            &mut s,
            &Event::EndFile {
                reason: EndReason::Error,
                error: -13,
                entry_id: 1,
                insert_id: 0,
                insert_count: 0,
            },
        );
        assert!(matches!(
            fx[0],
            Effect::Failed {
                code: -13,
                entry_id: 1
            }
        ));
        reduce(&mut s, &prop(Prop::IdleActive, Node::Flag(true)));
        assert_eq!(s.phase, Phase::Failed);
        assert_eq!(s.error, Some((-13, 1)));
    }

    #[test]
    fn a_video_is_not_taken_for_sound_while_its_tracks_are_being_chosen() {
        let tracks = |of: &[(&str, bool)]| {
            let list = of.iter().map(|(kind, selected)| {
                Node::Map(vec![
                    ("type".into(), Node::str(*kind)),
                    ("selected".into(), Node::Flag(*selected)),
                ])
            });
            prop(Prop::TrackList, Node::Array(list.collect()))
        };
        let mut s = PlayerState::new();
        // The empty list at the start, then the tracks before one is chosen: neither makes it a song.
        for before in [&[][..], &[("video", false), ("audio", false)]] {
            reduce(&mut s, &tracks(before));
            assert_eq!(s.kind, MediaKind::Video, "{before:?}");
        }
        reduce(&mut s, &tracks(&[("video", true), ("audio", true)]));
        assert_eq!(s.kind, MediaKind::Video);
        // A song is known by its chosen track, and stays one through the empty list before the next song.
        for song in [&[("audio", true)][..], &[], &[("audio", false)]] {
            reduce(&mut s, &tracks(song));
            assert_eq!(s.kind, MediaKind::Audio, "{song:?}");
        }
    }

    #[test]
    fn subtitles_come_back_as_they_were_shown_last() {
        // (id, marked as the default, shown)
        let subs = |of: &[(i64, bool, bool)]| {
            let list = of.iter().map(|(id, default, shown)| {
                Node::Map(vec![
                    ("id".into(), Node::Int64(*id)),
                    ("type".into(), Node::str("sub")),
                    ("default".into(), Node::Flag(*default)),
                    ("selected".into(), Node::Flag(*shown)),
                ])
            });
            prop(Prop::TrackList, Node::Array(list.collect()))
        };
        let mut s = PlayerState::new();
        assert_eq!(s.subtitles_on(), None);
        // Never shown: the default, else the first.
        reduce(
            &mut s,
            &subs(&[(1, false, false), (2, true, false), (3, false, false)]),
        );
        assert_eq!(s.subtitles_on(), Some(2));
        reduce(&mut s, &subs(&[(1, false, false), (3, false, false)]));
        assert_eq!(s.subtitles_on(), Some(1));
        // Shown, then turned off.
        reduce(
            &mut s,
            &subs(&[(1, false, false), (2, true, false), (3, false, true)]),
        );
        reduce(
            &mut s,
            &subs(&[(1, false, false), (2, true, false), (3, false, false)]),
        );
        assert_eq!(s.subtitles_on(), Some(3));
        // The next file starts afresh.
        reduce(&mut s, &Event::StartFile { entry_id: 2 });
        reduce(
            &mut s,
            &subs(&[(1, false, false), (2, true, false), (3, false, false)]),
        );
        assert_eq!(s.subtitles_on(), Some(2));
    }

    #[test]
    fn a_turned_picture_has_its_sides_swapped() {
        let mut s = PlayerState::new();
        assert_eq!(s.picture_size(), (0, 0));
        for (p, v) in [(Prop::Dwidth, 1920), (Prop::Dheight, 1080), (Prop::Rotate, 90)] {
            reduce(&mut s, &prop(p, Node::Int64(v)));
        }
        assert_eq!(s.picture_size(), (1080, 1920));
        for (turned, size) in [
            (Node::Int64(270), (1080, 1920)),
            (Node::Int64(180), (1920, 1080)),
            (Node::Int64(0), (1920, 1080)),
            // The next file: the engine has no picture yet.
            (Node::None, (1920, 1080)),
        ] {
            reduce(&mut s, &prop(Prop::Rotate, turned));
            assert_eq!(s.picture_size(), size);
        }
    }

    #[test]
    fn a_path_is_the_new_files_only_once_it_is_told() {
        let mut s = PlayerState::default();
        reduce(&mut s, &Event::StartFile { entry_id: 1 });
        reduce(&mut s, &prop(Prop::Path, Node::str("C:\\a.mp4")));
        reduce(&mut s, &Event::FileLoaded);
        assert!(s.path_told);
        // The next one, on a busy PC: loaded before its path comes, and between the two the engine may have none.
        reduce(&mut s, &Event::StartFile { entry_id: 2 });
        reduce(&mut s, &Event::FileLoaded);
        assert!(s.loaded && !s.path_told && s.path == "C:\\a.mp4");
        reduce(&mut s, &prop(Prop::Path, Node::None));
        assert!(!s.path_told);
        reduce(&mut s, &prop(Prop::Path, Node::str("C:\\b.mp4")));
        assert!(s.path_told);
        // Its picture's size is the old file's until it has started.
        assert!(!s.started);
        reduce(&mut s, &Event::PlaybackRestart);
        assert!(s.started);
        reduce(&mut s, &Event::StartFile { entry_id: 3 });
        assert!(!s.started);
    }

    #[test]
    fn a_failure_names_the_file_of_its_queue_entry() {
        // The engine reports the queue and the path only after its other events: a file that fails at once left the
        // previous file's path, or none, when the failure was read.
        let mut s = PlayerState::new();
        reduce(&mut s, &prop(Prop::Path, Node::str("C:\\a.mp4")));
        let entry = |id: i64, f: &str| {
            Node::Map(vec![
                ("id".into(), Node::Int64(id)),
                ("filename".into(), Node::str(f)),
            ])
        };
        reduce(
            &mut s,
            &prop(
                Prop::Playlist,
                Node::Array(vec![entry(1, "C:\\a.mp4"), entry(2, "C:\\b.mp4")]),
            ),
        );
        let (message, path) = s.failure(-13, 2, Some("C:\\c.mp4"));
        assert_eq!(path, "C:\\b.mp4");
        assert!(message.contains("“b.mp4”"), "{message}");
        // An entry the queue does not hold yet: the file that was asked for, not the one that played; else the path.
        assert_eq!(s.failure(-13, 9, Some("C:\\c.mp4")).1, "C:\\c.mp4");
        assert_eq!(s.failure(-13, 9, None).1, "C:\\a.mp4");
    }

    #[test]
    fn tracks_and_kind() {
        let mut s = PlayerState::new();
        let tracks = Node::Array(vec![
            Node::Map(vec![
                ("id".into(), Node::Int64(1)),
                ("type".into(), Node::str("video")),
                ("codec".into(), Node::str("mjpeg")),
                ("albumart".into(), Node::Flag(true)),
                ("selected".into(), Node::Flag(true)),
            ]),
            Node::Map(vec![
                ("id".into(), Node::Int64(1)),
                ("type".into(), Node::str("audio")),
                ("codec".into(), Node::str("flac")),
                ("lang".into(), Node::str("eng")),
                ("demux-channel-count".into(), Node::Int64(6)),
                ("selected".into(), Node::Flag(true)),
            ]),
        ]);
        reduce(&mut s, &prop(Prop::TrackList, tracks));
        assert_eq!(s.kind, MediaKind::Audio);
        assert_eq!(s.tracks[1].label(), "English · FLAC 5.1");
    }

    #[test]
    fn idle_before_a_file_starts_is_not_the_end_of_it() {
        let mut s = PlayerState::new();
        // What the engine says first, before it has taken up the file it was given.
        reduce(&mut s, &prop(Prop::IdleActive, Node::Flag(true)));
        reduce(&mut s, &prop(Prop::Path, Node::None));
        assert!(s.phase == Phase::Idle && !s.nothing_open(0));
        // The file has started; that the engine is not idle any more comes later.
        reduce(&mut s, &Event::StartFile { entry_id: 1 });
        reduce(&mut s, &prop(Prop::Pause, Node::Flag(false)));
        assert!(s.phase == Phase::Idle && !s.nothing_open(0));
        reduce(&mut s, &prop(Prop::IdleActive, Node::Flag(false)));
        reduce(&mut s, &prop(Prop::Path, Node::String("C:\\a.mp4".into())));
        assert!(!s.nothing_open(0));
        // It was stopped: now nothing is open, unless another was given to the engine meanwhile.
        reduce(
            &mut s,
            &Event::EndFile {
                reason: EndReason::Stop,
                error: 0,
                entry_id: 1,
                insert_id: 0,
                insert_count: 0,
            },
        );
        reduce(&mut s, &prop(Prop::Path, Node::None));
        reduce(&mut s, &prop(Prop::IdleActive, Node::Flag(true)));
        assert!(s.nothing_open(0) && !s.nothing_open(1));
    }
}
