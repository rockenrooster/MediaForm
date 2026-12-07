//! `mfcheck mfdecode`: which corpus files Windows' own codecs (Media Foundation) decode on this PC — the
//! proxy for "what the Windows 11 Media Player plays here" (plans/04-quality.md §4.5).

use std::path::Path;

use windows::Win32::Media::MediaFoundation::{
    IMFAttributes, IMFSample, IMFSourceReader, MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE, MF_SOURCE_READER_ALL_STREAMS,
    MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, MF_SOURCE_READER_FIRST_AUDIO_STREAM,
    MF_SOURCE_READER_FIRST_VIDEO_STREAM, MF_SOURCE_READERF_ENDOFSTREAM, MF_SOURCE_READERF_ERROR, MF_VERSION,
    MFAudioFormat_PCM, MFCreateAttributes, MFCreateMediaType, MFCreateSourceReaderFromURL, MFMediaType_Audio,
    MFMediaType_Video, MFSTARTUP_FULL, MFStartup, MFVideoFormat_RGB32,
};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::core::PCWSTR;

fn open(path: &Path) -> windows::core::Result<IMFSourceReader> {
    let wide = mf_win::to_wide(path);
    // SAFETY: Media Foundation started; the attributes and string live for the call.
    unsafe {
        let mut attrs: Option<IMFAttributes> = None;
        MFCreateAttributes(&mut attrs, 1)?;
        let attrs = attrs.ok_or_else(windows::core::Error::empty)?;
        attrs.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)?;
        MFCreateSourceReaderFromURL(PCWSTR(wide.as_ptr()), &attrs)
    }
}

/// Decodes up to `max` samples of the first stream of `major`, converted to an uncompressed `subtype`.
fn decodes(path: &Path, video: bool) -> Result<bool, String> {
    let reader = open(path).map_err(|e| format!("open: {e}"))?;
    let stream = if video {
        MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32
    } else {
        MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32
    };
    // SAFETY: COM calls on the reader created above, on this thread.
    unsafe {
        reader
            .SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)
            .map_err(|e| e.to_string())?;
        if reader.SetStreamSelection(stream, true).is_err() {
            return Ok(false);
        }
        let mt = MFCreateMediaType().map_err(|e| e.to_string())?;
        mt.SetGUID(
            &MF_MT_MAJOR_TYPE,
            if video {
                &MFMediaType_Video
            } else {
                &MFMediaType_Audio
            },
        )
        .map_err(|e| e.to_string())?;
        mt.SetGUID(
            &MF_MT_SUBTYPE,
            if video {
                &MFVideoFormat_RGB32
            } else {
                &MFAudioFormat_PCM
            },
        )
        .map_err(|e| e.to_string())?;
        if reader.SetCurrentMediaType(stream, None, &mt).is_err() {
            return Ok(false); // no decoder for this stream
        }
        for _ in 0..60 {
            let mut flags = 0u32;
            let mut sample: Option<IMFSample> = None;
            if reader
                .ReadSample(stream, 0, None, Some(&mut flags), None, Some(&mut sample))
                .is_err()
            {
                return Ok(false);
            }
            if flags & (MF_SOURCE_READERF_ERROR.0 as u32) != 0 {
                return Ok(false);
            }
            if sample.is_some() {
                return Ok(true);
            }
            if flags & (MF_SOURCE_READERF_ENDOFSTREAM.0 as u32) != 0 {
                return Ok(false);
            }
        }
    }
    Ok(false)
}

pub fn run(corpus: &Path, json_out: Option<&Path>) -> i32 {
    // SAFETY: process start-up of COM and Media Foundation on this thread.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        if let Err(e) = MFStartup(MF_VERSION, MFSTARTUP_FULL) {
            eprintln!("Media Foundation could not start: {e}");
            return 1;
        }
    }
    let rows: serde_json::Value = match std::fs::read_to_string(corpus.join("rows.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
    {
        Some(v) => v,
        None => {
            eprintln!("rows.json could not be read");
            return 1;
        }
    };
    let lock: serde_json::Value = std::fs::read_to_string(corpus.join("corpus.lock.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    let mut out = Vec::new();
    let (mut ok, mut total) = (0, 0);
    for row in rows["rows"].as_array().map(Vec::as_slice).unwrap_or(&[]) {
        let id = row["id"].as_str().unwrap_or("");
        if row["class"].as_str() == Some("fail") || lock["rows"][id].get("ungenerated").is_some() {
            continue;
        }
        total += 1;
        let path = corpus
            .join("out")
            .join(row["file"].as_str().unwrap_or("").replace('/', "\\"));
        let want_video = row["expect"]["video"].as_bool().unwrap_or(true);
        let want_audio = row["expect"]["audio"].as_bool().unwrap_or(true);
        let v = if want_video {
            decodes(&path, true)
        } else {
            Ok(true)
        };
        let a = if want_audio {
            decodes(&path, false)
        } else {
            Ok(true)
        };
        let pass = matches!((&v, &a), (Ok(true), Ok(true)));
        if pass {
            ok += 1;
        }
        println!(
            "{:<5} {:<22} video {:<5} audio {:<5}",
            if pass { "OK" } else { "NO" },
            id,
            if want_video {
                format!("{}", v.clone().unwrap_or(false))
            } else {
                "-".into()
            },
            if want_audio {
                format!("{}", a.clone().unwrap_or(false))
            } else {
                "-".into()
            }
        );
        out.push(serde_json::json!({ "id": id, "decodes": pass, "video": v.unwrap_or(false), "audio": a.unwrap_or(false) }));
    }
    println!("Windows codecs decode {ok} of {total} playable corpus rows");
    if let Some(p) = json_out {
        let _ = std::fs::write(
            p,
            serde_json::to_string_pretty(
                &serde_json::json!({ "decoded": ok, "rows": total, "results": out }),
            )
            .unwrap_or_default(),
        );
    }
    0
}
