//! m2native's link packets: what travels inside a DIRECT packet or a relayed
//! DATA_OUT/DATA_IN between two m2native players.
//!
//! ```text
//! "MN"  kind:u8  src_id:u64  dst_id:u64  ...
//!   HELLO1  0x10  noise[48]                 (handshake, first message; dst_id 0 = "whoever is at this address")
//!   HELLO2  0x11  noise[48]                 (handshake, answer)
//!   SEALED  0x20  counter:u64 ciphertext    (one encrypted body, see below)
//! ```
//!
//! Every body travels sealed with the link's keys ([`crate::secure`]):
//!
//! ```text
//! kind:u8 ...
//!   DATA  1  ack:u32 sack:u32 seq:u32 frag:u16 nfrag:u16 bytes   (a reliable chunk)
//!   ACK   2  ack:u32 n:u16 bitmap[n]                            (n <= 512)
//!   PING  3  time_ms:u32 proto:u16 name:str8 key[32] sig[64]    (proves who we are)
//!   PONG  4  time_ms:u32 proto:u16 name:str8 key[32] sig[64]    (the PING's time, echoed)
//!   BYE   5                                                     (leaving: drop the link now)
//! ```
//!
//! Big-endian. Every packet names both ends by their 64-bit player ids, so a
//! packet for an earlier holder of an address (a restarted game, or a brief
//! address clash in a room) is never taken for someone else's; the ids are the
//! hash of each player's public key, which PING and PONG prove. The reliable
//! stream's messages start with a channel byte: 0 is the endpoint's own control
//! channel, 1 the lockstep session, the rest are free for applications.

use crate::reliable::Chunk;
use crate::secure::{PublicKey, Sig};
use crate::util::{put_str8, Rd};

pub const MAGIC: [u8; 2] = *b"MN";
/// Version of the link and session protocol; peers with another version do not link.
pub const PROTO: u16 = 2;

pub const HELLO1: u8 = 0x10;
pub const HELLO2: u8 = 0x11;
pub const SEALED: u8 = 0x20;

pub const DATA: u8 = 1;
pub const ACK: u8 = 2;
pub const PING: u8 = 3;
pub const PONG: u8 = 4;
pub const BYE: u8 = 5;

/// Bytes before a sealed packet's ciphertext.
pub const SEALED_HEADER: usize = 2 + 1 + 8 + 8 + 8;

/// Longest acknowledgement bitmap: the whole receive window.
pub const MAX_BITMAP: usize = (crate::reliable::RECV_WINDOW / 8) as usize;

/// A player saying who it is: name, protocol, and proof of its id's key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hello {
    pub time_ms: u32,
    pub proto: u16,
    pub name: String,
    pub key: PublicKey,
    pub sig: Sig,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Body {
    Data { ack: u32, sack: u32, chunk: Chunk },
    /// `bitmap`: see [`crate::reliable::Reliable::ack_bitmap`].
    Ack { ack: u32, bitmap: Vec<u8> },
    Ping(Hello),
    Pong(Hello),
    Bye,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    Hello1(Vec<u8>),
    Hello2(Vec<u8>),
    Sealed { counter: u64, ct: Vec<u8> },
}

/// One packet between players.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Packet {
    pub src: u64,
    pub dst: u64,
    pub kind: Kind,
}

pub fn encode(p: &Packet) -> Vec<u8> {
    let mut v = Vec::with_capacity(64);
    v.extend_from_slice(&MAGIC);
    v.push(match p.kind {
        Kind::Hello1(_) => HELLO1,
        Kind::Hello2(_) => HELLO2,
        Kind::Sealed { .. } => SEALED,
    });
    v.extend_from_slice(&p.src.to_be_bytes());
    v.extend_from_slice(&p.dst.to_be_bytes());
    match &p.kind {
        Kind::Hello1(m) | Kind::Hello2(m) => v.extend_from_slice(m),
        Kind::Sealed { counter, ct } => {
            v.extend_from_slice(&counter.to_be_bytes());
            v.extend_from_slice(ct);
        }
    }
    v
}

pub fn decode(p: &[u8]) -> Option<Packet> {
    if p.len() < 19 || p[..2] != MAGIC {
        return None;
    }
    let mut r = Rd(&p[3..]);
    let src = r.u64()?;
    let dst = r.u64()?;
    let kind = match p[2] {
        HELLO1 => Kind::Hello1(r.rest().to_vec()),
        HELLO2 => Kind::Hello2(r.rest().to_vec()),
        SEALED => {
            let counter = r.u64()?;
            let ct = r.rest();
            if ct.len() < crate::secure::TAG {
                return None;
            }
            Kind::Sealed { counter, ct: ct.to_vec() }
        }
        _ => return None,
    };
    Some(Packet { src, dst, kind })
}

fn put_hello(v: &mut Vec<u8>, h: &Hello) {
    v.extend_from_slice(&h.time_ms.to_be_bytes());
    v.extend_from_slice(&h.proto.to_be_bytes());
    put_str8(v, &h.name);
    v.extend_from_slice(&h.key);
    v.extend_from_slice(&h.sig);
}

fn read_hello(r: &mut Rd) -> Option<Hello> {
    Some(Hello { time_ms: r.u32()?, proto: r.u16()?, name: r.str8()?, key: r.take(32)?.try_into().ok()?, sig: r.take(64)?.try_into().ok()? })
}

/// A body, before it is sealed.
pub fn encode_body(b: &Body) -> Vec<u8> {
    let mut v = Vec::with_capacity(64);
    match b {
        Body::Data { ack, sack, chunk } => {
            v.push(DATA);
            v.extend_from_slice(&ack.to_be_bytes());
            v.extend_from_slice(&sack.to_be_bytes());
            v.extend_from_slice(&chunk.seq.to_be_bytes());
            v.extend_from_slice(&chunk.frag.to_be_bytes());
            v.extend_from_slice(&chunk.nfrag.to_be_bytes());
            v.extend_from_slice(&chunk.data);
        }
        Body::Ack { ack, bitmap } => {
            v.push(ACK);
            v.extend_from_slice(&ack.to_be_bytes());
            let n = bitmap.len().min(MAX_BITMAP);
            v.extend_from_slice(&(n as u16).to_be_bytes());
            v.extend_from_slice(&bitmap[..n]);
        }
        Body::Ping(h) => {
            v.push(PING);
            put_hello(&mut v, h);
        }
        Body::Pong(h) => {
            v.push(PONG);
            put_hello(&mut v, h);
        }
        Body::Bye => v.push(BYE),
    }
    v
}

/// A body, once opened. `None` for anything malformed (including trailing bytes
/// after a fixed-size body).
pub fn decode_body(p: &[u8]) -> Option<Body> {
    let (&kind, rest) = p.split_first()?;
    let mut r = Rd(rest);
    let body = match kind {
        DATA => {
            let ack = r.u32()?;
            let sack = r.u32()?;
            let seq = r.u32()?;
            let frag = r.u16()?;
            let nfrag = r.u16()?;
            return Some(Body::Data { ack, sack, chunk: Chunk { seq, frag, nfrag, data: r.rest().to_vec() } });
        }
        ACK => {
            let ack = r.u32()?;
            let n = r.u16()? as usize;
            if n > MAX_BITMAP {
                return None;
            }
            Body::Ack { ack, bitmap: r.take(n)?.to_vec() }
        }
        PING => Body::Ping(read_hello(&mut r)?),
        PONG => Body::Pong(read_hello(&mut r)?),
        BYE => Body::Bye,
        _ => return None,
    };
    r.rest().is_empty().then_some(body)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hello(name: &str) -> Hello {
        Hello { time_ms: 123, proto: PROTO, name: name.into(), key: [7; 32], sig: [9; 64] }
    }

    #[test]
    fn bodies_round_trip() {
        let bodies = [
            Body::Data { ack: 3, sack: 4, chunk: Chunk { seq: 5, frag: 0, nfrag: 1, data: b"abc".to_vec() } },
            Body::Ack { ack: 9, bitmap: vec![1, 0, 0x80] },
            Body::Ack { ack: 0, bitmap: vec![] },
            Body::Ping(hello("Ann")),
            Body::Pong(hello("Bob")),
            Body::Bye,
        ];
        for b in bodies {
            assert_eq!(decode_body(&encode_body(&b)).as_ref(), Some(&b));
        }
        assert!(decode_body(&[]).is_none());
        assert!(decode_body(&[9]).is_none());
        let mut short = encode_body(&Body::Ack { ack: 1, bitmap: vec![2] });
        short.pop();
        assert!(decode_body(&short).is_none());
        let mut long = encode_body(&Body::Ping(hello("x")));
        long.push(0);
        assert!(decode_body(&long).is_none(), "trailing bytes");
        assert!(decode_body(&[BYE, 0]).is_none());
    }

    #[test]
    fn packets_round_trip() {
        let packets = [
            Packet { src: 1, dst: 0, kind: Kind::Hello1(vec![1; 48]) },
            Packet { src: u64::MAX, dst: 2, kind: Kind::Hello2(vec![2; 48]) },
            Packet { src: 3, dst: 4, kind: Kind::Sealed { counter: 77, ct: vec![5; 20] } },
        ];
        for p in packets {
            assert_eq!(decode(&encode(&p)).as_ref(), Some(&p));
        }
        assert!(decode(b"MN").is_none());
        assert!(decode(&[b'M', b'N', 9, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 2]).is_none());
        // A sealed packet too short to hold a tag.
        let mut p = encode(&Packet { src: 3, dst: 4, kind: Kind::Sealed { counter: 1, ct: vec![0; 16] } });
        p.pop();
        assert!(decode(&p).is_none());
    }

    #[test]
    fn sealed_data_fits_a_safe_datagram() {
        let d = Body::Data { ack: 0, sack: 0, chunk: Chunk { seq: 0, frag: 0, nfrag: 1, data: vec![0; crate::reliable::CHUNK] } };
        // Sealed header + tag; DIRECT adds 10 bytes, IPv4 + UDP 28.
        let wire = |b: &Body| SEALED_HEADER + encode_body(b).len() + crate::secure::TAG + 10 + 28;
        assert!(wire(&d) <= 1200, "{}", wire(&d));
        let a = Body::Ack { ack: 0, bitmap: vec![0xff; MAX_BITMAP] };
        assert!(wire(&a) <= 1200);
        let p = Body::Ping(hello(&"x".repeat(32)));
        assert!(wire(&p) <= 1200);
    }
}
