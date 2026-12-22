//! m2tool subcommands for m2-video.

use anyhow::{bail, Result};
use m2_vfs::Vfs;

/// `m2tool video ...`: not implemented yet.
pub fn run(_vfs: &Vfs, _game: &std::path::Path, args: &[String]) -> Result<()> {
    bail!("m2tool video: not implemented yet ({args:?})")
}
