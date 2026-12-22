//! STUN (RFC 5389) Binding requests: how a player learns its public address.
//!
//! The client side is m2online's (`signal::stun_request`, `is_stun_response`,
//! `stun_mapped`): a 20-byte Binding Request, and XOR-MAPPED-ADDRESS (falling back to
//! MAPPED-ADDRESS) read from the Binding Success response, IPv4 only. The request is
//! sent from the same UDP socket the game traffic uses, so the reported address is
//! the one other players can punch towards.
//!
//! [`StunServer`] is new: a tiny responder for tests and LAN setups. The relay
//! (`m2relay`) answers Binding requests too.

use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, ToSocketAddrs, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use crate::util::fill_random;

pub const COOKIE: [u8; 4] = [0x21, 0x12, 0xa4, 0x42];

/// Public STUN servers m2online uses.
pub const PUBLIC_SERVERS: &[&str] = &["stun.l.google.com:19302", "stun1.l.google.com:19302", "stun.cloudflare.com:3478"];

/// A Binding Request with a random transaction id.
pub fn request() -> Vec<u8> {
    let mut v = vec![0x00, 0x01, 0x00, 0x00];
    v.extend_from_slice(&COOKIE);
    let mut tx = [0u8; 12];
    fill_random(&mut tx);
    v.extend_from_slice(&tx);
    v
}

/// Is this a Binding Request (type 0x0001 with the magic cookie)?
pub fn is_request(p: &[u8]) -> bool {
    p.len() >= 20 && p[0] == 0x00 && p[1] == 0x01 && p[4..8] == COOKIE
}

/// Is this a Binding Success response?
pub fn is_response(p: &[u8]) -> bool {
    p.len() >= 20 && p[0] == 0x01 && p[1] == 0x01 && p[4..8] == COOKIE
}

/// The address a Binding Success response reports for us.
pub fn mapped(p: &[u8]) -> Option<SocketAddrV4> {
    if !is_response(p) {
        return None;
    }
    let mut o = 20;
    let mut plain = None;
    while o + 4 <= p.len() {
        let t = u16::from_be_bytes([p[o], p[o + 1]]);
        let l = u16::from_be_bytes([p[o + 2], p[o + 3]]) as usize;
        let v = p.get(o + 4..o + 4 + l)?;
        if l >= 8 && v[1] == 0x01 {
            let port = u16::from_be_bytes([v[2], v[3]]);
            let ip = [v[4], v[5], v[6], v[7]];
            if t == 0x0020 {
                let port = port ^ 0x2112;
                let ip = [ip[0] ^ COOKIE[0], ip[1] ^ COOKIE[1], ip[2] ^ COOKIE[2], ip[3] ^ COOKIE[3]];
                return Some(SocketAddrV4::new(Ipv4Addr::from(ip), port));
            }
            if t == 0x0001 {
                plain = Some(SocketAddrV4::new(Ipv4Addr::from(ip), port));
            }
        }
        o += 4 + ((l + 3) & !3);
    }
    plain
}

/// The Binding Success response to `req` for a client seen at `from`.
pub fn response(req: &[u8], from: SocketAddrV4) -> Option<Vec<u8>> {
    if !is_request(req) {
        return None;
    }
    let mut v = vec![0x01, 0x01, 0x00, 0x0c];
    v.extend_from_slice(&req[4..20]); // cookie and transaction id
    v.extend_from_slice(&[0x00, 0x20, 0x00, 0x08, 0x00, 0x01]);
    v.extend_from_slice(&(from.port() ^ 0x2112).to_be_bytes());
    let ip = from.ip().octets();
    v.extend((0..4).map(|i| ip[i] ^ COOKIE[i]));
    Some(v)
}

/// Resolve `host:port` names to IPv4 addresses (m2online is IPv4-only, and so are
/// its notes).
pub fn resolve_v4(host: &str) -> Option<SocketAddrV4> {
    host.to_socket_addrs().ok()?.find_map(|a| match a {
        SocketAddr::V4(v) => Some(v),
        _ => None,
    })
}

/// A Binding responder on its own thread. Stops when dropped.
pub struct StunServer {
    addr: SocketAddrV4,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl StunServer {
    pub fn start(addr: impl ToSocketAddrs) -> std::io::Result<StunServer> {
        let sock = UdpSocket::bind(addr)?;
        sock.set_read_timeout(Some(Duration::from_millis(100)))?;
        let addr = match sock.local_addr()? {
            SocketAddr::V4(a) => a,
            SocketAddr::V6(_) => return Err(std::io::Error::other("STUN server needs an IPv4 address")),
        };
        let stop = Arc::new(AtomicBool::new(false));
        let st = stop.clone();
        let thread = std::thread::Builder::new().name("stun".into()).spawn(move || {
            let mut buf = [0u8; 1500];
            while !st.load(Ordering::Relaxed) {
                if let Ok((n, SocketAddr::V4(from))) = sock.recv_from(&mut buf) {
                    if let Some(r) = response(&buf[..n], from) {
                        let _ = sock.send_to(&r, from);
                    }
                }
            }
        })?;
        Ok(StunServer { addr, stop, thread: Some(thread) })
    }

    pub fn addr(&self) -> SocketAddrV4 {
        self.addr
    }
}

impl Drop for StunServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xor_mapped_address() {
        // Binding success with XOR-MAPPED-ADDRESS for 203.0.113.5:40000 (m2online's test)
        let mut p = vec![0x01, 0x01, 0x00, 0x0c];
        p.extend_from_slice(&COOKIE);
        p.extend_from_slice(&[0; 12]);
        let port = 40000u16 ^ 0x2112;
        let ip = [203 ^ 0x21, 0x12, 113 ^ 0xa4, 5 ^ 0x42];
        p.extend_from_slice(&[0x00, 0x20, 0x00, 0x08, 0x00, 0x01]);
        p.extend_from_slice(&port.to_be_bytes());
        p.extend_from_slice(&ip);
        assert_eq!(mapped(&p), Some("203.0.113.5:40000".parse().unwrap()));
    }

    #[test]
    fn plain_mapped_address_and_junk() {
        let mut p = vec![0x01, 0x01, 0x00, 0x0c];
        p.extend_from_slice(&COOKIE);
        p.extend_from_slice(&[0; 12]);
        p.extend_from_slice(&[0x00, 0x01, 0x00, 0x08, 0x00, 0x01, 0x13, 0x88, 10, 0, 0, 1]);
        assert_eq!(mapped(&p), Some("10.0.0.1:5000".parse().unwrap()));
        assert!(mapped(&p[..25]).is_none(), "truncated attribute");
        assert!(mapped(b"not stun at all, not stun").is_none());
        assert!(!is_response(&request()));
        assert!(is_request(&request()));
    }

    #[test]
    fn server_answers_with_the_client_address() {
        let srv = StunServer::start("127.0.0.1:0").unwrap();
        let c = UdpSocket::bind("127.0.0.1:0").unwrap();
        c.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let req = request();
        c.send_to(&req, srv.addr()).unwrap();
        let mut buf = [0u8; 200];
        let (n, _) = c.recv_from(&mut buf).unwrap();
        assert_eq!(&buf[8..20], &req[8..20], "transaction id echoed");
        assert_eq!(SocketAddr::V4(mapped(&buf[..n]).unwrap()), c.local_addr().unwrap());
    }
}
