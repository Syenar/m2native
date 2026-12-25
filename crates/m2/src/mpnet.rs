//! A multiplayer game from the game's side: the room (m2-net's endpoint),
//! the hosted games in it (the server list), the lobby of one game (seats,
//! places, ready, chat, the options) and the lockstep session that runs it
//! (docs/net.md "Playing from the game").
//!
//! The lobby follows the original's flow (MultiplayerLobbyWindow 0x5e8620,
//! MultiplayerFractionWindow 0x5ee5d0, OnStartMultiplayerGameAction
//! 0x5f0540): the host creates a game on a mission; players join it and
//! pick a place (FractionItemClickAction), clients press Ready, the host
//! Start once every client is ready (`#uiStartMissionMP_inactivehint`); with
//! places left empty the host is asked first (`#uiBotMissionStart`). Then
//! every machine loads the mission ("Waiting for rival Kings",
//! `#uiLoadWait4Players`, ClientReadyToStartGame) and the host starts the
//! lockstep session once all have loaded.
//!
//! Lobby messages travel as the session's CUSTOM data (relayed by the
//! host): a tag byte [`TAG`] and a postcard-encoded [`Msg`]. The host owns
//! the [`Setup`] and sends it to everyone after every change.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use anyhow::Result;
use m2_net::lockstep::{Frame, Slot, State};
use m2_net::{Config, Endpoint, Event as NetEvent, GameInfo, PeerId, Session, SessionConfig, SessionEvent, Timing};
use serde::{Deserialize, Serialize};

/// First byte of the port's lobby messages in CUSTOM data.
pub const TAG: u8 = 0x4c;
/// Room chat between players not in a game (as `m2net room`).
pub const ROOM_CHAT: u8 = 2;
/// Lockstep ticks between state hashes.
pub const HASH_EVERY: u32 = 20;

/// How to reach the room.
#[derive(Debug, Clone)]
pub struct NetOpts {
    pub room: String,
    pub name: String,
    /// Empty: the public brokers.
    pub brokers: Vec<String>,
    /// Empty: the public STUN servers.
    pub stun: Vec<String>,
    pub relay: Option<String>,
    pub listed: Option<bool>,
    pub bind: String,
    /// Faster announces and timeouts (tests on one machine).
    pub fast: bool,
    /// Real time of one lockstep tick; the world steps 50 ms each.
    pub tick: Duration,
    pub input_delay: u32,
    /// A player without input this long is dropped.
    pub stall: Duration,
}

impl NetOpts {
    /// The player's `m2native.ini` (room, name, relay, brokers, listed).
    pub fn from_config() -> NetOpts {
        let c = m2_launch::config::Config::load_default();
        NetOpts {
            room: c.room(),
            name: c.name(),
            brokers: c.brokers(),
            stun: Vec::new(),
            relay: c.relay(),
            listed: c.listed(),
            bind: "0.0.0.0:0".into(),
            fast: false,
            tick: Duration::from_millis(crate::world::TICK_MS as u64),
            input_delay: 4,
            stall: Duration::from_secs(30),
        }
    }

    fn endpoint(&self) -> Config {
        let mut c = Config::new(&self.room, &self.name);
        if !self.brokers.is_empty() {
            c.brokers = self.brokers.clone();
        }
        if !self.stun.is_empty() {
            c.stun = self.stun.clone();
        }
        c.relay = self.relay.clone();
        c.listed = self.listed;
        c.bind = self.bind.clone();
        if self.fast {
            c.timing = Timing {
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
            };
        }
        c
    }
}

/// One player in a game's lobby.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Seat {
    pub slot: Slot,
    pub name: String,
    /// Place (0-based human kingdom of the map), None: not chosen.
    pub place: Option<u8>,
    pub ready: bool,
    /// `SelectRaceHuman` / `SelectRaceMonster` (0: human).
    pub race: u8,
    /// The mission is loaded on this player's machine.
    pub loaded: bool,
}

/// What the host decides and shares.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default)]
pub struct Setup {
    /// Map folder (`map/multiplayer_missions/mp_01`).
    pub map: String,
    /// The server name (SERVER_NAME_POPUP).
    pub title: String,
    pub places: u8,
    pub flag_limit: u32,
    /// `BUT_zero_flags`: hide flags with zero reward.
    pub zero_flags: bool,
    pub seats: Vec<Seat>,
    /// The randomizer mode (the create-server popup's `but_random`;
    /// `Game::Multiplayer::IsRandomizerMode` reads session +0xa0 in
    /// Multiplayer.dll 0x1000b220) [O].
    pub random: bool,
    /// Set by the host's Start: every machine loads the mission with it.
    pub launch: Option<u64>,
}

impl Setup {
    pub fn seat(&self, slot: Slot) -> Option<&Seat> {
        self.seats.iter().find(|s| s.slot == slot)
    }

    fn seat_mut(&mut self, slot: Slot) -> Option<&mut Seat> {
        self.seats.iter_mut().find(|s| s.slot == slot)
    }

    pub fn taken(&self, place: u8) -> Option<&Seat> {
        self.seats.iter().find(|s| s.place == Some(place))
    }

    fn free_place(&self) -> Option<u8> {
        (0..self.places).find(|p| self.taken(*p).is_none())
    }

    /// Slot -> place of every seated player.
    pub fn assignment(&self) -> BTreeMap<u8, u8> {
        self.seats.iter().filter_map(|s| s.place.map(|p| (s.slot, p))).collect()
    }

    /// Every client is ready and every player has a place (the Start
    /// button's condition).
    pub fn all_ready(&self) -> bool {
        self.seats.iter().all(|s| (s.slot == 0 || s.ready) && s.place.is_some())
    }

    pub fn encode(&self) -> Vec<u8> {
        postcard::to_allocvec(self).unwrap_or_default()
    }

    pub fn decode(b: &[u8]) -> Option<Setup> {
        postcard::from_bytes(b).ok()
    }
}

/// A lobby message.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub enum Msg {
    Setup(Setup),
    Pick(u8),
    Ready(bool),
    Race(u8),
    /// Chat line; `team` for BUTTON_sendTEAM.
    Chat { team: bool, text: String },
    Loaded,
}

fn encode(m: &Msg) -> Vec<u8> {
    let mut v = vec![TAG];
    v.extend(postcard::to_allocvec(m).unwrap_or_default());
    v
}

fn decode(b: &[u8]) -> Option<Msg> {
    (b.first() == Some(&TAG)).then(|| postcard::from_bytes(&b[1..]).ok()).flatten()
}

/// Where the player is.
#[derive(Debug, Clone, PartialEq)]
pub enum Phase {
    /// In the room, choosing or creating a game.
    Room,
    /// Asked to join, waiting for the host's answer.
    Joining,
    /// In a game's lobby.
    Lobby,
    /// Start was given: load the mission with this seed, then call
    /// [`MpNet::loaded`].
    Load(u64),
    /// Loaded; waiting for the others.
    Waiting,
    Running,
    /// The game ended or we left it (the reason).
    Over(String),
}

/// What the front end shows.
#[derive(Debug, Clone, PartialEq)]
pub enum Note {
    Chat { name: String, text: String },
    Joined(String),
    Left(String),
    Rejected(String),
    /// Some players' state differs from the host's after `tick`
    /// (`#uiOutOfSync`).
    Desync { tick: u32, slots: Vec<Slot> },
    Ended(String),
    /// The host holds the game to restore its state (`#uiSyncWaitingMessage`).
    SyncWait { tick: u32 },
    /// The host's state after `tick` (a world save): load it, then call
    /// [`MpNet::restored`].
    Restore { tick: u32, state: Vec<u8> },
    /// Host: everyone has the restored state; the game goes on.
    Resumed { tick: u32 },
}

pub struct MpNet {
    pub ep: Endpoint,
    pub opts: NetOpts,
    pub session: Option<Session>,
    pub setup: Setup,
    pub phase: Phase,
    pub notes: Vec<Note>,
    /// Chat lines shown (name, text).
    pub chat: Vec<(String, String)>,
    /// Ticks out of step (from DESYNC).
    pub desyncs: Vec<(u32, Vec<Slot>)>,
    /// The state hashes reported (tick, hash), for the front end to take.
    pub hashes: Vec<(u32, u64)>,
    password: String,
}

impl MpNet {
    pub fn connect(opts: NetOpts) -> Result<MpNet> {
        let ep = Endpoint::new(opts.endpoint())?;
        Ok(MpNet { ep, opts, session: None, setup: Setup::default(), phase: Phase::Room, notes: Vec::new(), chat: Vec::new(), desyncs: Vec::new(), hashes: Vec::new(), password: String::new() })
    }

    pub fn is_host(&self) -> bool {
        self.session.as_ref().is_some_and(Session::is_host)
    }

    pub fn my_slot(&self) -> Option<Slot> {
        self.session.as_ref().and_then(Session::slot)
    }

    pub fn my_seat(&self) -> Option<&Seat> {
        self.my_slot().and_then(|s| self.setup.seat(s))
    }

    /// The games hosted in the room: (host, game, ping in ms).
    pub fn games(&self) -> Vec<(PeerId, GameInfo, Option<u32>)> {
        let links = self.ep.links();
        self.ep.games().into_iter().map(|(p, g)| (p, g, links.iter().find(|l| l.peer == p).and_then(|l| l.rtt).map(|d| d.as_millis() as u32))).collect()
    }

    /// Everyone linked in the room (LIST_players).
    pub fn room_players(&self) -> Vec<String> {
        let mut v = vec![self.ep.name().to_owned()];
        v.extend(self.ep.links().into_iter().filter(|l| l.up).map(|l| l.name));
        v
    }

    fn session_config(&self, places: u8, password: &str) -> SessionConfig {
        SessionConfig {
            tick: self.opts.tick,
            input_delay: self.opts.input_delay,
            max_players: places.max(1),
            stall_timeout: self.opts.stall,
            build: build_string(),
            password: password.to_owned(),
        }
    }

    /// CreateSessionAction then Server_CreateSessionAction: host a game of
    /// `map` (with `places` places) named `title`.
    pub fn host(&mut self, map: &str, places: u8, title: &str, password: &str) {
        let cfg = self.session_config(places, password);
        let name = self.ep.name().to_owned();
        self.session = Some(Session::host(self.ep.id(), &name, cfg));
        self.password = password.to_owned();
        self.setup = Setup { map: map.to_owned(), title: title.to_owned(), places, flag_limit: crate::world::mp::DEFAULT_FLAG_LIMIT, zero_flags: false, random: false, seats: Vec::new(), launch: None };
        let place = self.setup.free_place();
        self.setup.seats.push(Seat { slot: 0, name, place, ready: false, race: 0, loaded: false });
        self.phase = Phase::Lobby;
        self.advertise();
    }

    /// JoinSessionAction: join the game `host` hosts.
    pub fn join(&mut self, host: PeerId, password: &str) {
        let places = self.ep.games().iter().find(|(p, _)| *p == host).map_or(4, |(_, g)| g.max_players as u8);
        let cfg = self.session_config(places, password);
        let name = self.ep.name().to_owned();
        self.session = Some(Session::join(self.ep.id(), &name, host, cfg));
        self.phase = Phase::Joining;
    }

    /// LeaveLobbyAction / CancelMultiplayerGameAction / leaving a running
    /// game: back to the room.
    pub fn leave(&mut self) {
        if let Some(s) = &mut self.session {
            s.leave(&mut self.ep);
        }
        self.session = None;
        self.ep.set_hosting(None);
        self.setup = Setup::default();
        self.phase = Phase::Room;
    }

    /// Quit the network for good (BYE to everyone).
    pub fn close(&mut self) {
        self.leave();
        self.ep.close();
    }

    fn advertise(&mut self) {
        if !self.is_host() {
            return;
        }
        let g = if self.setup.launch.is_some() || matches!(self.phase, Phase::Running | Phase::Waiting | Phase::Load(_)) {
            None
        } else {
            let map = self.setup.map.rsplit('/').next().unwrap_or("").to_owned();
            Some(GameInfo { name: self.setup.title.clone(), map, players: self.setup.seats.len() as u32, max_players: self.setup.places as u32, password: !self.password.is_empty() })
        };
        self.ep.set_hosting(g);
    }

    fn send(&mut self, m: &Msg) {
        if let Some(s) = &mut self.session {
            s.send_custom(&encode(m));
        }
    }

    /// Host: share the setup after a change.
    fn share(&mut self) {
        if self.is_host() {
            let m = Msg::Setup(self.setup.clone());
            self.send(&m);
            self.advertise();
        }
    }

    /// FractionItemClickAction: take place `p` (if free).
    pub fn pick(&mut self, p: u8) {
        if self.is_host() {
            self.apply(0, Msg::Pick(p));
        } else {
            self.send(&Msg::Pick(p));
        }
    }

    /// ReadyMultiplayerGameAction (clients).
    pub fn set_ready(&mut self, on: bool) {
        if self.is_host() {
            return;
        }
        self.send(&Msg::Ready(on));
    }

    pub fn set_race(&mut self, race: u8) {
        if self.is_host() {
            self.apply(0, Msg::Race(race));
        } else {
            self.send(&Msg::Race(race));
        }
    }

    /// Host: the flag limit (COUNTER_flag_count) and BUT_zero_flags.
    pub fn set_options(&mut self, flag_limit: u32, zero_flags: bool) {
        if self.is_host() && self.setup.launch.is_none() {
            self.setup.flag_limit = flag_limit.clamp(1, 99);
            self.setup.zero_flags = zero_flags;
            self.share();
        }
    }

    /// SendChatMessageAction: in a game to its players, else to the room.
    pub fn say(&mut self, text: &str, team: bool) {
        let text: String = text.chars().take(200).collect();
        if text.trim().is_empty() {
            return;
        }
        let me = self.ep.name().to_owned();
        self.chat.push((me, text.clone()));
        if self.session.is_some() {
            self.send(&Msg::Chat { team, text });
        } else {
            for p in self.ep.connected() {
                let _ = self.ep.send(p, ROOM_CHAT, text.as_bytes());
            }
        }
    }

    /// Host, StartMultiplayerGameAction: every machine loads the mission
    /// with `seed`.
    pub fn launch(&mut self, seed: u64) -> bool {
        if !self.is_host() || !self.setup.all_ready() || self.setup.launch.is_some() {
            return false;
        }
        self.setup.launch = Some(seed);
        self.phase = Phase::Load(seed);
        self.share();
        true
    }

    /// Run `f` (loading the mission) while a thread keeps polling `nets`.
    /// A load takes many seconds on a busy machine; unpolled, the others'
    /// silence outlasts the member and link timeouts and each side drops
    /// the other before the session starts.
    pub fn polling_while<R>(nets: &mut [&mut MpNet], f: impl FnOnce() -> R) -> R {
        use std::sync::atomic::{AtomicBool, Ordering};
        let done = AtomicBool::new(false);
        std::thread::scope(|s| {
            s.spawn(|| {
                while !done.load(Ordering::Acquire) {
                    for n in nets.iter_mut() {
                        n.poll(Instant::now());
                    }
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
            });
            let r = f();
            done.store(true, Ordering::Release);
            r
        })
    }

    /// The mission is loaded here (ClientReadyToStartGame).
    pub fn loaded(&mut self) {
        if !matches!(self.phase, Phase::Load(_)) {
            return;
        }
        self.phase = Phase::Waiting;
        if self.is_host() {
            self.apply(0, Msg::Loaded);
        } else {
            self.send(&Msg::Loaded);
        }
    }

    /// A lobby message from `from` (the host applies requests).
    fn apply(&mut self, from: Slot, m: Msg) {
        let host = self.is_host();
        match m {
            Msg::Setup(s) if !host && from == 0 => {
                if let (Some(seed), None) = (s.launch, self.setup.launch) {
                    self.phase = Phase::Load(seed);
                }
                self.setup = s;
            }
            Msg::Chat { text, .. } => {
                let name = self.setup.seat(from).map(|s| s.name.clone()).unwrap_or_else(|| format!("#{from}"));
                self.chat.push((name.clone(), text.clone()));
                self.notes.push(Note::Chat { name, text });
            }
            _ if !host || self.setup.launch.is_some() && m != Msg::Loaded => {}
            Msg::Pick(p) => {
                if p < self.setup.places && self.setup.taken(p).is_none() {
                    if let Some(s) = self.setup.seat_mut(from) {
                        s.place = Some(p);
                        s.ready = false;
                    }
                    self.share();
                }
            }
            Msg::Ready(on) => {
                if let Some(s) = self.setup.seat_mut(from) {
                    s.ready = on && s.place.is_some();
                }
                self.share();
            }
            Msg::Race(r) => {
                if let Some(s) = self.setup.seat_mut(from) {
                    s.race = r.min(1);
                }
                self.share();
            }
            Msg::Loaded => {
                if let Some(s) = self.setup.seat_mut(from) {
                    s.loaded = true;
                }
                self.share();
                self.try_start();
            }
            Msg::Setup(_) => {}
        }
    }

    /// Host: start the session once every machine has loaded.
    fn try_start(&mut self) {
        let (Some(seed), true) = (self.setup.launch, self.setup.seats.iter().all(|s| s.loaded)) else { return };
        let settings = self.setup.encode();
        if let Some(s) = &mut self.session {
            if s.state() == &State::Lobby {
                s.start(seed, settings, Instant::now());
            }
        }
    }

    /// Host: the session's roster changed (a player joined or left the lobby).
    fn roster_changed(&mut self) {
        let Some(s) = &self.session else { return };
        let roster = s.roster();
        let before: Vec<Slot> = self.setup.seats.iter().map(|s| s.slot).collect();
        self.setup.seats.retain(|seat| roster.iter().any(|p| p.slot == seat.slot));
        for p in roster {
            if !before.contains(&p.slot) {
                let place = self.setup.free_place();
                self.setup.seats.push(Seat { slot: p.slot, name: p.name.clone(), place, ready: false, race: 0, loaded: false });
                self.notes.push(Note::Joined(p.name));
            }
        }
        self.share();
    }

    /// Poll the network; call every frame.
    pub fn poll(&mut self, now: Instant) {
        let evs = match &mut self.session {
            Some(s) => s.pump(&mut self.ep, now),
            None => self.ep.poll(now),
        };
        for e in evs {
            if let NetEvent::Message { from, channel: ROOM_CHAT, data } = e {
                let name = self.ep.peer_name(from).unwrap_or("?").to_owned();
                let text = String::from_utf8_lossy(&data).into_owned();
                if self.session.is_none() {
                    self.chat.push((name.clone(), text.clone()));
                    self.notes.push(Note::Chat { name, text });
                }
            }
        }
        let sevs = self.session.as_mut().map(Session::events).unwrap_or_default();
        for e in sevs {
            match e {
                SessionEvent::Joined { .. } => self.phase = Phase::Lobby,
                SessionEvent::Rejected(why) => {
                    self.notes.push(Note::Rejected(why));
                    self.session = None;
                    self.phase = Phase::Room;
                }
                SessionEvent::RosterChanged => self.roster_changed(),
                SessionEvent::PlayerLeft { name, .. } => {
                    self.notes.push(Note::Left(name));
                    self.roster_changed();
                }
                SessionEvent::Started { .. } => self.phase = Phase::Running,
                SessionEvent::Desync { tick, slots } => {
                    self.desyncs.push((tick, slots.clone()));
                    self.notes.push(Note::Desync { tick, slots });
                }
                SessionEvent::Custom { from, data } => {
                    if let Some(m) = decode(&data) {
                        self.apply(from, m);
                    }
                }
                SessionEvent::SyncWait { tick } => self.notes.push(Note::SyncWait { tick }),
                SessionEvent::Restore { tick, state } => match inflate(&state) {
                    Some(state) => self.notes.push(Note::Restore { tick, state }),
                    None => self.notes.push(Note::Ended("the host's state could not be read".into())),
                },
                SessionEvent::Resumed { tick } => self.notes.push(Note::Resumed { tick }),
                SessionEvent::Ended(why) => {
                    self.notes.push(Note::Ended(why.clone()));
                    self.session = None;
                    self.ep.set_hosting(None);
                    self.phase = Phase::Over(why);
                }
            }
        }
    }

    /// Running: give a command for a coming tick.
    pub fn submit(&mut self, cmd: Vec<u8>) {
        if let Some(s) = &mut self.session {
            s.submit(cmd);
        }
    }

    /// Running: the next sealed tick, if there is one.
    pub fn next_frame(&mut self) -> Option<Frame> {
        self.session.as_mut()?.next_frame()
    }

    /// Host: hold the game for a sync restore; the tick to run to before
    /// [`MpNet::send_restore`].
    pub fn hold_for_restore(&mut self) -> Option<u32> {
        self.session.as_mut()?.hold_for_restore()
    }

    /// Host: send the world's state after the held tick to everyone.
    pub fn send_restore(&mut self, state: &[u8]) {
        let packed = deflate(state);
        if let Some(s) = &mut self.session {
            s.send_restore(&packed);
        }
    }

    /// Client: the restored state after `tick` is loaded.
    pub fn restored(&mut self, tick: u32) {
        if let Some(s) = &mut self.session {
            s.restored(tick);
        }
    }

    pub fn report_hash(&mut self, tick: u32, hash: u64) {
        if let Some(s) = &mut self.session {
            s.report_hash(tick, hash);
        }
    }

    /// Host: the players holding up the next tick.
    pub fn waiting_for(&self) -> Vec<String> {
        let Some(s) = &self.session else { return Vec::new() };
        s.waiting_for().iter().filter_map(|w| self.setup.seat(*w).map(|s| s.name.clone())).collect()
    }
}

fn deflate(b: &[u8]) -> Vec<u8> {
    use std::io::Write;
    let mut e = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
    let _ = e.write_all(b);
    e.finish().unwrap_or_default()
}

fn inflate(b: &[u8]) -> Option<Vec<u8>> {
    use std::io::Read;
    let mut out = Vec::new();
    flate2::read::ZlibDecoder::new(b).take(1 << 30).read_to_end(&mut out).ok()?;
    Some(out)
}

/// Only players of the same build and data play together: the program's
/// version and the state format.
pub fn build_string() -> String {
    format!("m2native {} state {}", env!("CARGO_PKG_VERSION"), crate::world::save::STATE_VERSION)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seat(slot: u8, place: Option<u8>, ready: bool) -> Seat {
        Seat { slot, name: format!("p{slot}"), place, ready, race: 0, loaded: false }
    }

    #[test]
    fn setup_rules_and_encoding() {
        let mut s = Setup { map: "map/multiplayer_missions/mp_02".into(), title: "t".into(), places: 3, flag_limit: 20, zero_flags: false, random: true, seats: vec![seat(0, Some(0), false), seat(1, Some(2), false)], launch: None };
        // The host needs no Ready; clients do.
        assert!(!s.all_ready());
        s.seats[1].ready = true;
        assert!(s.all_ready());
        assert_eq!(s.free_place(), Some(1));
        assert_eq!(s.taken(2).map(|x| x.slot), Some(1));
        assert_eq!(s.assignment(), [(0, 0), (1, 2)].into_iter().collect());
        s.seats.push(seat(2, None, true));
        assert!(!s.all_ready(), "everyone needs a place");
        assert_eq!(Setup::decode(&s.encode()), Some(s.clone()));
        let m = Msg::Chat { team: false, text: "hi".into() };
        assert_eq!(decode(&encode(&m)), Some(m));
        assert_eq!(decode(b"xyz"), None);
    }
}
