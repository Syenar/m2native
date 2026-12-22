//! The bulletin board: public MQTT brokers as a meeting point.
//!
//! Port of m2online's `signal::Signal` and `broker_thread`/`broker_session`. One
//! thread per broker connects (TCP, 5 s timeout), subscribes to the room topic, posts
//! the sealed announce every 3 s (a PINGREQ when there is none), posts the lobby note
//! every 10 s, and passes notes from others to the inbox. All brokers are used at
//! once, so two players never miss each other by picking different ones. A broker
//! that stays silent for 90 s is reconnected, with a backoff of 3 s doubling to 60 s.
//!
//! Changes from m2online: the backoff starts over after a session that worked for a
//! minute; threads stop when the [`Board`] is dropped (with a DISCONNECT); the board
//! can also subscribe to the lobby topic (for the server browser); a board without a
//! room only reads the lobby.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::mqtt;
use crate::room::Room;
use crate::util::{random_u64, Logger};

/// Public MQTT brokers m2online uses (plain TCP, port 1883).
pub const PUBLIC_BROKERS: &[&str] = &["broker.hivemq.com:1883", "broker.emqx.io:1883", "test.mosquitto.org:1883"];

#[derive(Clone)]
pub struct BoardConfig {
    /// `host:port` of each broker.
    pub brokers: Vec<String>,
    /// The room whose topic to use; `None` for a lobby-only board.
    pub room: Option<Room>,
    /// Where lobby notes are posted (and read, with `read_lobby`).
    pub lobby_topic: String,
    /// Also read the lobby topic (the server browser).
    pub read_lobby: bool,
    /// How often the announce is re-posted (m2online: 3 s).
    pub announce_every: Duration,
    /// How often the lobby note is re-posted (m2online: 10 s).
    pub lobby_every: Duration,
    /// Reconnect when nothing arrived for this long (m2online: 90 s).
    pub quiet_timeout: Duration,
    /// First retry delay after a failed session (m2online: 3 s, doubling to 60 s).
    pub backoff: Duration,
    pub log: Logger,
}

impl BoardConfig {
    pub fn new(brokers: Vec<String>, room: Option<Room>, lobby_topic: String, log: Logger) -> BoardConfig {
        BoardConfig {
            brokers,
            room,
            lobby_topic,
            read_lobby: false,
            announce_every: Duration::from_secs(3),
            lobby_every: Duration::from_secs(10),
            quiet_timeout: Duration::from_secs(90),
            backoff: Duration::from_secs(3),
            log,
        }
    }
}

struct Shared {
    cfg: BoardConfig,
    outbox: Mutex<Option<Vec<u8>>>,
    lobby_out: Mutex<Option<Vec<u8>>>,
    inbox: Mutex<Vec<Vec<u8>>>,
    lobby_in: Mutex<Vec<Vec<u8>>>,
    up: AtomicUsize,
    stop: AtomicBool,
}

/// A running board. Dropping it stops its threads.
pub struct Board {
    shared: Arc<Shared>,
    threads: Vec<JoinHandle<()>>,
}

impl Board {
    pub fn start(cfg: BoardConfig) -> Board {
        let brokers = cfg.brokers.clone();
        let shared = Arc::new(Shared {
            cfg,
            outbox: Mutex::new(None),
            lobby_out: Mutex::new(None),
            inbox: Mutex::new(Vec::new()),
            lobby_in: Mutex::new(Vec::new()),
            up: AtomicUsize::new(0),
            stop: AtomicBool::new(false),
        });
        let threads = brokers
            .into_iter()
            .filter_map(|b| {
                let sh = shared.clone();
                std::thread::Builder::new().name(format!("board {b}")).spawn(move || broker_thread(&sh, &b)).ok()
            })
            .collect();
        Board { shared, threads }
    }

    /// Set the (plain) note to keep posting, sealed with the room key.
    pub fn set_announce(&self, plain: Option<Vec<u8>>) {
        *self.shared.outbox.lock().unwrap() = plain;
    }

    /// Set the lobby note (`None`: post nothing).
    pub fn set_lobby(&self, note: Option<Vec<u8>>) {
        *self.shared.lobby_out.lock().unwrap() = note;
    }

    /// Notes from the room (opened), since the last call. Includes our own.
    pub fn take_inbox(&self) -> Vec<Vec<u8>> {
        std::mem::take(&mut *self.shared.inbox.lock().unwrap())
    }

    /// Lobby notes, since the last call (only with `read_lobby`).
    pub fn take_lobby(&self) -> Vec<Vec<u8>> {
        std::mem::take(&mut *self.shared.lobby_in.lock().unwrap())
    }

    /// Brokers currently connected.
    pub fn brokers_up(&self) -> usize {
        self.shared.up.load(Ordering::Relaxed)
    }
}

impl Drop for Board {
    /// Stops the threads. Waits up to half a second for them to say goodbye to their
    /// brokers; a thread still stuck in a DNS lookup or a TCP connect finishes on its
    /// own later, so quitting the game never hangs on a dead broker.
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        let end = Instant::now() + Duration::from_millis(500);
        while self.threads.iter().any(|t| !t.is_finished()) && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(10));
        }
        for t in self.threads.drain(..) {
            if t.is_finished() {
                let _ = t.join();
            }
        }
    }
}

fn sleep_unless_stopped(sh: &Shared, d: Duration) {
    let end = Instant::now() + d;
    while !sh.stop.load(Ordering::Relaxed) && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(50).min(end.saturating_duration_since(Instant::now())));
    }
}

fn broker_thread(sh: &Shared, host: &str) {
    let first = sh.cfg.backoff;
    let mut backoff = first;
    let mut failures = 0u32;
    while !sh.stop.load(Ordering::Relaxed) {
        let started = Instant::now();
        let r = broker_session(sh, host);
        if sh.stop.load(Ordering::Relaxed) {
            break;
        }
        match r {
            Ok(worked) => {
                if worked && started.elapsed() > Duration::from_secs(60) {
                    backoff = first;
                    failures = 0;
                }
            }
            Err(e) => {
                // Log the first failures only, as m2online does.
                if failures < 1 {
                    (sh.cfg.log)(&format!("matchmaking board {host}: {e}"));
                }
                failures += 1;
            }
        }
        sleep_unless_stopped(sh, backoff);
        backoff = (backoff * 2).min(Duration::from_secs(60));
    }
}

/// One connection. Ok(true) if it got as far as CONNACK, Ok(false) on a clean stop.
fn broker_session(sh: &Shared, host: &str) -> std::io::Result<bool> {
    let addr = host
        .to_socket_addrs()?
        .find(|a| matches!(a, SocketAddr::V4(_)))
        .ok_or_else(|| std::io::Error::other("no IPv4 address"))?;
    let mut s = TcpStream::connect_timeout(&addr, Duration::from_secs(5))?;
    s.set_read_timeout(Some(Duration::from_millis(250)))?;
    s.set_write_timeout(Some(Duration::from_secs(5)))?;
    s.set_nodelay(true)?;
    s.write_all(&mqtt::connect(&format!("m2n-{:016x}", random_u64())))?;
    let room_topic = sh.cfg.room.as_ref().map(|r| r.topic().to_string());
    let mut topics: Vec<&str> = Vec::new();
    if let Some(t) = &room_topic {
        topics.push(t);
    }
    if sh.cfg.read_lobby {
        topics.push(&sh.cfg.lobby_topic);
    }
    if !topics.is_empty() {
        s.write_all(&mqtt::subscribe(1, &topics))?;
    }
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    let long_ago = Instant::now().checked_sub(Duration::from_secs(3600)).unwrap_or_else(Instant::now);
    let mut last_pub = long_ago;
    let mut last_lobby = long_ago;
    let mut last_rx = Instant::now();
    let mut connected = false;
    let result = 'session: loop {
        if sh.stop.load(Ordering::Relaxed) {
            let _ = s.write_all(&mqtt::DISCONNECT);
            break Ok(connected);
        }
        if last_pub.elapsed() >= sh.cfg.announce_every {
            last_pub = Instant::now();
            let note = sh.outbox.lock().unwrap().clone();
            let pkt = match (note, &sh.cfg.room, &room_topic) {
                (Some(plain), Some(room), Some(topic)) => mqtt::publish(topic, &room.seal(&plain)),
                _ => mqtt::PINGREQ.to_vec(),
            };
            if let Err(e) = s.write_all(&pkt) {
                break Err(e);
            }
        }
        if last_lobby.elapsed() >= sh.cfg.lobby_every {
            last_lobby = Instant::now();
            let note = sh.lobby_out.lock().unwrap().clone();
            if let Some(note) = note {
                if let Err(e) = s.write_all(&mqtt::publish(&sh.cfg.lobby_topic, &note)) {
                    break Err(e);
                }
            }
        }
        match s.read(&mut chunk) {
            Ok(0) => break Err(std::io::Error::other("closed by broker")),
            Ok(n) => {
                last_rx = Instant::now();
                buf.extend_from_slice(&chunk[..n]);
                if mqtt::announced_len(&buf).is_some_and(|l| l > mqtt::MAX_PACKET) {
                    break Err(std::io::Error::other("oversized packet from broker"));
                }
                while let Some((kind, body)) = mqtt::take(&mut buf) {
                    match kind >> 4 {
                        2 => {
                            // CONNACK
                            if body.get(1) != Some(&0) {
                                break 'session Err(std::io::Error::other("broker refused the connection"));
                            }
                            if !connected {
                                connected = true;
                                sh.up.fetch_add(1, Ordering::Relaxed);
                                (sh.cfg.log)(&format!("matchmaking board {host} connected"));
                            }
                        }
                        3 => {
                            if let Some((topic, payload)) = mqtt::publish_body(kind, &body) {
                                if room_topic.as_deref() == Some(topic.as_str()) {
                                    if let Some(plain) = sh.cfg.room.as_ref().and_then(|r| r.open(payload)) {
                                        push_bounded(&sh.inbox, plain);
                                    }
                                } else if sh.cfg.read_lobby && topic == sh.cfg.lobby_topic {
                                    push_bounded(&sh.lobby_in, payload.to_vec());
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock || e.kind() == std::io::ErrorKind::TimedOut => {}
            Err(e) => break Err(e),
        }
        if last_rx.elapsed() > sh.cfg.quiet_timeout {
            break Err(std::io::Error::other("broker went quiet"));
        }
    };
    if connected {
        sh.up.fetch_sub(1, Ordering::Relaxed);
    }
    result
}

/// Keep at most this many unread notes (a busy public lobby must not grow memory
/// without bound when nobody reads it).
const INBOX_LIMIT: usize = 4096;

fn push_bounded(q: &Mutex<Vec<Vec<u8>>>, v: Vec<u8>) {
    let mut q = q.lock().unwrap();
    if q.len() >= INBOX_LIMIT {
        q.remove(0);
    }
    q.push(v);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mqtt::Broker;
    use crate::room::Namespace;
    use crate::util::no_log;

    fn wait(mut f: impl FnMut() -> bool) -> bool {
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(10) {
            if f() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        false
    }

    fn cfg(brokers: Vec<String>, room: Option<Room>) -> BoardConfig {
        let mut c = BoardConfig::new(brokers, room, Namespace::M2Native.lobby_topic(), no_log());
        c.announce_every = Duration::from_millis(100);
        c.lobby_every = Duration::from_millis(100);
        c.backoff = Duration::from_millis(100);
        c
    }

    #[test]
    fn notes_reach_the_same_room_through_every_broker() {
        let b1 = Broker::start("127.0.0.1:0").unwrap();
        let b2 = Broker::start("127.0.0.1:0").unwrap();
        let brokers = vec![b1.addr().to_string(), b2.addr().to_string()];
        let ns = Namespace::M2Native;
        let a = Board::start(cfg(brokers.clone(), Some(Room::new(ns, "ROOM"))));
        let b = Board::start(cfg(brokers.clone(), Some(Room::new(ns, "ROOM"))));
        let other = Board::start(cfg(brokers.clone(), Some(Room::new(ns, "OTHER"))));
        let mut lc = cfg(brokers, None);
        lc.read_lobby = true;
        let lobby = Board::start(lc);
        assert!(wait(|| a.brokers_up() == 2 && b.brokers_up() == 2 && lobby.brokers_up() == 2));
        a.set_announce(Some(b"from a".to_vec()));
        a.set_lobby(Some(b"{\"v\":1}".to_vec()));
        let mut got = Vec::new();
        assert!(wait(|| {
            got.extend(b.take_inbox());
            got.iter().filter(|n| n.as_slice() == b"from a").count() >= 2
        }), "b hears a through both brokers");
        let mut lob = Vec::new();
        assert!(wait(|| {
            lob.extend(lobby.take_lobby());
            !lob.is_empty()
        }));
        assert_eq!(lob[0], b"{\"v\":1}");
        std::thread::sleep(Duration::from_millis(300));
        assert!(other.take_inbox().is_empty(), "another room hears nothing");
        drop((a, b, other, lobby));
        assert!(wait(|| b1.clients() == 0 && b2.clients() == 0), "boards disconnect when dropped");
    }

    #[test]
    fn unreachable_brokers_are_retried_quietly() {
        // A port nobody listens on: connect fails, the thread backs off, drop is prompt.
        let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
        let board = Board::start(cfg(vec![free.to_string()], Some(Room::new(Namespace::M2Native, "X"))));
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(board.brokers_up(), 0);
        let t = Instant::now();
        drop(board);
        assert!(t.elapsed() < Duration::from_secs(3));
    }
}
