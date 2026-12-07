//! UTF-16 strings for Windows. Every string passed to Windows ends in a NUL, including empty ones.

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;

/// A NUL-terminated UTF-16 copy of `s`.
pub fn to_wide(s: impl AsRef<OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain(std::iter::once(0)).collect()
}

/// Text up to the first NUL (or the whole slice).
pub fn from_wide(w: &[u16]) -> String {
    let len = w.iter().position(|&c| c == 0).unwrap_or(w.len());
    String::from_utf16_lossy(&w[..len])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_terminator() {
        let w = to_wide("Café 日本");
        assert_eq!(*w.last().unwrap(), 0);
        assert_eq!(from_wide(&w), "Café 日本");
        assert_eq!(to_wide(""), vec![0]);
    }
}
