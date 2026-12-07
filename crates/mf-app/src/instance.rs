//! Single instance (plans/03-platform-release.md §1). A named mutex decides who is first; the first instance
//! makes a message-only window before anything else, and a later launch hands its paths to it with one
//! `WM_COPYDATA` and exits. The hand-over path loads nothing but user32.

use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, CreateWindowExW, DefWindowProcW, FindWindowExW, GetWindowThreadProcessId,
    HWND_MESSAGE, PostMessageW, RegisterClassExW, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WINDOW_EX_STYLE,
    WINDOW_STYLE, WM_COPYDATA, WNDCLASSEXW,
};
use windows::core::{PCWSTR, w};

use crate::msg;

/// `dwData` of a hand-over: "MF" and a version.
pub const IPC_MAGIC: usize = 0x4D46_1001;
const FLAG_APPEND: u32 = 1;
const MAX_BYTES: u32 = 1024 * 1024;

/// Paths handed over by a later launch.
pub struct Forwarded {
    pub paths: Vec<String>,
    pub append: bool,
    pub at: Instant,
}

thread_local! {
    static INBOX: RefCell<Vec<Forwarded>> = const { RefCell::new(Vec::new()) };
    static MAIN: Cell<isize> = const { Cell::new(0) };
}

fn slot_name(dev: Option<&str>) -> Vec<u16> {
    mf_win::to_wide(match dev {
        Some(n) => format!("MediaForm.{n}"),
        None => "MediaForm".to_string(),
    })
}

/// Tries to hand `files` to a running instance. `true`: done, the caller exits with code 0.
pub fn hand_over(dev: Option<&str>, files: &[String], append: bool) -> bool {
    let name = mf_win::to_wide(match dev {
        Some(n) => format!("Local\\MediaForm.Instance.{n}"),
        None => "Local\\MediaForm.Instance".to_string(),
    });
    // SAFETY: a named mutex. Its handle is never closed (`HANDLE` has no destructor), so the name stays
    // taken for the life of the process.
    let existed = unsafe {
        match CreateMutexW(None, false, PCWSTR(name.as_ptr())) {
            Ok(_) => GetLastError() == ERROR_ALREADY_EXISTS,
            Err(_) => false,
        }
    };
    if !existed {
        return false;
    }
    let slot = slot_name(dev);
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        // SAFETY: looking up a message-only window by class and name.
        let target = unsafe {
            FindWindowExW(
                Some(HWND_MESSAGE),
                None,
                w!("MediaForm.Ipc"),
                PCWSTR(slot.as_ptr()),
            )
        };
        if let Ok(h) = target {
            if send(h, files, append) {
                return true;
            }
        }
        if Instant::now() >= deadline {
            // The other instance never became ready: run on our own.
            return false;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn send(target: HWND, files: &[String], append: bool) -> bool {
    let flags = if append { FLAG_APPEND } else { 0 };
    let mut data: Vec<u16> = vec![(flags & 0xffff) as u16, (flags >> 16) as u16];
    for f in files {
        data.extend(f.encode_utf16());
        data.push(0);
    }
    data.push(0);
    let cds = COPYDATASTRUCT {
        dwData: IPC_MAGIC,
        cbData: (data.len() * 2) as u32,
        lpData: data.as_ptr() as *mut _,
    };
    let mut pid = 0u32;
    let mut result = 0usize;
    // SAFETY: the block lives for the synchronous call; the receiver may take the foreground.
    unsafe {
        GetWindowThreadProcessId(target, Some(&mut pid));
        let _ = AllowSetForegroundWindow(pid);
        let ok = SendMessageTimeoutW(
            target,
            WM_COPYDATA,
            WPARAM(0),
            LPARAM(&cds as *const _ as isize),
            SMTO_ABORTIFHUNG,
            5000,
            Some(&mut result),
        );
        ok.0 != 0 && result == 1
    }
}

/// Reads and checks a hand-over (plans/03-platform-release.md §1): magic, size, UTF-16, absolute paths.
fn parse(cds: &COPYDATASTRUCT) -> Option<Forwarded> {
    if cds.dwData != IPC_MAGIC
        || cds.cbData < 6
        || cds.cbData > MAX_BYTES
        || !cds.cbData.is_multiple_of(2)
        || cds.lpData.is_null()
    {
        return None;
    }
    // SAFETY: the system keeps the block valid for the duration of WM_COPYDATA; the size was checked.
    let words = unsafe { std::slice::from_raw_parts(cds.lpData as *const u16, cds.cbData as usize / 2) };
    let flags = words[0] as u32 | (words[1] as u32) << 16;
    let mut paths = Vec::new();
    for part in words[2..].split(|c| *c == 0) {
        if part.is_empty() {
            break;
        }
        let p = String::from_utf16(part).ok()?;
        if !std::path::Path::new(&p).is_absolute() {
            return None;
        }
        paths.push(p);
    }
    Some(Forwarded {
        paths,
        append: flags & FLAG_APPEND != 0,
        at: Instant::now(),
    })
}

extern "system" fn ipc_proc(hwnd: HWND, msg_id: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg_id == WM_COPYDATA {
        // SAFETY: lParam of WM_COPYDATA points at the block for this message.
        let cds = unsafe { &*(lp.0 as *const COPYDATASTRUCT) };
        return match parse(cds) {
            Some(f) => {
                INBOX.with(|i| i.borrow_mut().push(f));
                let main = MAIN.with(|m| m.get());
                if main != 0 {
                    // SAFETY: posting to our own main window.
                    let _ = unsafe {
                        PostMessageW(Some(HWND(main as *mut _)), msg::FORWARDED, WPARAM(0), LPARAM(0))
                    };
                }
                LRESULT(1)
            }
            None => {
                mf_core::log::warn("a hand-over from another launch was malformed and ignored");
                LRESULT(0)
            }
        };
    }
    // SAFETY: default handling for our own window.
    unsafe { DefWindowProcW(hwnd, msg_id, wp, lp) }
}

/// Makes the message-only window that later launches look for. Call before the main window.
pub fn create_ipc_window(dev: Option<&str>) {
    let slot = slot_name(dev);
    // SAFETY: registering a class and creating a message-only window on the UI thread.
    unsafe {
        let instance = windows::Win32::System::LibraryLoader::GetModuleHandleW(None).unwrap_or_default();
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(ipc_proc),
            hInstance: instance.into(),
            lpszClassName: w!("MediaForm.Ipc"),
            ..Default::default()
        };
        RegisterClassExW(&class);
        let _ = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("MediaForm.Ipc"),
            PCWSTR(slot.as_ptr()),
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            Some(instance.into()),
            None,
        );
    }
}

/// The main window that is told about hand-overs.
pub fn set_main(hwnd: HWND) {
    MAIN.with(|m| m.set(hwnd.0 as isize));
}

/// Takes every hand-over received so far.
pub fn take() -> Vec<Forwarded> {
    INBOX.with(|i| std::mem::take(&mut *i.borrow_mut()))
}
