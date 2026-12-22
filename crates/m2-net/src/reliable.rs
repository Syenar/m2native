//! Reliable, ordered delivery of messages over datagrams that may be lost,
//! duplicated or reordered.
//!
//! New in m2native (m2online hands raw LAN datagrams to the original game, which has
//! its own reliability layer). Each link has one ordered stream of messages. A message
//! is cut into chunks of at most [`CHUNK`] bytes; every chunk has a sequence number
//! and its index in the message. The receiver acknowledges cumulatively (`ack` = the
//! next sequence number it is waiting for) plus a selective bitmap of the chunks after
//! that (32 bits piggybacked on data, up to the whole receive window in a separate
//! acknowledgement). The sender retransmits a chunk when no acknowledgement came
//! within the retransmission timeout, which follows RFC 6298 (smoothed RTT plus four
//! deviations, Karn's rule: no samples from retransmitted chunks), doubling per retry;
//! or sooner, when a chunk sent noticeably later has already been acknowledged (the
//! idea of RACK, RFC 8985). How many chunks may be in flight follows a congestion
//! window that grows with acknowledgements and halves on loss (as TCP's, RFC 5681),
//! so a big message does not flood a home router or a socket buffer.
//!
//! This is sans-IO: [`Reliable`] never touches a socket or a clock; the endpoint feeds
//! it what arrived and the current time, and sends what it hands back.

use std::collections::{BTreeMap, VecDeque};
use std::time::{Duration, Instant};

/// Payload bytes per chunk: with all headers a datagram stays under 1200 bytes,
/// which passes any internet path without IP fragmentation.
pub const CHUNK: usize = 1100;
/// Largest message.
pub const MAX_MESSAGE: usize = 4 << 20;
/// Chunks sent but not yet acknowledged, at most.
pub const SEND_WINDOW: usize = 512;
/// Chunks ahead of the next expected one that the receiver keeps.
pub const RECV_WINDOW: u32 = 4096;

/// Congestion window at the start and after a timeout, in chunks.
const CWND_INITIAL: f64 = 16.0;
const CWND_MIN: f64 = 4.0;

const RTO_INITIAL: Duration = Duration::from_millis(300);
const RTO_MIN: Duration = Duration::from_millis(100);
const RTO_MAX: Duration = Duration::from_secs(3);
const BACKOFF_MAX: Duration = Duration::from_secs(5);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chunk {
    pub seq: u32,
    /// Index of this chunk in its message.
    pub frag: u16,
    /// Number of chunks in the message (at least 1).
    pub nfrag: u16,
    pub data: Vec<u8>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    /// The message is larger than [`MAX_MESSAGE`].
    TooLarge(usize),
    /// The other side broke the protocol (bad chunk numbering); drop the link.
    Protocol(&'static str),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::TooLarge(n) => write!(f, "message of {n} bytes is larger than {MAX_MESSAGE}"),
            Error::Protocol(m) => write!(f, "protocol error: {m}"),
        }
    }
}

impl std::error::Error for Error {}

struct Pending {
    chunk: Chunk,
    first_sent: Instant,
    last_sent: Instant,
    tries: u32,
}

/// Bit `i` of `bitmap` (least significant bit of byte 0 first): chunk `ack + 1 + i`.
fn bit(bitmap: &[u8], i: u32) -> bool {
    bitmap.get((i / 8) as usize).is_some_and(|b| b >> (i % 8) & 1 != 0)
}

/// One direction pair of a link: what we send and what we receive.
pub struct Reliable {
    next_seq: u32,
    /// Queued, not sent yet (in sequence order).
    queue: VecDeque<Chunk>,
    /// Sent, waiting for an acknowledgement.
    in_flight: BTreeMap<u32, Pending>,
    next_expected: u32,
    out_of_order: BTreeMap<u32, Chunk>,
    partial: Option<(u16, Vec<u8>, u16)>, // (nfrag, bytes so far, chunks so far)
    srtt: Option<f64>,
    rttvar: f64,
    rto: Duration,
    ack_due: bool,
    /// When the latest-sent chunk that was acknowledged on its first try was sent.
    latest_acked_sent: Option<Instant>,
    cwnd: f64,
    ssthresh: f64,
    /// Losses of chunks sent before this were already answered by shrinking the window.
    recovery_start: Option<Instant>,
    /// Chunks sent again after a timeout (for diagnostics).
    pub retransmits: u64,
}

impl Default for Reliable {
    fn default() -> Self {
        Reliable::new()
    }
}

impl Reliable {
    pub fn new() -> Reliable {
        Reliable {
            next_seq: 0,
            queue: VecDeque::new(),
            in_flight: BTreeMap::new(),
            next_expected: 0,
            out_of_order: BTreeMap::new(),
            partial: None,
            srtt: None,
            rttvar: 0.0,
            rto: RTO_INITIAL,
            ack_due: false,
            latest_acked_sent: None,
            cwnd: CWND_INITIAL,
            ssthresh: SEND_WINDOW as f64,
            recovery_start: None,
            retransmits: 0,
        }
    }

    /// Queue a message.
    pub fn send(&mut self, msg: &[u8]) -> Result<(), Error> {
        if msg.len() > MAX_MESSAGE {
            return Err(Error::TooLarge(msg.len()));
        }
        let n = msg.len().div_ceil(CHUNK).max(1);
        for i in 0..n {
            let data = msg[(i * CHUNK).min(msg.len())..((i + 1) * CHUNK).min(msg.len())].to_vec();
            self.queue.push_back(Chunk { seq: self.next_seq, frag: i as u16, nfrag: n as u16, data });
            self.next_seq = self.next_seq.wrapping_add(1);
        }
        Ok(())
    }

    /// Chunks to transmit now: lost ones again, then new ones while the window
    /// allows.
    pub fn poll(&mut self, now: Instant) -> Vec<Chunk> {
        let mut out = Vec::new();
        let reorder = self.srtt.map_or(Duration::from_millis(10), |s| Duration::from_secs_f64(s / 4.0)).clamp(Duration::from_millis(1), Duration::from_millis(50));
        let lost_before = self.latest_acked_sent.and_then(|t| t.checked_sub(reorder));
        // (sent at, timed out) of the oldest transmission found lost this time.
        let mut loss: Option<(Instant, bool)> = None;
        for p in self.in_flight.values_mut() {
            let wait = backoff(self.rto, p.tries);
            let overtaken = lost_before.is_some_and(|t| p.last_sent < t);
            let timed_out = now.saturating_duration_since(p.last_sent) >= wait;
            if overtaken || timed_out {
                if loss.is_none_or(|(t, _)| p.last_sent < t) {
                    loss = Some((p.last_sent, timed_out && !overtaken));
                }
                p.last_sent = now;
                p.tries += 1;
                self.retransmits += 1;
                out.push(p.chunk.clone());
            }
        }
        if let Some((sent, timeout)) = loss {
            // Shrink the window once per round of losses.
            if self.recovery_start.is_none_or(|r| sent >= r) {
                self.recovery_start = Some(now);
                self.ssthresh = (self.cwnd / 2.0).max(CWND_MIN);
                self.cwnd = if timeout { CWND_MIN } else { self.ssthresh };
            }
        }
        let window = (self.cwnd as usize).clamp(CWND_MIN as usize, SEND_WINDOW);
        while self.in_flight.len() < window {
            let Some(c) = self.queue.pop_front() else { break };
            out.push(c.clone());
            self.in_flight.insert(c.seq, Pending { chunk: c, first_sent: now, last_sent: now, tries: 1 });
        }
        out
    }

    /// When the next retransmission falls due, if anything is in flight.
    pub fn next_timeout(&self) -> Option<Instant> {
        self.in_flight.values().map(|p| p.last_sent + backoff(self.rto, p.tries)).min()
    }

    /// Our acknowledgement fields: (next expected sequence number, selective bitmap
    /// of the 32 after it).
    pub fn ack_fields(&self) -> (u32, u32) {
        let (ack, bits) = self.ack_bitmap(32);
        let mut b = [0u8; 4];
        b[..bits.len()].copy_from_slice(&bits);
        (ack, u32::from_le_bytes(b))
    }

    /// The next expected sequence number and a bitmap of the chunks after it that
    /// arrived (at most `max_bits`, trailing zero bytes left out).
    pub fn ack_bitmap(&self, max_bits: u32) -> (u32, Vec<u8>) {
        let mut bits = vec![0u8; max_bits.div_ceil(8) as usize];
        for &s in self.out_of_order.keys() {
            let i = s.wrapping_sub(self.next_expected).wrapping_sub(1);
            if i < max_bits {
                bits[(i / 8) as usize] |= 1 << (i % 8);
            }
        }
        while bits.last() == Some(&0) {
            bits.pop();
        }
        (self.next_expected, bits)
    }

    /// Something arrived that should be acknowledged; clears the flag.
    pub fn take_ack_due(&mut self) -> bool {
        std::mem::take(&mut self.ack_due)
    }

    /// The other side acknowledged everything before `ack`, and the chunks in `sack`.
    pub fn on_ack(&mut self, ack: u32, sack: u32, now: Instant) {
        self.on_ack_bitmap(ack, &sack.to_le_bytes(), now)
    }

    /// The other side acknowledged everything before `ack`, and the chunks in
    /// `bitmap` (see [`Reliable::ack_bitmap`]).
    pub fn on_ack_bitmap(&mut self, ack: u32, bitmap: &[u8], now: Instant) {
        // Ignore acknowledgements of chunks never sent (a confused or hostile peer),
        // and stale ones from before the oldest chunk still in flight.
        let low = self.lowest_unacked();
        let sent_end = self.queue.front().map(|c| c.seq).unwrap_or(self.next_seq);
        if ack.wrapping_sub(low) > sent_end.wrapping_sub(low) {
            return;
        }
        let mut sample = None;
        let done: Vec<u32> =
            self.in_flight.keys().copied().filter(|&s| seq_lt(s, ack) || (seq_lt(ack, s) && bit(bitmap, s.wrapping_sub(ack) - 1))).collect();
        for s in done {
            if let Some(p) = self.in_flight.remove(&s) {
                self.cwnd += if self.cwnd < self.ssthresh { 1.0 } else { 1.0 / self.cwnd };
                self.cwnd = self.cwnd.min(SEND_WINDOW as f64);
                if p.tries == 1 {
                    sample = Some(now.saturating_duration_since(p.first_sent));
                    if self.latest_acked_sent.is_none_or(|t| t < p.last_sent) {
                        self.latest_acked_sent = Some(p.last_sent);
                    }
                }
            }
        }
        if let Some(r) = sample {
            self.rtt_sample(r);
        }
    }

    fn lowest_unacked(&self) -> u32 {
        self.in_flight.keys().next().copied().unwrap_or(self.queue.front().map(|c| c.seq).unwrap_or(self.next_seq))
    }

    fn rtt_sample(&mut self, r: Duration) {
        let r = r.as_secs_f64();
        match self.srtt {
            None => {
                self.srtt = Some(r);
                self.rttvar = r / 2.0;
            }
            Some(s) => {
                self.rttvar = 0.75 * self.rttvar + 0.25 * (s - r).abs();
                self.srtt = Some(0.875 * s + 0.125 * r);
            }
        }
        let rto = self.srtt.unwrap() + (4.0 * self.rttvar).max(0.010);
        self.rto = Duration::from_secs_f64(rto).clamp(RTO_MIN, RTO_MAX);
    }

    /// A chunk arrived. Returns the messages it completed, in order.
    pub fn on_data(&mut self, c: Chunk) -> Result<Vec<Vec<u8>>, Error> {
        self.ack_due = true;
        if c.nfrag == 0 || c.frag >= c.nfrag || c.nfrag as usize > MAX_MESSAGE.div_ceil(CHUNK) || c.data.len() > CHUNK {
            return Err(Error::Protocol("bad chunk header"));
        }
        let ahead = c.seq.wrapping_sub(self.next_expected);
        if ahead >= RECV_WINDOW {
            // Already delivered (a duplicate), or too far ahead to keep.
            return Ok(Vec::new());
        }
        self.out_of_order.entry(c.seq).or_insert(c);
        let mut done = Vec::new();
        while let Some(c) = self.out_of_order.remove(&self.next_expected) {
            self.next_expected = self.next_expected.wrapping_add(1);
            match &mut self.partial {
                None => {
                    if c.frag != 0 {
                        return Err(Error::Protocol("message does not start at chunk 0"));
                    }
                    if c.nfrag == 1 {
                        done.push(c.data);
                    } else {
                        self.partial = Some((c.nfrag, c.data, 1));
                    }
                }
                Some((nfrag, bytes, got)) => {
                    if c.nfrag != *nfrag || c.frag != *got {
                        return Err(Error::Protocol("chunks of a message out of step"));
                    }
                    bytes.extend_from_slice(&c.data);
                    *got += 1;
                    if *got == *nfrag {
                        let (_, bytes, _) = self.partial.take().unwrap();
                        done.push(bytes);
                    }
                }
            }
        }
        Ok(done)
    }

    /// Chunks queued or in flight.
    pub fn unacked(&self) -> usize {
        self.queue.len() + self.in_flight.len()
    }

    /// Smoothed round-trip time, once measured.
    pub fn srtt(&self) -> Option<Duration> {
        self.srtt.map(Duration::from_secs_f64)
    }

    pub fn rto(&self) -> Duration {
        self.rto
    }

    /// Chunks that may be in flight now.
    pub fn window(&self) -> usize {
        (self.cwnd as usize).clamp(CWND_MIN as usize, SEND_WINDOW)
    }
}

fn backoff(rto: Duration, tries: u32) -> Duration {
    (rto * (1u32 << (tries.saturating_sub(1)).min(5))).min(BACKOFF_MAX)
}

/// `a < b` in sequence space (correct across wrap-around for distances under 2^31).
fn seq_lt(a: u32, b: u32) -> bool {
    a != b && b.wrapping_sub(a) < 1 << 31
}

#[cfg(test)]
mod tests {
    use super::*;

    /// xorshift64*: deterministic test randomness.
    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 >> 12;
            self.0 ^= self.0 << 25;
            self.0 ^= self.0 >> 27;
            self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
        }
        fn below(&mut self, n: u64) -> u64 {
            self.next() % n
        }
    }

    enum Wire {
        Data(Chunk, u32, u32),
        Ack(u32, u32),
    }

    /// Two ends over a channel that loses `loss` percent, duplicates some, and delays
    /// by 20 ms plus up to `jitter` ms (reordering when the jitter is large).
    fn run(seed: u64, loss: u64, jitter: u64, msgs: &[Vec<u8>]) -> (Vec<Vec<u8>>, u64) {
        let mut rng = Rng(seed);
        let (mut a, mut b) = (Reliable::new(), Reliable::new());
        for m in msgs {
            a.send(m).unwrap();
        }
        let t0 = Instant::now();
        let mut in_air: Vec<(Instant, bool, Wire)> = Vec::new(); // (arrival, to_b, packet)
        let mut got = Vec::new();
        let mut now = t0;
        for _ in 0..200_000 {
            now += Duration::from_millis(5);
            for c in a.poll(now) {
                let (ack, sack) = a.ack_fields();
                for _ in 0..if rng.below(100) < 3 { 2 } else { 1 } {
                    if rng.below(100) >= loss {
                        let at = now + Duration::from_millis(20 + rng.below(jitter + 1));
                        in_air.push((at, true, Wire::Data(c.clone(), ack, sack)));
                    }
                }
            }
            if b.take_ack_due() {
                let (ack, sack) = b.ack_fields();
                if rng.below(100) >= loss {
                    in_air.push((now + Duration::from_millis(20 + rng.below(jitter + 1)), false, Wire::Ack(ack, sack)));
                }
            }
            let (due, rest): (Vec<_>, Vec<_>) = in_air.into_iter().partition(|(t, _, _)| *t <= now);
            in_air = rest;
            for (_, to_b, w) in due {
                match (to_b, w) {
                    (true, Wire::Data(c, ack, sack)) => {
                        b.on_ack(ack, sack, now);
                        got.extend(b.on_data(c).unwrap());
                    }
                    (false, Wire::Ack(ack, sack)) => a.on_ack(ack, sack, now),
                    _ => unreachable!(),
                }
            }
            if got.len() == msgs.len() && a.unacked() == 0 {
                break;
            }
        }
        (got, a.retransmits)
    }

    fn messages(seed: u64, n: usize, max: usize) -> Vec<Vec<u8>> {
        let mut rng = Rng(seed);
        (0..n)
            .map(|i| {
                let len = rng.below(max as u64 + 1) as usize;
                (0..len).map(|j| (i * 31 + j * 7) as u8).collect()
            })
            .collect()
    }

    #[test]
    fn perfect_channel_delivers_in_order() {
        let msgs = messages(1, 50, 3000);
        let (got, re) = run(7, 0, 0, &msgs);
        assert_eq!(got, msgs);
        assert_eq!(re, 0, "nothing lost, nothing reordered: nothing resent");
        // Heavy reordering: early loss detection resends some, but all arrive once.
        let (got, _) = run(7, 0, 60, &msgs);
        assert_eq!(got, msgs);
    }

    #[test]
    fn lossy_channel_still_delivers_everything_once_in_order() {
        for seed in 1..6 {
            let msgs = messages(seed, 300, 4000);
            let (got, re) = run(seed * 1000 + 3, 25, 60, &msgs);
            assert_eq!(got.len(), msgs.len(), "seed {seed}");
            assert!(got == msgs, "seed {seed}: content or order differs");
            assert!(re > 0);
        }
    }

    #[test]
    fn big_and_empty_messages() {
        let big: Vec<u8> = (0..1_000_000u32).map(|i| (i % 251) as u8).collect();
        let msgs = vec![Vec::new(), big, vec![1], Vec::new()];
        let (got, _) = run(3, 10, 30, &msgs);
        assert_eq!(got, msgs);
        let mut r = Reliable::new();
        assert_eq!(r.send(&vec![0; MAX_MESSAGE + 1]), Err(Error::TooLarge(MAX_MESSAGE + 1)));
    }

    #[test]
    fn window_limits_what_is_in_flight() {
        let mut r = Reliable::new();
        r.send(&vec![0; CHUNK * (SEND_WINDOW + 10)]).unwrap();
        let mut now = Instant::now();
        assert_eq!(r.poll(now).len(), CWND_INITIAL as usize);
        assert!(r.poll(now).is_empty());
        // Slow start: every acknowledged chunk lets two more go.
        now += Duration::from_millis(40);
        r.on_ack(5, 0, now);
        assert_eq!(r.poll(now).len(), 10);
        assert!(r.srtt().is_some());
        let mut acked = 5;
        while acked < 400 {
            now += Duration::from_millis(40);
            acked += r.window() as u32 / 2;
            r.on_ack(acked, 0, now);
            r.poll(now);
        }
        assert_eq!(r.window(), SEND_WINDOW, "never more than the send window");
        // A timeout shrinks the window to the minimum.
        now += Duration::from_secs(10);
        let resent = r.poll(now);
        assert!(!resent.is_empty());
        assert_eq!(r.window(), CWND_MIN as usize);
    }

    #[test]
    fn acks_for_unsent_chunks_are_ignored() {
        let mut r = Reliable::new();
        r.send(b"x").unwrap();
        let now = Instant::now();
        r.poll(now);
        r.on_ack(1000, 0, now);
        assert_eq!(r.unacked(), 1);
        r.on_ack(1, 0, now);
        assert_eq!(r.unacked(), 0);
    }

    #[test]
    fn retransmission_timer_backs_off() {
        let mut r = Reliable::new();
        r.send(b"x").unwrap();
        let t = Instant::now();
        assert_eq!(r.poll(t).len(), 1);
        assert!(r.poll(t + Duration::from_millis(299)).is_empty());
        assert_eq!(r.poll(t + Duration::from_millis(300)).len(), 1);
        assert!(r.poll(t + Duration::from_millis(899)).is_empty());
        assert_eq!(r.poll(t + Duration::from_millis(900)).len(), 1);
        assert_eq!(r.next_timeout(), Some(t + Duration::from_millis(900 + 1200)));
    }

    #[test]
    fn bad_chunks_are_protocol_errors() {
        let mut r = Reliable::new();
        assert!(r.on_data(Chunk { seq: 0, frag: 1, nfrag: 1, data: vec![] }).is_err());
        assert!(r.on_data(Chunk { seq: 0, frag: 1, nfrag: 2, data: vec![] }).is_err());
        let mut r = Reliable::new();
        r.on_data(Chunk { seq: 0, frag: 0, nfrag: 2, data: vec![1] }).unwrap();
        assert!(r.on_data(Chunk { seq: 1, frag: 0, nfrag: 1, data: vec![2] }).is_err());
        let mut r = Reliable::new();
        assert!(r.on_data(Chunk { seq: 0, frag: 0, nfrag: 1, data: vec![0; CHUNK + 1] }).is_err());
    }

    #[test]
    fn duplicates_and_far_chunks_are_dropped_but_acknowledged() {
        let mut r = Reliable::new();
        assert_eq!(r.on_data(Chunk { seq: 0, frag: 0, nfrag: 1, data: vec![9] }).unwrap(), vec![vec![9]]);
        assert!(r.take_ack_due());
        assert!(r.on_data(Chunk { seq: 0, frag: 0, nfrag: 1, data: vec![9] }).unwrap().is_empty());
        assert!(r.take_ack_due());
        assert!(r.on_data(Chunk { seq: RECV_WINDOW + 1, frag: 0, nfrag: 1, data: vec![] }).unwrap().is_empty());
        assert_eq!(r.ack_fields(), (1, 0));
        r.on_data(Chunk { seq: 3, frag: 0, nfrag: 1, data: vec![] }).unwrap();
        assert_eq!(r.ack_fields(), (1, 0b10));
    }

    #[test]
    fn long_bitmaps_acknowledge_the_whole_window() {
        let mut rx = Reliable::new();
        // Chunk 0 is lost; 1..=100 arrive.
        for seq in 1..=100 {
            rx.on_data(Chunk { seq, frag: 0, nfrag: 1, data: vec![] }).unwrap();
        }
        let (ack, bits) = rx.ack_bitmap(RECV_WINDOW);
        assert_eq!((ack, bits.len()), (0, 13));
        assert_eq!(rx.ack_fields(), (0, u32::MAX));
        let mut tx = Reliable::new();
        tx.cwnd = 200.0;
        for _ in 0..=100 {
            tx.send(b"x").unwrap();
        }
        let t = Instant::now();
        assert_eq!(tx.poll(t).len(), 101);
        tx.on_ack_bitmap(ack, &bits, t + Duration::from_millis(30));
        assert_eq!(tx.unacked(), 1, "only the lost chunk is left");
        // It was overtaken by chunks sent after it, but by less than the reordering
        // allowance: not yet resent.
        assert!(tx.poll(t + Duration::from_millis(31)).is_empty());
        // A chunk sent later is acknowledged: the old one counts as lost at once.
        tx.send(b"y").unwrap();
        let t2 = t + Duration::from_millis(60);
        assert_eq!(tx.poll(t2).len(), 1);
        // Chunk 101 is bit 100: byte 12, bit 4.
        let mut bits = vec![0u8; 13];
        bits[12] = 1 << 4;
        tx.on_ack_bitmap(0, &bits, t2 + Duration::from_millis(30));
        assert_eq!(tx.unacked(), 1);
        let again = tx.poll(t2 + Duration::from_millis(31));
        assert_eq!(again.iter().map(|c| c.seq).collect::<Vec<_>>(), [0], "resent before its timeout");
    }

    #[test]
    fn sequence_comparison_wraps() {
        assert!(seq_lt(u32::MAX, 0));
        assert!(seq_lt(1, 2));
        assert!(!seq_lt(2, 2));
        assert!(!seq_lt(5, 1));
    }
}
