//! m2native launcher library.
//!
//! * [`locate`] finds Majesty 2 installs (Steam libraries, GOG, Heroic, registry
//!   uninstall entries, wine/CrossOver/Whisky bottles, the usual folders) on Windows,
//!   macOS and Linux, and [`locate::validate`] checks one.
//! * [`config`] reads and writes the settings file `m2native.ini`, shared by every
//!   m2native program. [`default_install`] is how the other programs find the game.
//! * [`update`] updates an m2native release install from GitHub releases, over
//!   [`http`] (WinHTTP on Windows, `curl` elsewhere).
//! * [`links`] handles `m2native://join/ROOM` links from the server browser.
//! * [`panel`] is the graphical launcher's state; [`gui`] (feature `gui`) its
//!   window.
//!
//! Nothing here reads, copies or ships game data beyond looking at the player's own
//! install to recognise it. See `docs/distribution.md`.

pub mod archive;
pub mod config;
mod fsutil;
pub mod http;
pub mod links;
pub mod locate;
pub mod panel;
#[cfg(feature = "gui")]
pub mod gui;
#[cfg(all(feature = "gui", target_os = "macos"))]
pub mod macurl;
#[cfg(feature = "gui")]
pub mod raster;
pub mod registry;
pub mod update;
pub mod vdf;

/// Version of this build (`CARGO_PKG_VERSION`); release tags are `v<VERSION>`.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Rust target triple of this build, e.g. `x86_64-pc-windows-msvc`.
pub const TARGET: &str = env!("M2_TARGET");

/// GitHub repository releases come from.
pub const REPO: &str = "Syenar/m2native";

/// `m2native/<version>`: the HTTP User-Agent, and the marker the updater looks for in
/// a downloaded `m2launch` to make sure it is the version the release claims to be.
pub static VERSION_TAG: &str = concat!("m2native/", env!("CARGO_PKG_VERSION"));

/// [`VERSION_TAG`] followed by a NUL. `m2launch` keeps a reference to it so that every
/// build carries the marker with a terminator, which tells `m2native/0.1.1` apart from
/// `m2native/0.1.10`.
pub static VERSION_MARK: &[u8] = concat!("m2native/", env!("CARGO_PKG_VERSION"), "\0").as_bytes();

pub use config::{default_install, Config};
pub use locate::{find_installs, validate, Install, InstallReport, Os, SearchEnv, Source};
