//! Finds and loads `libmpv-2.dll` at run time (PLAN D3, plans/01-engine.md §2.4).
//! The library is loaded once per process and never unloaded.

use std::ffi::{CString, c_void};
use std::fmt;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Instant;

use crate::sys::{self, Api};

pub const DLL_NAME: &str = "libmpv-2.dll";
/// The oldest client API this code was written against (mpv 0.42: 2.7).
pub const MIN_API: (u32, u32) = (2, 7);

const LOAD_WITH_ALTERED_SEARCH_PATH: u32 = 0x0000_0008;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn LoadLibraryExW(name: *const u16, file: *mut c_void, flags: u32) -> *mut c_void;
    fn GetProcAddress(module: *mut c_void, name: *const u8) -> *mut c_void;
    fn GetLastError() -> u32;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EngineError {
    /// No candidate folder held the DLL; the folders searched are listed.
    NotFound(Vec<PathBuf>),
    /// The file exists but Windows could not load it (damaged, wrong architecture, a missing dependency).
    LoadFailed {
        path: PathBuf,
        code: u32,
    },
    MissingSymbol {
        path: PathBuf,
        symbol: String,
    },
    TooOld {
        path: PathBuf,
        found: (u32, u32),
    },
    /// `mpv_create` returned nothing (out of memory, or the engine refused to start).
    CreateFailed,
}

impl fmt::Display for EngineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EngineError::NotFound(dirs) => {
                write!(f, "The playback engine ({DLL_NAME}) was not found. Searched: ")?;
                for (i, d) in dirs.iter().enumerate() {
                    if i > 0 {
                        write!(f, "; ")?;
                    }
                    write!(f, "{}", d.display())?;
                }
                Ok(())
            }
            EngineError::LoadFailed { path, code } => {
                write!(
                    f,
                    "The playback engine could not be loaded ({}, Windows error {code}).",
                    path.display()
                )
            }
            EngineError::MissingSymbol { path, symbol } => {
                write!(
                    f,
                    "The playback engine ({}) is missing the function {symbol}.",
                    path.display()
                )
            }
            EngineError::TooOld { path, found } => write!(
                f,
                "The playback engine ({}) is too old: client API {}.{}, need {}.{} or newer.",
                path.display(),
                found.0,
                found.1,
                MIN_API.0,
                MIN_API.1
            ),
            EngineError::CreateFailed => write!(f, "The playback engine could not be started."),
        }
    }
}

impl std::error::Error for EngineError {}

/// What was loaded, for diagnostics.
#[derive(Debug, Clone)]
pub struct LoadInfo {
    pub path: PathBuf,
    pub api_version: (u32, u32),
    pub load_ms: f64,
}

struct Loaded {
    api: Api,
    info: LoadInfo,
}

static LOADED: OnceLock<Result<Loaded, EngineError>> = OnceLock::new();

/// The folders searched, in order: `MEDIAFORM_ENGINE_DIR`, the extra folders given, the folder of
/// the running executable, and in debug builds the workspace's `engine\bin`. Never the current
/// directory and never PATH.
pub fn candidate_dirs(extra: &[PathBuf]) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(dir) = std::env::var_os("MEDIAFORM_ENGINE_DIR").filter(|d| !d.is_empty()) {
        dirs.push(PathBuf::from(dir));
    }
    dirs.extend(extra.iter().cloned());
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
    {
        dirs.push(dir);
    }
    #[cfg(debug_assertions)]
    dirs.push(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("engine")
            .join("bin"),
    );
    dirs
}

/// Loads the engine from the first candidate folder that holds the DLL. Later calls return the
/// first result, whatever folders they pass.
pub fn load(extra: &[PathBuf]) -> Result<&'static Api, EngineError> {
    let result = LOADED.get_or_init(|| load_from(&candidate_dirs(extra)));
    match result {
        Ok(loaded) => Ok(&loaded.api),
        Err(e) => Err(e.clone()),
    }
}

/// The loaded engine, if `load` succeeded.
pub fn api() -> Option<&'static Api> {
    LOADED.get().and_then(|r| r.as_ref().ok()).map(|l| &l.api)
}

pub fn info() -> Option<LoadInfo> {
    LOADED.get().and_then(|r| r.as_ref().ok()).map(|l| l.info.clone())
}

fn load_from(dirs: &[PathBuf]) -> Result<Loaded, EngineError> {
    let start = Instant::now();
    let Some(path) = dirs.iter().map(|d| d.join(DLL_NAME)).find(|p| p.is_file()) else {
        return Err(EngineError::NotFound(dirs.to_vec()));
    };
    let path = std::path::absolute(&path).unwrap_or(path);
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    // SAFETY: `wide` is a NUL-terminated absolute path; the flags are documented values.
    let module =
        unsafe { LoadLibraryExW(wide.as_ptr(), std::ptr::null_mut(), LOAD_WITH_ALTERED_SEARCH_PATH) };
    if module.is_null() {
        // SAFETY: read immediately after the failing call.
        let code = unsafe { GetLastError() };
        return Err(EngineError::LoadFailed { path, code });
    }
    let mut addresses = [std::ptr::null_mut(); 36];
    for (slot, name) in addresses.iter_mut().zip(sys::SYMBOLS) {
        let cname = CString::new(name).expect("symbol names have no NUL");
        // SAFETY: `module` is a loaded module handle and `cname` a NUL-terminated ANSI name.
        let address = unsafe { GetProcAddress(module, cname.as_ptr().cast()) };
        if address.is_null() {
            return Err(EngineError::MissingSymbol {
                path,
                symbol: name.to_string(),
            });
        }
        *slot = address;
    }
    // SAFETY: every address was resolved by its exact export name from libmpv.
    let api = unsafe { sys::api_from_symbols(&addresses) };
    // SAFETY: a plain function with no arguments.
    let raw = unsafe { (api.mpv_client_api_version)() } as u32;
    let version = (raw >> 16, raw & 0xffff);
    if version.0 != MIN_API.0 || version.1 < MIN_API.1 {
        return Err(EngineError::TooOld { path, found: version });
    }
    let info = LoadInfo {
        path,
        api_version: version,
        load_ms: start.elapsed().as_secs_f64() * 1000.0,
    };
    Ok(Loaded { api, info })
}
