//! The photo view's pictures (plans/05-photos.md §3): a pool of WIC decoders on worker threads, and the view's list,
//! cache and stepping rules. Photos never go through the engine.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{GENERIC_READ, GENERIC_WRITE, HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_ContainerFormatPng, GUID_WICPixelFormat32bppBGRA,
    GUID_WICPixelFormat32bppPBGRA, IWICBitmapCodecInfo, IWICBitmapFrameDecode, IWICBitmapSource,
    IWICBitmapSourceTransform, IWICColorContext, IWICImagingFactory, IWICMetadataBlockReader,
    IWICMetadataBlockWriter, IWICPixelFormatInfo, WICBitmapCacheOnLoad, WICBitmapDitherTypeNone,
    WICBitmapEncoderNoCache, WICBitmapInterpolationModeFant, WICBitmapPaletteTypeCustom,
    WICBitmapTransformFlipHorizontal, WICBitmapTransformFlipVertical, WICBitmapTransformOptions,
    WICBitmapTransformRotate0, WICBitmapTransformRotate90, WICBitmapTransformRotate180,
    WICBitmapTransformRotate270, WICColorContextProfile, WICComponentEnumerateDefault,
    WICDecodeMetadataCacheOnDemand, WICDecoder,
};
use windows::Win32::System::Com::StructuredStorage::{PROPVARIANT, PropVariantClear, PropVariantToUInt16};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;
use windows::core::{GUID, Interface, PCWSTR, w};

use crate::msg;

/// How sharp a decode is (§3.2): the window's size, or the decoder's 1/8 for a held arrow.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quality {
    Quick,
    Full,
}

/// A decoded picture: premultiplied BGRA, `w * 4` bytes a row, already turned the way the photo's EXIF says.
pub struct Picture {
    pub w: u32,
    pub h: u32,
    pub bgra: Vec<u8>,
    /// The photo's own size, turned the way it is shown.
    pub src_w: u32,
    pub src_h: u32,
    pub decode_ms: f32,
}

pub struct Job {
    pub path: String,
    pub quality: Quality,
    /// The box the picture is decoded for (the window's client size in pixels).
    pub bw: u32,
    pub bh: u32,
}

impl Job {
    fn key(&self) -> Key {
        (self.path.clone(), self.quality, self.bw, self.bh)
    }
}

pub struct Done {
    pub path: String,
    pub quality: Quality,
    pub bw: u32,
    pub bh: u32,
    pub result: Result<Arc<Picture>, String>,
}

/// A job by what it makes: path, quality and box.
type Key = (String, Quality, u32, u32);

struct Queue {
    waiting: VecDeque<Job>,
    /// Started and not finished: a new wish list does not ask for them again.
    running: Vec<Key>,
    quit: bool,
}

struct Shared {
    jobs: Mutex<Queue>,
    cv: Condvar,
    done: Mutex<Vec<Done>>,
    hwnd: AtomicIsize,
}

/// The decoders: 4 threads (2 on a PC with fewer than 6 logical processors) at normal priority (S9.1, M9.1).
pub struct Pool {
    shared: Arc<Shared>,
    threads: Vec<JoinHandle<()>>,
}

impl Pool {
    pub fn new(hwnd: HWND) -> Pool {
        let shared = Arc::new(Shared {
            jobs: Mutex::new(Queue {
                waiting: VecDeque::new(),
                running: Vec::new(),
                quit: false,
            }),
            cv: Condvar::new(),
            done: Mutex::new(Vec::new()),
            hwnd: AtomicIsize::new(hwnd.0 as isize),
        });
        let n = if std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4) >= 6 {
            4
        } else {
            2
        };
        let threads = (0..n)
            .filter_map(|i| {
                let s = shared.clone();
                std::thread::Builder::new()
                    .name(format!("mf-photo-{i}"))
                    .spawn(move || worker(s))
                    .ok()
            })
            .collect();
        Pool { shared, threads }
    }

    /// Replaces the jobs not yet started with `jobs`, first one first; jobs already running are not repeated.
    pub fn want(&self, jobs: Vec<Job>) {
        let mut q = self.shared.jobs.lock().unwrap_or_else(|e| e.into_inner());
        let running = std::mem::take(&mut q.running);
        q.waiting = jobs.into_iter().filter(|j| !running.contains(&j.key())).collect();
        q.running = running;
        self.shared.cv.notify_all();
    }

    pub fn take(&self) -> Vec<Done> {
        std::mem::take(&mut *self.shared.done.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

impl Drop for Pool {
    fn drop(&mut self) {
        {
            let mut q = self.shared.jobs.lock().unwrap_or_else(|e| e.into_inner());
            q.waiting.clear();
            q.quit = true;
        }
        self.shared.cv.notify_all();
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
    }
}

fn worker(s: Arc<Shared>) {
    // Normal priority: Windows 11 runs below-normal threads on a hybrid CPU's efficiency cores, where a 24-MP JPEG
    // took up to 860 ms instead of 92 ms (M9.1). Four threads leave the rest of the PC most of its cores.
    // SAFETY: COM for WIC on this thread.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    // SAFETY: a plain factory creation on this thread.
    let factory: Option<IWICImagingFactory> =
        unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok() };
    loop {
        let job = {
            let mut q = s.jobs.lock().unwrap_or_else(|e| e.into_inner());
            loop {
                if q.quit {
                    return;
                }
                if let Some(j) = q.waiting.pop_front() {
                    q.running.push(j.key());
                    break j;
                }
                q = s.cv.wait(q).unwrap_or_else(|e| e.into_inner());
            }
        };
        let t = Instant::now();
        let result = match &factory {
            Some(f) => decode(f, &job.path, job.quality, job.bw, job.bh).map(|mut p| {
                p.decode_ms = t.elapsed().as_secs_f32() * 1000.0;
                Arc::new(p)
            }),
            None => Err("Windows' image decoder (WIC) is not available.".to_string()),
        };
        let key = job.key();
        s.jobs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .running
            .retain(|k| k != &key);
        s.done.lock().unwrap_or_else(|e| e.into_inner()).push(Done {
            path: job.path,
            quality: job.quality,
            bw: job.bw,
            bh: job.bh,
            result,
        });
        let h = s.hwnd.load(Ordering::SeqCst);
        // SAFETY: posting to our own window.
        let _ = unsafe { PostMessageW(Some(HWND(h as *mut _)), msg::PHOTO, WPARAM(0), LPARAM(0)) };
    }
}

/// A photo in all its pixels (`Cmd::CopyPicture`), on a worker thread of its own.
pub fn decode_whole(path: &str) -> Option<Picture> {
    decode_alone(path, u32::MAX)
}

/// A photo that fits a square of `side` pixels, decoded on this thread, which has not used COM yet.
pub fn decode_alone(path: &str, side: u32) -> Option<Picture> {
    // SAFETY: COM for WIC on this short-lived thread, and a plain factory creation on it.
    let factory: IWICImagingFactory = unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?
    };
    decode(&factory, path, Quality::Full, side, side).ok()
}

/// A frame of a film turned clockwise by a quarter, a half or three quarters: its width, height and pixels then. The
/// engine turns only what it draws; previews, copied pictures and screenshots come as the film is stored, which for a
/// phone's portrait clip is lying on its side.
pub fn turned(bgra: Vec<u8>, w: u32, h: u32, degrees: i64) -> (u32, u32, Vec<u8>) {
    let (across, down) = (w as usize, h as usize);
    let turn = degrees.rem_euclid(360);
    let (tw, th) = match turn {
        90 | 270 => (down, across),
        180 => (across, down),
        _ => return (w, h, bgra),
    };
    let mut out = Vec::with_capacity(bgra.len());
    for y in 0..th {
        for x in 0..tw {
            let (sx, sy) = match turn {
                90 => (y, down - 1 - x),
                180 => (across - 1 - x, down - 1 - y),
                _ => (across - 1 - y, x),
            };
            let i = (sy * across + sx) * 4;
            out.extend_from_slice(&bgra[i..i + 4]);
        }
    }
    (tw as u32, th as u32, out)
}

/// The same for a screenshot the engine has saved (PNG), on a worker thread: in the depth it has, with what it says of
/// its colours. If it cannot be done the file stays as it is.
pub fn turn_file(path: &str, degrees: i64) -> windows::core::Result<()> {
    let by = match degrees.rem_euclid(360) {
        90 => WICBitmapTransformRotate90,
        180 => WICBitmapTransformRotate180,
        270 => WICBitmapTransformRotate270,
        _ => return Ok(()),
    };
    let new = format!("{path}.turned");
    let done = write_turned(path, &new, by).and_then(|()| Ok(std::fs::rename(&new, path)?));
    if done.is_err() {
        // Nor does anything stay behind.
        let _ = std::fs::remove_file(&new);
    }
    done
}

fn write_turned(path: &str, new: &str, by: WICBitmapTransformOptions) -> windows::core::Result<()> {
    let (from, to) = (mf_win::to_wide(path), mf_win::to_wide(new));
    // SAFETY: COM calls with live arguments on a thread of our own; the files are closed when the block ends.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let source = factory
            .CreateDecoderFromFilename(
                PCWSTR(from.as_ptr()),
                None,
                GENERIC_READ,
                WICDecodeMetadataCacheOnDemand,
            )?
            .GetFrame(0)?;
        // In memory first: turning reads the picture by columns, and the file only gives rows.
        let whole = factory.CreateBitmapFromSource(&source, WICBitmapCacheOnLoad)?;
        let turned = factory.CreateBitmapFlipRotator()?;
        turned.Initialize(&whole, by)?;
        let stream = factory.CreateStream()?;
        stream.InitializeFromFilename(PCWSTR(to.as_ptr()), GENERIC_WRITE.0)?;
        let encoder = factory.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
        encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
        let (mut frame, mut options) = (None, None);
        encoder.CreateNewFrame(&mut frame, &mut options)?;
        let frame = frame.ok_or_else(windows::core::Error::empty)?;
        frame.Initialize(options.as_ref())?;
        if let (Ok(about), Ok(old)) = (
            frame.cast::<IWICMetadataBlockWriter>(),
            source.cast::<IWICMetadataBlockReader>(),
        ) {
            let _ = about.InitializeFromBlockReader(&old);
        }
        let mut format = turned.GetPixelFormat()?;
        frame.SetPixelFormat(&mut format)?;
        frame.WriteSource(&turned, std::ptr::null())?;
        frame.Commit()?;
        encoder.Commit()
    }
}

/// The largest size with this shape that fits the box, never larger than the picture itself.
pub fn fit(w: u32, h: u32, bw: u32, bh: u32) -> (u32, u32) {
    if w == 0 || h == 0 {
        return (1, 1);
    }
    let s = (bw.max(1) as f64 / w as f64)
        .min(bh.max(1) as f64 / h as f64)
        .min(1.0);
    (
        ((w as f64 * s).round() as u32).max(1),
        ((h as f64 * s).round() as u32).max(1),
    )
}

/// EXIF orientation (1–8) as WIC's turn-and-flip, and whether width and height swap.
fn orientation_transform(o: u16) -> (WICBitmapTransformOptions, bool) {
    let both =
        |a: WICBitmapTransformOptions, b: WICBitmapTransformOptions| WICBitmapTransformOptions(a.0 | b.0);
    match o {
        2 => (WICBitmapTransformFlipHorizontal, false),
        3 => (WICBitmapTransformRotate180, false),
        4 => (WICBitmapTransformFlipVertical, false),
        // WIC flips first, then turns (case 58 found it): transpose (5) is a mirror and three quarters, transverse (7)
        // a mirror and one quarter.
        5 => (
            both(WICBitmapTransformRotate270, WICBitmapTransformFlipHorizontal),
            true,
        ),
        6 => (WICBitmapTransformRotate90, true),
        7 => (
            both(WICBitmapTransformRotate90, WICBitmapTransformFlipHorizontal),
            true,
        ),
        8 => (WICBitmapTransformRotate270, true),
        _ => (WICBitmapTransformRotate0, false),
    }
}

/// The photo's EXIF orientation, 1 when it has none.
fn orientation(frame: &IWICBitmapFrameDecode) -> u16 {
    // SAFETY: COM calls on a live frame; the PROPVARIANT is cleared after use.
    unsafe {
        let Ok(reader) = frame.GetMetadataQueryReader() else {
            return 1;
        };
        for name in [
            w!("System.Photo.Orientation"),
            w!("/app1/ifd/{ushort=274}"),
            w!("/ifd/{ushort=274}"),
        ] {
            let mut v = PROPVARIANT::default();
            if reader.GetMetadataByName(name, &mut v).is_ok() {
                let o = PropVariantToUInt16(&v).unwrap_or(1);
                let _ = PropVariantClear(&mut v);
                if (1..=8).contains(&o) {
                    return o;
                }
            }
        }
        1
    }
}

/// The frame's embedded colour profile, if it has one (EXIF's sRGB tag needs nothing done).
fn embedded_profile(f: &IWICImagingFactory, frame: &IWICBitmapFrameDecode) -> Option<IWICColorContext> {
    // SAFETY: COM calls on live objects; the slice holds what the frame reports.
    unsafe {
        let mut n = 0u32;
        frame.GetColorContexts(&mut [], &mut n).ok()?;
        if n == 0 {
            return None;
        }
        let mut slots: Vec<Option<IWICColorContext>> = (0..n).map(|_| f.CreateColorContext().ok()).collect();
        frame.GetColorContexts(&mut slots, &mut n).ok()?;
        slots
            .into_iter()
            .flatten()
            .find(|c| c.GetType().map(|t| t == WICColorContextProfile).unwrap_or(false))
    }
}

fn bits_per_pixel(f: &IWICImagingFactory, fmt: &GUID) -> windows::core::Result<u32> {
    // SAFETY: component information for a pixel format GUID.
    unsafe {
        let info: IWICPixelFormatInfo = f.CreateComponentInfo(fmt)?.cast()?;
        info.GetBitsPerPixel()
    }
}

/// `source` with its colours in sRGB, 32-bit BGRA with the alpha not multiplied in.
fn in_srgb(
    f: &IWICImagingFactory,
    source: &IWICBitmapSource,
    profile: &IWICColorContext,
) -> windows::core::Result<IWICBitmapSource> {
    // SAFETY: COM calls on live objects.
    unsafe {
        let srgb = f.CreateColorContext()?;
        srgb.InitializeFromExifColorSpace(1)?;
        let bgra = f.CreateFormatConverter()?;
        bgra.Initialize(
            source,
            &GUID_WICPixelFormat32bppBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )?;
        let t = f.CreateColorTransformer()?;
        t.Initialize(&bgra, profile, &srgb, &GUID_WICPixelFormat32bppBGRA)?;
        t.cast()
    }
}

/// `source` as premultiplied BGRA.
fn premultiplied(
    f: &IWICImagingFactory,
    source: &IWICBitmapSource,
) -> windows::core::Result<IWICBitmapSource> {
    // SAFETY: COM calls on live objects.
    unsafe {
        let conv = f.CreateFormatConverter()?;
        conv.Initialize(
            source,
            &GUID_WICPixelFormat32bppPBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )?;
        conv.cast()
    }
}

/// The size and the pixels of a 32-bit `source`.
fn pixels(source: &IWICBitmapSource) -> windows::core::Result<(u32, u32, Vec<u8>)> {
    let (mut w, mut h) = (0u32, 0u32);
    // SAFETY: the buffer is sized from what the source reports.
    unsafe {
        source.GetSize(&mut w, &mut h)?;
        let mut bgra = vec![0u8; w as usize * h as usize * 4];
        source.CopyPixels(std::ptr::null(), w * 4, &mut bgra)?;
        Ok((w, h, bgra))
    }
}

/// Decodes one photo for a `bw`×`bh` box: with MediaForm's own decoders the types Windows has none for (stills.rs), with
/// Windows' the others, and whichever can read it when a file is not what its name says.
pub fn decode(f: &IWICImagingFactory, path: &str, q: Quality, bw: u32, bh: u32) -> Result<Picture, String> {
    if crate::stills::ours(path) {
        return decode_ours(f, path, q, bw, bh).or_else(|e| decode_wic(f, path, q, bw, bh).map_err(|_| e));
    }
    decode_wic(f, path, q, bw, bh).or_else(|e| {
        if crate::stills::looks_like_jxl(path) {
            decode_ours(f, path, q, bw, bh)
        } else {
            Err(e)
        }
    })
}

/// A photo decoded whole by stills.rs, already turned the way it is shown: scaled, in sRGB, premultiplied.
fn decode_ours(f: &IWICImagingFactory, path: &str, q: Quality, bw: u32, bh: u32) -> Result<Picture, String> {
    let still = crate::stills::decode(f, path)?;
    let run = || -> windows::core::Result<Picture> {
        let (mut src_w, mut src_h) = (0u32, 0u32);
        // SAFETY: COM calls on live objects; the profile is copied by WIC.
        unsafe {
            still.bitmap.GetSize(&mut src_w, &mut src_h)?;
            let profile = (!still.icc.is_empty())
                .then(|| {
                    let c = f.CreateColorContext()?;
                    c.InitializeFromMemory(&still.icc)?;
                    Ok::<_, windows::core::Error>(c)
                })
                .and_then(Result::ok);
            let mut source: IWICBitmapSource = still.bitmap.cast()?;
            if profile.is_none() {
                source = premultiplied(f, &source)?;
            }
            let (tw, th) = fit(src_w, src_h, bw, bh);
            let (dw, dh) = match q {
                Quality::Full => (tw, th),
                Quality::Quick => ((tw / 4).max(1), (th / 4).max(1)),
            };
            if (dw, dh) != (src_w, src_h) {
                let s = f.CreateBitmapScaler()?;
                s.Initialize(&source, dw, dh, WICBitmapInterpolationModeFant)?;
                source = s.cast()?;
            }
            if let Some(p) = profile {
                source = premultiplied(f, &in_srgb(f, &source, &p).unwrap_or(source))?;
            }
            let (w, h, bgra) = pixels(&source)?;
            Ok(Picture {
                w,
                h,
                bgra,
                src_w,
                src_h,
                decode_ms: 0.0,
            })
        }
    };
    run().map_err(|e| format!("This photo could not be read ({e})."))
}

/// Decodes one photo for a `bw`×`bh` box with Windows' decoders (§3.2): scaled inside the decoder when it can, else
/// decoded whole into memory and scaled from there; turned as its EXIF says; colour-managed to sRGB; premultiplied BGRA.
fn decode_wic(f: &IWICImagingFactory, path: &str, q: Quality, bw: u32, bh: u32) -> Result<Picture, String> {
    let wide = mf_win::to_wide(path);
    let words = |e: windows::core::Error| describe(f, path, &e);
    // SAFETY: COM calls on live objects created here; buffers are sized from the sizes the codec reports.
    unsafe {
        let t0 = Instant::now();
        let mut marks: Vec<(&str, f32)> = Vec::new();
        let mut mark = |name: &'static str| marks.push((name, t0.elapsed().as_secs_f32() * 1000.0));
        let decoder = f
            .CreateDecoderFromFilename(
                PCWSTR(wide.as_ptr()),
                None,
                GENERIC_READ,
                WICDecodeMetadataCacheOnDemand,
            )
            .map_err(words)?;
        let frame = decoder.GetFrame(0).map_err(words)?;
        let (mut w, mut h) = (0u32, 0u32);
        frame.GetSize(&mut w, &mut h).map_err(words)?;
        mark("open");
        let (turn, swap) = orientation_transform(orientation(&frame));
        mark("orientation");
        let (src_w, src_h) = if swap { (h, w) } else { (w, h) };
        // The size to deliver, in the photo's stored orientation.
        let (tw, th) = {
            let (a, b) = fit(src_w, src_h, bw, bh);
            if swap { (b, a) } else { (a, b) }
        };
        let (need_w, need_h) = match q {
            Quality::Full => (tw, th),
            Quality::Quick => ((tw / 4).max(1), (th / 4).max(1)),
        };
        // The decoder's own scaling by a power of two (JPEG), then Fant to the exact size.
        let mut source: IWICBitmapSource = frame.cast().map_err(words)?;
        let mut cur = (w, h);
        if let Ok(t) = frame.cast::<IWICBitmapSourceTransform>() {
            let mut k = 0;
            while k < 3 && (w >> (k + 1)) >= need_w && (h >> (k + 1)) >= need_h {
                k += 1;
            }
            if k > 0 {
                let (mut cw, mut ch) = (w >> k, h >> k);
                let mut fmt = GUID_WICPixelFormat32bppPBGRA;
                if t.GetClosestSize(&mut cw, &mut ch).is_ok() && t.GetClosestPixelFormat(&mut fmt).is_ok() {
                    let bpp = bits_per_pixel(f, &fmt).map_err(words)?;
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
                    )
                    .map_err(words)?;
                    source = f
                        .CreateBitmapFromMemory(cw, ch, &fmt, stride, &buf)
                        .map_err(words)?
                        .cast()
                        .map_err(words)?;
                    cur = (cw, ch);
                }
            }
        } else if (w, h) != (tw, th) && q == Quality::Full {
            // No scaling in the codec: decode once into memory (a scaler pulling rows from a codec such as HEIF's
            // makes it decode several times over, S9.1).
            source = f
                .CreateBitmapFromSource(&frame, WICBitmapCacheOnLoad)
                .map_err(words)?
                .cast()
                .map_err(words)?;
        }
        let (dw, dh) = match q {
            Quality::Full => (tw, th),
            // Quick: what the decoder gave, or a quarter of the box from a codec that cannot scale.
            Quality::Quick if cur != (w, h) => cur,
            Quality::Quick => (need_w, need_h),
        };
        if cur != (dw, dh) {
            if cur == (w, h) && q == Quality::Quick && frame.cast::<IWICBitmapSourceTransform>().is_err() {
                source = f
                    .CreateBitmapFromSource(&frame, WICBitmapCacheOnLoad)
                    .map_err(words)?
                    .cast()
                    .map_err(words)?;
            }
            let s = f.CreateBitmapScaler().map_err(words)?;
            s.Initialize(&source, dw, dh, WICBitmapInterpolationModeFant)
                .map_err(words)?;
            source = s.cast().map_err(words)?;
        }
        if turn != WICBitmapTransformRotate0 {
            let r = f.CreateBitmapFlipRotator().map_err(words)?;
            r.Initialize(&source, turn).map_err(words)?;
            source = r.cast().map_err(words)?;
        }
        // Colour: an embedded profile (Display P3, Adobe RGB, …) becomes sRGB; failures leave the colours as stored.
        mark("scaled-setup");
        if let Some(profile) = embedded_profile(f, &frame) {
            if let Ok(c) = in_srgb(f, &source, &profile) {
                source = c;
            }
        }
        mark("colour");
        let (ow, oh, bgra) = premultiplied(f, &source)
            .and_then(|s| pixels(&s))
            .map_err(words)?;
        mark("pixels");
        // Development instances: where a decode's time goes (`MEDIAFORM_DEV_PHOTO_TIMING`).
        if std::env::var_os("MEDIAFORM_DEV").is_some()
            && std::env::var_os("MEDIAFORM_DEV_PHOTO_TIMING").is_some()
        {
            mf_core::log::info(&format!("photo decode {q:?} {path}: {marks:?}"));
        }
        Ok(Picture {
            w: ow,
            h: oh,
            bgra,
            src_w,
            src_h,
            decode_ms: 0.0,
        })
    }
}

/// Windows has a decoder for files with this extension (any installed WIC codec, Store extensions included).
fn decoder_installed(f: &IWICImagingFactory, ext: &str) -> bool {
    let want = format!(".{ext}");
    // SAFETY: COM enumeration of WIC's decoders; each info object is used only inside the loop.
    unsafe {
        let Ok(list) =
            f.CreateComponentEnumerator(WICDecoder.0 as u32, WICComponentEnumerateDefault.0 as u32)
        else {
            // Cannot tell: do not blame a missing codec.
            return true;
        };
        loop {
            let mut item = [None];
            let mut got = 0u32;
            if list.Next(&mut item, Some(&mut got)).is_err() || got == 0 {
                return false;
            }
            let Some(Ok(info)) = item[0].take().map(|u| u.cast::<IWICBitmapCodecInfo>()) else {
                continue;
            };
            let mut len = 0u32;
            let _ = info.GetFileExtensions(&mut [], &mut len);
            let mut buf = vec![0u16; len as usize + 1];
            if info.GetFileExtensions(&mut buf, &mut len).is_ok() {
                let exts =
                    String::from_utf16_lossy(&buf[..len.saturating_sub(1) as usize]).to_ascii_lowercase();
                if exts.split(',').any(|e| e.trim() == want) {
                    return true;
                }
            }
        }
    }
}

/// One plain sentence for a photo that cannot be shown (plans/05-photos.md §4): a missing Windows codec is named.
pub fn describe(f: &IWICImagingFactory, path: &str, e: &windows::core::Error) -> String {
    // WINCODEC_ERR_COMPONENTNOTFOUND: no decoder for this file's format.
    const NOT_FOUND: i32 = 0x8898_2F50u32 as i32;
    const UNKNOWN_IMAGE: i32 = 0x8898_2F07u32 as i32;
    let ext = path
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default();
    let code = e.code().0;
    if code == NOT_FOUND || code == UNKNOWN_IMAGE {
        let need = match ext.as_str() {
            "heic" | "heif" | "hif" => Some("HEIF Image Extensions and HEVC Video Extensions"),
            "avif" => Some("AV1 Video Extension"),
            "webp" => Some("Webp Image Extensions"),
            _ if mf_core::filetypes::is_raw(path) => Some("Raw Image Extension"),
            _ => None,
        };
        if let Some(n) = need.filter(|_| !decoder_installed(f, &ext)) {
            return format!(
                "Windows needs Microsoft's {n} to show this photo. They are free in the Microsoft Store."
            );
        }
        return "This file is not a picture Windows can read.".to_string();
    }
    format!("This photo could not be read ({e}).")
}

/// The Store page of the codec a sentence from `describe` names, for its link.
pub fn codec_link(message: &str) -> Option<&'static str> {
    if message.contains("HEIF Image Extensions") {
        Some("https://apps.microsoft.com/detail/9pmmsr1cgpwg")
    } else if message.contains("AV1 Video Extension") {
        Some("https://apps.microsoft.com/detail/9mvzqvxjbq9v")
    } else if message.contains("Webp Image Extensions") {
        Some("https://apps.microsoft.com/detail/9pg2dk419drg")
    } else if message.contains("Raw Image Extension") {
        Some("https://apps.microsoft.com/detail/9nctdw2w1bh8")
    } else {
        None
    }
}

// ───────────────────────── the view's list and cache ─────────────────────────

/// Formats whose Windows codec decodes one picture at a time however many threads ask (HEIF S9.1; AVIF goes through
/// the same Media Foundation route).
fn serial_codec(path: &str) -> bool {
    let ext = path
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default();
    matches!(ext.as_str(), "heic" | "heif" | "hif" | "avif")
}

struct Entry {
    path: String,
    quality: Quality,
    bw: u32,
    bh: u32,
    pic: Arc<Picture>,
    used: u64,
}

/// What the photo view holds: the list, where it is, the decoded pictures, and what the layer shows.
pub struct PhotoView {
    pub list: Vec<String>,
    pub index: usize,
    cache: Vec<Entry>,
    cache_limit: usize,
    tick: u64,
    pub errors: Vec<(String, String)>,
    /// The direction of a held arrow, the direction of travel, and when the strip last stepped.
    pub held: Option<i32>,
    pub dir: i32,
    pub last_step: Option<Instant>,
    /// When a held arrow may step next (the 20-a-second schedule).
    pub next_due: Option<Instant>,
    /// The picture on the layer and which photo and quality it is (`None` quality: the photo's error sentence).
    pub on_layer: Option<Arc<Picture>>,
    pub shown: Option<(usize, Option<Quality>, u32, u32)>,
    /// Counters for the development dump (G9.1): photos shown, steps, the last decode and upload times, and how long
    /// the last photo stepped to took to show.
    pub shown_count: u64,
    pub steps: u64,
    pub last_decode_ms: f32,
    pub last_upload_ms: f32,
    pub stepped_at: Option<Instant>,
    pub show_delay_ms: f32,
    /// When a different photo last appeared, and the longest wait for the next one while an arrow was held (G9.1).
    pub last_shown_at: Option<Instant>,
    pub held_max_gap_ms: f32,
    /// When the first photo appeared, in milliseconds since the process started (G9.2).
    pub first_shown_ms: Option<f32>,
    /// The view's own quarter turns, zoom (screen pixels per photo pixel; `None` fits) and pan (the picture's centre
    /// from the window's, in screen pixels). Never written to the file; a new photo starts fitted and upright.
    pub rotation: u8,
    pub zoom: Option<f32>,
    pub pan: (f32, f32),
    pub slideshow: bool,
}

/// The fastest a held arrow steps (the owner's cap, 20 a second).
pub const STEP_EVERY: Duration = Duration::from_millis(50);

/// The most a photo is zoomed: 800 %.
pub const MAX_ZOOM: f32 = 8.0;

/// Where the layer's picture (`lw`×`lh` pixels) goes on screen: scaled by `s` screen pixels per picture pixel, turned
/// `r` quarters clockwise about its centre, its centre at (`tx`, `ty`). Row vectors, as composition uses them.
pub fn placement(
    lw: f32,
    lh: f32,
    s: f32,
    r: u8,
    tx: f32,
    ty: f32,
) -> windows::Foundation::Numerics::Matrix3x2 {
    let (hw, hh) = (lw / 2.0, lh / 2.0);
    let (m11, m12, m21, m22, m31, m32) = match r % 4 {
        0 => (s, 0.0, 0.0, s, tx - s * hw, ty - s * hh),
        1 => (0.0, s, -s, 0.0, tx + s * hh, ty - s * hw),
        2 => (-s, 0.0, 0.0, -s, tx + s * hw, ty + s * hh),
        _ => (0.0, -s, s, 0.0, tx - s * hh, ty + s * hw),
    };
    windows::Foundation::Numerics::Matrix3x2 {
        m11,
        m12,
        m21,
        m22,
        m31,
        m32,
    }
}

impl PhotoView {
    pub fn new(list: Vec<String>, index: usize, box_bytes: usize) -> PhotoView {
        let index = index.min(list.len().saturating_sub(1));
        PhotoView {
            list,
            index,
            cache: Vec::new(),
            // 128 MB, or four full pictures at the window's size if that is more (§3.3).
            cache_limit: (128usize << 20).max(box_bytes * 4),
            tick: 0,
            errors: Vec::new(),
            held: None,
            dir: 1,
            last_step: None,
            next_due: None,
            on_layer: None,
            shown: None,
            shown_count: 0,
            steps: 0,
            last_decode_ms: 0.0,
            last_upload_ms: 0.0,
            stepped_at: Some(Instant::now()),
            show_delay_ms: 0.0,
            last_shown_at: None,
            held_max_gap_ms: 0.0,
            first_shown_ms: None,
            rotation: 0,
            zoom: None,
            pan: (0.0, 0.0),
            slideshow: false,
        }
    }

    pub fn path(&self) -> &str {
        self.list.get(self.index).map(String::as_str).unwrap_or("")
    }

    /// The photos beside the one opened alone arrived: the list becomes them, and the photo stays shown, at its place
    /// and under the name it was opened by (what it holds is kept by that name). A view that holds more than one photo,
    /// or a list without its photo, is left as it is.
    pub fn grow(&mut self, mut list: Vec<String>) {
        if self.list.len() != 1 {
            return;
        }
        let Some(i) = list.iter().position(|f| f.eq_ignore_ascii_case(&self.list[0])) else {
            return;
        };
        list[i] = std::mem::take(&mut self.list[0]);
        self.list = list;
        self.index = i;
        if let Some(s) = self.shown.as_mut() {
            s.0 = i;
        }
    }

    pub fn error(&self, i: usize) -> Option<&str> {
        let p = self.list.get(i)?;
        self.errors.iter().find(|(e, _)| e == p).map(|(_, m)| m.as_str())
    }

    pub fn cache_bytes(&self) -> usize {
        self.cache.iter().map(|e| e.pic.bgra.len()).sum()
    }

    /// The best picture held for photo `i`: full for this box first, then full for another box, then quick.
    pub fn best(&mut self, i: usize, bw: u32, bh: u32) -> Option<(Quality, Arc<Picture>)> {
        let path = self.list.get(i)?.clone();
        self.tick += 1;
        let tick = self.tick;
        let rank = |e: &Entry| match (e.quality, (e.bw, e.bh) == (bw, bh)) {
            (Quality::Full, true) => 0,
            (Quality::Full, false) => 1,
            (Quality::Quick, _) => 2,
        };
        let e = self
            .cache
            .iter_mut()
            .filter(|e| e.path == path)
            .min_by_key(|e| rank(e))?;
        e.used = tick;
        Some((e.quality, e.pic.clone()))
    }

    fn has(&self, path: &str, q: Quality, bw: u32, bh: u32) -> bool {
        self.cache
            .iter()
            .any(|e| e.path == path && e.quality == q && (q == Quality::Quick || (e.bw, e.bh) == (bw, bh)))
    }

    /// Photo `i` has something to show (a picture, or its error).
    pub fn ready(&self, i: usize) -> bool {
        let Some(p) = self.list.get(i) else {
            return false;
        };
        self.cache.iter().any(|e| &e.path == p) || self.errors.iter().any(|(e, _)| e == p)
    }

    /// The photo `by` steps away, if the list has one there.
    pub fn neighbour(&self, by: i64) -> Option<usize> {
        let i = self.index as i64 + by;
        (i >= 0 && i < self.list.len() as i64).then_some(i as usize)
    }

    /// Takes the pool's results into the cache (least recently used out past the limit; never the current photo).
    pub fn take(&mut self, done: Vec<Done>) {
        for d in done {
            match d.result {
                Ok(pic) => {
                    self.last_decode_ms = pic.decode_ms;
                    self.tick += 1;
                    self.cache
                        .retain(|e| !(e.path == d.path && e.quality == d.quality));
                    self.cache.push(Entry {
                        path: d.path,
                        quality: d.quality,
                        bw: d.bw,
                        bh: d.bh,
                        pic,
                        used: self.tick,
                    });
                }
                Err(m) => {
                    if !self.errors.iter().any(|(p, _)| p == &d.path) {
                        self.errors.push((d.path, m));
                    }
                }
            }
        }
        let current = self.list.get(self.index).cloned().unwrap_or_default();
        while self.cache_bytes() > self.cache_limit && self.cache.len() > 1 {
            let Some(i) = self
                .cache
                .iter()
                .enumerate()
                .filter(|(_, e)| e.path != current)
                .min_by_key(|(_, e)| e.used)
                .map(|(i, _)| i)
            else {
                break;
            };
            self.cache.remove(i);
        }
    }

    /// What the pool should decode now (§3.3), most wanted first: the current photo, then ahead in the direction of
    /// travel and one behind. While an arrow is held, quick pictures for the photos ahead.
    /// `win`: the window's box for every photo; `cur`: the current photo's own (`current_box`: turned or zoomed).
    pub fn jobs(&self, win: (u32, u32), cur: (u32, u32)) -> Vec<Job> {
        let (bw, bh) = win;
        let n = self.list.len();
        if n == 0 {
            return Vec::new();
        }
        let held = self.held.is_some();
        let q = if held { Quality::Quick } else { Quality::Full };
        // HEIC and AVIF decode one picture at a time in Windows (S9.1): a long queue of them only delays the sharp
        // picture when the key is let go.
        // The sharp picture of the current photo goes alone first: the codec takes waiting pictures in no particular
        // order, so neighbours asked for at the same time could each go first (about 240 ms each for HEIC).
        let serial = serial_codec(self.path());
        let current_sharp = self.has(self.path(), Quality::Full, cur.0, cur.1);
        let ahead = match (held, serial) {
            (true, false) => 8,
            (true, true) => 1,
            (false, true) if !current_sharp => 0,
            (false, _) => 4,
        };
        let mut order: Vec<usize> = vec![self.index];
        for k in 1..=ahead {
            match self.neighbour(self.dir as i64 * k) {
                Some(i) => order.push(i),
                None => break,
            }
        }
        if !held && ahead > 0 {
            order.extend(self.neighbour(-(self.dir as i64)));
        }
        order
            .into_iter()
            .filter_map(|i| {
                let path = &self.list[i];
                let (bw, bh) = if i == self.index { cur } else { (bw, bh) };
                let skip = self.errors.iter().any(|(p, _)| p == path)
                    || self.has(path, q, bw, bh)
                    // A held arrow does not need a quick picture of a photo that has any picture.
                    || (q == Quality::Quick && self.cache.iter().any(|e| &e.path == path));
                (!skip).then(|| Job {
                    path: path.clone(),
                    quality: q,
                    bw,
                    bh,
                })
            })
            .collect()
    }

    /// Moves `by` photos (clamped to the ends). `true` when it moved.
    pub fn step(&mut self, by: i64) -> bool {
        let n = self.list.len() as i64;
        let to = (self.index as i64 + by).clamp(0, (n - 1).max(0)) as usize;
        if to == self.index {
            return false;
        }
        self.dir = if to > self.index { 1 } else { -1 };
        self.index = to;
        self.rotation = 0;
        self.zoom = None;
        self.pan = (0.0, 0.0);
        self.steps += 1;
        self.last_step = Some(Instant::now());
        self.stepped_at = Some(Instant::now());
        true
    }

    /// A held arrow may step now: on its 20-a-second schedule, and only onto a photo that has something to show.
    pub fn may_step_held(&self) -> Option<i64> {
        let d = self.held? as i64;
        let due = self.next_due.map(|t| Instant::now() >= t).unwrap_or(true);
        let next = self.neighbour(d)?;
        (due && self.ready(next)).then_some(d)
    }

    /// Steps a held arrow and books its next step one interval after this one was due, not after it happened: key
    /// repeats and timers come at their own moments, and booking from the moment of stepping would lose the
    /// difference every time (33-ms repeats gave 15 a second, M9.1). After a wait the schedule starts from now.
    pub fn step_held(&mut self, d: i64) -> bool {
        let now = Instant::now();
        let base = match (self.next_due, now.checked_sub(STEP_EVERY)) {
            (Some(t), Some(floor)) => t.max(floor),
            _ => now,
        };
        self.next_due = Some(base + STEP_EVERY);
        self.step(d)
    }

    /// The current photo's size as shown: EXIF-turned, then the view's quarter turns (from the picture on the layer).
    pub fn shown_dims(&self) -> Option<(f32, f32)> {
        let p = self.on_layer.as_ref()?;
        let (w, h) = (p.src_w as f32, p.src_h as f32);
        Some(if self.rotation % 2 == 1 { (h, w) } else { (w, h) })
    }

    /// The scale that fits the photo in a `cw`×`ch` window, never above actual size.
    pub fn fit_scale(&self, cw: f32, ch: f32) -> f32 {
        match self.shown_dims() {
            Some((w, h)) if w > 0.0 && h > 0.0 => (cw / w).min(ch / h).min(1.0),
            _ => 1.0,
        }
    }

    /// Screen pixels per photo pixel now.
    pub fn scale(&self, cw: f32, ch: f32) -> f32 {
        self.zoom.unwrap_or_else(|| self.fit_scale(cw, ch))
    }

    /// Zooms by `factor` keeping the photo's point under (`ax`, `ay`) where it is (§1); at or below the fit it fits
    /// again, and it stops at 800 %.
    pub fn zoom_about(&mut self, factor: f32, ax: f32, ay: f32, cw: f32, ch: f32) {
        if self.on_layer.is_none() {
            return;
        }
        let fit = self.fit_scale(cw, ch);
        let old = self.scale(cw, ch);
        let new = (old * factor).clamp(fit, MAX_ZOOM.max(fit));
        if new <= fit * 1.0001 {
            self.zoom = None;
            self.pan = (0.0, 0.0);
            return;
        }
        // The photo's point under the pointer, from its centre in photo pixels, stays under the pointer.
        let (cx, cy) = (cw / 2.0 + self.pan.0, ch / 2.0 + self.pan.1);
        let (vx, vy) = ((ax - cx) / old, (ay - cy) / old);
        self.pan = (ax - cw / 2.0 - vx * new, ay - ch / 2.0 - vy * new);
        self.zoom = Some(new);
        self.clamp_pan(cw, ch);
    }

    /// Fits (`None`) or shows at `z` about the window's centre.
    pub fn zoom_to(&mut self, z: Option<f32>, cw: f32, ch: f32) {
        match z {
            None => {
                self.zoom = None;
                self.pan = (0.0, 0.0);
            }
            Some(z) => {
                let old = self.scale(cw, ch);
                self.zoom_about(z / old, cw / 2.0, ch / 2.0, cw, ch);
            }
        }
    }

    /// Moves a zoomed photo; it never leaves a gap at an edge it could cover.
    pub fn pan_by(&mut self, dx: f32, dy: f32, cw: f32, ch: f32) {
        if self.zoom.is_none() {
            return;
        }
        self.pan = (self.pan.0 + dx, self.pan.1 + dy);
        self.clamp_pan(cw, ch);
    }

    fn clamp_pan(&mut self, cw: f32, ch: f32) {
        let Some((w, h)) = self.shown_dims() else { return };
        let z = self.scale(cw, ch);
        let (mx, my) = (((w * z - cw) / 2.0).max(0.0), ((h * z - ch) / 2.0).max(0.0));
        self.pan = (self.pan.0.clamp(-mx, mx), self.pan.1.clamp(-my, my));
    }

    /// Turns the view a quarter (`by` 1 clockwise, -1 back); it fits again.
    pub fn rotate(&mut self, by: i32) {
        self.rotation = (self.rotation as i32 + by).rem_euclid(4) as u8;
        self.zoom = None;
        self.pan = (0.0, 0.0);
    }

    /// The box the current photo is decoded for: the window (its sides swapped when the view is turned a quarter),
    /// or, zoomed in beyond what the window's picture holds, the photo at the zoom (at most its full size).
    pub fn current_box(&self, cw: u32, ch: u32) -> (u32, u32) {
        let window = if self.rotation % 2 == 1 {
            (ch, cw)
        } else {
            (cw, ch)
        };
        let (Some(z), Some(p)) = (self.zoom, self.on_layer.as_ref()) else {
            return window;
        };
        let zc = z.min(1.0);
        let want = (
            (p.src_w as f32 * zc).ceil() as u32,
            (p.src_h as f32 * zc).ceil() as u32,
        );
        if want.0 <= window.0 && want.1 <= window.1 {
            window
        } else {
            want
        }
    }

    /// How long until a held arrow's next step is due, when the next photo is ready and only time stands between.
    pub fn held_wait(&self) -> Option<Duration> {
        let d = self.held? as i64;
        let next = self.neighbour(d)?;
        let t = self.next_due?;
        (self.ready(next) && t > Instant::now()).then(|| t - Instant::now())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_turned_clockwise() {
        // Three pixels wide, two high: 1 2 3 over 4 5 6.
        let px = |of: &[u8]| of.iter().flat_map(|n| [*n; 4]).collect::<Vec<u8>>();
        let at = |degrees| turned(px(&[1, 2, 3, 4, 5, 6]), 3, 2, degrees);
        assert_eq!(at(90), (2, 3, px(&[4, 1, 5, 2, 6, 3])));
        assert_eq!(at(180), (3, 2, px(&[6, 5, 4, 3, 2, 1])));
        assert_eq!(at(270), (2, 3, px(&[3, 6, 2, 5, 1, 4])));
        assert_eq!(at(0), (3, 2, px(&[1, 2, 3, 4, 5, 6])));
    }

    fn pic(w: u32, h: u32) -> Arc<Picture> {
        Arc::new(Picture {
            w,
            h,
            bgra: vec![0; (w * h * 4) as usize],
            src_w: w,
            src_h: h,
            decode_ms: 1.0,
        })
    }

    fn done(path: &str, q: Quality, w: u32, h: u32) -> Done {
        Done {
            path: path.into(),
            quality: q,
            bw: 100,
            bh: 100,
            result: Ok(pic(w, h)),
        }
    }

    #[test]
    fn fit_keeps_shape_and_never_enlarges() {
        assert_eq!(fit(6000, 4000, 1920, 1080), (1620, 1080));
        assert_eq!(fit(4000, 6000, 1920, 1080), (720, 1080));
        assert_eq!(fit(300, 200, 1920, 1080), (300, 200));
    }

    #[test]
    fn exif_turns() {
        assert_eq!(orientation_transform(1), (WICBitmapTransformRotate0, false));
        assert_eq!(orientation_transform(6), (WICBitmapTransformRotate90, true));
        assert_eq!(orientation_transform(8), (WICBitmapTransformRotate270, true));
        assert!(!orientation_transform(3).1);
    }

    #[test]
    fn jobs_go_ahead_in_the_direction_of_travel_and_skip_what_is_held() {
        let list: Vec<String> = (0..10).map(|i| format!("p{i}.jpg")).collect();
        let mut v = PhotoView::new(list, 5, 0);
        let order: Vec<String> = v
            .jobs((100, 100), (100, 100))
            .into_iter()
            .map(|j| j.path)
            .collect();
        assert_eq!(
            order,
            ["p5.jpg", "p6.jpg", "p7.jpg", "p8.jpg", "p9.jpg", "p4.jpg"]
        );
        v.take(vec![done("p5.jpg", Quality::Full, 100, 66)]);
        assert!(v.ready(5));
        assert!(!v.ready(6));
        assert_eq!(v.jobs((100, 100), (100, 100))[0].path, "p6.jpg");
        // Backwards and held: quick pictures ahead, nothing behind, the current one already has a picture.
        v.step(-1);
        v.step(1);
        v.step(-1);
        v.held = Some(-1);
        let jobs = v.jobs((100, 100), (100, 100));
        assert!(jobs.iter().all(|j| j.quality == Quality::Quick));
        assert_eq!(jobs[0].path, "p4.jpg");
        assert_eq!(jobs.last().map(|j| j.path.as_str()), Some("p0.jpg"));
    }

    #[test]
    fn the_cache_lets_the_oldest_go_but_never_the_current_photo() {
        let list: Vec<String> = (0..4).map(|i| format!("p{i}.jpg")).collect();
        let mut v = PhotoView::new(list, 0, 0);
        v.cache_limit = 3 * 100 * 100 * 4;
        for i in 0..4 {
            v.take(vec![done(&format!("p{i}.jpg"), Quality::Full, 100, 100)]);
        }
        assert_eq!(v.cache.len(), 3);
        assert!(v.ready(0));
        assert!(!v.ready(1));
    }

    #[test]
    fn the_photo_opened_alone_stays_when_its_folder_arrives() {
        let mut v = PhotoView::new(vec!["d\\P2.jpg".into()], 0, 0);
        v.take(vec![done("d\\P2.jpg", Quality::Full, 100, 100)]);
        v.shown = Some((0, Some(Quality::Full), 100, 100));
        let folder: Vec<String> = ["d\\p1.jpg", "d\\p2.jpg", "d\\p3.jpg"].map(String::from).into();
        v.grow(folder);
        assert_eq!((v.list.len(), v.index, v.shown.map(|s| s.0)), (3, 1, Some(1)));
        // Still under the name it was opened by, so the picture decoded before the list arrived is still its own.
        assert_eq!(v.path(), "d\\P2.jpg");
        assert!(v.ready(1) && !v.ready(0));
        // A view of several photos is a chosen set: it does not grow.
        v.grow(vec!["d\\p9.jpg".into()]);
        assert_eq!(v.list.len(), 3);
    }

    #[test]
    fn a_held_arrow_steps_only_onto_ready_photos_and_not_faster_than_the_cap() {
        let list: Vec<String> = (0..3).map(|i| format!("p{i}.jpg")).collect();
        let mut v = PhotoView::new(list, 0, 0);
        v.held = Some(1);
        assert_eq!(v.may_step_held(), None);
        v.take(vec![done("p1.jpg", Quality::Quick, 10, 10)]);
        assert_eq!(v.may_step_held(), Some(1));
        assert!(v.step_held(1));
        v.take(vec![done("p2.jpg", Quality::Quick, 10, 10)]);
        assert_eq!(v.may_step_held(), None);
        assert!(v.held_wait().is_some_and(|w| w <= STEP_EVERY));
        std::thread::sleep(STEP_EVERY);
        assert_eq!(v.may_step_held(), Some(1));
        assert!(v.step_held(1));
        assert_eq!(v.may_step_held(), None);
        assert_eq!(v.held_wait(), None);
    }

    fn apply(m: &windows::Foundation::Numerics::Matrix3x2, x: f32, y: f32) -> (f32, f32) {
        (x * m.m11 + y * m.m21 + m.m31, x * m.m12 + y * m.m22 + m.m32)
    }

    #[test]
    fn placement_turns_about_the_centre() {
        // A 200x100 picture at half size, centred at (500, 300).
        let m = placement(200.0, 100.0, 0.5, 0, 500.0, 300.0);
        assert_eq!(apply(&m, 0.0, 0.0), (450.0, 275.0));
        assert_eq!(apply(&m, 100.0, 50.0), (500.0, 300.0));
        // A quarter clockwise: the top-left corner goes to the top-right.
        let m = placement(200.0, 100.0, 1.0, 1, 500.0, 300.0);
        assert_eq!(apply(&m, 100.0, 50.0), (500.0, 300.0));
        assert_eq!(apply(&m, 0.0, 0.0), (550.0, 200.0));
        assert_eq!(apply(&m, 200.0, 0.0), (550.0, 400.0));
        let m = placement(200.0, 100.0, 1.0, 2, 500.0, 300.0);
        assert_eq!(apply(&m, 0.0, 0.0), (600.0, 350.0));
        let m = placement(200.0, 100.0, 1.0, 3, 500.0, 300.0);
        assert_eq!(apply(&m, 0.0, 0.0), (450.0, 400.0));
    }

    #[test]
    fn zoom_keeps_the_point_under_the_pointer_and_pan_stays_inside() {
        let mut v = PhotoView::new(vec!["p.jpg".into()], 0, 0);
        v.on_layer = Some(Arc::new(Picture {
            w: 1,
            h: 1,
            bgra: vec![0; 4],
            src_w: 4000,
            src_h: 2000,
            decode_ms: 0.0,
        }));
        let (cw, ch) = (1000.0, 1000.0);
        assert_eq!(v.fit_scale(cw, ch), 0.25);
        // The photo pixel under (750, 500) before and after.
        let under = |v: &PhotoView, x: f32, y: f32| {
            let s = v.scale(cw, ch);
            ((x - cw / 2.0 - v.pan.0) / s, (y - ch / 2.0 - v.pan.1) / s)
        };
        let before = under(&v, 750.0, 500.0);
        v.zoom_about(2.0, 750.0, 500.0, cw, ch);
        assert_eq!(v.zoom, Some(0.5));
        let after = under(&v, 750.0, 500.0);
        assert!((before.0 - after.0).abs() < 0.01 && (before.1 - after.1).abs() < 0.01);
        // 2000 x 1000 on screen in a 1000 x 1000 window: across it pans 500 either way, down not at all.
        v.pan_by(-5000.0, 300.0, cw, ch);
        assert_eq!(v.pan, (-500.0, 0.0));
        v.zoom_about(100.0, 500.0, 500.0, cw, ch);
        assert_eq!(v.zoom, Some(MAX_ZOOM));
        v.zoom_about(0.001, 500.0, 500.0, cw, ch);
        assert_eq!((v.zoom, v.pan), (None, (0.0, 0.0)));
        // Turned a quarter, the tall photo fits by its height.
        v.rotate(1);
        assert_eq!(v.fit_scale(cw, ch), 0.25);
        assert_eq!(v.current_box(1920, 1080), (1080, 1920));
        v.zoom_to(Some(1.0), cw, ch);
        assert_eq!(v.current_box(1920, 1080), (4000, 2000));
        v.rotate(-1);
        assert_eq!((v.rotation, v.zoom), (0, None));
    }

    #[test]
    fn steps_stop_at_the_ends() {
        let list: Vec<String> = (0..3).map(|i| format!("p{i}.jpg")).collect();
        let mut v = PhotoView::new(list, 0, 0);
        assert!(!v.step(-1));
        assert!(v.step(1));
        assert!(v.step(5));
        assert_eq!(v.index, 2);
        assert!(!v.step(1));
    }
}
