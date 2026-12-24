//! Keys, handshakes and sealed packets between players.
//!
//! * Every endpoint has an Ed25519 [`Identity`], new each start. Its player id is
//!   the first 8 bytes of `SHA-256("m2native-id:" || public key)`, so ids are
//!   self-certifying: whoever proves the key behind an id is that player.
//! * Each link starts with a Noise handshake, `Noise_NNpsk0_25519_ChaChaPoly_BLAKE2s`
//!   (two messages, fresh X25519 keys on both sides), with the room's link key as
//!   the pre-shared key: only players who know the room code can complete one, and
//!   the traffic keys are new for every link (forward secrecy).
//! * Both ends then prove their identity inside the encrypted link: each signs the
//!   handshake hash with both player ids ([`auth_message`]), so the signature
//!   cannot be replayed on another link or reflected back.
//! * Every packet after the handshake is ChaCha20-Poly1305 with an explicit 64-bit
//!   counter as nonce (Noise's stateless transport), checked against a sliding
//!   replay window ([`ReplayWindow`]): packets may arrive out of order or twice,
//!   as UDP delivers them, but each is accepted at most once.
//!
//! The crates are `snow` (Noise) and `ed25519-dalek`; nothing here is hand-rolled
//! cryptography beyond the replay window.

use std::time::Instant;

use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};

use crate::util::{fill_random, sha};

/// The Noise protocol of every link.
pub const NOISE_PATTERN: &str = "Noise_NNpsk0_25519_ChaChaPoly_BLAKE2s";
/// Mixed into every handshake: links of another protocol version never complete.
pub const PROLOGUE: &[u8] = b"m2native link v2";
/// AEAD tag added to every sealed packet.
pub const TAG: usize = 16;
/// Length of each handshake message (an ephemeral key and an empty sealed payload).
pub const HANDSHAKE_LEN: usize = 32 + TAG;

pub type PublicKey = [u8; 32];
pub type Sig = [u8; 64];

/// The player id that belongs to a public key (never 0).
pub fn id_of(pk: &PublicKey) -> u64 {
    let h = sha(&[b"m2native-id:", pk]);
    u64::from_be_bytes(h[..8].try_into().unwrap())
}

/// A player's signing key, made anew each start.
pub struct Identity {
    key: SigningKey,
    id: u64,
}

impl Identity {
    pub fn generate() -> Identity {
        loop {
            let mut seed = [0u8; 32];
            fill_random(&mut seed);
            let key = SigningKey::from_bytes(&seed);
            let id = id_of(&key.verifying_key().to_bytes());
            if id != 0 {
                return Identity { key, id };
            }
        }
    }

    pub fn id(&self) -> u64 {
        self.id
    }

    pub fn public(&self) -> PublicKey {
        self.key.verifying_key().to_bytes()
    }

    pub fn sign(&self, msg: &[u8]) -> Sig {
        self.key.sign(msg).to_bytes()
    }
}

/// Whether `sig` is `pk`'s signature of `msg` (strict: no malleable encodings).
pub fn verify(pk: &PublicKey, msg: &[u8], sig: &Sig) -> bool {
    match VerifyingKey::from_bytes(pk) {
        Ok(k) => k.verify_strict(msg, &Signature::from_bytes(sig)).is_ok(),
        Err(_) => false,
    }
}

/// What a player signs to prove it holds `signer`'s key on the link with
/// handshake hash `hh` to `peer`.
pub fn auth_message(hh: &[u8; 32], signer: u64, peer: u64) -> Vec<u8> {
    let mut v = Vec::with_capacity(16 + 32 + 16);
    v.extend_from_slice(b"m2native-auth/2:");
    v.extend_from_slice(hh);
    v.extend_from_slice(&signer.to_be_bytes());
    v.extend_from_slice(&peer.to_be_bytes());
    v
}

/// Whether (`pk`, `sig`) proves that `claimed` is talking on the link with
/// handshake hash `hh` to `me`.
pub fn check_auth(hh: &[u8; 32], claimed: u64, me: u64, pk: &PublicKey, sig: &Sig) -> bool {
    id_of(pk) == claimed && verify(pk, &auth_message(hh, claimed, me), sig)
}

fn builder(psk: &[u8; 32]) -> snow::Builder<'_> {
    snow::Builder::new(NOISE_PATTERN.parse().expect("valid noise pattern")).psk(0, psk).prologue(PROLOGUE)
}

/// Our half of a handshake we started.
pub struct Handshake {
    hs: snow::HandshakeState,
    pub started: Instant,
}

impl Handshake {
    /// Start a handshake: returns the state and the first message.
    pub fn initiate(psk: &[u8; 32], now: Instant) -> Option<(Handshake, Vec<u8>)> {
        let mut hs = builder(psk).build_initiator().ok()?;
        let mut out = [0u8; 128];
        let n = hs.write_message(&[], &mut out).ok()?;
        Some((Handshake { hs, started: now }, out[..n].to_vec()))
    }

    /// Answer a first message: returns the session and the second message, or
    /// `None` if the message is not from someone with the same room key.
    pub fn respond(psk: &[u8; 32], msg1: &[u8]) -> Option<(Session, Vec<u8>)> {
        if msg1.len() != HANDSHAKE_LEN {
            return None;
        }
        let mut hs = builder(psk).build_responder().ok()?;
        let mut scratch = [0u8; 64];
        hs.read_message(msg1, &mut scratch).ok()?;
        let mut out = [0u8; 128];
        let n = hs.write_message(&[], &mut out).ok()?;
        Some((Session::new(hs)?, out[..n].to_vec()))
    }

    /// Take the answer: the session, or `None` if the answer does not fit.
    pub fn finish(mut self, msg2: &[u8]) -> Option<Session> {
        if msg2.len() != HANDSHAKE_LEN {
            return None;
        }
        let mut scratch = [0u8; 64];
        self.hs.read_message(msg2, &mut scratch).ok()?;
        Session::new(self.hs)
    }
}

/// Accepts each counter at most once, out of order within the last
/// [`ReplayWindow::SIZE`] counters.
#[derive(Clone, Debug, Default)]
pub struct ReplayWindow {
    /// One past the highest counter accepted (0: none yet).
    top: u64,
    /// Bit `i` set: counter `top - 1 - i` was accepted.
    bits: [u64; 16],
}

impl ReplayWindow {
    pub const SIZE: u64 = 1024;

    fn bit(&self, i: u64) -> bool {
        self.bits[(i / 64) as usize] >> (i % 64) & 1 == 1
    }

    fn set(&mut self, i: u64) {
        self.bits[(i / 64) as usize] |= 1 << (i % 64);
    }

    /// Whether `c` may still be accepted (not seen, not too old).
    pub fn fresh(&self, c: u64) -> bool {
        if c >= self.top {
            return c != u64::MAX;
        }
        let back = self.top - 1 - c;
        back < Self::SIZE && !self.bit(back)
    }

    /// Note `c` as accepted (after it was checked with [`ReplayWindow::fresh`] and
    /// the packet authenticated).
    pub fn accept(&mut self, c: u64) {
        if c >= self.top {
            let shift = c + 1 - self.top;
            if shift >= Self::SIZE {
                self.bits = [0; 16];
            } else {
                // Shift the whole window left by `shift` bits.
                let (words, rest) = ((shift / 64) as usize, (shift % 64) as u32);
                let old = self.bits;
                for i in (0..16).rev() {
                    let lo = if i >= words { old[i - words] } else { 0 };
                    let lower = if i > words && rest > 0 { old[i - words - 1] >> (64 - rest) } else { 0 };
                    self.bits[i] = if rest > 0 { lo << rest | lower } else { lo };
                }
            }
            self.top = c + 1;
            self.set(0);
        } else {
            self.set(self.top - 1 - c);
        }
    }
}

/// An established link: keys for both directions, the handshake hash the
/// identities are bound to, and the counters.
pub struct Session {
    ts: snow::StatelessTransportState,
    hash: [u8; 32],
    next: u64,
    replay: ReplayWindow,
}

impl Session {
    fn new(hs: snow::HandshakeState) -> Option<Session> {
        let hash: [u8; 32] = hs.get_handshake_hash().get(..32)?.try_into().ok()?;
        let ts = hs.into_stateless_transport_mode().ok()?;
        Some(Session { ts, hash, next: 0, replay: ReplayWindow::default() })
    }

    /// The handshake hash, the same on both ends.
    pub fn hash(&self) -> &[u8; 32] {
        &self.hash
    }

    /// Encrypt one packet: its counter and the ciphertext.
    pub fn seal(&mut self, plain: &[u8]) -> (u64, Vec<u8>) {
        let c = self.next;
        self.next += 1;
        let mut out = vec![0u8; plain.len() + TAG];
        let n = self.ts.write_message(c, plain, &mut out).expect("buffer is large enough");
        out.truncate(n);
        (c, out)
    }

    /// Decrypt one packet; `None` if it is forged, damaged, replayed or too old.
    pub fn open(&mut self, counter: u64, ct: &[u8]) -> Option<Vec<u8>> {
        if ct.len() < TAG || !self.replay.fresh(counter) {
            return None;
        }
        let mut out = vec![0u8; ct.len()];
        let n = self.ts.read_message(counter, ct, &mut out).ok()?;
        self.replay.accept(counter);
        out.truncate(n);
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair(psk_a: &[u8; 32], psk_b: &[u8; 32]) -> Option<(Session, Session)> {
        let t = Instant::now();
        let (hs, m1) = Handshake::initiate(psk_a, t)?;
        let (b, m2) = Handshake::respond(psk_b, &m1)?;
        let a = hs.finish(&m2)?;
        Some((a, b))
    }

    #[test]
    fn handshake_needs_the_same_room_key() {
        assert!(pair(&[1; 32], &[2; 32]).is_none());
        let (mut a, mut b) = pair(&[7; 32], &[7; 32]).unwrap();
        assert_eq!(a.hash(), b.hash());
        let (c, ct) = a.seal(b"hello");
        assert_ne!(&ct[..5], b"hello");
        assert_eq!(b.open(c, &ct).as_deref(), Some(&b"hello"[..]));
        let (c, ct) = b.seal(b"back");
        assert_eq!(a.open(c, &ct).as_deref(), Some(&b"back"[..]));
        // A second link between the same players has other keys.
        let (_, mut b2) = pair(&[7; 32], &[7; 32]).unwrap();
        let (c, ct) = a.seal(b"x");
        assert!(b2.open(c, &ct).is_none());
        assert_eq!(b.open(c, &ct).as_deref(), Some(&b"x"[..]));
    }

    #[test]
    fn forged_replayed_and_reflected_packets_are_refused() {
        let (mut a, mut b) = pair(&[3; 32], &[3; 32]).unwrap();
        let (c, ct) = a.seal(b"data");
        let mut bad = ct.clone();
        bad[0] ^= 1;
        assert!(b.open(c, &bad).is_none());
        assert!(b.open(c + 1, &ct).is_none(), "the counter is the nonce");
        assert!(b.open(c, &ct).is_some());
        assert!(b.open(c, &ct).is_none(), "replay");
        // Our own packet sent back to us does not open (keys differ per direction).
        let (c2, ct2) = a.seal(b"mine");
        assert!(a.open(c2, &ct2).is_none());
    }

    #[test]
    fn out_of_order_within_the_window() {
        let (mut a, mut b) = pair(&[3; 32], &[3; 32]).unwrap();
        let pkts: Vec<(u64, Vec<u8>)> = (0..3000).map(|i| a.seal(&(i as u32).to_be_bytes())).collect();
        // Every other packet first, then the rest in reverse.
        for p in pkts.iter().step_by(2) {
            assert!(b.open(p.0, &p.1).is_some());
        }
        let mut late = 0;
        for p in pkts.iter().skip(1).step_by(2).rev() {
            if b.open(p.0, &p.1).is_some() {
                late += 1;
            }
        }
        // Only those within the last 1,024 counters are still taken.
        assert_eq!(late, 512);
        for p in &pkts {
            assert!(b.open(p.0, &p.1).is_none());
        }
    }

    #[test]
    fn replay_window_shifts() {
        let mut w = ReplayWindow::default();
        for c in [0u64, 1, 5, 64, 63, 200, 130] {
            assert!(w.fresh(c), "{c}");
            w.accept(c);
            assert!(!w.fresh(c), "{c}");
        }
        for c in [0u64, 1, 5, 64, 63, 200, 130] {
            assert!(!w.fresh(c), "{c} stays seen after the window moved");
        }
        for c in [2u64, 3, 4, 6, 65, 129, 199, 201] {
            assert!(w.fresh(c), "{c}");
        }
        w.accept(5000);
        assert!(!w.fresh(200) && !w.fresh(3976) && w.fresh(3977) && w.fresh(4999));
        assert!(!w.fresh(u64::MAX));
    }

    #[test]
    fn identities_and_auth() {
        let a = Identity::generate();
        let b = Identity::generate();
        assert_ne!(a.id(), b.id());
        assert_eq!(id_of(&a.public()), a.id());
        let hh = [9u8; 32];
        let sig = a.sign(&auth_message(&hh, a.id(), b.id()));
        assert!(check_auth(&hh, a.id(), b.id(), &a.public(), &sig));
        // Not for another link, another peer, reflected, or another id.
        assert!(!check_auth(&[8; 32], a.id(), b.id(), &a.public(), &sig));
        assert!(!check_auth(&hh, a.id(), 5, &a.public(), &sig));
        assert!(!check_auth(&hh, b.id(), a.id(), &a.public(), &sig));
        assert!(!check_auth(&hh, b.id(), b.id(), &a.public(), &sig));
        let mut bad = sig;
        bad[10] ^= 1;
        assert!(!check_auth(&hh, a.id(), b.id(), &a.public(), &bad));
    }
}
