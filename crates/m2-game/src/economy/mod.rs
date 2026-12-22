//! Majesty 2 economy: gold, treasury, income, taxes, prices and trading.
//! Traced from Majesty2.exe; see docs.md (economy section of docs/gameplay.md).
//!
//! * [`treasure`]: `Game::TreasureKeeper`, the f32 purse behind every amount.
//! * [`cards`], [`machine`], [`duty`]: unit cash cards, building cash machines,
//!   pay/collect duty (taxes) and the kingdom duty limits.
//! * [`trading`]: shops.set (shops, price lists, commodities).
//! * [`prices`]: price formulas (building count scaling, upgrade, lord,
//!   resurrection, party gathering) and the purchase transaction.
//! * [`consts`]: the m2* console settings this module reads.

pub(crate) use crate::sdl;
pub mod treasure;
pub mod cards;
pub mod machine;
pub mod duty;
pub mod trading;
pub mod prices;
pub mod consts;
pub mod kingdom;
pub mod income;
pub mod rewards;
pub mod wiring;
