//! Reading release archives in memory: ZIP (Windows releases) and tar.gz (the others).
//!
//! Both readers are written for untrusted input even though the archive's SHA-256 has
//! been checked before they run: every size and offset is bounds-checked, declared
//! sizes must match what decompresses (so a small archive can't expand without
//! bound), CRCs and tar header checksums are verified, links, devices, encrypted and
//! ZIP64 entries are refused, and entry names must be plain relative paths
//! ([`safe_path`]). macOS metadata (`__MACOSX/`, `._*`) is skipped.

use std::collections::HashSet;
use std::io::Read;

use flate2::read::{DeflateDecoder, MultiGzDecoder};

/// Most bytes all entries may hold together after decompression.
pub const MAX_TOTAL: u64 = 1 << 30;
/// Most entries in an archive.
pub const MAX_ENTRIES: usize = 10_000;

/// One file from an archive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArchiveFile {
    /// A relative path with `/` separators, checked by [`safe_path`].
    pub path: String,
    pub data: Vec<u8>,
    /// Unix permission bits, when the archive records them.
    pub mode: Option<u32>,
}

/// Check an archive entry name and normalize it to `a/b/c`: no absolute paths, drive
/// letters or `..`, no characters or names Windows can't store (which could alias
/// another file), no control characters.
pub fn safe_path(name: &str) -> Result<String, String> {
    let n = name.replace('\\', "/");
    if n.starts_with('/') {
        return Err(format!("{name:?}: absolute path"));
    }
    if n.chars().any(|c| c.is_control()) {
        return Err(format!("{name:?}: control character in name"));
    }
    let mut parts = Vec::new();
    for c in n.split('/') {
        match c {
            "" | "." => continue,
            ".." => return Err(format!("{name:?}: '..' in path")),
            _ => {
                if c.contains([':', '<', '>', '"', '|', '?', '*']) {
                    return Err(format!("{name:?}: character not allowed in file names"));
                }
                if c.ends_with('.') || c.ends_with(' ') {
                    return Err(format!("{name:?}: name ends with a dot or space"));
                }
                let stem = c.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
                let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
                    || ((stem.starts_with("COM") || stem.starts_with("LPT")) && stem.len() == 4 && stem.as_bytes()[3].is_ascii_digit());
                if reserved {
                    return Err(format!("{name:?}: reserved device name"));
                }
                parts.push(c);
            }
        }
    }
    if parts.is_empty() {
        return Err(format!("{name:?}: empty path"));
    }
    Ok(parts.join("/"))
}

/// macOS archive metadata, not part of a release.
fn is_mac_metadata(path: &str) -> bool {
    path.split('/').next() == Some("__MACOSX") || path.rsplit('/').next().is_some_and(|f| f.starts_with("._"))
}

/// Collects entries, enforcing the limits and rejecting duplicates (ignoring case,
/// since Windows and macOS would put both in one file).
struct Collector {
    files: Vec<ArchiveFile>,
    seen: HashSet<String>,
    total: u64,
}

impl Collector {
    fn new() -> Self {
        Collector { files: Vec::new(), seen: HashSet::new(), total: 0 }
    }

    fn reserve(&mut self, size: u64) -> Result<(), String> {
        self.total = self.total.saturating_add(size);
        if self.total > MAX_TOTAL {
            return Err(format!("archive holds more than {MAX_TOTAL} bytes"));
        }
        Ok(())
    }

    fn push(&mut self, path: String, data: Vec<u8>, mode: Option<u32>) -> Result<(), String> {
        if self.files.len() >= MAX_ENTRIES {
            return Err(format!("archive has more than {MAX_ENTRIES} entries"));
        }
        if !self.seen.insert(path.to_lowercase()) {
            return Err(format!("archive has {path} twice"));
        }
        self.files.push(ArchiveFile { path, data, mode });
        Ok(())
    }
}

fn u16le(b: &[u8], o: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(o..o + 2)?.try_into().ok()?))
}

fn u32le(b: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(o..o + 4)?.try_into().ok()?))
}

fn crc32(data: &[u8]) -> u32 {
    let mut c = flate2::Crc::new();
    c.update(data);
    c.sum()
}

/// Read every file of a ZIP archive (stored or deflated entries).
pub fn read_zip(b: &[u8]) -> Result<Vec<ArchiveFile>, String> {
    const EOCD: u32 = 0x0605_4b50;
    const CDIR: u32 = 0x0201_4b50;
    const LOCAL: u32 = 0x0403_4b50;
    let bad = |what: &str| format!("damaged ZIP archive: {what}");
    if b.len() < 22 {
        return Err(bad("too short"));
    }
    // The end record is the last 22 bytes plus a comment of up to 64 KiB; it must
    // account for the archive's end exactly.
    let low = b.len().saturating_sub(22 + 0xffff);
    let eocd = (low..=b.len() - 22)
        .rev()
        .find(|&i| u32le(b, i) == Some(EOCD) && u16le(b, i + 20).is_some_and(|c| i + 22 + c as usize == b.len()))
        .ok_or_else(|| bad("no end of central directory"))?;
    let field16 = |o: usize| u16le(b, eocd + o).ok_or_else(|| bad("end record"));
    let field32 = |o: usize| u32le(b, eocd + o).ok_or_else(|| bad("end record"));
    let (disk, cd_disk, on_disk, count) = (field16(4)?, field16(6)?, field16(8)?, field16(10)?);
    let (cd_size, cd_off) = (field32(12)? as usize, field32(16)? as usize);
    if count == 0xffff || cd_size == 0xffff_ffff || cd_off == 0xffff_ffff {
        return Err("ZIP64 archives are not supported".into());
    }
    if disk != 0 || cd_disk != 0 || on_disk != count {
        return Err("multi-part ZIP archives are not supported".into());
    }
    if cd_off.checked_add(cd_size).is_none_or(|end| end > eocd) {
        return Err(bad("central directory out of bounds"));
    }
    let cd = &b[cd_off..cd_off + cd_size];
    let mut out = Collector::new();
    let mut p = 0usize;
    for _ in 0..count {
        let hdr = cd.get(p..p + 46).ok_or_else(|| bad("central directory cut short"))?;
        if u32le(hdr, 0) != Some(CDIR) {
            return Err(bad("bad central directory entry"));
        }
        let made_by = u16le(hdr, 4).unwrap_or(0);
        let flags = u16le(hdr, 8).unwrap_or(0);
        let method = u16le(hdr, 10).unwrap_or(0);
        let crc = u32le(hdr, 16).unwrap_or(0);
        let csize = u32le(hdr, 20).unwrap_or(0) as usize;
        let usize_ = u32le(hdr, 24).unwrap_or(0) as usize;
        let name_len = u16le(hdr, 28).unwrap_or(0) as usize;
        let extra_len = u16le(hdr, 30).unwrap_or(0) as usize;
        let comment_len = u16le(hdr, 32).unwrap_or(0) as usize;
        let ext_attr = u32le(hdr, 38).unwrap_or(0);
        let local = u32le(hdr, 42).unwrap_or(0) as usize;
        let raw_name = cd.get(p + 46..p + 46 + name_len).ok_or_else(|| bad("name cut short"))?;
        p += 46 + name_len + extra_len + comment_len;
        // UTF-8 when flagged or valid; otherwise CP437, close enough to Latin-1 for
        // the ASCII names releases use.
        let name = match std::str::from_utf8(raw_name) {
            Ok(s) => s.to_string(),
            Err(_) => raw_name.iter().map(|&c| c as char).collect(),
        };
        let unix_mode = (made_by >> 8 == 3).then_some(ext_attr >> 16).filter(|m| *m != 0);
        if name.ends_with('/') || name.ends_with('\\') || unix_mode.is_some_and(|m| m & 0o170000 == 0o040000) {
            continue; // a folder
        }
        if is_mac_metadata(&name.replace('\\', "/")) {
            continue;
        }
        if unix_mode.is_some_and(|m| m & 0o170000 == 0o120000) {
            return Err(format!("{name}: archive contains a symbolic link"));
        }
        if flags & 1 != 0 {
            return Err(format!("{name}: encrypted ZIP entry"));
        }
        let path = safe_path(&name)?;
        out.reserve(usize_ as u64)?;
        let lh = local.checked_add(30).and_then(|end| b.get(local..end)).ok_or_else(|| bad("local header out of bounds"))?;
        if u32le(lh, 0) != Some(LOCAL) {
            return Err(bad("bad local header"));
        }
        let start = local + 30 + u16le(lh, 26).unwrap_or(0) as usize + u16le(lh, 28).unwrap_or(0) as usize;
        let comp = b.get(start..start.saturating_add(csize)).filter(|c| c.len() == csize).ok_or_else(|| bad("entry data out of bounds"))?;
        let data = match method {
            0 => {
                if csize != usize_ {
                    return Err(bad("stored entry sizes differ"));
                }
                comp.to_vec()
            }
            8 => {
                let mut d = Vec::with_capacity(usize_.min(64 << 20));
                DeflateDecoder::new(comp)
                    .take(usize_ as u64 + 1)
                    .read_to_end(&mut d)
                    .map_err(|e| format!("{name}: cannot inflate: {e}"))?;
                if d.len() != usize_ {
                    return Err(format!("{name}: inflates to {} bytes, not the {usize_} the archive says", d.len()));
                }
                d
            }
            m => return Err(format!("{name}: unsupported ZIP compression method {m}")),
        };
        if crc32(&data) != crc {
            return Err(format!("{name}: CRC mismatch"));
        }
        out.push(path, data, unix_mode.map(|m| m & 0o7777))?;
    }
    Ok(out.files)
}

/// Decompress a gzip stream (several members are allowed) and read the tar inside.
pub fn read_tar_gz(b: &[u8]) -> Result<Vec<ArchiveFile>, String> {
    if b.len() < 2 || b[0] != 0x1f || b[1] != 0x8b {
        return Err("not a gzip file".into());
    }
    let mut tar = Vec::new();
    MultiGzDecoder::new(b)
        .take(MAX_TOTAL + (64 << 20) + 1)
        .read_to_end(&mut tar)
        .map_err(|e| format!("damaged gzip data: {e}"))?;
    if tar.len() as u64 > MAX_TOTAL + (64 << 20) {
        return Err(format!("archive holds more than {MAX_TOTAL} bytes"));
    }
    read_tar(&tar)
}

/// A NUL- (or space-) terminated header field as text.
fn field_str(f: &[u8]) -> String {
    let end = f.iter().position(|&c| c == 0).unwrap_or(f.len());
    String::from_utf8_lossy(&f[..end]).into_owned()
}

/// A numeric header field: octal digits, or GNU base-256 when the top bit is set.
fn field_num(f: &[u8]) -> Option<u64> {
    if f.first().is_some_and(|&c| c & 0x80 != 0) {
        if f[0] & 0x40 != 0 {
            return None; // negative
        }
        let mut v: u64 = (f[0] & 0x3f) as u64;
        for &c in &f[1..] {
            v = v.checked_mul(256)?.checked_add(c as u64)?;
        }
        return Some(v);
    }
    let s: Vec<u8> = f.iter().copied().skip_while(|&c| c == b' ' || c == 0).take_while(|&c| c != 0 && c != b' ').collect();
    if s.is_empty() {
        return Some(0);
    }
    let mut v: u64 = 0;
    for c in s {
        if !(b'0'..=b'7').contains(&c) {
            return None;
        }
        v = v.checked_mul(8)?.checked_add((c - b'0') as u64)?;
    }
    Some(v)
}

/// `path=` and `size=` records of a pax extended header.
fn pax_records(data: &[u8]) -> Result<(Option<String>, Option<u64>), String> {
    let mut path = None;
    let mut size = None;
    let mut rest = data;
    while !rest.is_empty() {
        let sp = rest.iter().position(|&c| c == b' ').ok_or("bad pax header")?;
        let len: usize = std::str::from_utf8(&rest[..sp]).ok().and_then(|s| s.parse().ok()).ok_or("bad pax header")?;
        if len <= sp + 1 || len > rest.len() {
            return Err("bad pax header".into());
        }
        let rec = &rest[sp + 1..len];
        let rec = rec.strip_suffix(b"\n").unwrap_or(rec);
        if let Some(eq) = rec.iter().position(|&c| c == b'=') {
            let (k, v) = (&rec[..eq], &rec[eq + 1..]);
            match k {
                b"path" => path = Some(String::from_utf8(v.to_vec()).map_err(|_| "pax path is not UTF-8")?),
                b"size" => size = Some(std::str::from_utf8(v).ok().and_then(|s| s.parse().ok()).ok_or("bad pax size")?),
                _ => {}
            }
        }
        rest = &rest[len..];
    }
    Ok((path, size))
}

/// Read every regular file of an (uncompressed) tar archive: ustar, GNU and pax
/// formats, including long names.
pub fn read_tar(b: &[u8]) -> Result<Vec<ArchiveFile>, String> {
    let mut out = Collector::new();
    let mut pos = 0usize;
    let mut long_name: Option<String> = None;
    let mut pax: (Option<String>, Option<u64>) = (None, None);
    loop {
        let Some(h) = b.get(pos..pos + 512) else {
            if pos == b.len() {
                break; // no end blocks: tolerated
            }
            return Err("tar archive cut short".into());
        };
        if h.iter().all(|&c| c == 0) {
            break; // end of archive
        }
        let want = field_num(&h[148..156]).ok_or("bad tar header checksum field")?;
        let sum: u64 = h.iter().enumerate().map(|(i, &c)| if (148..156).contains(&i) { 32 } else { c as u64 }).sum();
        let ssum: i64 = h.iter().enumerate().map(|(i, &c)| if (148..156).contains(&i) { 32 } else { c as i8 as i64 }).sum();
        if want != sum && want as i64 != ssum {
            return Err("damaged tar archive (header checksum)".into());
        }
        let kind = h[156];
        let size = match pax.1.take() {
            Some(s) => s,
            None => field_num(&h[124..136]).ok_or("bad tar size field")?,
        };
        let data_start = pos + 512;
        let data_end = data_start.checked_add(usize::try_from(size).map_err(|_| "tar entry too large")?).ok_or("tar entry too large")?;
        let data = b.get(data_start..data_end).ok_or("tar archive cut short")?;
        pos = data_start + data.len().div_ceil(512) * 512;
        let ustar = &h[257..263] == b"ustar\0";
        let mut name = field_str(&h[0..100]);
        if ustar && h[345] != 0 {
            name = format!("{}/{name}", field_str(&h[345..500]));
        }
        match kind {
            b'x' => {
                pax = pax_records(data)?;
                pax.0 = pax.0.filter(|p| !p.is_empty());
                continue;
            }
            b'g' => continue,
            b'L' => {
                long_name = Some(field_str(data));
                continue;
            }
            b'K' => continue,
            _ => {}
        }
        // Both kinds of long name apply to this entry only.
        let (pax_name, gnu_name) = (pax.0.take(), long_name.take());
        let name = pax_name.or(gnu_name).unwrap_or(name);
        match kind {
            // Old tar programs write a folder as a file entry whose name ends in '/'.
            b'0' | 0 | b'7' if name.ends_with('/') => continue,
            b'0' | 0 | b'7' => {}
            b'5' => continue,
            b'1' | b'2' => return Err(format!("{name}: archive contains a link")),
            b'3' | b'4' | b'6' => return Err(format!("{name}: archive contains a device or pipe")),
            k => return Err(format!("{name}: unsupported tar entry type {:?}", k as char)),
        }
        if is_mac_metadata(&name.replace('\\', "/")) {
            continue;
        }
        let path = safe_path(&name)?;
        out.reserve(size)?;
        let mode = field_num(&h[100..108]).map(|m| (m & 0o7777) as u32);
        out.push(path, data.to_vec(), mode)?;
    }
    Ok(out.files)
}

/// If every file sits under one top-level folder, remove that folder from the paths.
pub fn strip_single_root(mut files: Vec<ArchiveFile>) -> Vec<ArchiveFile> {
    let root = match files.first().and_then(|f| f.path.split_once('/')) {
        Some((r, _)) => r.to_string(),
        None => return files,
    };
    let prefix = format!("{root}/");
    if files.iter().all(|f| f.path.starts_with(&prefix)) {
        for f in &mut files {
            f.path.drain(..prefix.len());
        }
    }
    files
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safe_paths() {
        assert_eq!(safe_path("m2launch.exe").unwrap(), "m2launch.exe");
        assert_eq!(safe_path("./a//b/./c").unwrap(), "a/b/c");
        assert_eq!(safe_path("dir\\file.txt").unwrap(), "dir/file.txt");
        for bad in [
            "../evil",
            "a/../../b",
            "/etc/passwd",
            "\\\\server\\share\\x",
            "C:\\Windows\\x",
            "C:x",
            "file.txt:stream",
            "a/..",
            "",
            "./",
            "trailing.",
            "trailing ",
            "CON",
            "nul.txt",
            "Com1.log",
            "lpt9",
            "a\nb",
            "a\0b",
            "what?",
            "x*y",
        ] {
            assert!(safe_path(bad).is_err(), "{bad:?}");
        }
        assert!(safe_path("COM10").is_ok());
        assert!(safe_path("console.txt").is_ok());
        assert!(safe_path("..hidden").is_ok());
    }

    #[test]
    fn single_root_is_stripped() {
        let f = |p: &str| ArchiveFile { path: p.into(), data: vec![], mode: None };
        let out = strip_single_root(vec![f("pkg/a"), f("pkg/sub/b")]);
        assert_eq!(out.iter().map(|x| x.path.as_str()).collect::<Vec<_>>(), ["a", "sub/b"]);
        let out = strip_single_root(vec![f("pkg/a"), f("b")]);
        assert_eq!(out.iter().map(|x| x.path.as_str()).collect::<Vec<_>>(), ["pkg/a", "b"]);
        let out = strip_single_root(vec![f("pkg/a"), f("other/b")]);
        assert_eq!(out[0].path, "pkg/a");
        assert!(strip_single_root(vec![]).is_empty());
    }

    #[test]
    fn numbers() {
        assert_eq!(field_num(b"0000644\0"), Some(0o644));
        assert_eq!(field_num(b"   755 \0"), Some(0o755));
        assert_eq!(field_num(b"\0\0\0\0"), Some(0));
        assert_eq!(field_num(b"0000009\0"), None);
        assert_eq!(field_num(&[0x80, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0]), Some(256));
        assert_eq!(field_num(&[0xff, 0xff]), None);
        assert_eq!(field_num(&[0x80, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff]), None);
    }

    #[test]
    fn pax() {
        let rec = b"30 path=very/long/name/here.x\n11 size=42\n";
        assert_eq!(pax_records(rec).unwrap(), (Some("very/long/name/here.x".into()), Some(42)));
        assert!(pax_records(b"99 path=x\n").is_err());
        assert!(pax_records(b"x path\n").is_err());
        assert!(pax_records(b"2 x").is_err());
    }

    #[test]
    fn garbage_is_refused_not_panicking() {
        assert!(read_zip(b"").is_err());
        assert!(read_zip(&[0u8; 100]).is_err());
        assert!(read_tar_gz(b"\x1f\x8bgarbage").is_err());
        assert!(read_tar_gz(b"PK\x03\x04").is_err());
        // A tar header full of 0xff fails its checksum.
        assert!(read_tar(&[0xffu8; 1024]).is_err());
        // An empty tar (just end blocks) is fine and empty.
        assert!(read_tar(&[0u8; 1024]).unwrap().is_empty());
        // Random bytes never panic.
        let mut x: u32 = 12345;
        for len in [22usize, 50, 600, 2000] {
            let v: Vec<u8> = (0..len)
                .map(|_| {
                    x = x.wrapping_mul(1_103_515_245).wrapping_add(12345);
                    (x >> 16) as u8
                })
                .collect();
            let _ = read_zip(&v);
            let _ = read_tar(&v);
        }
    }
}
