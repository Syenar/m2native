//! HTTPS GET for the updater: WinHTTP on Windows (no extra DLLs or programs), the
//! `curl` program on macOS and Linux (no TLS library to build or ship).
//!
//! Only `https://` URLs are fetched, plus `http://` to this computer (127.0.0.1,
//! localhost, [::1]) so tests can run a local server. Requests carry
//! `User-Agent: m2native/<version>` (GitHub's API requires one) and
//! `Accept: application/vnd.github+json`, follow redirects (never from https to http),
//! and give up on a stalled connection after about 30 seconds.

use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use crate::VERSION_TAG;

/// Something that can GET a URL.
pub trait Fetch {
    /// GET `url`, following redirects. Returns the final status code and the body;
    /// fails if the body is larger than `max_bytes`.
    fn get(&self, url: &str, max_bytes: usize) -> Result<(u16, Vec<u8>), String>;
}

impl<T: Fetch + ?Sized> Fetch for &T {
    fn get(&self, url: &str, max_bytes: usize) -> Result<(u16, Vec<u8>), String> {
        (**self).get(url, max_bytes)
    }
}

impl<T: Fetch + ?Sized> Fetch for Box<T> {
    fn get(&self, url: &str, max_bytes: usize) -> Result<(u16, Vec<u8>), String> {
        (**self).get(url, max_bytes)
    }
}

/// A URL split into what a request needs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Url {
    pub https: bool,
    /// Lowercased; an IPv6 address without its brackets.
    pub host: String,
    pub port: u16,
    /// Path and query, starting with `/`; no fragment.
    pub path: String,
}

/// 127.0.0.1, localhost or ::1.
pub fn is_loopback(host: &str) -> bool {
    let h = host.trim_start_matches('[').trim_end_matches(']');
    h == "127.0.0.1" || h == "::1" || h.eq_ignore_ascii_case("localhost")
}

fn strip_prefix_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    (s.len() >= prefix.len() && s.as_bytes()[..prefix.len()].eq_ignore_ascii_case(prefix.as_bytes())).then(|| &s[prefix.len()..])
}

/// Check and split a URL. Only `https://`, or `http://` to a loopback host; no user
/// names, spaces or control characters.
pub fn parse_url(url: &str) -> Result<Url, String> {
    if url.len() > 8192 {
        return Err("URL is too long".into());
    }
    if url.bytes().any(|b| b <= b' ' || b == 0x7f) {
        return Err(format!("URL contains spaces or control characters: {url:?}"));
    }
    let (https, rest) = if let Some(r) = strip_prefix_ci(url, "https://") {
        (true, r)
    } else if let Some(r) = strip_prefix_ci(url, "http://") {
        (false, r)
    } else {
        return Err(format!("only https:// URLs are allowed, not {url}"));
    };
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, tail) = rest.split_at(end);
    if authority.contains('@') {
        return Err("URLs with a user name are not allowed".into());
    }
    let (host, port) = if let Some(r) = authority.strip_prefix('[') {
        let close = r.find(']').ok_or("bad IPv6 address in URL")?;
        let after = &r[close + 1..];
        let port = match after {
            "" => None,
            p => Some(p.strip_prefix(':').ok_or("bad port in URL")?),
        };
        let h = &r[..close];
        if h.is_empty() || !h.bytes().all(|b| b.is_ascii_hexdigit() || b == b':' || b == b'.') {
            return Err("bad IPv6 address in URL".into());
        }
        (h.to_ascii_lowercase(), port)
    } else {
        let (h, p) = match authority.rsplit_once(':') {
            Some((h, p)) => (h, Some(p)),
            None => (authority, None),
        };
        if h.is_empty() || !h.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-' || b == b'_') {
            return Err(format!("bad host in URL {url}"));
        }
        (h.to_ascii_lowercase(), p)
    };
    let port = match port {
        None | Some("") => {
            if https {
                443
            } else {
                80
            }
        }
        Some(p) => match p.parse::<u16>() {
            Ok(n) if n > 0 && p.bytes().all(|b| b.is_ascii_digit()) => n,
            _ => return Err(format!("bad port in URL {url}")),
        },
    };
    let tail = tail.split('#').next().unwrap_or("");
    let path = if tail.is_empty() {
        "/".to_string()
    } else if tail.starts_with('?') {
        format!("/{tail}")
    } else {
        tail.to_string()
    };
    if !https && !is_loopback(&host) {
        return Err(format!("plain http:// is only allowed to this computer, not {url}"));
    }
    Ok(Url { https, host, port, path })
}

/// The platform's fetcher: WinHTTP on Windows, curl elsewhere.
#[derive(Clone, Copy, Debug, Default)]
pub struct HttpFetch;

impl Fetch for HttpFetch {
    fn get(&self, url: &str, max_bytes: usize) -> Result<(u16, Vec<u8>), String> {
        #[cfg(windows)]
        {
            WinHttpFetch.get(url, max_bytes)
        }
        #[cfg(not(windows))]
        {
            CurlFetch::default().get(url, max_bytes)
        }
    }
}

/// Fetching through the `curl` program (any platform; the default off Windows).
#[derive(Clone, Debug)]
pub struct CurlFetch {
    /// The program to run.
    pub program: PathBuf,
}

impl Default for CurlFetch {
    fn default() -> Self {
        CurlFetch { program: PathBuf::from("curl") }
    }
}

fn curl_error(code: Option<i32>) -> &'static str {
    match code {
        Some(1) => "protocol not allowed",
        Some(5) => "could not resolve the proxy",
        Some(6) => "could not resolve the host name (offline?)",
        Some(7) => "could not connect",
        Some(18) => "transfer cut short",
        Some(22) => "HTTP error",
        Some(28) => "timed out",
        Some(35) => "TLS handshake failed",
        Some(47) => "too many redirects",
        Some(52) => "empty reply from server",
        Some(56) => "connection reset",
        Some(51) | Some(60) => "TLS certificate problem",
        Some(63) => "file too large",
        None => "killed",
        _ => "error",
    }
}

impl Fetch for CurlFetch {
    fn get(&self, url: &str, max_bytes: usize) -> Result<(u16, Vec<u8>), String> {
        let u = parse_url(url)?;
        let loopback = is_loopback(&u.host);
        let proto = if u.https && !loopback { "=https" } else { "=http,https" };
        let mut cmd = Command::new(&self.program);
        // -q first: don't read ~/.curlrc, whose options could change the output.
        cmd.arg("-q")
            .args(["--silent", "--show-error", "--location", "--max-redirs", "10"])
            .args(["--proto", proto, "--proto-redir", proto])
            .args(["--connect-timeout", "10", "--speed-time", "30", "--speed-limit", "1"])
            .arg("--max-filesize")
            .arg(max_bytes.to_string())
            .arg("--user-agent")
            .arg(VERSION_TAG)
            .args(["--header", "Accept: application/vnd.github+json"])
            .args(["--output", "-", "--write-out", "\\n%{http_code}"]);
        if loopback {
            cmd.args(["--noproxy", "*"]);
        }
        cmd.arg("--url").arg(url);
        cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        #[cfg(windows)]
        {
            // No console window flashing up when run from a program without one.
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = cmd.spawn().map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                "curl is not installed; m2native needs it to download updates (install curl with your package manager)".to_string()
            } else {
                format!("cannot run curl: {e}")
            }
        })?;
        let mut stderr = child.stderr.take().ok_or("no stderr pipe")?;
        let errors = std::thread::spawn(move || {
            let mut s = Vec::new();
            let _ = (&mut stderr).take(64 << 10).read_to_end(&mut s);
            let _ = std::io::copy(&mut stderr, &mut std::io::sink());
            s
        });
        // The body, then "\n" and the 3-digit status code.
        let limit = (max_bytes as u64).saturating_add(4);
        let mut out = Vec::new();
        let mut stdout = child.stdout.take().ok_or("no stdout pipe")?;
        let read = (&mut stdout).take(limit.saturating_add(1)).read_to_end(&mut out);
        let too_large = out.len() as u64 > limit;
        if too_large {
            let _ = child.kill();
        }
        drop(stdout);
        let status = child.wait().map_err(|e| format!("waiting for curl: {e}"))?;
        let err = String::from_utf8_lossy(&errors.join().unwrap_or_default()).trim().to_string();
        if too_large || status.code() == Some(63) {
            return Err(format!("download is larger than {max_bytes} bytes"));
        }
        read.map_err(|e| format!("reading from curl: {e}"))?;
        if !status.success() {
            return Err(format!("curl: {} ({})", if err.is_empty() { curl_error(status.code()) } else { &err }, curl_error(status.code())));
        }
        let nl = out.iter().rposition(|&b| b == b'\n').ok_or("curl gave no status code")?;
        let code: u16 = std::str::from_utf8(&out[nl + 1..]).ok().and_then(|s| s.trim().parse().ok()).ok_or("curl gave no status code")?;
        out.truncate(nl);
        if code == 0 {
            return Err(format!("no response from {}", u.host));
        }
        if out.len() > max_bytes {
            return Err(format!("download is larger than {max_bytes} bytes"));
        }
        Ok((code, out))
    }
}

/// Fetching through WinHTTP (the default on Windows).
#[cfg(windows)]
#[derive(Clone, Copy, Debug, Default)]
pub struct WinHttpFetch;

#[cfg(windows)]
impl Fetch for WinHttpFetch {
    fn get(&self, url: &str, max_bytes: usize) -> Result<(u16, Vec<u8>), String> {
        winhttp::get(&parse_url(url)?, max_bytes)
    }
}

#[cfg(windows)]
mod winhttp {
    //! Ported from m2online's `hook/src/update.rs` (`https_get`), with explicit ports,
    //! plain http to loopback (for tests), error codes, and RAII handles.

    use super::{is_loopback, Url};
    use crate::VERSION_TAG;
    use std::ffi::c_void;
    use std::ptr::{null, null_mut};

    type Hinternet = *mut c_void;

    const ACCESS_NO_PROXY: u32 = 1;
    const ACCESS_AUTOMATIC_PROXY: u32 = 4;
    const ACCESS_DEFAULT_PROXY: u32 = 0;
    const FLAG_SECURE: u32 = 0x0080_0000;
    const QUERY_STATUS_CODE: u32 = 19;
    const QUERY_FLAG_NUMBER: u32 = 0x2000_0000;

    #[link(name = "winhttp")]
    extern "system" {
        fn WinHttpOpen(agent: *const u16, access: u32, proxy: *const u16, bypass: *const u16, flags: u32) -> Hinternet;
        fn WinHttpConnect(session: Hinternet, host: *const u16, port: u16, reserved: u32) -> Hinternet;
        fn WinHttpOpenRequest(
            connect: Hinternet,
            verb: *const u16,
            path: *const u16,
            version: *const u16,
            referrer: *const u16,
            accept: *const *const u16,
            flags: u32,
        ) -> Hinternet;
        fn WinHttpSendRequest(req: Hinternet, headers: *const u16, len: u32, optional: *const c_void, olen: u32, total: u32, ctx: usize) -> i32;
        fn WinHttpReceiveResponse(req: Hinternet, reserved: *mut c_void) -> i32;
        fn WinHttpQueryHeaders(req: Hinternet, level: u32, name: *const u16, buf: *mut c_void, len: *mut u32, index: *mut u32) -> i32;
        fn WinHttpReadData(req: Hinternet, buf: *mut c_void, len: u32, read: *mut u32) -> i32;
        fn WinHttpCloseHandle(h: Hinternet) -> i32;
        fn WinHttpSetTimeouts(h: Hinternet, resolve: i32, connect: i32, send: i32, receive: i32) -> i32;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetLastError() -> u32;
    }

    struct Handle(Hinternet);

    impl Drop for Handle {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: a handle WinHTTP gave us, closed once.
                unsafe {
                    WinHttpCloseHandle(self.0);
                }
            }
        }
    }

    fn w(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn last_error(what: &str) -> String {
        // SAFETY: no arguments.
        let code = unsafe { GetLastError() };
        let why = match code {
            12002 => "timed out",
            12005 | 12006 => "bad URL",
            12007 => "could not resolve the host name (offline?)",
            12029 => "could not connect",
            12030 => "connection closed",
            12152 => "invalid response from server",
            12156 => "redirect failed (too many, or https to http)",
            12157 | 12175 => "TLS failed",
            12037..=12045 | 12169 => "TLS certificate problem",
            _ => "error",
        };
        format!("{what} failed: {why} (WinHTTP error {code})")
    }

    pub fn get(u: &Url, max: usize) -> Result<(u16, Vec<u8>), String> {
        let agent = w(VERSION_TAG);
        // SAFETY: all strings are NUL-terminated UTF-16 that outlive the calls; handles
        // are checked for null and closed by `Handle` in reverse order of creation.
        unsafe {
            let direct = is_loopback(&u.host);
            let mut s = WinHttpOpen(agent.as_ptr(), if direct { ACCESS_NO_PROXY } else { ACCESS_AUTOMATIC_PROXY }, null(), null(), 0);
            if s.is_null() && !direct {
                // Before Windows 8.1 there is no automatic proxy mode.
                s = WinHttpOpen(agent.as_ptr(), ACCESS_DEFAULT_PROXY, null(), null(), 0);
            }
            if s.is_null() {
                return Err(last_error("WinHttpOpen"));
            }
            let session = Handle(s);
            WinHttpSetTimeouts(session.0, 10_000, 10_000, 15_000, 30_000);
            let host = w(&u.host);
            let c = WinHttpConnect(session.0, host.as_ptr(), u.port, 0);
            if c.is_null() {
                return Err(last_error("WinHttpConnect"));
            }
            let connect = Handle(c);
            let verb = w("GET");
            let path = w(&u.path);
            let r = WinHttpOpenRequest(connect.0, verb.as_ptr(), path.as_ptr(), null(), null(), null(), if u.https { FLAG_SECURE } else { 0 });
            if r.is_null() {
                return Err(last_error("WinHttpOpenRequest"));
            }
            let req = Handle(r);
            let headers = w("Accept: application/vnd.github+json\r\n");
            if WinHttpSendRequest(req.0, headers.as_ptr(), u32::MAX, null(), 0, 0, 0) == 0 {
                return Err(last_error("sending the request"));
            }
            if WinHttpReceiveResponse(req.0, null_mut()) == 0 {
                return Err(last_error("receiving the response"));
            }
            let mut status = 0u32;
            let mut len = 4u32;
            if WinHttpQueryHeaders(
                req.0,
                QUERY_STATUS_CODE | QUERY_FLAG_NUMBER,
                null(),
                (&mut status as *mut u32).cast(),
                &mut len,
                null_mut(),
            ) == 0
            {
                return Err(last_error("reading the status code"));
            }
            let mut body = Vec::new();
            let mut chunk = vec![0u8; 64 * 1024];
            loop {
                let mut n = 0u32;
                if WinHttpReadData(req.0, chunk.as_mut_ptr().cast(), chunk.len() as u32, &mut n) == 0 {
                    return Err(last_error("reading the body"));
                }
                if n == 0 {
                    break;
                }
                body.extend_from_slice(&chunk[..n as usize]);
                if body.len() > max {
                    return Err(format!("download is larger than {max} bytes"));
                }
            }
            let status = u16::try_from(status).map_err(|_| format!("odd HTTP status {status}"))?;
            Ok((status, body))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls() {
        let u = parse_url("https://api.github.com/repos/Syenar/m2native/releases?per_page=10").unwrap();
        assert_eq!(u, Url { https: true, host: "api.github.com".into(), port: 443, path: "/repos/Syenar/m2native/releases?per_page=10".into() });
        let u = parse_url("HTTPS://Example.COM:8443?x=1#frag").unwrap();
        assert_eq!((u.host.as_str(), u.port, u.path.as_str()), ("example.com", 8443, "/?x=1"));
        let u = parse_url("http://127.0.0.1:5000/a/b").unwrap();
        assert_eq!((u.https, u.port, u.path.as_str()), (false, 5000, "/a/b"));
        let u = parse_url("http://[::1]:81").unwrap();
        assert_eq!((u.host.as_str(), u.port, u.path.as_str()), ("::1", 81, "/"));
        assert_eq!(parse_url("http://localhost/x").unwrap().port, 80);
        assert_eq!(parse_url("https://h").unwrap().path, "/");
    }

    #[test]
    fn refused_urls() {
        for bad in [
            "http://example.com/x",
            "http://127.0.0.1@evil.example/",
            "https://user:pw@github.com/",
            "ftp://example.com/",
            "file:///etc/passwd",
            "https://github.com/a b",
            "https://github.com/a\r\nX-Injected: 1",
            "https://:443/",
            "https://h:0/",
            "https://h:65536/",
            "https://h:+5/",
            "https://[zz]/",
            "https://[::1/",
            "-https://x/",
            "https://exa mple.com/",
            "http://127.0.0.2/",
        ] {
            assert!(parse_url(bad).is_err(), "{bad}");
        }
        assert!(parse_url(&format!("https://h/{}", "a".repeat(9000))).is_err());
    }

    #[test]
    fn missing_curl_is_explained() {
        let f = CurlFetch { program: PathBuf::from("m2native-no-such-curl-program") };
        let e = f.get("https://example.com/", 10).unwrap_err();
        assert!(e.contains("curl is not installed"), "{e}");
        // Refused before anything runs.
        assert!(f.get("http://example.com/", 10).unwrap_err().contains("only allowed"));
    }
}
