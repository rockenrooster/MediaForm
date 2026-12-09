//! HTTPS GET through WinHTTP (plans/03-platform-release.md §8): the system's own TLS, certificate store and proxy
//! settings, so the app carries no network stack of its own. Only HTTPS URLs are accepted. Ported from the owner's
//! FastTaskMgr (`ftm-core/src/update/http.rs`) to the `windows` crate.

use std::ffi::c_void;

use windows::Win32::Networking::WinHttp::{
    URL_COMPONENTS, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_ADDREQ_FLAG_ADD, WINHTTP_FLAG_SECURE,
    WINHTTP_INTERNET_SCHEME_HTTP, WINHTTP_INTERNET_SCHEME_HTTPS, WINHTTP_QUERY_CONTENT_LENGTH,
    WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE, WinHttpAddRequestHeaders, WinHttpCloseHandle,
    WinHttpConnect, WinHttpCrackUrl, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryHeaders, WinHttpReadData,
    WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetTimeouts,
};
use windows::core::PCWSTR;

use crate::to_wide;

/// A sentence for the interface, or the reason a transfer was stopped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpError(pub String);

impl std::fmt::Display for HttpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

pub type Result<T> = std::result::Result<T, HttpError>;

struct Internet(*mut c_void);

impl Drop for Internet {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: a handle WinHTTP gave us, closed once.
            let _ = unsafe { WinHttpCloseHandle(self.0) };
        }
    }
}

pub struct Client {
    session: Internet,
    /// Plain HTTP to 127.0.0.1 is accepted only by a client made with `for_loopback_drill` (the update drill's
    /// local stand-in for the release host, plans/03-platform-release.md §11).
    loopback_http: bool,
}

// SAFETY: a WinHTTP session handle may be used from any thread.
unsafe impl Send for Client {}
// SAFETY: as above; requests made on it are independent.
unsafe impl Sync for Client {}

/// What a response handler learns before the body arrives.
pub struct ResponseHead {
    pub status: u32,
    pub content_length: Option<u64>,
}

impl Client {
    pub fn new(user_agent: &str) -> Result<Client> {
        let agent = to_wide(user_agent);
        // SAFETY: NUL-terminated strings that outlive the call.
        let session = Internet(unsafe {
            WinHttpOpen(
                PCWSTR(agent.as_ptr()),
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                PCWSTR::null(),
                PCWSTR::null(),
                0,
            )
        });
        if session.0.is_null() {
            return Err(network_error());
        }
        // Resolve, connect, send, receive.
        // SAFETY: a live session handle.
        let _ = unsafe { WinHttpSetTimeouts(session.0, 15_000, 15_000, 30_000, 30_000) };
        Ok(Client {
            session,
            loopback_http: false,
        })
    }

    /// A client that also accepts `http://127.0.0.1:<port>/…`, for the update drill only.
    pub fn for_loopback_drill(user_agent: &str) -> Result<Client> {
        let mut c = Client::new(user_agent)?;
        c.loopback_http = true;
        Ok(c)
    }

    /// Performs a GET, following redirects. `on_head` sees the status first and may stop the transfer by returning
    /// an error; `on_data` receives the body in chunks.
    pub fn get(
        &self,
        url: &str,
        accept: Option<&str>,
        on_head: &mut dyn FnMut(&ResponseHead) -> Result<()>,
        on_data: &mut dyn FnMut(&[u8]) -> Result<()>,
    ) -> Result<u32> {
        let (host, port, path, secure) = crack_url(url, self.loopback_http)?;
        let host_w = to_wide(&host);
        // SAFETY: a live session and a NUL-terminated host name.
        let connection =
            Internet(unsafe { WinHttpConnect(self.session.0, PCWSTR(host_w.as_ptr()), port, 0) });
        if connection.0.is_null() {
            return Err(network_error());
        }
        let (verb, path_w) = (to_wide("GET"), to_wide(&path));
        // SAFETY: a live connection and NUL-terminated strings.
        let request = Internet(unsafe {
            WinHttpOpenRequest(
                connection.0,
                PCWSTR(verb.as_ptr()),
                PCWSTR(path_w.as_ptr()),
                PCWSTR::null(),
                PCWSTR::null(),
                std::ptr::null(),
                if secure {
                    WINHTTP_FLAG_SECURE
                } else {
                    Default::default()
                },
            )
        });
        if request.0.is_null() {
            return Err(network_error());
        }
        if let Some(accept) = accept {
            let header: Vec<u16> = format!("Accept: {accept}\r\n").encode_utf16().collect();
            // SAFETY: a live request and a borrowed header.
            let _ = unsafe { WinHttpAddRequestHeaders(request.0, &header, WINHTTP_ADDREQ_FLAG_ADD) };
        }
        // SAFETY: a live request with no body.
        let sent = unsafe { WinHttpSendRequest(request.0, None, None, 0, 0, 0) }.is_ok()
            // SAFETY: as above.
            && unsafe { WinHttpReceiveResponse(request.0, std::ptr::null_mut()) }.is_ok();
        if !sent {
            return Err(network_error());
        }
        let status = query_number(&request, WINHTTP_QUERY_STATUS_CODE).unwrap_or(0);
        on_head(&ResponseHead {
            status,
            content_length: query_content_length(&request),
        })?;
        let mut buffer = vec![0u8; 81_920];
        loop {
            let mut read = 0u32;
            // SAFETY: a live request and a buffer of the stated size.
            if unsafe {
                WinHttpReadData(
                    request.0,
                    buffer.as_mut_ptr().cast(),
                    buffer.len() as u32,
                    &mut read,
                )
            }
            .is_err()
            {
                return Err(network_error());
            }
            if read == 0 {
                break;
            }
            on_data(&buffer[..read as usize])?;
        }
        Ok(status)
    }

    /// GETs a small resource into memory. Bodies over `limit` bytes are refused.
    pub fn get_bytes(&self, url: &str, accept: Option<&str>, limit: usize) -> Result<(u32, Vec<u8>)> {
        let mut body = Vec::new();
        let status = self.get(url, accept, &mut |_| Ok(()), &mut |chunk| {
            if body.len() + chunk.len() > limit {
                return Err(HttpError("The server's response is larger than expected.".into()));
            }
            body.extend_from_slice(chunk);
            Ok(())
        })?;
        Ok((status, body))
    }
}

fn query_number(request: &Internet, info: u32) -> Option<u32> {
    let mut value = 0u32;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: a live request and a 4-byte output.
    unsafe {
        WinHttpQueryHeaders(
            request.0,
            info | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&mut value as *mut u32).cast()),
            &mut size,
            std::ptr::null_mut(),
        )
    }
    .is_ok()
    .then_some(value)
}

fn query_content_length(request: &Internet) -> Option<u64> {
    // Read as text: the numeric form is 32-bit, and installers can exceed that some day.
    let mut text = [0u16; 32];
    let mut size = (text.len() * 2) as u32;
    // SAFETY: a live request and a buffer of the stated size.
    unsafe {
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_CONTENT_LENGTH,
            PCWSTR::null(),
            Some(text.as_mut_ptr().cast()),
            &mut size,
            std::ptr::null_mut(),
        )
    }
    .ok()?;
    crate::from_wide(&text).trim().parse().ok()
}

/// Splits an HTTPS URL into host, port and path-with-query.
#[cfg(test)]
fn crack_https_url(url: &str) -> Result<(String, u16, String)> {
    crack_url(url, false).map(|(h, p, path, _)| (h, p, path))
}

/// Splits a URL into host, port, path-with-query and whether it is HTTPS. Plain HTTP passes only when
/// `loopback_http` is set and the host is 127.0.0.1.
fn crack_url(url: &str, loopback_http: bool) -> Result<(String, u16, String, bool)> {
    let wide: Vec<u16> = url.encode_utf16().collect();
    let mut parts = URL_COMPONENTS {
        dwStructSize: size_of::<URL_COMPONENTS>() as u32,
        // Non-zero lengths with null pointers ask for pointers into the URL itself.
        dwHostNameLength: u32::MAX,
        dwUrlPathLength: u32::MAX,
        dwExtraInfoLength: u32::MAX,
        ..Default::default()
    };
    // SAFETY: the URL outlives every pointer WinHTTP returns into it.
    let cracked = unsafe { WinHttpCrackUrl(&wide, 0, &mut parts) }.is_ok();
    if !cracked || parts.lpszHostName.is_null() {
        return Err(HttpError("The update address is not a valid URL.".into()));
    }
    let piece = |pointer: windows::core::PWSTR, length: u32| {
        if pointer.is_null() || length == 0 {
            String::new()
        } else {
            // SAFETY: WinHTTP returned a pointer into `wide` with this length.
            String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(pointer.0, length as usize) })
        }
    };
    let host = piece(parts.lpszHostName, parts.dwHostNameLength);
    let secure = parts.nScheme == WINHTTP_INTERNET_SCHEME_HTTPS;
    let drill = loopback_http && parts.nScheme == WINHTTP_INTERNET_SCHEME_HTTP && host == "127.0.0.1";
    if !secure && !drill {
        return Err(HttpError("Updates are only downloaded over HTTPS.".into()));
    }
    let mut path = piece(parts.lpszUrlPath, parts.dwUrlPathLength);
    path.push_str(&piece(parts.lpszExtraInfo, parts.dwExtraInfoLength));
    if path.is_empty() {
        path.push('/');
    }
    Ok((host, parts.nPort, path, secure))
}

fn network_error() -> HttpError {
    let code = windows::core::Error::from_thread().code().0 as u32 & 0xFFFF;
    // WinHTTP's own codes are not in the system message table.
    HttpError(match code {
        12002 => "The connection timed out.".to_string(),
        12007 => "The server name could not be resolved. Check the internet connection.".to_string(),
        12029 => "A connection to the server could not be established.".to_string(),
        12030 | 12152 => "The connection to the server was interrupted.".to_string(),
        12175 => "A secure connection to the server could not be established.".to_string(),
        _ => format!("Network error {code}."),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cracks_https_urls_and_refuses_everything_else() {
        let (host, port, path) =
            crack_https_url("https://api.github.com/repos/owner/name/releases/latest").expect("url");
        assert_eq!(
            (host.as_str(), port, path.as_str()),
            ("api.github.com", 443, "/repos/owner/name/releases/latest")
        );
        let (host, port, path) = crack_https_url("https://example.com:8443/a/b?c=d&e=f").expect("url");
        assert_eq!(
            (host.as_str(), port, path.as_str()),
            ("example.com", 8443, "/a/b?c=d&e=f")
        );
        assert_eq!(crack_https_url("https://example.com").expect("url").2, "/");
        assert!(crack_https_url("http://example.com/setup.exe").is_err());
        assert!(crack_https_url("ftp://example.com/x").is_err());
        assert!(crack_https_url("not a url").is_err());
    }

    #[test]
    fn plain_http_only_for_the_drill_on_loopback() {
        assert!(crack_url("http://127.0.0.1:8123/a", false).is_err());
        let (host, port, path, secure) = crack_url("http://127.0.0.1:8123/a?b", true).expect("drill url");
        assert_eq!(
            (host.as_str(), port, path.as_str(), secure),
            ("127.0.0.1", 8123, "/a?b", false)
        );
        assert!(crack_url("http://example.com/a", true).is_err());
        assert!(crack_url("http://localhost:8123/a", true).is_err());
        assert!(crack_url("https://example.com/a", true).expect("https").3);
    }
}
