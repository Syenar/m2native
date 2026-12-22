//! Majesty 2 gameplay rules (milestone M4): what heroes, monsters and
//! citizens decide, how buildings are built, upgraded and hire, and how gold
//! moves. Traced from Majesty2.exe; see docs/gameplay.md.
//!
//! * [`buildings`]: construction, repair, upgrades, guards, spawn programs,
//!   hiring and production, residents and research.
//! * [`consts`]: the console settings (`m2*`) with their defaults and the
//!   shipped start-up scripts.
//! * [`defs`], [`passage`]: entity data shared with the pather (zones,
//!   obstacle classes) and the cost of crossing other entities' areas.
//! * [`tasks`]: the AI task system (selection, lifecycle, the tasks).
//! * [`targets`]: target allure, bounty flags, purchases, sensors and the
//!   safety field.
//! * [`economy`]: treasuries, cash cards and machines, taxes, income,
//!   rewards, shops and prices.

pub mod buildings;
pub mod consts;
pub mod defs;
pub mod economy;
pub mod install;
pub mod passage;
pub mod sdl;
pub mod sort;
pub mod targets;
pub mod tasks;
