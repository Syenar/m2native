//! The player's install for tests: `M2_GAME`, else the usual Steam path.
//! Install tests skip (return early) when neither exists.

/// Mount the install (all expansions) if it can be found.
pub fn vfs() -> Option<m2_vfs::Vfs> {
    let path = std::env::var("M2_GAME").unwrap_or_else(|_| r"D:\SteamLibrary\steamapps\common\Majesty 2 Collection".into());
    let path = std::path::Path::new(&path);
    if !path.join("Majesty2.exe").exists() {
        eprintln!("install not found at {}: skipping", path.display());
        return None;
    }
    m2_vfs::Vfs::mount_install(path, m2_vfs::Edition::Expansion(3)).ok()
}
