//! Rooms: everything derived from a room code.
//!
//! Ported from m2online `hook/src/signal.rs` (`Signal::new`, `room_secret`, `seal`,
//! `open`). Players who type the same room code compute the same MQTT topic, the same
//! ChaCha20-Poly1305 key for the notes posted there, and the same 32-bit tag that
//! marks their UDP packets. The brokers only see a hashed topic and sealed bytes.
//!
//! With [`Namespace::M2Online`] every value is bit for bit what m2online computes, so
//! m2native can read and post on m2online's boards (the server browser, diagnostics).
//! [`Namespace::M2Native`] uses the same construction with `m2native` in place of
//! `m2online`: the native engine speaks a different game protocol (lockstep, not the
//! original LAN packets), so its players must not end up in an m2online room where
//! the hook would hand their packets to the original game.

use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};

use crate::util::{fill_random, hex, sha};

/// The room everyone with the mod and no code of their own meets in.
pub const DEFAULT_ROOM: &str = "PUBLIC";

/// Which family of boards and relay rooms a player uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Namespace {
    /// Exactly m2online's topics, keys and lobby (for interoperating with it).
    M2Online,
    /// m2native's own (same construction, different prefix). The default.
    M2Native,
}

impl Namespace {
    pub fn prefix(self) -> &'static str {
        match self {
            Namespace::M2Online => "m2online",
            Namespace::M2Native => "m2native",
        }
    }

    /// The shared, unencrypted topic the server browser reads.
    pub fn lobby_topic(self) -> String {
        format!("{}/v1/lobby", self.prefix())
    }

    /// The room name sent to a relay. m2online's relay keys rooms by this string,
    /// so m2native rooms get a prefix to stay apart from m2online rooms with the
    /// same code on a shared relay.
    pub fn relay_room(self, code: &str) -> String {
        match self {
            Namespace::M2Online => code.to_string(),
            Namespace::M2Native => format!("M2N-{code}"),
        }
    }

    pub fn parse(s: &str) -> Option<Namespace> {
        match s.to_ascii_lowercase().as_str() {
            "m2online" | "online" => Some(Namespace::M2Online),
            "m2native" | "native" => Some(Namespace::M2Native),
            _ => None,
        }
    }
}

/// Room codes are case-insensitive: m2online upper-cases what is typed in its ini,
/// and so does its relay.
pub fn normalize_code(code: &str) -> String {
    let c = code.trim().to_ascii_uppercase();
    if c.is_empty() {
        DEFAULT_ROOM.to_string()
    } else {
        c
    }
}

/// The codes the server browser accepts: 1 to 16 of `A-Z 0-9 _ -`.
pub fn is_listable_code(code: &str) -> bool {
    !code.is_empty() && code.len() <= 16 && code.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
}

/// A random 6-character room code from the alphabet m2online's setup uses (no 0/O, 1/I).
pub fn random_code() -> String {
    const ABC: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    let mut b = [0u8; 6];
    fill_random(&mut b);
    b.iter().map(|x| ABC[*x as usize % ABC.len()] as char).collect()
}

/// Everything derived from one room code.
#[derive(Clone)]
pub struct Room {
    code: String,
    ns: Namespace,
    topic: String,
    secret: u32,
    link_key: [u8; 32],
    cipher: ChaCha20Poly1305,
}

impl std::fmt::Debug for Room {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Room").field("code", &self.code).field("ns", &self.ns).field("topic", &self.topic).finish()
    }
}

impl Room {
    pub fn new(ns: Namespace, code: &str) -> Room {
        let code = normalize_code(code);
        let p = ns.prefix();
        let t = sha(&[format!("{p}-topic:").as_bytes(), code.as_bytes()]);
        let k = sha(&[format!("{p}-key:").as_bytes(), code.as_bytes()]);
        let s = sha(&[format!("{p}-secret:").as_bytes(), code.as_bytes()]);
        Room {
            topic: format!("{p}/v1/{}", hex(&t[..16])),
            secret: u32::from_be_bytes([s[0], s[1], s[2], s[3]]),
            link_key: sha(&[format!("{p}-link:").as_bytes(), code.as_bytes()]),
            cipher: ChaCha20Poly1305::new(Key::from_slice(&k)),
            code,
            ns,
        }
    }

    pub fn code(&self) -> &str {
        &self.code
    }

    pub fn namespace(&self) -> Namespace {
        self.ns
    }

    /// The MQTT topic the room's notes are posted to.
    pub fn topic(&self) -> &str {
        &self.topic
    }

    /// The tag on every punch and direct packet between players of this room
    /// (serverless mode; a relay hands out its own).
    pub fn secret(&self) -> u32 {
        self.secret
    }

    /// The pre-shared key of every link handshake in this room
    /// (`sha256("<prefix>-link:" + CODE)`, see [`crate::secure`]).
    pub fn link_key(&self) -> &[u8; 32] {
        &self.link_key
    }

    /// Encrypt a note: 12-byte random nonce, then ChaCha20-Poly1305 ciphertext and tag.
    pub fn seal(&self, plain: &[u8]) -> Vec<u8> {
        let mut nonce = [0u8; 12];
        fill_random(&mut nonce);
        let mut out = nonce.to_vec();
        out.extend(self.cipher.encrypt(Nonce::from_slice(&nonce), plain).unwrap_or_default());
        out
    }

    /// Decrypt a note sealed with the same room code, or `None`.
    pub fn open(&self, sealed: &[u8]) -> Option<Vec<u8>> {
        if sealed.len() < 12 + 16 {
            return None;
        }
        self.cipher.decrypt(Nonce::from_slice(&sealed[..12]), &sealed[12..]).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sealed_notes_only_open_in_the_same_room() {
        let a = Room::new(Namespace::M2Native, "ROOM1");
        let b = Room::new(Namespace::M2Native, "room1");
        let c = Room::new(Namespace::M2Native, "ROOM2");
        let d = Room::new(Namespace::M2Online, "ROOM1");
        let sealed = a.seal(b"hello");
        assert_eq!(b.open(&sealed).as_deref(), Some(&b"hello"[..]));
        assert!(c.open(&sealed).is_none());
        assert!(d.open(&sealed).is_none(), "namespaces must not read each other's notes");
        assert_ne!(a.topic(), c.topic());
        assert_ne!(a.topic(), d.topic());
        assert_ne!(a.secret(), d.secret());
        assert!(a.open(&sealed[..20]).is_none());
        let mut bad = sealed.clone();
        *bad.last_mut().unwrap() ^= 1;
        assert!(a.open(&bad).is_none());
    }

    /// Produced by m2online's own `signal.rs` (an unmodified copy, run in a scratch
    /// harness): m2native must compute and open exactly the same.
    #[test]
    fn values_match_m2online() {
        let p = Room::new(Namespace::M2Online, "public");
        assert_eq!(p.topic(), "m2online/v1/12b2b4ee1d7b2cad3e19c4e2304b9245");
        assert_eq!(p.secret(), 0x63eec75b);
        let k = Room::new(Namespace::M2Online, "K7QX2M");
        assert_eq!(k.topic(), "m2online/v1/047443b5f6b8e4ed10fc1671eaab75ed");
        assert_eq!(k.secret(), 0xf98b5d83);
        let hex = "597971c37c6e2bd527917775ecf3afc863dabc3e04e45bd25d80012cc77132feb392e0278eff03c260606de486aecc62cbd64a94ff1a897f4f";
        let sealed: Vec<u8> = (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap()).collect();
        let a = crate::announce::decode(&k.open(&sealed).expect("m2online's note opens")).unwrap();
        assert_eq!((a.id, a.vip, a.name.as_str()), (0x0123_4567_89ab_cdef, 42, "Sam"));
        assert_eq!(a.public.to_string(), "203.0.113.5:40000");
        assert_eq!(a.lan.to_string(), "192.168.1.20:50123");
        assert!(Room::new(Namespace::M2Native, "K7QX2M").open(&sealed).is_none());
    }

    #[test]
    fn codes() {
        assert_eq!(normalize_code(" k7qx2m "), "K7QX2M");
        assert_eq!(normalize_code(""), "PUBLIC");
        assert!(is_listable_code("PUBLIC") && is_listable_code("A_B-9"));
        assert!(!is_listable_code("lower") && !is_listable_code("") && !is_listable_code("SEVENTEEN_CHARS_X"));
        let r = random_code();
        assert_eq!(r.len(), 6);
        assert!(is_listable_code(&r));
        assert_eq!(Namespace::M2Native.relay_room("PUBLIC"), "M2N-PUBLIC");
        assert_eq!(Namespace::M2Online.relay_room("PUBLIC"), "PUBLIC");
        assert_eq!(Namespace::M2Online.lobby_topic(), "m2online/v1/lobby");
    }
}
