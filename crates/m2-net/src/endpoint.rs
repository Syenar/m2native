//! One player's network endpoint: a UDP socket, the room it is in, the paths to the
//! other players, and a reliable ordered link to each of them.
//!
//! This is m2online's tunnel (`hook/src/lib.rs`: `Net`, `net_thread`, `on_note`,
//! `punch_all`, `mark_direct`, `set_peers`, `expire_peers`) without the Winsock hook:
//! instead of carrying the original game's LAN datagrams to a loopback port, it carries
//! m2native's own frames ([`crate::frame`]) and hands their messages to the engine.
//!
//! * Serverless (default): the room's board ([`crate::board`]) carries each player's
//!   sealed announce; STUN tells us our public address; every second each player
//!   punches every other at its public and LAN address until a PUNCH_ACK proves a
//!   direct path. Address clashes are settled by id, as in m2online: the higher id
//!   picks a new slot.
//! * Relay (`relay = host:port`): the relay assigns slots and lists the room's players;
//!   direct paths are still tried, and traffic falls back to the relay without one.
//!
//! Timings default to m2online's: tick 1 s, direct path valid 6 s after the last
//! packet on it, a player forgotten 15 s after its last note or packet.
//!
//! The endpoint is polled from the game loop and never blocks: board threads do the
//! MQTT work, and DNS lookups run on a helper thread.

use std::collections::{HashMap, HashSet};
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use crate::announce::{self, Announce};
use crate::board::{Board, BoardConfig, PUBLIC_BROKERS};
use crate::frame::{self, Body, Hello, Kind, Packet, PROTO};
use crate::limit::{Limiter, Limits, Source, Verdict, MAX_DATAGRAM};
use crate::lobby::{note_json, sign_note, GameInfo};
use crate::relay::{self, APP_PORT, DATA_IN, DIRECT, ERROR, KEEPALIVE, PEERS, PUNCH, PUNCH_ACK, WELCOME};
use crate::reliable::{self, Reliable};
use crate::room::{Namespace, Room, DEFAULT_ROOM};
use crate::secure::{auth_message, check_auth, Handshake, Identity, Session, Sig};
use crate::stun;
use crate::util::{no_log, put_str8, random_u64, Logger, Rd};

/// A player, by its 64-bit id: the hash of a signing key made anew each time the
/// game starts ([`crate::secure::id_of`]).
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub struct PeerId(pub u64);

impl std::fmt::Display for PeerId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:016x}", self.0)
    }
}

/// Channel 0 carries the endpoint's own control messages.
pub const CONTROL: u8 = 0;
/// Channel 1 carries the lockstep session ([`crate::lockstep`]).
pub const SESSION: u8 = 1;

const CTRL_GAME: u8 = 0x01;

#[derive(Clone, Copy, Debug)]
pub struct Timing {
    /// Punches, pings, keep-alives and note refreshes (m2online: 1 s).
    pub tick: Duration,
    /// A direct path counts this long after its last packet (m2online: 6 s).
    pub direct_timeout: Duration,
    /// A player is forgotten this long after its last note or packet (15 s).
    pub member_timeout: Duration,
    /// A link is dropped this long after its last frame.
    pub link_timeout: Duration,
    /// Rejoin the relay when it has been silent this long (15 s).
    pub relay_silence: Duration,
    /// STUN retry while the public address is unknown (2 s), and refresh after (25 s).
    pub stun_retry: Duration,
    pub stun_refresh: Duration,
    /// Board cadences (3 s announce, 10 s lobby note, 3 s first reconnect delay).
    pub announce_every: Duration,
    pub lobby_every: Duration,
    pub board_backoff: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Timing {
            tick: Duration::from_secs(1),
            direct_timeout: Duration::from_secs(6),
            member_timeout: Duration::from_secs(15),
            link_timeout: Duration::from_secs(10),
            relay_silence: Duration::from_secs(15),
            stun_retry: Duration::from_secs(2),
            stun_refresh: Duration::from_secs(25),
            announce_every: Duration::from_secs(3),
            lobby_every: Duration::from_secs(10),
            board_backoff: Duration::from_secs(3),
        }
    }
}

impl Timing {
    /// Everything ten times faster, for tests on loopback.
    pub fn fast() -> Timing {
        let d = Timing::default();
        Timing {
            tick: d.tick / 10,
            direct_timeout: d.direct_timeout / 10,
            member_timeout: d.member_timeout / 10,
            link_timeout: d.link_timeout / 10,
            relay_silence: d.relay_silence / 10,
            stun_retry: d.stun_retry / 10,
            stun_refresh: d.stun_refresh / 10,
            announce_every: d.announce_every / 10,
            lobby_every: d.lobby_every / 10,
            board_backoff: d.board_backoff / 10,
        }
    }
}

#[derive(Clone)]
pub struct Config {
    pub namespace: Namespace,
    /// Room code (case-insensitive; empty means PUBLIC).
    pub room: String,
    pub name: String,
    /// `host:port` of a relay; `None` for serverless play.
    pub relay: Option<String>,
    /// MQTT brokers (`host:port`) for serverless play.
    pub brokers: Vec<String>,
    /// STUN servers (`host:port`) for serverless play.
    pub stun: Vec<String>,
    /// Try direct paths (m2online's `p2p`); off means relay only.
    pub p2p: bool,
    /// Show the room in the server browser; `None` = only if it is PUBLIC.
    pub listed: Option<bool>,
    /// Local address for the UDP socket.
    pub bind: String,
    /// Our address on the local network, as told to the room. Found out when `None`.
    pub lan_ip: Option<Ipv4Addr>,
    /// Serverless: start at this slot address (1..=250) instead of one derived from
    /// our id. Clashes are still settled by id. For tests.
    pub vip: Option<u8>,
    /// Shown in the server browser.
    pub version: String,
    pub timing: Timing,
    /// Rate limits on what arrives ([`crate::limit`]).
    pub limits: Limits,
    pub log: Logger,
}

impl Config {
    /// Serverless play in `room` with the public brokers and STUN servers.
    pub fn new(room: &str, name: &str) -> Config {
        Config {
            namespace: Namespace::M2Native,
            room: room.to_string(),
            name: name.to_string(),
            relay: None,
            brokers: PUBLIC_BROKERS.iter().map(|s| s.to_string()).collect(),
            stun: stun::PUBLIC_SERVERS.iter().map(|s| s.to_string()).collect(),
            p2p: true,
            listed: None,
            bind: "0.0.0.0:0".into(),
            lan_ip: None,
            vip: None,
            version: env!("CARGO_PKG_VERSION").into(),
            timing: Timing::default(),
            limits: Limits::default(),
            log: no_log(),
        }
    }
}

/// How a packet reaches a player.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Path {
    Direct(SocketAddrV4),
    Relay,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// Our slot address in the room changed (chosen, assigned by the relay, or moved
    /// after a clash).
    Address(u8),
    /// STUN told us our public address.
    PublicAddress(SocketAddrV4),
    /// Our router maps ports per destination; direct paths may fail with some players.
    SymmetricNat,
    /// A player appeared in the room (by its note, or the relay's list).
    MemberFound { vip: u8, name: String },
    MemberLeft { vip: u8, name: String },
    /// A direct path to a player works.
    DirectPath { vip: u8, addr: SocketAddrV4 },
    /// A link to a player is up: messages can be sent to it.
    PeerConnected { peer: PeerId, name: String },
    PeerDisconnected { peer: PeerId, reason: String },
    /// A message on an application or session channel.
    Message { from: PeerId, channel: u8, data: Vec<u8> },
    /// The list of games hosted in the room changed ([`Endpoint::games`]).
    GamesChanged,
    /// The relay said something (for example "room full").
    RelayError(String),
}

#[derive(Debug, PartialEq, Eq)]
pub enum SendError {
    NotConnected(PeerId),
    /// Channel 0 is the endpoint's own.
    ReservedChannel,
    TooLarge(usize),
}

impl std::fmt::Display for SendError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SendError::NotConnected(p) => write!(f, "no link to player {p}"),
            SendError::ReservedChannel => write!(f, "channel 0 is reserved"),
            SendError::TooLarge(n) => write!(f, "message of {n} bytes is too large"),
        }
    }
}

impl std::error::Error for SendError {}

/// A player in the room, as far as notes and the relay tell.
#[derive(Clone, Debug, PartialEq)]
pub struct MemberInfo {
    pub vip: u8,
    pub id: Option<PeerId>,
    pub name: String,
    pub public: SocketAddrV4,
    pub lan: SocketAddrV4,
    pub direct: Option<SocketAddrV4>,
}

/// A link to a player.
#[derive(Clone, Debug, PartialEq)]
pub struct LinkInfo {
    pub peer: PeerId,
    pub name: String,
    pub vip: u8,
    pub up: bool,
    pub path: Option<Path>,
    pub rtt: Option<Duration>,
    /// Message chunks not acknowledged yet.
    pub unacked: usize,
    /// Chunks sent again because no acknowledgement came in time.
    pub retransmits: u64,
}

struct Member {
    id: Option<u64>,
    name: String,
    public: SocketAddrV4,
    lan: SocketAddrV4,
    direct: Option<SocketAddrV4>,
    direct_seen: Option<Instant>,
    last_note: Instant,
    /// When the player was first seen (for the "no direct path yet" warning).
    found: Instant,
    warned: bool,
    /// A [`Event::MemberFound`] was given for this player.
    announced: bool,
}

struct Link {
    vip: u8,
    name: String,
    rel: Reliable,
    last_rx: Instant,
    /// The other end proved its id (a PING or PONG signed for this link).
    up: bool,
    rtt: Option<Duration>,
    session: Session,
    /// Our proof of identity on this link.
    auth: Sig,
    /// A newer handshake with the same player (it restarted its side of the
    /// link); it replaces this link once the player proves its id on it.
    next: Option<(Session, Sig)>,
}

/// A handshake we started with whoever is at a slot address.
struct Initiating {
    hs: Handshake,
    /// The id we expect there (0: anyone).
    dst: u64,
}

enum Mode {
    Serverless { board: Option<Board> },
    Relay { addr: Option<SocketAddrV4>, token: u32, last_reply: Instant, joined: bool },
}

/// Addresses being looked up on a helper thread.
enum Lookup {
    Done(Vec<SocketAddrV4>),
    Pending(mpsc::Receiver<Vec<SocketAddrV4>>),
}

/// Retry a lookup that found nothing (offline at start) this often.
const LOOKUP_RETRY: Duration = Duration::from_secs(10);

/// Names to look up, and the lookup, retried while it finds nothing.
struct Resolver {
    names: Vec<String>,
    state: Lookup,
    started: Instant,
    failed_once: bool,
}

impl Resolver {
    fn new(names: &[String], now: Instant) -> Resolver {
        Resolver { names: names.to_vec(), state: Lookup::start(names), started: now, failed_once: false }
    }

    /// The addresses, once looked up (empty if none resolved).
    fn get(&mut self, now: Instant) -> Option<&[SocketAddrV4]> {
        if matches!(&self.state, Lookup::Done(v) if v.is_empty()) && !self.names.is_empty() && now.saturating_duration_since(self.started) >= LOOKUP_RETRY {
            self.state = Lookup::start(&self.names);
            self.started = now;
        }
        self.state.get()
    }
}

impl Lookup {
    fn start(names: &[String]) -> Lookup {
        let literal: Option<Vec<SocketAddrV4>> = names.iter().map(|n| n.parse().ok()).collect();
        if let Some(v) = literal {
            return Lookup::Done(v);
        }
        let names = names.to_vec();
        let (tx, rx) = mpsc::channel();
        let spawned = std::thread::Builder::new().name("m2net-dns".into()).spawn(move || {
            let _ = tx.send(names.iter().filter_map(|n| stun::resolve_v4(n)).collect());
        });
        match spawned {
            Ok(_) => Lookup::Pending(rx),
            Err(_) => Lookup::Done(Vec::new()),
        }
    }

    fn get(&mut self) -> Option<&[SocketAddrV4]> {
        if let Lookup::Pending(rx) = self {
            match rx.try_recv() {
                Ok(v) => *self = Lookup::Done(v),
                Err(mpsc::TryRecvError::Empty) => return None,
                Err(mpsc::TryRecvError::Disconnected) => *self = Lookup::Done(Vec::new()),
            }
        }
        match self {
            Lookup::Done(v) => Some(v),
            Lookup::Pending(_) => None,
        }
    }
}

pub struct Endpoint {
    cfg: Config,
    sock: UdpSocket,
    local: SocketAddrV4,
    id: u64,
    room: Room,
    mode: Mode,
    relay_lookup: Option<Resolver>,
    stun_lookup: Option<Resolver>,
    vip: u8,
    secret: u32,
    public: Option<SocketAddrV4>,
    lan_ip: Ipv4Addr,
    stun_seen: HashMap<SocketAddrV4, SocketAddrV4>,
    nat_warned: bool,
    last_stun: Option<Instant>,
    last_tick: Option<Instant>,
    members: HashMap<u8, Member>,
    links: HashMap<u64, Link>,
    hosting: Option<GameInfo>,
    games: HashMap<u64, GameInfo>,
    events: Vec<Event>,
    epoch: Instant,
    buf: Vec<u8>,
    identity: Identity,
    initiating: HashMap<u8, Initiating>,
    limiter: Limiter,
    /// Players dropped for flooding, and until when they are not linked again.
    banned: HashMap<u64, Instant>,
    /// Highest announce sequence seen per player (signed announces).
    ann_seq: HashMap<u64, u64>,
    next_ann_seq: u64,
    /// Per player, the last first handshake message we answered and our answer:
    /// a copy of it (UDP may deliver a packet twice) gets the same answer instead
    /// of a new session the other side never sees.
    answered: HashMap<u64, (Vec<u8>, Vec<u8>)>,
}

fn log(cfg: &Config, msg: &str) {
    (cfg.log)(msg)
}

/// Our address on the network that leads to `probe` (no packet is sent).
fn lan_ip_towards(probe: SocketAddrV4) -> Ipv4Addr {
    UdpSocket::bind("0.0.0.0:0")
        .and_then(|s| {
            s.connect(probe)?;
            s.local_addr()
        })
        .ok()
        .and_then(|a| match a {
            SocketAddr::V4(v) => Some(*v.ip()),
            _ => None,
        })
        .unwrap_or(Ipv4Addr::UNSPECIFIED)
}

impl Endpoint {
    pub fn new(cfg: Config) -> std::io::Result<Endpoint> {
        let sock = UdpSocket::bind(&cfg.bind)?;
        sock.set_nonblocking(true)?;
        let local = match sock.local_addr()? {
            SocketAddr::V4(a) => a,
            SocketAddr::V6(_) => return Err(std::io::Error::other("m2-net needs an IPv4 socket (as m2online)")),
        };
        let identity = Identity::generate();
        let id = identity.id();
        let room = Room::new(cfg.namespace, &cfg.room);
        let lan_ip = match cfg.lan_ip {
            Some(ip) => ip,
            None if !local.ip().is_unspecified() => *local.ip(),
            None => {
                let probe = cfg.relay.as_deref().and_then(|r| r.parse().ok()).unwrap_or(SocketAddrV4::new(Ipv4Addr::new(8, 8, 8, 8), 53));
                lan_ip_towards(probe)
            }
        };
        let now = Instant::now();
        let (mode, relay_lookup, stun_lookup, vip, secret) = match &cfg.relay {
            None => {
                let board = (!cfg.brokers.is_empty()).then(|| {
                    let mut bc = BoardConfig::new(cfg.brokers.clone(), Some(room.clone()), cfg.namespace.lobby_topic(), cfg.log.clone());
                    bc.announce_every = cfg.timing.announce_every;
                    bc.lobby_every = cfg.timing.lobby_every;
                    bc.backoff = cfg.timing.board_backoff;
                    Board::start(bc)
                });
                let vip = cfg.vip.filter(|v| (1..=250).contains(v)).unwrap_or((id % 250) as u8 + 1);
                (Mode::Serverless { board }, None, Some(Resolver::new(&cfg.stun, now)), vip, room.secret())
            }
            Some(r) => (
                Mode::Relay { addr: None, token: 0, last_reply: now, joined: false },
                Some(Resolver::new(std::slice::from_ref(r), now)),
                None,
                0,
                0,
            ),
        };
        let mut ep = Endpoint {
            sock,
            local,
            id,
            room,
            mode,
            relay_lookup,
            stun_lookup,
            vip,
            secret,
            public: None,
            lan_ip,
            stun_seen: HashMap::new(),
            nat_warned: false,
            last_stun: None,
            last_tick: None,
            members: HashMap::new(),
            links: HashMap::new(),
            hosting: None,
            games: HashMap::new(),
            events: Vec::new(),
            epoch: now,
            buf: vec![0u8; 65536],
            identity,
            initiating: HashMap::new(),
            limiter: Limiter::new(cfg.limits, now),
            banned: HashMap::new(),
            ann_seq: HashMap::new(),
            next_ann_seq: 1,
            answered: HashMap::new(),
            cfg,
        };
        match &ep.cfg.relay {
            None => {
                log(&ep.cfg, &format!("online play (no server), room {}, name {}, address 10.77.0.{}", ep.room.code(), ep.cfg.name, ep.vip));
                ep.events.push(Event::Address(ep.vip));
            }
            Some(r) => log(&ep.cfg, &format!("online play via relay {r}, room {}, name {}", ep.room.code(), ep.cfg.name)),
        }
        log(&ep.cfg, &format!("tunnel socket {}, lan {}", ep.local, ep.lan_ip));
        Ok(ep)
    }

    pub fn id(&self) -> PeerId {
        PeerId(self.id)
    }

    pub fn name(&self) -> &str {
        &self.cfg.name
    }

    /// Our slot address in the room (0 while a relay has not assigned one).
    pub fn vip(&self) -> u8 {
        self.vip
    }

    pub fn room(&self) -> &Room {
        &self.room
    }

    pub fn local_addr(&self) -> SocketAddrV4 {
        self.local
    }

    /// What STUN reported, once it did.
    pub fn public_addr(&self) -> Option<SocketAddrV4> {
        self.public
    }

    pub fn is_relay_mode(&self) -> bool {
        matches!(self.mode, Mode::Relay { .. })
    }

    /// Brokers connected (serverless mode).
    pub fn brokers_up(&self) -> usize {
        match &self.mode {
            Mode::Serverless { board: Some(b) } => b.brokers_up(),
            _ => 0,
        }
    }

    pub fn members(&self) -> Vec<MemberInfo> {
        let mut v: Vec<MemberInfo> = self
            .members
            .iter()
            .map(|(vip, m)| MemberInfo {
                vip: *vip,
                id: m.id.map(PeerId),
                name: m.name.clone(),
                public: m.public,
                lan: m.lan,
                direct: m.direct.filter(|_| self.direct_alive(m, Instant::now())),
            })
            .collect();
        v.sort_by_key(|m| m.vip);
        v
    }

    pub fn links(&self) -> Vec<LinkInfo> {
        let mut v: Vec<LinkInfo> = self
            .links
            .iter()
            .map(|(id, l)| LinkInfo {
                peer: PeerId(*id),
                name: l.name.clone(),
                vip: l.vip,
                up: l.up,
                path: self.path_for(l.vip, Instant::now()),
                rtt: l.rtt,
                unacked: l.rel.unacked(),
                retransmits: l.rel.retransmits,
            })
            .collect();
        v.sort_by_key(|l| l.peer);
        v
    }

    /// Players we can send messages to.
    pub fn connected(&self) -> Vec<PeerId> {
        let mut v: Vec<PeerId> = self.links.iter().filter(|(_, l)| l.up).map(|(id, _)| PeerId(*id)).collect();
        v.sort();
        v
    }

    pub fn is_connected(&self, peer: PeerId) -> bool {
        self.links.get(&peer.0).is_some_and(|l| l.up)
    }

    pub fn peer_name(&self, peer: PeerId) -> Option<&str> {
        self.links.get(&peer.0).map(|l| l.name.as_str())
    }

    /// Games hosted by linked players in the room.
    pub fn games(&self) -> Vec<(PeerId, GameInfo)> {
        let mut v: Vec<(PeerId, GameInfo)> = self.games.iter().map(|(id, g)| (PeerId(*id), g.clone())).collect();
        v.sort_by_key(|(p, _)| *p);
        v
    }

    /// Announce (or withdraw) a game we host: linked players see it in
    /// [`Endpoint::games`], the server browser as a "Hosting" badge.
    pub fn set_hosting(&mut self, game: Option<GameInfo>) {
        if self.hosting == game {
            return;
        }
        self.hosting = game;
        let msg = self.game_msg();
        let ids: Vec<u64> = self.links.iter().filter(|(_, l)| l.up).map(|(id, _)| *id).collect();
        for id in ids {
            self.send_raw_msg(id, &msg);
        }
    }

    fn game_msg(&self) -> Vec<u8> {
        let mut v = vec![CONTROL, CTRL_GAME];
        match &self.hosting {
            None => v.push(0),
            Some(g) => {
                v.push(1);
                put_str8(&mut v, &g.name);
                put_str8(&mut v, &g.map);
                v.push(g.players.min(255) as u8);
                v.push(g.max_players.min(255) as u8);
                v.push(g.password as u8);
            }
        }
        v
    }

    /// Send a message on `channel` (1..=255) to a linked player. Messages to one
    /// player arrive complete, once, and in the order sent.
    pub fn send(&mut self, to: PeerId, channel: u8, data: &[u8]) -> Result<(), SendError> {
        if channel == CONTROL {
            return Err(SendError::ReservedChannel);
        }
        if !self.is_connected(to) {
            return Err(SendError::NotConnected(to));
        }
        let mut msg = Vec::with_capacity(1 + data.len());
        msg.push(channel);
        msg.extend_from_slice(data);
        let link = self.links.get_mut(&to.0).expect("checked");
        link.rel.send(&msg).map_err(|e| match e {
            reliable::Error::TooLarge(n) => SendError::TooLarge(n.saturating_sub(1)),
            reliable::Error::Protocol(_) => SendError::TooLarge(msg.len()),
        })?;
        self.flush_link(to.0, Instant::now());
        Ok(())
    }

    fn send_raw_msg(&mut self, id: u64, msg: &[u8]) {
        if let Some(l) = self.links.get_mut(&id) {
            if l.rel.send(msg).is_ok() {
                self.flush_link(id, Instant::now());
            }
        }
    }

    /// Say goodbye to every linked player (also done on drop).
    pub fn close(&mut self) {
        let ids: Vec<u64> = self.links.keys().copied().collect();
        let now = Instant::now();
        for id in ids {
            self.send_body(id, &Body::Bye, now);
            self.send_body(id, &Body::Bye, now);
        }
        self.links.clear();
    }

    /// Packets dropped by the rate limits, and datagrams too large to be ours.
    pub fn dropped(&self) -> (u64, u64) {
        (self.limiter.dropped, self.limiter.oversized)
    }

    /// Seal `body` for the linked player `id` and send it.
    fn send_body(&mut self, id: u64, body: &Body, now: Instant) -> bool {
        let Some(l) = self.links.get_mut(&id) else { return false };
        let vip = l.vip;
        let (counter, ct) = l.session.seal(&frame::encode_body(body));
        let pkt = frame::encode(&Packet { src: self.id, dst: id, kind: Kind::Sealed { counter, ct } });
        self.send_payload(vip, &pkt, now)
    }

    fn hello(&self, auth: Sig, time_ms: u32) -> Hello {
        Hello { time_ms, proto: PROTO, name: self.cfg.name.clone(), key: self.identity.public(), sig: auth }
    }

    /// PING a linked player (on its newer handshake too, if there is one), which
    /// also proves who we are.
    fn send_ping(&mut self, id: u64, now: Instant) {
        let t = self.now_ms(now);
        let Some(l) = self.links.get(&id) else { return };
        let ping = Body::Ping(self.hello(l.auth, t));
        self.send_body(id, &ping, now);
        let me = self.id;
        let next = self.links.get(&id).and_then(|l| l.next.as_ref().map(|(_, a)| *a));
        if let Some(auth) = next {
            let ping = frame::encode_body(&Body::Ping(self.hello(auth, t)));
            let l = self.links.get_mut(&id).expect("present");
            let vip = l.vip;
            let (counter, ct) = l.next.as_mut().expect("present").0.seal(&ping);
            let pkt = frame::encode(&Packet { src: me, dst: id, kind: Kind::Sealed { counter, ct } });
            self.send_payload(vip, &pkt, now);
        }
    }

    fn is_banned(&mut self, id: u64, now: Instant) -> bool {
        match self.banned.get(&id) {
            Some(until) if now < *until => true,
            Some(_) => {
                self.banned.remove(&id);
                false
            }
            None => false,
        }
    }

    /// Do all pending network work; returns what happened. Call it every frame.
    pub fn poll(&mut self, now: Instant) -> Vec<Event> {
        self.check_lookups(now);
        self.receive(now);
        self.take_notes(now);
        if self.last_tick.is_none_or(|t| now.saturating_duration_since(t) >= self.cfg.timing.tick) {
            self.last_tick = Some(now);
            self.tick(now);
        }
        self.expire_links(now);
        let ids: Vec<u64> = self.links.keys().copied().collect();
        for id in ids {
            self.flush_link(id, now);
        }
        std::mem::take(&mut self.events)
    }

    fn check_lookups(&mut self, now: Instant) {
        if let (Some(l), Mode::Relay { addr, .. }) = (&mut self.relay_lookup, &mut self.mode) {
            let found = match l.get(now) {
                None => return,
                Some(v) => v.first().copied(),
            };
            match found {
                Some(a) => {
                    *addr = Some(a);
                    self.relay_lookup = None;
                }
                None if !l.failed_once => {
                    l.failed_once = true;
                    log(&self.cfg, &format!("cannot resolve relay '{}'; retrying", self.cfg.relay.as_deref().unwrap_or("")));
                }
                None => {}
            }
        }
    }

    fn relay_addr(&self) -> Option<SocketAddrV4> {
        match self.mode {
            Mode::Relay { addr, .. } => addr,
            Mode::Serverless { .. } => None,
        }
    }

    fn lan_addr(&self) -> SocketAddrV4 {
        SocketAddrV4::new(self.lan_ip, self.local.port())
    }

    fn send_to(&self, pkt: &[u8], to: SocketAddrV4) {
        let _ = self.sock.send_to(pkt, to);
    }

    fn direct_alive(&self, m: &Member, now: Instant) -> bool {
        m.direct.is_some() && m.direct_seen.is_some_and(|t| now.saturating_duration_since(t) < self.cfg.timing.direct_timeout)
    }

    fn path_for(&self, vip: u8, now: Instant) -> Option<Path> {
        if let Some(m) = self.members.get(&vip) {
            if self.direct_alive(m, now) {
                return m.direct.map(Path::Direct);
            }
        }
        match self.mode {
            Mode::Relay { addr: Some(_), joined: true, .. } if self.vip != 0 => Some(Path::Relay),
            _ => None,
        }
    }

    /// Send one of our frames to the player at `vip`, directly if we can, else
    /// through the relay (if there is one). False if there is no path yet.
    fn send_payload(&mut self, vip: u8, payload: &[u8], now: Instant) -> bool {
        if self.vip == 0 {
            return false;
        }
        match self.path_for(vip, now) {
            Some(Path::Direct(a)) => {
                self.send_to(&relay::enc_direct(self.secret, self.vip, APP_PORT, APP_PORT, payload), a);
                true
            }
            Some(Path::Relay) => {
                if let (Some(r), Mode::Relay { token, .. }) = (self.relay_addr(), &self.mode) {
                    self.send_to(&relay::enc_data(*token, vip, APP_PORT, APP_PORT, payload), r);
                }
                true
            }
            None => {
                // m2online warns once a player has had no direct path for a while
                // (it measures from the last note, which arrives every 3 s; here it is
                // measured from when the player was found).
                if let Some(m) = self.members.get_mut(&vip) {
                    if !m.warned && matches!(self.mode, Mode::Serverless { .. }) && now.saturating_duration_since(m.found) > Duration::from_secs(10) {
                        m.warned = true;
                        let msg = format!("no direct path to {} yet (both routers may be strict); still trying", m.name);
                        log(&self.cfg, &msg);
                    }
                }
                false
            }
        }
    }

    fn receive(&mut self, now: Instant) {
        let mut buf = std::mem::take(&mut self.buf);
        let mut errors = 0;
        for _ in 0..10_000 {
            match self.sock.recv_from(&mut buf) {
                Ok((n, _)) if n > MAX_DATAGRAM => self.limiter.oversized += 1,
                Ok((n, SocketAddr::V4(from))) => self.on_datagram(&buf[..n], from, now),
                Ok(_) => {}
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                // Windows reports ICMP "port unreachable" from an earlier send as an
                // error on the next receive; it says nothing about this socket.
                Err(_) => {
                    errors += 1;
                    if errors > 64 {
                        break;
                    }
                }
            }
        }
        self.buf = buf;
    }

    fn on_datagram(&mut self, p: &[u8], from: SocketAddrV4, now: Instant) {
        if p.is_empty() {
            return;
        }
        if stun::is_response(p) {
            // Only from the servers we asked: anyone else could tell us a false
            // public address.
            let asked = self.stun_lookup.as_mut().and_then(|l| l.get(now)).is_some_and(|s| s.contains(&from));
            if asked {
                self.on_stun(p, from);
            }
            return;
        }
        let from_relay = self.relay_addr() == Some(from);
        if from_relay {
            if let Mode::Relay { last_reply, .. } = &mut self.mode {
                *last_reply = now;
            }
        }
        match p[0] {
            WELCOME if from_relay => {
                if let Some(w) = relay::dec_welcome(p) {
                    let first = !matches!(self.mode, Mode::Relay { joined: true, .. });
                    if let Mode::Relay { token, joined, .. } = &mut self.mode {
                        *token = w.token;
                        *joined = true;
                    }
                    self.secret = w.secret;
                    if self.vip != w.vip || first {
                        self.vip = w.vip;
                        log(&self.cfg, &format!("joined room {} as 10.77.0.{}", self.room.code(), w.vip));
                        self.events.push(Event::Address(w.vip));
                    }
                    self.set_peers(w.peers, now);
                }
            }
            PEERS if from_relay => {
                if let Some(list) = relay::dec_peers(p) {
                    self.set_peers(list, now);
                }
            }
            ERROR if from_relay => {
                let msg = String::from_utf8_lossy(&p[1..]).into_owned();
                log(&self.cfg, &format!("relay says: {msg}"));
                if msg.starts_with("rejoin") {
                    self.vip = 0;
                    if let Mode::Relay { joined, .. } = &mut self.mode {
                        *joined = false;
                    }
                }
                self.events.push(Event::RelayError(msg));
            }
            KEEPALIVE if from_relay => {}
            DATA_IN if from_relay => {
                if let Some((src_vip, sp, dp, payload)) = relay::dec_game(&p[1..]) {
                    if sp == APP_PORT && dp == APP_PORT && self.admit(Source::Relayed(src_vip), now) {
                        let payload = payload.to_vec();
                        self.on_payload(src_vip, &payload, Source::Relayed(src_vip), now);
                    }
                }
            }
            PUNCH | PUNCH_ACK => {
                if !self.admit(Source::Direct(from), now) {
                    return;
                }
                if let Some((s, src_vip, dst_vip)) = relay::dec_punch(p) {
                    if s != self.secret || dst_vip != self.vip || self.vip == 0 || !self.cfg.p2p {
                        return;
                    }
                    if p[0] == PUNCH {
                        self.send_to(&relay::enc_punch(PUNCH_ACK, self.secret, self.vip, src_vip), from);
                    } else {
                        self.mark_direct(src_vip, from, now);
                    }
                }
            }
            DIRECT => {
                if !self.admit(Source::Direct(from), now) {
                    return;
                }
                if let Some((s, src_vip, sp, dp, payload)) = relay::dec_direct(p) {
                    if s != self.secret || self.vip == 0 {
                        return;
                    }
                    self.mark_direct(src_vip, from, now);
                    if sp == APP_PORT && dp == APP_PORT {
                        let payload = payload.to_vec();
                        self.on_payload(src_vip, &payload, Source::Direct(from), now);
                    }
                }
            }
            _ => {}
        }
    }

    /// Whether a packet from `src` is within its budget. A source that floods has
    /// its links dropped and its players are not linked again for a while.
    fn admit(&mut self, src: Source, now: Instant) -> bool {
        match self.limiter.packet(src, now) {
            Verdict::Pass => true,
            Verdict::Drop => false,
            Verdict::Flood => {
                let vips: Vec<u8> = match src {
                    Source::Relayed(v) => vec![v],
                    Source::Direct(a) => {
                        self.members.iter().filter(|(_, m)| m.direct == Some(a) || m.public == a || m.lan == a).map(|(v, _)| *v).collect()
                    }
                };
                let ids: Vec<u64> = self.links.iter().filter(|(_, l)| vips.contains(&l.vip)).map(|(id, _)| *id).collect();
                let until = now + self.cfg.limits.ban;
                for id in ids {
                    log(&self.cfg, &format!("player {} floods us; dropping the link", PeerId(id)));
                    self.banned.insert(id, until);
                    self.drop_link(id, "flooding");
                }
                false
            }
        }
    }

    fn on_stun(&mut self, p: &[u8], from: SocketAddrV4) {
        let Some(mapped) = stun::mapped(p) else { return };
        self.stun_seen.insert(from, mapped);
        if self.public != Some(mapped) {
            log(&self.cfg, &format!("public address (from STUN {from}): {mapped}"));
            self.public = Some(mapped);
            self.events.push(Event::PublicAddress(mapped));
        }
        let ports: Vec<u16> = self.stun_seen.values().map(|a| a.port()).collect();
        if !self.nat_warned && ports.len() >= 2 && ports.iter().any(|p| *p != ports[0]) {
            self.nat_warned = true;
            log(&self.cfg, "warning: this router changes ports per destination (symmetric NAT); direct connections may fail with some players");
            self.events.push(Event::SymmetricNat);
        }
    }

    /// Relay mode: the relay sends the whole member list.
    fn set_peers(&mut self, list: Vec<relay::PeerInfo>, now: Instant) {
        let mut fresh = HashMap::new();
        for p in list {
            if p.vip == self.vip {
                continue;
            }
            let old = self.members.remove(&p.vip);
            let (direct, seen, id, found) = match old {
                Some(o) if o.public == p.public => (o.direct, o.direct_seen, o.id, o.found),
                other => {
                    if let Some(o) = other {
                        log(&self.cfg, &format!("player left: {} = 10.77.0.{}", o.name, p.vip));
                        self.events.push(Event::MemberLeft { vip: p.vip, name: o.name });
                    }
                    log(&self.cfg, &format!("player joined: {} = 10.77.0.{} ({})", p.name, p.vip, p.public));
                    self.events.push(Event::MemberFound { vip: p.vip, name: p.name.clone() });
                    (None, None, None, now)
                }
            };
            let m = Member {
                id,
                name: p.name,
                public: p.public,
                lan: p.lan,
                direct,
                direct_seen: seen,
                last_note: now,
                found,
                warned: false,
                announced: true,
            };
            fresh.insert(p.vip, m);
        }
        for (vip, old) in self.members.drain() {
            log(&self.cfg, &format!("player left: {} = 10.77.0.{vip}", old.name));
            self.events.push(Event::MemberLeft { vip, name: old.name });
        }
        self.members = fresh;
    }

    fn take_notes(&mut self, now: Instant) {
        let notes = match &self.mode {
            Mode::Serverless { board: Some(b) } => b.take_inbox(),
            _ => return,
        };
        let signed = self.cfg.namespace == Namespace::M2Native;
        for n in notes {
            if !signed {
                if let Some(a) = announce::decode(&n) {
                    self.on_note(a, now);
                }
                continue;
            }
            // m2native's notes are signed by the player whose id they carry, with a
            // sequence number against replays of older notes.
            let Some((a, seq)) = announce::decode_signed(&n, self.room.topic()) else { continue };
            let last = self.ann_seq.entry(a.id).or_insert(0);
            if seq < *last {
                continue;
            }
            *last = seq;
            self.on_note(a, now);
        }
        if self.ann_seq.len() > 1024 {
            let keep: HashSet<u64> = self.members.values().filter_map(|m| m.id).collect();
            self.ann_seq.retain(|id, _| keep.contains(id));
        }
    }

    /// Serverless mode: one player's note from the board (m2online's `on_note`).
    fn on_note(&mut self, a: Announce, now: Instant) {
        if a.id == self.id || a.id == 0 || a.vip == 0 || a.vip == 255 {
            return;
        }
        let me = self.vip;
        if a.vip == me && a.id < self.id {
            // Address clash: the player with the higher id moves.
            let taken: HashSet<u8> = self.members.keys().copied().chain([a.vip]).collect();
            let mut v = me;
            while taken.contains(&v) {
                v = (random_u64() % 250) as u8 + 1;
            }
            self.vip = v;
            log(&self.cfg, &format!("address 10.77.0.{me} was taken; now 10.77.0.{v}"));
            self.events.push(Event::Address(v));
        } else if a.vip == me {
            return; // they will move
        }
        // The same player under an old address?
        let stale: Vec<u8> = self.members.iter().filter(|(v, m)| m.id == Some(a.id) && **v != a.vip).map(|(v, _)| *v).collect();
        for v in stale {
            self.members.remove(&v);
        }
        if let Some(l) = self.links.get_mut(&a.id) {
            l.vip = a.vip;
        }
        match self.members.get_mut(&a.vip) {
            Some(m) if m.id == Some(a.id) || m.id.is_none() => {
                if !m.announced {
                    m.announced = true;
                    log(&self.cfg, &format!("player found: {} = 10.77.0.{} (public {}, lan {})", a.name, a.vip, a.public, a.lan));
                    self.events.push(Event::MemberFound { vip: a.vip, name: a.name.clone() });
                }
                m.id = Some(a.id);
                m.public = a.public;
                m.lan = a.lan;
                m.name = a.name;
                m.last_note = now;
            }
            _ => {
                log(&self.cfg, &format!("player found: {} = 10.77.0.{} (public {}, lan {})", a.name, a.vip, a.public, a.lan));
                self.events.push(Event::MemberFound { vip: a.vip, name: a.name.clone() });
                self.members.insert(
                    a.vip,
                    Member {
                        id: Some(a.id),
                        name: a.name,
                        public: a.public,
                        lan: a.lan,
                        direct: None,
                        direct_seen: None,
                        last_note: now,
                        found: now,
                        warned: false,
                        announced: true,
                    },
                );
            }
        }
    }

    fn mark_direct(&mut self, vip: u8, from: SocketAddrV4, now: Instant) {
        let timeout = self.cfg.timing.direct_timeout;
        let serverless = matches!(self.mode, Mode::Serverless { .. });
        if !self.members.contains_key(&vip) && serverless {
            // A player whose note has not reached us yet, but who knows the room
            // secret: keep the path; the note fills in the rest.
            self.members.insert(
                vip,
                Member {
                    id: None,
                    name: "?".into(),
                    public: from,
                    lan: from,
                    direct: None,
                    direct_seen: None,
                    last_note: now,
                    found: now,
                    warned: false,
                    announced: false,
                },
            );
        }
        if let Some(m) = self.members.get_mut(&vip) {
            let stale = m.direct_seen.is_none_or(|t| now.saturating_duration_since(t) >= timeout);
            if m.direct != Some(from) || stale {
                let msg = format!("direct P2P path to {} via {from}", m.name);
                log(&self.cfg, &msg);
                self.events.push(Event::DirectPath { vip, addr: from });
            }
            m.direct = Some(from);
            m.direct_seen = Some(now);
            m.warned = false;
        }
    }

    fn tick(&mut self, now: Instant) {
        match self.mode {
            Mode::Relay { addr: Some(relay_addr), last_reply, joined, .. } => {
                let silent = now.saturating_duration_since(last_reply) > self.cfg.timing.relay_silence;
                if self.vip == 0 || !joined || silent {
                    if self.vip != 0 && silent {
                        log(&self.cfg, "relay silent, rejoining");
                        self.vip = 0;
                    }
                    if let Mode::Relay { joined, last_reply, .. } = &mut self.mode {
                        *joined = false;
                        if silent {
                            *last_reply = now;
                        }
                    }
                    let join = relay::enc_join(&self.cfg.namespace.relay_room(self.room.code()), &self.cfg.name, self.lan_addr());
                    self.send_to(&join, relay_addr);
                } else {
                    if let Mode::Relay { token, .. } = self.mode {
                        self.send_to(&relay::enc_keepalive(token), relay_addr);
                    }
                    self.punch_all(now);
                }
            }
            Mode::Relay { addr: None, .. } => {}
            Mode::Serverless { .. } => {
                let every = if self.public.is_some() { self.cfg.timing.stun_refresh } else { self.cfg.timing.stun_retry };
                if self.last_stun.is_none_or(|t| now.saturating_duration_since(t) >= every) {
                    let servers: Option<Vec<SocketAddrV4>> = self.stun_lookup.as_mut().and_then(|l| l.get(now).map(|s| s.to_vec()));
                    if let Some(servers) = servers {
                        self.last_stun = Some(now);
                        for s in servers {
                            self.send_to(&stun::request(), s);
                        }
                    }
                }
                let mut note = announce::encode(&Announce {
                    id: self.id,
                    vip: self.vip,
                    public: self.public.unwrap_or(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 0)),
                    lan: self.lan_addr(),
                    name: self.cfg.name.clone(),
                });
                let signed = self.cfg.namespace == Namespace::M2Native;
                if signed {
                    note = announce::sign(note, self.room.topic(), self.next_ann_seq, &self.identity);
                    self.next_ann_seq += 1;
                }
                self.expire_members(now);
                let players = self.members.len() + 1;
                let listed = self.cfg.listed.unwrap_or(self.room.code() == DEFAULT_ROOM);
                let t = crate::util::unix_secs();
                let lobby = if listed {
                    note_json(self.id, &self.cfg.name, Some(self.room.code()), players, &self.cfg.version, self.hosting.as_ref(), t)
                } else {
                    note_json(self.id, "", None, players, &self.cfg.version, None, t)
                };
                let lobby = if signed { sign_note(&lobby, &self.identity) } else { lobby };
                if let Mode::Serverless { board: Some(b) } = &self.mode {
                    b.set_announce(Some(note));
                    b.set_lobby(Some(lobby.into_bytes()));
                }
                self.punch_all(now);
            }
        }
        self.ping_all(now);
    }

    fn expire_members(&mut self, now: Instant) {
        let (mt, dt) = (self.cfg.timing.member_timeout, self.cfg.timing.direct_timeout);
        let mut gone = Vec::new();
        self.members.retain(|v, m| {
            let alive = now.saturating_duration_since(m.last_note) < mt || m.direct_seen.is_some_and(|t| now.saturating_duration_since(t) < dt);
            if !alive && m.announced {
                gone.push((*v, m.name.clone()));
            }
            alive
        });
        for (vip, name) in gone {
            log(&self.cfg, &format!("player left: {name} = 10.77.0.{vip}"));
            self.events.push(Event::MemberLeft { vip, name });
        }
    }

    /// m2online's `punch_all`: a PUNCH to every player, at its direct path if it has
    /// one, else at its public and LAN addresses.
    fn punch_all(&mut self, now: Instant) {
        if !self.cfg.p2p || self.vip == 0 {
            return;
        }
        let mut sends = Vec::new();
        for (v, m) in &self.members {
            let pkt = relay::enc_punch(PUNCH, self.secret, self.vip, *v);
            if self.direct_alive(m, now) {
                sends.push((pkt, m.direct.unwrap()));
            } else {
                let mut t: Vec<SocketAddrV4> = Vec::new();
                for a in [m.public, m.lan] {
                    if !a.ip().is_unspecified() && a.port() != 0 && !t.contains(&a) {
                        t.push(a);
                    }
                }
                for a in t {
                    sends.push((pkt.clone(), a));
                }
            }
        }
        for (pkt, a) in sends {
            self.send_to(&pkt, a);
        }
    }

    fn now_ms(&self, now: Instant) -> u32 {
        now.saturating_duration_since(self.epoch).as_millis() as u32
    }

    /// Every tick, for each player in the room that we have a path to: PING it if
    /// we have a link (keeps the link alive, measures the round trip, proves who
    /// we are), else start a handshake.
    fn ping_all(&mut self, now: Instant) {
        let targets: Vec<(u8, Option<u64>, Option<u64>)> = self
            .members
            .iter()
            .map(|(v, m)| {
                let linked = m.id.filter(|id| self.links.contains_key(id)).or_else(|| self.links.iter().find(|(_, l)| l.vip == *v).map(|(id, _)| *id));
                (*v, linked, m.id)
            })
            .collect();
        for (vip, linked, known) in targets {
            match linked {
                Some(id) => self.send_ping(id, now),
                None => self.start_handshake(vip, known.unwrap_or(0), now),
            }
        }
    }

    /// Start (or restart, when the last one went unanswered) a handshake with the
    /// player at `vip`, expected to be `dst` (0: whoever is there).
    fn start_handshake(&mut self, vip: u8, dst: u64, now: Instant) {
        if self.vip == 0 || self.path_for(vip, now).is_none() || (dst != 0 && self.is_banned(dst, now)) {
            return;
        }
        if self.initiating.get(&vip).is_some_and(|p| now.saturating_duration_since(p.hs.started) < self.cfg.timing.tick / 2) {
            return;
        }
        let Some((hs, msg1)) = Handshake::initiate(self.room.link_key(), now) else { return };
        let pkt = frame::encode(&Packet { src: self.id, dst, kind: Kind::Hello1(msg1) });
        self.send_payload(vip, &pkt, now);
        self.initiating.insert(vip, Initiating { hs, dst });
    }

    /// A new session with player `id` at `vip`: a new link, or the next session of
    /// a link that is up (until the player proves its id on it).
    fn install(&mut self, id: u64, vip: u8, session: Session, now: Instant) {
        let auth = self.identity.sign(&auth_message(session.hash(), self.id, id));
        match self.links.get_mut(&id) {
            Some(l) if l.up => l.next = Some((session, auth)),
            _ => {
                let link = Link { vip, name: String::new(), rel: Reliable::new(), last_rx: now, up: false, rtt: None, session, auth, next: None };
                self.links.insert(id, link);
            }
        }
        self.send_ping(id, now);
    }

    /// One of our packets from the player at `vip`.
    fn on_payload(&mut self, vip: u8, payload: &[u8], src: Source, now: Instant) {
        let Some(p) = frame::decode(payload) else { return };
        if p.src == self.id || p.src == 0 || self.is_banned(p.src, now) {
            return;
        }
        match p.kind {
            Kind::Hello1(m) => {
                if (p.dst != 0 && p.dst != self.id) || !self.limiter.handshake(src, now) {
                    return;
                }
                // Both started at once: the handshake of the lower id goes on.
                let crossing = self.initiating.get(&vip).is_some_and(|i| i.dst == 0 || i.dst == p.src);
                if crossing && self.id < p.src {
                    return;
                }
                if let Some((m1, m2)) = self.answered.get(&p.src) {
                    if *m1 == m {
                        let pkt = frame::encode(&Packet { src: self.id, dst: p.src, kind: Kind::Hello2(m2.clone()) });
                        self.send_payload(vip, &pkt, now);
                        return;
                    }
                }
                let Some((session, msg2)) = Handshake::respond(self.room.link_key(), &m) else { return };
                if crossing {
                    self.initiating.remove(&vip);
                }
                let pkt = frame::encode(&Packet { src: self.id, dst: p.src, kind: Kind::Hello2(msg2.clone()) });
                self.send_payload(vip, &pkt, now);
                if self.answered.len() >= 256 {
                    let links = &self.links;
                    self.answered.retain(|id, _| links.contains_key(id));
                }
                self.answered.insert(p.src, (m, msg2));
                self.install(p.src, vip, session, now);
            }
            Kind::Hello2(m) => {
                if p.dst != self.id || !self.limiter.handshake(src, now) {
                    return;
                }
                let Some(i) = self.initiating.remove(&vip) else { return };
                if i.dst != 0 && i.dst != p.src {
                    self.initiating.insert(vip, i);
                    return;
                }
                if let Some(session) = i.hs.finish(&m) {
                    self.install(p.src, vip, session, now);
                }
            }
            Kind::Sealed { counter, ct } => {
                if p.dst == self.id {
                    self.on_sealed(vip, p.src, counter, &ct, now);
                }
            }
        }
    }

    fn on_sealed(&mut self, vip: u8, from: u64, counter: u64, ct: &[u8], now: Instant) {
        let me = self.id;
        let Some(l) = self.links.get_mut(&from) else { return };
        let (plain, on_next) = match l.session.open(counter, ct) {
            Some(p) => (p, false),
            None => match l.next.as_mut().and_then(|(n, _)| n.open(counter, ct)) {
                Some(p) => (p, true),
                None => return,
            },
        };
        let Some(body) = frame::decode_body(&plain) else {
            // Sealed by the player itself, yet malformed: not a peer to keep.
            log(&self.cfg, &format!("malformed packet from {}", PeerId(from)));
            self.drop_link(from, "malformed packet");
            return;
        };
        if on_next {
            // The player restarted its side of the link: once it proves its id on
            // the new session, that session replaces the old link.
            let proven = match &body {
                Body::Ping(h) | Body::Pong(h) => {
                    h.proto == PROTO && l.next.as_ref().is_some_and(|(n, _)| check_auth(n.hash(), from, me, &h.key, &h.sig))
                }
                _ => false,
            };
            if !proven {
                return;
            }
            let (session, auth) = l.next.take().expect("present");
            self.drop_link(from, "reconnected");
            let link = Link { vip, name: String::new(), rel: Reliable::new(), last_rx: now, up: false, rtt: None, session, auth, next: None };
            self.links.insert(from, link);
        }
        let link = self.links.get_mut(&from).expect("present");
        link.vip = vip;
        link.last_rx = now;
        let mut came_up = false;
        match &body {
            Body::Bye => {
                self.drop_link(from, "left");
                return;
            }
            Body::Ping(h) | Body::Pong(h) => {
                // Another protocol version does not link.
                if h.proto != PROTO {
                    return;
                }
                if !link.up {
                    if !check_auth(link.session.hash(), from, me, &h.key, &h.sig) {
                        return;
                    }
                    link.up = true;
                    came_up = true;
                }
                link.name = h.name.clone();
            }
            Body::Data { .. } | Body::Ack { .. } => {
                // Data that overtook the proof of identity is resent by its sender.
                if !link.up {
                    return;
                }
            }
        }
        if let Some(m) = self.members.get_mut(&vip) {
            if m.id.is_none() {
                m.id = Some(from);
            }
        }
        let mut delivered = Vec::new();
        let mut broken = None;
        match body {
            Body::Ping(h) => {
                let auth = self.links.get(&from).map(|l| l.auth).expect("present");
                let pong = Body::Pong(self.hello(auth, h.time_ms));
                self.send_body(from, &pong, now);
            }
            Body::Pong(h) => {
                let rtt = self.now_ms(now).wrapping_sub(h.time_ms);
                if rtt < 60_000 {
                    if let Some(l) = self.links.get_mut(&from) {
                        l.rtt = Some(Duration::from_millis(rtt as u64));
                    }
                }
            }
            Body::Ack { ack, bitmap } => {
                if let Some(l) = self.links.get_mut(&from) {
                    l.rel.on_ack_bitmap(ack, &bitmap, now);
                }
            }
            Body::Data { ack, sack, chunk } => {
                if let Some(l) = self.links.get_mut(&from) {
                    l.rel.on_ack(ack, sack, now);
                    match l.rel.on_data(chunk) {
                        Ok(msgs) => delivered = msgs,
                        Err(e) => broken = Some(e),
                    }
                }
            }
            Body::Bye => {}
        }
        if came_up {
            let name = self.links.get(&from).map(|l| l.name.clone()).unwrap_or_default();
            log(&self.cfg, &format!("linked with {name} ({})", PeerId(from)));
            self.events.push(Event::PeerConnected { peer: PeerId(from), name });
            if self.hosting.is_some() {
                let msg = self.game_msg();
                self.send_raw_msg(from, &msg);
            }
        }
        for m in delivered {
            self.on_message(from, m);
        }
        if let Some(e) = broken {
            log(&self.cfg, &format!("link to {} broken: {e}", PeerId(from)));
            self.drop_link(from, "protocol error");
        }
    }

    fn on_message(&mut self, from: u64, msg: Vec<u8>) {
        let Some(&channel) = msg.first() else { return };
        if channel != CONTROL {
            self.events.push(Event::Message { from: PeerId(from), channel, data: msg[1..].to_vec() });
            return;
        }
        let mut r = Rd(&msg[1..]);
        if r.u8() == Some(CTRL_GAME) {
            let game = match r.u8() {
                Some(1) => (|| {
                    Some(GameInfo {
                        name: r.str8()?,
                        map: r.str8()?,
                        players: r.u8()? as u32,
                        max_players: r.u8()? as u32,
                        password: r.u8()? != 0,
                    })
                })(),
                _ => None,
            };
            let changed = match game {
                Some(g) => self.games.insert(from, g.clone()).as_ref() != Some(&g),
                None => self.games.remove(&from).is_some(),
            };
            if changed {
                self.events.push(Event::GamesChanged);
            }
        }
    }

    fn drop_link(&mut self, id: u64, reason: &str) {
        if let Some(l) = self.links.remove(&id) {
            if l.up {
                log(&self.cfg, &format!("link to {} ({}) down: {reason}", l.name, PeerId(id)));
                self.events.push(Event::PeerDisconnected { peer: PeerId(id), reason: reason.to_string() });
            }
        }
        if self.games.remove(&id).is_some() {
            self.events.push(Event::GamesChanged);
        }
    }

    fn expire_links(&mut self, now: Instant) {
        let timeout = self.cfg.timing.link_timeout;
        self.initiating.retain(|_, i| now.saturating_duration_since(i.hs.started) <= timeout);
        let stale: Vec<u64> = self.links.iter().filter(|(_, l)| now.saturating_duration_since(l.last_rx) > timeout).map(|(id, _)| *id).collect();
        for id in stale {
            self.drop_link(id, "timed out");
        }
    }

    /// Send what the link's reliable stream has due: new chunks, retransmissions,
    /// and a bare acknowledgement if nothing else carried one.
    fn flush_link(&mut self, id: u64, now: Instant) {
        let Some(l) = self.links.get(&id) else { return };
        if !l.up || self.path_for(l.vip, now).is_none() {
            return;
        }
        let l = self.links.get_mut(&id).expect("present");
        let chunks = l.rel.poll(now);
        let ack_due = l.rel.take_ack_due();
        let (ack, sack) = l.rel.ack_fields();
        let (_, bitmap) = l.rel.ack_bitmap(reliable::RECV_WINDOW);
        let mut bodies: Vec<Body> = chunks.into_iter().map(|chunk| Body::Data { ack, sack, chunk }).collect();
        // Data carries the first 32 bits of the acknowledgement; send the whole
        // bitmap separately when it is longer, or when there is no data to carry it.
        if ack_due && (bodies.is_empty() || bitmap.len() > 4) {
            bodies.push(Body::Ack { ack, bitmap });
        }
        for b in bodies {
            self.send_body(id, &b, now);
        }
    }
}

impl Drop for Endpoint {
    fn drop(&mut self) {
        self.close();
    }
}
