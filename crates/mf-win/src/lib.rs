//! Windows helpers shared by `MediaForm.exe` and `mfcheck.exe`. Everything here that touches
//! Windows directly is `unsafe` underneath and safe to call.

pub mod crypto;
pub mod d3d;
pub mod http;
pub mod wide;

pub use wide::{from_wide, to_wide};

#[cfg(test)]
mod churn {
    /// Measurement, not a gate: private bytes across many video-device creations (fuzz investigation, G1.2).
    #[test]
    #[ignore]
    fn device_churn() {
        use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX};
        use windows::Win32::System::Threading::GetCurrentProcess;
        let private = || {
            let mut m = PROCESS_MEMORY_COUNTERS_EX {
                cb: size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
                ..Default::default()
            };
            // SAFETY: a query about this process into a local.
            unsafe {
                let _ = GetProcessMemoryInfo(GetCurrentProcess(), &mut m as *mut _ as *mut _, m.cb);
            }
            m.PrivateUsage as f64 / 1048576.0
        };
        for _ in 0..10 {
            drop(super::d3d::create_video_device(true));
        }
        let before = private();
        for _ in 0..100 {
            drop(super::d3d::create_video_device(true));
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
        println!("video device x100: private bytes {:+.1} MB", private() - before);
    }
}
