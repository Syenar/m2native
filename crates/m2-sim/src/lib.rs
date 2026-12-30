//! The Majesty 2 simulation, reimplemented from the original's code (see
//! docs/simulation.md). Each part is checked against values recorded from
//! the running game (tests/oracle_*.json).

pub mod anim;
pub mod avoid;
pub mod clock;
pub mod cost;
pub mod curve;
pub mod combat;
pub mod loco;
pub mod num;
pub mod fsm;
pub mod pather;
pub mod pnet;
pub mod pquery;
pub mod contact;
pub mod rigid;
pub mod solid;
pub mod storage;
pub mod terrain;
pub mod timers;
