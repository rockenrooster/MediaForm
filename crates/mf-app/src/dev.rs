//! Development-instance instrumentation (plans/04-quality.md §5.2): the start-up timing line.

use std::io::Write;
use std::path::Path;

use windows::Win32::Foundation::FILETIME;
use windows::Win32::System::ProcessStatus::{
    GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
};
use windows::Win32::System::SystemInformation::GetSystemTimePreciseAsFileTime;
use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};

fn ticks(t: FILETIME) -> u64 {
    ((t.dwHighDateTime as u64) << 32) | t.dwLowDateTime as u64
}

/// Milliseconds since this process was created, CPU milliseconds used, private bytes and working
/// set in kilobytes.
pub fn process_now() -> (f64, f64, u64, u64) {
    let zero = FILETIME::default();
    let (mut created, mut exited, mut kernel, mut user) = (zero, zero, zero, zero);
    let mut mem = PROCESS_MEMORY_COUNTERS_EX {
        cb: size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
        ..Default::default()
    };
    // SAFETY: plain query.
    let now = unsafe { GetSystemTimePreciseAsFileTime() };
    // SAFETY: out-pointers to locals; the counters struct is the extended form with its size set.
    unsafe {
        let _ = GetProcessTimes(
            GetCurrentProcess(),
            &mut created,
            &mut exited,
            &mut kernel,
            &mut user,
        );
        let _ = GetProcessMemoryInfo(
            GetCurrentProcess(),
            (&mut mem as *mut PROCESS_MEMORY_COUNTERS_EX).cast::<PROCESS_MEMORY_COUNTERS>(),
            mem.cb,
        );
    }
    let since = ticks(now).saturating_sub(ticks(created)) as f64 / 10_000.0;
    let cpu = (ticks(kernel) + ticks(user)) as f64 / 10_000.0;
    (
        since,
        cpu,
        (mem.PrivateUsage / 1024) as u64,
        (mem.WorkingSetSize / 1024) as u64,
    )
}

/// Appends one line to `dev-timing.log`.
pub fn timing_line(path: &Path, fields: &[(&str, String)]) {
    let mut line = String::new();
    for (i, (k, v)) in fields.iter().enumerate() {
        if i > 0 {
            line.push(' ');
        }
        line.push_str(k);
        line.push('=');
        line.push_str(v);
    }
    line.push_str("\r\n");
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = f.write_all(line.as_bytes());
    }
}
