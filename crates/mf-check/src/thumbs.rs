//! `mfcheck thumbs` (DEC-072): the pictures Windows cannot decode through mf_thumbs.dll, the way Windows uses it (class
//! factory, stream, bitmap), without touching the registry; the colours are checked. `--shell <file>…` asks Explorer's own
//! interface instead, for what is registered on this PC.

use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use windows::Win32::Foundation::SIZE;
use windows::Win32::Graphics::Gdi::{BITMAP, DeleteObject, GetObjectW, HBITMAP};
use windows::Win32::System::Com::{
    COINIT_MULTITHREADED, CoInitializeEx, IClassFactory, STGM_READ, STGM_SHARE_DENY_NONE,
};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LOAD_WITH_ALTERED_SEARCH_PATH, LoadLibraryExW};
use windows::Win32::UI::Shell::PropertiesSystem::IInitializeWithStream;
use windows::Win32::UI::Shell::{
    IShellItemImageFactory, IThumbnailProvider, SHCreateItemFromParsingName, SHCreateStreamOnFileEx,
    SIIGBF_THUMBNAILONLY, WTSAT_UNKNOWN,
};
use windows::core::{GUID, HRESULT, Interface, PCWSTR, s};

const CLSID: GUID = GUID::from_u128(0x6b0e6c52_7d0b_4c0e_9a57_3f1d8e24b9c6);
const SIDE: u32 = 256;

type Colour = [u8; 3];
const RED: Colour = [255, 0, 0];
const GREY: Colour = [128, 128, 128];
/// Light of one half, on a screen.
const LIGHT: Colour = [188, 188, 188];
const P3: Colour = [107, 194, 26];

/// tools\corpus\out\photos\more: 600 x 400, a block in the top-left corner, as case 118 has them. The colour in the block,
/// the colour elsewhere and the tolerance; `None` is a file that is no picture.
const FILES: &[(&str, Option<(Colour, Colour, i32)>)] = &[
    ("lossy.jxl", Some((RED, GREY, 24))),
    ("lossless.jxl", Some((RED, GREY, 24))),
    ("deep.jxl", Some((RED, GREY, 24))),
    ("grey.jxl", Some(([76, 76, 76], GREY, 24))),
    ("display-p3.jxl", Some((P3, P3, 10))),
    ("turned-5.jxl", Some((RED, GREY, 40))),
    ("turned-6.jxl", Some((RED, GREY, 40))),
    ("turned-8.jxl", Some((RED, GREY, 40))),
    ("see-through.jxl", Some((RED, GREY, 24))),
    ("really-jpeg.jxl", Some((RED, GREY, 40))),
    ("picture.tga", Some((RED, GREY, 24))),
    ("see-through.tga", Some((RED, GREY, 24))),
    ("really-jpeg.tga", Some((RED, GREY, 40))),
    ("picture.qoi", Some((RED, GREY, 24))),
    ("picture.ppm", Some((RED, GREY, 24))),
    ("picture.pnm", Some((RED, GREY, 24))),
    ("picture.pam", Some((RED, GREY, 24))),
    ("picture.pcx", Some((RED, GREY, 24))),
    ("picture.sgi", Some((RED, GREY, 24))),
    ("picture.jp2", Some((RED, GREY, 24))),
    ("picture.j2k", Some((RED, GREY, 24))),
    ("picture.psd", Some((RED, GREY, 24))),
    ("picture.dds", Some((RED, GREY, 24))),
    ("picture.pgm", Some(([76, 76, 76], GREY, 24))),
    ("picture.pbm", Some(([255, 255, 255], [0, 0, 0], 24))),
    ("light.exr", Some((RED, LIGHT, 12))),
    ("light.hdr", Some((RED, LIGHT, 12))),
    ("light.pfm", Some((RED, LIGHT, 12))),
    ("text.jxl", None),
    ("text.tga", None),
    ("text.exr", None),
    ("cut-short.jxl", None),
];

struct Thumb {
    w: usize,
    h: usize,
    /// BGRA, the top row first.
    px: Vec<u8>,
}

impl Thumb {
    /// The pixels of `b`, which is deleted. Its top row comes first, as in every thumbnail Windows gives.
    fn of(b: HBITMAP) -> Option<Thumb> {
        let mut info = BITMAP::default();
        // SAFETY: a live 32-bit DIB section, whose bits are read before it is deleted.
        unsafe {
            let n = GetObjectW(b.into(), size_of::<BITMAP>() as i32, Some((&raw mut info).cast()));
            let (w, h, stride) = (
                info.bmWidth.max(0) as usize,
                info.bmHeight.max(0) as usize,
                info.bmWidthBytes.max(0) as usize,
            );
            let good = n != 0 && !info.bmBits.is_null() && info.bmBitsPixel == 32 && w * h > 0;
            let px = good.then(|| {
                let all = std::slice::from_raw_parts(info.bmBits.cast::<u8>(), stride * h);
                (0..h)
                    .flat_map(|y| &all[y * stride..][..w * 4])
                    .copied()
                    .collect()
            });
            let _ = DeleteObject(b.into());
            px.map(|px| Thumb { w, h, px })
        }
    }

    /// Red, green and blue at this place, in thousandths of the width and the height.
    fn at(&self, x: usize, y: usize) -> Colour {
        let i = (self.h * y / 1000 * self.w + self.w * x / 1000) * 4;
        [self.px[i + 2], self.px[i + 1], self.px[i]]
    }
}

fn load(dll: &Path) -> Result<IClassFactory, String> {
    let wide = mf_win::to_wide(dll);
    // SAFETY: the library is MediaForm's own and is never unloaded; the function has COM's signature.
    unsafe {
        let m = LoadLibraryExW(PCWSTR(wide.as_ptr()), None, LOAD_WITH_ALTERED_SEARCH_PATH)
            .map_err(|e| format!("{}: {e}", dll.display()))?;
        let get = GetProcAddress(m, s!("DllGetClassObject")).ok_or("no DllGetClassObject")?;
        let get: unsafe extern "system" fn(*const GUID, *const GUID, *mut *mut c_void) -> HRESULT =
            std::mem::transmute(get);
        let mut p = std::ptr::null_mut();
        get(&CLSID, &IClassFactory::IID, &mut p)
            .ok()
            .map_err(|e| e.to_string())?;
        Ok(IClassFactory::from_raw(p))
    }
}

fn thumbnail(dll: &Path, file: &Path) -> Result<Thumb, String> {
    let words = |e: windows::core::Error| e.to_string();
    let factory = load(dll)?;
    let wide = mf_win::to_wide(file);
    // SAFETY: COM calls on live objects with live arguments.
    unsafe {
        let stream = SHCreateStreamOnFileEx(
            PCWSTR(wide.as_ptr()),
            (STGM_READ | STGM_SHARE_DENY_NONE).0,
            0,
            false,
            None,
        )
        .map_err(|e| format!("open: {e}"))?;
        let provider: IThumbnailProvider = factory.CreateInstance(None).map_err(words)?;
        provider
            .cast::<IInitializeWithStream>()
            .and_then(|i| i.Initialize(&stream, STGM_READ.0))
            .map_err(words)?;
        let (mut bitmap, mut alpha) = (HBITMAP::default(), WTSAT_UNKNOWN);
        provider
            .GetThumbnail(SIDE, &mut bitmap, &mut alpha)
            .map_err(words)?;
        Thumb::of(bitmap).ok_or("not a 32-bit bitmap".into())
    }
}

fn near(a: Colour, b: Colour, tolerance: i32) -> bool {
    (0..3).all(|i| (i32::from(a[i]) - i32::from(b[i])).abs() <= tolerance)
}

fn judge(got: Result<Thumb, String>, want: Option<(Colour, Colour, i32)>) -> Result<String, String> {
    match (got, want) {
        (Err(e), None) => Ok(format!("no thumbnail, as it should be ({e})")),
        (Ok(t), None) => Err(format!("{} x {} pixels of a file that is no picture", t.w, t.h)),
        (Err(e), Some(_)) => Err(e),
        (Ok(t), Some((block, rest, tolerance))) => {
            // The places case 118 looks at; the turned pictures and the half that can be seen through have grey in both.
            let (b, r) = (t.at(66, 75), t.at(433, 500));
            let size = (t.w, t.h) == (256, 171);
            let line = format!("{} x {}, block {b:?}, elsewhere {r:?}", t.w, t.h);
            if size && near(b, block, tolerance) && near(r, rest, tolerance) {
                Ok(line)
            } else {
                Err(format!("{line}; wanted 256 x 171, {block:?}, {rest:?}"))
            }
        }
    }
}

/// `dir` holds mf_thumbs.dll and MediaForm.exe.
pub fn run(dir: &Path, corpus: &Path) -> i32 {
    let dll = dir.join("mf_thumbs.dll");
    let next = AtomicUsize::new(0);
    let results = Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| {
                // SAFETY: COM on this thread, for as long as it lives.
                let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some((name, want)) = FILES.get(i) else {
                        break;
                    };
                    let file = corpus.join("out").join("photos").join("more").join(name);
                    let t = Instant::now();
                    let r = if file.is_file() {
                        judge(thumbnail(&dll, &file), *want)
                    } else {
                        Err("the file is missing (tools\\corpus\\make-photos.ps1)".into())
                    };
                    let ms = t.elapsed().as_millis();
                    results.lock().unwrap_or_else(|e| e.into_inner()).push((i, r, ms));
                }
            });
        }
    });
    let mut results = results.into_inner().unwrap_or_else(|e| e.into_inner());
    results.sort_by_key(|r| r.0);
    let mut failed = FILES.len() - results.len();
    for (i, r, ms) in &results {
        let (word, text) = match r {
            Ok(t) => ("PASS", t),
            Err(t) => ("FAIL", t),
        };
        failed += usize::from(r.is_err());
        println!("{word} {} ({ms} ms): {text}", FILES[*i].0);
    }
    let left = std::fs::read_dir(std::env::temp_dir())
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| {
            e.file_name()
                .to_string_lossy()
                .starts_with(&format!("MediaForm-thumbnail-{}-", std::process::id()))
        })
        .count();
    println!(
        "thumbs: {} of {} right, {left} temporary files left",
        FILES.len() - failed,
        FILES.len()
    );
    i32::from(failed > 0 || left > 0)
}

/// What Explorer would show for each file; 1 when it has no thumbnail for one of them.
pub fn shell(files: &[PathBuf]) -> i32 {
    // SAFETY: COM on this thread, for as long as the process lives.
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let mut code = 0;
    for file in files {
        let wide = mf_win::to_wide(std::path::absolute(file).unwrap_or_else(|_| file.clone()));
        let t = Instant::now();
        // SAFETY: COM calls on live objects with live arguments.
        let got = unsafe {
            SHCreateItemFromParsingName::<_, _, IShellItemImageFactory>(PCWSTR(wide.as_ptr()), None).and_then(
                |f| {
                    f.GetImage(
                        SIZE {
                            cx: SIDE as i32,
                            cy: SIDE as i32,
                        },
                        SIIGBF_THUMBNAILONLY,
                    )
                },
            )
        };
        let ms = t.elapsed().as_millis();
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        match got.map(Thumb::of) {
            Ok(Some(t)) => println!(
                "{name} ({ms} ms): {} x {}, block {:?}, elsewhere {:?}",
                t.w,
                t.h,
                t.at(66, 75),
                t.at(433, 500)
            ),
            Ok(None) => println!("{name} ({ms} ms): a thumbnail that is not a 32-bit bitmap"),
            Err(e) => {
                println!("{name} ({ms} ms): no thumbnail ({e})");
                code = 1;
            }
        }
    }
    code
}
