//! Rate limits and abuse limits for what arrives from the network.
//!
//! Token buckets ([`Bucket`]) per source of packets: a direct path is keyed by the
//! sender's address, a relayed packet by the slot the relay says it came from (all
//! relayed traffic shares the relay's address). Packets over a source's budget are
//! dropped before any parsing or decryption; links are reliable, so a peer that
//! is merely fast sees its packets retransmitted later (back-pressure), and the
//! order and content of messages, and therefore lockstep, are unchanged. A source
//! that sends more than twice its budget for a whole second is reported as
//! flooding ([`Verdict::Flood`]) and the endpoint drops its link.
//!
//! Handshakes (which cost a Diffie-Hellman each) have their own, much smaller,
//! budget per source and a global one.

use std::collections::HashMap;
use std::hash::Hash;
use std::net::SocketAddrV4;
use std::time::{Duration, Instant};

/// Largest datagram taken off the socket: anything bigger than a 1500-byte
/// Ethernet frame can carry is not ours (our frames stay under 1,200 bytes).
pub const MAX_DATAGRAM: usize = 1472;

/// A token bucket: `rate` tokens a second, at most `burst` saved up.
#[derive(Clone, Debug)]
pub struct Bucket {
    rate: f64,
    burst: f64,
    tokens: f64,
    last: Instant,
    /// Start of the current one-second window, and what was dropped in it.
    window: Instant,
    dropped: u64,
}

impl Bucket {
    pub fn new(rate: f64, burst: f64, now: Instant) -> Bucket {
        Bucket { rate, burst, tokens: burst, last: now, window: now, dropped: 0 }
    }

    fn refill(&mut self, now: Instant) {
        let dt = now.saturating_duration_since(self.last).as_secs_f64();
        self.tokens = (self.tokens + dt * self.rate).min(self.burst);
        self.last = now;
    }

    /// Take `n` tokens if there are enough.
    pub fn take(&mut self, n: f64, now: Instant) -> bool {
        self.refill(now);
        if now.saturating_duration_since(self.window) >= Duration::from_secs(1) {
            self.window = now;
            self.dropped = 0;
        }
        if self.tokens >= n {
            self.tokens -= n;
            true
        } else {
            self.dropped += 1;
            false
        }
    }

    /// More was dropped in the current second than the bucket lets through in one.
    pub fn flooding(&self) -> bool {
        self.dropped as f64 > self.rate
    }
}

/// Budgets, per source unless said otherwise.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// Packets a second from one source, and the burst (a sync restore sends a
    /// couple of thousand chunks at once).
    pub packets: f64,
    pub packet_burst: f64,
    /// Handshake messages a second from one source.
    pub handshakes: f64,
    pub handshake_burst: f64,
    /// Handshake messages a second from everyone together.
    pub handshakes_total: f64,
    pub handshake_total_burst: f64,
    /// How long a player dropped for flooding is not linked with again.
    pub ban: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            packets: 8000.0,
            packet_burst: 16000.0,
            handshakes: 20.0,
            handshake_burst: 40.0,
            handshakes_total: 200.0,
            handshake_total_burst: 400.0,
            ban: Duration::from_secs(30),
        }
    }
}

/// Where a packet came from, for its budget.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Source {
    Direct(SocketAddrV4),
    Relayed(u8),
}

/// What to do with a packet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Pass,
    Drop,
    /// Dropped, and the source has been over twice its budget for a second.
    Flood,
}

/// Buckets per key, forgetting keys that have been quiet a while (so a stream of
/// spoofed sources cannot grow memory without bound).
pub struct Buckets<K> {
    map: HashMap<K, Bucket>,
    rate: f64,
    burst: f64,
    last_prune: Instant,
}

/// Keep at most this many sources; past it, the quiet ones are forgotten first.
const MAX_SOURCES: usize = 4096;

impl<K: Copy + Eq + Hash> Buckets<K> {
    pub fn new(rate: f64, burst: f64, now: Instant) -> Buckets<K> {
        Buckets { map: HashMap::new(), rate, burst, last_prune: now }
    }

    pub fn check(&mut self, key: K, now: Instant) -> Verdict {
        if now.saturating_duration_since(self.last_prune) >= Duration::from_secs(10) || self.map.len() >= MAX_SOURCES {
            self.last_prune = now;
            // A bucket that has refilled completely carries no information.
            let full = Duration::from_secs_f64(self.burst / self.rate.max(1e-9));
            self.map.retain(|_, b| now.saturating_duration_since(b.last) < full);
            if self.map.len() >= MAX_SOURCES {
                self.map.clear();
            }
        }
        let (rate, burst) = (self.rate, self.burst);
        let b = self.map.entry(key).or_insert_with(|| Bucket::new(rate, burst, now));
        if b.take(1.0, now) {
            Verdict::Pass
        } else if b.flooding() {
            Verdict::Flood
        } else {
            Verdict::Drop
        }
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
}

/// The endpoint's limits on incoming packets.
pub struct Limiter {
    pub limits: Limits,
    packets: Buckets<Source>,
    handshakes: Buckets<Source>,
    handshakes_total: Bucket,
    /// Counters, for diagnostics and tests.
    pub dropped: u64,
    pub oversized: u64,
}

impl Limiter {
    pub fn new(limits: Limits, now: Instant) -> Limiter {
        Limiter {
            packets: Buckets::new(limits.packets, limits.packet_burst, now),
            handshakes: Buckets::new(limits.handshakes, limits.handshake_burst, now),
            handshakes_total: Bucket::new(limits.handshakes_total, limits.handshake_total_burst, now),
            limits,
            dropped: 0,
            oversized: 0,
        }
    }

    /// Any packet from `src`.
    pub fn packet(&mut self, src: Source, now: Instant) -> Verdict {
        let v = self.packets.check(src, now);
        if v != Verdict::Pass {
            self.dropped += 1;
        }
        v
    }

    /// A handshake message from `src` (on top of [`Limiter::packet`]).
    pub fn handshake(&mut self, src: Source, now: Instant) -> bool {
        let ok = self.handshakes.check(src, now) == Verdict::Pass && self.handshakes_total.take(1.0, now);
        if !ok {
            self.dropped += 1;
        }
        ok
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bucket_refills_at_its_rate() {
        let t = Instant::now();
        let mut b = Bucket::new(10.0, 5.0, t);
        for _ in 0..5 {
            assert!(b.take(1.0, t));
        }
        assert!(!b.take(1.0, t));
        assert!(b.take(1.0, t + Duration::from_millis(100)));
        assert!(!b.take(1.0, t + Duration::from_millis(100)));
        // Never more than the burst.
        let later = t + Duration::from_secs(60);
        for _ in 0..5 {
            assert!(b.take(1.0, later));
        }
        assert!(!b.take(1.0, later));
    }

    #[test]
    fn sources_are_limited_apart_and_floods_are_seen() {
        let t = Instant::now();
        let limits = Limits { packets: 100.0, packet_burst: 100.0, ..Limits::default() };
        let mut l = Limiter::new(limits, t);
        let a = Source::Direct("10.0.0.1:5".parse().unwrap());
        let b = Source::Relayed(3);
        for _ in 0..100 {
            assert_eq!(l.packet(a, t), Verdict::Pass);
        }
        assert_eq!(l.packet(a, t), Verdict::Drop);
        // Another source has its own budget.
        assert_eq!(l.packet(b, t), Verdict::Pass);
        // Over twice the budget within a second: flooding.
        let mut last = Verdict::Pass;
        for _ in 0..150 {
            last = l.packet(a, t);
        }
        assert_eq!(last, Verdict::Flood);
        assert!(l.dropped >= 150);
    }

    #[test]
    fn handshakes_have_a_small_budget() {
        let t = Instant::now();
        let mut l = Limiter::new(Limits::default(), t);
        let a = Source::Direct("10.0.0.1:5".parse().unwrap());
        let n = (0..1000).filter(|_| l.handshake(a, t)).count();
        assert_eq!(n, 40);
        // The global budget caps many sources together.
        let total = (0..1000u32).filter(|i| l.handshake(Source::Direct(SocketAddrV4::new((*i).into(), 1)), t)).count();
        assert_eq!(total, 400 - 40);
    }

    #[test]
    fn quiet_sources_are_forgotten() {
        let t = Instant::now();
        let mut b: Buckets<u32> = Buckets::new(10.0, 10.0, t);
        for i in 0..100 {
            b.check(i, t);
        }
        assert_eq!(b.len(), 100);
        b.check(0, t + Duration::from_secs(20));
        assert_eq!(b.len(), 1);
    }
}
