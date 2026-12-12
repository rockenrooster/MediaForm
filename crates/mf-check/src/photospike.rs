//! `mfcheck photo-spike <folder> [--heic-from <image>]` (plans/05-photos.md S9.1): how fast WIC decodes photos,
//! whole and at the size they would be shown, one at a time and on several threads. With `--heic-from`, it first
//! writes `photo-12mp.heic` into the folder with WIC's HEIF encoder (if Windows has one). `--heic-browse` writes
//! `browse-heic` from `browse` and measures it (`--no-measure`: only writes; `tools\corpus\make-photos.ps1`).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use windows::Win32::Foundation::{GENERIC_READ, GENERIC_WRITE};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_ContainerFormatHeif, GUID_WICPixelFormat32bppPBGRA, IWICBitmapFrameDecode,
    IWICBitmapSource, IWICBitmapSourceTransform, IWICImagingFactory, IWICPixelFormatInfo,
    WICBitmapDitherTypeNone, WICBitmapEncoderNoCache, WICBitmapInterpolationModeFant,
    WICBitmapPaletteTypeCustom, WICBitmapTransformRotate0, WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
};
use windows::core::{GUID, Interface, PCWSTR};

type R<T> = windows::core::Result<T>;

fn factory() -> R<IWICImagingFactory> {
    // SAFETY: COM initialisation for this thread and a plain factory creation.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)
    }
}

fn frame(f: &IWICImagingFactory, path: &Path) -> R<IWICBitmapFrameDecode> {
    let wide = mf_win::to_wide(path.as_os_str());
    // SAFETY: a decoder on a file path that lives for the call.
    unsafe {
        let dec = f.CreateDecoderFromFilename(
            PCWSTR(wide.as_ptr()),
            None,
            GENERIC_READ,
            WICDecodeMetadataCacheOnDemand,
        )?;
        dec.GetFrame(0)
    }
}

/// The largest size with the picture's shape that fits in the box (never larger than the picture).
fn fit(w: u32, h: u32, bw: u32, bh: u32) -> (u32, u32) {
    let s = (bw as f64 / w as f64).min(bh as f64 / h as f64).min(1.0);
    (
        ((w as f64 * s).round() as u32).max(1),
        ((h as f64 * s).round() as u32).max(1),
    )
}

/// Every pixel of `src` as premultiplied BGRA.
fn pixels(f: &IWICImagingFactory, src: &IWICBitmapSource) -> R<(u32, u32, Vec<u8>)> {
    // SAFETY: COM calls on live objects; the buffer is exactly stride × height.
    unsafe {
        let conv = f.CreateFormatConverter()?;
        conv.Initialize(
            src,
            &GUID_WICPixelFormat32bppPBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )?;
        let (mut w, mut h) = (0, 0);
        conv.GetSize(&mut w, &mut h)?;
        let mut buf = vec![0u8; (w * h * 4) as usize];
        conv.CopyPixels(std::ptr::null(), w * 4, &mut buf)?;
        Ok((w, h, buf))
    }
}

fn bits_per_pixel(f: &IWICImagingFactory, fmt: &GUID) -> R<u32> {
    // SAFETY: component information for a pixel format GUID.
    unsafe {
        let info: IWICPixelFormatInfo = f.CreateComponentInfo(fmt)?.cast()?;
        info.GetBitsPerPixel()
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Method {
    /// The whole picture.
    Full,
    /// `IWICBitmapScaler` (Fant) straight from the frame to the box.
    Scaler,
    /// The decoder scales by a power of two first (`IWICBitmapSourceTransform`), then Fant to the box.
    Transform,
    /// The decoder's smallest power-of-two size that is still at least a quarter of the box, no further scaling.
    Quick,
}

/// Decodes `path` by `method` for a `bw`×`bh` box; returns the size decoded by the codec and the size delivered.
fn decode(
    f: &IWICImagingFactory,
    path: &Path,
    method: Method,
    bw: u32,
    bh: u32,
) -> R<((u32, u32), (u32, u32))> {
    let fr = frame(f, path)?;
    let (mut w, mut h) = (0, 0);
    // SAFETY: COM calls on live objects.
    unsafe { fr.GetSize(&mut w, &mut h)? };
    let (tw, th) = fit(w, h, bw, bh);
    match method {
        Method::Full => {
            let (pw, ph, _) = pixels(f, &fr.cast()?)?;
            Ok(((w, h), (pw, ph)))
        }
        Method::Scaler => {
            // SAFETY: as above.
            let s = unsafe {
                let s = f.CreateBitmapScaler()?;
                s.Initialize(&fr, tw, th, WICBitmapInterpolationModeFant)?;
                s
            };
            let (pw, ph, _) = pixels(f, &s.cast()?)?;
            Ok(((w, h), (pw, ph)))
        }
        Method::Transform | Method::Quick => {
            let Ok(t) = fr.cast::<IWICBitmapSourceTransform>() else {
                // No native scaling: the scaler path.
                return decode(f, path, Method::Scaler, bw, bh);
            };
            // The largest power-of-two reduction (up to 1/8) that keeps at least the box (Transform) or a quarter
            // of it (Quick).
            let (need_w, need_h) = if method == Method::Quick {
                (tw / 4, th / 4)
            } else {
                (tw, th)
            };
            let mut k = 0;
            while k < 3 && (w >> (k + 1)) >= need_w.max(1) && (h >> (k + 1)) >= need_h.max(1) {
                k += 1;
            }
            let (mut cw, mut ch) = (w >> k, h >> k);
            let mut fmt = GUID_WICPixelFormat32bppPBGRA;
            // SAFETY: in/out parameters on the stack; the buffer is stride × height.
            let bitmap = unsafe {
                t.GetClosestSize(&mut cw, &mut ch)?;
                t.GetClosestPixelFormat(&mut fmt)?;
                let bpp = bits_per_pixel(f, &fmt)?;
                let stride = (cw * bpp).div_ceil(32) * 4;
                let mut buf = vec![0u8; (stride * ch) as usize];
                t.CopyPixels(
                    std::ptr::null(),
                    cw,
                    ch,
                    &fmt,
                    WICBitmapTransformRotate0,
                    stride,
                    &mut buf,
                )?;
                f.CreateBitmapFromMemory(cw, ch, &fmt, stride, &buf)?
            };
            if method == Method::Quick || (cw, ch) == (tw, th) {
                let (pw, ph, _) = pixels(f, &bitmap.cast()?)?;
                return Ok(((cw, ch), (pw, ph)));
            }
            // SAFETY: as above.
            let s = unsafe {
                let s = f.CreateBitmapScaler()?;
                s.Initialize(&bitmap, tw, th, WICBitmapInterpolationModeFant)?;
                s
            };
            let (pw, ph, _) = pixels(f, &s.cast()?)?;
            Ok(((cw, ch), (pw, ph)))
        }
    }
}

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.0
}

/// The median of `n` timed decodes (after one untimed warm-up), in ms.
fn timed(
    f: &IWICImagingFactory,
    path: &Path,
    m: Method,
    bw: u32,
    bh: u32,
    n: usize,
) -> Result<(f64, String), String> {
    let first = decode(f, path, m, bw, bh).map_err(|e| e.to_string())?;
    let mut v: Vec<f64> = (0..n)
        .map(|_| {
            let t = Instant::now();
            let _ = decode(f, path, m, bw, bh);
            ms(t)
        })
        .collect();
    v.sort_by(|a, b| a.total_cmp(b));
    let ((cw, ch), (pw, ph)) = first;
    Ok((v[v.len() / 2], format!("codec {cw}x{ch} -> {pw}x{ph}")))
}

/// Writes a 4000×3000 HEIC made from `src` with WIC's HEIF encoder.
pub fn write_heic(f: &IWICImagingFactory, src: &Path, out: &Path) -> R<()> {
    let fr = frame(f, src)?;
    let wide = mf_win::to_wide(out.as_os_str());
    // SAFETY: COM calls with live arguments; released at the end of scope.
    unsafe {
        let s = f.CreateBitmapScaler()?;
        s.Initialize(&fr, 4000, 3000, WICBitmapInterpolationModeFant)?;
        let stream = f.CreateStream()?;
        stream.InitializeFromFilename(PCWSTR(wide.as_ptr()), GENERIC_WRITE.0)?;
        let encoder = f.CreateEncoder(&GUID_ContainerFormatHeif, std::ptr::null())?;
        encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
        let mut frame = None;
        let mut props = None;
        encoder.CreateNewFrame(&mut frame, &mut props)?;
        let frame = frame.ok_or_else(windows::core::Error::empty)?;
        frame.Initialize(props.as_ref())?;
        frame.WriteSource(&s, std::ptr::null())?;
        frame.Commit()?;
        encoder.Commit()?;
    }
    Ok(())
}

/// `mfcheck photo-convert <in> <out>`: writes `out` with WIC's encoder for its extension (`.heic`: HEIF; `.jxr`: JPEG
/// XR), for the photo corpus (`tools\corpus\make-photos.ps1`): ffmpeg writes neither.
pub fn convert(args: &[String]) -> i32 {
    let (Some(src), Some(out)) = (args.first(), args.get(1)) else {
        eprintln!("usage: mfcheck photo-convert <in> <out.heic|out.jxr>");
        return 2;
    };
    let container = if out.to_ascii_lowercase().ends_with(".jxr") {
        windows::Win32::Graphics::Imaging::GUID_ContainerFormatWmp
    } else {
        GUID_ContainerFormatHeif
    };
    let run = || -> R<()> {
        let f = factory()?;
        let fr = frame(&f, Path::new(src))?;
        let wide = mf_win::to_wide(Path::new(out).as_os_str());
        // SAFETY: COM calls with live arguments; released at the end of scope.
        unsafe {
            let stream = f.CreateStream()?;
            stream.InitializeFromFilename(PCWSTR(wide.as_ptr()), GENERIC_WRITE.0)?;
            let encoder = f.CreateEncoder(&container, std::ptr::null())?;
            encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
            let mut frame = None;
            let mut props = None;
            encoder.CreateNewFrame(&mut frame, &mut props)?;
            let frame = frame.ok_or_else(windows::core::Error::empty)?;
            frame.Initialize(props.as_ref())?;
            frame.WriteSource(&fr, std::ptr::null())?;
            frame.Commit()?;
            encoder.Commit()?;
        }
        Ok(())
    };
    match run() {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("photo-convert: {e}");
            1
        }
    }
}

fn images_in(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file())
        .collect();
    v.sort();
    v
}

/// Decodes `jobs` photos from `files` on `threads` threads; photos per second.
fn throughput(files: &[PathBuf], threads: usize, jobs: usize, m: Method, bw: u32, bh: u32) -> f64 {
    let next = AtomicUsize::new(0);
    let t = Instant::now();
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                let Ok(f) = factory() else { return };
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    if i >= jobs {
                        break;
                    }
                    let _ = decode(&f, &files[i % files.len()], m, bw, bh);
                }
            });
        }
    });
    jobs as f64 / t.elapsed().as_secs_f64()
}

pub fn run(args: &[String]) -> i32 {
    let Some(dir) = args.first().map(PathBuf::from) else {
        eprintln!("usage: mfcheck photo-spike <folder> [--heic-from <image>]");
        return 2;
    };
    let Ok(f) = factory() else {
        eprintln!("photo-spike: no WIC factory");
        return 1;
    };
    if let Some(i) = args.iter().position(|a| a == "--heic-from") {
        if let Some(src) = args.get(i + 1) {
            let out = dir.join("photo-12mp.heic");
            match write_heic(&f, Path::new(src), &out) {
                Ok(()) => println!(
                    "heic: written with WIC's HEIF encoder ({} bytes)",
                    std::fs::metadata(&out).map(|m| m.len()).unwrap_or(0)
                ),
                Err(e) => println!("heic: WIC could not encode HEIF: {e}"),
            }
        }
    }
    println!(
        "logical processors: {}",
        std::thread::available_parallelism().map(|n| n.get()).unwrap_or(0)
    );
    // `--thumbs`: how fast each file's embedded preview (`GetThumbnail`) comes, and how big it is.
    if args.iter().any(|a| a == "--thumbs") {
        let mut files = images_in(&dir);
        for sub in ["browse", "browse-heic"] {
            files.extend(images_in(&dir.join(sub)).into_iter().take(2));
        }
        for p in &files {
            let name = p
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let t = Instant::now();
            let r = frame(&f, p).and_then(|fr| {
                // SAFETY: COM calls on a live frame.
                let th = unsafe { fr.GetThumbnail()? };
                pixels(&f, &th)
            });
            match r {
                Ok((w, h, _)) => println!("{name}: preview {w}x{h} in {:.1} ms", ms(t)),
                Err(e) => println!("{name}: no preview ({e}) after {:.1} ms", ms(t)),
            }
        }
        return 0;
    }
    // `--heic-browse`: the browsing folder again as 12-MP HEICs, then only the browsing measurement for both.
    if args.iter().any(|a| a == "--heic-browse") {
        let jpegs = images_in(&dir.join("browse"));
        let out = dir.join("browse-heic");
        let _ = std::fs::create_dir_all(&out);
        for (i, p) in jpegs.iter().enumerate() {
            let target = out.join(format!("IMG_{:04}.heic", i + 1));
            if !target.exists() {
                if let Err(e) = write_heic(&f, p, &target) {
                    println!("heic: {e}");
                    return 1;
                }
            }
        }
        let heics = images_in(&out);
        if args.iter().any(|a| a == "--no-measure") {
            println!("heic: {} written", heics.len());
            return 0;
        }
        println!(
            "\n== {} 12-MP HEICs, photos per second by threads ==",
            heics.len()
        );
        for (bw, bh) in [(1920u32, 1080u32), (3840, 2160)] {
            for (label, m) in [("transform", Method::Transform), ("quick", Method::Quick)] {
                let mut line = format!("box {bw}x{bh} {label}:");
                for threads in [1, 2, 4, 8, 12, 16] {
                    let jobs = heics.len() * 2;
                    line.push_str(&format!(
                        " {threads}t {:.0}/s;",
                        throughput(&heics, threads, jobs, m, bw, bh)
                    ));
                }
                println!("{line}");
            }
        }
        return 0;
    }
    let browse = images_in(&dir.join("browse"));
    let mut singles = images_in(&dir);
    singles.extend(browse.iter().take(1).cloned());
    for (bw, bh) in [(1920u32, 1080u32), (3840, 2160)] {
        println!("\n== one photo at a time, box {bw}x{bh} (median of 5 after a warm-up) ==");
        for p in &singles {
            let name = p
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let mut line = format!("{name}:");
            for (label, m) in [
                ("full", Method::Full),
                ("scaler", Method::Scaler),
                ("transform", Method::Transform),
                ("quick", Method::Quick),
            ] {
                match timed(&f, p, m, bw, bh, 5) {
                    Ok((t, what)) => line.push_str(&format!(" {label} {t:.1} ms ({what});")),
                    Err(e) => line.push_str(&format!(" {label} failed: {e};")),
                }
            }
            println!("{line}");
        }
    }
    if !browse.is_empty() {
        println!(
            "\n== {} 24-MP JPEGs, photos per second by threads ==",
            browse.len()
        );
        for (bw, bh) in [(1920u32, 1080u32), (3840, 2160)] {
            for (label, m) in [("transform", Method::Transform), ("quick", Method::Quick)] {
                let mut line = format!("box {bw}x{bh} {label}:");
                for threads in [1, 2, 4, 8, 12, 16] {
                    let jobs = browse.len() * 3;
                    line.push_str(&format!(
                        " {threads}t {:.0}/s;",
                        throughput(&browse, threads, jobs, m, bw, bh)
                    ));
                }
                println!("{line}");
            }
        }
    }
    0
}
