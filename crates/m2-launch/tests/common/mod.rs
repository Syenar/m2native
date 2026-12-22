//! Helpers shared by the integration tests: temporary folders, archive writers,
//! fake programs, GitHub-shaped release lists and a fake fetcher.

#![allow(dead_code)]

use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use m2_launch::http::Fetch;
use m2_launch::update;

// ------------------------------------------------------------------ temporary folders

/// A fresh folder under the system temp folder, removed when dropped.
pub struct TempDir(PathBuf);

impl TempDir {
    pub fn new(name: &str) -> TempDir {
        static N: AtomicUsize = AtomicUsize::new(0);
        let p = std::env::temp_dir().join(format!("m2launch-it-{name}-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        TempDir(p)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    /// `self/rel` (`rel` with `/`).
    pub fn join(&self, rel: &str) -> PathBuf {
        let mut p = self.0.clone();
        for part in rel.split('/').filter(|s| !s.is_empty()) {
            p.push(part);
        }
        p
    }

    /// Write a file (creating its folders); returns its path.
    pub fn file(&self, rel: &str, data: impl AsRef<[u8]>) -> PathBuf {
        let p = self.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, data).unwrap();
        p
    }

    /// Create a folder (and its parents); returns its path.
    pub fn dir(&self, rel: &str) -> PathBuf {
        let p = self.join(rel);
        fs::create_dir_all(&p).unwrap();
        p
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// True if the file system of `dir` ignores case (Windows, default macOS).
pub fn case_insensitive_fs(dir: &Path) -> bool {
    let p = dir.join("CaseProbe.tmp");
    fs::write(&p, b"x").unwrap();
    let r = dir.join("caseprobe.TMP").exists();
    let _ = fs::remove_file(&p);
    r
}

/// Every file under `dir` with its contents, as relative `/` paths, sorted.
pub fn snapshot(dir: &Path) -> Vec<(String, Vec<u8>)> {
    fn walk(base: &Path, d: &Path, out: &mut Vec<(String, Vec<u8>)>) {
        let mut entries: Vec<_> = fs::read_dir(d).unwrap().map(|e| e.unwrap().path()).collect();
        entries.sort();
        for p in entries {
            let rel = p.strip_prefix(base).unwrap().to_string_lossy().replace('\\', "/");
            if p.is_dir() {
                out.push((format!("{rel}/"), Vec::new()));
                walk(base, &p, out);
            } else {
                out.push((rel, fs::read(&p).unwrap()));
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, dir, &mut out);
    out
}

pub fn names(snap: &[(String, Vec<u8>)]) -> Vec<String> {
    snap.iter().map(|(n, _)| n.clone()).collect()
}

// ------------------------------------------------------------------ ZIP writer

pub struct ZipEntry {
    pub name: String,
    pub data: Vec<u8>,
    pub deflate: bool,
    /// Unix mode (with file type bits) recorded as made on Unix.
    pub unix_mode: Option<u32>,
    /// Override the CRC written (to make a damaged archive).
    pub crc: Option<u32>,
    /// Override the uncompressed size written.
    pub size: Option<u32>,
    pub flags: u16,
}

impl ZipEntry {
    pub fn new(name: &str, data: impl AsRef<[u8]>) -> ZipEntry {
        ZipEntry { name: name.to_string(), data: data.as_ref().to_vec(), deflate: true, unix_mode: None, crc: None, size: None, flags: 0 }
    }

    pub fn stored(mut self) -> Self {
        self.deflate = false;
        self
    }

    pub fn mode(mut self, m: u32) -> Self {
        self.unix_mode = Some(m);
        self
    }
}

pub fn crc32(data: &[u8]) -> u32 {
    let mut c = flate2::Crc::new();
    c.update(data);
    c.sum()
}

fn deflate(data: &[u8]) -> Vec<u8> {
    let mut e = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
    e.write_all(data).unwrap();
    e.finish().unwrap()
}

/// A ZIP archive (no ZIP64) of the entries.
pub fn zip_entries(entries: &[ZipEntry]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for e in entries {
        let comp = if e.deflate { deflate(&e.data) } else { e.data.clone() };
        let crc = e.crc.unwrap_or_else(|| crc32(&e.data));
        let size = e.size.unwrap_or(e.data.len() as u32);
        let method: u16 = if e.deflate { 8 } else { 0 };
        let offset = out.len() as u32;
        let name = e.name.as_bytes();
        let mut local = Vec::new();
        local.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        local.extend_from_slice(&20u16.to_le_bytes());
        local.extend_from_slice(&e.flags.to_le_bytes());
        local.extend_from_slice(&method.to_le_bytes());
        local.extend_from_slice(&0u16.to_le_bytes()); // time
        local.extend_from_slice(&0x21u16.to_le_bytes()); // date: 1980-01-01
        local.extend_from_slice(&crc.to_le_bytes());
        local.extend_from_slice(&(comp.len() as u32).to_le_bytes());
        local.extend_from_slice(&size.to_le_bytes());
        local.extend_from_slice(&(name.len() as u16).to_le_bytes());
        local.extend_from_slice(&0u16.to_le_bytes());
        local.extend_from_slice(name);
        out.extend_from_slice(&local);
        out.extend_from_slice(&comp);
        let made_by: u16 = if e.unix_mode.is_some() { (3 << 8) | 20 } else { 20 };
        let ext: u32 = e.unix_mode.map_or(0, |m| m << 16);
        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&made_by.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&e.flags.to_le_bytes());
        central.extend_from_slice(&method.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0x21u16.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&(comp.len() as u32).to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&(name.len() as u16).to_le_bytes());
        central.extend_from_slice(&[0; 8]); // extra, comment, disk, internal attributes
        central.extend_from_slice(&ext.to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name);
    }
    let cd_off = out.len() as u32;
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(central.len() as u32).to_le_bytes());
    out.extend_from_slice(&cd_off.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

pub fn zip(files: &[(&str, &[u8])]) -> Vec<u8> {
    zip_entries(&files.iter().map(|(n, d)| ZipEntry::new(n, d)).collect::<Vec<_>>())
}

// ------------------------------------------------------------------ tar writer

pub enum TarName {
    /// ustar name (and prefix, if needed).
    Plain,
    /// A GNU `././@LongLink` entry first.
    Gnu,
    /// A pax `x` header with `path=` first.
    Pax,
}

pub struct TarEntry {
    pub name: String,
    pub data: Vec<u8>,
    pub mode: u32,
    /// `b'0'` file, `b'5'` folder, `b'2'` symlink, `b'1'` hard link, ...
    pub kind: u8,
    pub link: String,
    pub long: TarName,
}

impl TarEntry {
    pub fn file(name: &str, data: impl AsRef<[u8]>, mode: u32) -> TarEntry {
        TarEntry { name: name.to_string(), data: data.as_ref().to_vec(), mode, kind: b'0', link: String::new(), long: TarName::Plain }
    }

    pub fn dir(name: &str) -> TarEntry {
        TarEntry { name: name.to_string(), data: Vec::new(), mode: 0o755, kind: b'5', link: String::new(), long: TarName::Plain }
    }

    pub fn symlink(name: &str, target: &str) -> TarEntry {
        TarEntry { name: name.to_string(), data: Vec::new(), mode: 0o777, kind: b'2', link: target.to_string(), long: TarName::Plain }
    }
}

fn octal(field: &mut [u8], v: u64) {
    let s = format!("{v:0w$o}", w = field.len() - 1);
    field[..s.len()].copy_from_slice(s.as_bytes());
    field[s.len()] = 0;
}

fn tar_header(name: &str, size: u64, mode: u32, kind: u8, link: &str) -> [u8; 512] {
    let mut h = [0u8; 512];
    let nb = name.as_bytes();
    if nb.len() <= 100 {
        h[..nb.len()].copy_from_slice(nb);
    } else {
        // ustar: split at a '/' into prefix (<= 155) and name (<= 100).
        let cut = (0..nb.len()).rev().find(|&i| nb[i] == b'/' && i <= 155 && nb.len() - i - 1 <= 100).expect("name too long for ustar");
        h[345..345 + cut].copy_from_slice(&nb[..cut]);
        h[..nb.len() - cut - 1].copy_from_slice(&nb[cut + 1..]);
    }
    octal(&mut h[100..108], mode as u64);
    octal(&mut h[108..116], 0);
    octal(&mut h[116..124], 0);
    octal(&mut h[124..136], size);
    octal(&mut h[136..148], 1_700_000_000);
    h[156] = kind;
    let lb = link.as_bytes();
    h[157..157 + lb.len()].copy_from_slice(lb);
    h[257..263].copy_from_slice(b"ustar\0");
    h[263..265].copy_from_slice(b"00");
    h[148..156].copy_from_slice(b"        ");
    let sum: u32 = h.iter().map(|&b| b as u32).sum();
    let s = format!("{sum:06o}\0 ");
    h[148..156].copy_from_slice(s.as_bytes());
    h
}

fn tar_push(out: &mut Vec<u8>, header: &[u8; 512], data: &[u8]) {
    out.extend_from_slice(header);
    out.extend_from_slice(data);
    out.resize(out.len().div_ceil(512) * 512, 0);
}

/// An uncompressed tar archive of the entries, with the two end blocks.
pub fn tar_entries(entries: &[TarEntry]) -> Vec<u8> {
    let mut out = Vec::new();
    for e in entries {
        let mut name = e.name.clone();
        match e.long {
            TarName::Plain => {}
            TarName::Gnu => {
                let mut d = e.name.as_bytes().to_vec();
                d.push(0);
                tar_push(&mut out, &tar_header("././@LongLink", d.len() as u64, 0o644, b'L', ""), &d);
                name = e.name.chars().take(90).collect();
            }
            TarName::Pax => {
                let rec = |k: &str, v: &str| {
                    let body = format!(" {k}={v}\n");
                    let mut n = body.len() + 1;
                    while format!("{n}{body}").len() != n {
                        n += 1;
                    }
                    format!("{n}{body}")
                };
                let d = rec("path", &e.name);
                tar_push(&mut out, &tar_header("PaxHeaders/x", d.len() as u64, 0o644, b'x', ""), d.as_bytes());
                name = "short-name-for-pax".to_string();
            }
        }
        tar_push(&mut out, &tar_header(&name, e.data.len() as u64, e.mode, e.kind, &e.link), &e.data);
    }
    out.extend_from_slice(&[0u8; 1024]);
    out
}

pub fn gzip(data: &[u8]) -> Vec<u8> {
    let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    e.write_all(data).unwrap();
    e.finish().unwrap()
}

pub fn tar_gz(entries: &[TarEntry]) -> Vec<u8> {
    gzip(&tar_entries(entries))
}

// ------------------------------------------------------------------ fake programs

pub const WIN: &str = "x86_64-pc-windows-msvc";
pub const LINUX: &str = "x86_64-unknown-linux-gnu";
pub const MAC_ARM: &str = "aarch64-apple-darwin";
pub const MAC_X86: &str = "x86_64-apple-darwin";

/// A tiny executable header for `target` followed by `m2native/<version>\0`.
pub fn fake_program(target: &str, version: &str) -> Vec<u8> {
    let arch = target.split('-').next().unwrap();
    let mut b = if target.contains("-windows") {
        let mut b = vec![0u8; 0x100];
        b[..2].copy_from_slice(b"MZ");
        b[0x3c..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        b[0x80..0x84].copy_from_slice(b"PE\0\0");
        let machine: u16 = if arch == "aarch64" { 0xaa64 } else { 0x8664 };
        b[0x84..0x86].copy_from_slice(&machine.to_le_bytes());
        b
    } else if target.contains("-apple-") {
        let cpu: u32 = if arch == "aarch64" { 0x0100_000c } else { 0x0100_0007 };
        let mut b = vec![0xcf, 0xfa, 0xed, 0xfe];
        b.extend_from_slice(&cpu.to_le_bytes());
        b.resize(0x40, 0);
        b
    } else {
        let machine: u16 = if arch == "aarch64" { 183 } else { 62 };
        let mut b = vec![0x7f, b'E', b'L', b'F', 2, 1, 1, 0];
        b.resize(18, 0);
        b.extend_from_slice(&machine.to_le_bytes());
        b.resize(0x40, 0);
        b
    };
    b.extend_from_slice(b"some code ");
    b.extend_from_slice(format!("m2native/{version}\0").as_bytes());
    b.extend_from_slice(b" more code");
    b
}

pub fn exe(base: &str, target: &str) -> String {
    update::exe_name(base, target)
}

pub fn manifest_text(version: &str, target: &str, files: &[&str]) -> String {
    let mut s = format!("m2native {version} {target}\n");
    for f in files {
        s.push_str(f);
        s.push('\n');
    }
    s
}

/// The files of a release: programs, README.md, LICENSE and the manifest listing them.
pub fn release_files(version: &str, target: &str) -> Vec<(String, Vec<u8>)> {
    let mut files: Vec<(String, Vec<u8>)> = vec![
        (exe("m2launch", target), fake_program(target, version)),
        (exe("m2tool", target), fake_program(target, version)),
        (exe("m2view", target), fake_program(target, version)),
        ("README.md".to_string(), format!("m2native {version} readme\n").into_bytes()),
        ("LICENSE".to_string(), b"MIT\n".to_vec()),
    ];
    let names: Vec<String> = files.iter().map(|(n, _)| n.clone()).collect();
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    files.push((update::MANIFEST.to_string(), manifest_text(version, target, &refs).into_bytes()));
    files
}

/// Pack files as the release archive for `target` (ZIP for Windows, else tar.gz),
/// optionally under one top-level folder.
pub fn pack(target: &str, files: &[(String, Vec<u8>)], root: Option<&str>) -> Vec<u8> {
    let name = |n: &str| match root {
        Some(r) => format!("{r}/{n}"),
        None => n.to_string(),
    };
    if update::is_windows_target(target) {
        zip_entries(&files.iter().map(|(n, d)| ZipEntry::new(&name(n), d)).collect::<Vec<_>>())
    } else {
        let mut entries = Vec::new();
        if let Some(r) = root {
            entries.push(TarEntry::dir(&format!("{r}/")));
        }
        for (n, d) in files {
            let mode = if n.starts_with("m2") && !n.contains('.') { 0o755 } else { 0o644 };
            entries.push(TarEntry::file(&name(n), d, mode));
        }
        tar_gz(&entries)
    }
}

/// An install of release `version` for `target` in `dir`: old programs, docs and the
/// manifest.
pub fn make_install(dir: &TempDir, version: &str, target: &str) {
    for (n, d) in release_files(version, target) {
        dir.file(&n, d);
    }
}

// ------------------------------------------------------------------ GitHub release lists

pub const DL: &str = "https://github.com/Syenar/m2native/releases/download";

pub fn asset_url(tag: &str, name: &str) -> String {
    format!("{DL}/{tag}/{name}")
}

pub fn asset(tag: &str, name: &str, data: &[u8], digest: bool) -> serde_json::Value {
    let mut a = serde_json::json!({
        "url": format!("https://api.github.com/repos/Syenar/m2native/releases/assets/{}", data.len()),
        "id": 1, "node_id": "x", "name": name, "label": "", "content_type": "application/octet-stream",
        "state": "uploaded", "size": data.len(), "download_count": 0,
        "created_at": "2026-12-01T00:00:00Z", "updated_at": "2026-12-01T00:00:00Z",
        "browser_download_url": asset_url(tag, name),
    });
    a["digest"] = if digest { serde_json::Value::String(format!("sha256:{}", update::sha256_hex(data))) } else { serde_json::Value::Null };
    a
}

pub fn release(tag: &str, prerelease: bool, draft: bool, assets: Vec<serde_json::Value>) -> serde_json::Value {
    serde_json::json!({
        "url": "https://api.github.com/repos/Syenar/m2native/releases/1", "id": 1, "node_id": "x",
        "tag_name": tag, "target_commitish": "main", "name": format!("m2native {tag}"),
        "draft": draft, "immutable": false, "prerelease": prerelease,
        "created_at": "2026-12-01T00:00:00Z", "published_at": "2026-12-01T00:00:00Z",
        "html_url": format!("https://github.com/Syenar/m2native/releases/tag/{tag}"),
        "assets": assets,
    })
}

pub fn list(releases: Vec<serde_json::Value>) -> Vec<u8> {
    serde_json::Value::Array(releases).to_string().into_bytes()
}

// ------------------------------------------------------------------ fake fetcher

/// Serves canned answers by URL (404 for anything else) and records every request
/// with the size limit it was made with.
/// A canned answer: status and body, or a fetch error.
type Answer = Result<(u16, Vec<u8>), String>;

#[derive(Default)]
pub struct FakeFetch {
    routes: Mutex<HashMap<String, Answer>>,
    log: Mutex<Vec<(String, usize)>>,
}

impl FakeFetch {
    pub fn new() -> FakeFetch {
        FakeFetch::default()
    }

    pub fn route(&self, url: &str, status: u16, body: impl AsRef<[u8]>) -> &Self {
        self.routes.lock().unwrap().insert(url.to_string(), Ok((status, body.as_ref().to_vec())));
        self
    }

    /// Make requests for `url` fail as a real fetcher would, with `msg`.
    pub fn fail(&self, url: &str, msg: &str) -> &Self {
        self.routes.lock().unwrap().insert(url.to_string(), Err(msg.to_string()));
        self
    }

    pub fn requests(&self) -> Vec<String> {
        self.log.lock().unwrap().iter().map(|(u, _)| u.clone()).collect()
    }

    pub fn requested(&self, url: &str) -> bool {
        self.requests().iter().any(|u| u == url)
    }

    /// The size limit of the last request for `url`.
    pub fn limit_for(&self, url: &str) -> Option<usize> {
        self.log.lock().unwrap().iter().rev().find(|(u, _)| u == url).map(|(_, m)| *m)
    }
}

impl Fetch for FakeFetch {
    fn get(&self, url: &str, max_bytes: usize) -> Result<(u16, Vec<u8>), String> {
        self.log.lock().unwrap().push((url.to_string(), max_bytes));
        match self.routes.lock().unwrap().get(url) {
            Some(Ok((_, b))) if b.len() > max_bytes => Err(format!("download is larger than {max_bytes} bytes")),
            Some(Ok((s, b))) => Ok((*s, b.clone())),
            Some(Err(e)) => Err(e.clone()),
            None => Ok((404, br#"{"message":"Not Found"}"#.to_vec())),
        }
    }
}

/// A fake GitHub with one release `tag` whose archive for `target` is `archive`.
/// `digest`: give the asset a digest; `sums`: add a SHA256SUMS asset with this text.
pub fn github(tag: &str, target: &str, archive: &[u8], digest: bool, sums: Option<String>) -> FakeFetch {
    let f = FakeFetch::new();
    let name = update::asset_name(target);
    let mut assets = vec![asset(tag, &name, archive, digest)];
    if let Some(s) = &sums {
        assets.push(asset(tag, update::SUMS_ASSET, s.as_bytes(), false));
        f.route(&asset_url(tag, update::SUMS_ASSET), 200, s.as_bytes());
    }
    f.route(update::RELEASES_URL, 200, list(vec![release(tag, false, false, assets)]));
    f.route(&asset_url(tag, &name), 200, archive);
    f
}

// ------------------------------------------------------------------ paths

/// The canonical form of an existing path, as `locate` reports install folders
/// (without the `\\?\` prefix on Windows).
/// Run `f` (which starts a program) again while the program is "busy": on Linux a
/// program just copied can't be started while another thread's child still holds the
/// copy's file handle (ETXTBSY).
/// A command that never opens a console window on Windows (tests must not show any).
pub fn quiet_command(program: impl AsRef<std::ffi::OsStr>) -> std::process::Command {
    #[allow(unused_mut)]
    let mut c = std::process::Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    c
}

pub fn spawn_retrying<T>(mut f: impl FnMut() -> std::io::Result<T>) -> T {
    for _ in 0..50 {
        match f() {
            Err(e) if e.kind() == std::io::ErrorKind::ExecutableFileBusy => std::thread::sleep(std::time::Duration::from_millis(20)),
            r => return r.unwrap(),
        }
    }
    f().unwrap()
}

pub fn canon(p: &Path) -> PathBuf {
    let c = fs::canonicalize(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    #[cfg(windows)]
    {
        let s = c.to_string_lossy().into_owned();
        if let Some(rest) = s.strip_prefix(r"\\?\") {
            if rest.as_bytes().get(1) == Some(&b':') {
                return PathBuf::from(rest);
            }
        }
    }
    c
}

/// A path as a VDF string body (backslashes escaped).
pub fn vdf_str(p: &Path) -> String {
    p.display().to_string().replace('\\', "\\\\")
}
