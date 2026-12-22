//! m2native's link frames: what travels inside a DIRECT packet or a relayed
//! DATA_OUT/DATA_IN between two m2native players.
//!
//! ```text
//! "MN"  kind:u8  src_id:u64  dst_id:u64  ...
//!   DATA  1  ack:u32 sack:u32 seq:u32 frag:u16 nfrag:u16 bytes   (a reliable chunk)
//!   ACK   2  ack:u32 n:u16 bitmap[n]                            (n <= 512)
//!   PING  3  time_ms:u32 proto:u16 name:str8                      (dst_id 0 = "whoever is at this address")
//!   PONG  4  time_ms:u32 proto:u16 name:str8                      (the PING's time, echoed)
//!   BYE   5                                                       (leaving: drop the link now)
//! ```
//!
//! Big-endian. Every frame names both ends by their random 64-bit player id, so a
//! frame for an earlier holder of an address (a restarted game, or a brief address
//! clash in a room) is never taken for someone else's. The reliable stream's
//! messages start with a channel byte: 0 is the endpoint's own control channel,
//! 1 the lockstep session, the rest are free for applications.

use crate::reliable::Chunk;
use crate::util::{put_str8, Rd};

pub const MAGIC: [u8; 2] = *b"MN";
/// Version of the link and session protocol; peers with another version do not link.
pub const PROTO: u16 = 1;

pub const DATA: u8 = 1;
pub const ACK: u8 = 2;
pub const PING: u8 = 3;
pub const PONG: u8 = 4;
pub const BYE: u8 = 5;

/// Longest acknowledgement bitmap: the whole receive window.
pub const MAX_BITMAP: usize = (crate::reliable::RECV_WINDOW / 8) as usize;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Body {
    Data { ack: u32, sack: u32, chunk: Chunk },
    /// `bitmap`: see [`crate::reliable::Reliable::ack_bitmap`].
    Ack { ack: u32, bitmap: Vec<u8> },
    Ping { time_ms: u32, proto: u16, name: String },
    Pong { time_ms: u32, proto: u16, name: String },
    Bye,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    pub src: u64,
    pub dst: u64,
    pub body: Body,
}

pub fn encode(f: &Frame) -> Vec<u8> {
    let mut v = Vec::with_capacity(64);
    v.extend_from_slice(&MAGIC);
    let kind = match &f.body {
        Body::Data { .. } => DATA,
        Body::Ack { .. } => ACK,
        Body::Ping { .. } => PING,
        Body::Pong { .. } => PONG,
        Body::Bye => BYE,
    };
    v.push(kind);
    v.extend_from_slice(&f.src.to_be_bytes());
    v.extend_from_slice(&f.dst.to_be_bytes());
    match &f.body {
        Body::Data { ack, sack, chunk } => {
            v.extend_from_slice(&ack.to_be_bytes());
            v.extend_from_slice(&sack.to_be_bytes());
            v.extend_from_slice(&chunk.seq.to_be_bytes());
            v.extend_from_slice(&chunk.frag.to_be_bytes());
            v.extend_from_slice(&chunk.nfrag.to_be_bytes());
            v.extend_from_slice(&chunk.data);
        }
        Body::Ack { ack, bitmap } => {
            v.extend_from_slice(&ack.to_be_bytes());
            let n = bitmap.len().min(MAX_BITMAP);
            v.extend_from_slice(&(n as u16).to_be_bytes());
            v.extend_from_slice(&bitmap[..n]);
        }
        Body::Ping { time_ms, proto, name } | Body::Pong { time_ms, proto, name } => {
            v.extend_from_slice(&time_ms.to_be_bytes());
            v.extend_from_slice(&proto.to_be_bytes());
            put_str8(&mut v, name);
        }
        Body::Bye => {}
    }
    v
}

pub fn decode(p: &[u8]) -> Option<Frame> {
    if p.len() < 19 || p[..2] != MAGIC {
        return None;
    }
    let mut r = Rd(&p[3..]);
    let src = r.u64()?;
    let dst = r.u64()?;
    let body = match p[2] {
        DATA => {
            let ack = r.u32()?;
            let sack = r.u32()?;
            let seq = r.u32()?;
            let frag = r.u16()?;
            let nfrag = r.u16()?;
            Body::Data { ack, sack, chunk: Chunk { seq, frag, nfrag, data: r.rest().to_vec() } }
        }
        ACK => {
            let ack = r.u32()?;
            let n = r.u16()? as usize;
            if n > MAX_BITMAP {
                return None;
            }
            Body::Ack { ack, bitmap: r.take(n)?.to_vec() }
        }
        PING => Body::Ping { time_ms: r.u32()?, proto: r.u16()?, name: r.str8()? },
        PONG => Body::Pong { time_ms: r.u32()?, proto: r.u16()?, name: r.str8()? },
        BYE => Body::Bye,
        _ => return None,
    };
    Some(Frame { src, dst, body })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_round_trip() {
        let frames = [
            Frame { src: 1, dst: 2, body: Body::Data { ack: 3, sack: 4, chunk: Chunk { seq: 5, frag: 0, nfrag: 1, data: b"abc".to_vec() } } },
            Frame { src: u64::MAX, dst: 0, body: Body::Ack { ack: 9, bitmap: vec![1, 0, 0x80] } },
            Frame { src: 3, dst: 4, body: Body::Ack { ack: 0, bitmap: vec![] } },
            Frame { src: 7, dst: 0, body: Body::Ping { time_ms: 123, proto: PROTO, name: "Ann".into() } },
            Frame { src: 7, dst: 8, body: Body::Pong { time_ms: 123, proto: PROTO, name: "Bob".into() } },
            Frame { src: 7, dst: 8, body: Body::Bye },
        ];
        for f in frames {
            assert_eq!(decode(&encode(&f)).as_ref(), Some(&f));
        }
        assert!(decode(b"MN").is_none());
        assert!(decode(&[b'M', b'N', 9, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 2]).is_none());
        let mut short = encode(&Frame { src: 1, dst: 2, body: Body::Ack { ack: 1, bitmap: vec![2] } });
        short.pop();
        assert!(decode(&short).is_none());
    }

    #[test]
    fn data_frames_fit_a_safe_datagram() {
        let f = Frame { src: 1, dst: 2, body: Body::Data { ack: 0, sack: 0, chunk: Chunk { seq: 0, frag: 0, nfrag: 1, data: vec![0; crate::reliable::CHUNK] } } };
        // DIRECT adds 10 bytes, IPv4 + UDP 28.
        assert!(encode(&f).len() + 10 + 28 <= 1200);
        let a = Frame { src: 1, dst: 2, body: Body::Ack { ack: 0, bitmap: vec![0xff; MAX_BITMAP] } };
        assert!(encode(&a).len() + 10 + 28 <= 1200);
    }
}
