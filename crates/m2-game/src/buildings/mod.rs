//! Majesty 2 buildings (module `m2_game::buildings` once merged): construction,
//! repair, state and SOS (`building`), upgrades (`upgrades`), def loaders (`defs`),
//! console settings (`consts`), guard points, jailer, sewers, graves, parts builder and
//! KingdomAI (`guards`), spawn programs and spawners (`spawn`), and production, hiring,
//! residents, population, unit upgrades and research (`hire`).
//!
//! Inside this crate only relative paths (`super::`, `self::`) are used, so the
//! `src/` folder can move to `crates/m2-game/src/buildings/` with this file as `mod.rs`.

pub(crate) use crate::sdl;
pub mod consts;
pub mod building;
pub mod upgrades;
pub mod defs;
pub mod guards;
pub mod spawn;
pub mod hire;
pub mod pieces;
