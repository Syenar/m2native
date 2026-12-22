//! Lockstep sessions over an in-memory network: for tests of the simulation and the
//! session protocol without sockets, threads or real time.
//!
//! ```
//! use std::time::{Duration, Instant};
//! use m2_net::mem::MemNet;
//! use m2_net::{PeerId, Session, SessionConfig};
//!
//! let (a, b) = (PeerId(1), PeerId(2));
//! let mut net = MemNet::new();
//! let mut sessions = vec![
//!     Session::host(a, "Ann", SessionConfig::default()),
//!     Session::join(b, "Bob", a, SessionConfig::default()),
//! ];
//! net.connect(&mut sessions, a, b);
//! let t0 = Instant::now();
//! net.run(&mut sessions, t0);
//! sessions[0].start(42, vec![], t0);
//! net.run(&mut sessions, t0 + Duration::from_millis(50));
//! assert!(sessions[1].next_frame().is_some());
//! ```

use std::collections::{BTreeSet, HashMap, VecDeque};
use std::time::Instant;

use crate::endpoint::PeerId;
use crate::lockstep::{Link, Session};

/// Messages in flight between sessions, delivered in order per pair.
#[derive(Default)]
pub struct MemNet {
    inbox: HashMap<PeerId, VecDeque<(PeerId, Vec<u8>)>>,
    links: BTreeSet<(PeerId, PeerId)>,
    /// Messages sent, for tests that count traffic.
    pub sent: u64,
    pub bytes: u64,
}

struct MemLink<'a> {
    net: &'a mut MemNet,
    me: PeerId,
}

impl Link for MemLink<'_> {
    fn send_session(&mut self, to: PeerId, msg: &[u8]) -> bool {
        if !self.net.links.contains(&pair(self.me, to)) {
            return false;
        }
        self.net.sent += 1;
        self.net.bytes += msg.len() as u64;
        self.net.inbox.entry(to).or_default().push_back((self.me, msg.to_vec()));
        true
    }
}

fn pair(a: PeerId, b: PeerId) -> (PeerId, PeerId) {
    if a < b {
        (a, b)
    } else {
        (b, a)
    }
}

fn id_of(s: &Session) -> PeerId {
    s.local_id()
}

impl MemNet {
    pub fn new() -> MemNet {
        MemNet::default()
    }

    /// Link two sessions (both are told).
    pub fn connect(&mut self, sessions: &mut [Session], a: PeerId, b: PeerId) {
        self.links.insert(pair(a, b));
        for s in sessions.iter_mut() {
            if id_of(s) == a {
                s.on_connected(b);
            } else if id_of(s) == b {
                s.on_connected(a);
            }
        }
    }

    /// Cut the link between two sessions: messages in flight are lost, both are told.
    pub fn disconnect(&mut self, sessions: &mut [Session], a: PeerId, b: PeerId) {
        self.links.remove(&pair(a, b));
        for (me, other) in [(a, b), (b, a)] {
            if let Some(q) = self.inbox.get_mut(&me) {
                q.retain(|(from, _)| *from != other);
            }
        }
        for s in sessions.iter_mut() {
            if id_of(s) == a {
                s.on_disconnected(b);
            } else if id_of(s) == b {
                s.on_disconnected(a);
            }
        }
    }

    /// Messages waiting for `to`.
    pub fn pending(&self, to: PeerId) -> usize {
        self.inbox.get(&to).map_or(0, |q| q.len())
    }

    /// Poll one session (it sends what it has).
    pub fn poll(&mut self, s: &mut Session, now: Instant) {
        let me = id_of(s);
        s.poll(now, &mut MemLink { net: self, me });
    }

    /// Hand `s` the messages waiting for it.
    pub fn deliver(&mut self, s: &mut Session) -> usize {
        let me = id_of(s);
        let msgs: Vec<(PeerId, Vec<u8>)> = self.inbox.remove(&me).map(Vec::from).unwrap_or_default();
        let n = msgs.len();
        for (from, m) in msgs {
            s.on_message(from, &m);
        }
        n
    }

    /// Poll every session and deliver messages until nothing moves.
    pub fn run(&mut self, sessions: &mut [Session], now: Instant) {
        for _ in 0..1000 {
            for s in sessions.iter_mut() {
                self.poll(s, now);
            }
            let mut moved = 0;
            for s in sessions.iter_mut() {
                moved += self.deliver(s);
            }
            if moved == 0 {
                for s in sessions.iter_mut() {
                    self.poll(s, now);
                }
                if sessions.iter().all(|s| self.pending(id_of(s)) == 0) {
                    return;
                }
            }
        }
    }

    /// Send what `s` has queued without timers (for leave()).
    pub fn flush_leave(&mut self, s: &mut Session) {
        let me = id_of(s);
        s.leave(&mut MemLink { net: self, me });
    }
}
