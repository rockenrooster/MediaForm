//! Shared helpers: scratch folders, test clips made with ffmpeg, waiting for engine events.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use mf_engine::{Event, Handle};

/// `%TEMP%\mediaform-check\<name>`, created.
pub fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join("mediaform-check").join(name);
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// A fresh, empty scratch folder.
pub fn fresh_scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join("mediaform-check").join(name);
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// Cargo's build folder, where this program is: `target\release` or wherever `CARGO_TARGET_DIR` put it.
fn build_folder() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
        .unwrap_or_default()
}

/// The `MediaForm.exe` built beside this program, never one left in another build folder.
pub fn built_app() -> PathBuf {
    build_folder().join("MediaForm.exe")
}

/// Puts the pinned engine into the build folder, unless it is there already, and returns that folder. Instances that run
/// side by side load it from there: on the reference PC the repository is on a drive that must not serve several
/// loads at once (`on_a_drive_pool`).
pub fn engine_beside(root: &Path) -> Result<PathBuf, String> {
    use mf_engine::loader::DLL_NAME;
    let (from, dir) = (root.join("engine").join("bin").join(DLL_NAME), build_folder());
    let engine = std::fs::read(&from).map_err(|e| format!("{}: {e}", from.display()))?;
    let to = dir.join(DLL_NAME);
    if std::fs::read(&to).is_ok_and(|there| there == engine) {
        return Ok(dir);
    }
    // Under another name first: a copy cut off half-way is never loaded.
    let part = dir.join(format!("{DLL_NAME}.part"));
    std::fs::write(&part, engine)
        .and_then(|()| std::fs::rename(&part, &to))
        .map_err(|e| format!("{}: {e}", to.display()))?;
    Ok(dir)
}

/// Whether a folder is on a StableBit DrivePool pool. The pool calls itself NTFS, but its driver loses a file lock when
/// several processes map the same file at the same moment, as starting a program or loading a library does, and from
/// then on the whole PC hangs: nothing there is started side by side.
pub fn on_a_drive_pool(dir: &Path) -> bool {
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use windows::Wdk::Storage::FileSystem::{FileFsDriverPathInformation, NtQueryVolumeInformationFile};
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Storage::FileSystem::FILE_FLAG_BACKUP_SEMANTICS;
    use windows::Win32::System::IO::IO_STATUS_BLOCK;
    let mut open = std::fs::OpenOptions::new();
    open.access_mode(0).custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0);
    let Ok(folder) = open.open(dir) else { return false };
    // FILE_FS_DRIVER_PATH_INFORMATION: the answer (one byte), the length of the driver's name in bytes, its name.
    let name: Vec<u16> = "\\FileSystem\\CoveFS".encode_utf16().collect();
    let mut info = vec![0u32; 2 + name.len().div_ceil(2)];
    info[1] = name.len() as u32 * 2;
    for (i, c) in name.iter().enumerate() {
        info[2 + i / 2] |= (*c as u32) << (16 * (i % 2));
    }
    let mut io = IO_STATUS_BLOCK::default();
    // SAFETY: an open handle, and a buffer laid out as this class of information asks, with its size.
    let r = unsafe {
        NtQueryVolumeInformationFile(
            HANDLE(folder.as_raw_handle()),
            &mut io,
            info.as_mut_ptr().cast(),
            (info.len() * 4) as u32,
            FileFsDriverPathInformation,
        )
    };
    r.is_ok() && info[0] & 0xff != 0
}

pub fn ffmpeg() -> String {
    std::env::var("MEDIAFORM_FFMPEG").unwrap_or_else(|_| "ffmpeg".to_string())
}

/// Runs ffmpeg with `args` (after `-hide_banner -loglevel error -y`).
pub fn run_ffmpeg(args: &[&str]) -> Result<(), String> {
    let out = Command::new(ffmpeg())
        .args(["-hide_banner", "-loglevel", "error", "-y"])
        .args(args)
        .output()
        .map_err(|e| format!("ffmpeg could not be started: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(format!(
            "ffmpeg failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ))
    }
}

/// A 3-second 1280×720 H.264/AAC test clip, made once and kept in the scratch folder.
pub fn doctor_clip() -> Result<PathBuf, String> {
    let path = scratch("clips").join("doctor-720p-h264.mp4");
    if path.is_file() {
        return Ok(path);
    }
    let p = path.to_string_lossy().to_string();
    run_ffmpeg(&[
        "-f",
        "lavfi",
        "-i",
        "testsrc2=size=1280x720:rate=30",
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=440:sample_rate=48000",
        "-t",
        "3",
        "-c:v",
        "libx264",
        "-pix_fmt",
        "yuv420p",
        "-c:a",
        "aac",
        "-shortest",
        &p,
    ])?;
    Ok(path)
}

/// Pumps events until `pred` returns `Some`, or the timeout passes. Every event seen is passed to
/// `seen` as well.
pub fn wait_for<T>(
    handle: &Handle,
    timeout: Duration,
    mut seen: impl FnMut(&Event),
    mut pred: impl FnMut(&Event) -> Option<T>,
) -> Option<T> {
    let deadline = Instant::now() + timeout;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return None;
        }
        if let Some(ev) = handle.wait_event(left.as_secs_f64().min(0.25)) {
            seen(&ev);
            if let Some(v) = pred(&ev) {
                return Some(v);
            }
        }
    }
}

pub fn path_str(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

/// One line of a check report.
pub struct Report {
    pub lines: Vec<String>,
    pub failures: usize,
}

impl Report {
    pub fn new() -> Report {
        Report {
            lines: Vec::new(),
            failures: 0,
        }
    }

    pub fn ok(&mut self, name: &str, detail: impl AsRef<str>) {
        let line = format!("ok    {name}: {}", detail.as_ref());
        println!("{line}");
        self.lines.push(line);
    }

    pub fn fail(&mut self, name: &str, detail: impl AsRef<str>) {
        let line = format!("FAIL  {name}: {}", detail.as_ref());
        println!("{line}");
        self.lines.push(line);
        self.failures += 1;
    }

    pub fn info(&mut self, name: &str, detail: impl AsRef<str>) {
        let line = format!("info  {name}: {}", detail.as_ref());
        println!("{line}");
        self.lines.push(line);
    }

    pub fn check(&mut self, name: &str, ok: bool, detail: impl AsRef<str>) {
        if ok {
            self.ok(name, detail)
        } else {
            self.fail(name, detail)
        }
    }
}
