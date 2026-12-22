//! The AI task system of Majesty 2 (`Game::AI::Task`, `TaskManager`,
//! `Success`, `StaticParams`, the task catalogue and the task-related
//! `.def` data), traced from Majesty2.exe. See `docs.md` next to this crate.
//!
//! Layout:
//! - [`framework`]: status, task kinds, which tasks each behaviour class owns,
//!   task lifecycle (start / stop / sub-task switch) and candidate selection
//!   (`Evaluate`, `ChooseBest`) with the exact sort order.
//! - [`sort`]: port of the MSVC `std::sort` used to rank candidates.
//! - [`geom`]: the shared random-point and distance formulas.
//! - [`consts`]: the `m2*` console settings the tasks read.
//! - [`movement`], [`wander`], [`sleep`], [`building`], [`quests`], [`misc`]:
//!   the task state machines.
//! - [`data`]: task-related `.def` fields for every entity.
//!
//! Inside this crate only relative paths are used, so the folder can become
//! the module `m2_game::tasks`. See docs/gameplay.md, "Tasks".

pub mod building;
pub mod consts;
pub mod data;
pub mod framework;
pub mod geom;
pub mod misc;
pub mod movement;
pub mod quests;
pub(crate) use crate::sdl;
pub mod sleep;
pub mod sort;
pub mod wander;
