//! Synchronous HTTPS for the background release checker.
//! No HTTP responses, request URLs or tokens are passed to the WebView.
use std::{
    ffi::c_void,
    io::Write,
    ptr,
    time::{Duration, Instant},
};
use windows::{
    Win32::Networking::WinHttp::*,
    core::{HSTRING, PCWSTR, w},
};

type Result<T> = std::result::Result<T, &'static str>;
const API: &str = "api.github.com";
const RELEASES: &str = "/repos/aroslavserstuk436-collab/ferro-rust/releases";
const META_LIMIT: u64 = 1 << 20;
const ASSET_LIMIT: u64 = 512 << 20;

struct Handle(*mut c_void);
impl Handle {
    fn new(raw: *mut c_void) -> Result<Self> {
        if raw.is_null() {
            Err("offline")
        } else {
            Ok(Self(raw))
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

// WinHTTP child handles are destroyed before their parents.
struct Response {
    request: Handle,
    _connection: Handle,
    _session: Handle,
    status: u32,
}

fn asset_location(url: &str) -> Result<(&str, &str)> {
    let rest = url.strip_prefix("https://").ok_or("failed")?;
    let (host, path) = rest.split_at(rest.find('/').ok_or("failed")?);
    if !matches!(
        host,
        "release-assets.githubusercontent.com"
            | "objects.githubusercontent.com"
            | "github-releases.githubusercontent.com"
    ) || path.len() < 2
        || path.starts_with("//")
        || path.contains(['\\', '#'])
        || !path.bytes().all(|b| b.is_ascii_graphic())
    {
        return Err("failed");
    }
    Ok((host, path))
}

fn headers(host: &str, binary: bool, token: Option<&str>) -> Result<Vec<u16>> {
    let accept = if binary {
        "application/octet-stream"
    } else {
        "application/vnd.github+json"
    };
    let mut result: Vec<u16> = format!("Accept: {accept}\r\nCache-Control: no-cache\r\n")
        .encode_utf16()
        .collect();
    if let Some(t) = token {
        if host != API || t.is_empty() || t.len() > 4096 || !t.bytes().all(|b| b.is_ascii_graphic())
        {
            return Err("auth");
        }
        result.extend("Authorization: Bearer ".encode_utf16());
        result.extend(t.encode_utf16());
        result.extend("\r\n".encode_utf16());
    }
    Ok(result)
}

impl Response {
    fn get(host: &str, path: &str, binary: bool, token: Option<&str>) -> Result<Self> {
        let mut headers = headers(host, binary, token)?;
        unsafe {
            let session = Handle::new(WinHttpOpen(
                w!("FERRO-Desktop-Updater"),
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                PCWSTR::null(),
                PCWSTR::null(),
                0,
            ))?;
            WinHttpSetTimeouts(session.0, 6500, 8000, 10000, 20000).map_err(|_| "offline")?;
            let connection = Handle::new(WinHttpConnect(session.0, &HSTRING::from(host), 443, 0))?;
            let request = Handle::new(WinHttpOpenRequest(
                connection.0,
                w!("GET"),
                &HSTRING::from(path),
                PCWSTR::null(),
                PCWSTR::null(),
                ptr::null(),
                WINHTTP_FLAG_SECURE | WINHTTP_FLAG_REFRESH,
            ))?;
            // Never let WinHTTP send our GitHub authorization to redirect targets.
            let disable = WINHTTP_DISABLE_REDIRECTS
                | WINHTTP_DISABLE_COOKIES
                | WINHTTP_DISABLE_AUTHENTICATION;
            WinHttpSetOption(
                Some(request.0),
                WINHTTP_OPTION_DISABLE_FEATURE,
                Some(&disable.to_ne_bytes()),
            )
            .map_err(|_| "failed")?;
            let sent = WinHttpSendRequest(request.0, Some(&headers), None, 0, 0, 0);
            headers.fill(0);
            sent.map_err(|_| "offline")?;
            WinHttpReceiveResponse(request.0, ptr::null_mut()).map_err(|_| "offline")?;
            let mut status = 0u32;
            let mut size = size_of_val(&status) as u32;
            WinHttpQueryHeaders(
                request.0,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                PCWSTR::null(),
                Some(ptr::from_mut(&mut status).cast()),
                &mut size,
                ptr::null_mut(),
            )
            .map_err(|_| "failed")?;
            if host == API && matches!(status, 401 | 403 | 404) {
                return Err("auth");
            }
            if status == 429 || status >= 500 {
                return Err("offline");
            }
            Ok(Self {
                request,
                _connection: connection,
                _session: session,
                status,
            })
        }
    }

    fn location(&self) -> Result<String> {
        let mut buf = vec![0u16; 8192];
        let mut size = size_of_val(buf.as_slice()) as u32;
        unsafe {
            WinHttpQueryHeaders(
                self.request.0,
                WINHTTP_QUERY_LOCATION,
                PCWSTR::null(),
                Some(buf.as_mut_ptr().cast()),
                &mut size,
                ptr::null_mut(),
            )
            .map_err(|_| "failed")?;
        }
        String::from_utf16(&buf[..(size / 2) as usize]).map_err(|_| "failed")
    }

    fn read(
        &self,
        sink: &mut dyn Write,
        expected: Option<u64>,
        progress: &mut dyn FnMut(u8),
    ) -> Result<()> {
        if self.status != 200 {
            return Err("failed");
        }
        let mut buf = vec![0u8; 64 * 1024];
        let mut total = 0u64;
        let mut last = 0;
        let limit = expected.unwrap_or(META_LIMIT);
        let deadline =
            Instant::now() + Duration::from_secs(if expected.is_some() { 1800 } else { 60 });
        loop {
            if Instant::now() > deadline {
                return Err("offline");
            }
            let mut n = 0;
            unsafe {
                WinHttpReadData(
                    self.request.0,
                    buf.as_mut_ptr().cast(),
                    buf.len() as u32,
                    &mut n,
                )
                .map_err(|_| "offline")?;
            }
            if n == 0 {
                break;
            }
            total += u64::from(n);
            if total > limit {
                return Err("failed");
            }
            sink.write_all(&buf[..n as usize]).map_err(|_| "blocked")?;
            let percent = (total * 100 / limit) as u8;
            if percent != last {
                progress(percent);
                last = percent;
            }
        }
        if expected.is_some_and(|size| size != total) {
            return Err("failed");
        }
        sink.flush().map_err(|_| "blocked")
    }
}

pub fn latest(token: Option<&str>) -> Result<serde_json::Value> {
    let request = Response::get(API, &format!("{RELEASES}/latest"), false, token)?;
    let mut body = Vec::new();
    request.read(&mut body, None, &mut |_| {})?;
    serde_json::from_slice(&body).map_err(|_| "failed")
}

pub fn download(
    token: Option<&str>,
    asset_id: u64,
    expected_size: u64,
    sink: &mut dyn Write,
    progress: &mut dyn FnMut(u8),
) -> Result<()> {
    if asset_id == 0 || !(1..=ASSET_LIMIT).contains(&expected_size) {
        return Err("failed");
    }
    let mut response = Response::get(API, &format!("{RELEASES}/assets/{asset_id}"), true, token)?;
    // Only a release asset can redirect, and only once. The new session
    // receives just the signed path, never the user's GitHub token.
    if response.status == 302 {
        let url = response.location()?;
        let (host, path) = asset_location(&url)?;
        response = Response::get(host, path, true, None)?;
    }
    response.read(sink, Some(expected_size), progress)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn signed_asset_path_is_preserved() {
        assert_eq!(
            asset_location("https://release-assets.githubusercontent.com/a/b?s=x%3D&d=a+b"),
            Ok(("release-assets.githubusercontent.com", "/a/b?s=x%3D&d=a+b"))
        );
        for url in [
            "http://release-assets.githubusercontent.com/a",
            "https://release-assets.githubusercontent.com@evil.invalid/a",
            "https://release-assets.githubusercontent.com.evil.invalid/a",
            "https://release-assets.githubusercontent.com//bad",
            "https://release-assets.githubusercontent.com/a\\b",
            "https://release-assets.githubusercontent.com/a\r\nX: bad",
            "https://api.github.com/a",
        ] {
            assert_eq!(asset_location(url), Err("failed"));
        }
    }
    #[test]
    fn authorization_is_scoped() {
        assert!(headers(API, true, Some("gh_test")).is_ok());
        assert!(headers(API, false, Some("anything\r\nOther: header")).is_err());
        assert!(
            headers(
                "release-assets.githubusercontent.com",
                true,
                Some("gh_test")
            )
            .is_err()
        );
    }
    #[test]
    fn reject_unbounded_asset_without_request() {
        for (id, len) in [(1, 0), (0, 500), (1, ASSET_LIMIT + 1)] {
            assert_eq!(
                download(None, id, len, &mut Vec::new(), &mut |_| {}),
                Err("failed")
            );
        }
    }
}
