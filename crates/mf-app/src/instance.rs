//! Single instance (plans/03-platform-release.md §1). A named mutex decides who is first; the first instance
//! makes a message-only window before anything else, and a later launch hands its paths to it with one
//! `WM_COPYDATA` and exits. The hand-over path loads nothing but user32.

use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicIsize, Ordering};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND, LPARAM, LRESULT, SetLastError,
    WIN32_ERROR, WPARAM,
};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, CreateWindowExW, DefWindowProcW, DestroyWindow, FindWindowExW,
    GetWindowThreadProcessId, HWND_MESSAGE, MSG, PM_NOREMOVE, PM_QS_SENDMESSAGE, PeekMessageW, PostMessageW,
    RegisterClassExW, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WINDOW_EX_STYLE, WINDOW_STYLE, WM_COPYDATA,
    WNDCLASSEXW,
};
use windows::core::{PCWSTR, w};

use crate::msg;

/// `dwData` of a hand-over: "MF" and a version. Version 2 added the launching process's creation time, version 3
/// the size of the Explorer selection it came from when the launch knows it (development instances only: tests
/// stand in for Explorer with `MEDIAFORM_DEV_SELECTION`; 0 otherwise, and the receiver asks Explorer, DEC-054).
pub const IPC_MAGIC: usize = 0x4D46_1003;
/// Versions 2 (no selection) and 1 (no creation time), still accepted from an older copy.
const IPC_MAGIC_V2: usize = 0x4D46_1002;
const IPC_MAGIC_V1: usize = 0x4D46_1001;
const FLAG_APPEND: u32 = 1;
const MAX_BYTES: u32 = 1024 * 1024;

/// Paths handed over by a later launch.
pub struct Forwarded {
    pub paths: Vec<String>,
    pub append: bool,
    pub at: Instant,
    /// When the launching process was created (FILETIME ticks), if it said: bursts are grouped by when the
    /// launches started, not by when their messages arrive (DEC-043).
    pub created: Option<u64>,
    /// The size of the Explorer selection the launch came from, as the launch reported it (0: not known).
    pub selection: u32,
}

/// This process's creation time in FILETIME ticks (100 ns since 1601), the clock hand-overs are grouped on.
pub fn process_created() -> u64 {
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
    let z = FILETIME::default();
    let (mut c, mut e, mut k, mut u) = (z, z, z, z);
    // SAFETY: out-pointers to locals.
    let _ = unsafe { GetProcessTimes(GetCurrentProcess(), &mut c, &mut e, &mut k, &mut u) };
    ((c.dwHighDateTime as u64) << 32) | c.dwLowDateTime as u64
}

/// The current time in FILETIME ticks.
pub fn now_ticks() -> u64 {
    // SAFETY: plain query.
    let t = unsafe { windows::Win32::System::SystemInformation::GetSystemTimePreciseAsFileTime() };
    ((t.dwHighDateTime as u64) << 32) | t.dwLowDateTime as u64
}

thread_local! {
    static INBOX: RefCell<Vec<Forwarded>> = const { RefCell::new(Vec::new()) };
    static MAIN: Cell<isize> = const { Cell::new(0) };
    /// The window later launches look for.
    static IPC: Cell<isize> = const { Cell::new(0) };
    /// This window is closing and takes nothing in any more (`refuse`).
    static REFUSES: Cell<bool> = const { Cell::new(false) };
}

/// This process's handle on the instance's mutex, 0 while it has none.
static SLOT: AtomicIsize = AtomicIsize::new(0);

fn slot_name(dev: Option<&str>) -> Vec<u16> {
    mf_win::to_wide(match dev {
        Some(n) => format!("MediaForm.{n}"),
        None => "MediaForm".to_string(),
    })
}

/// Takes the instance's slot: a named mutex, which exists as long as any process has a handle on it. `false`: another
/// process has it. This one's handle is then closed again, so that a launch that waits does not keep up the name of an
/// instance that has gone; with `keep` it stays (the other never became ready, and this one runs beside it).
fn take_slot(name: &[u16], keep: bool) -> bool {
    // SAFETY: a NUL-terminated name; the last error is read straight after the call that sets it; the handle is closed
    // here or kept in `SLOT`.
    unsafe {
        SetLastError(WIN32_ERROR(0));
        let Ok(mutex) = CreateMutexW(None, false, PCWSTR(name.as_ptr())) else {
            return true;
        };
        let taken = GetLastError() == ERROR_ALREADY_EXISTS;
        if taken && !keep {
            let _ = CloseHandle(mutex);
        } else {
            SLOT.store(mutex.0 as isize, Ordering::SeqCst);
        }
        !taken
    }
}

/// The window is closing: from here on nothing more is taken in, and later launches keep their files and wait for the
/// slot. Returns what was taken in and not opened yet.
pub fn refuse() -> Vec<Forwarded> {
    REFUSES.with(|r| r.set(true));
    take()
}

/// Gives the slot up once everything is saved, so that the next launch is an instance at once: stopping the engine can
/// still take a second or two, and until then a file handed over here would be lost.
pub fn give_up() {
    let ipc = IPC.with(|w| w.replace(0));
    // SAFETY: our own window and handle, on the thread that made them. The peek answers the launches whose message is on
    // its way already: they need not wait until this thread looks at its messages again.
    unsafe {
        if ipc != 0 {
            let _ = DestroyWindow(HWND(ipc as *mut _));
        }
        let mut m = MSG::default();
        let _ = PeekMessageW(&mut m, None, 0, 0, PM_NOREMOVE | PM_QS_SENDMESSAGE);
        let mutex = SLOT.swap(0, Ordering::SeqCst);
        if mutex != 0 {
            let _ = CloseHandle(HANDLE(mutex as *mut _));
        }
    }
}

/// Starts MediaForm again with what a window that was already closing had taken in: the launches it came from are gone.
pub fn start_again(taken: Vec<Forwarded>) {
    if taken.is_empty() {
        return;
    }
    let append = taken.iter().all(|f| f.append);
    let mut again = std::process::Command::new(std::env::current_exe().unwrap_or_default());
    again.args(append.then_some("--append"));
    match again.args(taken.iter().flat_map(|f| &f.paths)).spawn() {
        // SAFETY: passes on the right to come to the front that the launch gave this process.
        Ok(child) => unsafe {
            let _ = AllowSetForegroundWindow(child.id());
        },
        Err(e) => mf_core::log::warn(&format!("a file opened while closing could not be opened: {e}")),
    }
}

/// Tries to hand `files` to a running instance. `true`: done, the caller exits with code 0. `false`: the caller is the
/// instance now, because none ran, or the one that ran was closing.
pub fn hand_over(dev: Option<&str>, files: &[String], append: bool) -> bool {
    let name = mf_win::to_wide(match dev {
        Some(n) => format!("Local\\MediaForm.Instance.{n}"),
        None => "Local\\MediaForm.Instance".to_string(),
    });
    if take_slot(&name, false) {
        return false;
    }
    let slot = slot_name(dev);
    // Development instances: `MEDIAFORM_DEV_HANDOVER_DELAY_MS` holds this launch up before it hands over, as a busy
    // PC can (tests/ui/38, DEC-043).
    if dev.is_some() {
        if let Some(ms) = std::env::var("MEDIAFORM_DEV_HANDOVER_DELAY_MS")
            .ok()
            .and_then(|v| v.parse::<u64>().ok())
        {
            std::thread::sleep(Duration::from_millis(ms.min(10_000)));
        }
    }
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
            if send(h, files, append, selection_hint(dev)) {
                return true;
            }
        }
        // A window that is closing refuses and gives the slot up: the first launch waiting here to ask again takes it,
        // and the others then find its window. An instance that never becomes ready: run on our own, beside it.
        let late = Instant::now() >= deadline;
        if take_slot(&name, late) || late {
            return false;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Development instances only: `MEDIAFORM_DEV_SELECTION=n` says this launch came from an n-item Explorer selection
/// (tests/ui/40, 41). A released copy never knows it here: the running instance asks Explorer (DEC-054).
fn selection_hint(dev: Option<&str>) -> u32 {
    dev.and_then(|_| std::env::var("MEDIAFORM_DEV_SELECTION").ok())
        .and_then(|v| v.parse().ok())
        .unwrap_or(0)
}

fn send(target: HWND, files: &[String], append: bool, selection: u32) -> bool {
    let flags = if append { FLAG_APPEND } else { 0 };
    let created = process_created();
    let mut data: Vec<u16> = vec![(flags & 0xffff) as u16, (flags >> 16) as u16];
    data.extend((0..4).map(|i| (created >> (16 * i)) as u16));
    data.extend([(selection & 0xffff) as u16, (selection >> 16) as u16]);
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
    let v3 = cds.dwData == IPC_MAGIC;
    let v2 = v3 || cds.dwData == IPC_MAGIC_V2;
    let header = if v3 {
        8
    } else if v2 {
        6
    } else {
        2
    };
    if !(v2 || cds.dwData == IPC_MAGIC_V1)
        || cds.cbData < (header as u32 + 1) * 2
        || cds.cbData > MAX_BYTES
        || !cds.cbData.is_multiple_of(2)
        || cds.lpData.is_null()
    {
        return None;
    }
    // SAFETY: the system keeps the block valid for the duration of WM_COPYDATA; the size was checked.
    let words = unsafe { std::slice::from_raw_parts(cds.lpData as *const u16, cds.cbData as usize / 2) };
    let flags = words[0] as u32 | (words[1] as u32) << 16;
    let created = v2.then(|| (0..4).fold(0u64, |a, i| a | (words[2 + i] as u64) << (16 * i)));
    let selection = if v3 {
        words[6] as u32 | (words[7] as u32) << 16
    } else {
        0
    };
    let mut paths = Vec::new();
    for part in words[header..].split(|c| *c == 0) {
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
        created,
        selection,
    })
}

extern "system" fn ipc_proc(hwnd: HWND, msg_id: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg_id == WM_COPYDATA && REFUSES.with(|r| r.get()) {
        return LRESULT(0);
    }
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
        let made = CreateWindowExW(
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
        IPC.with(|w| w.set(made.map_or(0, |h| h.0 as isize)));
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;
    use windows::Win32::UI::WindowsAndMessaging::PM_REMOVE;

    /// Three processes played by threads: a window that closes, a launch whose message it no longer answers, and a
    /// second launch.
    #[test]
    fn a_launch_takes_over_from_a_window_that_is_closing() {
        let dev = format!("slot-{}", std::process::id());
        let file = |n: &str| vec![format!("C:\\{n}.mp4")];
        let (ready, is_ready) = channel();
        let closing = std::thread::spawn({
            let dev = dev.clone();
            move || {
                assert!(
                    !hand_over(Some(&dev), &[], false),
                    "the first launch is the instance"
                );
                create_ipc_window(Some(&dev));
                ready.send(()).unwrap();
                // Busy while the launch below hands its file over; then closed, and busy again with its engine.
                std::thread::sleep(Duration::from_millis(300));
                assert!(refuse().is_empty());
                give_up();
                let freed = Instant::now();
                std::thread::sleep(Duration::from_millis(1500));
                freed
            }
        });
        is_ready.recv().unwrap();
        let (ready, is_ready) = channel();
        let (done, is_done) = channel::<()>();
        let next = std::thread::spawn({
            let (dev, file) = (dev.clone(), file("a"));
            move || {
                let own = !hand_over(Some(&dev), &file, false);
                let at = Instant::now();
                create_ipc_window(Some(&dev));
                ready.send(()).unwrap();
                let mut m = MSG::default();
                while is_done.try_recv().is_err() {
                    // SAFETY: this thread's own messages.
                    unsafe {
                        let _ = PeekMessageW(&mut m, None, 0, 0, PM_REMOVE);
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
                give_up();
                (own, at, take())
            }
        });
        is_ready.recv().unwrap();
        // The slot has an owner again: a third launch hands over to it.
        assert!(hand_over(Some(&dev), &file("b"), false));
        done.send(()).unwrap();
        let (own, at, taken) = next.join().unwrap();
        let freed = closing.join().unwrap();
        assert!(own, "the launch that was refused runs by itself");
        assert!(
            at.saturating_duration_since(freed) < Duration::from_millis(500),
            "and at once"
        );
        assert_eq!(taken.len(), 1);
        assert_eq!(taken[0].paths, file("b"));
    }
}
