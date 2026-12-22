//! Small helpers shared by the protocol modules: randomness, hashing, logging and
//! a bounds-checked big-endian reader.

use sha2::{Digest, Sha256};
use std::net::{Ipv4Addr, SocketAddrV4};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

/// SHA-256 over the concatenation of `parts` (m2online's `signal::sha`).
pub fn sha(parts: &[&[u8]]) -> [u8; 32] {
    let mut h = Sha256::new();
    for p in parts {
        h.update(p);
    }
    h.finalize().into()
}

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

static FALLBACK_CTR: AtomicU64 = AtomicU64::new(0);

/// Fill `buf` with random bytes from the OS. If the OS source fails (it should not),
/// fall back to m2online's scheme: hashes of the time, a counter and the process id,
/// which are unique, though not unpredictable.
pub fn fill_random(buf: &mut [u8]) {
    if getrandom::fill(buf).is_ok() {
        return;
    }
    for chunk in buf.chunks_mut(32) {
        let t = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
        let c = FALLBACK_CTR.fetch_add(1, Ordering::Relaxed);
        let local = &c as *const u64 as usize;
        let h = sha(&[&t.to_le_bytes(), &c.to_le_bytes(), &std::process::id().to_le_bytes(), &local.to_le_bytes()]);
        chunk.copy_from_slice(&h[..chunk.len()]);
    }
}

pub fn random_u64() -> u64 {
    let mut b = [0u8; 8];
    fill_random(&mut b);
    u64::from_le_bytes(b)
}

pub fn random_u32() -> u32 {
    let mut b = [0u8; 4];
    fill_random(&mut b);
    u32::from_le_bytes(b)
}

/// Seconds since the Unix epoch.
pub fn unix_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Where the transport writes what it is doing (the m2online hook wrote to
/// `m2online.log`; here the application decides).
pub type Logger = Arc<dyn Fn(&str) + Send + Sync>;

/// A logger that drops everything.
pub fn no_log() -> Logger {
    Arc::new(|_| {})
}

/// A logger that prints to stderr with a prefix.
pub fn stderr_log(prefix: &'static str) -> Logger {
    Arc::new(move |m| eprintln!("{prefix}{m}"))
}

/// Truncate `s` to at most `max` bytes without splitting a UTF-8 character.
pub fn truncate_utf8(s: &str, max: usize) -> &str {
    if s.len() <= max {
        return s;
    }
    let mut end = max;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

/// Append a string as a u8 length and at most 32 bytes (m2online's `put_str`).
pub fn put_str8(out: &mut Vec<u8>, s: &str) {
    put_str_max(out, s, 32)
}

/// Append a string as a u8 length and at most `max` (<= 255) bytes.
pub fn put_str_max(out: &mut Vec<u8>, s: &str, max: usize) {
    let b = truncate_utf8(s, max.min(255)).as_bytes();
    out.push(b.len() as u8);
    out.extend_from_slice(b);
}

pub fn put_addr(out: &mut Vec<u8>, a: SocketAddrV4) {
    out.extend_from_slice(&a.ip().octets());
    out.extend_from_slice(&a.port().to_be_bytes());
}

/// Bounds-checked big-endian reader. Every getter returns `None` past the end.
pub struct Rd<'a>(pub &'a [u8]);

impl<'a> Rd<'a> {
    pub fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        if self.0.len() < n {
            return None;
        }
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        Some(a)
    }
    pub fn u8(&mut self) -> Option<u8> {
        self.take(1).map(|b| b[0])
    }
    pub fn u16(&mut self) -> Option<u16> {
        self.take(2).map(|b| u16::from_be_bytes([b[0], b[1]]))
    }
    pub fn u32(&mut self) -> Option<u32> {
        self.take(4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }
    pub fn u64(&mut self) -> Option<u64> {
        self.take(8).map(|b| u64::from_be_bytes(b.try_into().unwrap()))
    }
    pub fn addr(&mut self) -> Option<SocketAddrV4> {
        let b = self.take(6)?;
        Some(SocketAddrV4::new(Ipv4Addr::new(b[0], b[1], b[2], b[3]), u16::from_be_bytes([b[4], b[5]])))
    }
    /// A u8-length-prefixed string (lossy UTF-8, as m2online reads names).
    pub fn str8(&mut self) -> Option<String> {
        let n = self.u8()? as usize;
        Some(String::from_utf8_lossy(self.take(n)?).into_owned())
    }
    /// A u32-length-prefixed byte string of at most `max` bytes.
    pub fn bytes32(&mut self, max: usize) -> Option<&'a [u8]> {
        let n = self.u32()? as usize;
        if n > max {
            return None;
        }
        self.take(n)
    }
    pub fn rest(&mut self) -> &'a [u8] {
        std::mem::take(&mut self.0)
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncation_keeps_characters_whole() {
        assert_eq!(truncate_utf8("abc", 32), "abc");
        let s = "ééééééééééééééééé"; // 17 two-byte characters
        let t = truncate_utf8(s, 32);
        assert_eq!(t.len(), 32);
        let s = format!("a{s}");
        let t = truncate_utf8(&s, 32);
        assert_eq!(t.len(), 31);
        assert!(t.starts_with('a'));
    }

    #[test]
    fn reader_stops_at_the_end() {
        let mut r = Rd(&[1, 0, 2, 3]);
        assert_eq!(r.u8(), Some(1));
        assert_eq!(r.u16(), Some(2));
        assert_eq!(r.u16(), None);
        assert_eq!(r.u8(), Some(3));
        assert!(r.is_empty());
        let mut r = Rd(&[5, b'a']);
        assert_eq!(r.str8(), None);
    }

    #[test]
    fn random_values_differ() {
        assert_ne!(random_u64(), random_u64());
    }
}
