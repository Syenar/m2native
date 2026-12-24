//! The note each player keeps posting on the room's board.
//!
//! Byte for byte m2online's `signal::enc_announce` / `dec_announce` (magic `M2A1`):
//!
//! ```text
//! "M2A1"  id u64  vip u8  public ip[4] port u16  lan ip[4] port u16  name_len u8  name
//! ```
//!
//! All integers big-endian. `id` is a random 64-bit player id, `vip` the player's
//! slot address (1..=250; in m2online the last byte of its virtual LAN address
//! 10.77.0.N), `public` the address STUN reported (0.0.0.0:0 until known), `lan` the
//! address on the player's own network, `name` at most 32 bytes. The note is sealed
//! with the room key before it is posted (see [`crate::room::Room::seal`]).
//! Bytes after the name are ignored when reading, as m2online does.
//!
//! m2native's own rooms ([`crate::room::Namespace::M2Native`]) sign their notes:
//! after the name come `"SIG1" seq:u64 key[32] sig[64]`, the Ed25519 signature by
//! the player's key (whose hash is `id`, see [`crate::secure::id_of`]) over
//! `"m2native-announce:" || topic || note || seq`. Anyone who knows the room code
//! can open the sealed notes, but only the player can write its own; `seq` grows
//! with every note so old notes cannot be posted again to move a player back to
//! an old address.

use std::net::SocketAddrV4;

use crate::secure::{id_of, verify, Identity};
use crate::util::{put_addr, put_str8, Rd};

pub const MAGIC: &[u8; 4] = b"M2A1";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Announce {
    pub id: u64,
    pub vip: u8,
    pub public: SocketAddrV4,
    pub lan: SocketAddrV4,
    pub name: String,
}

pub fn encode(a: &Announce) -> Vec<u8> {
    let mut v = Vec::with_capacity(26 + 32);
    v.extend_from_slice(MAGIC);
    v.extend_from_slice(&a.id.to_be_bytes());
    v.push(a.vip);
    put_addr(&mut v, a.public);
    put_addr(&mut v, a.lan);
    put_str8(&mut v, &a.name);
    v
}

/// What a signed note's signature covers.
fn signed_bytes(topic: &str, note: &[u8], seq: u64) -> Vec<u8> {
    let mut v = Vec::with_capacity(18 + topic.len() + note.len() + 8);
    v.extend_from_slice(b"m2native-announce:");
    v.extend_from_slice(topic.as_bytes());
    v.extend_from_slice(note);
    v.extend_from_slice(&seq.to_be_bytes());
    v
}

pub const SIG_MAGIC: &[u8; 4] = b"SIG1";

/// Sign an encoded note for the room `topic`.
pub fn sign(note: Vec<u8>, topic: &str, seq: u64, id: &Identity) -> Vec<u8> {
    let sig = id.sign(&signed_bytes(topic, &note, seq));
    let mut v = note;
    v.extend_from_slice(SIG_MAGIC);
    v.extend_from_slice(&seq.to_be_bytes());
    v.extend_from_slice(&id.public());
    v.extend_from_slice(&sig);
    v
}

/// A signed note: the announce and its sequence number, if the signature is
/// right and made by the key of the note's id.
pub fn decode_signed(p: &[u8], topic: &str) -> Option<(Announce, u64)> {
    let a = decode(p)?;
    let base = 4 + 8 + 1 + 12 + 1 + p[4 + 8 + 1 + 12] as usize;
    let mut r = Rd(p.get(base..)?);
    if r.take(4)? != SIG_MAGIC {
        return None;
    }
    let seq = r.u64()?;
    let key: [u8; 32] = r.take(32)?.try_into().ok()?;
    let sig: [u8; 64] = r.take(64)?.try_into().ok()?;
    if !r.rest().is_empty() || id_of(&key) != a.id || !verify(&key, &signed_bytes(topic, &p[..base], seq), &sig) {
        return None;
    }
    Some((a, seq))
}

pub fn decode(p: &[u8]) -> Option<Announce> {
    if p.len() < 4 + 8 + 1 + 12 + 1 || &p[..4] != MAGIC {
        return None;
    }
    let mut r = Rd(&p[4..]);
    let id = r.u64()?;
    let vip = r.u8()?;
    let public = r.addr()?;
    let lan = r.addr()?;
    let name = r.str8()?;
    Some(Announce { id, vip, public, lan, name })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let a = Announce {
            id: 0x0102030405060708,
            vip: 7,
            public: "1.2.3.4:5000".parse().unwrap(),
            lan: "192.168.1.9:6000".parse().unwrap(),
            name: "Samuel".into(),
        };
        let e = encode(&a);
        assert_eq!(decode(&e).unwrap(), a);
        // Trailing bytes are ignored, short or foreign notes are not notes.
        let mut longer = e.clone();
        longer.extend_from_slice(b"future");
        assert_eq!(decode(&longer).unwrap(), a);
        assert!(decode(&e[..e.len() - 1]).is_none());
        assert!(decode(b"M2A0xxxxxxxxxxxxxxxxxxxxxxxxxx").is_none());
    }

    #[test]
    fn signed_notes() {
        let me = Identity::generate();
        let a = Announce { id: me.id(), vip: 3, public: "1.2.3.4:5".parse().unwrap(), lan: "10.0.0.2:6".parse().unwrap(), name: "Ann".into() };
        let s = sign(encode(&a), "m2native/v1/abc", 7, &me);
        assert_eq!(decode_signed(&s, "m2native/v1/abc"), Some((a.clone(), 7)));
        // m2online's reader still sees the note.
        assert_eq!(decode(&s), Some(a.clone()));
        // Another room, a changed byte, a missing or extra byte: refused.
        assert!(decode_signed(&s, "m2native/v1/abd").is_none());
        for i in 0..s.len() {
            let mut bad = s.clone();
            bad[i] ^= 0x40;
            assert!(decode_signed(&bad, "m2native/v1/abc").is_none(), "byte {i}");
        }
        assert!(decode_signed(&s[..s.len() - 1], "m2native/v1/abc").is_none());
        assert!(decode_signed(&encode(&a), "m2native/v1/abc").is_none(), "unsigned");
        // Someone else's id under our key.
        let other = Announce { id: a.id ^ 1, ..a };
        assert!(decode_signed(&sign(encode(&other), "m2native/v1/abc", 1, &me), "m2native/v1/abc").is_none());
    }

    #[test]
    fn long_names_are_cut_at_32_bytes() {
        let a = Announce {
            id: 1,
            vip: 1,
            public: "0.0.0.0:0".parse().unwrap(),
            lan: "0.0.0.0:0".parse().unwrap(),
            name: "x".repeat(40),
        };
        assert_eq!(decode(&encode(&a)).unwrap().name.len(), 32);
    }
}
