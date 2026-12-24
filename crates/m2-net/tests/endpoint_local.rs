//! Endpoints talking over loopback: a local MQTT broker and STUN server stand in for
//! the public ones, and a local relay for m2relay. Nothing leaves 127.0.0.1.

use std::collections::HashMap;
use std::net::{SocketAddr, SocketAddrV4, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use m2_net::endpoint::{Path, Timing};
use m2_net::lockstep::{run_ready, Frame, State};
use m2_net::mqtt::Broker;
use m2_net::relay::{Relay, RelayServer, DATA_IN};
use m2_net::stun::StunServer;
use m2_net::util::no_log;
use m2_net::{frame, secure};
use m2_net::{Config, Endpoint, Event, GameInfo, Namespace, PeerId, Room, ServerBrowser, Session, SessionConfig, SessionEvent, Simulation, StateHasher};

// Timeouts are a few times the real-time needs: the full workspace suite runs
// many test binaries at once, and a starved thread once let a direct link time
// out mid-test.
fn timing() -> Timing {
    Timing {
        tick: Duration::from_millis(50),
        direct_timeout: Duration::from_secs(6),
        member_timeout: Duration::from_secs(12),
        link_timeout: Duration::from_secs(15),
        relay_silence: Duration::from_secs(15),
        stun_retry: Duration::from_millis(200),
        stun_refresh: Duration::from_secs(3),
        announce_every: Duration::from_millis(150),
        lobby_every: Duration::from_millis(300),
        board_backoff: Duration::from_millis(200),
    }
}

struct Net {
    brokers: Vec<Broker>,
    stun: StunServer,
}

impl Net {
    fn start(brokers: usize) -> Net {
        Net { brokers: (0..brokers).map(|_| Broker::start("127.0.0.1:0").unwrap()).collect(), stun: StunServer::start("127.0.0.1:0").unwrap() }
    }

    fn broker_addrs(&self) -> Vec<String> {
        self.brokers.iter().map(|b| b.addr().to_string()).collect()
    }

    fn config(&self, room: &str, name: &str) -> Config {
        let mut c = Config::new(room, name);
        c.brokers = self.broker_addrs();
        c.stun = vec![self.stun.addr().to_string()];
        c.bind = "127.0.0.1:0".into();
        c.timing = timing();
        c
    }
}

fn relay_config(relay: SocketAddrV4, room: &str, name: &str, p2p: bool) -> Config {
    let mut c = Config::new(room, name);
    c.relay = Some(relay.to_string());
    c.brokers = Vec::new();
    c.stun = Vec::new();
    c.p2p = p2p;
    c.bind = "127.0.0.1:0".into();
    c.timing = timing();
    c
}

/// Poll every endpoint until `done` or the time is up; collects their events.
fn poll_until(eps: &mut [Endpoint], events: &mut [Vec<Event>], secs: u64, mut done: impl FnMut(&[Endpoint], &[Vec<Event>]) -> bool) -> bool {
    let end = Instant::now() + Duration::from_secs(secs);
    loop {
        for (i, e) in eps.iter_mut().enumerate() {
            events[i].extend(e.poll(Instant::now()));
        }
        if done(eps, events) {
            return true;
        }
        if Instant::now() > end {
            return false;
        }
        thread::sleep(Duration::from_millis(2));
    }
}

fn all_linked(eps: &[Endpoint], n: usize) -> bool {
    eps.iter().all(|e| e.connected().len() == n)
}

fn messages(events: &[Event], channel: u8) -> Vec<Vec<u8>> {
    events
        .iter()
        .filter_map(|e| match e {
            Event::Message { channel: c, data, .. } if *c == channel => Some(data.clone()),
            _ => None,
        })
        .collect()
}

fn payloads(n: usize, seed: u8) -> Vec<Vec<u8>> {
    (0..n)
        .map(|i| {
            let len = match i % 7 {
                0 => 0,
                1 => 3000,
                2 => 20_000,
                _ => i * 13 % 900,
            };
            (0..len).map(|j| (j as u8).wrapping_mul(31).wrapping_add(i as u8) ^ seed).collect()
        })
        .collect()
}

#[test]
fn serverless_players_find_each_other_and_talk() {
    let net = Net::start(2);
    let mut eps: Vec<Endpoint> = ["Ann", "Bob", "Cid"].iter().map(|n| Endpoint::new(net.config("alpha", n)).unwrap()).collect();
    // Same code, other room: a different namespace, and a different code.
    let mut c = net.config("alpha", "Old");
    c.namespace = Namespace::M2Online;
    eps.push(Endpoint::new(c).unwrap());
    eps.push(Endpoint::new(net.config("beta", "Dee")).unwrap());
    let mut events = vec![Vec::new(); eps.len()];
    // Linked, and every note arrived (a path can be found before the note).
    let ready = |e: &[Endpoint], _: &[Vec<Event>]| all_linked(&e[..3], 2) && e[..3].iter().all(|e| e.members().iter().filter(|m| m.name != "?").count() == 2);
    assert!(poll_until(&mut eps, &mut events, 20, ready), "links: {:?}", eps.iter().map(|e| e.links()).collect::<Vec<_>>());
    assert_eq!(eps[0].room().code(), "ALPHA");
    for e in &eps[..3] {
        assert!(e.brokers_up() >= 1);
        assert_eq!(e.public_addr(), Some(e.local_addr()), "STUN over loopback reports the socket itself");
        for l in e.links() {
            assert!(matches!(l.path, Some(Path::Direct(_))), "{l:?}");
        }
    }
    assert!(events[0].iter().any(|e| matches!(e, Event::PublicAddress(_))));
    assert!(events[0].iter().any(|e| matches!(e, Event::MemberFound { name, .. } if name == "Bob")));
    assert!(events[0].iter().any(|e| matches!(e, Event::DirectPath { .. })));
    let names: Vec<String> = eps[0].connected().iter().map(|p| eps[0].peer_name(*p).unwrap().to_string()).collect();
    assert!(names.contains(&"Bob".to_string()) && names.contains(&"Cid".to_string()), "{names:?}");

    // Reliable ordered messages, both ways.
    let (a, b, c) = (eps[0].id(), eps[1].id(), eps[2].id());
    let to_b = payloads(150, 1);
    let to_c = payloads(60, 2);
    for (i, m) in to_b.iter().enumerate() {
        eps[0].send(b, 7, m).unwrap();
        if i < to_c.len() {
            eps[0].send(c, 7, &to_c[i]).unwrap();
        }
    }
    eps[1].send(a, 9, b"back").unwrap();
    let start = events.iter().map(|e| e.len()).collect::<Vec<_>>();
    assert!(poll_until(&mut eps, &mut events, 20, |_, ev| messages(&ev[1][start[1]..], 7).len() == to_b.len()
        && messages(&ev[2][start[2]..], 7).len() == to_c.len()
        && messages(&ev[0][start[0]..], 9).len() == 1));
    assert_eq!(messages(&events[1][start[1]..], 7), to_b);
    assert_eq!(messages(&events[2][start[2]..], 7), to_c);
    assert!(events[1].iter().any(|e| matches!(e, Event::Message { from, channel: 7, .. } if *from == a)));

    // The other rooms saw nobody.
    for (i, e) in eps.iter().enumerate().skip(3) {
        assert!(e.members().is_empty() && e.links().is_empty(), "room {} saw {:?}", i, e.members());
    }
    assert!(eps[0].members().iter().all(|m| m.name != "Old" && m.name != "Dee"));
    assert_eq!(eps[0].send(a, 7, b"self"), Err(m2_net::endpoint::SendError::NotConnected(a)));
    assert_eq!(eps[0].send(b, 0, b"x"), Err(m2_net::endpoint::SendError::ReservedChannel));
}

#[test]
fn an_address_clash_is_settled() {
    let net = Net::start(1);
    let mut eps: Vec<Endpoint> = ["Ann", "Bob"]
        .iter()
        .map(|n| {
            let mut c = net.config("clash", n);
            c.vip = Some(7);
            Endpoint::new(c).unwrap()
        })
        .collect();
    let mut events = vec![Vec::new(); 2];
    assert!(poll_until(&mut eps, &mut events, 20, |e, _| all_linked(e, 1)));
    assert_ne!(eps[0].vip(), eps[1].vip());
    // The one with the higher id moved.
    let mover = if eps[0].id() > eps[1].id() { 0 } else { 1 };
    assert_eq!(eps[1 - mover].vip(), 7);
    assert!(events[mover].iter().any(|e| matches!(e, Event::Address(v) if *v != 7)));
}

#[test]
fn players_behind_the_relay_talk_through_it() {
    let relay = RelayServer::start("127.0.0.1:0", no_log()).unwrap();
    let mut eps: Vec<Endpoint> = ["Ann", "Bob"].iter().map(|n| Endpoint::new(relay_config(relay.addr(), "relayed", n, false)).unwrap()).collect();
    let mut events = vec![Vec::new(); 2];
    assert!(poll_until(&mut eps, &mut events, 20, |e, _| all_linked(e, 1)));
    for e in &eps {
        assert!(e.is_relay_mode());
        assert!(e.vip() != 0);
        assert_eq!(e.links()[0].path, Some(Path::Relay));
    }
    assert!(events[0].iter().any(|e| matches!(e, Event::MemberFound { name, .. } if name == "Bob")));
    assert!(!events[0].iter().any(|e| matches!(e, Event::DirectPath { .. })), "p2p is off");
    let b = eps[1].id();
    let msgs = payloads(80, 3);
    for m in &msgs {
        eps[0].send(b, 4, m).unwrap();
    }
    assert!(poll_until(&mut eps, &mut events, 20, |_, ev| messages(&ev[1], 4).len() == msgs.len()));
    assert_eq!(messages(&events[1], 4), msgs);

    // With p2p on, players behind the relay still punch a direct path.
    let mut eps2: Vec<Endpoint> = ["Cid", "Dee"].iter().map(|n| Endpoint::new(relay_config(relay.addr(), "punched", n, true)).unwrap()).collect();
    let mut events2 = vec![Vec::new(); 2];
    assert!(poll_until(&mut eps2, &mut events2, 20, |e, _| all_linked(e, 1) && e.iter().all(|e| matches!(e.links()[0].path, Some(Path::Direct(_))))));
    assert!(events2[0].iter().any(|e| matches!(e, Event::DirectPath { .. })));
}

#[test]
fn a_full_relay_room_says_so() {
    let relay = RelayServer::start("127.0.0.1:0", no_log()).unwrap();
    let mut eps: Vec<Endpoint> = (0..9).map(|i| Endpoint::new(relay_config(relay.addr(), "crowd", &format!("P{i}"), false)).unwrap()).collect();
    let mut events = vec![Vec::new(); 9];
    assert!(poll_until(&mut eps, &mut events, 20, |_, ev| ev.iter().any(|e| e.contains(&Event::RelayError("room full".into())))));
    assert_eq!(eps.iter().filter(|e| e.vip() != 0).count(), 8);
}

/// A relay that loses, on purpose, a share of the packets it forwards.
fn lossy_relay(loss_percent: u64, stop: Arc<AtomicBool>, dropped: Arc<AtomicU64>) -> SocketAddrV4 {
    let sock = UdpSocket::bind("127.0.0.1:0").unwrap();
    sock.set_read_timeout(Some(Duration::from_millis(20))).unwrap();
    let addr = match sock.local_addr().unwrap() {
        SocketAddr::V4(a) => a,
        _ => unreachable!(),
    };
    thread::spawn(move || {
        let mut relay = Relay::new(no_log());
        let mut buf = [0u8; 2048];
        let mut x = 0x9e37_79b9_7f4a_7c15u64;
        while !stop.load(Ordering::Relaxed) {
            if let Ok((n, SocketAddr::V4(from))) = sock.recv_from(&mut buf) {
                for (pkt, to) in relay.handle(&buf[..n], from, Instant::now()) {
                    x ^= x << 13;
                    x ^= x >> 7;
                    x ^= x << 17;
                    if pkt[0] == DATA_IN && x % 100 < loss_percent {
                        dropped.fetch_add(1, Ordering::Relaxed);
                        continue;
                    }
                    let _ = sock.send_to(&pkt, to);
                }
            }
        }
    });
    addr
}

#[test]
fn messages_survive_a_lossy_path() {
    let stop = Arc::new(AtomicBool::new(false));
    let dropped = Arc::new(AtomicU64::new(0));
    let relay = lossy_relay(25, stop.clone(), dropped.clone());
    let mut eps: Vec<Endpoint> = ["Ann", "Bob"].iter().map(|n| Endpoint::new(relay_config(relay, "lossy", n, false)).unwrap()).collect();
    let mut events = vec![Vec::new(); 2];
    assert!(poll_until(&mut eps, &mut events, 30, |e, _| all_linked(e, 1)));
    let (a, b) = (eps[0].id(), eps[1].id());
    let to_b = payloads(120, 4);
    let to_a = payloads(60, 5);
    for m in &to_b {
        eps[0].send(b, 3, m).unwrap();
    }
    for m in &to_a {
        eps[1].send(a, 3, m).unwrap();
    }
    assert!(poll_until(&mut eps, &mut events, 60, |_, ev| messages(&ev[1], 3).len() == to_b.len() && messages(&ev[0], 3).len() == to_a.len()));
    stop.store(true, Ordering::Relaxed);
    assert_eq!(messages(&events[1], 3), to_b);
    assert_eq!(messages(&events[0], 3), to_a);
    assert!(dropped.load(Ordering::Relaxed) > 50);
    assert!(eps[0].links()[0].retransmits > 0);
}

/// A relay that keeps a copy of every packet it forwards between players, and
/// delivers each one twice and a damaged copy of it as well.
fn meddling_relay(stop: Arc<AtomicBool>, seen: Arc<Mutex<Vec<Vec<u8>>>>) -> SocketAddrV4 {
    let sock = UdpSocket::bind("127.0.0.1:0").unwrap();
    sock.set_read_timeout(Some(Duration::from_millis(20))).unwrap();
    let addr = match sock.local_addr().unwrap() {
        SocketAddr::V4(a) => a,
        _ => unreachable!(),
    };
    thread::spawn(move || {
        let mut relay = Relay::new(no_log());
        let mut buf = [0u8; 2048];
        while !stop.load(Ordering::Relaxed) {
            if let Ok((n, SocketAddr::V4(from))) = sock.recv_from(&mut buf) {
                for (pkt, to) in relay.handle(&buf[..n], from, Instant::now()) {
                    let _ = sock.send_to(&pkt, to);
                    if pkt[0] == DATA_IN {
                        let _ = sock.send_to(&pkt, to);
                        let mut bad = pkt.clone();
                        let last = bad.len() - 1;
                        bad[last] ^= 0x20;
                        let _ = sock.send_to(&bad, to);
                        seen.lock().unwrap().push(pkt);
                    }
                }
            }
        }
    });
    addr
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

#[test]
fn traffic_is_sealed_and_tampering_is_refused() {
    let stop = Arc::new(AtomicBool::new(false));
    let seen = Arc::new(Mutex::new(Vec::new()));
    let relay = meddling_relay(stop.clone(), seen.clone());
    let names = ["Annabelle Longname", "Bartholomew Longname"];
    let mut eps: Vec<Endpoint> = names.iter().map(|n| Endpoint::new(relay_config(relay, "sealed", n, false)).unwrap()).collect();
    let mut events = vec![Vec::new(); 2];
    assert!(poll_until(&mut eps, &mut events, 30, |e, _| all_linked(e, 1)));
    let b = eps[1].id();
    let sent: Vec<Vec<u8>> = (0..60).map(|i| [b"SECRET ORDERS FOR THE KING ".as_slice(), &[i as u8; 3000]].concat()).collect();
    for m in &sent {
        eps[0].send(b, 4, m).unwrap();
    }
    assert!(poll_until(&mut eps, &mut events, 30, |_, ev| messages(&ev[1], 4).len() >= sent.len()));
    // A moment more for any duplicate to show up.
    poll_until(&mut eps, &mut events, 1, |_, _| false);
    stop.store(true, Ordering::Relaxed);
    // Every message once, in order, despite every packet arriving twice and damaged.
    assert_eq!(messages(&events[1], 4), sent);
    assert_eq!(eps[0].connected(), vec![b]);
    // The relay saw no plaintext: neither the messages nor the names.
    let seen = seen.lock().unwrap();
    assert!(seen.len() > 100);
    for p in seen.iter() {
        assert!(!contains(p, b"SECRET ORDERS"));
        for n in names {
            assert!(!contains(p, n.as_bytes()));
        }
    }
}

/// A player in the room driven by hand over the relay, to misbehave.
struct Eve {
    sock: UdpSocket,
    relay: SocketAddrV4,
    token: u32,
    to: u8,
}

impl Eve {
    fn join(relay: SocketAddrV4, room: &str, target: &str) -> Eve {
        let sock = UdpSocket::bind("127.0.0.1:0").unwrap();
        sock.set_read_timeout(Some(Duration::from_millis(50))).unwrap();
        let mut buf = [0u8; 2048];
        for _ in 0..100 {
            sock.send_to(&m2_net::relay::enc_join(&Namespace::M2Native.relay_room(room), "Eve", "127.0.0.1:1".parse().unwrap()), relay).unwrap();
            while let Ok((n, _)) = sock.recv_from(&mut buf) {
                if let Some(w) = m2_net::relay::dec_welcome(&buf[..n]) {
                    if let Some(p) = w.peers.iter().find(|p| p.name == target) {
                        sock.set_nonblocking(true).unwrap();
                        return Eve { sock, relay, token: w.token, to: p.vip };
                    }
                }
            }
        }
        panic!("no welcome");
    }

    fn send(&self, payload: &[u8]) {
        let _ = self.sock.send_to(&m2_net::relay::enc_data(self.token, self.to, m2_net::relay::APP_PORT, m2_net::relay::APP_PORT, payload), self.relay);
    }

    /// Packets from the target that arrived.
    fn recv(&self) -> Vec<frame::Packet> {
        let mut out = Vec::new();
        let mut buf = [0u8; 2048];
        while let Ok((n, _)) = self.sock.recv_from(&mut buf) {
            if buf[0] == DATA_IN {
                if let Some((src, _, _, payload)) = m2_net::relay::dec_game(&buf[1..n]) {
                    if src == self.to {
                        out.extend(frame::decode(payload));
                    }
                }
            }
        }
        out
    }

    /// Handshake with the target as `claimed`: the session.
    fn handshake(&self, eps: &mut [Endpoint], events: &mut [Vec<Event>], key: &[u8; 32], claimed: u64, target: u64) -> secure::Session {
        let (hs, m1) = secure::Handshake::initiate(key, Instant::now()).unwrap();
        self.send(&frame::encode(&frame::Packet { src: claimed, dst: target, kind: frame::Kind::Hello1(m1) }));
        let mut answer = None;
        assert!(poll_until(eps, events, 10, |_, _| {
            for p in self.recv() {
                if let frame::Kind::Hello2(m) = p.kind {
                    if p.dst == claimed {
                        answer = Some(m);
                    }
                }
            }
            answer.is_some()
        }));
        hs.finish(&answer.unwrap()).unwrap()
    }

    /// Answer the target's handshake as `me`: the session.
    fn answer(&self, eps: &mut [Endpoint], events: &mut [Vec<Event>], key: &[u8; 32], me: u64) -> (secure::Session, u64) {
        let mut done = None;
        assert!(poll_until(eps, events, 10, |_, _| {
            for p in self.recv() {
                if let frame::Kind::Hello1(m) = p.kind {
                    let (s, m2) = secure::Handshake::respond(key, &m).unwrap();
                    self.send(&frame::encode(&frame::Packet { src: me, dst: p.src, kind: frame::Kind::Hello2(m2) }));
                    done = Some((s, p.src));
                }
            }
            done.is_some()
        }));
        done.unwrap()
    }

    fn sealed(&self, s: &mut secure::Session, src: u64, dst: u64, body: &frame::Body) {
        let (counter, ct) = s.seal(&frame::encode_body(body));
        self.send(&frame::encode(&frame::Packet { src, dst, kind: frame::Kind::Sealed { counter, ct } }));
    }
}

#[test]
fn a_room_member_can_neither_pose_as_another_nor_flood() {
    let relay = RelayServer::start("127.0.0.1:0", no_log()).unwrap();
    let mut eps: Vec<Endpoint> = ["Ann", "Bob"]
        .iter()
        .map(|n| {
            let mut c = relay_config(relay.addr(), "hostile", n, false);
            c.limits.packets = 300.0;
            c.limits.packet_burst = 300.0;
            Endpoint::new(c).unwrap()
        })
        .collect();
    let mut events = vec![Vec::new(); 2];
    assert!(poll_until(&mut eps, &mut events, 30, |e, _| all_linked(e, 1)));
    let (ann, bob) = (eps[0].id(), eps[1].id());
    let key = *Room::new(Namespace::M2Native, "hostile").link_key();
    let eve = Eve::join(relay.addr(), "hostile", "Bob");
    let me = secure::Identity::generate();

    // Eve knows the room code: as herself she links like anyone in the room.
    let (mut s, from) = eve.answer(&mut eps, &mut events, &key, me.id());
    assert_eq!(from, bob.0);
    let sig = me.sign(&secure::auth_message(s.hash(), me.id(), bob.0));
    let hello = frame::Hello { time_ms: 0, proto: frame::PROTO, name: "Eve".into(), key: me.public(), sig };
    assert!(poll_until(&mut eps, &mut events, 10, |e, _| {
        eve.sealed(&mut s, me.id(), bob.0, &frame::Body::Ping(hello.clone()));
        e[1].is_connected(PeerId(me.id()))
    }));

    // She completes a handshake claiming Ann's id, but cannot prove it: Bob
    // keeps his link with the real Ann.
    let mut s = eve.handshake(&mut eps, &mut events, &key, ann.0, bob.0);
    let sig = me.sign(&secure::auth_message(s.hash(), ann.0, bob.0));
    let hello = frame::Hello { time_ms: 0, proto: frame::PROTO, name: "Ann".into(), key: me.public(), sig };
    for _ in 0..5 {
        eve.sealed(&mut s, ann.0, bob.0, &frame::Body::Ping(hello.clone()));
    }
    poll_until(&mut eps, &mut events, 1, |_, _| false);
    assert!(eps[1].is_connected(ann));
    assert!(!events[1].iter().any(|e| matches!(e, Event::PeerDisconnected { .. })), "{:?}", events[1]);
    eps[0].send(bob, 4, b"still me").unwrap();
    assert!(poll_until(&mut eps, &mut events, 10, |_, ev| messages(&ev[1], 4) == [b"still me".to_vec()]));

    // Then she floods Bob: her link is dropped, Ann's is not.
    // (In bursts between polls: a socket's receive buffer holds only so much.)
    let flooding = Event::PeerDisconnected { peer: PeerId(me.id()), reason: "flooding".into() };
    let mut i = 0u64;
    assert!(
        poll_until(&mut eps, &mut events, 10, |_, ev| {
            for _ in 0..100 {
                i += 1;
                eve.send(&frame::encode(&frame::Packet { src: me.id(), dst: bob.0, kind: frame::Kind::Sealed { counter: i, ct: vec![0; 100] } }));
            }
            ev[1].contains(&flooding)
        }),
        "{:?}",
        events[1]
    );
    assert!(eps[1].dropped().0 > 300);
    assert_eq!(eps[1].connected(), vec![ann]);
    eps[0].send(bob, 4, b"after the flood").unwrap();
    assert!(poll_until(&mut eps, &mut events, 10, |_, ev| messages(&ev[1], 4).len() == 2));
}

#[test]
fn hosted_games_reach_the_room_and_the_server_browser() {
    let net = Net::start(1);
    let mut browser = ServerBrowser::start(net.broker_addrs(), Namespace::M2Native, no_log());
    // PUBLIC is listed by default.
    let mut eps: Vec<Endpoint> = ["Ann", "Bob"].iter().map(|n| Endpoint::new(net.config("", n)).unwrap()).collect();
    let mut events = vec![Vec::new(); 2];
    assert!(poll_until(&mut eps, &mut events, 20, |e, _| all_linked(e, 1)));
    let game = GameInfo { name: "Duel".into(), map: "mp_01".into(), players: 1, max_players: 2, password: false };
    eps[0].set_hosting(Some(game.clone()));
    let host = eps[0].id();
    assert!(poll_until(&mut eps, &mut events, 20, |e, _| e[1].games() == vec![(host, game.clone())]));
    assert!(events[1].contains(&Event::GamesChanged));

    let found = poll_until(&mut [], &mut [], 20, |_, _| {
        browser.poll(Instant::now());
        for e in eps.iter_mut() {
            e.poll(Instant::now());
        }
        let rooms = browser.rooms(Instant::now());
        rooms.iter().any(|r| r.room == "PUBLIC" && r.players.len() == 2 && r.hosting.iter().any(|(n, g)| n == "Ann" && g.name == "Duel"))
    });
    assert!(found, "{:?}", browser.rooms(Instant::now()));

    eps[0].set_hosting(None);
    assert!(poll_until(&mut eps, &mut events, 20, |e, _| e[1].games().is_empty()));
}

#[test]
fn a_player_who_quits_is_gone_at_once() {
    let net = Net::start(1);
    let mut eps: Vec<Endpoint> = ["Ann", "Bob"].iter().map(|n| Endpoint::new(net.config("bye", n)).unwrap()).collect();
    let mut events = vec![Vec::new(); 2];
    assert!(poll_until(&mut eps, &mut events, 20, |e, _| all_linked(e, 1)));
    let bob = eps.pop().unwrap();
    let bob_id = bob.id();
    let t = Instant::now();
    drop(bob);
    assert!(poll_until(&mut eps, &mut events, 3, |e, _| e[0].connected().is_empty()));
    assert!(t.elapsed() < timing().link_timeout, "BYE, not a time-out");
    assert!(events[0].iter().any(|e| matches!(e, Event::PeerDisconnected { peer, reason } if *peer == bob_id && reason == "left")));
}

// ------------------------------------------------------------------ lockstep

#[derive(Default)]
struct Counter {
    ticks: u32,
    sum: u64,
    left: Vec<(u32, u8)>,
    /// The state after every tick.
    history: Vec<u64>,
    /// Corrupt the state after this tick (desync tests).
    corrupt_at: Option<u32>,
}

impl Counter {
    /// The state as bytes, padded to `pad` bytes (a world save stands in).
    fn save(&self, pad: usize) -> Vec<u8> {
        let mut v = Vec::new();
        v.extend_from_slice(&self.ticks.to_be_bytes());
        v.extend_from_slice(&self.sum.to_be_bytes());
        v.extend_from_slice(&(self.history.len() as u32).to_be_bytes());
        for h in &self.history {
            v.extend_from_slice(&h.to_be_bytes());
        }
        v.extend((0..pad).map(|i| (i * 7 % 251) as u8));
        v
    }

    fn load(&mut self, b: &[u8]) {
        self.ticks = u32::from_be_bytes(b[0..4].try_into().unwrap());
        self.sum = u64::from_be_bytes(b[4..12].try_into().unwrap());
        let n = u32::from_be_bytes(b[12..16].try_into().unwrap()) as usize;
        self.history = (0..n).map(|i| u64::from_be_bytes(b[16 + 8 * i..24 + 8 * i].try_into().unwrap())).collect();
    }
}

impl Simulation for Counter {
    fn run_tick(&mut self, f: &Frame) {
        assert_eq!(f.tick, self.ticks);
        for (s, _) in &f.left {
            self.left.push((f.tick, *s));
        }
        for (s, cmds) in &f.inputs {
            for c in cmds {
                self.sum = self.sum.rotate_left(3) ^ StateHasher::new().u8(*s).bytes(c).finish();
            }
        }
        if self.corrupt_at == Some(f.tick) {
            self.sum ^= 1;
        }
        self.ticks += 1;
        self.history.push(self.sum);
    }
    fn state_hash(&self) -> u64 {
        StateHasher::new().u64(self.sum).u32(self.ticks).finish()
    }
}

fn step(sessions: &mut [Session], eps: &mut [Endpoint], sims: &mut [Counter], sevents: &mut [Vec<SessionEvent>], play: bool) {
    let now = Instant::now();
    for i in 0..sessions.len() {
        sessions[i].pump(&mut eps[i], now);
        if play && sessions[i].state() == &State::Running {
            sessions[i].submit(format!("cmd {i} {}", sims[i].ticks).into_bytes());
            run_ready(&mut sessions[i], &mut sims[i], 5);
        }
        sevents[i].extend(sessions[i].events());
    }
    thread::sleep(Duration::from_millis(2));
}

#[test]
fn a_lockstep_game_over_real_links() {
    let net = Net::start(1);
    let mut eps: Vec<Endpoint> = ["Host", "P1", "P2"].iter().map(|n| Endpoint::new(net.config("lockstep", n)).unwrap()).collect();
    let mut events = vec![Vec::new(); 3];
    assert!(poll_until(&mut eps, &mut events, 20, |e, _| all_linked(e, 2)));
    let host = eps[0].id();
    let cfg = SessionConfig { tick: Duration::from_millis(20), input_delay: 5, build: "test".into(), ..SessionConfig::default() };
    let mut sessions = vec![Session::host(host, "Host", cfg.clone())];
    for e in &eps[1..] {
        sessions.push(Session::join(e.id(), e.name(), host, cfg.clone()));
    }
    let mut sims: Vec<Counter> = (0..3).map(|_| Counter::default()).collect();
    let mut sevents: Vec<Vec<SessionEvent>> = vec![Vec::new(); 3];
    let deadline = Instant::now() + Duration::from_secs(20);
    while sessions[0].roster().len() < 3 && Instant::now() < deadline {
        step(&mut sessions, &mut eps, &mut sims, &mut sevents, false);
    }
    assert_eq!(sessions[0].roster().len(), 3, "both players joined the lobby");
    sessions[0].start(99, b"settings".to_vec(), Instant::now());
    let deadline = Instant::now() + Duration::from_secs(30);
    while sims[0].ticks < 150 && Instant::now() < deadline {
        step(&mut sessions, &mut eps, &mut sims, &mut sevents, true);
    }
    assert!(sims[0].ticks >= 150, "host ran {} ticks", sims[0].ticks);
    // P2 leaves; the others go on without it.
    let mut p2 = sessions.pop().unwrap();
    let mut ep2 = eps.pop().unwrap();
    let p2_sim = sims.pop().unwrap();
    p2.leave(&mut ep2);
    let _ = ep2.poll(Instant::now());
    let deadline = Instant::now() + Duration::from_secs(20);
    while sims[0].left.is_empty() && Instant::now() < deadline {
        step(&mut sessions, &mut eps, &mut sims, &mut sevents, true);
    }
    let target = sims[0].ticks + 20;
    while (sims[0].ticks < target || sims[1].ticks < target) && Instant::now() < deadline {
        step(&mut sessions, &mut eps, &mut sims, &mut sevents, true);
    }
    let t = sims[0].ticks.min(sims[1].ticks);
    assert!(t >= target, "the game went on");
    assert_eq!(sims[0].left.len(), 1);
    assert_eq!(sims[0].left, sims[1].left);
    assert_eq!(sims[0].left[0].1, 2);
    // Every machine went through the same states.
    assert_eq!(sims[0].history[..t as usize], sims[1].history[..t as usize]);
    let n = p2_sim.history.len();
    assert!(n >= 150 && p2_sim.history[..] == sims[0].history[..n]);
    for e in &sevents {
        assert!(!e.iter().any(|e| matches!(e, SessionEvent::Desync { .. })), "{e:?}");
    }
    assert!(sevents[1].iter().any(|e| matches!(e, SessionEvent::Started { seed: 99, .. })));
    let host_peers: HashMap<PeerId, String> = sessions[0].roster().into_iter().map(|p| (p.peer, p.name)).collect();
    assert_eq!(host_peers.len(), 2);
}

#[test]
fn a_desync_is_mended_over_encrypted_links() {
    let net = Net::start(1);
    let mut eps: Vec<Endpoint> = ["Host", "P1", "P2"].iter().map(|n| Endpoint::new(net.config("restore", n)).unwrap()).collect();
    let mut events = vec![Vec::new(); 3];
    assert!(poll_until(&mut eps, &mut events, 20, |e, _| all_linked(e, 2)));
    let host = eps[0].id();
    let cfg = SessionConfig { tick: Duration::from_millis(20), input_delay: 5, build: "test".into(), ..SessionConfig::default() };
    let mut sessions = vec![Session::host(host, "Host", cfg.clone())];
    for e in &eps[1..] {
        sessions.push(Session::join(e.id(), e.name(), host, cfg.clone()));
    }
    let mut sims: Vec<Counter> = (0..3).map(|_| Counter::default()).collect();
    sims[2].corrupt_at = Some(60);
    let deadline = Instant::now() + Duration::from_secs(20);
    while sessions[0].roster().len() < 3 && Instant::now() < deadline {
        let now = Instant::now();
        for i in 0..3 {
            sessions[i].pump(&mut eps[i], now);
            sessions[i].events();
        }
        thread::sleep(Duration::from_millis(2));
    }
    sessions[0].start(7, Vec::new(), Instant::now());
    let (mut held, mut sent, mut resumed) = (None, false, None);
    let mut restores = [0u32; 3];
    let deadline = Instant::now() + Duration::from_secs(60);
    while Instant::now() < deadline && !(resumed.is_some() && sims.iter().all(|s| s.ticks > held.unwrap_or(0) + 100)) {
        let now = Instant::now();
        for i in 0..3 {
            sessions[i].pump(&mut eps[i], now);
            for e in sessions[i].events() {
                match e {
                    SessionEvent::Desync { .. } if i == 0 && held.is_none() => held = sessions[0].hold_for_restore(),
                    SessionEvent::Restore { tick, state } => {
                        sims[i].load(&state);
                        assert_eq!(sims[i].ticks, tick + 1);
                        restores[i] += 1;
                        sessions[i].restored(tick);
                    }
                    SessionEvent::Resumed { tick } => resumed = Some(tick),
                    _ => {}
                }
            }
            if sessions[i].state() == &State::Running {
                sessions[i].submit(format!("cmd {i} {}", sims[i].ticks).into_bytes());
            }
            run_ready(&mut sessions[i], &mut sims[i], 5);
            if let (0, Some(t), false) = (i, held, sent) {
                if sims[0].ticks == t + 1 {
                    // 700 KB: three RESTORE parts, some 650 sealed chunks each way.
                    sessions[0].send_restore(&sims[0].save(700_000));
                    sent = true;
                }
            }
        }
        thread::sleep(Duration::from_millis(2));
    }
    let t = held.expect("the host held the game after the desync");
    assert!(t >= 60);
    assert_eq!(resumed, Some(t));
    assert_eq!(&restores[1..], &[1, 1]);
    let n = sims.iter().map(|s| s.history.len()).min().unwrap();
    assert!(n > t as usize + 100, "ran {n} ticks");
    for s in &sims[1..] {
        assert_eq!(s.history[..n], sims[0].history[..n], "back in step");
    }
}
