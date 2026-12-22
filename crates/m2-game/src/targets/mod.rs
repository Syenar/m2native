//! What units want to go after, traced from Majesty2.exe:
//!
//! - [`allure`]: the target managers that score a task candidate
//!   (`HeroTargetManager`, `HeroMonsterTargetManager`, `PeasantTargetManager`,
//!   `TaxerTargetManager`) with the engine's exact f32 rounding;
//! - [`flags`]: bounty flags (attack, protect, explore, fear): costs,
//!   rewards, day ticks, payouts and how a hero values them;
//! - [`purchase`]: the purchase manager's needs (what a hero wants to buy
//!   and in what order);
//! - [`sensor`]: the vision sensor's four entity lists;
//! - [`safety`]: the per-kingdom safety field and its emitters;
//! - [`sort`]: MSVC 8 `std::sort` / insertion sort, for engine-exact tie order;
//! - [`data`]: loaders for every def, inc and set that configures the above;
//! - [`consts`]: the console settings these use, with exe defaults and the
//!   shipped `m2gameconst.con` values.
//!
//! Nothing here draws from the synced RNG except the safety field's periodic
//! timer (its first poll draws one value, see [`safety::SafetyField::update`]).

pub mod allure;
pub mod consts;
pub mod data;
pub mod flags;
pub mod purchase;
pub mod safety;
pub(crate) use crate::sdl;
pub mod sensor;
pub(crate) use crate::sort;
