//! `mf_thumbs.dll` (DEC-072): thumbnails in Explorer for the pictures Windows has no decoder for (JPEG XL, Photoshop,
//! Targa, OpenEXR and the others of `filetypes::own_thumbnails`). Windows loads it into a host process of its own, never into
//! Explorer, and hands it the file as a stream. The picture is made by `MediaForm.exe --thumbnail` beside this library,
//! with the decoders the photo view uses: a damaged file ends that short-lived process and nothing else, and neither
//! the engine nor the JPEG XL decoder stays loaded here, where it would be in an update's way.

use std::ffi::c_void;
use std::io::{Read, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use windows::Win32::Foundation::{
    CLASS_E_CLASSNOTAVAILABLE, CLASS_E_NOAGGREGATION, E_FAIL, E_POINTER, E_UNEXPECTED, HMODULE, S_FALSE,
};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateDIBSection, DIB_RGB_COLORS, HBITMAP,
};
use windows::Win32::System::Com::{
    CoTaskMemFree, IClassFactory, IClassFactory_Impl, IStream, STATFLAG_DEFAULT, STATSTG,
};
use windows::Win32::System::LibraryLoader::{
    GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, GetModuleFileNameW,
    GetModuleHandleExW,
};
use windows::Win32::UI::Shell::PropertiesSystem::{IInitializeWithStream, IInitializeWithStream_Impl};
use windows::Win32::UI::Shell::{IThumbnailProvider, IThumbnailProvider_Impl, WTS_ALPHATYPE, WTSAT_ARGB};
use windows::core::{BOOL, GUID, HRESULT, IUnknown, Interface, PCWSTR, Ref, Result, implement};

/// As `platform::THUMBNAILS_CLSID` in MediaForm.exe, which registers it. It never changes.
const CLSID: GUID = GUID::from_u128(0x6b0e6c52_7d0b_4c0e_9a57_3f1d8e24b9c6);

/// How long a picture may take; Explorer shows the file's icon after that.
const WAIT: Duration = Duration::from_secs(20);

/// The largest file that is looked at.
/// ponytail: the stream is copied to a temporary file, because Windows gives no path to an isolated handler and the
/// engine reads files; a stream callback of the engine's would save the copy if large files ever matter.
const MAX_FILE: u64 = 1 << 30;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[implement(IThumbnailProvider, IInitializeWithStream)]
struct Provider {
    /// The file, copied when it is given: a stream may not be kept for another thread.
    file: Mutex<Option<Copy>>,
}

impl IInitializeWithStream_Impl for Provider_Impl {
    fn Initialize(&self, stream: Ref<IStream>, _mode: u32) -> Result<()> {
        let copy = Copy::of(stream.ok()?).ok_or(E_FAIL)?;
        *self.file.lock().unwrap_or_else(|e| e.into_inner()) = Some(copy);
        Ok(())
    }
}

impl IThumbnailProvider_Impl for Provider_Impl {
    fn GetThumbnail(&self, cx: u32, bitmap: *mut HBITMAP, alpha: *mut WTS_ALPHATYPE) -> Result<()> {
        if bitmap.is_null() || alpha.is_null() {
            return Err(E_POINTER.into());
        }
        let copy = self
            .file
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
            .ok_or(E_UNEXPECTED)?;
        let out = make(&copy.0, cx).ok_or(E_FAIL)?;
        let (w, h, pixels) = picture(&out, cx).ok_or(E_FAIL)?;
        // SAFETY: both pointers were checked; the caller owns the bitmap.
        unsafe {
            bitmap.write(section(w, h, pixels)?);
            alpha.write(WTSAT_ARGB);
        }
        Ok(())
    }
}

/// The stream's content as a temporary file, deleted with this value.
struct Copy(PathBuf);

impl Copy {
    fn of(stream: &IStream) -> Option<Copy> {
        static NUMBER: AtomicU32 = AtomicU32::new(0);
        let path = std::env::temp_dir().join(format!(
            "MediaForm-thumbnail-{}-{}.{}",
            std::process::id(),
            NUMBER.fetch_add(1, Ordering::Relaxed),
            extension(&name(stream))
        ));
        let mut file = std::fs::File::create_new(&path).ok()?;
        let copy = Copy(path);
        let mut buf = vec![0u8; 1 << 20];
        let mut all = 0u64;
        loop {
            let mut got = 0u32;
            // SAFETY: the buffer's own size is given.
            unsafe { stream.Read(buf.as_mut_ptr().cast(), buf.len() as u32, Some(&mut got)) }
                .ok()
                .ok()?;
            if got == 0 {
                return (all > 0).then_some(copy);
            }
            all += u64::from(got);
            if all > MAX_FILE {
                return None;
            }
            file.write_all(buf.get(..got as usize)?).ok()?;
        }
    }
}

impl Drop for Copy {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn name(stream: &IStream) -> String {
    let mut stat = STATSTG::default();
    // SAFETY: the name is Windows' to allocate and ours to free, once.
    unsafe {
        if stream.Stat(&mut stat, STATFLAG_DEFAULT).is_err() || stat.pwcsName.is_null() {
            return String::new();
        }
        let name = stat.pwcsName.to_string().unwrap_or_default();
        CoTaskMemFree(Some(stat.pwcsName.0 as *const c_void));
        name
    }
}

/// The file type in `name`, which some decoders go by. Without one the content decides, as it does for a `.jxl` that is
/// something else.
fn extension(name: &str) -> String {
    name.rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .filter(|e| (1..=16).contains(&e.len()) && e.bytes().all(|b| b.is_ascii_alphanumeric()))
        .unwrap_or_else(|| "jxl".into())
}

/// MediaForm.exe beside this library.
fn program() -> Option<PathBuf> {
    static HERE: u8 = 0;
    let mut module = HMODULE::default();
    let mut buf = vec![0u16; 32768];
    // SAFETY: an address inside this library names it; the buffer's size is given by the slice.
    let n = unsafe {
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            PCWSTR(std::ptr::from_ref(&HERE).cast()),
            &mut module,
        )
        .ok()?;
        GetModuleFileNameW(Some(module), &mut buf) as usize
    };
    let me = PathBuf::from(String::from_utf16(buf.get(..n)?).ok()?);
    Some(me.parent()?.join("MediaForm.exe"))
}

/// What `MediaForm.exe --thumbnail` writes for `file`.
fn make(file: &Path, cx: u32) -> Option<Vec<u8>> {
    let mut child = Command::new(program()?)
        .arg("--thumbnail")
        .arg(file)
        .arg(cx.to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .ok()?;
    let mut pipe = child.stdout.take()?;
    let (tx, rx) = std::sync::mpsc::channel();
    let reader = std::thread::spawn(move || {
        let mut out = Vec::new();
        let read = pipe.read_to_end(&mut out);
        let _ = tx.send(read.is_ok().then_some(out));
    });
    let out = rx.recv_timeout(WAIT).ok().flatten();
    if out.is_none() {
        let _ = child.kill();
    }
    let done = child.wait().is_ok_and(|s| s.success());
    let _ = reader.join();
    out.filter(|_| done)
}

/// Width, height and premultiplied BGRA from what `main.rs::thumbnail` writes: "MFT1", two little-endian 32-bit numbers and the
/// rows. Nothing that does not add up, or that is larger than the `cx` asked for, is a picture.
fn picture(out: &[u8], cx: u32) -> Option<(u32, u32, &[u8])> {
    let rest = out.strip_prefix(b"MFT1")?;
    let (w, rest) = rest.split_first_chunk::<4>()?;
    let (h, pixels) = rest.split_first_chunk::<4>()?;
    let (w, h) = (u32::from_le_bytes(*w), u32::from_le_bytes(*h));
    let fits = (1..=cx).contains(&w) && (1..=cx).contains(&h);
    (fits && pixels.len() as u64 == u64::from(w) * u64::from(h) * 4).then_some((w, h, pixels))
}

fn section(w: u32, h: u32, pixels: &[u8]) -> Result<HBITMAP> {
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w as i32,
            biHeight: -(h as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits: *mut c_void = std::ptr::null_mut();
    // SAFETY: a new bitmap of w x h x 4 bytes, the length `picture` checked `pixels` to have.
    unsafe {
        let bitmap = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
        std::ptr::copy_nonoverlapping(pixels.as_ptr(), bits.cast(), pixels.len());
        Ok(bitmap)
    }
}

#[implement(IClassFactory)]
struct Factory;

impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(&self, outer: Ref<IUnknown>, iid: *const GUID, object: *mut *mut c_void) -> Result<()> {
        if iid.is_null() || object.is_null() {
            return Err(E_POINTER.into());
        }
        if !outer.is_null() {
            return Err(CLASS_E_NOAGGREGATION.into());
        }
        let provider: IUnknown = Provider {
            file: Mutex::new(None),
        }
        .into();
        // SAFETY: both pointers were checked.
        unsafe { provider.query(iid, object).ok() }
    }

    fn LockServer(&self, _lock: BOOL) -> Result<()> {
        Ok(())
    }
}

/// # Safety
/// Called by COM: `clsid` and `iid` are readable and `object` is writable.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllGetClassObject(
    clsid: *const GUID,
    iid: *const GUID,
    object: *mut *mut c_void,
) -> HRESULT {
    if clsid.is_null() || iid.is_null() || object.is_null() {
        return E_POINTER;
    }
    // SAFETY: the caller's promise.
    unsafe {
        object.write(std::ptr::null_mut());
        if *clsid != CLSID {
            return CLASS_E_CLASSNOTAVAILABLE;
        }
        let factory: IUnknown = Factory.into();
        factory.query(iid, object)
    }
}

/// Never: the host process ends by itself soon after the last thumbnail, and the library goes with it.
#[unsafe(no_mangle)]
pub extern "system" fn DllCanUnloadNow() -> HRESULT {
    S_FALSE
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_type_of_a_name() {
        assert_eq!(extension("Holiday.2026.PSD"), "psd");
        assert_eq!(extension(r"D:\a.b\c.Tga"), "tga");
        for odd in [
            "",
            "none",
            r"D:\a.b\c",
            "a.",
            "a.j/xl",
            "a.\u{e9}xr",
            "a.12345678901234567",
        ] {
            assert_eq!(extension(odd), "jxl", "{odd}");
        }
    }

    #[test]
    fn only_whole_pictures_that_fit() {
        let of = |w: u32, h: u32, n: usize| {
            [&b"MFT1"[..], &w.to_le_bytes(), &h.to_le_bytes(), &vec![7; n]].concat()
        };
        assert!(picture(&of(2, 3, 24), 3).is_some_and(|(w, h, p)| (w, h, p.len()) == (2, 3, 24)));
        for (w, h, n) in [
            (2, 3, 23),
            (2, 3, 25),
            (4, 1, 16),
            (0, 3, 0),
            (3, 0, 0),
            (u32::MAX, u32::MAX, 4),
        ] {
            assert!(picture(&of(w, h, n), 3).is_none(), "{w} x {h}, {n} bytes");
        }
        assert!(picture(b"", 3).is_none() && picture(b"MFT1\x01\0\0\0", 3).is_none());
        assert!(picture(&[b"XXXX", &of(1, 1, 4)[4..]].concat(), 3).is_none());
    }
}
