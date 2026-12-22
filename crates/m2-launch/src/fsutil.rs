//! Small file system helpers shared by the modules.

use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Most entries looked at in one directory listing.
pub(crate) const MAX_LIST: usize = 4096;

/// `base/rel` where `rel` is a relative path with `/` (or `\`) separators. Each part is
/// pushed on its own, which keeps a verbatim (`\\?\`) base valid on Windows. `rel` must
/// already be checked: no `..`, no drive or root.
pub(crate) fn join_rel(base: &Path, rel: &str) -> PathBuf {
    let mut p = base.to_path_buf();
    for part in rel.split(['/', '\\']).filter(|s| !s.is_empty() && *s != ".") {
        p.push(part);
    }
    p
}

/// Drop the `\\?\` prefix of a canonical Windows path when the rest is an ordinary path
/// (`\\?\C:\x` -> `C:\x`, `\\?\UNC\server\x` -> `\\server\x`). Other paths are returned
/// as they are.
pub(crate) fn simplify(p: PathBuf) -> PathBuf {
    #[cfg(windows)]
    {
        let Some(s) = p.to_str() else { return p };
        // A part ending in a dot or space only works in verbatim form.
        let plain_parts = |r: &str| r.split('\\').skip(1).all(|c| !c.ends_with('.') && !c.ends_with(' '));
        if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
            if plain_parts(rest) {
                return PathBuf::from(format!(r"\\{rest}"));
            }
        } else if let Some(rest) = s.strip_prefix(r"\\?\") {
            let b = rest.as_bytes();
            if b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'\\' && plain_parts(rest) {
                return PathBuf::from(rest);
            }
        }
        p
    }
    #[cfg(not(windows))]
    p
}

/// The canonical form of a path (symlinks resolved), or the path itself if that fails.
pub(crate) fn canonical(p: &Path) -> PathBuf {
    fs::canonicalize(p).map(simplify).unwrap_or_else(|_| p.to_path_buf())
}

pub(crate) fn is_file(p: &Path) -> bool {
    fs::metadata(p).map(|m| m.is_file()).unwrap_or(false)
}

pub(crate) fn is_dir(p: &Path) -> bool {
    fs::metadata(p).map(|m| m.is_dir()).unwrap_or(false)
}

/// The entries of a directory (at most [`MAX_LIST`]), sorted by name.
pub(crate) fn list_dir(dir: &Path) -> Vec<PathBuf> {
    let Ok(rd) = fs::read_dir(dir) else { return Vec::new() };
    let mut v: Vec<PathBuf> = rd.take(MAX_LIST).filter_map(|e| e.ok()).map(|e| e.path()).collect();
    v.sort();
    v
}

/// The subdirectories of a directory (following symlinks), sorted by name.
pub(crate) fn list_subdirs(dir: &Path) -> Vec<PathBuf> {
    list_dir(dir).into_iter().filter(|p| is_dir(p)).collect()
}

/// The entry `name` of `dir`: the exact name if it exists, else the first entry whose
/// name matches ignoring ASCII case (Linux file systems are case-sensitive, and a
/// Windows game copied over may be spelled `steamapps` or `SteamApps`).
pub(crate) fn child_ci(dir: &Path, name: &str) -> Option<PathBuf> {
    let exact = dir.join(name);
    if exact.exists() {
        return Some(exact);
    }
    let rd = fs::read_dir(dir).ok()?;
    rd.take(MAX_LIST)
        .filter_map(|e| e.ok())
        .find(|e| e.file_name().as_encoded_bytes().eq_ignore_ascii_case(name.as_bytes()))
        .map(|e| e.path())
}

/// `base/rel`, resolving each part of `rel` with [`child_ci`] so that a differently
/// cased folder on a case-sensitive file system is still found. Parts that don't exist
/// are joined as written.
pub(crate) fn join_ci(base: &Path, rel: &str) -> PathBuf {
    let mut p = base.to_path_buf();
    for part in rel.split(['/', '\\']).filter(|s| !s.is_empty() && *s != ".") {
        p = child_ci(&p, part).unwrap_or_else(|| p.join(part));
    }
    p
}

/// The file `name` in `dir` as it is spelled on disk: an entry with exactly that name,
/// else one that matches ignoring ASCII case. On a case-insensitive file system the
/// listing still reports the stored spelling, which is how a differing case is noticed.
pub(crate) fn file_ci(dir: &Path, name: &str) -> Option<PathBuf> {
    let mut other = None;
    if let Ok(rd) = fs::read_dir(dir) {
        for e in rd.take(MAX_LIST).flatten() {
            let n = e.file_name();
            let b = n.as_encoded_bytes();
            if b == name.as_bytes() {
                let p = e.path();
                if is_file(&p) {
                    return Some(p);
                }
            } else if other.is_none() && b.eq_ignore_ascii_case(name.as_bytes()) {
                let p = e.path();
                if is_file(&p) {
                    other = Some(p);
                }
            }
        }
    }
    other.or_else(|| {
        let p = dir.join(name);
        is_file(&p).then_some(p)
    })
}

/// A file's bytes if it exists and is at most `max` bytes long.
pub(crate) fn read_capped(p: &Path, max: u64) -> Option<Vec<u8>> {
    let f = fs::File::open(p).ok()?;
    let mut buf = Vec::new();
    f.take(max + 1).read_to_end(&mut buf).ok()?;
    (buf.len() as u64 <= max).then_some(buf)
}

/// [`read_capped`] as text (invalid UTF-8 replaced).
pub(crate) fn read_text_capped(p: &Path, max: u64) -> Option<String> {
    read_capped(p, max).map(|b| String::from_utf8_lossy(&b).into_owned())
}

/// Write a file through a temporary file in the same folder and a rename, so readers
/// never see half a file.
pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    // Write through symbolic links, so that a linked settings file stays a link.
    let path = &resolve_links(path);
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let tmp = path.with_file_name(format!(".{name}.tmp-{}", std::process::id()));
    let res = (|| {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        // Keep the permissions of the file being replaced (say 0600 for settings).
        #[cfg(unix)]
        if let Ok(m) = fs::metadata(path) {
            fs::set_permissions(&tmp, m.permissions())?;
        }
        fs::rename(&tmp, path)
    })();
    if res.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    res
}

/// The file a chain of symbolic links at `path` ends at (`path` itself if it is not a
/// link). The last component of a dangling link is returned, so writing creates it.
pub(crate) fn resolve_links(path: &Path) -> PathBuf {
    let mut p = path.to_path_buf();
    for _ in 0..40 {
        let is_link = fs::symlink_metadata(&p).is_ok_and(|m| m.file_type().is_symlink());
        let Some(t) = is_link.then(|| fs::read_link(&p).ok()).flatten() else { break };
        p = match p.parent() {
            Some(d) if t.is_relative() => d.join(t),
            _ => t,
        };
    }
    p
}

/// The folder of the running executable (symlinks resolved on Unix).
pub(crate) fn exe_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let exe = if cfg!(windows) { exe } else { fs::canonicalize(&exe).unwrap_or(exe) };
    exe.parent().map(Path::to_path_buf)
}

/// A program on `PATH`.
#[cfg_attr(not(all(unix, not(target_os = "macos"))), allow(dead_code))]
pub(crate) fn find_program(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        if dir.as_os_str().is_empty() {
            continue;
        }
        let p = dir.join(name);
        if is_file(&p) {
            return Some(p);
        }
        if cfg!(windows) {
            let p = dir.join(format!("{name}.exe"));
            if is_file(&p) {
                return Some(p);
            }
        }
    }
    None
}

/// The current time as `YYYY-MM-DD HH:MM:SS UTC`.
pub(crate) fn utc_now() -> String {
    format_utc(SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0))
}

/// Seconds since 1970 as `YYYY-MM-DD HH:MM:SS UTC`.
pub(crate) fn format_utc(secs: u64) -> String {
    let (y, m, d) = civil_from_days((secs / 86_400) as i64);
    let s = secs % 86_400;
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02} UTC", s / 3600, s % 3600 / 60, s % 60)
}

/// Days since 1970-01-01 to (year, month, day), proleptic Gregorian.
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe as i64 + era * 400;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utc_formatting() {
        assert_eq!(format_utc(0), "1970-01-01 00:00:00 UTC");
        assert_eq!(format_utc(951_782_400), "2000-02-29 00:00:00 UTC");
        assert_eq!(format_utc(1_798_000_000), "2026-12-23 04:26:40 UTC");
        assert_eq!(format_utc(4_102_444_799), "2099-12-31 23:59:59 UTC");
    }

    #[test]
    fn join_rel_pushes_parts() {
        let p = join_rel(Path::new("base"), "a/b\\c/./d");
        assert_eq!(p, Path::new("base").join("a").join("b").join("c").join("d"));
    }

    #[cfg(windows)]
    #[test]
    fn simplify_verbatim() {
        assert_eq!(simplify(PathBuf::from(r"\\?\C:\Games\M2")), PathBuf::from(r"C:\Games\M2"));
        assert_eq!(simplify(PathBuf::from(r"\\?\UNC\srv\share\x")), PathBuf::from(r"\\srv\share\x"));
        assert_eq!(simplify(PathBuf::from(r"\\?\C:\odd.\x")), PathBuf::from(r"\\?\C:\odd.\x"));
        assert_eq!(simplify(PathBuf::from(r"C:\plain")), PathBuf::from(r"C:\plain"));
    }
}
