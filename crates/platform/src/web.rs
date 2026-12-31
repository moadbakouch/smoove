//! Fetching documents, and new versions of the program.
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use windows::core::*;
use windows::Win32::Foundation::{E_ABORT, E_INVALIDARG};
use windows::Win32::Networking::WinHttp::*;

struct Handle(*mut c_void);
impl Handle {
    fn new(p: *mut c_void) -> Result<Handle> {
        if p.is_null() {
            Err(Error::from_thread())
        } else {
            Ok(Handle(p))
        }
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = WinHttpCloseHandle(self.0);
        }
    }
}

const LIMIT: usize = 8 << 20;

pub fn get(url: &str) -> Result<String> {
    fetch(url, LIMIT, |_| {}).map(|b| String::from_utf8_lossy(&b).into_owned())
}
/// The server has answered that there is no such thing.
pub fn missing(e: &Error) -> bool {
    e.code() == status(404)
}
/// The server refused or throttled the request (e.g. GitHub API unauthenticated IP rate limit).
pub fn rate_limited(e: &Error) -> bool {
    e.code() == status(403) || e.code() == status(429)
}
fn status(code: u32) -> HRESULT {
    HRESULT(0x8019_0000u32 as i32 | code as i32)
}

/// Parse and validate an HTTPS URL without risking null/out-of-bounds pointer arithmetic.
fn crack_https(url: &str) -> Result<(HSTRING, HSTRING, u16)> {
    if url.is_empty() || url.chars().any(char::is_control) {
        return Err(E_INVALIDARG.into());
    }
    let wide: Vec<u16> = url.encode_utf16().collect();
    let mut u = URL_COMPONENTS {
        dwStructSize: size_of::<URL_COMPONENTS>() as u32,
        dwHostNameLength: u32::MAX,
        dwUserNameLength: u32::MAX,
        dwPasswordLength: u32::MAX,
        dwUrlPathLength: u32::MAX,
        dwExtraInfoLength: u32::MAX,
        ..Default::default()
    };
    unsafe {
        WinHttpCrackUrl(&wide, 0, &mut u)?;
        // Nothing the shell fetches has a reason to travel unencrypted or carry embedded credentials.
        if u.nScheme != WINHTTP_INTERNET_SCHEME_HTTPS || u.dwUserNameLength > 0 || u.dwPasswordLength > 0 {
            return Err(E_INVALIDARG.into());
        }
        let range = wide.as_ptr_range();
        let slice_of = |ptr: *const u16, len: usize| -> Option<&[u16]> {
            if ptr.is_null() || ptr < range.start || ptr > range.end {
                return None;
            }
            let avail = range.end.offset_from(ptr) as usize;
            (len <= avail).then(|| std::slice::from_raw_parts(ptr, len))
        };
        let host_slice = slice_of(u.lpszHostName.0, u.dwHostNameLength as usize).filter(|s| !s.is_empty()).ok_or_else(|| Error::from(E_INVALIDARG))?;
        let host = HSTRING::from_wide(host_slice);
        let path_ptr = u.lpszUrlPath.0.cast_const();
        let path = if !path_ptr.is_null() && path_ptr >= range.start && path_ptr < range.end {
            let tail = range.end.offset_from(path_ptr) as usize;
            if tail == 0 {
                HSTRING::from("/")
            } else {
                HSTRING::from_wide(std::slice::from_raw_parts(path_ptr, tail))
            }
        } else {
            HSTRING::from("/")
        };
        Ok((host, path, u.nPort))
    }
}

/// Not more than `limit` bytes. `so_far` hears how many there are.
pub fn fetch(url: &str, limit: usize, mut so_far: impl FnMut(usize)) -> Result<Vec<u8>> {
    let recv_ms = if limit > LIMIT { 45_000 } else { 15_000 };
    let (code, body) = ask_with_proxy_fallback("GET", url, "", &[], limit, recv_ms, None, |_| {}, &mut so_far)?;
    if code == 200 {
        Ok(body)
    } else {
        Err(Error::new(status(code), format!("HTTP {code}")))
    }
}
/// Same as `fetch`, but aborts the `WinHttpReadData` loop immediately when `cancel` turns `true`.
pub fn fetch_cancellable(url: &str, limit: usize, cancel: &AtomicBool, mut so_far: impl FnMut(usize)) -> Result<Vec<u8>> {
    let recv_ms = if limit > LIMIT { 45_000 } else { 15_000 };
    let (code, body) = ask_with_proxy_fallback("GET", url, "", &[], limit, recv_ms, Some(cancel), |_| {}, &mut so_far)?;
    if code == 200 {
        Ok(body)
    } else {
        Err(Error::new(status(code), format!("HTTP {code}")))
    }
}
/// Send something and hear what comes back, whatever the server thinks of it: its code and its words. `headers` end with a line
/// break each. `sent` hears how much is on its way.
pub fn send(method: &str, url: &str, headers: &str, body: &[u8], limit: usize, mut sent: impl FnMut(usize)) -> Result<(u32, Vec<u8>)> {
    ask_with_proxy_fallback(method, url, headers, body, limit, 30_000, None, &mut sent, |_| {})
}
#[allow(clippy::too_many_arguments)]
fn ask_with_proxy_fallback(
    method: &str,
    url: &str,
    headers: &str,
    body: &[u8],
    limit: usize,
    recv_ms: i32,
    cancel: Option<&AtomicBool>,
    mut sent: impl FnMut(usize),
    mut so_far: impl FnMut(usize),
) -> Result<(u32, Vec<u8>)> {
    match ask(method, url, headers, body, limit, recv_ms, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, cancel, &mut sent, &mut so_far) {
        Ok(r) => Ok(r),
        Err(e) => {
            if cancel.is_some_and(|c| c.load(Relaxed)) {
                return Err(e);
            }
            // Retry direct (NO_PROXY) when Windows WPAD / auto-proxy service is disabled or broken
            // (common on debloated Windows installs, VPNs, and home networks without a WPAD server).
            let code = (e.code().0 as u32) & 0xFFFF;
            let proxy_err = matches!(code, 12180 | 12167 | 12166 | 12178 | 12002 | 12029);
            if proxy_err {
                ask(method, url, headers, body, limit, recv_ms, WINHTTP_ACCESS_TYPE_NO_PROXY, cancel, sent, so_far)
            } else {
                Err(e)
            }
        }
    }
}
#[allow(clippy::too_many_arguments)]
fn ask(
    method: &str,
    url: &str,
    headers: &str,
    body: &[u8],
    limit: usize,
    recv_ms: i32,
    proxy: WINHTTP_ACCESS_TYPE,
    cancel: Option<&AtomicBool>,
    mut sent: impl FnMut(usize),
    mut so_far: impl FnMut(usize),
) -> Result<(u32, Vec<u8>)> {
    let (host, path, port) = crack_https(url)?;
    unsafe {
        let agent = HSTRING::from(concat!("Smoove/", env!("CARGO_PKG_VERSION")));
        let s = Handle::new(WinHttpOpen(&agent, proxy, None, None, 0))?;
        // A file takes its time on a slow line or antivirus scanning proxy.
        WinHttpSetTimeouts(s.0, 10_000, 10_000, if body.is_empty() { 10_000 } else { 30_000 }, recv_ms)?;
        // No compression: with it, reading fails on some machines, and the documents are small.
        let c = Handle::new(WinHttpConnect(s.0, &host, port, 0))?;
        let r = Handle::new(WinHttpOpenRequest(c.0, &HSTRING::from(method), &path, None, None, std::ptr::null(), WINHTTP_FLAG_SECURE))?;
        // Never allow redirects to downgrade an HTTPS request to plaintext HTTP. What is sent goes to nobody else at all.
        let policy: u32 = if method == "GET" && headers.is_empty() { WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP } else { WINHTTP_OPTION_REDIRECT_POLICY_NEVER };
        WinHttpSetOption(Some(r.0), WINHTTP_OPTION_REDIRECT_POLICY, Some(&policy.to_ne_bytes()))?;
        let headers: Vec<u16> = headers.encode_utf16().collect();
        WinHttpSendRequest(r.0, Some(&headers).filter(|h| !h.is_empty()).map(|h| h.as_slice()), None, 0, body.len() as u32, 0)?;
        let mut done = 0;
        for part in body.chunks(64 << 10) {
            let mut at = 0;
            while at < part.len() {
                let mut n = 0;
                WinHttpWriteData(r.0, Some(part[at..].as_ptr() as _), (part.len() - at) as u32, &mut n)?;
                if n == 0 {
                    return Err(Error::from_thread());
                }
                at += n as usize;
            }
            done += part.len();
            sent(done);
        }
        WinHttpReceiveResponse(r.0, std::ptr::null_mut())?;
        let (mut code, mut n) = (0u32, 4u32);
        WinHttpQueryHeaders(r.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, None, Some(&mut code as *mut _ as _), &mut n, std::ptr::null_mut())?;
        let mut out = vec![];
        let mut b = [0u8; 16384];
        loop {
            if cancel.is_some_and(|c| c.load(Relaxed)) {
                return Err(Error::new(E_ABORT, "Cancelled"));
            }
            let mut n = 0;
            WinHttpReadData(r.0, b.as_mut_ptr() as _, b.len() as u32, &mut n)?;
            if n == 0 {
                break;
            }
            if out.len().saturating_add(n as usize) > limit {
                return Err(Error::new(E_INVALIDARG, "response exceeds size limit"));
            }
            out.extend_from_slice(&b[..n as usize]);
            so_far(out.len());
        }
        Ok((code, out))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_cracking_rejects_unsafe_inputs_and_handles_bare_origins() {
        let (h, p, port) = crack_https("https://example.com").unwrap();
        assert_eq!((h.to_string(), p.to_string(), port), ("example.com".into(), "/".into(), 443));
        let (h, p, port) = crack_https("https://api.github.com:8443/repos/a/b?x=1").unwrap();
        assert_eq!((h.to_string(), p.to_string(), port), ("api.github.com".into(), "/repos/a/b?x=1".into(), 8443));
        for bad in ["", "http://example.com/a", "file:///C:/a", "https://user:pass@example.com/a", "https://example.com/\r\nX: 1", "not a url"] {
            assert!(crack_https(bad).is_err(), "{bad}");
        }
    }
}
