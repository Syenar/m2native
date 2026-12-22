//! m2tool subcommands for m2-ui.

use anyhow::{bail, Result};
use m2_vfs::Vfs;

/// `m2tool ui ...`: not implemented yet.
pub fn run(_vfs: &Vfs, _game: &std::path::Path, args: &[String]) -> Result<()> {
    bail!("m2tool ui: not implemented yet ({args:?})")
}
