//! Windows integration that the interface calls: dialogs, folders, the accent colour, the clipboard,
//! Explorer, and per-user file-type registration (plans/03-platform-release.md §4). Nothing here runs on
//! the start-up path unless noted.

use std::path::{Path, PathBuf};
use std::sync::Once;

use mf_core::filetypes::{self, Kind};
use windows::Win32::Foundation::{ERROR_SUCCESS, HANDLE, HWND};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoCreateInstance, CoInitializeEx,
    CoTaskMemFree, CoUninitialize,
};
use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    FOS_ALLOWMULTISELECT, FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, FileOpenDialog,
    IFileOpenDialog, SHARD_PATHW, SHAddToRecentDocs, SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify,
    SIGDN_FILESYSPATH, ShellExecuteW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{PCWSTR, w};

use crate::gfx::Color;
use crate::win;

const CF_UNICODETEXT: u32 = 13;

pub fn com_sta() {
    static INIT: Once = Once::new();
    INIT.call_once(|| {
        // SAFETY: initialises COM on the UI thread (the only thread that calls in here).
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
    });
}

/// `Pictures\MediaForm` from the environment: cheap enough for the start-up path. The known-folder answer
/// (which follows a redirected Pictures folder) is applied after the first frame by `pictures_dir_exact`.
pub fn pictures_dir() -> PathBuf {
    std::env::var_os("USERPROFILE")
        .map(|p| PathBuf::from(p).join("Pictures").join("MediaForm"))
        .unwrap_or_else(std::env::temp_dir)
}

pub fn pictures_dir_exact() -> Option<PathBuf> {
    use windows::Win32::UI::Shell::{FOLDERID_Pictures, KF_FLAG_DEFAULT, SHGetKnownFolderPath};
    // SAFETY: the returned string is freed with CoTaskMemFree.
    unsafe {
        let p = SHGetKnownFolderPath(&FOLDERID_Pictures, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        s.map(|s| PathBuf::from(s).join("MediaForm"))
    }
}

/// The system accent colour, light variant for dark surfaces (plans/02-ui.md §4.1).
pub fn accent_color() -> Option<Color> {
    use windows::UI::ViewManagement::{UIColorType, UISettings};
    let s = UISettings::new().ok()?;
    let c = s.GetColorValue(UIColorType::AccentLight2).ok()?;
    Some(Color::rgb(c.R, c.G, c.B))
}

pub fn is_subtitle(path: &str) -> bool {
    filetypes::is_subtitle(path)
}

fn dialog(hwnd: HWND, folder: bool, subtitle: bool) -> Vec<String> {
    com_sta();
    let mut out = Vec::new();
    // SAFETY: COM calls on the UI thread; strings live for the calls; results freed with CoTaskMemFree.
    unsafe {
        let Ok(d) = CoCreateInstance::<_, IFileOpenDialog>(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)
        else {
            return out;
        };
        let mut opts = FOS_FILEMUSTEXIST | FOS_FORCEFILESYSTEM;
        if folder {
            opts |= FOS_PICKFOLDERS;
        } else if !subtitle {
            opts |= FOS_ALLOWMULTISELECT;
        }
        let _ = d.SetOptions(opts);
        let media = mf_win::to_wide(filetypes::dialog_pattern(&[
            Kind::Video,
            Kind::Audio,
            Kind::Image,
        ]));
        let video = mf_win::to_wide(filetypes::dialog_pattern(&[Kind::Video]));
        let audio = mf_win::to_wide(filetypes::dialog_pattern(&[Kind::Audio]));
        let photos = mf_win::to_wide(filetypes::dialog_pattern(&[Kind::Image]));
        let subs = mf_win::to_wide(
            filetypes::SUBTITLES
                .iter()
                .map(|e| format!("*.{e}"))
                .collect::<Vec<_>>()
                .join(";"),
        );
        if !folder {
            let specs = if subtitle {
                vec![
                    COMDLG_FILTERSPEC {
                        pszName: w!("Subtitle files"),
                        pszSpec: PCWSTR(subs.as_ptr()),
                    },
                    COMDLG_FILTERSPEC {
                        pszName: w!("All files"),
                        pszSpec: w!("*.*"),
                    },
                ]
            } else {
                vec![
                    COMDLG_FILTERSPEC {
                        pszName: w!("Media files"),
                        pszSpec: PCWSTR(media.as_ptr()),
                    },
                    COMDLG_FILTERSPEC {
                        pszName: w!("Video"),
                        pszSpec: PCWSTR(video.as_ptr()),
                    },
                    COMDLG_FILTERSPEC {
                        pszName: w!("Audio"),
                        pszSpec: PCWSTR(audio.as_ptr()),
                    },
                    COMDLG_FILTERSPEC {
                        pszName: w!("Photos"),
                        pszSpec: PCWSTR(photos.as_ptr()),
                    },
                    COMDLG_FILTERSPEC {
                        pszName: w!("All files"),
                        pszSpec: w!("*.*"),
                    },
                ]
            };
            let _ = d.SetFileTypes(&specs);
        }
        if d.Show(Some(hwnd)).is_err() {
            return out;
        }
        if let Ok(items) = d.GetResults() {
            let n = items.GetCount().unwrap_or(0);
            for i in 0..n {
                if let Ok(item) = items.GetItemAt(i) {
                    if let Ok(p) = item.GetDisplayName(SIGDN_FILESYSPATH) {
                        if let Ok(s) = p.to_string() {
                            out.push(s);
                        }
                        CoTaskMemFree(Some(p.0 as *const _));
                    }
                }
            }
        }
    }
    out.sort_by_key(|s| s.to_lowercase());
    out
}

/// The Open dialog (modal: call it outside the app state's borrow).
pub fn pick_files(hwnd: HWND, folder: bool) -> Vec<String> {
    dialog(hwnd, folder, false)
}

pub fn pick_subtitle(hwnd: HWND) -> Option<String> {
    dialog(hwnd, false, true).into_iter().next()
}

/// Adds a file to the shell's recent list on a thread of its own: the call takes about 70 ms, which held the window up
/// (input and the engine's news, the seek bar's among them) just as a file started to play.
pub fn add_recent_doc(path: &str) {
    let w = mf_win::to_wide(path);
    std::thread::spawn(move || {
        // SAFETY: COM for this thread only, ended on it; a NUL-terminated path for the shell's recent list.
        unsafe {
            let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
            SHAddToRecentDocs(SHARD_PATHW.0 as u32, Some(w.as_ptr() as *const _));
            if com.is_ok() {
                CoUninitialize();
            }
        }
    });
}

pub fn show_in_folder(path: &str) {
    let args = mf_win::to_wide(format!("/select,\"{path}\""));
    win::defer(move || {
        // SAFETY: starting Explorer with NUL-terminated arguments.
        unsafe {
            ShellExecuteW(
                None,
                w!("open"),
                w!("explorer.exe"),
                PCWSTR(args.as_ptr()),
                None,
                SW_SHOWNORMAL,
            );
        }
    });
}

pub fn open_folder(path: &Path) {
    let p = mf_win::to_wide(path);
    win::defer(move || {
        // SAFETY: opening a folder with the shell.
        unsafe {
            ShellExecuteW(None, w!("open"), PCWSTR(p.as_ptr()), None, None, SW_SHOWNORMAL);
        }
    });
}

/// Opens a web page in the default browser (the release notes, DEC-055). Only https addresses.
pub fn open_url(url: &str) {
    if !url.starts_with("https://") {
        return;
    }
    let u = mf_win::to_wide(url);
    win::defer(move || {
        // SAFETY: opening an https address with the shell.
        unsafe {
            ShellExecuteW(None, w!("open"), PCWSTR(u.as_ptr()), None, None, SW_SHOWNORMAL);
        }
    });
}

pub fn open_default_apps() {
    win::defer(|| {
        // SAFETY: opening a settings page with the shell.
        unsafe {
            let r = ShellExecuteW(
                None,
                w!("open"),
                w!("ms-settings:defaultapps?registeredAppUser=MediaForm"),
                None,
                None,
                SW_SHOWNORMAL,
            );
            if (r.0 as isize) <= 32 {
                ShellExecuteW(
                    None,
                    w!("open"),
                    w!("ms-settings:defaultapps"),
                    None,
                    None,
                    SW_SHOWNORMAL,
                );
            }
        }
    });
}

pub fn copy_text(hwnd: HWND, text: &str) {
    let wide = mf_win::to_wide(text);
    // SAFETY: the clipboard protocol; the global block is handed to the clipboard on success.
    unsafe {
        if OpenClipboard(Some(hwnd)).is_err() {
            return;
        }
        let _ = EmptyClipboard();
        if let Ok(h) = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2) {
            let p = GlobalLock(h) as *mut u16;
            if !p.is_null() {
                std::ptr::copy_nonoverlapping(wide.as_ptr(), p, wide.len());
                let _ = GlobalUnlock(h);
                let _ = SetClipboardData(CF_UNICODETEXT, Some(HANDLE(h.0)));
            }
        }
        let _ = CloseClipboard();
    }
}

fn reg_string(root: HKEY, key: &str, value: &str) -> Option<String> {
    let k = mf_win::to_wide(key);
    let v = mf_win::to_wide(value);
    // The size first: some values (the list of keys registration created) are several thousand characters.
    let mut size = 0u32;
    // SAFETY: a size query with no buffer.
    let r = unsafe {
        RegGetValueW(
            root,
            PCWSTR(k.as_ptr()),
            PCWSTR(v.as_ptr()),
            RRF_RT_REG_SZ,
            None,
            None,
            Some(&mut size),
        )
    };
    if r != ERROR_SUCCESS {
        return None;
    }
    let mut buf = vec![0u16; size as usize / 2 + 1];
    let mut size = (buf.len() * 2) as u32;
    // SAFETY: a buffer of the size the system reported.
    let r = unsafe {
        RegGetValueW(
            root,
            PCWSTR(k.as_ptr()),
            PCWSTR(v.as_ptr()),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    (r == ERROR_SUCCESS).then(|| mf_win::from_wide(&buf))
}

fn reg_dword(root: HKEY, key: &str, value: &str) -> Option<u32> {
    let k = mf_win::to_wide(key);
    let v = mf_win::to_wide(value);
    let mut d = 0u32;
    let mut size = 4u32;
    // SAFETY: a 4-byte buffer for a DWORD value.
    let r = unsafe {
        RegGetValueW(
            root,
            PCWSTR(k.as_ptr()),
            PCWSTR(v.as_ptr()),
            RRF_RT_REG_DWORD,
            None,
            Some((&mut d as *mut u32).cast()),
            Some(&mut size),
        )
    };
    (r == ERROR_SUCCESS).then_some(d)
}

pub fn windows_build() -> String {
    let key = "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion";
    let build = reg_string(HKEY_LOCAL_MACHINE, key, "CurrentBuild").unwrap_or_default();
    let ubr = reg_dword(HKEY_LOCAL_MACHINE, key, "UBR")
        .map(|u| format!(".{u}"))
        .unwrap_or_default();
    format!("{build}{ubr}")
}

// ───────────────────────── file types (§4.2) ─────────────────────────

const OUR_KEY: &str = "Software\\MediaForm";
const CREATED_LIST: &str = "CreatedKeys";

struct Reg {
    created: Vec<String>,
}

impl Reg {
    /// Sets a string value, creating the key (and remembering that we created it).
    fn set(&mut self, key: &str, name: Option<&str>, data: &str) -> bool {
        // Every level that does not exist yet is created along with the key and must go again on removal.
        let mut missing = Vec::new();
        let mut p = key.to_string();
        while !key_exists(&p) {
            missing.push(p.clone());
            match p.rfind('\\') {
                Some(i) => p.truncate(i),
                None => break,
            }
        }
        let k = mf_win::to_wide(key);
        let mut h = HKEY::default();
        let mut disp = REG_CREATE_KEY_DISPOSITION::default();
        // SAFETY: creating or opening a key under HKCU; the handle is closed below.
        unsafe {
            if RegCreateKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(k.as_ptr()),
                None,
                None,
                REG_OPTION_NON_VOLATILE,
                KEY_WRITE,
                None,
                &mut h,
                Some(&mut disp),
            ) != ERROR_SUCCESS
            {
                return false;
            }
            if disp == REG_CREATED_NEW_KEY {
                for m in missing {
                    if !self.created.iter().any(|c| c.eq_ignore_ascii_case(&m)) {
                        self.created.push(m);
                    }
                }
            }
            let n = name.map(mf_win::to_wide);
            let d = mf_win::to_wide(data);
            let bytes = std::slice::from_raw_parts(d.as_ptr() as *const u8, d.len() * 2);
            let r = RegSetValueExW(
                h,
                n.as_ref().map(|v| PCWSTR(v.as_ptr())).unwrap_or(PCWSTR::null()),
                None,
                REG_SZ,
                Some(bytes),
            );
            let _ = RegCloseKey(h);
            r == ERROR_SUCCESS
        }
    }
}

fn delete_tree(key: &str) {
    let k = mf_win::to_wide(key);
    // SAFETY: deleting a key tree under HKCU that MediaForm owns.
    unsafe {
        let _ = RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(k.as_ptr()));
        let _ = RegDeleteKeyW(HKEY_CURRENT_USER, PCWSTR(k.as_ptr()));
    }
}

fn delete_value(key: &str, name: &str) {
    let k = mf_win::to_wide(key);
    let n = mf_win::to_wide(name);
    let mut h = HKEY::default();
    // SAFETY: opening a key under HKCU, deleting one value, closing it.
    unsafe {
        if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(k.as_ptr()), None, KEY_WRITE, &mut h) == ERROR_SUCCESS {
            let _ = RegDeleteValueW(h, PCWSTR(n.as_ptr()));
            let _ = RegCloseKey(h);
        }
    }
}

fn key_exists(key: &str) -> bool {
    let k = mf_win::to_wide(key);
    let mut h = HKEY::default();
    // SAFETY: opening a key under HKCU to see whether it exists; closed at once.
    unsafe {
        if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(k.as_ptr()), None, KEY_READ, &mut h) == ERROR_SUCCESS {
            let _ = RegCloseKey(h);
            true
        } else {
            false
        }
    }
}

fn key_is_empty(key: &str) -> bool {
    let k = mf_win::to_wide(key);
    let mut h = HKEY::default();
    // SAFETY: querying counts of a key under HKCU.
    unsafe {
        if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(k.as_ptr()), None, KEY_READ, &mut h) != ERROR_SUCCESS {
            return false;
        }
        let (mut subkeys, mut values) = (0u32, 0u32);
        let r = RegQueryInfoKeyW(
            h,
            None,
            None,
            None,
            Some(&mut subkeys),
            None,
            None,
            Some(&mut values),
            None,
            None,
            None,
            None,
        );
        let _ = RegCloseKey(h);
        r == ERROR_SUCCESS && subkeys == 0 && values == 0
    }
}

fn exe_path() -> String {
    std::env::current_exe()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Registers MediaForm for every type in the table, per user. Returns a sentence for the interface.
pub fn register() -> String {
    let exe = exe_path();
    if exe.is_empty() {
        return "MediaForm could not find its own program file.".into();
    }
    let open = format!("\"{exe}\" \"%1\"");
    let enqueue = format!("\"{exe}\" --append \"%1\"");
    let mut reg = Reg {
        created: previously_created(),
    };
    let mut ok = true;
    for (progid, name) in [
        ("MediaForm.Video", "MediaForm video"),
        ("MediaForm.Audio", "MediaForm audio"),
        ("MediaForm.Image", "MediaForm photo"),
    ] {
        let base = format!("Software\\Classes\\{progid}");
        ok &= reg.set(&base, None, name);
        ok &= reg.set(&format!("{base}\\DefaultIcon"), None, &format!("{exe},0"));
        ok &= reg.set(&format!("{base}\\shell\\open\\command"), None, &open);
        // Photos are not queued (plans/05-photos.md §4).
        if progid != "MediaForm.Image" {
            ok &= reg.set(&format!("{base}\\shell\\enqueue"), None, "Add to MediaForm queue");
            ok &= reg.set(&format!("{base}\\shell\\enqueue\\command"), None, &enqueue);
        }
    }
    let app = "Software\\Classes\\Applications\\MediaForm.exe";
    ok &= reg.set(app, Some("FriendlyAppName"), "MediaForm");
    ok &= reg.set(&format!("{app}\\shell\\open\\command"), None, &open);
    let caps = format!("{OUR_KEY}\\Capabilities");
    ok &= reg.set(&caps, Some("ApplicationName"), "MediaForm");
    ok &= reg.set(
        &caps,
        Some("ApplicationDescription"),
        "A fast, light media player",
    );
    for (list, progid) in REGISTERED {
        for e in list {
            ok &= reg.set(&format!("{app}\\SupportedTypes"), Some(&format!(".{e}")), "");
            ok &= reg.set(
                &format!("Software\\Classes\\.{e}\\OpenWithProgids"),
                Some(progid),
                "",
            );
            ok &= reg.set(
                &format!("{caps}\\FileAssociations"),
                Some(&format!(".{e}")),
                progid,
            );
        }
    }
    ok &= reg.set("Software\\RegisteredApplications", Some("MediaForm"), &caps);
    ok &= reg.set(
        "Software\\Microsoft\\Windows\\CurrentVersion\\App Paths\\MediaForm.exe",
        None,
        &exe,
    );
    ok &= reg.set(
        "Software\\Classes\\AppUserModelId\\MediaForm.App",
        Some("DisplayName"),
        "MediaForm",
    );
    ok &= reg.set(OUR_KEY, Some("RegisteredExe"), &exe);
    ok &= reg.set(OUR_KEY, Some("RegisteredVersion"), env!("APP_VERSION"));
    let list = reg.created.join("\n");
    reg.set(OUR_KEY, Some(CREATED_LIST), &list);
    // SAFETY: tells the shell that associations changed.
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
    if ok {
        format!("MediaForm is registered for {} file types", registered_count())
    } else {
        "Some file types could not be registered; see the log".into()
    }
}

/// The registered extensions and their ProgIDs: video, music and, since M9, photos (plans/05-photos.md §4).
const REGISTERED: [(&[&str], &str); 3] = [
    (filetypes::VIDEO, "MediaForm.Video"),
    (filetypes::AUDIO, "MediaForm.Audio"),
    (filetypes::IMAGE, "MediaForm.Image"),
];

fn registered_count() -> usize {
    REGISTERED.iter().map(|(l, _)| l.len()).sum()
}

fn previously_created() -> Vec<String> {
    reg_string(HKEY_CURRENT_USER, OUR_KEY, CREATED_LIST)
        .map(|s| s.lines().filter(|l| !l.is_empty()).map(str::to_string).collect())
        .unwrap_or_default()
}

/// Removes exactly what `register` wrote, and the keys it had to create.
pub fn unregister() -> String {
    let created = previously_created();
    for progid in ["MediaForm.Video", "MediaForm.Audio", "MediaForm.Image"] {
        delete_tree(&format!("Software\\Classes\\{progid}"));
    }
    delete_tree("Software\\Classes\\Applications\\MediaForm.exe");
    for (list, progid) in REGISTERED {
        for e in list {
            delete_value(&format!("Software\\Classes\\.{e}\\OpenWithProgids"), progid);
        }
    }
    delete_value("Software\\RegisteredApplications", "MediaForm");
    delete_tree("Software\\Microsoft\\Windows\\CurrentVersion\\App Paths\\MediaForm.exe");
    delete_tree("Software\\Classes\\AppUserModelId\\MediaForm.App");
    delete_tree(OUR_KEY);
    // Keys created by registration that are now empty go too, deepest first.
    let mut keys = created;
    keys.sort_by_key(|k| std::cmp::Reverse(k.matches('\\').count()));
    for k in keys {
        if key_is_empty(&k) {
            delete_tree(&k);
        }
    }
    // SAFETY: tells the shell that associations changed.
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
    "MediaForm's file-type registration was removed".into()
}

/// Self-repair (plans/03-platform-release.md §4.2): when the registration names another program file that no longer
/// exists (a portable copy was moved), register this one again, quietly. A registration of a copy that still exists
/// elsewhere is left alone: the user chose it. Returns what was done, for the log.
pub fn repair_if_moved() -> Option<String> {
    let registered = reg_string(HKEY_CURRENT_USER, OUR_KEY, "RegisteredExe")?;
    let me = exe_path();
    if me.is_empty() || registered.eq_ignore_ascii_case(&me) || std::path::Path::new(&registered).exists() {
        return None;
    }
    Some(format!("file types: the registered copy moved; {}", register()))
}

pub fn registration_status() -> String {
    match reg_string(HKEY_CURRENT_USER, OUR_KEY, "RegisteredExe") {
        Some(p) if p.eq_ignore_ascii_case(&exe_path()) => {
            format!("Registered for {} file types", registered_count())
        }
        Some(_) => "Registered for a copy of MediaForm in another folder".into(),
        None => "Not registered".into(),
    }
}
