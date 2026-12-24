//! Lockstep sessions over the in-memory network: deterministic, no sockets.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use m2_net::lockstep::{run_ready, Frame, Slot, State};
use m2_net::mem::MemNet;
use m2_net::{PeerId, Session, SessionConfig, SessionEvent, Simulation, StateHasher};

/// A toy deterministic simulation: folds every command into a running state.
#[derive(Default)]
struct Toy {
    state: u64,
    ticks: u32,
    players: BTreeSet<Slot>,
    /// (tick, slot) of every removal.
    removed: Vec<(u32, Slot)>,
    commands: u64,
    /// Corrupt the state after this tick (desync tests).
    corrupt_at: Option<u32>,
}

impl Toy {
    fn new(players: &[Slot]) -> Toy {
        Toy { players: players.iter().copied().collect(), ..Toy::default() }
    }
}

impl Simulation for Toy {
    fn run_tick(&mut self, f: &Frame) {
        assert_eq!(f.tick, self.ticks, "frames run in order, none skipped");
        for (s, _) in &f.left {
            assert!(self.players.remove(s));
            self.removed.push((f.tick, *s));
        }
        for (s, cmds) in &f.inputs {
            assert!(self.players.contains(s), "input from a player who is not in the game");
            for c in cmds {
                self.state = self.state.rotate_left(7) ^ StateHasher::new().u8(*s).bytes(c).finish();
                self.commands += 1;
            }
        }
        self.state = self.state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        if self.corrupt_at == Some(f.tick) {
            self.state ^= 1;
        }
        self.ticks += 1;
    }

    fn state_hash(&self) -> u64 {
        let mut h = StateHasher::new();
        h.u64(self.state).u32(self.ticks);
        for p in &self.players {
            h.u8(*p);
        }
        h.finish()
    }
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }
}

const HOST: PeerId = PeerId(100);

fn cfg() -> SessionConfig {
    SessionConfig { tick: Duration::from_millis(50), input_delay: 3, max_players: 8, stall_timeout: Duration::from_secs(2), build: "b1".into(), password: String::new() }
}

/// Host plus `n` clients, connected and in the lobby.
fn lobby(n: u64, cfg: SessionConfig) -> (MemNet, Vec<Session>, Instant) {
    let mut net = MemNet::new();
    let mut sessions = vec![Session::host(HOST, "Host", cfg.clone())];
    for i in 1..=n {
        sessions.push(Session::join(PeerId(100 + i), &format!("P{i}"), HOST, cfg.clone()));
    }
    for i in 1..=n {
        net.connect(&mut sessions, HOST, PeerId(100 + i));
    }
    let t0 = Instant::now();
    net.run(&mut sessions, t0);
    (net, sessions, t0)
}

fn all_events(sessions: &mut [Session]) -> Vec<Vec<SessionEvent>> {
    sessions.iter_mut().map(|s| s.events()).collect()
}

/// Advance time in 10 ms steps up to `until`; players in `frozen` do not run frames.
#[allow(clippy::too_many_arguments)]
fn play(net: &mut MemNet, sessions: &mut [Session], sims: &mut [Toy], now: &mut Instant, until: Instant, rng: &mut Rng, frozen: &[usize], events: &mut [Vec<SessionEvent>]) {
    while *now < until {
        *now += Duration::from_millis(10);
        net.run(sessions, *now);
        for (i, s) in sessions.iter_mut().enumerate() {
            if frozen.contains(&i) {
                continue;
            }
            if s.state() == &State::Running && rng.next().is_multiple_of(3) {
                let n = rng.next() % 3;
                for _ in 0..n {
                    let len = (rng.next() % 40) as usize;
                    s.submit((0..len).map(|_| rng.next() as u8).collect());
                }
            }
            run_ready(s, &mut sims[i], 10);
        }
        net.run(sessions, *now);
        for (i, s) in sessions.iter_mut().enumerate() {
            events[i].extend(s.events());
        }
    }
}

#[test]
fn players_run_identical_frames() {
    let (mut net, mut sessions, mut now) = lobby(3, cfg());
    let ev = all_events(&mut sessions);
    assert!(ev[1].contains(&SessionEvent::Joined { slot: 1 }));
    assert_eq!(sessions[3].slot(), Some(3));
    assert_eq!(sessions[2].roster().iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["Host", "P1", "P2", "P3"]);

    sessions[0].start(0xfeed, b"map=mp_01".to_vec(), now);
    net.run(&mut sessions, now);
    for s in &sessions {
        assert_eq!(s.state(), &State::Running);
        assert_eq!((s.seed(), s.settings()), (0xfeed, &b"map=mp_01"[..]));
    }
    let mut sims: Vec<Toy> = (0..4).map(|_| Toy::new(&[0, 1, 2, 3])).collect();
    let mut events = vec![Vec::new(); 4];
    let mut rng = Rng(42);
    let end = now + Duration::from_secs(15);
    play(&mut net, &mut sessions, &mut sims, &mut now, end, &mut rng, &[], &mut events);
    // Let the last frames arrive everywhere.
    net.run(&mut sessions, now);
    for (i, s) in sessions.iter_mut().enumerate() {
        run_ready(s, &mut sims[i], 10);
    }

    let ticks = sims[0].ticks;
    assert!((290..=301).contains(&ticks), "15 s at 50 ms per tick, got {ticks}");
    for (i, sim) in sims.iter().enumerate() {
        assert_eq!(sim.ticks, ticks, "player {i} ran every sealed frame");
        assert_eq!(sim.state, sims[0].state, "player {i} has the same state");
        assert_eq!(sim.commands, sims[0].commands);
    }
    assert!(sims[0].commands > 500, "commands from every player went through ({})", sims[0].commands);
    for e in &events {
        assert!(!e.iter().any(|e| matches!(e, SessionEvent::Desync { .. })), "{e:?}");
    }
}

#[test]
fn a_desync_is_reported_to_everyone() {
    let (mut net, mut sessions, mut now) = lobby(2, cfg());
    sessions[0].start(1, Vec::new(), now);
    let mut sims: Vec<Toy> = (0..3).map(|_| Toy::new(&[0, 1, 2])).collect();
    sims[2].corrupt_at = Some(95);
    let mut events = vec![Vec::new(); 3];
    let end = now + Duration::from_secs(8);
    play(&mut net, &mut sessions, &mut sims, &mut now, end, &mut Rng(7), &[], &mut events);
    // Hashes every 10 ticks: the first one after the corruption is tick 100.
    let want = SessionEvent::Desync { tick: 100, slots: vec![2] };
    assert!(events[0].contains(&want), "host: {:?}", events[0]);
    assert!(events[1].contains(&want), "other player: {:?}", events[1]);
    assert!(events[2].contains(&want), "the player out of step: {:?}", events[2]);
    assert!(!events[0].iter().any(|e| matches!(e, SessionEvent::Desync { tick, .. } if *tick < 100)));
}

#[test]
fn a_player_who_leaves_is_removed_at_the_same_tick_everywhere() {
    let (mut net, mut sessions, mut now) = lobby(2, cfg());
    sessions[0].start(1, Vec::new(), now);
    let mut sims: Vec<Toy> = (0..3).map(|_| Toy::new(&[0, 1, 2])).collect();
    let mut events = vec![Vec::new(); 3];
    let mut rng = Rng(9);
    let mid = now + Duration::from_secs(3);
    play(&mut net, &mut sessions, &mut sims, &mut now, mid, &mut rng, &[], &mut events);
    net.flush_leave(&mut sessions[1]);
    assert_eq!(sessions[1].state(), &State::Ended("left".into()));
    let end = now + Duration::from_secs(3);
    play(&mut net, &mut sessions, &mut sims, &mut now, end, &mut rng, &[1], &mut events);
    net.run(&mut sessions, now);
    run_ready(&mut sessions[2], &mut sims[2], 10);

    assert_eq!(sims[0].removed.len(), 1);
    assert_eq!(sims[0].removed, sims[2].removed, "same tick on every machine");
    assert_eq!(sims[0].removed[0].1, 1);
    assert_eq!(sims[0].state, sims[2].state);
    assert_eq!(sessions[0].roster().len(), 2);
    assert_eq!(sessions[2].roster().iter().map(|p| p.slot).collect::<Vec<_>>(), [0, 2]);
}

#[test]
fn a_player_who_stops_sending_is_dropped_and_the_game_goes_on() {
    let (mut net, mut sessions, mut now) = lobby(2, cfg());
    sessions[0].start(1, Vec::new(), now);
    let mut sims: Vec<Toy> = (0..3).map(|_| Toy::new(&[0, 1, 2])).collect();
    let mut events = vec![Vec::new(); 3];
    let mut rng = Rng(11);
    let mid = now + Duration::from_secs(2);
    play(&mut net, &mut sessions, &mut sims, &mut now, mid, &mut rng, &[], &mut events);
    let before = sims[0].ticks;
    // Player 2's game hangs: it takes no frames, so sends no input.
    let hang = now + Duration::from_millis(1500);
    play(&mut net, &mut sessions, &mut sims, &mut now, hang, &mut rng, &[2], &mut events);
    assert!(sims[0].ticks <= before + 4, "the others wait for the missing input");
    assert!(sessions[0].waiting_for().contains(&2));
    let end = now + Duration::from_secs(3);
    play(&mut net, &mut sessions, &mut sims, &mut now, end, &mut rng, &[2], &mut events);
    assert!(sims[0].ticks > before + 30, "after the stall timeout the game goes on without it");
    assert_eq!(sims[0].removed.len(), 1);
    assert_eq!(sims[0].removed[0].1, 2);
    assert_eq!(sims[0].removed, sims[1].removed);
    assert_eq!(sims[0].state, sims[1].state);
    // The frozen player learns it was dropped once it looks again.
    assert!(matches!(sessions[2].state(), State::Ended(why) if why.contains("dropped")), "{:?}", sessions[2].state());
}

#[test]
fn the_host_turns_players_away() {
    let mut c = cfg();
    c.password = "secret".into();
    c.max_players = 2;
    let mut net = MemNet::new();
    let ok = SessionConfig { password: "secret".into(), ..cfg() };
    let mut sessions = vec![
        Session::host(HOST, "Host", c),
        Session::join(PeerId(1), "Wrong password", HOST, SessionConfig { password: "nope".into(), ..cfg() }),
        Session::join(PeerId(2), "Other build", HOST, SessionConfig { build: "b2".into(), ..ok.clone() }),
        Session::join(PeerId(3), "First", HOST, ok.clone()),
        Session::join(PeerId(4), "Too many", HOST, ok.clone()),
    ];
    for i in 1..=4 {
        net.connect(&mut sessions, HOST, PeerId(i));
        net.run(&mut sessions, Instant::now());
    }
    let ev = all_events(&mut sessions);
    assert!(ev[1].contains(&SessionEvent::Rejected("wrong password".into())), "{:?}", ev[1]);
    assert!(ev[2].contains(&SessionEvent::Rejected("different game version".into())));
    assert!(ev[3].contains(&SessionEvent::Joined { slot: 1 }));
    assert!(ev[4].contains(&SessionEvent::Rejected("the game is full".into())));
    assert_eq!(sessions[0].roster().len(), 2);

    // After the start nobody joins.
    let now = Instant::now();
    sessions[0].start(5, Vec::new(), now);
    sessions.push(Session::join(PeerId(5), "Late", HOST, ok));
    net.connect(&mut sessions, HOST, PeerId(5));
    net.run(&mut sessions, now);
    assert!(sessions[5].events().contains(&SessionEvent::Rejected("the game has already started".into())));
}

#[test]
fn lobby_chat_kick_and_disconnect() {
    let (mut net, mut sessions, now) = lobby(3, cfg());
    all_events(&mut sessions);
    sessions[1].send_custom(b"hello from 1");
    sessions[0].send_custom(b"hello from host");
    net.run(&mut sessions, now);
    let ev = all_events(&mut sessions);
    assert!(ev[0].contains(&SessionEvent::Custom { from: 1, data: b"hello from 1".to_vec() }));
    assert!(ev[2].contains(&SessionEvent::Custom { from: 1, data: b"hello from 1".to_vec() }));
    assert!(ev[3].contains(&SessionEvent::Custom { from: 0, data: b"hello from host".to_vec() }));
    assert!(!ev[1].iter().any(|e| matches!(e, SessionEvent::Custom { from: 1, .. })), "not echoed to the sender");

    sessions[0].kick(2, "kicked");
    net.run(&mut sessions, now);
    assert_eq!(sessions[2].state(), &State::Ended("kicked".into()));
    net.disconnect(&mut sessions, HOST, PeerId(103));
    net.run(&mut sessions, now);
    let ev = all_events(&mut sessions);
    assert!(ev[0].iter().any(|e| matches!(e, SessionEvent::PlayerLeft { slot: 3, reason, .. } if reason == "connection lost")));
    assert_eq!(sessions[1].roster().iter().map(|p| p.slot).collect::<Vec<_>>(), [0, 1]);
    assert_eq!(sessions[3].state(), &State::Ended("the host left".into()));
}

#[test]
fn the_host_removes_players_who_send_too_much() {
    let (mut net, mut sessions, mut now) = lobby(3, cfg());
    all_events(&mut sessions);
    // Player 1 floods the lobby chat: past its budget it is removed.
    for _ in 0..100 {
        sessions[1].send_custom(&[7; 60_000]);
    }
    sessions[2].send_custom(b"just chatting");
    net.run(&mut sessions, now);
    assert_eq!(sessions[1].state(), &State::Ended("sent too much".into()));
    let ev = all_events(&mut sessions);
    assert!(ev[3].contains(&SessionEvent::Custom { from: 2, data: b"just chatting".to_vec() }));
    let relayed = ev[3].iter().filter(|e| matches!(e, SessionEvent::Custom { from: 1, .. })).count();
    assert!(relayed < 100, "not everything was relayed ({relayed})");
    assert_eq!(sessions[0].roster().iter().map(|p| p.slot).collect::<Vec<_>>(), [0, 2, 3]);

    // In the game, a player who sends more than MAX_INPUT_BYTES of commands for
    // one tick leaves at the same tick on every machine.
    sessions[0].start(3, Vec::new(), now);
    let mut sims: Vec<Toy> = (0..4).map(|_| Toy::new(&[0, 2, 3])).collect();
    let mut events = vec![Vec::new(); 4];
    let mut rng = Rng(5);
    let mid = now + Duration::from_secs(1);
    play(&mut net, &mut sessions, &mut sims, &mut now, mid, &mut rng, &[1], &mut events);
    let mut big = vec![0x06];
    big.extend_from_slice(&(sims[0].ticks + 4).to_be_bytes());
    big.extend_from_slice(&2u16.to_be_bytes());
    for _ in 0..2 {
        big.extend_from_slice(&40_000u16.to_be_bytes());
        big.extend_from_slice(&[1; 40_000]);
    }
    assert!(big.len() > m2_net::lockstep::MAX_INPUT_BYTES);
    sessions[0].on_message(PeerId(103), &big);
    let end = now + Duration::from_secs(1);
    play(&mut net, &mut sessions, &mut sims, &mut now, end, &mut rng, &[1], &mut events);
    assert_eq!(sims[0].removed.len(), 1);
    assert_eq!(sims[0].removed[0].1, 3);
    assert_eq!(sims[0].removed, sims[2].removed, "same tick on every machine");
    assert_eq!(sims[0].state, sims[2].state);
    assert!(sims[0].ticks > 30);
}

#[test]
fn when_the_host_leaves_the_game_ends() {
    let (mut net, mut sessions, now) = lobby(2, cfg());
    sessions[0].start(1, Vec::new(), now);
    net.run(&mut sessions, now);
    net.flush_leave(&mut sessions[0]);
    net.run(&mut sessions, now);
    for s in &sessions[1..] {
        assert_eq!(s.state(), &State::Ended("the host ended the game".into()));
    }
}

#[test]
fn a_slow_start_does_not_race_to_catch_up() {
    let (mut net, mut sessions, now) = lobby(1, cfg());
    sessions[0].start(1, Vec::new(), now);
    // Nobody polls for 2 s (a loading screen), then normal play.
    let later = now + Duration::from_secs(2);
    net.run(&mut sessions, later);
    let mut sims: Vec<Toy> = (0..2).map(|_| Toy::new(&[0, 1])).collect();
    for (i, s) in sessions.iter_mut().enumerate() {
        run_ready(s, &mut sims[i], 0);
    }
    // Only the first ticks (no input needed yet) could be sealed in the burst.
    assert!(sims[0].ticks <= 4, "{}", sims[0].ticks);
}

fn toy_bytes(t: &Toy) -> Vec<u8> {
    let mut v = t.state.to_be_bytes().to_vec();
    v.extend_from_slice(&t.ticks.to_be_bytes());
    v.extend(t.players.iter().copied());
    v
}

fn toy_load(t: &mut Toy, b: &[u8]) {
    t.state = u64::from_be_bytes(b[0..8].try_into().unwrap());
    t.ticks = u32::from_be_bytes(b[8..12].try_into().unwrap());
    t.players = b[12..].iter().copied().collect();
    t.corrupt_at = None;
}

/// The sync restore (GameStateConfirmSyncRestore): after a desync the host holds
/// the game, sends its state, every player loads it and the game goes on in step.
#[test]
fn a_desync_is_mended_by_restoring_the_hosts_state() {
    let (mut net, mut sessions, mut now) = lobby(2, cfg());
    sessions[0].start(3, Vec::new(), now);
    let mut sims: Vec<Toy> = (0..3).map(|_| Toy::new(&[0, 1, 2])).collect();
    sims[2].corrupt_at = Some(95);
    let mut rng = Rng(11);
    let mut held: Option<u32> = None;
    let mut sent = false;
    let mut waits = [false; 3];
    let mut restores = [0u32; 3];
    let mut resumed = None;
    let end = now + Duration::from_secs(20);
    while now < end {
        now += Duration::from_millis(10);
        net.run(&mut sessions, now);
        for (i, s) in sessions.iter_mut().enumerate() {
            if s.state() == &State::Running && rng.next().is_multiple_of(3) {
                s.submit(vec![rng.next() as u8; 5]);
            }
            for e in s.events() {
                match e {
                    SessionEvent::Desync { .. } if i == 0 && held.is_none() => held = s.hold_for_restore(),
                    SessionEvent::SyncWait { .. } => waits[i] = true,
                    SessionEvent::Restore { tick, state } => {
                        toy_load(&mut sims[i], &state);
                        assert_eq!(sims[i].ticks, tick + 1);
                        restores[i] += 1;
                        s.restored(tick);
                    }
                    SessionEvent::Resumed { tick } => resumed = Some(tick),
                    _ => {}
                }
            }
            if let (0, Some(t), false) = (i, held, sent) {
                // Run to the held tick, then send the state.
                run_ready(s, &mut sims[0], 10);
                if sims[0].ticks == t + 1 {
                    s.send_restore(&toy_bytes(&sims[0]));
                    sent = true;
                }
                continue;
            }
            run_ready(s, &mut sims[i], 10);
        }
    }
    net.run(&mut sessions, now);
    for (i, s) in sessions.iter_mut().enumerate() {
        run_ready(s, &mut sims[i], 10);
    }
    let t = held.expect("the host held the game");
    assert!(t >= 100, "held after the desync at 100: {t}");
    assert_eq!(resumed, Some(t), "the game went on after the restore");
    assert_eq!(&waits[1..], &[true, true], "the players were told to wait");
    assert_eq!(&restores[1..], &[1, 1]);
    assert!(sims[0].ticks > t + 100, "ticks after the restore: {}", sims[0].ticks);
    for (i, sim) in sims.iter().enumerate() {
        assert_eq!((sim.ticks, sim.state), (sims[0].ticks, sims[0].state), "player {i} is back in step");
    }
    for s in &sessions {
        assert_eq!(s.state(), &State::Running);
    }
}
