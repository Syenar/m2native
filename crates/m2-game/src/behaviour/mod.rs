//! Majesty 2 AI behaviours and motivation, traced from Majesty2.exe:
//! `Game::AI::Behaviour` and its eight subclasses, the `Motivator`, the
//! `MotivationModifierExtender` reflexes, and the behaviour properties
//! (`.sleep_in_guild`, `.emotiocons`, `.citizen_options`).
//!
//! - [`data`]: typed `.def` components and the install loader.
//! - [`behaviour`]: the base extender's quant, cadence, strategies,
//!   reactions, elixirs and safety mode, with every synced RNG draw.
//! - [`classes`]: each subclass's task choices and reactions.
//! - [`motivator`], [`modifiers`]: motive counting and the safety reflexes.
//! - [`ports`]: the traits through which this code calls the task
//!   framework, the engine, the party code and the targets queries.
//! - [`num`]: the exact float formulas; [`settings`]: console settings.
//!
//! Paths inside the crate are relative (`super::`), so the folder can
//! become `m2_game::behaviour` with this file as `mod.rs`.

pub mod behaviour;
pub mod classes;
pub mod data;
pub mod ids;
pub mod modifiers;
pub mod motivator;
pub mod num;
pub mod ports;
pub(crate) use crate::sdl;
pub mod settings;
