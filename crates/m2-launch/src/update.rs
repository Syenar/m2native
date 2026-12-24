//! Updating an m2native release install from GitHub releases.
//!
//! Ported from m2online's in-game updater (`hook/src/update.rs`) and adapted from one
//! DLL to a folder of programs:
//!
//! * [`check`] asks GitHub for the newest releases (pre-releases too, unless
//!   `prerelease=0`) and picks the highest version newer than this one that has the
//!   archive for this build's target, `m2native-<target>.zip` (Windows) or
//!   `m2native-<target>.tar.gz`.
//! * [`apply`] downloads it, checks its SHA-256 against the asset's `digest` (or the
//!   release's `SHA256SUMS`; with neither it refuses), unpacks it in memory, checks
//!   the release manifest `m2native-release.txt` and the new `m2launch`, stages the
//!   files in `.m2native-update/`, and swaps them in: each current file is renamed to
//!   `<name>.old` (which works for a running program on Windows too) and the new one
//!   moved in. Any failure rolls back what was done; a journal lets [`cleanup`] roll
//!   back a swap that was cut off by a crash.
//! * Only an install folder with a manifest for this build's target is touched;
//!   anything else is "not a release install" and left alone.
//! * [`start_background`] does all of it on a thread, 3 seconds after start, unless
//!   `update=0`; `m2native-update.txt` in the install folder says what happened.

use std::cmp::Ordering;
use std::collections::HashSet;
use std::fmt;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering as AtomicOrdering};
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use sha2::{Digest, Sha256};

use crate::archive::{self, ArchiveFile};
use crate::config::Config;
use crate::fsutil::{self, join_rel};
use crate::http::{Fetch, HttpFetch};
use crate::{REPO, TARGET, VERSION};

/// The release list (newest first; drafts are only visible with a token).
pub const RELEASES_URL: &str = "https://api.github.com/repos/Syenar/m2native/releases?per_page=10";
/// The release manifest in every archive and release install.
pub const MANIFEST: &str = "m2native-release.txt";
/// What the last update did, in the install folder.
pub const STATUS_FILE: &str = "m2native-update.txt";
/// Optional checksum list in a release (`sha256sum` format).
pub const SUMS_ASSET: &str = "SHA256SUMS";
/// Where new files are staged, inside the install folder.
pub const STAGING_DIR: &str = ".m2native-update";
/// Swap journal, for rolling back after a crash.
const JOURNAL: &str = ".m2native-update.journal";
/// Held (OS file lock) while an update runs.
const LOCK: &str = ".m2native-update.lock";
/// Largest release archive downloaded.
pub const MAX_ARCHIVE: usize = 256 << 20;
const MAX_JSON: usize = 8 << 20;
const MAX_SUMS: usize = 1 << 20;
/// The programs a release ships (plus `.exe` on Windows).
pub const RELEASE_PROGRAMS: [&str; 6] = ["m2launch", "m2", "m2tool", "m2view", "m2net", "m2relay"];

static BUSY: AtomicUsize = AtomicUsize::new(0);

/// True while files are being staged or swapped; a program should not exit then.
pub fn busy() -> bool {
    BUSY.load(AtomicOrdering::SeqCst) > 0
}

struct BusyGuard;

impl BusyGuard {
    fn new() -> Self {
        BUSY.fetch_add(1, AtomicOrdering::SeqCst);
        BusyGuard
    }
}

impl Drop for BusyGuard {
    fn drop(&mut self) {
        BUSY.fetch_sub(1, AtomicOrdering::SeqCst);
    }
}

// ------------------------------------------------------------------ versions

/// A semantic version: `1.2.3`, `v1.2.3`, `1.2.3-rc.1` (build metadata ignored).
/// Ordering follows semver: a pre-release sorts before its release.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Version {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    /// Pre-release identifiers (`rc`, `1` for `-rc.1`); empty for a release.
    pub pre: Vec<String>,
}

fn is_num(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

impl Version {
    /// Parse `[v]MAJOR.MINOR.PATCH[-PRE][+BUILD]`; None for anything else.
    pub fn parse(s: &str) -> Option<Version> {
        let s = s.trim();
        let s = s.strip_prefix(['v', 'V']).unwrap_or(s);
        let s = s.split_once('+').map_or(s, |(a, _)| a);
        let (core, pre) = match s.split_once('-') {
            Some((c, p)) => (c, Some(p)),
            None => (s, None),
        };
        let nums: Vec<&str> = core.split('.').collect();
        if nums.len() != 3 {
            return None;
        }
        let n = |x: &str| if is_num(x) && x.len() <= 18 { x.parse::<u64>().ok() } else { None };
        let pre = match pre {
            None => Vec::new(),
            Some(p) => {
                let ids: Vec<String> = p.split('.').map(str::to_string).collect();
                let ok = ids.iter().all(|i| {
                    !i.is_empty()
                        && i.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                        && !(is_num(i) && (i.len() > 18 || (i.len() > 1 && i.starts_with('0'))))
                });
                if !ok {
                    return None;
                }
                ids
            }
        };
        Some(Version { major: n(nums[0])?, minor: n(nums[1])?, patch: n(nums[2])?, pre })
    }

    /// The version of this build.
    pub fn current() -> Version {
        Version::parse(VERSION).unwrap_or(Version { major: 0, minor: 0, patch: 0, pre: Vec::new() })
    }

    pub fn is_prerelease(&self) -> bool {
        !self.pre.is_empty()
    }
}

impl Ord for Version {
    fn cmp(&self, o: &Self) -> Ordering {
        (self.major, self.minor, self.patch).cmp(&(o.major, o.minor, o.patch)).then_with(|| match (self.pre.is_empty(), o.pre.is_empty()) {
            (true, true) => Ordering::Equal,
            (true, false) => Ordering::Greater,
            (false, true) => Ordering::Less,
            (false, false) => {
                for (a, b) in self.pre.iter().zip(&o.pre) {
                    let c = match (is_num(a), is_num(b)) {
                        (true, true) => a.parse::<u64>().unwrap_or(0).cmp(&b.parse::<u64>().unwrap_or(0)),
                        (true, false) => Ordering::Less,
                        (false, true) => Ordering::Greater,
                        (false, false) => a.cmp(b),
                    };
                    if c != Ordering::Equal {
                        return c;
                    }
                }
                self.pre.len().cmp(&o.pre.len())
            }
        })
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)?;
        if !self.pre.is_empty() {
            write!(f, "-{}", self.pre.join("."))?;
        }
        Ok(())
    }
}

// ------------------------------------------------------------------ targets and names

pub fn is_windows_target(target: &str) -> bool {
    target.contains("-windows")
}

/// A program's file name for a target: `m2launch.exe` or `m2launch`.
pub fn exe_name(base: &str, target: &str) -> String {
    if is_windows_target(target) {
        format!("{base}.exe")
    } else {
        base.to_string()
    }
}

/// The release asset for a target: `m2native-<target>.zip` on Windows, else `.tar.gz`.
pub fn asset_name(target: &str) -> String {
    if is_windows_target(target) {
        format!("m2native-{target}.zip")
    } else {
        format!("m2native-{target}.tar.gz")
    }
}

/// The folder of the running program: the install an update applies to.
pub fn install_dir() -> Option<PathBuf> {
    fsutil::exe_dir()
}

// ------------------------------------------------------------------ manifest

/// `m2native-release.txt`: `m2native <version> <target>`, then one file per line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifest {
    pub version: Version,
    pub target: String,
    /// The release's files, relative paths with `/`.
    pub files: Vec<String>,
}

impl Manifest {
    pub fn parse(text: &str) -> Result<Manifest, String> {
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#'));
        let first = lines.next().ok_or("the release manifest is empty")?;
        let parts: Vec<&str> = first.split_whitespace().collect();
        if parts.len() != 3 || parts[0] != "m2native" {
            return Err(format!("the release manifest starts with {first:?}, not \"m2native <version> <target>\""));
        }
        let version = Version::parse(parts[1]).ok_or_else(|| format!("bad version {:?} in the release manifest", parts[1]))?;
        let target = parts[2];
        if !target.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-' || b == b'.') {
            return Err(format!("bad target {target:?} in the release manifest"));
        }
        let mut files = Vec::new();
        let mut seen = HashSet::new();
        for l in lines {
            let p = archive::safe_path(l).map_err(|e| format!("release manifest: {e}"))?;
            if !seen.insert(p.to_lowercase()) {
                return Err(format!("the release manifest lists {p} twice"));
            }
            files.push(p);
        }
        Ok(Manifest { version, target: target.to_string(), files })
    }

    /// The manifest of an install folder; Ok(None) if it has none.
    pub fn read(dir: &Path) -> Result<Option<Manifest>, String> {
        let p = dir.join(MANIFEST);
        match fs::metadata(&p) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(format!("{}: {e}", p.display())),
            Ok(_) => {}
        }
        let bytes = fsutil::read_capped(&p, 1 << 20).ok_or_else(|| format!("{}: unreadable or too large", p.display()))?;
        let text = String::from_utf8(bytes).map_err(|_| format!("{}: not UTF-8", p.display()))?;
        Manifest::parse(&text).map(Some)
    }

    pub fn to_text(&self) -> String {
        let mut s = format!("m2native {} {}\n", self.version, self.target);
        for f in &self.files {
            s.push_str(f);
            s.push('\n');
        }
        s
    }
}

/// The installed version of a release install for `target`, if it is one.
pub fn installed_version(dir: &Path, target: &str) -> Option<Version> {
    Manifest::read(dir).ok().flatten().filter(|m| m.target == target).map(|m| m.version)
}

/// The version updates are compared with: this build's, or the install's manifest if
/// that is newer (an update installed while this program kept running).
pub fn current_version(dir: Option<&Path>, target: &str) -> Version {
    let mine = Version::current();
    match dir.and_then(|d| installed_version(d, target)) {
        Some(v) if v > mine => v,
        _ => mine,
    }
}

// ------------------------------------------------------------------ release selection

/// An update: a release and its archive for one target.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub tag: String,
    pub version: Version,
    pub prerelease: bool,
    /// The archive's asset name, `m2native-<target>.zip` / `.tar.gz`.
    pub asset: String,
    /// Its download URL.
    pub url: String,
    /// Its size, as GitHub reports it.
    pub size: Option<u64>,
    /// Its SHA-256 (lowercase hex) from GitHub's asset `digest`.
    pub sha256: Option<String>,
    /// The release's `SHA256SUMS` asset, if any.
    pub sums_url: Option<String>,
    /// The release page.
    pub page: Option<String>,
}

/// What [`select_release`] found.
#[derive(Clone, Debug, Default)]
pub struct Selection {
    /// The highest newer release that has this target's archive.
    pub release: Option<Release>,
    /// Releases that were passed over, and why.
    pub notes: Vec<String>,
}

fn is_sha256_hex(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

/// From GitHub's release list JSON, the highest release newer than `current` that has
/// the archive for `target`. Drafts are skipped, and pre-releases (marked so on
/// GitHub, or tagged `-PRE`) unless `include_pre`; tags that are not versions are
/// ignored.
pub fn select_release(json: &str, current: &Version, include_pre: bool, target: &str) -> Result<Selection, String> {
    let v: serde_json::Value = serde_json::from_str(json).map_err(|e| format!("GitHub's answer is not JSON: {e}"))?;
    let list = match v {
        serde_json::Value::Array(a) => a,
        serde_json::Value::Object(o) => {
            let msg = o.get("message").and_then(|m| m.as_str()).unwrap_or("unexpected answer");
            return Err(format!("GitHub says: {msg}"));
        }
        _ => return Err("GitHub's answer is not a release list".into()),
    };
    let want = asset_name(target);
    let mut sel = Selection::default();
    for r in &list {
        let Some(tag) = r.get("tag_name").and_then(|t| t.as_str()) else { continue };
        if r.get("draft").and_then(|d| d.as_bool()) == Some(true) {
            continue;
        }
        let marked = r.get("prerelease").and_then(|p| p.as_bool()).unwrap_or(false);
        if marked && !include_pre {
            continue;
        }
        let Some(version) = Version::parse(tag) else {
            sel.notes.push(format!("ignoring release tag {tag:?} (not a version)"));
            continue;
        };
        // A tag such as v1.0.0-rc.1 is a pre-release even if the release isn't marked so.
        let pre = marked || version.is_prerelease();
        if pre && !include_pre {
            continue;
        }
        if version <= *current {
            continue;
        }
        let assets: &[serde_json::Value] = r.get("assets").and_then(|a| a.as_array()).map_or(&[], |a| a.as_slice());
        let uploaded = |name: &str| {
            assets.iter().find(|a| {
                a.get("name").and_then(|n| n.as_str()) == Some(name)
                    && a.get("state").and_then(|s| s.as_str()).is_none_or(|s| s == "uploaded")
                    && a.get("browser_download_url").and_then(|u| u.as_str()).is_some()
            })
        };
        let Some(asset) = uploaded(&want) else {
            sel.notes.push(format!("release {tag} has no {want}"));
            continue;
        };
        if sel.release.as_ref().is_some_and(|b| b.version >= version) {
            continue;
        }
        let url_of = |a: &serde_json::Value| a.get("browser_download_url").and_then(|u| u.as_str()).map(str::to_string);
        let sha256 = asset
            .get("digest")
            .and_then(|d| d.as_str())
            .and_then(|d| d.strip_prefix("sha256:"))
            .filter(|h| is_sha256_hex(h))
            .map(|h| h.to_ascii_lowercase());
        sel.release = Some(Release {
            tag: tag.to_string(),
            version,
            prerelease: pre,
            asset: want.clone(),
            url: url_of(asset).unwrap_or_default(),
            size: asset.get("size").and_then(|s| s.as_u64()),
            sha256,
            sums_url: uploaded(SUMS_ASSET).and_then(url_of),
            page: r.get("html_url").and_then(|u| u.as_str()).map(str::to_string),
        });
    }
    Ok(sel)
}

fn github_message(body: &[u8]) -> String {
    serde_json::from_slice::<serde_json::Value>(body)
        .ok()
        .and_then(|v| v.get("message").and_then(|m| m.as_str()).map(str::to_string))
        .map(|m| format!(": {m}"))
        .unwrap_or_default()
}

/// Ask GitHub for an update newer than `current`.
pub fn check_with(fetch: &dyn Fetch, current: &Version, include_pre: bool, target: &str) -> Result<Selection> {
    let (status, body) = fetch.get(RELEASES_URL, MAX_JSON).map_err(|e| anyhow!("checking for updates: {e}"))?;
    match status {
        200 => {}
        403 | 429 => bail!(
            "GitHub refused the update check (HTTP {status}{}); it limits checks to 60 an hour per address, try again later",
            github_message(&body)
        ),
        404 => bail!("GitHub has no repository {REPO} (HTTP 404)"),
        s => bail!("GitHub answered HTTP {s} to the update check{}", github_message(&body)),
    }
    select_release(&String::from_utf8_lossy(&body), current, include_pre, target).map_err(|e| anyhow!(e))
}

/// Is there an update for this build? Pre-releases count unless `prerelease=0`.
pub fn check(fetch: &dyn Fetch, cfg: &Config) -> Result<Option<Release>> {
    let current = current_version(install_dir().as_deref(), TARGET);
    Ok(check_with(fetch, &current, cfg.prerelease(), TARGET)?.release)
}

// ------------------------------------------------------------------ checks

pub fn sha256_hex(b: &[u8]) -> String {
    Sha256::digest(b).iter().map(|x| format!("{x:02x}")).collect()
}

/// The SHA-256 of `name` in a `SHA256SUMS` file (`<hex>  <name>`, `<hex> *<name>`, or
/// BSD style `SHA256 (<name>) = <hex>`).
pub fn parse_sums(text: &str, name: &str) -> Result<String, String> {
    let mut found: Option<String> = None;
    for line in text.lines() {
        let line = line.trim();
        let (hex, file) = if let Some(rest) = line.strip_prefix("SHA256 (") {
            match rest.rsplit_once(") = ") {
                Some((f, h)) => (h.trim(), f),
                None => continue,
            }
        } else {
            match line.split_once(char::is_whitespace) {
                Some((h, f)) => (h, f.trim_start().trim_start_matches('*')),
                None => continue,
            }
        };
        let file = file.strip_prefix("./").unwrap_or(file);
        if file != name || !is_sha256_hex(hex) {
            continue;
        }
        let hex = hex.to_ascii_lowercase();
        if found.as_ref().is_some_and(|f| *f != hex) {
            return Err(format!("{SUMS_ASSET} lists {name} twice with different checksums"));
        }
        found = Some(hex);
    }
    found.ok_or_else(|| format!("{SUMS_ASSET} has no checksum for {name}"))
}

fn expected_sha256(fetch: &dyn Fetch, rel: &Release) -> Result<String> {
    if let Some(d) = &rel.sha256 {
        return Ok(d.clone());
    }
    let Some(url) = &rel.sums_url else {
        bail!(
            "release {} has no checksum for {} (no asset digest and no {SUMS_ASSET}); refusing to install it",
            rel.tag,
            rel.asset
        );
    };
    let (status, body) = fetch.get(url, MAX_SUMS).map_err(|e| anyhow!("downloading {SUMS_ASSET}: {e}"))?;
    if status != 200 {
        bail!("downloading {SUMS_ASSET} of {} answered HTTP {status}", rel.tag);
    }
    parse_sums(&String::from_utf8_lossy(&body), &rel.asset).map_err(|e| anyhow!("{e}; refusing to install {}", rel.tag))
}

fn u16_at(b: &[u8], o: usize, big: bool) -> Option<u16> {
    let x: [u8; 2] = b.get(o..o + 2)?.try_into().ok()?;
    Some(if big { u16::from_be_bytes(x) } else { u16::from_le_bytes(x) })
}

fn u32_at(b: &[u8], o: usize, big: bool) -> Option<u32> {
    let x: [u8; 4] = b.get(o..o + 4)?.try_into().ok()?;
    Some(if big { u32::from_be_bytes(x) } else { u32::from_le_bytes(x) })
}

/// Check that `b` is an executable for `target` (PE, ELF or Mach-O for its CPU) and
/// carries the marker `m2native/<version>` (not followed by more version characters,
/// so `0.1.1` doesn't match a `0.1.10` or `0.1.1-rc.1` build; build metadata after a
/// `+` is ignored, as everywhere else versions are compared).
pub fn check_binary(b: &[u8], target: &str, version: &Version) -> Result<(), String> {
    let arch = target.split('-').next().unwrap_or("");
    if is_windows_target(target) {
        if b.get(..2) != Some(&b"MZ"[..]) {
            return Err("not a Windows program (no MZ header)".into());
        }
        let pe = u32_at(b, 0x3c, false).ok_or("not a Windows program")? as usize;
        if b.get(pe..pe.saturating_add(4)) != Some(&b"PE\0\0"[..]) {
            return Err("not a Windows program (no PE header)".into());
        }
        let machine = u16_at(b, pe + 4, false).ok_or("not a Windows program")?;
        let want = match arch {
            "x86_64" => Some(0x8664),
            "aarch64" => Some(0xaa64),
            "i686" | "i586" | "i386" => Some(0x14c),
            _ => None,
        };
        if want.is_some_and(|w| w != machine) {
            return Err(format!("a Windows program for machine type {machine:#06x}, not {arch}"));
        }
    } else if target.contains("-apple-") {
        let cpu = match arch {
            "x86_64" => Some(0x0100_0007u32),
            "aarch64" => Some(0x0100_000c),
            _ => None,
        };
        let magic = b.get(..4).ok_or("not a macOS program")?;
        let cpus: Vec<u32> = match magic {
            [0xcf, 0xfa, 0xed, 0xfe] => vec![u32_at(b, 4, false).ok_or("not a macOS program")?],
            [0xca, 0xfe, 0xba, 0xbe] | [0xca, 0xfe, 0xba, 0xbf] => {
                let wide = magic[3] == 0xbf;
                let n = u32_at(b, 4, true).ok_or("not a macOS program")?.min(32) as usize;
                (0..n).filter_map(|i| u32_at(b, 8 + i * if wide { 32 } else { 20 }, true)).collect()
            }
            _ => return Err("not a 64-bit macOS program (no Mach-O header)".into()),
        };
        if let Some(c) = cpu {
            if !cpus.contains(&c) {
                return Err(format!("a macOS program for CPU types {cpus:x?}, not {arch}"));
            }
        }
    } else {
        if b.get(..4) != Some(&b"\x7fELF"[..]) {
            return Err("not a Linux program (no ELF header)".into());
        }
        let want = match arch {
            "x86_64" => Some((2u8, 62u16)),
            "aarch64" => Some((2, 183)),
            "i686" | "i586" => Some((1, 3)),
            "riscv64gc" | "riscv64" => Some((2, 243)),
            _ => None,
        };
        let class = b.get(4).copied().unwrap_or(0);
        let big = b.get(5) == Some(&2);
        let machine = u16_at(b, 18, big).ok_or("not a Linux program")?;
        if let Some((c, m)) = want {
            if c != class || m != machine {
                return Err(format!("a Linux program for ELF class {class} machine {machine}, not {arch}"));
            }
        }
    }
    let marker = format!("m2native/{version}");
    let m = marker.as_bytes();
    let continues = |c: u8| c.is_ascii_alphanumeric() || c == b'.' || c == b'-';
    let found = b.windows(m.len()).enumerate().any(|(i, w)| w == m && b.get(i + m.len()).is_none_or(|&c| !continues(c)));
    if !found {
        return Err(format!("does not contain the version marker {marker}"));
    }
    Ok(())
}

// ------------------------------------------------------------------ locking

/// An OS lock on `.m2native-update.lock` while an update runs. The OS drops it if the
/// process dies, so a crash never leaves a stale lock.
struct UpdateLock {
    _file: fs::File,
}

enum Lock {
    Held(UpdateLock),
    /// Another update holds it.
    Busy,
    /// The lock file can't be created (a read-only folder).
    Unavailable(io::Error),
}

impl UpdateLock {
    fn try_acquire(dir: &Path) -> Lock {
        let f = match fs::OpenOptions::new().create(true).truncate(false).write(true).open(dir.join(LOCK)) {
            Ok(f) => f,
            Err(e) => return Lock::Unavailable(e),
        };
        match f.try_lock() {
            Ok(()) => Lock::Held(UpdateLock { _file: f }),
            Err(fs::TryLockError::WouldBlock) => Lock::Busy,
            // A file system without locks: go ahead.
            Err(fs::TryLockError::Error(_)) => Lock::Held(UpdateLock { _file: f }),
        }
    }

    fn acquire(dir: &Path) -> Result<UpdateLock> {
        match UpdateLock::try_acquire(dir) {
            Lock::Held(l) => Ok(l),
            Lock::Busy => bail!("another m2native update is running in {}", dir.display()),
            Lock::Unavailable(e) => Err(e).with_context(|| format!("cannot create {} (can this folder be written to?)", dir.join(LOCK).display())),
        }
    }
}

/// True if another process (or thread) holds the update lock of `dir`.
#[cfg(test)]
fn update_running(dir: &Path) -> bool {
    match fs::OpenOptions::new().write(true).open(dir.join(LOCK)) {
        Ok(f) => matches!(f.try_lock(), Err(fs::TryLockError::WouldBlock)),
        Err(_) => false,
    }
}

// ------------------------------------------------------------------ swap

/// Retry a file operation a few times: virus scanners and indexers briefly hold new
/// files open on Windows.
fn retry<T>(mut op: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    let mut wait = 50;
    for _ in 0..3 {
        match op() {
            Ok(v) => return Ok(v),
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Err(e),
            Err(_) => {
                std::thread::sleep(Duration::from_millis(wait));
                wait *= 3;
            }
        }
    }
    op()
}

/// A name to move `dst` aside to: `<name>.old`, or `<name>.N.old` when an older
/// `.old` file can't be removed (a program from the previous update still running).
fn free_old_name(dst: &Path) -> Result<PathBuf> {
    let name = dst.file_name().map(|n| n.to_string_lossy().into_owned()).ok_or_else(|| anyhow!("bad file name"))?;
    for n in 0..10 {
        let cand = dst.with_file_name(if n == 0 { format!("{name}.old") } else { format!("{name}.{n}.old") });
        match fs::symlink_metadata(&cand) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(cand),
            Ok(m) if !m.is_dir() && remove_file_force(&cand).is_ok() => return Ok(cand),
            _ => {}
        }
    }
    bail!("no free name to move {} aside (old copies still in use?)", dst.display())
}

/// Remove a file, clearing the read-only attribute first if that is what stops it
/// (Windows).
fn remove_file_force(p: &Path) -> io::Result<()> {
    match fs::remove_file(p) {
        Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {
            #[cfg(windows)]
            if let Ok(m) = fs::symlink_metadata(p) {
                let mut perm = m.permissions();
                if perm.readonly() {
                    // Only the read-only attribute: no Unix mode is involved here.
                    #[allow(clippy::permissions_set_readonly_false)]
                    perm.set_readonly(false);
                    if fs::set_permissions(p, perm).is_ok() {
                        return fs::remove_file(p);
                    }
                }
            }
            Err(e)
        }
        r => r,
    }
}

fn exists(p: &Path) -> bool {
    fs::symlink_metadata(p).is_ok()
}

/// One file of a swap.
#[derive(Debug)]
struct Step {
    rel: String,
    /// Where the previous file was moved to (if there was one).
    aside: Option<PathBuf>,
}

/// Append-only record of a swap, synced line by line, so that a swap cut off by a
/// crash can be rolled back by [`cleanup`].
struct Journal {
    file: fs::File,
    path: PathBuf,
}

impl Journal {
    fn create(dir: &Path) -> Result<Journal> {
        let path = dir.join(JOURNAL);
        let file = fs::File::create(&path).with_context(|| format!("cannot create {}", path.display()))?;
        Ok(Journal { file, path })
    }

    fn record(&mut self, line: &str) -> Result<()> {
        writeln!(self.file, "{line}").and_then(|_| self.file.sync_data()).with_context(|| format!("writing {}", self.path.display()))
    }

    fn finish(self) {
        drop(self.file);
        let _ = fs::remove_file(&self.path);
    }
}

/// Undo a swap's steps, last first, going by what is on disk so that it can be done
/// again after a crash or a partial failure:
/// * a file that was moved aside and is still there: whatever is at its place now is
///   the new file, which is removed, and the old file is moved back;
/// * a file that was moved aside and is gone: it was already moved back;
/// * a file that had no previous version: if it is there, it is removed.
fn rollback(dir: &Path, steps: &[Step]) -> Vec<String> {
    let mut problems = Vec::new();
    for s in steps.iter().rev() {
        let dst = join_rel(dir, &s.rel);
        if let Some(a) = &s.aside {
            if !exists(a) {
                continue;
            }
        }
        if exists(&dst) {
            if let Err(e) = retry(|| fs::remove_file(&dst)) {
                if e.kind() != io::ErrorKind::NotFound {
                    problems.push(format!("could not remove the new {}: {e}", dst.display()));
                    continue;
                }
            }
        }
        if let Some(a) = &s.aside {
            if let Err(e) = retry(|| fs::rename(a, &dst)) {
                problems.push(format!("could not move {} back to {}: {e}", a.display(), dst.display()));
            }
        }
    }
    problems
}

/// Move the staged files (`names`, relative to `staging`) into `dir`, moving the
/// current ones aside. On failure everything is rolled back. Returns where the old
/// files went.
fn swap(dir: &Path, staging: &Path, names: &[String]) -> Result<Vec<PathBuf>> {
    let mut journal = Journal::create(dir)?;
    let mut steps: Vec<Step> = Vec::new();
    let result = (|| -> Result<()> {
        for rel in names {
            let dst = join_rel(dir, rel);
            let src = join_rel(staging, rel);
            if let Some(parent) = dst.parent() {
                fs::create_dir_all(parent).with_context(|| format!("cannot create {}", parent.display()))?;
            }
            match fs::symlink_metadata(&dst) {
                Ok(m) if m.is_dir() => bail!("{} is a folder; it should be a file of the release", dst.display()),
                Ok(_) => {
                    let aside = free_old_name(&dst)?;
                    let aside_name = aside.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    journal.record(&format!("aside\t{rel}\t{aside_name}"))?;
                    retry(|| fs::rename(&dst, &aside)).with_context(|| format!("cannot move {} aside", dst.display()))?;
                    steps.push(Step { rel: rel.clone(), aside: Some(aside) });
                }
                Err(e) if e.kind() == io::ErrorKind::NotFound => {
                    journal.record(&format!("new\t{rel}"))?;
                    steps.push(Step { rel: rel.clone(), aside: None });
                }
                Err(e) => return Err(e).with_context(|| format!("cannot look at {}", dst.display())),
            }
            retry(|| fs::rename(&src, &dst)).with_context(|| format!("cannot put the new {rel} in place"))?;
        }
        journal.record("done")
    })();
    match result {
        Ok(()) => {
            journal.finish();
            Ok(steps.into_iter().filter_map(|s| s.aside).collect())
        }
        Err(e) => {
            let problems = rollback(dir, &steps);
            if problems.is_empty() {
                journal.finish();
                Err(e.context("the update was rolled back; the install is unchanged"))
            } else {
                // Keep the journal: cleanup() tries the rollback again at the next start.
                Err(e.context(format!("the update failed and could not be fully rolled back: {}", problems.join("; "))))
            }
        }
    }
}

/// Roll back a swap that a crash (or a failed rollback) left half done, from its
/// journal. Returns what happened, in words.
fn recover(dir: &Path) -> Vec<String> {
    let jpath = dir.join(JOURNAL);
    let Some(text) = fsutil::read_text_capped(&jpath, 1 << 20) else { return Vec::new() };
    let mut steps: Vec<Step> = Vec::new();
    let mut done = false;
    for line in text.lines() {
        let parts: Vec<&str> = line.trim_end_matches('\r').split('\t').collect();
        match parts.as_slice() {
            ["aside", rel, name] => {
                let (Ok(rel), Ok(name)) = (archive::safe_path(rel), archive::safe_path(name)) else { continue };
                if name.contains('/') {
                    continue;
                }
                let aside = join_rel(dir, &rel).with_file_name(name);
                steps.push(Step { rel, aside: Some(aside) });
            }
            ["new", rel] => {
                let Ok(rel) = archive::safe_path(rel) else { continue };
                steps.push(Step { rel, aside: None });
            }
            ["done"] => done = true,
            _ => {}
        }
    }
    let mut msgs = Vec::new();
    if !done {
        let problems = rollback(dir, &steps);
        if problems.is_empty() {
            msgs.push("rolled back an update that was interrupted".to_string());
        } else {
            msgs.push(format!("could not fully roll back an interrupted update: {}", problems.join("; ")));
            return msgs; // keep the journal for another try
        }
    }
    let _ = fs::remove_file(&jpath);
    msgs
}

/// Remove `<name>.old` and `<name>.N.old` next to a release file.
fn remove_old_copies(dir: &Path, rel: &str, msgs: &mut Vec<String>) {
    let dst = join_rel(dir, rel);
    let (Some(parent), Some(base)) = (dst.parent(), dst.file_name().and_then(|n| n.to_str())) else { return };
    for p in fsutil::list_dir(parent) {
        let Some(n) = p.file_name().and_then(|n| n.to_str()) else { continue };
        let Some(mid) = n.strip_prefix(base).and_then(|r| r.strip_suffix(".old")) else { continue };
        if (mid.is_empty() || (mid.starts_with('.') && is_num(&mid[1..]))) && fsutil::is_file(&p) && remove_file_force(&p).is_ok() {
            msgs.push(format!("removed {}", p.display()));
        }
    }
}

/// Tidy up the running program's install after an earlier update: roll back a swap a
/// crash cut off, remove the staging folder and the `.old` copies of release files.
/// Does nothing outside a release install or while an update runs.
pub fn cleanup() -> Vec<String> {
    match install_dir() {
        Some(d) => cleanup_dir(&d, TARGET),
        None => Vec::new(),
    }
}

/// [`cleanup`] for a given install folder and target.
pub fn cleanup_dir(dir: &Path, target: &str) -> Vec<String> {
    let journal = dir.join(JOURNAL).exists();
    let release = matches!(Manifest::read(dir), Ok(Some(ref m)) if m.target == target);
    // A journal means an update was cut off here, possibly while the manifest itself
    // was moved aside.
    if !release && !journal {
        return Vec::new();
    }
    // Hold the lock while tidying, so that no update starts meanwhile.
    let _lock = match UpdateLock::try_acquire(dir) {
        Lock::Busy => return vec!["an update is running; leaving its files alone".to_string()],
        Lock::Held(l) => Some(l),
        Lock::Unavailable(_) => None,
    };
    let mut msgs = Vec::new();
    if journal {
        msgs.extend(recover(dir));
    }
    let staging = dir.join(STAGING_DIR);
    if staging.exists() && fs::remove_dir_all(&staging).is_ok() {
        msgs.push(format!("removed {}", staging.display()));
    }
    if let Ok(Some(m)) = Manifest::read(dir) {
        if m.target == target {
            for f in m.files.iter().map(String::as_str).chain([MANIFEST]) {
                remove_old_copies(dir, f, &mut msgs);
            }
        }
    }
    msgs
}

// ------------------------------------------------------------------ apply

/// Whether a staged file should be executable: the archive says so, or it is a
/// program (ELF, Mach-O, script).
#[cfg_attr(not(unix), allow(dead_code))]
fn executable(f: &ArchiveFile) -> bool {
    let name = f.path.rsplit('/').next().unwrap_or("");
    f.mode.is_some_and(|m| m & 0o111 != 0)
        || RELEASE_PROGRAMS.contains(&name)
        || f.data.starts_with(b"\x7fELF")
        || f.data.starts_with(&[0xcf, 0xfa, 0xed, 0xfe])
        || f.data.starts_with(&[0xca, 0xfe, 0xba, 0xbe])
        || f.data.starts_with(b"#!")
}

fn write_staged(staging: &Path, f: &ArchiveFile) -> Result<()> {
    let p = join_rel(staging, &f.path);
    if let Some(parent) = p.parent() {
        fs::create_dir_all(parent).with_context(|| format!("cannot create {}", parent.display()))?;
    }
    let mut out = fs::File::create(&p).with_context(|| format!("cannot write {}", p.display()))?;
    out.write_all(&f.data).and_then(|_| out.sync_all()).with_context(|| format!("cannot write {}", p.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = if executable(f) { 0o755 } else { 0o644 };
        fs::set_permissions(&p, fs::Permissions::from_mode(mode)).with_context(|| format!("cannot set permissions of {}", p.display()))?;
    }
    Ok(())
}

/// Names an update never writes: the settings, the updater's own files, old copies.
fn reserved(name: &str) -> bool {
    let l = name.to_ascii_lowercase();
    let top = l.split('/').next().unwrap_or("");
    l == crate::config::FILE_NAME
        || l == STATUS_FILE
        || l == JOURNAL
        || l == LOCK
        || top == STAGING_DIR
        || l.ends_with(".old")
        || l.contains(".tmp-")
}

/// The checked contents of a downloaded archive: its manifest and the files to install.
fn plan<'a>(files: &'a [ArchiveFile], rel: &Release, target: &str) -> Result<(Manifest, &'a ArchiveFile, Vec<&'a ArchiveFile>)> {
    let find = |name: &str| files.iter().find(|f| f.path == name);
    let mf = find(MANIFEST).ok_or_else(|| anyhow!("{} has no {MANIFEST}", rel.asset))?;
    let text = std::str::from_utf8(&mf.data).map_err(|_| anyhow!("{MANIFEST} in {} is not UTF-8", rel.asset))?;
    let new = Manifest::parse(text).map_err(|e| anyhow!("{} in {}: {e}", MANIFEST, rel.asset))?;
    if new.version != rel.version {
        bail!("{} says it is version {}, but the release is {}", rel.asset, new.version, rel.version);
    }
    if new.target != target {
        bail!("{} is for {}, not {target}", rel.asset, new.target);
    }
    if let Some(r) = new.files.iter().find(|n| reserved(n)) {
        bail!("the release manifest of {} lists {r}, which an update must not replace", rel.asset);
    }
    let launcher = exe_name("m2launch", target);
    if !new.files.contains(&launcher) {
        bail!("the release manifest of {} does not list {launcher}", rel.asset);
    }
    let mut install = Vec::new();
    for name in new.files.iter().filter(|n| *n != MANIFEST) {
        install.push(find(name).ok_or_else(|| anyhow!("the release manifest lists {name}, but {} does not contain it", rel.asset))?);
    }
    let l = find(&launcher).ok_or_else(|| anyhow!("{} has no {launcher}", rel.asset))?;
    check_binary(&l.data, target, &new.version).map_err(|e| anyhow!("{launcher} in {}: {e}", rel.asset))?;
    Ok((new, mf, install))
}

/// Download and install `release` into the release install `install_dir`. Returns
/// the new version. The install is unchanged unless this succeeds.
pub fn apply(fetch: &dyn Fetch, release: &Release, install_dir: &Path) -> Result<String> {
    apply_for(fetch, release, install_dir, TARGET)
}

/// [`apply`] for a given target (tests use other targets than the one they run on).
pub fn apply_for(fetch: &dyn Fetch, rel: &Release, dir: &Path, target: &str) -> Result<String> {
    let installed = match Manifest::read(dir) {
        Ok(Some(m)) => m,
        Ok(None) => bail!("{} has no {MANIFEST}: not a release install; leaving it alone", dir.display()),
        Err(e) => bail!("{e}: not a release install; leaving it alone"),
    };
    if installed.target != target {
        bail!("the install in {} is for {}, this build is for {target}; leaving it alone", dir.display(), installed.target);
    }
    if installed.version >= rel.version {
        bail!("{} already has m2native {}; {} is not newer", dir.display(), installed.version, rel.version);
    }
    if rel.asset != asset_name(target) {
        bail!("{} is not the archive for {target}", rel.asset);
    }
    if rel.size.is_some_and(|s| s > MAX_ARCHIVE as u64) {
        bail!("{} is larger than {MAX_ARCHIVE} bytes; refusing to download it", rel.asset);
    }
    let _lock = UpdateLock::acquire(dir)?;
    // An earlier swap cut off by a crash is rolled back first: its journal would be
    // overwritten otherwise.
    if dir.join(JOURNAL).exists() {
        let msgs = recover(dir);
        if dir.join(JOURNAL).exists() {
            bail!("an earlier update of {} was interrupted and can't be rolled back ({}); not updating", dir.display(), msgs.join("; "));
        }
    }
    let want = expected_sha256(fetch, rel)?;
    let (status, bytes) = fetch.get(&rel.url, MAX_ARCHIVE).map_err(|e| anyhow!("downloading {}: {e}", rel.asset))?;
    if status != 200 {
        bail!("downloading {} answered HTTP {status}", rel.asset);
    }
    if let Some(size) = rel.size {
        if bytes.len() as u64 != size {
            bail!("the download of {} was cut short ({} of {size} bytes)", rel.asset, bytes.len());
        }
    }
    let got = sha256_hex(&bytes);
    if got != want {
        bail!("the download of {} is damaged: its SHA-256 is {got}, the release says {want}", rel.asset);
    }
    let files = if is_windows_target(target) { archive::read_zip(&bytes) } else { archive::read_tar_gz(&bytes) }
        .map_err(|e| anyhow!("{}: {e}", rel.asset))?;
    let files = archive::strip_single_root(files);
    let (new, mf, install) = plan(&files, rel, target)?;

    let _busy = BusyGuard::new();
    let staging = dir.join(STAGING_DIR);
    if let Err(e) = fs::remove_dir_all(&staging) {
        if e.kind() != io::ErrorKind::NotFound {
            return Err(e).with_context(|| format!("cannot remove {}", staging.display()));
        }
    }
    let staged = (|| -> Result<()> {
        fs::create_dir(&staging).with_context(|| format!("cannot create {}", staging.display()))?;
        for f in install.iter().copied().chain([mf]) {
            write_staged(&staging, f)?;
        }
        Ok(())
    })();
    if let Err(e) = staged {
        let _ = fs::remove_dir_all(&staging);
        return Err(e);
    }
    let names: Vec<String> = install.iter().map(|f| f.path.clone()).chain([MANIFEST.to_string()]).collect();
    let swapped = swap(dir, &staging, &names);
    let _ = fs::remove_dir_all(&staging);
    let asides = swapped?;
    // A running program's old copy can't be deleted on Windows; cleanup() gets it
    // at the next start.
    for a in asides {
        let _ = fs::remove_file(a);
    }
    Ok(new.version.to_string())
}

// ------------------------------------------------------------------ status and background

/// Write `m2native-update.txt` in the install folder (best effort).
pub fn write_status(dir: &Path, msg: &str) {
    let _ = fsutil::write_atomic(&dir.join(STATUS_FILE), format!("{}: {msg}\n", fsutil::utc_now()).as_bytes());
}

/// The last update status, if any.
pub fn read_status(dir: &Path) -> Option<String> {
    fsutil::read_text_capped(&dir.join(STATUS_FILE), 64 << 10).map(|s| s.trim().to_string())
}

/// Check for an update and install it into `dir` (a release install for `target`),
/// writing the outcome to the status file. Returns the new version if one was
/// installed.
pub fn run_once(fetch: &dyn Fetch, include_pre: bool, dir: &Path, target: &str, log: &dyn Fn(&str)) -> Result<Option<String>> {
    let installed = match Manifest::read(dir) {
        Ok(Some(m)) if m.target == target => m,
        _ => bail!("{} is not a release install of m2native for {target}; not updating it", dir.display()),
    };
    // Compare with what is installed, or with this build if that is newer.
    let current = if target == TARGET { installed.version.clone().max(Version::current()) } else { installed.version.clone() };
    let sel = match check_with(fetch, &current, include_pre, target) {
        Ok(s) => s,
        Err(e) => {
            write_status(dir, &format!("update check failed: {e:#}"));
            return Err(e);
        }
    };
    for n in &sel.notes {
        log(n);
    }
    let Some(rel) = sel.release else {
        write_status(dir, &format!("up to date ({current})"));
        return Ok(None);
    };
    log(&format!("m2native {} found; downloading {}", rel.tag, rel.asset));
    match apply_for(fetch, &rel, dir, target) {
        Ok(v) => {
            write_status(dir, &format!("updated m2native {current} to {v}; restart m2native to use it"));
            Ok(Some(v))
        }
        Err(e) => {
            write_status(dir, &format!("update to {} failed: {e:#}", rel.tag));
            Err(e)
        }
    }
}

/// Update in the background: 3 seconds after the call, check GitHub and install a newer
/// release into the running program's folder. Does nothing with `update=0` or outside
/// a release install. Progress goes to stderr and `m2native-update.txt`.
pub fn start_background(cfg: &Config) -> Option<std::thread::JoinHandle<()>> {
    if !cfg.update() {
        return None;
    }
    let dir = install_dir()?;
    installed_version(&dir, TARGET)?;
    let include_pre = cfg.prerelease();
    std::thread::Builder::new()
        .name("m2native-update".into())
        .spawn(move || {
            std::thread::sleep(Duration::from_secs(3));
            let log = |m: &str| eprintln!("[update] {m}");
            match run_once(&HttpFetch, include_pre, &dir, TARGET, &log) {
                Ok(Some(v)) => log(&format!("installed m2native {v}; it is used from the next start")),
                Ok(None) => {}
                Err(e) => log(&format!("{e:#}")),
            }
        })
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &str) -> Version {
        Version::parse(s).unwrap()
    }

    #[test]
    fn versions_parse_and_order() {
        assert_eq!(v("v0.2.10"), Version { major: 0, minor: 2, patch: 10, pre: vec![] });
        assert_eq!(v("1.0.0-rc.1+build.5").pre, ["rc", "1"]);
        assert_eq!(v("V1.2.3").to_string(), "1.2.3");
        assert_eq!(v("1.2.3-beta.2").to_string(), "1.2.3-beta.2");
        for bad in ["latest", "1.0", "1", "1.2.3.4", "v", "", "1.x.3", "1.2.3-", "1.2.3-a..b", "1.2.3-01", "-1.2.3", "1.2.3-ä", "99999999999999999999.0.0"] {
            assert_eq!(Version::parse(bad), None, "{bad}");
        }
        assert!(v("v0.10.0") > v("v0.9.9"));
        let order = ["1.0.0-alpha", "1.0.0-alpha.1", "1.0.0-alpha.beta", "1.0.0-beta", "1.0.0-beta.2", "1.0.0-beta.11", "1.0.0-rc.1", "1.0.0", "1.0.1"];
        for w in order.windows(2) {
            assert!(v(w[0]) < v(w[1]), "{} < {}", w[0], w[1]);
        }
        assert_eq!(v("1.0.0+a").cmp(&v("1.0.0+b")), Ordering::Equal);
        assert!(Version::parse(VERSION).is_some());
    }

    #[test]
    fn names_for_targets() {
        assert_eq!(asset_name("x86_64-pc-windows-msvc"), "m2native-x86_64-pc-windows-msvc.zip");
        assert_eq!(asset_name("aarch64-apple-darwin"), "m2native-aarch64-apple-darwin.tar.gz");
        assert_eq!(exe_name("m2launch", "x86_64-pc-windows-msvc"), "m2launch.exe");
        assert_eq!(exe_name("m2launch", "x86_64-unknown-linux-gnu"), "m2launch");
        assert!(RELEASES_URL.contains(REPO));
    }

    #[test]
    fn manifests() {
        let m = Manifest::parse("\u{feff}m2native 0.2.0 x86_64-unknown-linux-gnu\r\n# comment\r\nm2launch\r\n\r\ndocs/README.md\r\n").unwrap();
        assert_eq!(m.version, v("0.2.0"));
        assert_eq!(m.target, "x86_64-unknown-linux-gnu");
        assert_eq!(m.files, ["m2launch", "docs/README.md"]);
        assert_eq!(Manifest::parse(&m.to_text()).unwrap(), m);
        for bad in [
            "",
            "m2online 0.2.0 x",
            "m2native 0.2 x",
            "m2native 0.2.0",
            "m2native 0.2.0 x y",
            "m2native 0.2.0 x/y",
            "m2native 0.2.0 x\n../evil",
            "m2native 0.2.0 x\n/abs",
            "m2native 0.2.0 x\na\nA",
        ] {
            assert!(Manifest::parse(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn sums() {
        let a = "a".repeat(64);
        let b = "B".repeat(64);
        let text = format!("{a}  m2native-x.zip\n{b} *m2native-y.tar.gz\nSHA256 (m2native-z.zip) = {a}\n{a}  ./m2native-w.zip\ngarbage\n");
        assert_eq!(parse_sums(&text, "m2native-x.zip").unwrap(), a);
        assert_eq!(parse_sums(&text, "m2native-y.tar.gz").unwrap(), b.to_lowercase());
        assert_eq!(parse_sums(&text, "m2native-z.zip").unwrap(), a);
        assert_eq!(parse_sums(&text, "m2native-w.zip").unwrap(), a);
        assert!(parse_sums(&text, "m2native").is_err());
        assert!(parse_sums(&format!("{a}  n\n{b}  n\n"), "n").is_err());
        assert!(parse_sums("abc  n\n", "n").is_err());
    }

    fn pe(machine: u16, tail: &[u8]) -> Vec<u8> {
        let mut b = vec![0u8; 0x100];
        b[..2].copy_from_slice(b"MZ");
        b[0x3c..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        b[0x80..0x84].copy_from_slice(b"PE\0\0");
        b[0x84..0x86].copy_from_slice(&machine.to_le_bytes());
        b.extend_from_slice(tail);
        b
    }

    #[test]
    fn binaries() {
        let ver = v("0.1.1");
        let win = "x86_64-pc-windows-msvc";
        assert!(check_binary(&pe(0x8664, b"..m2native/0.1.1\0.."), win, &ver).is_ok());
        assert!(check_binary(&pe(0x8664, b"m2native/0.1.1"), win, &ver).is_ok());
        assert!(check_binary(&pe(0x8664, b"m2native/0.1.10\0"), win, &ver).unwrap_err().contains("marker"));
        assert!(check_binary(&pe(0x8664, b"m2native/0.1.1-rc.1\0"), win, &ver).is_err());
        assert!(check_binary(&pe(0x8664, b"m2native/0.1.1.2\0"), win, &ver).is_err());
        // Build metadata is not part of the version: a 0.1.1+abc build is 0.1.1.
        assert!(check_binary(&pe(0x8664, b"m2native/0.1.1+git.abc\0"), win, &ver).is_ok());
        assert!(check_binary(&pe(0x8664, b"m2native/0.1.0\0"), win, &ver).is_err());
        assert!(check_binary(&pe(0x14c, b"m2native/0.1.1\0"), win, &ver).unwrap_err().contains("machine"));
        assert!(check_binary(&pe(0xaa64, b"m2native/0.1.1\0"), "aarch64-pc-windows-msvc", &ver).is_ok());
        assert!(check_binary(b"MZ", win, &ver).is_err());
        let mut elf = vec![0x7f, b'E', b'L', b'F', 2, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2, 0, 62, 0];
        elf.extend_from_slice(b"m2native/0.1.1\0");
        assert!(check_binary(&elf, "x86_64-unknown-linux-gnu", &ver).is_ok());
        assert!(check_binary(&elf, "aarch64-unknown-linux-gnu", &ver).is_err());
        assert!(check_binary(&elf, win, &ver).is_err());
        assert!(check_binary(&elf, "x86_64-apple-darwin", &ver).is_err());
        let mut macho = vec![0xcf, 0xfa, 0xed, 0xfe, 0x0c, 0, 0, 1];
        macho.extend_from_slice(b"m2native/0.1.1\0");
        assert!(check_binary(&macho, "aarch64-apple-darwin", &ver).is_ok());
        assert!(check_binary(&macho, "x86_64-apple-darwin", &ver).is_err());
        let mut fat = vec![0xca, 0xfe, 0xba, 0xbe, 0, 0, 0, 2];
        fat.extend_from_slice(&0x0100_0007u32.to_be_bytes());
        fat.extend_from_slice(&[0; 16]);
        fat.extend_from_slice(&0x0100_000cu32.to_be_bytes());
        fat.extend_from_slice(&[0; 16]);
        fat.extend_from_slice(b"m2native/0.1.1");
        assert!(check_binary(&fat, "x86_64-apple-darwin", &ver).is_ok());
        assert!(check_binary(&fat, "aarch64-apple-darwin", &ver).is_ok());
    }

    #[test]
    fn this_build_carries_its_marker() {
        let mark = crate::VERSION_MARK;
        assert!(mark.starts_with(crate::VERSION_TAG.as_bytes()) && mark.ends_with(b"\0"));
    }

    fn rel_json(tag: &str, draft: bool, pre: bool, assets: &[&str]) -> serde_json::Value {
        serde_json::json!({
            "tag_name": tag, "draft": draft, "prerelease": pre, "html_url": format!("https://github.com/x/releases/tag/{tag}"),
            "assets": assets.iter().map(|a| serde_json::json!({
                "name": a, "state": "uploaded", "size": 10,
                "digest": format!("sha256:{}", "AB".repeat(32)),
                "browser_download_url": format!("https://github.com/x/releases/download/{tag}/{a}")
            })).collect::<Vec<_>>()
        })
    }

    fn list(rels: Vec<serde_json::Value>) -> String {
        serde_json::Value::Array(rels).to_string()
    }

    #[test]
    fn selection() {
        let t = "x86_64-unknown-linux-gnu";
        let a = asset_name(t);
        let a = a.as_str();
        let json = list(vec![
            rel_json("v0.3.0", true, false, &[a]),            // draft
            rel_json("nightly", false, true, &[a]),           // not a version
            rel_json("v0.2.5", false, true, &[a]),            // pre-release
            rel_json("v0.2.9", false, false, &["other.zip"]), // no asset for us
            rel_json("v0.2.1", false, false, &[a, SUMS_ASSET]),
            rel_json("v0.2.7", false, false, &[a]), // listed out of order: still the highest
            rel_json("v0.1.0", false, false, &[a]),
        ]);
        let s = select_release(&json, &v("0.1.0"), true, t).unwrap();
        let r = s.release.unwrap();
        assert_eq!((r.tag.as_str(), r.version.clone(), r.prerelease), ("v0.2.7", v("0.2.7"), false));
        assert_eq!(r.sha256.as_deref(), Some("ab".repeat(32).as_str()));
        assert_eq!(r.url, format!("https://github.com/x/releases/download/v0.2.7/{a}"));
        assert!(s.notes.iter().any(|n| n.contains("nightly")) && s.notes.iter().any(|n| n.contains("v0.2.9")));
        // Pre-releases are updates too, when newer.
        let s = select_release(&list(vec![rel_json("v0.2.5", false, true, &[a]), rel_json("v0.2.1", false, false, &[a, SUMS_ASSET])]), &v("0.1.0"), true, t).unwrap();
        assert_eq!(s.release.unwrap().tag, "v0.2.5");
        let s = select_release(&list(vec![rel_json("v0.2.5", false, true, &[a]), rel_json("v0.2.1", false, false, &[a, SUMS_ASSET])]), &v("0.1.0"), false, t).unwrap();
        let r = s.release.unwrap();
        assert_eq!(r.tag, "v0.2.1");
        assert_eq!(r.sums_url.as_deref(), Some("https://github.com/x/releases/download/v0.2.1/SHA256SUMS"));
        // A pre-release tag counts as a pre-release even if GitHub doesn't mark it.
        let unmarked = list(vec![rel_json("v0.3.0-rc.1", false, false, &[a]), rel_json("v0.2.1", false, false, &[a])]);
        assert_eq!(select_release(&unmarked, &v("0.1.0"), false, t).unwrap().release.unwrap().tag, "v0.2.1");
        let r = select_release(&unmarked, &v("0.1.0"), true, t).unwrap().release.unwrap();
        assert_eq!((r.tag.as_str(), r.prerelease), ("v0.3.0-rc.1", true));
        // Nothing newer.
        assert!(select_release(&json, &v("0.2.7"), true, t).unwrap().release.is_none());
        assert!(select_release("[]", &v("0.1.0"), true, t).unwrap().release.is_none());
        // Error object, garbage.
        assert!(select_release(r#"{"message":"API rate limit exceeded"}"#, &v("0.1.0"), true, t).unwrap_err().contains("rate limit"));
        assert!(select_release("<html>", &v("0.1.0"), true, t).is_err());
        assert!(select_release("42", &v("0.1.0"), true, t).is_err());
    }

    #[test]
    fn asset_state_digest_and_odd_fields() {
        let t = "x86_64-pc-windows-msvc";
        let a = asset_name(t);
        let j = format!(
            r#"[{{"tag_name":"v9.0.0","draft":false,"prerelease":false,"assets":[{{"name":"{a}","state":"open","browser_download_url":"https://x/a"}}]}},
                {{"tag_name":"v8.0.0","assets":[{{"name":"{a}","digest":null,"browser_download_url":"https://x/b"}}]}},
                {{"tag_name":"v7.0.0","assets":[{{"name":"{a}","digest":"sha512:abc","browser_download_url":"https://x/c"}}]}},
                {{"tag_name":5}}, {{"assets":"no"}}, "string"]"#
        );
        let s = select_release(&j, &v("1.0.0"), true, t).unwrap();
        let r = s.release.unwrap();
        // v9's asset is still uploading; v8 has no digest.
        assert_eq!((r.tag.as_str(), r.sha256.clone(), r.url.as_str()), ("v8.0.0", None, "https://x/b"));
    }

    struct NoFetch;
    impl Fetch for NoFetch {
        fn get(&self, url: &str, _: usize) -> Result<(u16, Vec<u8>), String> {
            Err(format!("unexpected fetch of {url}"))
        }
    }

    #[test]
    fn refuses_without_checksum() {
        let rel = Release {
            tag: "v1.0.0".into(),
            version: v("1.0.0"),
            prerelease: false,
            asset: "a".into(),
            url: "https://x/a".into(),
            size: None,
            sha256: None,
            sums_url: None,
            page: None,
        };
        assert!(expected_sha256(&NoFetch, &rel).unwrap_err().to_string().contains("refusing"));
    }

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("m2launch-unit-{name}-{}-{:?}", std::process::id(), std::thread::current().id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn recovery_rolls_back_an_interrupted_swap() {
        let d = tmp("recover");
        let t = "x86_64-unknown-linux-gnu";
        // State after a crash: m2launch was swapped (new in place, old aside), m2tool
        // was moved aside but the new one not placed, the manifest untouched.
        fs::write(d.join(MANIFEST), format!("m2native 0.1.0 {t}\nm2launch\nm2tool\n")).unwrap();
        fs::write(d.join("m2launch"), b"new launcher").unwrap();
        fs::write(d.join("m2launch.old"), b"old launcher").unwrap();
        fs::write(d.join("m2tool.old"), b"old tool").unwrap();
        fs::create_dir_all(d.join("docs")).unwrap();
        fs::write(d.join("docs/new.txt"), b"placed new file").unwrap();
        let st = d.join(STAGING_DIR);
        fs::create_dir_all(&st).unwrap();
        fs::write(st.join("m2tool"), b"new tool").unwrap();
        fs::write(st.join(MANIFEST), b"m2native 0.2.0 x\n").unwrap();
        fs::write(
            d.join(JOURNAL),
            "aside\tm2launch\tm2launch.old\naside\tm2tool\tm2tool.old\nnew\tdocs/new.txt\ngarbage line\n",
        )
        .unwrap();
        let msgs = cleanup_dir(&d, t);
        assert!(msgs.iter().any(|m| m.contains("rolled back")), "{msgs:?}");
        assert_eq!(fs::read(d.join("m2launch")).unwrap(), b"old launcher");
        assert_eq!(fs::read(d.join("m2tool")).unwrap(), b"old tool");
        assert!(!d.join("m2launch.old").exists() && !d.join("m2tool.old").exists());
        assert!(!d.join("docs/new.txt").exists());
        assert!(!d.join(JOURNAL).exists() && !st.exists());
        assert!(fs::read_to_string(d.join(MANIFEST)).unwrap().starts_with("m2native 0.1.0"));
        // Running it again changes nothing.
        assert!(cleanup_dir(&d, t).is_empty());
        assert_eq!(fs::read(d.join("m2launch")).unwrap(), b"old launcher");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn recovery_works_while_the_manifest_is_aside() {
        let d = tmp("recover-manifest");
        let t = "x86_64-unknown-linux-gnu";
        // Cut off while swapping the manifest, the last file: no manifest at all now.
        fs::write(d.join(format!("{MANIFEST}.old")), format!("m2native 0.1.0 {t}\nm2launch\n")).unwrap();
        fs::write(d.join("m2launch"), b"new").unwrap();
        fs::write(d.join("m2launch.old"), b"old").unwrap();
        fs::write(d.join(JOURNAL), format!("aside\tm2launch\tm2launch.old\naside\t{MANIFEST}\t{MANIFEST}.old\n")).unwrap();
        let msgs = cleanup_dir(&d, t);
        assert!(msgs.iter().any(|m| m.contains("rolled back")), "{msgs:?}");
        assert_eq!(fs::read(d.join("m2launch")).unwrap(), b"old");
        assert!(fs::read_to_string(d.join(MANIFEST)).unwrap().starts_with("m2native 0.1.0"));
        assert!(!d.join(JOURNAL).exists());
        // A journal that names paths outside the folder is ignored.
        fs::write(d.join(JOURNAL), "aside\t../evil\tx.old\nnew\t/etc/passwd\nnew\t..\\x\n").unwrap();
        cleanup_dir(&d, t);
        assert!(!d.join(JOURNAL).exists());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn finished_journal_is_just_removed() {
        let d = tmp("finished");
        let t = "x86_64-unknown-linux-gnu";
        fs::write(d.join(MANIFEST), format!("m2native 0.2.0 {t}\nm2launch\n")).unwrap();
        fs::write(d.join("m2launch"), b"new").unwrap();
        fs::write(d.join("m2launch.old"), b"old").unwrap();
        fs::write(d.join("m2launch.3.old"), b"older").unwrap();
        fs::write(d.join("m2launch.x.old"), b"not ours").unwrap();
        fs::write(d.join("notes.old"), b"not ours").unwrap();
        fs::write(d.join(JOURNAL), "aside\tm2launch\tm2launch.old\ndone\n").unwrap();
        cleanup_dir(&d, t);
        assert_eq!(fs::read(d.join("m2launch")).unwrap(), b"new");
        assert!(!d.join("m2launch.old").exists() && !d.join("m2launch.3.old").exists());
        assert!(d.join("m2launch.x.old").exists() && d.join("notes.old").exists());
        assert!(!d.join(JOURNAL).exists());
        // Not a release install for this target: nothing is touched.
        fs::write(d.join("m2launch.old"), b"old").unwrap();
        assert!(cleanup_dir(&d, "aarch64-apple-darwin").is_empty());
        assert!(d.join("m2launch.old").exists());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn lock_excludes_a_second_updater() {
        let d = tmp("lock");
        let t = "x86_64-unknown-linux-gnu";
        fs::write(d.join(MANIFEST), format!("m2native 0.1.0 {t}\nm2launch\n")).unwrap();
        fs::write(d.join("m2launch.old"), b"old").unwrap();
        let held = UpdateLock::acquire(&d).unwrap();
        assert!(update_running(&d));
        assert!(UpdateLock::acquire(&d).is_err());
        // cleanup leaves a running update alone.
        assert!(cleanup_dir(&d, t)[0].contains("running"));
        assert!(d.join("m2launch.old").exists());
        drop(held);
        assert!(!update_running(&d));
        cleanup_dir(&d, t);
        assert!(!d.join("m2launch.old").exists());
        let _ = fs::remove_dir_all(&d);
    }
}
