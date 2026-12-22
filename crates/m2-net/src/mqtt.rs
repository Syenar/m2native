//! The few MQTT 3.1.1 packets the bulletin board needs, and a small broker.
//!
//! The codec is m2online's (`hook/src/signal.rs`: `mqtt_connect`, `mqtt_subscribe`,
//! `mqtt_publish`, `mqtt_take`, `mqtt_publish_body`): clean session, keep-alive 60 s,
//! QoS 0 only. [`Broker`] is new: a minimal broker for tests and for LAN parties
//! without internet access (`m2net broker`), so nothing here needs a public broker
//! to be exercised.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

pub const CONNECT: u8 = 0x10;
pub const CONNACK: u8 = 0x20;
pub const PUBLISH: u8 = 0x30;
pub const PUBACK: u8 = 0x40;
pub const SUBSCRIBE: u8 = 0x82;
pub const SUBACK: u8 = 0x90;
pub const UNSUBSCRIBE: u8 = 0xa2;
pub const UNSUBACK: u8 = 0xb0;
pub const PINGREQ: [u8; 2] = [0xc0, 0];
pub const PINGRESP: [u8; 2] = [0xd0, 0];
pub const DISCONNECT: [u8; 2] = [0xe0, 0];

/// Largest packet accepted from the network (the board's notes are under 200 bytes).
pub const MAX_PACKET: usize = 1 << 20;

fn put_str(out: &mut Vec<u8>, s: &[u8]) {
    out.extend_from_slice(&(s.len() as u16).to_be_bytes());
    out.extend_from_slice(s);
}

/// A packet: first byte, remaining length (1 to 4 bytes, 7 bits each), body.
pub fn packet(kind: u8, body: &[u8]) -> Vec<u8> {
    let mut v = vec![kind];
    let mut n = body.len();
    loop {
        let mut b = (n % 128) as u8;
        n /= 128;
        if n > 0 {
            b |= 0x80;
        }
        v.push(b);
        if n == 0 {
            break;
        }
    }
    v.extend_from_slice(body);
    v
}

/// CONNECT for MQTT 3.1.1 with a clean session and a 60 s keep-alive.
pub fn connect(client_id: &str) -> Vec<u8> {
    let mut b = Vec::new();
    put_str(&mut b, b"MQTT");
    b.push(4); // protocol level: 3.1.1
    b.push(0x02); // clean session
    b.extend_from_slice(&60u16.to_be_bytes());
    put_str(&mut b, client_id.as_bytes());
    packet(CONNECT, &b)
}

/// SUBSCRIBE to `topics` at QoS 0. m2online sends one topic with packet id 1.
pub fn subscribe(packet_id: u16, topics: &[&str]) -> Vec<u8> {
    let mut b = packet_id.to_be_bytes().to_vec();
    for t in topics {
        put_str(&mut b, t.as_bytes());
        b.push(0);
    }
    packet(SUBSCRIBE, &b)
}

/// PUBLISH at QoS 0, not retained.
pub fn publish(topic: &str, payload: &[u8]) -> Vec<u8> {
    let mut b = Vec::with_capacity(2 + topic.len() + payload.len());
    put_str(&mut b, topic.as_bytes());
    b.extend_from_slice(payload);
    packet(PUBLISH, &b)
}

/// Split one complete packet off the front of `buf`: (first byte, body). A remaining
/// length longer than 4 bytes means the stream is garbage, and `buf` is cleared.
pub fn take(buf: &mut Vec<u8>) -> Option<(u8, Vec<u8>)> {
    let mut len = 0usize;
    let mut mul = 1usize;
    let mut i = 1;
    loop {
        let b = *buf.get(i)?;
        len += (b & 0x7f) as usize * mul;
        mul *= 128;
        i += 1;
        if b & 0x80 == 0 {
            break;
        }
        if i > 4 {
            buf.clear();
            return None;
        }
    }
    if buf.len() < i + len {
        return None;
    }
    let kind = buf[0];
    let body = buf[i..i + len].to_vec();
    buf.drain(..i + len);
    Some((kind, body))
}

/// The remaining length announced by the packet at the front of `buf`, if its header
/// is complete (used to refuse oversized packets before buffering them).
pub fn announced_len(buf: &[u8]) -> Option<usize> {
    let mut len = 0usize;
    let mut mul = 1usize;
    for i in 1..5 {
        let b = *buf.get(i)?;
        len += (b & 0x7f) as usize * mul;
        mul *= 128;
        if b & 0x80 == 0 {
            return Some(len);
        }
    }
    Some(usize::MAX)
}

/// (topic, payload) of a PUBLISH body.
pub fn publish_body(kind: u8, body: &[u8]) -> Option<(String, &[u8])> {
    if body.len() < 2 {
        return None;
    }
    let tl = u16::from_be_bytes([body[0], body[1]]) as usize;
    let topic = String::from_utf8_lossy(body.get(2..2 + tl)?).into_owned();
    let mut o = 2 + tl;
    if (kind >> 1) & 3 != 0 {
        o += 2; // packet id for QoS > 0
    }
    Some((topic, body.get(o..)?))
}

/// Does an MQTT topic filter (`+` one level, `#` the rest) match a topic?
pub fn topic_matches(filter: &str, topic: &str) -> bool {
    let mut f = filter.split('/');
    let mut t = topic.split('/');
    loop {
        match (f.next(), t.next()) {
            (Some("#"), _) => return true,
            (Some("+"), Some(_)) => {}
            (Some(a), Some(b)) if a == b => {}
            (None, None) => return true,
            _ => return false,
        }
    }
}

// ---------------------------------------------------------------- broker

struct Conn {
    id: u64,
    out: Mutex<TcpStream>,
    subs: Mutex<Vec<String>>,
}

struct Shared {
    conns: Mutex<Vec<Arc<Conn>>>,
    stop: AtomicBool,
    next_id: AtomicU64,
    published: AtomicU64,
}

/// A minimal MQTT 3.1.1 broker: CONNECT, SUBSCRIBE/UNSUBSCRIBE with `+`/`#` filters,
/// QoS 0 PUBLISH fan-out (QoS 1 is acknowledged and delivered as QoS 0), PINGREQ and
/// DISCONNECT. No retained messages, no will, no authentication. Enough for the
/// board and the server browser on a LAN or in tests. Stops when dropped.
pub struct Broker {
    addr: SocketAddr,
    shared: Arc<Shared>,
    accept: Option<JoinHandle<()>>,
}

impl Broker {
    /// Listen on `addr` (for example `127.0.0.1:0` in tests, `0.0.0.0:1883` on a LAN).
    pub fn start(addr: impl ToSocketAddrs) -> std::io::Result<Broker> {
        let listener = TcpListener::bind(addr)?;
        listener.set_nonblocking(true)?;
        let addr = listener.local_addr()?;
        let shared = Arc::new(Shared {
            conns: Mutex::new(Vec::new()),
            stop: AtomicBool::new(false),
            next_id: AtomicU64::new(1),
            published: AtomicU64::new(0),
        });
        let sh = shared.clone();
        let accept = std::thread::Builder::new().name("mqtt-broker".into()).spawn(move || accept_loop(listener, sh))?;
        Ok(Broker { addr, shared, accept: Some(accept) })
    }

    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// Clients currently connected.
    pub fn clients(&self) -> usize {
        self.shared.conns.lock().unwrap().len()
    }

    /// PUBLISH packets received so far.
    pub fn published(&self) -> u64 {
        self.shared.published.load(Ordering::Relaxed)
    }
}

impl Drop for Broker {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        for c in self.shared.conns.lock().unwrap().iter() {
            let _ = c.out.lock().unwrap().shutdown(std::net::Shutdown::Both);
        }
        if let Some(h) = self.accept.take() {
            let _ = h.join();
        }
    }
}

fn accept_loop(listener: TcpListener, sh: Arc<Shared>) {
    while !sh.stop.load(Ordering::Relaxed) {
        match listener.accept() {
            Ok((s, _)) => {
                let sh = sh.clone();
                let _ = std::thread::Builder::new().name("mqtt-client".into()).spawn(move || client_loop(s, sh));
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(10)),
            Err(_) => std::thread::sleep(Duration::from_millis(10)),
        }
    }
}

fn client_loop(s: TcpStream, sh: Arc<Shared>) {
    let _ = s.set_nonblocking(false);
    let _ = s.set_nodelay(true);
    let _ = s.set_read_timeout(Some(Duration::from_millis(200)));
    let _ = s.set_write_timeout(Some(Duration::from_secs(2)));
    let out = match s.try_clone() {
        Ok(o) => o,
        Err(_) => return,
    };
    let conn = Arc::new(Conn { id: sh.next_id.fetch_add(1, Ordering::Relaxed), out: Mutex::new(out), subs: Mutex::new(Vec::new()) });
    let mut s = s;
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    let mut connected = false;
    'outer: while !sh.stop.load(Ordering::Relaxed) {
        match s.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock || e.kind() == std::io::ErrorKind::TimedOut => continue,
            Err(_) => break,
        }
        loop {
            if announced_len(&buf).is_some_and(|l| l > MAX_PACKET) {
                break 'outer;
            }
            let Some((kind, body)) = take(&mut buf) else { break };
            if !connected {
                // The first packet must be CONNECT.
                if kind != CONNECT {
                    break 'outer;
                }
                connected = true;
                sh.conns.lock().unwrap().push(conn.clone());
                if send(&conn, &[CONNACK, 2, 0, 0]).is_err() {
                    break 'outer;
                }
                continue;
            }
            match kind >> 4 {
                3 => {
                    sh.published.fetch_add(1, Ordering::Relaxed);
                    let Some((topic, payload)) = publish_body(kind, &body) else { continue };
                    if (kind >> 1) & 3 == 1 {
                        // QoS 1: acknowledge with the packet id that follows the topic.
                        let at = 2 + u16::from_be_bytes([body[0], body[1]]) as usize;
                        if let Some(id) = body.get(at..at + 2) {
                            let _ = send(&conn, &[PUBACK, 2, id[0], id[1]]);
                        }
                    }
                    let pkt = publish(&topic, payload);
                    let targets: Vec<Arc<Conn>> = sh.conns.lock().unwrap().clone();
                    for c in targets {
                        let wants = c.subs.lock().unwrap().iter().any(|f| topic_matches(f, &topic));
                        if wants && send(&c, &pkt).is_err() {
                            let _ = c.out.lock().unwrap().shutdown(std::net::Shutdown::Both);
                        }
                    }
                }
                8 => {
                    // SUBSCRIBE: packet id, then (filter, qos)*
                    if body.len() < 2 {
                        break 'outer;
                    }
                    let mut o = 2;
                    let mut granted = Vec::new();
                    while o + 2 <= body.len() {
                        let l = u16::from_be_bytes([body[o], body[o + 1]]) as usize;
                        let Some(f) = body.get(o + 2..o + 2 + l) else { break 'outer };
                        conn.subs.lock().unwrap().push(String::from_utf8_lossy(f).into_owned());
                        granted.push(0u8);
                        o += 2 + l + 1;
                    }
                    let mut ack = vec![body[0], body[1]];
                    ack.extend_from_slice(&granted);
                    if send(&conn, &packet(SUBACK, &ack)).is_err() {
                        break 'outer;
                    }
                }
                10 => {
                    if body.len() < 2 {
                        break 'outer;
                    }
                    let mut o = 2;
                    while o + 2 <= body.len() {
                        let l = u16::from_be_bytes([body[o], body[o + 1]]) as usize;
                        let Some(f) = body.get(o + 2..o + 2 + l) else { break 'outer };
                        let f = String::from_utf8_lossy(f).into_owned();
                        conn.subs.lock().unwrap().retain(|x| *x != f);
                        o += 2 + l;
                    }
                    let _ = send(&conn, &[UNSUBACK, 2, body[0], body[1]]);
                }
                12 => {
                    let _ = send(&conn, &PINGRESP);
                }
                14 => break 'outer,
                _ => {}
            }
        }
    }
    sh.conns.lock().unwrap().retain(|c| c.id != conn.id);
    let _ = conn.out.lock().unwrap().shutdown(std::net::Shutdown::Both);
}

fn send(c: &Conn, pkt: &[u8]) -> std::io::Result<()> {
    c.out.lock().unwrap().write_all(pkt)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn framing_round_trip() {
        let payload = vec![7u8; 300]; // needs a 2-byte remaining length
        let mut buf = publish("t/x", &payload);
        buf.extend_from_slice(&PINGRESP);
        let (kind, body) = take(&mut buf).unwrap();
        let (topic, p) = publish_body(kind, &body).unwrap();
        assert_eq!((topic.as_str(), p.len()), ("t/x", 300));
        assert_eq!(take(&mut buf), Some((0xd0, vec![])));
        assert!(take(&mut buf).is_none());
        // Incomplete packets wait for more bytes.
        let mut part = publish("t", b"abc");
        part.pop();
        assert!(take(&mut part).is_none());
        assert_eq!(part.len(), 7);
        // Five length bytes is garbage.
        let mut bad = vec![0x30, 0x80, 0x80, 0x80, 0x80, 0x01];
        assert!(take(&mut bad).is_none());
        assert!(bad.is_empty());
        assert_eq!(announced_len(&packet(0x30, &vec![0; 20000])), Some(20000));
    }

    #[test]
    fn packets_match_m2online() {
        // Same bytes as m2online's mqtt_connect/mqtt_subscribe/mqtt_publish.
        assert_eq!(
            connect("m2o-1"),
            [0x10, 17, 0, 4, b'M', b'Q', b'T', b'T', 4, 2, 0, 60, 0, 5, b'm', b'2', b'o', b'-', b'1']
        );
        assert_eq!(subscribe(1, &["a/b"]), [0x82, 8, 0, 1, 0, 3, b'a', b'/', b'b', 0]);
        assert_eq!(publish("t", b"x"), [0x30, 4, 0, 1, b't', b'x']);
    }

    #[test]
    fn qos1_publish_body_skips_the_packet_id() {
        let body = [0, 1, b't', 0, 9, b'p'];
        assert_eq!(publish_body(0x32, &body), Some(("t".to_string(), &b"p"[..])));
        assert_eq!(publish_body(0x30, &body), Some(("t".to_string(), &[0, 9, b'p'][..])));
    }

    #[test]
    fn filters() {
        assert!(topic_matches("m2native/v1/lobby", "m2native/v1/lobby"));
        assert!(topic_matches("m2native/#", "m2native/v1/lobby"));
        assert!(topic_matches("m2native/+/lobby", "m2native/v1/lobby"));
        assert!(!topic_matches("m2native/+", "m2native/v1/lobby"));
        assert!(!topic_matches("m2online/v1/lobby", "m2native/v1/lobby"));
        assert!(topic_matches("#", "a"));
    }

    fn read_packet(s: &mut TcpStream, buf: &mut Vec<u8>) -> (u8, Vec<u8>) {
        let mut chunk = [0u8; 1024];
        loop {
            if let Some(p) = take(buf) {
                return p;
            }
            let n = s.read(&mut chunk).unwrap();
            assert!(n > 0, "broker closed");
            buf.extend_from_slice(&chunk[..n]);
        }
    }

    #[test]
    fn broker_fans_out_to_subscribers() {
        let b = Broker::start("127.0.0.1:0").unwrap();
        let mut a = TcpStream::connect(b.addr()).unwrap();
        let mut c = TcpStream::connect(b.addr()).unwrap();
        for s in [&mut a, &mut c] {
            s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        }
        let (mut ba, mut bc) = (Vec::new(), Vec::new());
        a.write_all(&connect("a")).unwrap();
        assert_eq!(read_packet(&mut a, &mut ba), (CONNACK, vec![0, 0]));
        c.write_all(&connect("c")).unwrap();
        assert_eq!(read_packet(&mut c, &mut bc).0, CONNACK);
        c.write_all(&subscribe(7, &["room/+", "other"])).unwrap();
        assert_eq!(read_packet(&mut c, &mut bc), (SUBACK, vec![0, 7, 0, 0]));
        a.write_all(&publish("room/1", b"note")).unwrap();
        a.write_all(&publish("nobody/listens", b"x")).unwrap();
        a.write_all(&publish("other", b"two")).unwrap();
        let (k, body) = read_packet(&mut c, &mut bc);
        assert_eq!(publish_body(k, &body).unwrap(), ("room/1".to_string(), &b"note"[..]));
        let (k, body) = read_packet(&mut c, &mut bc);
        assert_eq!(publish_body(k, &body).unwrap(), ("other".to_string(), &b"two"[..]));
        c.write_all(&PINGREQ).unwrap();
        assert_eq!(read_packet(&mut c, &mut bc), (0xd0, vec![]));
        assert_eq!(b.clients(), 2);
        a.write_all(&DISCONNECT).unwrap();
        let t = std::time::Instant::now();
        while b.clients() != 1 && t.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(b.clients(), 1);
    }

    #[test]
    fn broker_drops_clients_that_do_not_connect_first() {
        let b = Broker::start("127.0.0.1:0").unwrap();
        let mut a = TcpStream::connect(b.addr()).unwrap();
        a.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        a.write_all(&publish("x", b"y")).unwrap();
        let mut one = [0u8; 1];
        assert!(matches!(a.read(&mut one), Ok(0) | Err(_)));
    }
}
