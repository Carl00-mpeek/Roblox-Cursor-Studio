//! WinHTTP üzerine çok küçük bir HTTPS GET istemcisi. TLS, vekil sunucu ve sertifika
//! doğrulaması işletim sistemine bırakılır; ek (C derleyicisi isteyen) bağımlılık gerekmez.

use std::ffi::c_void;

use rbxcs_core::{Error, Result};
use windows_sys::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable, WinHttpQueryHeaders,
    WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetOption, WinHttpSetTimeouts,
    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE, WINHTTP_OPTION_REDIRECT_POLICY,
    WINHTTP_OPTION_REDIRECT_POLICY_NEVER, WINHTTP_QUERY_CONTENT_LENGTH, WINHTTP_QUERY_FLAG_NUMBER,
    WINHTTP_QUERY_LOCATION, WINHTTP_QUERY_STATUS_CODE,
};

use crate::win32::wide;

struct Handle(*mut c_void);

impl Drop for Handle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                WinHttpCloseHandle(self.0);
            }
        }
    }
}

unsafe impl Send for Handle {}

/// Ayrıştırılmış https adresi.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Url {
    pub scheme: String,
    pub host: String,
    pub port: u16,
    /// Yol + sorgu ("/a/b?x=1"); parça (#) atılır.
    pub path_and_query: String,
    /// Yalnızca yol ("/a/b").
    pub path: String,
}

impl Url {
    pub fn parse(raw: &str) -> Option<Url> {
        let raw = raw.trim();
        let (scheme, rest) = raw.split_once("://")?;
        let scheme = scheme.to_ascii_lowercase();
        if scheme != "https" && scheme != "http" {
            return None;
        }
        let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        let authority = &rest[..end];
        let authority = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
        let (host, port) = match authority.rsplit_once(':') {
            Some((h, p)) if !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()) => (h, p.parse().ok()?),
            _ => (authority, if scheme == "https" { 443 } else { 80 }),
        };
        if host.is_empty() {
            return None;
        }
        let mut pq = &rest[end..];
        if let Some(i) = pq.find('#') {
            pq = &pq[..i];
        }
        let pq = if pq.is_empty() || pq.starts_with('?') { format!("/{pq}") } else { pq.to_string() };
        let path = pq.split('?').next().unwrap_or("/").to_string();
        Some(Url { scheme, host: host.to_ascii_lowercase(), port, path_and_query: pq, path })
    }

    /// `new Uri(base, location)` karşılığı: mutlak, şemasız (//) ya da göreli adresi çözer.
    pub fn join(&self, location: &str) -> String {
        let loc = location.trim();
        if loc.contains("://") {
            return loc.to_string();
        }
        if let Some(r) = loc.strip_prefix("//") {
            return format!("{}://{r}", self.scheme);
        }
        let origin = if (self.scheme == "https" && self.port == 443) || (self.scheme == "http" && self.port == 80) {
            format!("{}://{}", self.scheme, self.host)
        } else {
            format!("{}://{}:{}", self.scheme, self.host, self.port)
        };
        if loc.starts_with('/') {
            return format!("{origin}{loc}");
        }
        let dir = self.path.rsplit_once('/').map_or("", |(d, _)| d);
        format!("{origin}{dir}/{loc}")
    }
}

pub struct Response {
    req: Handle,
    _conn: Handle,
    _session: Handle,
    pub status: u32,
    pub location: Option<String>,
    pub content_length: Option<u64>,
}

pub struct Request<'a> {
    pub url: &'a str,
    pub headers: &'a [(&'a str, &'a str)],
    pub follow_redirects: bool,
    pub timeout_ms: i32,
}

/// HTTPS GET isteği gönderir ve yanıt başlıklarını okur (gövde `Response::read` ile akıtılır).
pub fn get(r: &Request) -> Result<Response> {
    let url = Url::parse(r.url).ok_or_else(|| Error::new(format!("Geçersiz adres: {}", r.url)))?;
    if url.scheme != "https" {
        return Err(Error::new("Yalnızca HTTPS desteklenir."));
    }
    let ua = r.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case("user-agent")).map_or("RBX-Cursor-Studio", |(_, v)| v);
    unsafe {
        let ua_w = wide(ua);
        let session = Handle(WinHttpOpen(ua_w.as_ptr(), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, std::ptr::null(), std::ptr::null(), 0));
        if session.0.is_null() {
            return Err(last("WinHttpOpen"));
        }
        let t = r.timeout_ms;
        WinHttpSetTimeouts(session.0, t, t, t, t);
        let host = wide(&url.host);
        let conn = Handle(WinHttpConnect(session.0, host.as_ptr(), url.port, 0));
        if conn.0.is_null() {
            return Err(last("WinHttpConnect"));
        }
        let verb = wide("GET");
        let path = wide(&url.path_and_query);
        let req = Handle(WinHttpOpenRequest(
            conn.0,
            verb.as_ptr(),
            path.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        ));
        if req.0.is_null() {
            return Err(last("WinHttpOpenRequest"));
        }
        if !r.follow_redirects {
            let policy: u32 = WINHTTP_OPTION_REDIRECT_POLICY_NEVER;
            WinHttpSetOption(req.0, WINHTTP_OPTION_REDIRECT_POLICY, &policy as *const u32 as *const c_void, 4);
        }
        let header_text: String = r
            .headers
            .iter()
            .filter(|(k, _)| !k.eq_ignore_ascii_case("user-agent"))
            .map(|(k, v)| format!("{k}: {v}\r\n"))
            .collect();
        let hw = wide(&header_text);
        let (hp, hl) = if header_text.is_empty() { (std::ptr::null(), 0) } else { (hw.as_ptr(), u32::MAX) };
        if WinHttpSendRequest(req.0, hp, hl, std::ptr::null(), 0, 0, 0) == 0 {
            return Err(last("WinHttpSendRequest"));
        }
        if WinHttpReceiveResponse(req.0, std::ptr::null_mut()) == 0 {
            return Err(last("WinHttpReceiveResponse"));
        }
        let status = query_number(req.0, WINHTTP_QUERY_STATUS_CODE).unwrap_or(0);
        let location = query_string(req.0, WINHTTP_QUERY_LOCATION);
        let content_length = query_string(req.0, WINHTTP_QUERY_CONTENT_LENGTH).and_then(|s| s.trim().parse().ok());
        Ok(Response { req, _conn: conn, _session: session, status, location, content_length })
    }
}

fn last(what: &str) -> Error {
    Error::new(format!("{what}: {}", std::io::Error::last_os_error()))
}

unsafe fn query_number(req: *mut c_void, info: u32) -> Option<u32> {
    let mut v = 0u32;
    let mut size = 4u32;
    (WinHttpQueryHeaders(req, info | WINHTTP_QUERY_FLAG_NUMBER, std::ptr::null(), &mut v as *mut u32 as *mut c_void, &mut size, std::ptr::null_mut()) != 0)
        .then_some(v)
}

unsafe fn query_string(req: *mut c_void, info: u32) -> Option<String> {
    let mut buf = vec![0u16; 2048];
    let mut size = (buf.len() * 2) as u32;
    if WinHttpQueryHeaders(req, info, std::ptr::null(), buf.as_mut_ptr() as *mut c_void, &mut size, std::ptr::null_mut()) == 0 {
        return None;
    }
    buf.truncate(size as usize / 2);
    Some(String::from_utf16_lossy(&buf))
}

impl Response {
    /// Gövdeden en fazla `buf.len()` bayt okur; 0 = bitti.
    pub fn read(&mut self, buf: &mut [u8]) -> Result<usize> {
        unsafe {
            let mut avail = 0u32;
            if WinHttpQueryDataAvailable(self.req.0, &mut avail) == 0 {
                return Err(last("WinHttpQueryDataAvailable"));
            }
            if avail == 0 {
                return Ok(0);
            }
            let want = (avail as usize).min(buf.len()) as u32;
            let mut got = 0u32;
            if WinHttpReadData(self.req.0, buf.as_mut_ptr() as *mut c_void, want, &mut got) == 0 {
                return Err(last("WinHttpReadData"));
            }
            Ok(got as usize)
        }
    }

    pub fn read_to_string(&mut self, limit: usize) -> Result<String> {
        let mut out = Vec::new();
        let mut buf = vec![0u8; 16384];
        loop {
            let n = self.read(&mut buf)?;
            if n == 0 {
                break;
            }
            out.extend_from_slice(&buf[..n]);
            if out.len() > limit {
                return Err(Error::new("Yanıt çok büyük."));
            }
        }
        Ok(String::from_utf8_lossy(&out).into_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_joins_urls() {
        let u = Url::parse("https://GitHub.com:443/owner/repo/releases/download/v1/a.exe?x=1#f").unwrap();
        assert_eq!(u.host, "github.com");
        assert_eq!(u.port, 443);
        assert_eq!(u.path, "/owner/repo/releases/download/v1/a.exe");
        assert_eq!(u.path_and_query, "/owner/repo/releases/download/v1/a.exe?x=1");
        assert_eq!(Url::parse("https://example.com").unwrap().path, "/");
        assert_eq!(Url::parse("https://user@evil.com@x.org/p").unwrap().host, "x.org");
        assert!(Url::parse("ftp://x/y").is_none());
        assert_eq!(u.join("https://objects.githubusercontent.com/z"), "https://objects.githubusercontent.com/z");
        assert_eq!(u.join("/a/b"), "https://github.com/a/b");
        assert_eq!(u.join("//h.org/p"), "https://h.org/p");
        assert_eq!(u.join("c.exe"), "https://github.com/owner/repo/releases/download/v1/c.exe");
    }
}
