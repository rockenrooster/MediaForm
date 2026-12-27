//! Development-instance instrumentation (plans/04-quality.md §5.2): the start-up timing line.

use std::io::Write;
use std::path::Path;

use windows::Win32::Foundation::FILETIME;
use windows::Win32::System::ProcessStatus::{
    GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
};
use windows::Win32::System::SystemInformation::GetSystemTimePreciseAsFileTime;
use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};

/// A diagnosis for development instances (`MEDIAFORM_DEV_COMPACT=1`): compacts every heap of the process before a
/// state dump, to see how much of private bytes is free heap space kept committed.
pub fn compact_heaps() {
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::Memory::{GetProcessHeaps, HEAP_FLAGS, HeapCompact};
    let mut heaps = vec![HANDLE::default(); 256];
    // SAFETY: a sized buffer for the heap handles; HeapCompact takes the heap's own lock.
    unsafe {
        let n = GetProcessHeaps(&mut heaps) as usize;
        for h in heaps.iter().take(n.min(heaps.len())) {
            let _ = HeapCompact(*h, HEAP_FLAGS(0));
        }
    }
}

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

/// Named start-up marks (the time of day). A mark reads the clock and nothing else: they are set in every start.
static MARKS: std::sync::Mutex<Vec<(&'static str, u64)>> = std::sync::Mutex::new(Vec::new());

pub fn mark(name: &'static str) {
    // SAFETY: plain query.
    let t = ticks(unsafe { GetSystemTimePreciseAsFileTime() });
    MARKS.lock().unwrap_or_else(|e| e.into_inner()).push((name, t));
}

/// The marks as "name=ms name=ms", in milliseconds since the process was created.
pub fn marks_text() -> String {
    // SAFETY: plain query.
    let now = ticks(unsafe { GetSystemTimePreciseAsFileTime() });
    let since = process_now().0;
    MARKS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .map(|(n, t)| format!("{n}={:.1}", since - now.saturating_sub(*t) as f64 / 10_000.0))
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    #[test]
    fn marks_count_from_the_start_of_the_process() {
        super::mark("first");
        std::thread::sleep(std::time::Duration::from_millis(20));
        super::mark("second");
        let text = super::marks_text();
        let at: Vec<f64> = text
            .split(' ')
            .map(|m| m.split_once('=').unwrap().1.parse().unwrap())
            .collect();
        assert!(text.starts_with("first=") && text.contains(" second="), "{text}");
        assert!(
            at[0] > 0.0 && at[1] - at[0] >= 19.0 && at[1] <= super::process_now().0,
            "{text}"
        );
    }
}
