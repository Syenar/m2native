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

use std::net::SocketAddrV4;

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
