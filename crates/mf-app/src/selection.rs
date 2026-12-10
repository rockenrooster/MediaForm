//! Which Explorer selection a launch came from (DEC-054). Explorer launches one process per file: a double-click
//! leaves one item selected, Enter (or a double-click) on a multi-selection launches every selected file while all
//! of them stay selected. Timing alone cannot tell two quick double-clicks from one multi-selection (DEC-043), so
//! the running instance asks Explorer, through its automation interfaces (made for other processes), how many items
//! are selected where the launched file is selected: first the window showing the file's folder and the desktop,
//! then any other view (search results, libraries). One worker thread keeps Explorer's window list and answers the
//! questions; the caller gives it a time limit. When Explorer does not answer in time, or no view selects the file
//! (a launch from somewhere else), the answer is "unknown" and hand-overs are grouped by time as before.

use std::sync::mpsc;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use windows::Win32::System::Com::{
    CLSCTX_LOCAL_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, IDispatch,
};
use windows::Win32::System::Variant::{VARIANT, VARIANT_0, VARIANT_0_0, VARIANT_0_0_0, VT_I4};
use windows::Win32::UI::Shell::{
    CSIDL_DESKTOP, IShellFolderViewDual, IShellWindows, IWebBrowser2, SWC_DESKTOP, SWFO_NEEDDISPATCH,
    ShellWindows,
};
use windows::core::Interface;

/// Selected items read per view at most; a larger selection is a multi-selection whatever it holds.
const MAX_ITEMS: i32 = 512;

/// Where a launched file was selected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    /// The only selected item: a double-click.
    Single,
    /// One of this many selected items.
    Multi(usize),
    /// Not selected in any Explorer view, or Explorer did not answer.
    Unknown,
}

impl Origin {
    /// The hand-over's hint word: 0 unknown, otherwise the size of the selection.
    pub fn from_hint(n: u32) -> Origin {
        match n {
            0 => Origin::Unknown,
            1 => Origin::Single,
            n => Origin::Multi(n as usize),
        }
    }

    /// From one view's selection: its size and the selected paths (lower case).
    fn of(path: &str, size: usize, items: &[String]) -> Option<Origin> {
        let p = path.to_lowercase();
        items.contains(&p).then_some(if size == 1 {
            Origin::Single
        } else {
            Origin::Multi(size)
        })
    }
}

fn variant_i4(v: i32) -> VARIANT {
    VARIANT {
        Anonymous: VARIANT_0 {
            Anonymous: core::mem::ManuallyDrop::new(VARIANT_0_0 {
                vt: VT_I4,
                wReserved1: 0,
                wReserved2: 0,
                wReserved3: 0,
                Anonymous: VARIANT_0_0_0 { lVal: v },
            }),
        },
    }
}

/// The folder a shell window shows, from its location URL (`file:///D:/My%20Videos`), in lower case; `None` for
/// places that are not a file-system folder.
fn folder_of_url(url: &str) -> Option<String> {
    let rest = url.strip_prefix("file:///").map(str::to_string).or_else(|| {
        // A network folder: file://server/share
        url.strip_prefix("file://").map(|r| format!("//{r}"))
    })?;
    let bytes = rest.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).ok();
            if let Some(b) = hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
                out.push(b);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    let s = String::from_utf8(out).ok()?.replace('/', "\\");
    Some(s.trim_end_matches('\\').to_lowercase())
}

/// The selection of one shell window (a folder window or the desktop): its size and up to `MAX_ITEMS` paths.
fn view_selection(browser: &IWebBrowser2) -> Option<(usize, Vec<String>)> {
    // SAFETY: automation calls on live interface pointers; every result is checked.
    unsafe {
        let view: IShellFolderViewDual = browser.Document().ok()?.cast().ok()?;
        let items = view.SelectedItems().ok()?;
        let n = items.Count().ok()?;
        if n <= 0 {
            return None;
        }
        let mut paths = Vec::new();
        for i in 0..n.min(MAX_ITEMS) {
            if let Ok(path) = items.Item(&variant_i4(i)).and_then(|item| item.Path()) {
                if let Ok(p) = String::try_from(&path) {
                    paths.push(p.to_lowercase());
                }
            }
        }
        Some((n as usize, paths))
    }
}

fn browser(d: windows::core::Result<IDispatch>) -> Option<IWebBrowser2> {
    d.ok()?.cast().ok()
}

/// Asks Explorer where `path` is selected. `Err` when the window list itself failed (Explorer restarted): the
/// caller makes a new one.
fn ask(windows: &IShellWindows, path: &str) -> Result<Origin, ()> {
    let folder = std::path::Path::new(path)
        .parent()
        .map(|p| p.to_string_lossy().trim_end_matches('\\').to_lowercase());
    // SAFETY: automation calls on live interface pointers; every result is checked.
    unsafe {
        let n = windows.Count().map_err(|_| ())?;
        let mut others = Vec::new();
        for i in 0..n {
            let Some(b) = browser(windows.Item(&variant_i4(i))) else {
                continue;
            };
            let at = b
                .LocationURL()
                .ok()
                .and_then(|u| folder_of_url(&String::try_from(&u).unwrap_or_default()));
            match at {
                Some(f) if Some(&f) == folder.as_ref() => {
                    if let Some(o) =
                        view_selection(&b).and_then(|(size, items)| Origin::of(path, size, &items))
                    {
                        return Ok(o);
                    }
                }
                Some(_) => {}
                None => others.push(b),
            }
        }
        let (at, root) = (variant_i4(CSIDL_DESKTOP as i32), VARIANT::default());
        let mut hwnd = 0i32;
        if let Some(desktop) =
            browser(windows.FindWindowSW(&at, &root, SWC_DESKTOP, &mut hwnd, SWFO_NEEDDISPATCH))
        {
            if let Some(o) = view_selection(&desktop).and_then(|(size, items)| Origin::of(path, size, &items))
            {
                return Ok(o);
            }
        }
        for b in &others {
            if let Some(o) = view_selection(b).and_then(|(size, items)| Origin::of(path, size, &items)) {
                return Ok(o);
            }
        }
    }
    Ok(Origin::Unknown)
}

struct Question {
    path: String,
    answer: mpsc::Sender<Origin>,
}

/// The worker that talks to Explorer, started on the first question.
fn worker() -> Option<mpsc::Sender<Question>> {
    static WORKER: OnceLock<Option<Mutex<mpsc::Sender<Question>>>> = OnceLock::new();
    WORKER
        .get_or_init(|| {
            let (tx, rx) = mpsc::channel::<Question>();
            std::thread::Builder::new()
                .name("mf-selection".into())
                .spawn(move || {
                    // SAFETY: this thread's own apartment for its whole life.
                    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
                    let mut windows: Option<IShellWindows> = None;
                    for q in rx {
                        if windows.is_none() {
                            // SAFETY: Explorer's window list, a local server.
                            windows =
                                unsafe { CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER) }.ok();
                        }
                        let o = match windows.as_ref().map(|w| ask(w, &q.path)) {
                            Some(Ok(o)) => o,
                            Some(Err(())) => {
                                windows = None;
                                Origin::Unknown
                            }
                            None => Origin::Unknown,
                        };
                        let _ = q.answer.send(o);
                    }
                })
                .ok()?;
            Some(Mutex::new(tx))
        })
        .as_ref()
        .and_then(|m| m.lock().ok().map(|tx| tx.clone()))
}

/// Where Explorer has `path` selected, waiting at most `limit` (then `Unknown`; the worker finishes on its own).
pub fn origin(path: &str, limit: Duration) -> Origin {
    let Some(tx) = worker() else {
        return Origin::Unknown;
    };
    let (answer, rx) = mpsc::channel();
    if tx
        .send(Question {
            path: path.to_string(),
            answer,
        })
        .is_err()
    {
        return Origin::Unknown;
    }
    rx.recv_timeout(limit).unwrap_or(Origin::Unknown)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_alone_in_its_selection_is_a_double_click() {
        let three = [
            r"d:\v\a.mp4".to_string(),
            r"d:\v\b.mp4".into(),
            r"d:\v\c.mp4".into(),
        ];
        assert_eq!(Origin::of(r"D:\v\B.mp4", 3, &three), Some(Origin::Multi(3)));
        assert_eq!(
            Origin::of(r"D:\W\x.mkv", 1, &[r"d:\w\x.mkv".into()]),
            Some(Origin::Single)
        );
        assert_eq!(Origin::of(r"D:\v\z.mp4", 3, &three), None);
        assert_eq!(Origin::from_hint(0), Origin::Unknown);
        assert_eq!(Origin::from_hint(1), Origin::Single);
        assert_eq!(Origin::from_hint(20), Origin::Multi(20));
    }

    #[test]
    fn folder_urls_become_paths() {
        assert_eq!(
            folder_of_url("file:///D:/My%20Videos/"),
            Some(r"d:\my videos".into())
        );
        assert_eq!(
            folder_of_url("file:///E:/Media/Clips"),
            Some(r"e:\media\clips".into())
        );
        assert_eq!(
            folder_of_url("file://server/share/Clips"),
            Some(r"\\server\share\clips".into())
        );
        assert_eq!(
            folder_of_url("file:///D:/%E6%B5%8B%E8%AF%95"),
            Some("d:\\测试".into())
        );
        assert_eq!(folder_of_url(""), None);
        assert_eq!(
            folder_of_url("shell:::{031E4825-7B94-4dc3-B131-E946B44C8DD5}"),
            None
        );
    }

    /// Asks the real Explorer of this PC (run by hand: `cargo test -p mf-app explorer -- --ignored --nocapture`)
    /// about a file that nothing selects, which walks every view: prints only the times.
    #[test]
    #[ignore]
    fn explorer_answers_in_time() {
        for round in 1..=3 {
            let t = std::time::Instant::now();
            let o = origin(r"Z:\mediaform-no-such-folder\clip.mp4", Duration::from_secs(2));
            println!("explorer, ask {round}: {} ms ({o:?})", t.elapsed().as_millis());
            assert_eq!(o, Origin::Unknown);
        }
        // Whatever the open views have selected now is found again with the right size (nothing is printed but
        // counts and times; no path leaves this test).
        // SAFETY: a test thread's own apartment; the objects are dropped before it ends.
        let selected: Vec<(usize, String)> = unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let w: IShellWindows =
                CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER).expect("shell windows");
            (0..w.Count().unwrap_or(0))
                .filter_map(|i| browser(w.Item(&variant_i4(i))))
                .filter(|b| {
                    b.LocationURL()
                        .ok()
                        .and_then(|u| folder_of_url(&String::try_from(&u).unwrap_or_default()))
                        .is_some()
                })
                .filter_map(|b| view_selection(&b))
                .filter_map(|(n, items)| items.into_iter().next().map(|p| (n, p)))
                .collect()
        };
        let mut confirmed = 0;
        for (n, p) in &selected {
            let t = std::time::Instant::now();
            let o = origin(p, Duration::from_secs(2));
            let ok = if *n == 1 {
                o == Origin::Single
            } else {
                o == Origin::Multi(*n)
            };
            println!(
                "explorer: a selected item of a {n}-item selection: {} ms, found: {ok}",
                t.elapsed().as_millis()
            );
            confirmed += ok as usize;
        }
        println!(
            "explorer: {confirmed} of {} folder views confirmed",
            selected.len()
        );
    }
}
