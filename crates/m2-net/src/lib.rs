//! Majesty 2 multiplayer transport for m2native, without servers of our own.
//!
//! A native port of m2online's design (github.com/Syenar/m2online): players find each
//! other through a room's encrypted notes on public MQTT brokers, learn their public
//! addresses from public STUN servers, punch holes through their routers, and talk
//! directly. A small UDP relay (`m2relay`) is the fallback for routers that cannot be
//! punched, and lobby notes feed the server browser. On top of the paths sit reliable
//! ordered links and a lockstep session for the deterministic simulation.
//!
//! * [`room`], [`announce`], [`mqtt`], [`board`]: rooms and their notes (signalling).
//! * [`stun`], [`relay`]: public addresses, hole punching, the relay and its protocol.
//! * [`lobby`]: the server browser (lobby notes, rooms, hosted games).
//! * [`reliable`], [`frame`], [`endpoint`]: links between players.
//! * [`secure`], [`limit`]: encrypted, authenticated links (Noise + Ed25519 ids), and
//!   rate and abuse limits on what arrives.
//! * [`lockstep`], [`hash`], [`mem`]: lockstep sessions, state hashes, and an
//!   in-memory network for tests.
//!
//! See `docs/net.md` for the wire formats and what is compatible with m2online.

pub mod announce;
pub mod board;
pub mod endpoint;
pub mod frame;
pub mod hash;
pub mod limit;
pub mod lobby;
pub mod lockstep;
pub mod mem;
pub mod mqtt;
pub mod relay;
pub mod reliable;
pub mod room;
pub mod secure;
pub mod stun;
pub mod util;

pub use endpoint::{Config, Endpoint, Event, PeerId, Timing};
pub use hash::StateHasher;
pub use lobby::{GameInfo, ServerBrowser};
pub use lockstep::{Session, SessionConfig, SessionEvent, Simulation};
pub use room::{Namespace, Room};
