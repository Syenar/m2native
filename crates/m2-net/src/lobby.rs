//! The server browser: presence notes on the shared lobby topic, and the room list
//! built from them.
//!
//! Each player posts a small plain JSON note to `<namespace>/v1/lobby` every 10 s
//! (m2online `signal::lobby_json`, schema v1, byte for byte):
//!
//! ```text
//! {"v":1,"id":"<16 hex>","name":"..","room":"PUBLIC"|null,"players":N,"ver":"..",
//!  "host":{"name":"..","map":"..","players":N,"max":N,"pw":false}|null,"t":<unix s>}
//! ```
//!
//! Only what the player chose to make public goes there: a player in a private room
//! that is not listed posts an empty name and `"room":null`, so the browser can only
//! count it. [`Browser`] is the logic of m2online's `docs/index.html` page in Rust:
//! the same validation and cleaning of untrusted notes, 30 s staleness, rooms sorted
//! by player count, then code.
//!
//! m2native's own lobby ([`crate::room::Namespace::M2Native`]) is signed: each note
//! ends with `,"key":"<64 hex>","sig":"<128 hex>"}`, the player's Ed25519 key
//! (whose hash is the note's `id`) and its signature over
//! `"m2native-lobby:" || note`, where `note` is the same JSON without those two
//! fields ([`sign_note`]). The notes stay readable by anyone (the lobby is a public
//! list), but nobody can post a note under another player's id, and a browser
//! that requires signatures ([`Browser::signed`]) also refuses notes older than
//! the last one seen from that player or more than ten minutes away from its
//! clock (`t`), so old notes cannot be replayed to keep a player listed.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::room::is_listable_code;
use crate::secure::{id_of, verify, Identity};
use crate::util::{hex, unix_secs};

/// A game a player hosts, as shown in the browser ("Hosting: name (1/2)").
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct GameInfo {
    pub name: String,
    /// Map name; for m2online a mission id `folder/map:map`, of which the part after
    /// the last `:` is posted.
    pub map: String,
    pub players: u32,
    pub max_players: u32,
    pub password: bool,
}

/// m2online's `json_str`: a JSON string of at most 32 characters, without control
/// characters.
pub fn json_str(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars().take(32) {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            c if (c as u32) < 0x20 => {}
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

/// The presence note. `room: None` (and an empty name) for a private, unlisted room.
pub fn note_json(id: u64, name: &str, room: Option<&str>, players: usize, version: &str, host: Option<&GameInfo>, t: u64) -> String {
    let host = match host {
        Some(h) => format!(
            "{{\"name\":{},\"map\":{},\"players\":{},\"max\":{},\"pw\":{}}}",
            json_str(&h.name),
            json_str(h.map.rsplit(':').next().unwrap_or("")),
            h.players,
            h.max_players,
            h.password
        ),
        None => "null".into(),
    };
    format!(
        "{{\"v\":1,\"id\":\"{id:016x}\",\"name\":{},\"room\":{},\"players\":{players},\"ver\":{},\"host\":{host},\"t\":{t}}}",
        json_str(name),
        room.map(json_str).unwrap_or_else(|| "null".into()),
        json_str(version)
    )
}

/// Length of the signature fields at the end of a signed note:
/// `,"key":"` 64 hex `","sig":"` 128 hex `"}`.
const SIG_SUFFIX: usize = 8 + 64 + 9 + 128 + 2;

fn lobby_signed_bytes(note: &[u8]) -> Vec<u8> {
    let mut v = b"m2native-lobby:".to_vec();
    v.extend_from_slice(note);
    v
}

/// Sign a note made by [`note_json`] with the player's key.
pub fn sign_note(note: &str, id: &Identity) -> String {
    let sig = id.sign(&lobby_signed_bytes(note.as_bytes()));
    let open = note.strip_suffix('}').unwrap_or(note);
    format!("{open},\"key\":\"{}\",\"sig\":\"{}\"}}", hex(&id.public()), hex(&sig))
}

fn unhex<const N: usize>(s: &[u8]) -> Option<[u8; N]> {
    if s.len() != 2 * N {
        return None;
    }
    let mut out = [0u8; N];
    for (i, o) in out.iter_mut().enumerate() {
        let d = |c: u8| match c {
            b'0'..=b'9' => Some(c - b'0'),
            b'a'..=b'f' => Some(c - b'a' + 10),
            _ => None,
        };
        *o = d(s[2 * i])? << 4 | d(s[2 * i + 1])?;
    }
    Some(out)
}

/// The id (16 hex digits) whose key signed `payload`, if it is a correctly signed note.
pub fn note_signer(payload: &[u8]) -> Option<String> {
    let n = payload.len();
    if n <= SIG_SUFFIX {
        return None;
    }
    let (head, tail) = payload.split_at(n - SIG_SUFFIX);
    if !tail.starts_with(b",\"key\":\"") || &tail[72..81] != b"\",\"sig\":\"" || !tail.ends_with(b"\"}") {
        return None;
    }
    let key: [u8; 32] = unhex(&tail[8..72])?;
    let sig: [u8; 64] = unhex(&tail[81..209])?;
    let mut note = head.to_vec();
    note.push(b'}');
    verify(&key, &lobby_signed_bytes(&note), &sig).then(|| format!("{:016x}", id_of(&key)))
}

/// One player as the browser shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct Listing {
    pub id: String,
    pub name: String,
    /// `None` for players in private rooms.
    pub room: Option<String>,
    pub ver: String,
    pub host: Option<GameInfo>,
    pub seen: Instant,
}

/// One open room.
#[derive(Clone, Debug, PartialEq)]
pub struct RoomListing {
    pub room: String,
    /// Player names, sorted.
    pub players: Vec<String>,
    /// (player name, game) for every player hosting a game.
    pub hosting: Vec<(String, GameInfo)>,
}

/// The page's `clean()`: drop control characters and `<>&"'` and backquote, keep at
/// most `n` characters.
pub fn clean(v: Option<&Value>, n: usize) -> String {
    let s = match v {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(other) => other.to_string(),
    };
    s.chars().filter(|&c| (c as u32) >= 0x20 && !matches!(c, '<' | '>' | '&' | '"' | '\'' | '`')).take(n).collect()
}

/// JavaScript's `x | 0` on a JSON value.
fn int32(v: Option<&Value>) -> i64 {
    match v.and_then(Value::as_f64) {
        Some(f) if f.is_finite() => (f.trunc() as i64) as i32 as i64,
        _ => 0,
    }
}

/// Parse and clean one lobby note, as the page does. `None` for anything that is
/// not a v1 note with a 16-hex-digit id.
pub fn parse_note(payload: &[u8], now: Instant) -> Option<Listing> {
    let m: Value = serde_json::from_slice(payload).ok()?;
    if m.get("v").and_then(Value::as_f64) != Some(1.0) {
        return None;
    }
    let id = m.get("id")?.as_str()?;
    if id.len() != 16 || !id.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) {
        return None;
    }
    let room = match m.get("room") {
        None | Some(Value::Null) => None,
        r => Some(clean(r, 16).to_uppercase()).filter(|r| is_listable_code(r)),
    };
    let name = Some(clean(m.get("name"), 32)).filter(|n| !n.is_empty()).unwrap_or_else(|| "Player".into());
    let host = match m.get("host") {
        Some(h @ Value::Object(_)) => Some(GameInfo {
            name: Some(clean(h.get("name"), 24)).filter(|n| !n.is_empty()).unwrap_or_else(|| "LAN game".into()),
            map: clean(h.get("map"), 32),
            players: int32(h.get("players")).clamp(0, 16) as u32,
            max_players: int32(h.get("max")).clamp(1, 16) as u32,
            password: h.get("pw") == Some(&Value::Bool(true)),
        }),
        _ => None,
    };
    Some(Listing { id: id.to_string(), name, room, ver: clean(m.get("ver"), 12), host, seen: now })
}

/// Live list of players and rooms, fed with lobby notes.
pub struct Browser {
    players: HashMap<String, Listing>,
    stale: Duration,
    /// Take only signed notes, each newer than the last from its player.
    require_signed: bool,
    /// Per player: the last note taken (to skip checking it again when it is
    /// posted again) and its time `t`.
    last: HashMap<String, (Vec<u8>, i64)>,
}

/// At most this many players are kept (a flood of notes must not grow memory
/// without bound); past it the least recently seen are dropped.
pub const MAX_LISTINGS: usize = 4096;
/// A signed note's `t` may be this far from our clock.
pub const NOTE_CLOCK_SLACK: u64 = 600;

impl Default for Browser {
    fn default() -> Self {
        Browser::new()
    }
}

impl Browser {
    /// Notes older than 30 s are dropped, as on the page.
    pub const STALE: Duration = Duration::from_secs(30);

    /// A browser that takes any note, as m2online's page does.
    pub fn new() -> Browser {
        Browser { players: HashMap::new(), stale: Self::STALE, require_signed: false, last: HashMap::new() }
    }

    /// A browser that takes only signed notes (m2native's lobby).
    pub fn signed() -> Browser {
        Browser { require_signed: true, ..Browser::new() }
    }

    /// Take one note off the lobby topic. Returns false if it was not a valid note.
    pub fn ingest(&mut self, payload: &[u8], now: Instant) -> bool {
        self.ingest_at(payload, now, unix_secs())
    }

    /// [`Browser::ingest`] with the Unix time `unix` as our clock.
    pub fn ingest_at(&mut self, payload: &[u8], now: Instant, unix: u64) -> bool {
        let Some(l) = parse_note(payload, now) else { return false };
        if self.require_signed {
            let again = self.last.get(&l.id).is_some_and(|(p, _)| p.as_slice() == payload);
            if !again {
                if note_signer(payload).as_deref() != Some(l.id.as_str()) {
                    return false;
                }
                let t = serde_json::from_slice::<Value>(payload).ok().and_then(|v| v.get("t").and_then(Value::as_i64)).unwrap_or(-1);
                if t < 0 || (t as u64).abs_diff(unix) > NOTE_CLOCK_SLACK || self.last.get(&l.id).is_some_and(|(_, last)| t < *last) {
                    return false;
                }
                self.last.insert(l.id.clone(), (payload.to_vec(), t));
            }
        }
        if !self.players.contains_key(&l.id) && self.players.len() >= MAX_LISTINGS {
            self.expire(now);
            if self.players.len() >= MAX_LISTINGS {
                if let Some(oldest) = self.players.values().min_by_key(|p| p.seen).map(|p| p.id.clone()) {
                    self.players.remove(&oldest);
                }
            }
        }
        self.players.insert(l.id.clone(), l);
        true
    }

    pub fn expire(&mut self, now: Instant) {
        let stale = self.stale;
        self.players.retain(|_, p| now.saturating_duration_since(p.seen) <= stale);
        let players = &self.players;
        if self.last.len() > players.len() + MAX_LISTINGS / 4 {
            self.last.retain(|id, _| players.contains_key(id));
        }
    }

    /// Everyone seen in the last 30 s.
    pub fn online(&mut self, now: Instant) -> usize {
        self.expire(now);
        self.players.len()
    }

    /// Players in private (unlisted) rooms.
    pub fn private_players(&mut self, now: Instant) -> usize {
        self.expire(now);
        self.players.values().filter(|p| p.room.is_none()).count()
    }

    pub fn listings(&mut self, now: Instant) -> Vec<Listing> {
        self.expire(now);
        let mut v: Vec<Listing> = self.players.values().cloned().collect();
        v.sort_by(|a, b| a.id.cmp(&b.id));
        v
    }

    /// Open rooms, most players first, then by code.
    pub fn rooms(&mut self, now: Instant) -> Vec<RoomListing> {
        self.expire(now);
        let mut rooms: HashMap<&str, Vec<&Listing>> = HashMap::new();
        for p in self.players.values() {
            if let Some(r) = &p.room {
                rooms.entry(r.as_str()).or_default().push(p);
            }
        }
        let mut list: Vec<RoomListing> = rooms
            .into_iter()
            .map(|(room, ps)| {
                let mut players: Vec<String> = ps.iter().map(|p| p.name.clone()).collect();
                players.sort();
                let mut hosting: Vec<(String, GameInfo)> = ps.iter().filter_map(|p| p.host.clone().map(|h| (p.name.clone(), h))).collect();
                hosting.sort_by(|a, b| a.0.cmp(&b.0));
                RoomListing { room: room.to_string(), players, hosting }
            })
            .collect();
        list.sort_by(|a, b| b.players.len().cmp(&a.players.len()).then_with(|| a.room.cmp(&b.room)));
        list
    }
}

/// The server browser: reads the lobby topic on the brokers (as m2online's web page
/// `docs/index.html` does) and keeps the live list of players and rooms.
pub struct ServerBrowser {
    board: crate::board::Board,
    browser: Browser,
}

impl ServerBrowser {
    /// Start reading `ns`'s lobby on `brokers` (`host:port`).
    pub fn start(brokers: Vec<String>, ns: crate::room::Namespace, log: crate::util::Logger) -> ServerBrowser {
        let mut cfg = crate::board::BoardConfig::new(brokers, None, ns.lobby_topic(), log);
        cfg.read_lobby = true;
        // m2native's lobby is signed; m2online's is not.
        let browser = if ns == crate::room::Namespace::M2Native { Browser::signed() } else { Browser::new() };
        ServerBrowser { board: crate::board::Board::start(cfg), browser }
    }

    /// Take the notes that arrived; true if any was valid.
    pub fn poll(&mut self, now: Instant) -> bool {
        let mut any = false;
        for n in self.board.take_lobby() {
            any |= self.browser.ingest(&n, now);
        }
        any
    }

    pub fn brokers_up(&self) -> usize {
        self.board.brokers_up()
    }

    pub fn browser(&mut self) -> &mut Browser {
        &mut self.browser
    }

    pub fn rooms(&mut self, now: Instant) -> Vec<RoomListing> {
        self.browser.rooms(now)
    }

    pub fn online(&mut self, now: Instant) -> usize {
        self.browser.online(now)
    }
}

/// The server browser's Join link for a room (handled by `m2launch open-link`).
pub fn join_link(room: &str, listed: bool) -> String {
    format!("m2native://join/{room}{}", if listed { "?listed=1" } else { "" })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn note_is_escaped_json_like_m2online() {
        // m2online's own test expectations.
        let j = note_json(1, "Sam \"the\" \\king\n", Some("PUBLIC"), 2, "0.3.0", None, 5);
        assert!(j.contains(r#""name":"Sam \"the\" \\king""#), "{j}");
        assert!(j.contains(r#""room":"PUBLIC""#) && j.contains(r#""players":2"#));
        assert!(note_json(1, "x", None, 0, "0.3.0", None, 5).contains(r#""room":null"#));
        let h = GameInfo { name: "War \"1\"".into(), map: "multiplayer_missions/mp_01:mp_01".into(), max_players: 2, players: 1, password: false };
        let j = note_json(1, "x", Some("PUBLIC"), 1, "0.4.1", Some(&h), 5);
        assert!(j.contains(r#""host":{"name":"War \"1\"","map":"mp_01","players":1,"max":2,"pw":false}"#), "{j}");
        assert_eq!(
            note_json(0xabc, "Ann", Some("K7QX2M"), 3, "0.1.0", None, 1700000000),
            r#"{"v":1,"id":"0000000000000abc","name":"Ann","room":"K7QX2M","players":3,"ver":"0.1.0","host":null,"t":1700000000}"#
        );
        // Every note we write parses as JSON.
        let v: Value = serde_json::from_str(&note_json(1, "a\u{1}b\"\\", None, 0, "v", Some(&h), 0)).unwrap();
        assert_eq!(v["name"], "ab\"\\");
    }

    #[test]
    fn notes_are_validated_and_cleaned_like_the_page() {
        let t = Instant::now();
        let l = parse_note(br#"{"v":1,"id":"00000000000000ff","name":"<b>Ann</b>","room":"public","ver":"0.1.0-extra-long","host":{"name":"","players":40,"max":0.5,"pw":1}}"#, t).unwrap();
        assert_eq!(l.name, "bAnn/b");
        assert_eq!(l.room.as_deref(), Some("PUBLIC"));
        assert_eq!(l.ver, "0.1.0-extra-");
        let h = l.host.unwrap();
        assert_eq!((h.name.as_str(), h.players, h.max_players, h.password), ("LAN game", 16, 1, false));
        assert!(parse_note(br#"{"v":2,"id":"00000000000000ff"}"#, t).is_none());
        assert!(parse_note(br#"{"v":1,"id":"00000000000000FF"}"#, t).is_none(), "upper-case hex is not an id");
        assert!(parse_note(br#"{"v":1,"id":"ff"}"#, t).is_none());
        assert!(parse_note(b"not json", t).is_none());
        let p = parse_note(br#"{"v":1,"id":"0000000000000001","name":"","room":"bad room!"}"#, t).unwrap();
        assert_eq!((p.name.as_str(), p.room), ("Player", None));
        let n = parse_note(br#"{"v":1,"id":"0000000000000001","room":12}"#, t).unwrap();
        assert_eq!(n.room.as_deref(), Some("12"));
    }

    #[test]
    fn signed_notes_and_their_checks() {
        let t = Instant::now();
        let me = Identity::generate();
        let now = 1_766_400_000;
        let note = |time: u64, name: &str| sign_note(&note_json(me.id(), name, Some("PUBLIC"), 1, "0.1.0", None, time), &me);
        let n = note(now, "Ann");
        // Still valid JSON that m2online's page reads.
        let v: Value = serde_json::from_str(&n).unwrap();
        assert_eq!(v["name"], "Ann");
        assert_eq!(note_signer(n.as_bytes()), Some(format!("{:016x}", me.id())));
        let mut b = Browser::signed();
        assert!(b.ingest_at(n.as_bytes(), t, now));
        assert!(b.ingest_at(n.as_bytes(), t, now), "the same note again");
        // Unsigned, tampered, someone else's id, too old, older than the last: refused.
        assert!(!b.ingest_at(note_json(me.id(), "Ann", Some("PUBLIC"), 1, "0.1.0", None, now).as_bytes(), t, now));
        let tampered = n.replace("Ann", "Bob");
        assert!(note_signer(tampered.as_bytes()).is_none());
        assert!(!b.ingest_at(tampered.as_bytes(), t, now));
        let other = sign_note(&note_json(me.id() ^ 1, "Eve", Some("PUBLIC"), 1, "0.1.0", None, now), &me);
        assert!(!b.ingest_at(other.as_bytes(), t, now));
        assert!(!b.ingest_at(note(now - 3600, "Ann").as_bytes(), t, now));
        assert!(b.ingest_at(note(now + 10, "Ann").as_bytes(), t, now));
        assert!(!b.ingest_at(note(now + 5, "Ann").as_bytes(), t, now), "older than the last");
        assert_eq!(b.online(t), 1);
        // A browser without the requirement (m2online's lobby) takes both kinds.
        let mut open = Browser::new();
        assert!(open.ingest(note_json(1, "x", None, 0, "v", None, 0).as_bytes(), t));
        assert!(open.ingest(n.as_bytes(), t));
    }

    #[test]
    fn listings_are_capped() {
        let t = Instant::now();
        let mut b = Browser::new();
        for i in 0..(MAX_LISTINGS as u64 + 100) {
            b.ingest(note_json(i + 1, "p", None, 0, "v", None, 0).as_bytes(), t + Duration::from_millis(i));
        }
        assert_eq!(b.listings(t + Duration::from_secs(5)).len(), MAX_LISTINGS);
    }

    #[test]
    fn browser_groups_sorts_and_expires() {
        let t = Instant::now();
        let mut b = Browser::new();
        let note = |id: u64, name: &str, room: Option<&str>, host: Option<&GameInfo>| note_json(id, name, room, 1, "0.1.0", host, 0);
        let g = GameInfo { name: "Duel".into(), map: "mp_01".into(), players: 1, max_players: 2, password: true };
        assert!(b.ingest(note(1, "Zed", Some("PUBLIC"), None).as_bytes(), t));
        assert!(b.ingest(note(2, "Amy", Some("PUBLIC"), Some(&g)).as_bytes(), t));
        assert!(b.ingest(note(3, "Bob", Some("AAA"), None).as_bytes(), t));
        assert!(b.ingest(note(4, "Cat", Some("BBB"), None).as_bytes(), t));
        assert!(b.ingest(note(5, "", None, None).as_bytes(), t));
        assert!(!b.ingest(b"{}", t));
        let rooms = b.rooms(t);
        assert_eq!(rooms.iter().map(|r| r.room.as_str()).collect::<Vec<_>>(), ["PUBLIC", "AAA", "BBB"]);
        assert_eq!(rooms[0].players, ["Amy", "Zed"]);
        assert_eq!(rooms[0].hosting, vec![("Amy".to_string(), g.clone())]);
        assert_eq!((b.online(t), b.private_players(t)), (5, 1));
        // The same id replaces its earlier note.
        b.ingest(note(3, "Bob", Some("BBB"), None).as_bytes(), t + Duration::from_secs(20));
        let rooms = b.rooms(t + Duration::from_secs(20));
        // Two rooms of two players: by code.
        assert_eq!(rooms.iter().map(|r| r.room.as_str()).collect::<Vec<_>>(), ["BBB", "PUBLIC"]);
        assert_eq!(rooms[0].players, ["Bob", "Cat"]);
        // After 30 s without a note a player is gone.
        assert_eq!(b.online(t + Duration::from_secs(45)), 1);
        assert_eq!(join_link("AAA", true), "m2native://join/AAA?listed=1");
    }
}
