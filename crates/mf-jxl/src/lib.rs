//! `mf_jxl.dll` (DEC-070): JPEG XL pictures decoded with the `jxl` crate, the decoder of Chrome and Firefox. Windows has
//! none without a Store extension. It is a file of its own so that MediaForm.exe stays small and starts as before, and
//! so that a damaged picture that trips the decoder (a panic) is an error here and not the end of the player: the
//! shipped DLL is built to unwind (`[profile.jxl]`), which the program is not.

use std::panic::{AssertUnwindSafe, catch_unwind};

use jxl::api::{
    AlphaMode, Event, JxlColorEncoding, JxlColorProfile, JxlColorType, JxlDecoder, JxlDecoderOptions,
    JxlOutputBuffer, JxlParallelRunner, JxlParallelRunnerFun, JxlPixelFormat, ProfileLevel,
};

/// The most pixels a picture may have: 1 GB decoded.
const MAX_PIXELS: usize = 1 << 28;

/// The version of the functions below; MediaForm.exe refuses a DLL that says another one.
pub const ABI: u32 = 1;

/// A decoded picture, turned the way it is shown: `w * 4` bytes a row, BGRA, alpha not multiplied in.
pub struct Decoded {
    pub w: usize,
    pub h: usize,
    pub bgra: Vec<u8>,
    /// The ICC profile of these colours; empty when they are sRGB.
    pub icc: Vec<u8>,
}

/// Runs the decoder's pieces on up to `n` threads.
struct Threads(usize);

impl JxlParallelRunner for Threads {
    /// `num` is at most `num_threads()`: the decoder only calls `run_ordered`, which asks for one call per thread.
    fn run(&mut self, num: usize, fun: &JxlParallelRunnerFun<'_>) -> jxl::error::Result<()> {
        std::thread::scope(|s| {
            let others: Vec<_> = (1..num).map(|i| s.spawn(move || fun(i))).collect();
            let mut result = if num > 0 { fun(0) } else { Ok(()) };
            for t in others {
                match t.join() {
                    Ok(r) => result = result.and(r),
                    Err(panic) => std::panic::resume_unwind(panic),
                }
            }
            result
        })
    }

    fn num_threads(&self) -> usize {
        self.0
    }
}

/// The first frame of `data`.
pub fn decode(data: &[u8], threads: usize, max_pixels: usize) -> Result<Decoded, String> {
    let words = |e: jxl::error::Error| e.to_string();
    let mut options = JxlDecoderOptions::default();
    options.alpha_mode = AlphaMode::Unpremultiplied;
    options.max_profile_level = ProfileLevel::Main10;
    options.sample_limit = Some(max_pixels * 4);
    let mut decoder = JxlDecoder::new(options);
    let mut runner = Threads(threads.clamp(1, 64));
    let mut input = data;
    let (mut w, mut h) = (0usize, 0usize);
    let mut bgra: Vec<u8> = Vec::new();
    loop {
        let event = if bgra.is_empty() {
            decoder.process(&mut input, None, Some(&mut runner))
        } else {
            let mut out = [JxlOutputBuffer::new(&mut bgra, h, w * 4)];
            decoder.process(&mut input, Some(&mut out), Some(&mut runner))
        };
        match event.map_err(words)? {
            Event::BasicInfo => {
                let info = decoder.basic_info().ok_or("no picture information")?;
                (w, h) = info.size;
                let extra = info.extra_channels.len();
                if w == 0 || h == 0 || w.checked_mul(h).is_none_or(|n| n > max_pixels) {
                    return Err(format!("{w} x {h} pixels are too many"));
                }
                if decoder.embedded_color_profile().is_some_and(|p| p.is_cmyk()) {
                    return Err("CMYK colours are not supported".into());
                }
                let mut format = JxlPixelFormat::rgba8(extra);
                format.color_type = JxlColorType::Bgra;
                decoder.set_pixel_format(format).map_err(words)?;
                bgra.try_reserve_exact(w * h * 4).map_err(|e| e.to_string())?;
                bgra.resize(w * h * 4, 0);
            }
            Event::FrameComplete { .. } | Event::Complete => break,
            Event::NeedMoreInput { .. } if input.is_empty() => return Err("the file ends too early".into()),
            Event::NeedMoreInput { .. } | Event::FrameHeader => {}
        }
    }
    if bgra.is_empty() {
        return Err("the file holds no picture".into());
    }
    Ok(Decoded {
        w,
        h,
        bgra,
        icc: decoder.output_color_profile().map(profile).unwrap_or_default(),
    })
}

/// The ICC profile to correct the colours with: none for sRGB, nor for grey pictures, whose profiles describe one
/// channel where the pixels have three.
fn profile(p: &JxlColorProfile) -> Vec<u8> {
    if p.channels() != 3 || p.same_color_encoding(&JxlColorProfile::Simple(JxlColorEncoding::srgb(false))) {
        return Vec::new();
    }
    p.try_as_icc().map(|c| c.into_owned()).unwrap_or_default()
}

/// What `mf_jxl_decode` gives; `mf_jxl_free` takes it back. On failure `text` says why (UTF-8), else it is the ICC
/// profile or empty.
#[repr(C)]
pub struct Out {
    pub w: u32,
    pub h: u32,
    pub pixels: *mut u8,
    pub pixels_len: usize,
    pub text: *mut u8,
    pub text_len: usize,
}

fn give(v: Vec<u8>) -> (*mut u8, usize) {
    let b = v.into_boxed_slice();
    let n = b.len();
    (Box::into_raw(b).cast(), n)
}

#[unsafe(no_mangle)]
pub extern "C" fn mf_jxl_abi() -> u32 {
    ABI
}

/// Decodes the JPEG XL file in memory at `data` on up to `threads` threads. Returns 1 with the picture, or 0.
///
/// # Safety
/// `data` is readable for `len` bytes and `out` is writable; what `out` holds is given back with `mf_jxl_free`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mf_jxl_decode(data: *const u8, len: usize, threads: u32, out: *mut Out) -> i32 {
    // SAFETY: the caller's promise.
    let data = unsafe { std::slice::from_raw_parts(data, len) };
    let result = catch_unwind(AssertUnwindSafe(|| decode(data, threads as usize, MAX_PIXELS)))
        .unwrap_or_else(|_| Err("the decoder failed on this file".into()));
    let (ok, w, h, pixels, text) = match result {
        Ok(d) => (1, d.w as u32, d.h as u32, d.bgra, d.icc),
        Err(e) => (0, 0, 0, Vec::new(), e.into_bytes()),
    };
    let (pixels, pixels_len) = give(pixels);
    let (text, text_len) = give(text);
    // SAFETY: the caller's promise.
    unsafe {
        out.write(Out {
            w,
            h,
            pixels,
            pixels_len,
            text,
            text_len,
        })
    };
    ok
}

/// Frees what `mf_jxl_decode` gave.
///
/// # Safety
/// `out` was filled by `mf_jxl_decode` and is freed once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mf_jxl_free(out: *mut Out) {
    // SAFETY: the pointers and lengths come from `give`.
    unsafe {
        let o = out.read();
        drop(Box::from_raw(std::ptr::slice_from_raw_parts_mut(
            o.pixels,
            o.pixels_len,
        )));
        drop(Box::from_raw(std::ptr::slice_from_raw_parts_mut(
            o.text, o.text_len,
        )));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SRGB: &[u8] = include_bytes!("../testdata/srgb.jxl");
    const P3: &[u8] = include_bytes!("../testdata/display-p3.jxl");
    const ALPHA: &[u8] = include_bytes!("../testdata/alpha.jxl");

    /// Small enough that a damaged size costs no memory to speak of.
    const SMALL: usize = 1 << 16;

    fn at(d: &Decoded, x: usize, y: usize) -> [u8; 4] {
        d.bgra[(y * d.w + x) * 4..][..4].try_into().unwrap()
    }

    #[test]
    fn pictures() {
        // 96 x 64, grey with a red block in the top-left corner (tools\corpus\make-photos.ps1 has larger ones).
        for threads in [1, 4] {
            let d = decode(SRGB, threads, SMALL).unwrap();
            assert_eq!((d.w, d.h, d.icc.len()), (96, 64, 0));
            assert!(at(&d, 5, 5)[2] >= 250 && at(&d, 5, 5)[0] <= 5);
            assert_eq!(at(&d, 60, 40), [128, 128, 128, 255]);
        }
        // The same values in Display P3 come with the profile that says so.
        let p3 = decode(P3, 1, SMALL).unwrap();
        assert_eq!(&p3.icc[36..40], b"acsp");
        // The right half cannot be seen.
        let alpha = decode(ALPHA, 1, SMALL).unwrap();
        assert_eq!((at(&alpha, 10, 10)[3], at(&alpha, 90, 10)[3]), (255, 0));
    }

    #[test]
    fn damaged_files_are_errors() {
        assert!(decode(b"", 1, SMALL).is_err());
        assert!(decode(b"This is not a picture.", 1, SMALL).is_err());
        // Every length and every changed byte: a picture or an error, whatever it is.
        for n in 0..SRGB.len() {
            let _ = decode(&SRGB[..n], 1, SMALL);
        }
        for i in 0..P3.len() {
            for flip in [0x01, 0x80, 0xFF] {
                let mut d = P3.to_vec();
                d[i] ^= flip;
                let _ = decode(&d, 1, SMALL);
            }
        }
    }

    #[test]
    fn the_c_functions_give_and_take_back() {
        for (data, want) in [(SRGB, 1), (&b"nothing"[..], 0)] {
            let mut out = std::mem::MaybeUninit::<Out>::uninit();
            // SAFETY: live arguments; `out` is written by the call and freed once.
            unsafe {
                assert_eq!(
                    mf_jxl_decode(data.as_ptr(), data.len(), 2, out.as_mut_ptr()),
                    want
                );
                let o = out.assume_init_ref();
                assert_eq!(o.pixels_len, (o.w * o.h * 4) as usize);
                assert_eq!(o.text_len == 0, want == 1);
                mf_jxl_free(out.as_mut_ptr());
            }
        }
    }
}
