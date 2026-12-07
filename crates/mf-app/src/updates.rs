//! The Windows side of the updater (plans/03-platform-release.md §8): HTTPS through WinHTTP, SHA-256 and signature
//! checks through CNG, and starting the installer. The logic and every trust decision live in `mf_core::update`.
//! Also the "continue after the update" note the app leaves for its next start.

use std::io::Write;
use std::path::Path;

use mf_core::update::Platform;
use mf_win::{crypto, http};
use serde::{Deserialize, Serialize};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{PCWSTR, w};

const SMALL_RESPONSE_LIMIT: usize = 4 * 1024 * 1024;
const INSTALLER_LIMIT: u64 = 512 * 1024 * 1024;

pub struct WinPlatform {
    user_agent: String,
}

impl WinPlatform {
    pub fn new() -> Self {
        // Nothing about the user or the machine goes with a request.
        WinPlatform {
            user_agent: format!("MediaForm/{}", env!("APP_VERSION")),
        }
    }

    fn client(&self) -> Result<http::Client, String> {
        http::Client::new(&self.user_agent).map_err(|e| e.0)
    }
}

impl Platform for WinPlatform {
    fn get(&self, url: &str) -> Result<(u32, Vec<u8>), String> {
        self.client()?
            .get_bytes(url, Some("application/vnd.github+json"), SMALL_RESPONSE_LIMIT)
            .map_err(|e| e.0)
    }

    fn download(
        &self,
        url: &str,
        to: &Path,
        progress: &mut dyn FnMut(u64, Option<u64>),
    ) -> Result<[u8; 32], String> {
        let client = self.client()?;
        let mut file = std::fs::File::create(to).map_err(|e| e.to_string())?;
        let mut hasher = crypto::Sha256::new().ok_or("SHA-256 is unavailable.")?;
        let total = std::cell::Cell::new(None);
        let mut got = 0u64;
        let status = client
            .get(
                url,
                None,
                &mut |head| {
                    total.set(head.content_length);
                    if !(200..300).contains(&head.status) {
                        return Err(http::HttpError(format!(
                            "The download answered with status {}.",
                            head.status
                        )));
                    }
                    Ok(())
                },
                &mut |chunk| {
                    got += chunk.len() as u64;
                    if got > INSTALLER_LIMIT {
                        return Err(http::HttpError(
                            "The download is larger than any installer.".into(),
                        ));
                    }
                    hasher.update(chunk);
                    file.write_all(chunk)
                        .map_err(|e| http::HttpError(e.to_string()))?;
                    progress(got, total.get());
                    Ok(())
                },
            )
            .map_err(|e| e.0)?;
        file.flush().map_err(|e| e.to_string())?;
        if !(200..300).contains(&status) {
            return Err(format!("The download answered with status {status}."));
        }
        hasher
            .finish()
            .ok_or_else(|| "SHA-256 is unavailable.".to_string())
    }

    fn sha256_file(&self, path: &Path) -> Result<[u8; 32], String> {
        crypto::sha256_file(path).map_err(|e| e.to_string())
    }

    fn verify(&self, manifest: &[u8], signature: &[u8], public_key_pem: &str) -> bool {
        crypto::verify_manifest_signature(manifest, signature, public_key_pem)
    }

    fn launch(&self, exe: &Path, arguments: &str) -> Result<(), String> {
        let (file, args) = (mf_win::to_wide(exe.as_os_str()), mf_win::to_wide(arguments));
        // SAFETY: NUL-terminated strings that outlive the call.
        let r = unsafe {
            ShellExecuteW(
                None,
                w!("open"),
                PCWSTR(file.as_ptr()),
                PCWSTR(args.as_ptr()),
                None,
                SW_SHOWNORMAL,
            )
        };
        if (r.0 as isize) > 32 {
            Ok(())
        } else {
            Err("The installer could not be started.".into())
        }
    }
}

/// Where playback was when MediaForm closed itself for an update; the next start continues there.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Continue {
    pub path: String,
    pub position: f64,
    pub paused: bool,
}

pub fn write_continue(updates_dir: &Path, c: &Continue) {
    let _ = std::fs::create_dir_all(updates_dir);
    if let Ok(text) = serde_json::to_string(c) {
        let _ = std::fs::write(updates_dir.join("continue.json"), text);
    }
}

/// Reads and removes the note, if there is one.
pub fn take_continue(updates_dir: &Path) -> Option<Continue> {
    let p = updates_dir.join("continue.json");
    let text = std::fs::read_to_string(&p).ok()?;
    let _ = std::fs::remove_file(&p);
    serde_json::from_str(&text).ok()
}

/// A copy run from the installer's folder (`%LOCALAPPDATA%\Programs\MediaForm`) counts as installed; anything else is
/// portable and may offer "Install MediaForm".
pub fn is_installed() -> bool {
    let (Ok(exe), Some(local)) = (std::env::current_exe(), std::env::var_os("LOCALAPPDATA")) else {
        return false;
    };
    let dir = std::path::PathBuf::from(local).join("Programs").join("MediaForm");
    exe.parent().map(|p| p.eq(&dir)).unwrap_or(false)
}
