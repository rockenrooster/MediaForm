//! The observed properties (plans/01-engine.md §6.2). Each has a fixed reply id.

use mf_engine::Format;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u64)]
pub enum Prop {
    Pause = 1,
    IdleActive,
    CoreIdle,
    EofReached,
    Seeking,
    PausedForCache,
    Seekable,
    Duration,
    MediaTitle,
    Path,
    Metadata,
    TrackList,
    ChapterList,
    Chapter,
    Playlist,
    PlaylistPos,
    Volume,
    Mute,
    Speed,
    Aid,
    Sid,
    Vid,
    LoopFile,
    LoopPlaylist,
    Shuffle,
    Dwidth,
    Dheight,
    HwdecCurrent,
    VoConfigured,
    AlbumArt,
    Rotate,
}

pub const ALL: [Prop; 31] = [
    Prop::Pause,
    Prop::IdleActive,
    Prop::CoreIdle,
    Prop::EofReached,
    Prop::Seeking,
    Prop::PausedForCache,
    Prop::Seekable,
    Prop::Duration,
    Prop::MediaTitle,
    Prop::Path,
    Prop::Metadata,
    Prop::TrackList,
    Prop::ChapterList,
    Prop::Chapter,
    Prop::Playlist,
    Prop::PlaylistPos,
    Prop::Volume,
    Prop::Mute,
    Prop::Speed,
    Prop::Aid,
    Prop::Sid,
    Prop::Vid,
    Prop::LoopFile,
    Prop::LoopPlaylist,
    Prop::Shuffle,
    Prop::Dwidth,
    Prop::Dheight,
    Prop::HwdecCurrent,
    Prop::VoConfigured,
    Prop::AlbumArt,
    Prop::Rotate,
];

impl Prop {
    pub fn name(self) -> &'static str {
        match self {
            Prop::Pause => "pause",
            Prop::IdleActive => "idle-active",
            Prop::CoreIdle => "core-idle",
            Prop::EofReached => "eof-reached",
            Prop::Seeking => "seeking",
            Prop::PausedForCache => "paused-for-cache",
            Prop::Seekable => "seekable",
            Prop::Duration => "duration",
            Prop::MediaTitle => "media-title",
            Prop::Path => "path",
            Prop::Metadata => "metadata",
            Prop::TrackList => "track-list",
            Prop::ChapterList => "chapter-list",
            Prop::Chapter => "chapter",
            Prop::Playlist => "playlist",
            Prop::PlaylistPos => "playlist-pos",
            Prop::Volume => "volume",
            Prop::Mute => "mute",
            Prop::Speed => "speed",
            Prop::Aid => "aid",
            Prop::Sid => "sid",
            Prop::Vid => "vid",
            Prop::LoopFile => "loop-file",
            Prop::LoopPlaylist => "loop-playlist",
            Prop::Shuffle => "shuffle",
            Prop::Dwidth => "dwidth",
            Prop::Dheight => "dheight",
            Prop::HwdecCurrent => "hwdec-current",
            Prop::VoConfigured => "vo-configured",
            Prop::AlbumArt => "current-tracks/video/albumart",
            Prop::Rotate => "video-out-params/rotate",
        }
    }

    pub fn format(self) -> Format {
        match self {
            Prop::Pause
            | Prop::IdleActive
            | Prop::CoreIdle
            | Prop::EofReached
            | Prop::Seeking
            | Prop::PausedForCache
            | Prop::Seekable
            | Prop::Mute
            | Prop::Shuffle
            | Prop::VoConfigured
            | Prop::AlbumArt => Format::Flag,
            Prop::Duration | Prop::Volume | Prop::Speed => Format::Double,
            Prop::Chapter | Prop::PlaylistPos | Prop::Dwidth | Prop::Dheight | Prop::Rotate => Format::Int64,
            Prop::MediaTitle | Prop::Path | Prop::HwdecCurrent => Format::String,
            Prop::Metadata
            | Prop::TrackList
            | Prop::ChapterList
            | Prop::Playlist
            | Prop::Aid
            | Prop::Sid
            | Prop::Vid
            | Prop::LoopFile
            | Prop::LoopPlaylist => Format::Node,
        }
    }

    pub fn from_id(id: u64) -> Option<Prop> {
        ALL.iter().copied().find(|p| *p as u64 == id)
    }
}
