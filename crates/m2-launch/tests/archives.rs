//! The archive readers on their own: tar flavours, ZIP details, and damaged input.

mod common;

use common::*;
use m2_launch::archive::{read_tar, read_tar_gz, read_zip, strip_single_root, ArchiveFile};

fn paths(files: &[ArchiveFile]) -> Vec<&str> {
    files.iter().map(|f| f.path.as_str()).collect()
}

#[test]
fn tar_long_names_modes_and_folders() {
    let deep = format!("m2native/{}/{}/file.txt", "a".repeat(80), "b".repeat(80));
    let mut gnu = TarEntry::file(&format!("gnu/{}", "g".repeat(150)), b"gnu", 0o644);
    gnu.long = TarName::Gnu;
    let mut pax = TarEntry::file(&format!("pax/{}", "p".repeat(200)), b"pax", 0o600);
    pax.long = TarName::Pax;
    let tar = tar_entries(&[
        TarEntry::dir("m2native/"),
        TarEntry::file("m2native/m2launch", b"\x7fELF", 0o755),
        TarEntry::file(&deep, b"deep", 0o644),
        gnu,
        TarEntry::file("after-gnu", b"plain", 0o644),
        pax,
        TarEntry::file("after-pax", b"plain", 0o644),
    ]);
    let files = read_tar(&tar).unwrap();
    assert_eq!(
        paths(&files),
        ["m2native/m2launch", deep.as_str(), &format!("gnu/{}", "g".repeat(150)), "after-gnu", &format!("pax/{}", "p".repeat(200)), "after-pax"]
    );
    assert_eq!(files[0].mode, Some(0o755));
    assert_eq!(files[4].mode, Some(0o600));
    assert_eq!(files[2].data, b"gnu");
    // Compressed, in several gzip members, without the end blocks.
    let mut two = gzip(&tar[..512 * 4]);
    two.extend(gzip(&tar[512 * 4..tar.len() - 1024]));
    assert_eq!(read_tar_gz(&two).unwrap(), files);
}

#[test]
fn old_style_tar_folders_are_folders() {
    // Old tar programs store a folder as a file entry whose name ends in '/'; taking
    // it for an empty file would also keep the top folder from being stripped.
    let mut v7 = TarEntry::dir("m2native/");
    v7.kind = 0;
    let mut regular = TarEntry::dir("m2native/docs/");
    regular.kind = b'0';
    let tar = tar_entries(&[v7, regular, TarEntry::file("m2native/m2launch", b"\x7fELF", 0o755), TarEntry::file("m2native/docs/a.txt", b"a", 0o644)]);
    let files = read_tar(&tar).unwrap();
    assert_eq!(paths(&files), ["m2native/m2launch", "m2native/docs/a.txt"]);
    assert_eq!(paths(&strip_single_root(files)), ["m2launch", "docs/a.txt"]);
}

#[test]
fn single_root_is_only_stripped_when_everything_is_under_it() {
    let f = |p: &str| ArchiveFile { path: p.into(), data: Vec::new(), mode: None };
    assert_eq!(paths(&strip_single_root(vec![f("r/a"), f("r/b/c")])), ["a", "b/c"]);
    assert_eq!(paths(&strip_single_root(vec![f("r/a"), f("s/b")])), ["r/a", "s/b"]);
    assert_eq!(paths(&strip_single_root(vec![f("r/a"), f("b")])), ["r/a", "b"]);
    assert_eq!(paths(&strip_single_root(vec![f("a")])), ["a"]);
}

#[test]
fn zip_stored_deflated_unix_modes_and_folders() {
    let zip = zip_entries(&[
        ZipEntry::new("dir/", b"").stored(),
        ZipEntry::new("dir/stored.txt", b"stored").stored(),
        ZipEntry::new("dir/deflated.txt", vec![b'z'; 100_000]),
        ZipEntry::new("tool", b"\x7fELF").mode(0o100755),
        ZipEntry::new("empty", b""),
    ]);
    let files = read_zip(&zip).unwrap();
    assert_eq!(paths(&files), ["dir/stored.txt", "dir/deflated.txt", "tool", "empty"]);
    assert_eq!(files[1].data.len(), 100_000);
    assert_eq!(files[2].mode, Some(0o755));
    assert_eq!(files[0].mode, None);
    // A comment after the end record is fine when its length says so.
    let mut commented = zip.clone();
    let n = commented.len();
    commented[n - 2..].copy_from_slice(&5u16.to_le_bytes());
    commented.extend_from_slice(b"hello");
    assert_eq!(read_zip(&commented).unwrap(), files);
    // Trailing bytes the end record doesn't account for are not.
    let mut trailing = zip.clone();
    trailing.extend_from_slice(b"junk");
    assert!(read_zip(&trailing).is_err());
    // An empty archive is just empty.
    assert!(read_zip(&zip_entries(&[])).unwrap().is_empty());
}

/// A small deterministic random number generator.
struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        self.0 >> 33
    }
}

#[test]
fn damaged_archives_never_panic() {
    let files = release_files("1.2.3", WIN);
    let zip = pack(WIN, &files, None);
    let tar = tar_entries(&files.iter().map(|(n, d)| TarEntry::file(n, d, 0o644)).collect::<Vec<_>>());
    let tgz = gzip(&tar);
    let mut rng = Lcg(0x5eed);
    for round in 0..3000 {
        for (kind, base) in [("zip", &zip), ("tar", &tar), ("tgz", &tgz)] {
            let mut b = base.clone();
            match rng.next() % 4 {
                0 => {
                    let n = (rng.next() % 8 + 1) as usize;
                    for _ in 0..n {
                        let i = (rng.next() as usize) % b.len();
                        b[i] = rng.next() as u8;
                    }
                }
                1 => b.truncate((rng.next() as usize) % b.len()),
                2 => {
                    // Large numbers in a likely size or offset field.
                    let i = (rng.next() as usize) % b.len().saturating_sub(4).max(1);
                    b[i..i + 4].copy_from_slice(&[0xff, 0xff, 0xff, 0x7f]);
                }
                _ => {
                    let i = (rng.next() as usize) % b.len();
                    let extra: Vec<u8> = (0..rng.next() % 64).map(|_| rng.next() as u8).collect();
                    b.splice(i..i, extra);
                }
            }
            // Ok or Err are both fine; panics and runaway allocations are not.
            let r = match kind {
                "zip" => read_zip(&b),
                "tar" => read_tar(&b),
                _ => read_tar_gz(&b),
            };
            if let Ok(files) = r {
                let total: usize = files.iter().map(|f| f.data.len()).sum();
                assert!(total <= 1 << 30, "round {round} {kind}");
            }
        }
    }
}

#[test]
fn huge_declared_sizes_are_refused_without_allocating() {
    // A ZIP entry claiming 4 GiB that is really tiny.
    let mut e = ZipEntry::new("x", vec![0u8; 1000]);
    e.size = Some(u32::MAX - 1);
    assert!(read_zip(&zip_entries(&[e])).is_err());
    // Tar headers claiming enormous sizes (octal and base-256), checksums intact.
    for size in [&b"77777777777\0"[..], &[0x80, 0, 0, 0, 0x7f, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff][..]] {
        let mut tar = tar_entries(&[TarEntry::file("x", b"tiny", 0o644)]);
        tar[124..136].copy_from_slice(size);
        tar[148..156].copy_from_slice(b"        ");
        let sum: u32 = tar[..512].iter().map(|&b| b as u32).sum();
        tar[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
        let err = read_tar(&tar).unwrap_err();
        assert!(err.contains("cut short") || err.contains("too large"), "{err}");
    }
    // Gzip that inflates far beyond what a release could be is cut off.
    let bomb = gzip(&vec![0u8; 64 << 20]);
    assert!(bomb.len() < 1 << 20);
    assert!(read_tar_gz(&bomb).is_ok_and(|f| f.is_empty()), "zeros are just the end of a tar");
}
