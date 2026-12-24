//! The optional UDP relay, and the packets players send each other directly.
//!
//! Wire format of m2online's `hook/src/proto.rs` and `relay/relay.ts`, unchanged, so
//! one relay serves m2online and m2native players alike (in different rooms: see
//! [`crate::room::Namespace::relay_room`]). All integers big-endian.
//!
//! ```text
//! JOIN      0x01 c->r  "M2O1" room:str8 name:str8 lan_ip[4] lan_port:u16
//! WELCOME   0x02 r->c  vip:u8 token:u32 secret:u32 peers
//! PEERS     0x03 r->c  peers           peers = n:u8 (vip:u8 public[6] lan[6] name:str8)*
//! KEEPALIVE 0x04 c->r  token:u32       (the relay answers with the single byte 0x04)
//! ERROR     0x05 r->c  utf-8 text      ("rejoin": the relay forgot us; "room full")
//! DATA_OUT  0x10 c->r  token:u32 dst_vip:u8 src_port:u16 dst_port:u16 payload  (dst 255 = everyone)
//! DATA_IN   0x11 r->c  src_vip:u8 src_port:u16 dst_port:u16 payload
//! PUNCH     0x20 p->p  secret:u32 src_vip:u8 dst_vip:u8
//! PUNCH_ACK 0x21 p->p  secret:u32 src_vip:u8 dst_vip:u8
//! DIRECT    0x30 p->p  secret:u32 src_vip:u8 src_port:u16 dst_port:u16 payload
//! ```
//!
//! str8 is a length byte and at most 32 bytes. The ports are the original game's UDP
//! ports in m2online; m2native puts [`APP_PORT`] in both and its own frames in the
//! payload.
//!
//! [`Relay`] is the server as a state machine (port of relay.ts, plus answers to STUN
//! Binding requests); [`serve`] runs it on a socket (the `m2relay` program).
//!
//! The relay only ever sees m2native's payloads sealed ([`crate::secure`]): it
//! forwards ciphertext it cannot read or forge. Its own limits
//! ([`RelayLimits`]): datagrams over [`crate::limit::MAX_DATAGRAM`] are dropped, each
//! sender address has a packet budget and a smaller one for JOINs, and the relay
//! keeps at most [`RelayLimits::max_clients`] players in all.

use std::collections::{BTreeMap, HashMap};
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::limit::{Buckets, Verdict, MAX_DATAGRAM};
use crate::stun;
use crate::util::{put_addr, put_str8, random_u32, Logger, Rd};

pub const MAGIC: &[u8; 4] = b"M2O1";

pub const JOIN: u8 = 0x01;
pub const WELCOME: u8 = 0x02;
pub const PEERS: u8 = 0x03;
pub const KEEPALIVE: u8 = 0x04;
pub const ERROR: u8 = 0x05;
pub const DATA_OUT: u8 = 0x10;
pub const DATA_IN: u8 = 0x11;
pub const PUNCH: u8 = 0x20;
pub const PUNCH_ACK: u8 = 0x21;
pub const DIRECT: u8 = 0x30;

/// The port number m2native writes into the src/dst port fields ("MN").
pub const APP_PORT: u16 = 0x4d4e;
/// Default relay port (relay.ts).
pub const DEFAULT_PORT: u16 = 27777;
/// Room size limit of relay.ts.
pub const MAX_PLAYERS: usize = 8;
/// relay.ts forgets a client it has not heard from for this long.
pub const CLIENT_TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeerInfo {
    pub vip: u8,
    pub public: SocketAddrV4,
    pub lan: SocketAddrV4,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Welcome {
    pub vip: u8,
    pub token: u32,
    pub secret: u32,
    pub peers: Vec<PeerInfo>,
}

pub fn enc_join(room: &str, name: &str, lan: SocketAddrV4) -> Vec<u8> {
    let mut v = vec![JOIN];
    v.extend_from_slice(MAGIC);
    put_str8(&mut v, room);
    put_str8(&mut v, name);
    put_addr(&mut v, lan);
    v
}

pub fn enc_keepalive(token: u32) -> Vec<u8> {
    let mut v = vec![KEEPALIVE];
    v.extend_from_slice(&token.to_be_bytes());
    v
}

pub fn enc_data(token: u32, dst_vip: u8, sp: u16, dp: u16, payload: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(10 + payload.len());
    v.push(DATA_OUT);
    v.extend_from_slice(&token.to_be_bytes());
    v.push(dst_vip);
    v.extend_from_slice(&sp.to_be_bytes());
    v.extend_from_slice(&dp.to_be_bytes());
    v.extend_from_slice(payload);
    v
}

pub fn enc_direct(secret: u32, src_vip: u8, sp: u16, dp: u16, payload: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(10 + payload.len());
    v.push(DIRECT);
    v.extend_from_slice(&secret.to_be_bytes());
    v.push(src_vip);
    v.extend_from_slice(&sp.to_be_bytes());
    v.extend_from_slice(&dp.to_be_bytes());
    v.extend_from_slice(payload);
    v
}

pub fn enc_punch(kind: u8, secret: u32, src_vip: u8, dst_vip: u8) -> Vec<u8> {
    let mut v = vec![kind];
    v.extend_from_slice(&secret.to_be_bytes());
    v.push(src_vip);
    v.push(dst_vip);
    v
}

/// (secret, src vip, dst vip) of a PUNCH or PUNCH_ACK packet.
pub fn dec_punch(p: &[u8]) -> Option<(u32, u8, u8)> {
    if p.len() < 7 {
        return None;
    }
    Some((u32::from_be_bytes([p[1], p[2], p[3], p[4]]), p[5], p[6]))
}

/// (src vip, src port, dst port, payload) of a game datagram: the part of DATA_IN
/// after its type byte, or of DIRECT after type and secret.
pub fn dec_game(p: &[u8]) -> Option<(u8, u16, u16, &[u8])> {
    if p.len() < 5 {
        return None;
    }
    Some((p[0], u16::from_be_bytes([p[1], p[2]]), u16::from_be_bytes([p[3], p[4]]), &p[5..]))
}

/// (secret, src vip, src port, dst port, payload) of a whole DIRECT packet.
pub fn dec_direct(p: &[u8]) -> Option<(u32, u8, u16, u16, &[u8])> {
    if p.len() < 10 || p[0] != DIRECT {
        return None;
    }
    let secret = u32::from_be_bytes([p[1], p[2], p[3], p[4]]);
    let (v, sp, dp, payload) = dec_game(&p[5..])?;
    Some((secret, v, sp, dp, payload))
}

fn put_peers(out: &mut Vec<u8>, peers: &[PeerInfo]) {
    out.push(peers.len().min(255) as u8);
    for p in peers.iter().take(255) {
        out.push(p.vip);
        put_addr(out, p.public);
        put_addr(out, p.lan);
        put_str8(out, &p.name);
    }
}

fn read_peers(r: &mut Rd) -> Option<Vec<PeerInfo>> {
    let n = r.u8()?;
    let mut v = Vec::with_capacity(n as usize);
    for _ in 0..n {
        let vip = r.u8()?;
        let public = r.addr()?;
        let lan = r.addr()?;
        let name = r.str8()?;
        v.push(PeerInfo { vip, public, lan, name });
    }
    Some(v)
}

pub fn enc_welcome(w: &Welcome) -> Vec<u8> {
    let mut v = vec![WELCOME, w.vip];
    v.extend_from_slice(&w.token.to_be_bytes());
    v.extend_from_slice(&w.secret.to_be_bytes());
    put_peers(&mut v, &w.peers);
    v
}

pub fn enc_peers(peers: &[PeerInfo]) -> Vec<u8> {
    let mut v = vec![PEERS];
    put_peers(&mut v, peers);
    v
}

pub fn enc_error(text: &str) -> Vec<u8> {
    let mut v = vec![ERROR];
    v.extend_from_slice(text.as_bytes());
    v
}

/// A whole WELCOME packet.
pub fn dec_welcome(p: &[u8]) -> Option<Welcome> {
    if p.first() != Some(&WELCOME) {
        return None;
    }
    let mut r = Rd(&p[1..]);
    let vip = r.u8()?;
    let token = r.u32()?;
    let secret = r.u32()?;
    let peers = read_peers(&mut r)?;
    Some(Welcome { vip, token, secret, peers })
}

/// A whole PEERS packet.
pub fn dec_peers(p: &[u8]) -> Option<Vec<PeerInfo>> {
    if p.first() != Some(&PEERS) {
        return None;
    }
    read_peers(&mut Rd(&p[1..]))
}

/// A whole JOIN packet: (room, name, lan address). Like relay.ts, the room is
/// upper-cased and an empty name becomes "Player".
pub fn dec_join(p: &[u8]) -> Option<(String, String, SocketAddrV4)> {
    if p.len() < 5 || p[0] != JOIN || &p[1..5] != MAGIC {
        return None;
    }
    let mut r = Rd(&p[5..]);
    let room = r.str8()?.to_uppercase();
    let mut name = r.str8()?;
    if name.is_empty() {
        name = "Player".into();
    }
    let lan = r.addr()?;
    if room.is_empty() {
        return None;
    }
    Some((room, name, lan))
}

// ---------------------------------------------------------------- server

struct Client {
    room: String,
    vip: u8,
    token: u32,
    name: String,
    lan: SocketAddrV4,
    last_seen: Instant,
}

struct RoomState {
    secret: u32,
    members: BTreeMap<u8, SocketAddrV4>,
}

/// What one sender may cost the relay.
#[derive(Clone, Copy, Debug)]
pub struct RelayLimits {
    /// Packets a second per sender address, and the burst.
    pub packets: f64,
    pub packet_burst: f64,
    /// JOINs a second per sender address (each one may answer with a room list).
    pub joins: f64,
    pub join_burst: f64,
    /// Players in all rooms together.
    pub max_clients: usize,
}

impl Default for RelayLimits {
    fn default() -> Self {
        RelayLimits { packets: 8000.0, packet_burst: 16000.0, joins: 5.0, join_burst: 10.0, max_clients: 4096 }
    }
}

/// The relay as a state machine: feed it datagrams, send what it returns.
pub struct Relay {
    rooms: HashMap<String, RoomState>,
    clients: HashMap<SocketAddrV4, Client>,
    by_token: HashMap<u32, SocketAddrV4>,
    last_sweep: Option<Instant>,
    /// Bytes forwarded, for the log.
    pub forwarded: u64,
    /// Packets dropped by the limits.
    pub dropped: u64,
    limits: RelayLimits,
    packets: Option<Buckets<SocketAddrV4>>,
    joins: Option<Buckets<SocketAddrV4>>,
    log: Logger,
}

pub type Out = Vec<(Vec<u8>, SocketAddrV4)>;

impl Relay {
    pub fn new(log: Logger) -> Relay {
        Relay::with_limits(log, RelayLimits::default())
    }

    pub fn with_limits(log: Logger, limits: RelayLimits) -> Relay {
        Relay {
            rooms: HashMap::new(),
            clients: HashMap::new(),
            by_token: HashMap::new(),
            last_sweep: None,
            forwarded: 0,
            dropped: 0,
            limits,
            packets: None,
            joins: None,
            log,
        }
    }

    /// Players currently known.
    pub fn clients(&self) -> usize {
        self.clients.len()
    }

    pub fn rooms(&self) -> usize {
        self.rooms.len()
    }

    fn peer_list(&self, room: &str) -> Vec<PeerInfo> {
        let Some(r) = self.rooms.get(room) else { return Vec::new() };
        r.members
            .values()
            .filter_map(|a| self.clients.get(a).map(|c| (a, c)))
            .map(|(a, c)| PeerInfo { vip: c.vip, public: *a, lan: c.lan, name: c.name.clone() })
            .collect()
    }

    fn broadcast_peers(&self, room: &str, out: &mut Out) {
        let pkt = enc_peers(&self.peer_list(room));
        if let Some(r) = self.rooms.get(room) {
            for a in r.members.values() {
                out.push((pkt.clone(), *a));
            }
        }
    }

    fn welcome(&self, addr: SocketAddrV4, out: &mut Out) {
        let c = &self.clients[&addr];
        let secret = self.rooms[&c.room].secret;
        out.push((enc_welcome(&Welcome { vip: c.vip, token: c.token, secret, peers: self.peer_list(&c.room) }), addr));
    }

    fn remove(&mut self, addr: SocketAddrV4, why: &str, out: &mut Out) {
        let Some(c) = self.clients.remove(&addr) else { return };
        self.by_token.remove(&c.token);
        (self.log)(&format!("leave  {} ({addr}) room {} vip {}: {why}", c.name, c.room, c.vip));
        let empty = match self.rooms.get_mut(&c.room) {
            Some(r) => {
                r.members.remove(&c.vip);
                r.members.is_empty()
            }
            None => false,
        };
        if empty {
            self.rooms.remove(&c.room);
        } else {
            self.broadcast_peers(&c.room, out);
        }
    }

    fn on_join(&mut self, p: &[u8], from: SocketAddrV4, now: Instant, out: &mut Out) {
        let Some((room, name, lan)) = dec_join(p) else { return };
        if let Some(c) = self.clients.get_mut(&from) {
            if c.room == room {
                c.last_seen = now;
                self.welcome(from, out);
                return;
            }
            self.remove(from, "switched room", out);
        }
        let full = self.rooms.get(&room).is_some_and(|r| r.members.len() >= MAX_PLAYERS);
        if full {
            out.push((enc_error("room full"), from));
            return;
        }
        if self.clients.len() >= self.limits.max_clients {
            out.push((enc_error("relay full"), from));
            return;
        }
        let r = self.rooms.entry(room.clone()).or_insert_with(|| RoomState { secret: random_u32(), members: BTreeMap::new() });
        let vip = (1..=250u8).find(|v| !r.members.contains_key(v)).unwrap_or(250);
        r.members.insert(vip, from);
        let mut token = random_u32();
        while token == 0 || self.by_token.contains_key(&token) {
            token = random_u32();
        }
        (self.log)(&format!("join   {name} ({from}) room {room} vip 10.77.0.{vip}"));
        self.clients.insert(from, Client { room: room.clone(), vip, token, name, lan, last_seen: now });
        self.by_token.insert(token, from);
        self.welcome(from, out);
        self.broadcast_peers(&room, out);
    }

    /// The client a token packet belongs to, or a "rejoin" error to the sender.
    fn client_for(&mut self, p: &[u8], from: SocketAddrV4, now: Instant, out: &mut Out) -> Option<SocketAddrV4> {
        if p.len() < 5 {
            return None;
        }
        let token = u32::from_be_bytes([p[1], p[2], p[3], p[4]]);
        match self.by_token.get(&token) {
            Some(a) if *a == from => {
                if let Some(c) = self.clients.get_mut(&from) {
                    c.last_seen = now;
                }
                Some(from)
            }
            _ => {
                out.push((enc_error("rejoin"), from));
                None
            }
        }
    }

    /// Handle one datagram from `from`; returns what to send.
    pub fn handle(&mut self, p: &[u8], from: SocketAddrV4, now: Instant) -> Out {
        let mut out = Vec::new();
        if p.is_empty() {
            return out;
        }
        if p.len() > MAX_DATAGRAM || !self.admit(p[0], from, now) {
            self.dropped += 1;
            return out;
        }
        if let Some(r) = stun::response(p, from) {
            out.push((r, from));
            return out;
        }
        match p[0] {
            JOIN => self.on_join(p, from, now, &mut out),
            KEEPALIVE => {
                if self.client_for(p, from, now, &mut out).is_some() {
                    out.push((vec![KEEPALIVE], from));
                }
            }
            DATA_OUT => {
                let Some(addr) = self.client_for(p, from, now, &mut out) else { return out };
                if p.len() < 10 {
                    return out;
                }
                let c = &self.clients[&addr];
                let dst = p[5];
                // [DATA_IN][src vip][src port][dst port][payload]
                let mut pkt = Vec::with_capacity(p.len() - 4);
                pkt.push(DATA_IN);
                pkt.push(c.vip);
                pkt.extend_from_slice(&p[6..]);
                let room = &self.rooms[&c.room];
                if dst == 255 {
                    for (v, a) in &room.members {
                        if *v != c.vip {
                            out.push((pkt.clone(), *a));
                        }
                    }
                } else if let Some(a) = room.members.get(&dst) {
                    out.push((pkt, *a));
                }
                self.forwarded += p.len() as u64;
            }
            _ => {}
        }
        out
    }

    /// Whether a packet of `kind` from `from` is within the sender's budgets.
    fn admit(&mut self, kind: u8, from: SocketAddrV4, now: Instant) -> bool {
        let l = self.limits;
        let packets = self.packets.get_or_insert_with(|| Buckets::new(l.packets, l.packet_burst, now));
        if packets.check(from, now) != Verdict::Pass {
            return false;
        }
        if kind == JOIN {
            let joins = self.joins.get_or_insert_with(|| Buckets::new(l.joins, l.join_burst, now));
            return joins.check(from, now) == Verdict::Pass;
        }
        true
    }

    /// Forget clients that went quiet (relay.ts checks every 5 s).
    pub fn sweep(&mut self, now: Instant) -> Out {
        let mut out = Vec::new();
        if self.last_sweep.is_some_and(|t| now.duration_since(t) < Duration::from_secs(5)) {
            return out;
        }
        self.last_sweep = Some(now);
        let stale: Vec<SocketAddrV4> =
            self.clients.iter().filter(|(_, c)| now.duration_since(c.last_seen) > CLIENT_TIMEOUT).map(|(a, _)| *a).collect();
        for a in stale {
            self.remove(a, "timed out", &mut out);
        }
        out
    }

    /// For tests: run the sweep now regardless of the 5 s cadence.
    pub fn sweep_now(&mut self, now: Instant) -> Out {
        self.last_sweep = None;
        self.sweep(now)
    }
}

/// Run a relay on `sock` until `stop` is set.
pub fn serve(sock: UdpSocket, log: Logger, stop: &AtomicBool) -> std::io::Result<()> {
    sock.set_read_timeout(Some(Duration::from_millis(250)))?;
    let mut relay = Relay::new(log.clone());
    let mut buf = vec![0u8; 65536];
    (log)(&format!("m2native relay listening on udp/{}", sock.local_addr()?));
    while !stop.load(Ordering::Relaxed) {
        let now = Instant::now();
        let out = match sock.recv_from(&mut buf) {
            Ok((n, SocketAddr::V4(from))) => relay.handle(&buf[..n], from, now),
            Ok((n, SocketAddr::V6(from))) => match from.ip().to_ipv4_mapped() {
                Some(ip) => relay.handle(&buf[..n], SocketAddrV4::new(ip, from.port()), now),
                None => Vec::new(),
            },
            Err(_) => Vec::new(),
        };
        for (pkt, to) in out.into_iter().chain(relay.sweep(now)) {
            let _ = sock.send_to(&pkt, to);
        }
    }
    Ok(())
}

/// A relay on its own thread (tests, or an app hosting one). Stops when dropped.
pub struct RelayServer {
    addr: SocketAddrV4,
    stop: std::sync::Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl RelayServer {
    pub fn start(bind: &str, log: Logger) -> std::io::Result<RelayServer> {
        let sock = UdpSocket::bind(bind)?;
        let addr = match sock.local_addr()? {
            SocketAddr::V4(a) => a,
            SocketAddr::V6(_) => return Err(std::io::Error::other("relay needs an IPv4 address")),
        };
        let stop = std::sync::Arc::new(AtomicBool::new(false));
        let st = stop.clone();
        let thread = std::thread::Builder::new().name("relay".into()).spawn(move || {
            let _ = serve(sock, log, &st);
        })?;
        Ok(RelayServer { addr, stop, thread: Some(thread) })
    }

    pub fn addr(&self) -> SocketAddrV4 {
        // A relay bound to 0.0.0.0 is reached on loopback from this machine.
        if self.addr.ip().is_unspecified() {
            SocketAddrV4::new(Ipv4Addr::LOCALHOST, self.addr.port())
        } else {
            self.addr
        }
    }
}

impl Drop for RelayServer {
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
    use crate::util::no_log;

    fn a(s: &str) -> SocketAddrV4 {
        s.parse().unwrap()
    }

    #[test]
    fn packets_round_trip() {
        let w = Welcome {
            vip: 3,
            token: 0xdeadbeef,
            secret: 0x01020304,
            peers: vec![PeerInfo { vip: 1, public: a("1.2.3.4:5"), lan: a("10.0.0.2:6"), name: "Ann".into() }],
        };
        assert_eq!(dec_welcome(&enc_welcome(&w)).unwrap(), w);
        assert_eq!(dec_peers(&enc_peers(&w.peers)).unwrap(), w.peers);
        assert_eq!(dec_punch(&enc_punch(PUNCH, 9, 1, 2)), Some((9, 1, 2)));
        let d = enc_direct(7, 4, 100, 200, b"hi");
        assert_eq!(dec_direct(&d), Some((7, 4, 100, 200, &b"hi"[..])));
        let (room, name, lan) = dec_join(&enc_join("room1", "", a("192.168.0.5:3000"))).unwrap();
        assert_eq!((room.as_str(), name.as_str(), lan), ("ROOM1", "Player", a("192.168.0.5:3000")));
        assert!(dec_join(&enc_join("", "x", a("0.0.0.0:0"))).is_none());
        assert!(dec_welcome(&[WELCOME, 1, 2]).is_none());
    }

    /// Exactly the bytes m2online's proto.rs produces (written out by hand from it).
    #[test]
    fn bytes_match_m2online() {
        assert_eq!(
            enc_join("AB", "Sam", a("10.1.2.3:513")),
            [0x01, b'M', b'2', b'O', b'1', 2, b'A', b'B', 3, b'S', b'a', b'm', 10, 1, 2, 3, 0x02, 0x01]
        );
        assert_eq!(enc_keepalive(0x01020304), [0x04, 1, 2, 3, 4]);
        assert_eq!(enc_data(0x01020304, 9, 0x1111, 0x2222, b"x"), [0x10, 1, 2, 3, 4, 9, 0x11, 0x11, 0x22, 0x22, b'x']);
        assert_eq!(enc_direct(0x0a0b0c0d, 5, 1, 2, b"y"), [0x30, 10, 11, 12, 13, 5, 0, 1, 0, 2, b'y']);
        assert_eq!(enc_punch(PUNCH_ACK, 0x0a0b0c0d, 5, 6), [0x21, 10, 11, 12, 13, 5, 6]);
    }

    fn join(r: &mut Relay, room: &str, name: &str, from: &str, now: Instant) -> Welcome {
        let out = r.handle(&enc_join(room, name, a("10.0.0.1:1")), a(from), now);
        let w = out.iter().find(|(p, to)| p[0] == WELCOME && *to == a(from)).expect("welcome");
        dec_welcome(&w.0).unwrap()
    }

    #[test]
    fn relay_assigns_addresses_and_forwards() {
        let mut r = Relay::new(no_log());
        let t = Instant::now();
        let w1 = join(&mut r, "ROOM", "Ann", "1.1.1.1:1000", t);
        let w2 = join(&mut r, "room", "Bob", "2.2.2.2:2000", t);
        assert_eq!((w1.vip, w2.vip), (1, 2));
        assert_eq!(w1.secret, w2.secret, "one secret per room");
        assert_eq!(w2.peers.len(), 2);
        assert_eq!(w2.peers[0].public, a("1.1.1.1:1000"));
        // A different room is separate.
        let w3 = join(&mut r, "OTHER", "Cy", "3.3.3.3:3000", t);
        assert_eq!(w3.vip, 1);
        assert_ne!(w3.secret, w1.secret);
        // Unicast DATA_OUT becomes DATA_IN from vip 1.
        let out = r.handle(&enc_data(w1.token, 2, APP_PORT, APP_PORT, b"hello"), a("1.1.1.1:1000"), t);
        assert_eq!(out, vec![([vec![DATA_IN, 1], APP_PORT.to_be_bytes().to_vec(), APP_PORT.to_be_bytes().to_vec(), b"hello".to_vec()].concat(), a("2.2.2.2:2000"))]);
        // Broadcast reaches everyone else in the room only.
        let out = r.handle(&enc_data(w2.token, 255, 1, 2, b"all"), a("2.2.2.2:2000"), t);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].1, a("1.1.1.1:1000"));
        // Wrong token or address: rejoin.
        let out = r.handle(&enc_data(w2.token, 1, 1, 2, b"x"), a("9.9.9.9:9"), t);
        assert_eq!(out, vec![(enc_error("rejoin"), a("9.9.9.9:9"))]);
        let out = r.handle(&enc_keepalive(w1.token), a("1.1.1.1:1000"), t);
        assert_eq!(out, vec![(vec![KEEPALIVE], a("1.1.1.1:1000"))]);
        // Joining again from the same address re-sends the welcome, same vip.
        assert_eq!(join(&mut r, "ROOM", "Ann", "1.1.1.1:1000", t).vip, 1);
        assert_eq!(r.clients(), 3);
    }

    #[test]
    fn relay_times_out_and_fills_up() {
        let mut r = Relay::new(no_log());
        let t = Instant::now();
        for i in 0..MAX_PLAYERS {
            join(&mut r, "FULL", "p", &format!("1.1.1.{}:1", i + 1), t);
        }
        let out = r.handle(&enc_join("FULL", "late", a("0.0.0.0:0")), a("2.2.2.2:2"), t);
        assert_eq!(out, vec![(enc_error("room full"), a("2.2.2.2:2"))]);
        // Keep one alive, let the rest time out.
        let later = t + Duration::from_secs(15);
        r.handle(&enc_keepalive(r.clients.get(&a("1.1.1.1:1")).unwrap().token), a("1.1.1.1:1"), later);
        let out = r.sweep_now(t + Duration::from_secs(25));
        assert_eq!(r.clients(), 1);
        let last = out.last().unwrap();
        assert_eq!(dec_peers(&last.0).unwrap().len(), 1);
        // A freed slot is reused from the bottom.
        assert_eq!(join(&mut r, "FULL", "new", "3.3.3.3:3", t + Duration::from_secs(25)).vip, 2);
        r.sweep_now(t + Duration::from_secs(100));
        assert_eq!((r.clients(), r.rooms()), (0, 0));
    }

    #[test]
    fn relay_limits_senders() {
        let t = Instant::now();
        let limits = RelayLimits { packets: 100.0, packet_burst: 100.0, joins: 2.0, join_burst: 3.0, max_clients: 3 };
        let mut r = Relay::with_limits(no_log(), limits);
        let w1 = join(&mut r, "ROOM", "Ann", "1.1.1.1:1", t);
        join(&mut r, "ROOM", "Bob", "2.2.2.2:2", t);
        // A flood from Ann: only the budget is forwarded, Bob still gets through.
        let sent = (0..1000).filter(|_| !r.handle(&enc_data(w1.token, 2, APP_PORT, APP_PORT, b"x"), a("1.1.1.1:1"), t).is_empty()).count();
        assert_eq!(sent, 99, "the JOIN took one");
        assert!(r.dropped >= 900);
        let w2 = join(&mut r, "ROOM", "Bob", "2.2.2.2:2", t);
        assert_eq!(r.handle(&enc_data(w2.token, 1, APP_PORT, APP_PORT, b"y"), a("2.2.2.2:2"), t).len(), 1);
        // Oversized datagrams are dropped.
        let big = enc_data(w2.token, 1, APP_PORT, APP_PORT, &[0; 2000]);
        assert!(r.handle(&big, a("2.2.2.2:2"), t).is_empty());
        // JOINs have a smaller budget.
        let answered = (0..10).filter(|_| !r.handle(&enc_join("X", "c", a("0.0.0.0:0")), a("3.3.3.3:3"), t).is_empty()).count();
        assert_eq!(answered, 3);
        // At most max_clients players in all.
        let out = r.handle(&enc_join("Y", "d", a("0.0.0.0:0")), a("4.4.4.4:4"), t);
        assert_eq!(out, vec![(enc_error("relay full"), a("4.4.4.4:4"))]);
    }

    #[test]
    fn relay_answers_stun() {
        let mut r = Relay::new(no_log());
        let out = r.handle(&stun::request(), a("5.6.7.8:9000"), Instant::now());
        assert_eq!(stun::mapped(&out[0].0), Some(a("5.6.7.8:9000")));
    }
}
