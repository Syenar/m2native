//! The real fetchers (WinHTTP on Windows, curl elsewhere, and curl on Windows when it
//! is installed) against a small HTTP/1.1 server on 127.0.0.1.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use m2_launch::http::{CurlFetch, Fetch, HttpFetch};

struct Server {
    port: u16,
    requests: Arc<Mutex<Vec<String>>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn response(status: &str, headers: &[(&str, String)], body: &[u8]) -> Vec<u8> {
    let mut r = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n", body.len());
    for (k, v) in headers {
        r.push_str(&format!("{k}: {v}\r\n"));
    }
    r.push_str("\r\n");
    let mut r = r.into_bytes();
    r.extend_from_slice(body);
    r
}

fn chunked(parts: &[&[u8]]) -> Vec<u8> {
    let mut r = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n".to_vec();
    for p in parts {
        r.extend_from_slice(format!("{:x}\r\n", p.len()).as_bytes());
        r.extend_from_slice(p);
        r.extend_from_slice(b"\r\n");
    }
    r.extend_from_slice(b"0\r\n\r\n");
    r
}

fn handle(mut s: TcpStream, port: u16, log: &Mutex<Vec<String>>) {
    let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
    let mut head = Vec::new();
    let mut buf = [0u8; 4096];
    while !head.windows(4).any(|w| w == b"\r\n\r\n") {
        match s.read(&mut buf) {
            Ok(0) | Err(_) => return,
            Ok(n) => head.extend_from_slice(&buf[..n]),
        }
        if head.len() > 64 << 10 {
            return;
        }
    }
    let head = String::from_utf8_lossy(&head).into_owned();
    log.lock().unwrap().push(head.clone());
    let path = head.split_whitespace().nth(1).unwrap_or("/").to_string();
    let base = format!("http://127.0.0.1:{port}");
    let big = vec![b'x'; 5000];
    let resp = match path.as_str() {
        "/ok" => response("200 OK", &[], b"hello world"),
        "/redirect" => response("302 Found", &[("Location", format!("{base}/ok"))], b""),
        "/redirect-relative" => response("301 Moved Permanently", &[("Location", "/ok".to_string())], b""),
        "/loop" => response("302 Found", &[("Location", format!("{base}/loop"))], b""),
        "/missing" => response("404 Not Found", &[("Content-Type", "application/json".to_string())], br#"{"message":"Not Found"}"#),
        "/big" => response("200 OK", &[], &big),
        "/chunked" => chunked(&[b"hello", b" ", b"world"]),
        "/big-chunked" => chunked(&[&big[..2000], &big[..2000], &big[..1000]]),
        "/empty" => response("204 No Content", &[], b""),
        "/cut" => b"HTTP/1.1 200 OK\r\nContent-Length: 1000\r\nConnection: close\r\n\r\nonly a little".to_vec(),
        _ => response("404 Not Found", &[], b"no route"),
    };
    let _ = s.write_all(&resp);
    let _ = s.flush();
    let _ = s.shutdown(std::net::Shutdown::Write);
    // Let the client read everything before the socket closes.
    let _ = s.read(&mut buf);
}

fn serve() -> Server {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    l.set_nonblocking(true).unwrap();
    let requests = Arc::new(Mutex::new(Vec::new()));
    let stop = Arc::new(AtomicBool::new(false));
    let (r, st) = (requests.clone(), stop.clone());
    let thread = std::thread::spawn(move || {
        let start = Instant::now();
        while !st.load(Ordering::SeqCst) && start.elapsed() < Duration::from_secs(120) {
            match l.accept() {
                Ok((s, _)) => {
                    let _ = s.set_nonblocking(false);
                    let r = r.clone();
                    std::thread::spawn(move || handle(s, port, &r));
                }
                Err(_) => std::thread::sleep(Duration::from_millis(5)),
            }
        }
    });
    Server { port, requests, stop, thread: Some(thread) }
}

fn exercise(f: &dyn Fetch, what: &str) {
    let srv = serve();
    let base = format!("http://127.0.0.1:{}", srv.port);
    let get = |p: &str, max: usize| f.get(&format!("{base}{p}"), max);

    assert_eq!(get("/ok", 1000).unwrap(), (200, b"hello world".to_vec()), "{what}");
    assert_eq!(get("/redirect", 1000).unwrap(), (200, b"hello world".to_vec()), "{what}");
    assert_eq!(get("/redirect-relative", 1000).unwrap(), (200, b"hello world".to_vec()), "{what}");
    let (status, body) = get("/missing", 1000).unwrap();
    assert_eq!((status, body.as_slice()), (404, br#"{"message":"Not Found"}"#.as_slice()), "{what}");
    assert_eq!(get("/empty", 1000).unwrap(), (204, Vec::new()), "{what}");
    assert_eq!(get("/chunked", 1000).unwrap().1, b"hello world", "{what}");
    // Size limits, with and without Content-Length.
    assert_eq!(get("/big", 5000).unwrap().1.len(), 5000, "{what}");
    let e = get("/big", 4999).unwrap_err();
    assert!(e.contains("larger than 4999"), "{what}: {e}");
    let e = get("/big-chunked", 1000).unwrap_err();
    assert!(e.contains("larger than 1000"), "{what}: {e}");
    // Endless redirects end.
    assert!(get("/loop", 1000).is_err(), "{what}");
    // A cut-off body is an error or at least not the announced size.
    match get("/cut", 5000) {
        Ok((_, b)) => assert!(b.len() < 1000, "{what}"),
        Err(e) => assert!(!e.is_empty()),
    }

    let reqs = srv.requests.lock().unwrap().clone();
    let first = reqs.iter().find(|r| r.starts_with("GET /ok ")).expect("the request was seen");
    let has = |h: &str| first.lines().any(|l| l.trim().eq_ignore_ascii_case(h));
    assert!(has(&format!("User-Agent: m2native/{}", m2_launch::VERSION)), "{what}: {first}");
    assert!(has("Accept: application/vnd.github+json"), "{what}: {first}");
    assert!(first.contains(" HTTP/1.1\r\n"), "{what}: {first}");

    // Nothing is listening.
    let port = {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        l.local_addr().unwrap().port()
    };
    assert!(f.get(&format!("http://127.0.0.1:{port}/"), 10).is_err(), "{what}");
    // Refused before connecting: plain http elsewhere, other schemes.
    for bad in ["http://example.com/", "ftp://127.0.0.1/", "file:///etc/passwd", "http://127.0.0.1:0/"] {
        assert!(f.get(bad, 10).is_err(), "{what}: {bad}");
    }
}

#[test]
fn platform_fetcher_against_a_local_server() {
    exercise(&HttpFetch, "platform fetcher");
}

#[test]
fn curl_against_a_local_server() {
    let curl = CurlFetch::default();
    let mut probe = std::process::Command::new(&curl.program);
    #[cfg(windows)]
    {
        // No console window, as for the fetcher's own curl.
        use std::os::windows::process::CommandExt;
        probe.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let runs = probe
        .arg("--version")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    if !runs {
        eprintln!("curl is not installed; skipping");
        return;
    }
    exercise(&curl, "curl");
}

/// Reads the real release list from GitHub (needs the internet).
#[test]
#[ignore]
fn live_github_release_list() {
    let (status, body) = HttpFetch.get(m2_launch::update::RELEASES_URL, 8 << 20).unwrap();
    assert_eq!(status, 200, "{}", String::from_utf8_lossy(&body));
    let sel = m2_launch::update::select_release(
        &String::from_utf8_lossy(&body),
        &m2_launch::update::Version::parse("0.0.0").unwrap(),
        true,
        m2_launch::TARGET,
    )
    .unwrap();
    eprintln!("newest release for {}: {:?}", m2_launch::TARGET, sel.release.map(|r| r.tag));
}
