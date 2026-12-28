//! Pictures Windows has no decoder for (DEC-070): JPEG XL through `mf_jxl.dll`, and Targa, Photoshop, JPEG 2000, OpenEXR
//! and others (`filetypes::BY_ENGINE`) through a core of the playback engine that has no window and no sound. Both run
//! on the photo decoders' threads (photos.rs) and give a WIC bitmap in all its pixels; photos.rs does the rest.

use std::os::windows::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use mf_core::{EngineConfig, filetypes, start_core};
use mf_engine::{Event, Node};
use windows::Win32::Graphics::Imaging::{GUID_WICPixelFormat32bppBGRA, IWICBitmap, IWICImagingFactory};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LOAD_WITH_ALTERED_SEARCH_PATH, LoadLibraryExW};
use windows::core::{PCWSTR, s};

/// A whole picture as it is shown, 32-bit BGRA with its alpha not multiplied in, and the ICC profile of its colours
/// (empty: sRGB).
pub struct Still {
    pub bitmap: IWICBitmap,
    pub icc: Vec<u8>,
}

const NOT_A_PICTURE: &str = "This file is not a picture MediaForm can read.";

/// The most pixels a picture may have: 1 GB decoded.
const MAX_PIXELS: usize = 1 << 28;

/// The file has a type that is decoded here and not by Windows.
pub fn ours(path: &str) -> bool {
    filetypes::is_jxl(path) || filetypes::by_engine(path)
}

pub fn decode(f: &IWICImagingFactory, path: &str) -> Result<Still, String> {
    if filetypes::by_engine(path) {
        with_engine(f, path)
    } else {
        jxl(f, path)
    }
}

/// The file begins as JPEG XL files do, whatever its name says.
pub fn looks_like_jxl(path: &str) -> bool {
    use std::io::Read;
    let mut head = [0u8; 12];
    let n = std::fs::File::open(path)
        .and_then(|mut f| f.read(&mut head))
        .unwrap_or(0);
    is_jxl(&head[..n])
}

fn is_jxl(data: &[u8]) -> bool {
    data.starts_with(&[0xFF, 0x0A]) || data.starts_with(b"\0\0\0\x0CJXL \r\n\x87\n")
}

/// `w * 4` bytes a row and more, as `stride` says.
fn bitmap(
    f: &IWICImagingFactory,
    w: usize,
    h: usize,
    stride: usize,
    bgra: &[u8],
) -> Result<IWICBitmap, String> {
    let fits = w > 0 && h > 0 && stride >= w * 4 && stride.checked_mul(h).is_some_and(|n| n <= bgra.len());
    if !fits || stride * h > MAX_PIXELS * 4 {
        return Err(format!("This picture is too large to show ({w} × {h})."));
    }
    // SAFETY: the buffer holds `stride * h` bytes (checked above); WIC copies them.
    unsafe {
        f.CreateBitmapFromMemory(
            w as u32,
            h as u32,
            &GUID_WICPixelFormat32bppBGRA,
            stride as u32,
            &bgra[..stride * h],
        )
    }
    .map_err(|e| format!("This photo could not be read ({e})."))
}

// ───────────────────────── JPEG XL: mf_jxl.dll (crates\mf-jxl) ─────────────────────────

/// As `mf_jxl::Out`.
#[repr(C)]
struct Out {
    w: u32,
    h: u32,
    pixels: *mut u8,
    pixels_len: usize,
    text: *mut u8,
    text_len: usize,
}

struct Jxl {
    decode: unsafe extern "C" fn(*const u8, usize, u32, *mut Out) -> i32,
    free: unsafe extern "C" fn(*mut Out),
}

/// The decoder beside the program, loaded with the first JPEG XL picture and kept.
fn library() -> Option<&'static Jxl> {
    static LIBRARY: OnceLock<Option<Jxl>> = OnceLock::new();
    LIBRARY
        .get_or_init(|| {
            let path: PathBuf = std::env::current_exe().ok()?.parent()?.join("mf_jxl.dll");
            let wide = mf_win::to_wide(&path);
            // SAFETY: an absolute path; the functions have the types crates\mf-jxl declares, whose version is asked
            // first. The library is never unloaded.
            let found = unsafe {
                LoadLibraryExW(PCWSTR(wide.as_ptr()), None, LOAD_WITH_ALTERED_SEARCH_PATH)
                    .ok()
                    .and_then(|m| {
                        let abi: unsafe extern "C" fn() -> u32 =
                            std::mem::transmute(GetProcAddress(m, s!("mf_jxl_abi"))?);
                        if abi() != 1 {
                            return None;
                        }
                        Some(Jxl {
                            decode: std::mem::transmute::<
                                unsafe extern "system" fn() -> isize,
                                unsafe extern "C" fn(*const u8, usize, u32, *mut Out) -> i32,
                            >(GetProcAddress(m, s!("mf_jxl_decode"))?),
                            free: std::mem::transmute::<
                                unsafe extern "system" fn() -> isize,
                                unsafe extern "C" fn(*mut Out),
                            >(GetProcAddress(m, s!("mf_jxl_free"))?),
                        })
                    })
            };
            if found.is_none() {
                mf_core::log::warn("mf_jxl.dll is missing or does not fit: JPEG XL pictures cannot be shown");
            }
            found
        })
        .as_ref()
}

/// ponytail: a held arrow decodes these whole too (24 MP: about 0.7 s of one core's time, spread over the threads);
/// the decoder can give a 1/8 picture early (`flush_pixels`) if folders of large ones ever need to run faster.
fn jxl(f: &IWICImagingFactory, path: &str) -> Result<Still, String> {
    let data = read(path)?;
    if !is_jxl(&data) {
        return Err(NOT_A_PICTURE.to_string());
    }
    with_jxl(&data, |w, h, bgra, icc| {
        bitmap(f, w, h, w * 4, bgra).map(|bitmap| Still {
            bitmap,
            icc: icc.to_vec(),
        })
    })
}

/// The picture in `data` for as long as `take` looks at it: width, height, pixels and ICC profile.
fn with_jxl<T>(
    data: &[u8],
    take: impl FnOnce(usize, usize, &[u8], &[u8]) -> Result<T, String>,
) -> Result<T, String> {
    let library = library().ok_or(
        "MediaForm's JPEG XL decoder (mf_jxl.dll) is missing. Installing MediaForm again puts it back.",
    )?;
    // Four pictures are decoded at a time (`Pool`), so each takes a quarter of the processors, at most four.
    let threads = std::thread::available_parallelism()
        .map(|n| n.get() / 4)
        .unwrap_or(1)
        .clamp(1, 4);
    let mut out = Out {
        w: 0,
        h: 0,
        pixels: std::ptr::null_mut(),
        pixels_len: 0,
        text: std::ptr::null_mut(),
        text_len: 0,
    };
    // SAFETY: `data` lives through the call and `out` is filled by it, on failure too; what it points to is read
    // before it is freed, once.
    unsafe {
        let ok = (library.decode)(data.as_ptr(), data.len(), threads as u32, &mut out) != 0;
        let text = std::slice::from_raw_parts(out.text, out.text_len);
        let result = if ok {
            let pixels = std::slice::from_raw_parts(out.pixels, out.pixels_len);
            take(out.w as usize, out.h as usize, pixels, text)
        } else {
            Err(format!(
                "This JPEG XL picture could not be read ({}).",
                String::from_utf8_lossy(text)
            ))
        };
        (library.free)(&mut out);
        result
    }
}

/// The decoder beside the program decodes a small grey picture with a red corner (`--self-check`).
pub fn self_check() -> Result<(), String> {
    with_jxl(
        include_bytes!("../../mf-jxl/testdata/srgb.jxl"),
        |w, h, bgra, _| {
            let grey = bgra.last_chunk::<4>() == Some(&[128, 128, 128, 255]);
            if (w, h) == (96, 64) && grey {
                Ok(())
            } else {
                Err("the JPEG XL decoder gave a wrong picture".to_string())
            }
        },
    )
}

/// The whole file, which others may write to or delete meanwhile, as WIC allows them.
fn read(path: &str) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let mut data = Vec::new();
    std::fs::OpenOptions::new()
        .read(true)
        .share_mode(7)
        .open(path)
        .and_then(|mut f| f.read_to_end(&mut data))
        .map_err(|e| format!("This photo could not be read ({e})."))?;
    Ok(data)
}

// ───────────────────────── the engine's decoders ─────────────────────────

/// How long the engine may take for one picture; a share that stopped answering ends here.
const ENGINE_WAIT: Duration = Duration::from_secs(30);

/// One picture through a core of its own: it starts in about 3 ms and leaves nothing behind.
fn with_engine(f: &IWICImagingFactory, path: &str) -> Result<Still, String> {
    let no_engine = |e: String| format!("This photo could not be read ({e})");
    mf_engine::loader::load(&[]).map_err(|e| no_engine(e.to_string()))?;
    let scratch = std::env::temp_dir();
    let mut cfg = EngineConfig::new(scratch.clone(), scratch.clone(), scratch);
    cfg.hwdec = false;
    cfg.resume = false;
    cfg.queue_folder = false;
    cfg.sub_auto = false;
    cfg.subs_automatic = false;
    for (k, v) in [
        ("vo", "null"),
        ("ao", "null"),
        ("aid", "no"),
        ("audio-display", "no"),
        ("pause", "yes"),
        ("cache", "no"),
        ("vd-lavc-threads", "4"),
    ] {
        cfg.extra.push((k.to_string(), v.to_string()));
    }
    let h = start_core(&cfg, None)
        .map_err(|e| no_engine(e.to_string()))?
        .handle;
    h.command(&["loadfile", path])
        .map_err(|e| no_engine(e.to_string()))?;
    let until = Instant::now() + ENGINE_WAIT;
    loop {
        match h.wait_event(1.0) {
            Some(Event::PlaybackRestart) => break,
            Some(Event::EndFile { .. } | Event::Shutdown) => return Err(NOT_A_PICTURE.to_string()),
            _ if Instant::now() > until => {
                return Err("This photo could not be read (it took too long).".to_string());
            }
            _ => {}
        }
    }
    // OpenEXR, Radiance HDR and PFM hold light, not screen values, in floating point.
    let light = h
        .get_property_string("video-params/pixelformat")
        .is_ok_and(|p| p.contains("f32") || p.contains("f16"));
    let format = if light { "rgba64" } else { "bgra" };
    let shot = h
        .command_node(&Node::Array(
            ["screenshot-raw", "video", format]
                .map(|a| Node::String(a.to_string()))
                .to_vec(),
        ))
        .map_err(|_| NOT_A_PICTURE.to_string())?;
    let Node::Map(entries) = shot else {
        return Err(NOT_A_PICTURE.to_string());
    };
    let (mut w, mut rows, mut stride, mut data) = (0usize, 0usize, 0usize, Vec::new());
    for (k, v) in entries {
        match (k.as_str(), v) {
            ("w", Node::Int64(i)) => w = i.max(0) as usize,
            ("h", Node::Int64(i)) => rows = i.max(0) as usize,
            ("stride", Node::Int64(i)) => stride = i.max(0) as usize,
            ("data", Node::ByteArray(d)) => data = d,
            _ => {}
        }
    }
    if light {
        (data, stride) = (screen_values(&data, w, rows, stride), w * 4);
    }
    Ok(Still {
        bitmap: bitmap(f, w, rows, stride, &data)?,
        icc: Vec::new(),
    })
}

/// 16-bit RGBA that measures light, its alpha multiplied in (as OpenEXR has it), as 8-bit sRGB in BGRA with the alpha
/// taken out again. Light brighter than white is white.
fn screen_values(rgba: &[u8], w: usize, h: usize, stride: usize) -> Vec<u8> {
    static CURVE: OnceLock<Vec<u8>> = OnceLock::new();
    let curve = CURVE.get_or_init(|| {
        (0..=u16::MAX)
            .map(|v| {
                let x = f32::from(v) / 65535.0;
                let y = if x <= 0.003_130_8 {
                    x * 12.92
                } else {
                    1.055 * x.powf(1.0 / 2.4) - 0.055
                };
                (y * 255.0).round() as u8
            })
            .collect()
    });
    let mut out = Vec::with_capacity(w * h * 4);
    for row in rgba.chunks(stride.max(1)).take(h) {
        for px in row.chunks_exact(8).take(w) {
            let at = |i: usize| u32::from(u16::from_ne_bytes([px[i * 2], px[i * 2 + 1]]));
            let a = at(3);
            let c = |i: usize| match a {
                0 => 0,
                _ => curve[(at(i) * 65535 / a).min(65535) as usize],
            };
            out.extend_from_slice(&[c(2), c(1), c(0), (a >> 8) as u8]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn light_becomes_screen_values() {
        // Half the light of white is 188 on a screen; the second pixel is the same behind half an alpha; the third is
        // brighter than its alpha allows; the fourth cannot be seen. Six bytes more a row than the pixels need.
        let px: [[u16; 4]; 4] = [
            [32768, 0, 65535, 65535],
            [16384, 0, 32768, 32768],
            [65535, 0, 0, 32768],
            [500, 500, 500, 0],
        ];
        let mut row: Vec<u8> = px.iter().flatten().flat_map(|v| v.to_ne_bytes()).collect();
        row.extend([9; 6]);
        let both = [row.clone(), row].concat();
        let out = screen_values(&both, 4, 2, 38);
        let one = [255, 0, 188, 255, 255, 0, 188, 128, 0, 0, 255, 128, 0, 0, 0, 0];
        assert_eq!(out, [one, one].concat());
    }

    #[test]
    fn jpeg_xl_by_its_first_bytes() {
        assert!(is_jxl(&[0xFF, 0x0A, 1, 2]));
        assert!(is_jxl(&[
            0, 0, 0, 0x0C, 0x4A, 0x58, 0x4C, 0x20, 0x0D, 0x0A, 0x87, 0x0A, 0
        ]));
        assert!(!is_jxl(&[0xFF, 0xD8, 0xFF]) && !is_jxl(&[]) && !is_jxl(b"JXL"));
    }
}
