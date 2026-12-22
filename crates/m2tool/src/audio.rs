//! m2tool subcommands for m2-audio.

use anyhow::{bail, Result};
use m2_vfs::Vfs;

/// `m2tool audio ...`: not implemented yet.
pub fn run(_vfs: &Vfs, _game: &std::path::Path, args: &[String]) -> Result<()> {
    bail!("m2tool audio: not implemented yet ({args:?})")
}
