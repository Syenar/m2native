//! The whole update: a fake GitHub (release list and assets), archives built here,
//! installs in temporary folders.

mod common;

use std::fs;
use std::path::Path;
use std::process::Stdio;
use std::time::{Duration, Instant};

use common::*;
use m2_launch::http::Fetch;
use m2_launch::update::{self, Release, Version};

const OLD: &str = "100.0.0";
const NEW: &str = "100.1.0";
const TAG: &str = "v100.1.0";

fn v(s: &str) -> Version {
    Version::parse(s).unwrap()
}

fn quiet(_: &str) {}

/// The install without the updater's own status and lock files.
fn install_state(dir: &Path) -> Vec<(String, Vec<u8>)> {
    snapshot(dir).into_iter().filter(|(n, _)| n != update::STATUS_FILE && n != ".m2native-update.lock").collect()
}

/// Nothing of a finished or failed update is left behind.
fn assert_tidy(dir: &Path) {
    for (n, _) in snapshot(dir) {
        assert!(!n.ends_with(".old") && !n.starts_with(".m2native-update/") && n != ".m2native-update.journal", "{n} left in {}", dir.display());
    }
}

fn release_for(fetch: &FakeFetch, target: &str) -> Release {
    update::check_with(fetch, &v(OLD), true, target).unwrap().release.expect("an update")
}

/// The release files with `extra` added (and listed in the manifest).
fn release_with(target: &str, version: &str, extra: &[(&str, &[u8])]) -> Vec<(String, Vec<u8>)> {
    let mut files = release_files(version, target);
    files.pop();
    for (n, d) in extra {
        files.push((n.to_string(), d.to_vec()));
    }
    let names: Vec<String> = files.iter().map(|f| f.0.clone()).collect();
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    files.push((update::MANIFEST.to_string(), manifest_text(version, target, &refs).into_bytes()));
    files
}

/// Replace one file of a release.
fn with_file(mut files: Vec<(String, Vec<u8>)>, name: &str, data: &[u8]) -> Vec<(String, Vec<u8>)> {
    let f = files.iter_mut().find(|f| f.0 == name).unwrap_or_else(|| panic!("no {name}"));
    f.1 = data.to_vec();
    files
}

/// Install `OLD`, offer `NEW` built from `files`, and try to update. Returns the error
/// text; asserts the install was left exactly as it was.
fn refused(name: &str, target: &str, archive: Vec<u8>) -> String {
    let d = TempDir::new(name);
    make_install(&d, OLD, target);
    let before = install_state(d.path());
    let gh = github(TAG, target, &archive, true, None);
    let err = update::run_once(&gh, true, d.path(), target, &quiet).unwrap_err();
    assert_eq!(install_state(d.path()), before, "{name}: the install changed");
    assert_tidy(d.path());
    let status = update::read_status(d.path()).unwrap();
    assert!(status.contains("failed"), "{status}");
    format!("{err:#}")
}

#[test]
fn zip_update_with_asset_digest() {
    let t = WIN;
    let d = TempDir::new("zip-digest");
    make_install(&d, OLD, t);
    d.file("notes.txt", "my notes");
    d.file("m2native.ini", "room=MINE\n");
    let files = release_with(t, NEW, &[("m2relay.exe", &fake_program(t, NEW)), ("docs/guide.md", b"guide")]);
    let archive = pack(t, &files, None);
    let gh = github(TAG, t, &archive, true, None);
    let got = update::run_once(&gh, true, d.path(), t, &|m: &str| eprintln!("{m}")).unwrap();
    assert_eq!(got.as_deref(), Some(NEW));
    for (n, data) in &files {
        assert_eq!(&fs::read(d.join(n)).unwrap(), data, "{n}");
    }
    assert_eq!(fs::read_to_string(d.join("notes.txt")).unwrap(), "my notes");
    assert_eq!(fs::read_to_string(d.join("m2native.ini")).unwrap(), "room=MINE\n");
    assert_eq!(update::installed_version(d.path(), t), Some(v(NEW)));
    assert_tidy(d.path());
    let status = update::read_status(d.path()).unwrap();
    assert!(status.contains(&format!("updated m2native {OLD} to {NEW}")) && status.contains("UTC"), "{status}");
    // The digest made SHA256SUMS unnecessary.
    assert_eq!(gh.requests(), [update::RELEASES_URL.to_string(), asset_url(TAG, &update::asset_name(t))]);
    assert_eq!(gh.limit_for(&asset_url(TAG, &update::asset_name(t))), Some(update::MAX_ARCHIVE));
    // Up to date now.
    assert_eq!(update::run_once(&gh, true, d.path(), t, &quiet).unwrap(), None);
    assert!(update::read_status(d.path()).unwrap().contains("up to date"));
}

#[test]
fn tar_gz_update_with_sha256sums() {
    let t = LINUX;
    let d = TempDir::new("targz-sums");
    make_install(&d, OLD, t);
    let files = release_files(NEW, t);
    let archive = pack(t, &files, None);
    let sums = format!(
        "{}  m2native-x86_64-pc-windows-msvc.zip\n{}  {}\n",
        "0".repeat(64),
        update::sha256_hex(&archive),
        update::asset_name(t)
    );
    let gh = github(TAG, t, &archive, false, Some(sums));
    assert_eq!(update::run_once(&gh, true, d.path(), t, &quiet).unwrap().as_deref(), Some(NEW));
    assert!(gh.requested(&asset_url(TAG, update::SUMS_ASSET)));
    for (n, data) in &files {
        assert_eq!(&fs::read(d.join(n)).unwrap(), data, "{n}");
    }
    assert_tidy(d.path());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = |n: &str| fs::metadata(d.join(n)).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode("m2launch"), 0o755);
        assert_eq!(mode("m2tool"), 0o755);
        assert_eq!(mode("README.md"), 0o644);
    }
}

#[test]
fn archives_with_one_top_folder_are_accepted() {
    for t in [WIN, LINUX, MAC_ARM] {
        let d = TempDir::new("top-folder");
        make_install(&d, OLD, t);
        let files = release_files(NEW, t);
        let archive = pack(t, &files, Some(&format!("m2native-{NEW}-{t}")));
        let gh = github(TAG, t, &archive, true, None);
        assert_eq!(update::run_once(&gh, true, d.path(), t, &quiet).unwrap().as_deref(), Some(NEW), "{t}");
        assert_eq!(fs::read(d.join(&exe("m2launch", t))).unwrap(), fake_program(t, NEW));
        assert!(!d.join(&format!("m2native-{NEW}-{t}")).exists());
    }
}

#[test]
fn damaged_download_is_refused() {
    let t = WIN;
    let d = TempDir::new("damaged");
    make_install(&d, OLD, t);
    let before = install_state(d.path());
    let archive = pack(t, &release_files(NEW, t), None);
    let mut served = archive.clone();
    let mid = served.len() / 2;
    served[mid] ^= 0x55;
    let gh = github(TAG, t, &archive, true, None);
    gh.route(&asset_url(TAG, &update::asset_name(t)), 200, &served);
    let err = format!("{:#}", update::run_once(&gh, true, d.path(), t, &quiet).unwrap_err());
    assert!(err.contains("damaged") && err.contains(&update::sha256_hex(&served)), "{err}");
    assert_eq!(install_state(d.path()), before);
    assert_tidy(d.path());
    assert!(update::read_status(d.path()).unwrap().contains(&format!("update to {TAG} failed")));
}

#[test]
fn missing_or_unusable_checksums_are_refused() {
    let t = LINUX;
    let archive = pack(t, &release_files(NEW, t), None);
    let asset = update::asset_name(t);
    // No digest and no SHA256SUMS: refused before downloading anything.
    let d = TempDir::new("no-sum");
    make_install(&d, OLD, t);
    let gh = github(TAG, t, &archive, false, None);
    let err = format!("{:#}", update::run_once(&gh, true, d.path(), t, &quiet).unwrap_err());
    assert!(err.contains("no checksum") && err.contains("refusing"), "{err}");
    assert!(!gh.requested(&asset_url(TAG, &asset)));
    // SHA256SUMS without our archive.
    let gh = github(TAG, t, &archive, false, Some(format!("{}  m2native-other.tar.gz\n", update::sha256_hex(&archive))));
    let err = format!("{:#}", update::run_once(&gh, true, d.path(), t, &quiet).unwrap_err());
    assert!(err.contains("has no checksum for"), "{err}");
    assert!(!gh.requested(&asset_url(TAG, &asset)));
    // SHA256SUMS that can't be downloaded.
    let gh = github(TAG, t, &archive, false, Some(String::new()));
    gh.route(&asset_url(TAG, update::SUMS_ASSET), 404, "gone");
    let err = format!("{:#}", update::run_once(&gh, true, d.path(), t, &quiet).unwrap_err());
    assert!(err.contains("HTTP 404"), "{err}");
    // SHA256SUMS with a wrong checksum.
    let gh = github(TAG, t, &archive, false, Some(format!("{}  {asset}\n", "1".repeat(64))));
    let err = format!("{:#}", update::run_once(&gh, true, d.path(), t, &quiet).unwrap_err());
    assert!(err.contains("damaged"), "{err}");
    assert_eq!(update::installed_version(d.path(), t), Some(v(OLD)));
    assert_tidy(d.path());
}

#[test]
fn archive_for_another_target_or_version_is_refused() {
    let t = WIN;
    // The manifest inside says Linux.
    let files = with_file(release_files(NEW, t), update::MANIFEST, manifest_text(NEW, LINUX, &["m2launch.exe"]).as_bytes());
    let err = refused("other-target", t, pack(t, &files, None));
    assert!(err.contains(&format!("is for {LINUX}")), "{err}");
    // The manifest inside says another version.
    let files = with_file(release_files(NEW, t), update::MANIFEST, manifest_text("100.2.0", t, &["m2launch.exe"]).as_bytes());
    let err = refused("other-version", t, pack(t, &files, None));
    assert!(err.contains("says it is version 100.2.0"), "{err}");
    // No manifest at all.
    let mut files = release_files(NEW, t);
    files.pop();
    let err = refused("no-manifest", t, pack(t, &files, None));
    assert!(err.contains(&format!("has no {}", update::MANIFEST)), "{err}");
    // A tar.gz where a zip belongs.
    let err = refused("wrong-format", t, pack(LINUX, &release_files(NEW, t), None));
    assert!(err.contains("ZIP"), "{err}");
}

#[test]
fn launcher_is_checked() {
    let t = WIN;
    let cases: [(&str, Vec<u8>, &str); 5] = [
        ("no-marker", fake_program(t, NEW).into_iter().filter(|&b| b != b'/').collect(), "marker"),
        ("old-marker", fake_program(t, OLD), "marker"),
        ("longer-version", fake_program(t, &format!("{NEW}0")), "marker"),
        ("elf-in-zip", fake_program(LINUX, NEW), "not a Windows program"),
        ("arm-exe", fake_program("aarch64-pc-windows-msvc", NEW), "machine type"),
    ];
    for (name, launcher, want) in cases {
        let files = with_file(release_files(NEW, t), "m2launch.exe", &launcher);
        let err = refused(name, t, pack(t, &files, None));
        assert!(err.contains(want) && err.contains("m2launch.exe"), "{name}: {err}");
    }
    // Same for the other platforms.
    for (t, other) in [(LINUX, MAC_X86), (MAC_ARM, MAC_X86), (MAC_X86, LINUX)] {
        let files = with_file(release_files(NEW, t), "m2launch", &fake_program(other, NEW));
        let err = refused("other-arch", t, pack(t, &files, None));
        assert!(err.contains("m2launch"), "{t}: {err}");
    }
    // The manifest must list the launcher.
    let files = with_file(release_files(NEW, t), update::MANIFEST, manifest_text(NEW, t, &["m2tool.exe"]).as_bytes());
    let err = refused("unlisted-launcher", t, pack(t, &files, None));
    assert!(err.contains("does not list m2launch.exe"), "{err}");
}

#[test]
fn manifest_problems_are_refused() {
    let t = LINUX;
    let names = ["m2launch", "m2tool", "m2view", "README.md", "LICENSE"];
    let case = |name: &str, manifest: String, want: &str| {
        let files = with_file(release_files(NEW, t), update::MANIFEST, manifest.as_bytes());
        let err = refused(name, t, pack(t, &files, None));
        assert!(err.contains(want), "{name}: {err}");
    };
    let mut listed = names.to_vec();
    listed.push("m2relay");
    case("missing-file", manifest_text(NEW, t, &listed), "lists m2relay, but");
    for bad in ["m2native.ini", "m2native-update.txt", ".m2native-update/x", "m2launch.old", ".m2native-update.journal"] {
        let mut listed = names.to_vec();
        listed.push(bad);
        let files = release_with(t, NEW, &[(bad, b"x")]);
        let files = with_file(files, update::MANIFEST, manifest_text(NEW, t, &listed).as_bytes());
        let err = refused("reserved", t, pack(t, &files, None));
        assert!(err.contains("must not replace"), "{bad}: {err}");
    }
    let mut listed = names.to_vec();
    listed.push("../escape");
    case("traversal", manifest_text(NEW, t, &listed), "'..'");
    case("garbage", "this is not a manifest".into(), "not \"m2native");
}

#[test]
fn unsafe_archive_entries_are_refused() {
    let w = WIN;
    let base: Vec<(String, Vec<u8>)> = release_files(NEW, w);
    let zip_with = |extra: ZipEntry| {
        let mut e: Vec<ZipEntry> = base.iter().map(|(n, d)| ZipEntry::new(n, d)).collect();
        e.push(extra);
        zip_entries(&e)
    };
    for (name, entry, want) in [
        ("zip-dotdot", ZipEntry::new("../evil.txt", b"x"), "'..'"),
        ("zip-backslash", ZipEntry::new("docs\\..\\..\\evil.txt", b"x"), "'..'"),
        ("zip-absolute", ZipEntry::new("/evil.txt", b"x"), "absolute"),
        ("zip-drive", ZipEntry::new("C:/evil.txt", b"x"), "not allowed"),
        ("zip-device", ZipEntry::new("docs/CON.txt", b"x"), "device"),
        ("zip-symlink", ZipEntry::new("link", b"/etc/passwd").stored().mode(0o120777), "symbolic link"),
        ("zip-duplicate", ZipEntry::new("M2LAUNCH.EXE", b"x"), "twice"),
    ] {
        let err = refused(name, w, zip_with(entry));
        assert!(err.contains(want), "{name}: {err}");
    }
    let mut bad_crc = ZipEntry::new("extra.txt", b"hello");
    bad_crc.crc = Some(1);
    assert!(refused("zip-crc", w, zip_with(bad_crc)).contains("CRC"));
    let mut bad_size = ZipEntry::new("extra.txt", vec![b'a'; 10_000]);
    bad_size.size = Some(100);
    assert!(refused("zip-size", w, zip_with(bad_size)).contains("inflates to"));
    let mut encrypted = ZipEntry::new("extra.txt", b"x").stored();
    encrypted.flags = 1;
    assert!(refused("zip-encrypted", w, zip_with(encrypted)).contains("encrypted"));
    let mut truncated = zip_with(ZipEntry::new("extra.txt", b"x"));
    truncated.truncate(truncated.len() - 10);
    assert!(refused("zip-truncated", w, truncated).contains("damaged ZIP"));

    let l = LINUX;
    let tar_with = |extra: TarEntry| {
        let mut e: Vec<TarEntry> = release_files(NEW, l).iter().map(|(n, d)| TarEntry::file(n, d, 0o755)).collect();
        e.push(extra);
        tar_gz(&e)
    };
    let mut pax = TarEntry::file("../../evil", b"x", 0o644);
    pax.long = TarName::Pax;
    let mut gnu = TarEntry::file(&format!("{}/../../evil", "d".repeat(120)), b"x", 0o644);
    gnu.long = TarName::Gnu;
    let mut hard = TarEntry::symlink("hard", "m2launch");
    hard.kind = b'1';
    let mut fifo = TarEntry::file("fifo", b"", 0o644);
    fifo.kind = b'6';
    for (name, entry, want) in [
        ("tar-dotdot", TarEntry::file("../evil", b"x", 0o644), "'..'"),
        ("tar-absolute", TarEntry::file("/tmp/evil", b"x", 0o644), "absolute"),
        ("tar-pax-path", pax, "'..'"),
        ("tar-gnu-long", gnu, "'..'"),
        ("tar-symlink", TarEntry::symlink("lib", "/etc"), "link"),
        ("tar-hardlink", hard, "link"),
        ("tar-fifo", fifo, "device or pipe"),
        ("tar-duplicate", TarEntry::file("./m2launch", b"x", 0o755), "twice"),
    ] {
        let err = refused(name, l, tar_with(entry));
        assert!(err.contains(want), "{name}: {err}");
    }
    let mut damaged = tar_entries(&[TarEntry::file("m2launch", fake_program(l, NEW), 0o755)]);
    damaged[10] ^= 1; // name byte: header checksum no longer matches
    assert!(refused("tar-checksum", l, gzip(&damaged)).contains("checksum"));
    assert!(refused("not-gzip", l, b"PK\x03\x04 not a tarball".to_vec()).contains("gzip"));
    // Nothing escaped into the parent folder.
    assert!(!std::env::temp_dir().join("evil.txt").exists() && !std::env::temp_dir().join("evil").exists());
}

#[test]
fn macos_metadata_and_unlisted_files_are_not_installed() {
    let t = WIN;
    let d = TempDir::new("metadata");
    make_install(&d, OLD, t);
    let mut entries: Vec<ZipEntry> = release_files(NEW, t).iter().map(|(n, data)| ZipEntry::new(n, data)).collect();
    entries.push(ZipEntry::new("__MACOSX/._m2launch.exe", b"apple double"));
    entries.push(ZipEntry::new("._README.md", b"apple double"));
    entries.push(ZipEntry::new("unlisted.txt", b"not in the manifest"));
    entries.push(ZipEntry::new("emptydir/", b"").stored());
    let archive = zip_entries(&entries);
    let gh = github(TAG, t, &archive, true, None);
    assert_eq!(update::run_once(&gh, true, d.path(), t, &quiet).unwrap().as_deref(), Some(NEW));
    for n in ["unlisted.txt", "__MACOSX", "._README.md", "emptydir"] {
        assert!(!d.join(n).exists(), "{n}");
    }
}

#[test]
fn only_release_installs_are_touched() {
    let t = LINUX;
    let archive = pack(t, &release_files(NEW, t), None);
    // Programs but no manifest: a build folder, say.
    let d = TempDir::new("not-release");
    for (n, data) in release_files(OLD, t).into_iter().filter(|(n, _)| n != update::MANIFEST) {
        d.file(&n, data);
    }
    let before = snapshot(d.path());
    let gh = github(TAG, t, &archive, true, None);
    let err = format!("{:#}", update::apply_for(&gh, &release_for(&gh, t), d.path(), t).unwrap_err());
    assert!(err.contains("not a release install; leaving it alone"), "{err}");
    let gh = github(TAG, t, &archive, true, None);
    assert!(update::run_once(&gh, true, d.path(), t, &quiet).is_err());
    assert!(gh.requests().is_empty(), "nothing is even checked");
    assert_eq!(snapshot(d.path()), before, "not even a status or lock file");
    // A release install for another platform.
    let d = TempDir::new("other-platform");
    make_install(&d, OLD, MAC_ARM);
    let before = snapshot(d.path());
    let gh = github(TAG, t, &archive, true, None);
    let err = format!("{:#}", update::apply_for(&gh, &release_for(&gh, t), d.path(), t).unwrap_err());
    assert!(err.contains(&format!("is for {MAC_ARM}")), "{err}");
    assert!(update::run_once(&gh, true, d.path(), t, &quiet).is_err());
    assert_eq!(snapshot(d.path()), before);
    assert!(update::cleanup_dir(d.path(), t).is_empty());
    // A damaged manifest.
    let d = TempDir::new("bad-manifest");
    make_install(&d, OLD, t);
    d.file(update::MANIFEST, "m2native ???\n");
    let err = format!("{:#}", update::apply_for(&gh, &release_for(&gh, t), d.path(), t).unwrap_err());
    assert!(err.contains("not a release install"), "{err}");
}

#[test]
fn same_or_older_release_is_not_installed() {
    let t = LINUX;
    let d = TempDir::new("not-newer");
    make_install(&d, NEW, t);
    let archive = pack(t, &release_files(NEW, t), None);
    let gh = github(TAG, t, &archive, true, None);
    let err = format!("{:#}", update::apply_for(&gh, &release_for(&gh, t), d.path(), t).unwrap_err());
    assert!(err.contains("is not newer"), "{err}");
    assert_eq!(update::run_once(&gh, true, d.path(), t, &quiet).unwrap(), None);
    // A release for another target's asset name is refused too.
    let d = TempDir::new("asset-name");
    make_install(&d, OLD, t);
    let mut rel = release_for(&gh, t);
    rel.asset = update::asset_name(WIN);
    assert!(format!("{:#}", update::apply_for(&gh, &rel, d.path(), t).unwrap_err()).contains("not the archive for"));
}

#[test]
fn size_limits() {
    let t = LINUX;
    let archive = pack(t, &release_files(NEW, t), None);
    let asset = update::asset_name(t);
    let d = TempDir::new("sizes");
    make_install(&d, OLD, t);
    // Announced as too large: not downloaded.
    let gh = github(TAG, t, &archive, true, None);
    let mut rel = release_for(&gh, t);
    rel.size = Some(update::MAX_ARCHIVE as u64 + 1);
    let err = format!("{:#}", update::apply_for(&gh, &rel, d.path(), t).unwrap_err());
    assert!(err.contains("larger than"), "{err}");
    assert!(!gh.requested(&asset_url(TAG, &asset)));
    // Shorter than announced.
    let gh = github(TAG, t, &archive, true, None);
    gh.route(&asset_url(TAG, &asset), 200, &archive[..archive.len() - 1]);
    let err = format!("{:#}", update::run_once(&gh, true, d.path(), t, &quiet).unwrap_err());
    assert!(err.contains("cut short"), "{err}");
    // Larger than any release may be: the fetcher stops at the limit it is given.
    let gh = github(TAG, t, &archive, true, None);
    gh.fail(&asset_url(TAG, &asset), &format!("download is larger than {} bytes", update::MAX_ARCHIVE));
    let mut rel = release_for(&gh, t);
    rel.size = None;
    let err = format!("{:#}", update::apply_for(&gh, &rel, d.path(), t).unwrap_err());
    assert!(err.contains("larger than"), "{err}");
    assert_eq!(gh.limit_for(&asset_url(TAG, &asset)), Some(update::MAX_ARCHIVE));
    // A download answered with an error page.
    let gh = github(TAG, t, &archive, true, None);
    gh.route(&asset_url(TAG, &asset), 503, "busy");
    let err = format!("{:#}", update::run_once(&gh, true, d.path(), t, &quiet).unwrap_err());
    assert!(err.contains("HTTP 503"), "{err}");
    assert_eq!(update::installed_version(d.path(), t), Some(v(OLD)));
    assert_tidy(d.path());
}

#[test]
fn failed_swap_is_rolled_back() {
    for t in [WIN, LINUX] {
        let d = TempDir::new("rollback");
        make_install(&d, OLD, t);
        // A file where the new release needs a folder: the swap fails after the
        // programs were already replaced.
        d.file("docs", "in the way");
        let before = install_state(d.path());
        let files = release_with(t, NEW, &[("docs/guide.md", b"guide")]);
        let gh = github(TAG, t, &pack(t, &files, None), true, None);
        let err = format!("{:#}", update::run_once(&gh, true, d.path(), t, &quiet).unwrap_err());
        assert!(err.contains("rolled back"), "{err}");
        assert_eq!(install_state(d.path()), before, "{t}");
        assert_tidy(d.path());
        assert!(update::read_status(d.path()).unwrap().contains("failed"));
        // Out of the way, the same update works.
        fs::remove_file(d.join("docs")).unwrap();
        assert_eq!(update::run_once(&gh, true, d.path(), t, &quiet).unwrap().as_deref(), Some(NEW));
        assert_eq!(fs::read(d.join("docs/guide.md")).unwrap(), b"guide");
    }
}

#[cfg(windows)]
#[test]
fn file_held_open_rolls_back() {
    use std::os::windows::fs::OpenOptionsExt;
    let t = WIN;
    let d = TempDir::new("held-open");
    make_install(&d, OLD, t);
    let before = install_state(d.path());
    let gh = github(TAG, t, &pack(t, &release_files(NEW, t), None), true, None);
    // README.md comes after the programs; something holds it without sharing.
    let held = fs::OpenOptions::new().read(true).share_mode(0).open(d.join("README.md")).unwrap();
    let err = format!("{:#}", update::run_once(&gh, true, d.path(), t, &quiet).unwrap_err());
    drop(held);
    assert!(err.contains("rolled back") && err.contains("README.md"), "{err}");
    assert_eq!(install_state(d.path()), before);
    assert_tidy(d.path());
}

/// Run by `running_program_is_replaced` in a copy of this test program: wait until the
/// file named by `M2LAUNCH_TEST_STOP` appears.
#[test]
#[ignore]
fn helper_wait_for_stop_file() {
    let Some(stop) = std::env::var_os("M2LAUNCH_TEST_STOP") else { return };
    let start = Instant::now();
    while !Path::new(&stop).exists() && start.elapsed() < Duration::from_secs(60) {
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn running_program_is_replaced() {
    let t = if cfg!(windows) { WIN } else { LINUX };
    let d = TempDir::new("running");
    let ctl = TempDir::new("running-ctl");
    make_install(&d, OLD, t);
    let launcher = d.join(&exe("m2launch", t));
    // The old m2launch is a copy of this test program, running.
    fs::copy(std::env::current_exe().unwrap(), &launcher).unwrap();
    let stop = ctl.join("stop");
    let mut child = spawn_retrying(|| {
        quiet_command(&launcher)
            .args(["--ignored", "--exact", "helper_wait_for_stop_file", "--test-threads=1"])
            .env("M2LAUNCH_TEST_STOP", &stop)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
    });
    std::thread::sleep(Duration::from_millis(500));
    let running = child.try_wait().unwrap().is_none();
    let gh = github(TAG, t, &pack(t, &release_files(NEW, t), None), true, None);
    let result = update::apply_for(&gh, &release_for(&gh, t), d.path(), t);
    fs::write(&stop, b"").unwrap();
    let status = child.wait().unwrap();
    assert!(running, "the helper exited early: {status:?}");
    assert_eq!(result.unwrap(), NEW);
    assert!(status.success(), "{status:?}");
    assert_eq!(fs::read(&launcher).unwrap(), fake_program(t, NEW));
    let old = d.join(&format!("{}.old", exe("m2launch", t)));
    if cfg!(windows) {
        assert!(old.exists(), "a running program's old copy can't be deleted on Windows");
    }
    // At the next start the old copy goes (the image may take a moment to unlock).
    let start = Instant::now();
    while old.exists() && start.elapsed() < Duration::from_secs(10) {
        update::cleanup_dir(d.path(), t);
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(!old.exists());
    assert_tidy(d.path());
}

#[test]
fn second_updater_is_refused() {
    let t = LINUX;
    let d = TempDir::new("locked");
    make_install(&d, OLD, t);
    let gh = github(TAG, t, &pack(t, &release_files(NEW, t), None), true, None);
    let rel = release_for(&gh, t);
    let lock = fs::OpenOptions::new().create(true).truncate(false).write(true).open(d.join(".m2native-update.lock")).unwrap();
    lock.try_lock().unwrap();
    let err = format!("{:#}", update::apply_for(&gh, &rel, d.path(), t).unwrap_err());
    assert!(err.contains("another m2native update is running"), "{err}");
    assert!(!gh.requested(&rel.url));
    d.file("m2launch.old", "left from before");
    assert!(update::cleanup_dir(d.path(), t)[0].contains("running"));
    assert!(d.join("m2launch.old").exists());
    drop(lock);
    assert_eq!(update::apply_for(&gh, &rel, d.path(), t).unwrap(), NEW);
    update::cleanup_dir(d.path(), t);
    assert!(!d.join("m2launch.old").exists());
}

#[test]
fn an_interrupted_update_is_rolled_back_before_the_next() {
    let t = LINUX;
    let d = TempDir::new("interrupted");
    make_install(&d, OLD, t);
    let old_launcher = fs::read(d.join("m2launch")).unwrap();
    // As a crash in the middle of a swap leaves it: the launcher moved aside and a new
    // one in its place, a new file added, no "done".
    fs::rename(d.join("m2launch"), d.join("m2launch.old")).unwrap();
    d.file("m2launch", b"half-installed");
    d.file("extra.txt", b"from the interrupted update");
    d.file(".m2native-update.journal", "aside\tm2launch\tm2launch.old\nnew\textra.txt\n");
    let gh = github(TAG, t, &pack(t, &release_files(NEW, t), None), true, None);
    let rel = release_for(&gh, t);

    // A rollback that can't finish (a folder where a file was added) stops the update.
    fs::remove_file(d.join("extra.txt")).unwrap();
    d.file("extra.txt/inside", b"x");
    let err = format!("{:#}", update::apply_for(&gh, &rel, d.path(), t).unwrap_err());
    assert!(err.contains("interrupted"), "{err}");
    assert!(!gh.requested(&rel.url));
    assert!(d.join(".m2native-update.journal").exists(), "kept for the next try");

    fs::remove_dir_all(d.join("extra.txt")).unwrap();
    d.file("extra.txt", b"from the interrupted update");
    assert_eq!(update::apply_for(&gh, &rel, d.path(), t).unwrap(), NEW);
    assert!(!d.join("extra.txt").exists(), "the interrupted update was rolled back");
    assert_ne!(fs::read(d.join("m2launch")).unwrap(), old_launcher);
    assert_eq!(update::installed_version(d.path(), t), Some(v(NEW)));
    update::cleanup_dir(d.path(), t);
    assert_tidy(d.path());
}

#[test]
fn update_check_picks_the_highest_newer_release() {
    let t = LINUX;
    let a = update::asset_name(t);
    let data = b"archive";
    let f = FakeFetch::new();
    f.route(
        update::RELEASES_URL,
        200,
        list(vec![
            release("v100.3.0", false, true, vec![asset("v100.3.0", &a, data, true)]),
            release("v100.2.0-rc.1", true, false, vec![asset("v100.2.0-rc.1", &a, data, true)]),
            release("v100.1.5", false, false, vec![asset("v100.1.5", &update::asset_name(WIN), data, true)]),
            release("v100.1.0", false, false, vec![asset("v100.1.0", &a, data, false), asset("v100.1.0", update::SUMS_ASSET, b"", false)]),
            release("v99.9.9", false, false, vec![asset("v99.9.9", &a, data, true)]),
            release("nightly", true, false, vec![asset("nightly", &a, data, true)]),
        ]),
    );
    let pick = |current: &str, pre: bool| update::check_with(&f, &v(current), pre, t).unwrap().release.map(|r| r.tag);
    assert_eq!(pick("100.0.0", true).as_deref(), Some("v100.2.0-rc.1"));
    assert_eq!(pick("100.0.0", false).as_deref(), Some("v100.1.0"));
    assert_eq!(pick("100.2.0-rc.1", true), None);
    assert_eq!(pick("100.2.0-beta", true).as_deref(), Some("v100.2.0-rc.1"));
    assert_eq!(pick("100.1.0", false), None);
    let r = update::check_with(&f, &v("100.0.0"), false, t).unwrap().release.unwrap();
    assert_eq!(r.sha256, None);
    assert_eq!(r.sums_url.as_deref(), Some(asset_url("v100.1.0", update::SUMS_ASSET).as_str()));
    assert_eq!(r.size, Some(data.len() as u64));
    let sel = update::check_with(&f, &v("100.0.0"), true, t).unwrap();
    assert!(sel.notes.iter().any(|n| n.contains("v100.1.5")) && sel.notes.iter().any(|n| n.contains("nightly")), "{:?}", sel.notes);
    // check() goes by this build's target and version (far below 100) and the
    // settings: prerelease=0 skips the release candidate.
    let mine = update::asset_name(m2_launch::TARGET);
    let f = FakeFetch::new();
    f.route(
        update::RELEASES_URL,
        200,
        list(vec![
            release("v100.2.0-rc.1", true, false, vec![asset("v100.2.0-rc.1", &mine, data, true)]),
            release("v100.1.0", false, false, vec![asset("v100.1.0", &mine, data, true)]),
        ]),
    );
    let cfg = m2_launch::Config::parse(b"prerelease=0\n");
    assert_eq!(update::check(&f, &cfg).unwrap().map(|r| r.tag).as_deref(), Some("v100.1.0"));
    let cfg = m2_launch::Config::parse(b"");
    assert_eq!(update::check(&f, &cfg).unwrap().map(|r| r.tag).as_deref(), Some("v100.2.0-rc.1"));
}

#[test]
fn update_check_errors_are_explained() {
    let t = LINUX;
    let check = |status: u16, body: &str| {
        let f = FakeFetch::new();
        f.route(update::RELEASES_URL, status, body);
        format!("{:#}", update::check_with(&f, &v("1.0.0"), true, t).unwrap_err())
    };
    assert!(check(403, r#"{"message":"API rate limit exceeded for 1.2.3.4."}"#).contains("60 an hour"));
    assert!(check(429, "").contains("try again later"));
    assert!(check(404, r#"{"message":"Not Found"}"#).contains("no repository"));
    assert!(check(500, "oops").contains("HTTP 500"));
    assert!(check(200, "<html>").contains("not JSON"));
    assert!(check(200, r#"{"message":"Bad credentials"}"#).contains("Bad credentials"));
    struct Offline;
    impl Fetch for Offline {
        fn get(&self, _: &str, _: usize) -> Result<(u16, Vec<u8>), String> {
            Err("could not resolve the host name (offline?)".into())
        }
    }
    let err = format!("{:#}", update::check_with(&Offline, &v("1.0.0"), true, t).unwrap_err());
    assert!(err.contains("offline"), "{err}");
    // A failed check is recorded in a release install.
    let d = TempDir::new("check-failed");
    make_install(&d, OLD, t);
    assert!(update::run_once(&Offline, true, d.path(), t, &quiet).is_err());
    assert!(update::read_status(d.path()).unwrap().contains("update check failed"));
}

#[test]
fn background_updater_needs_a_release_install_and_update_on() {
    // update=0: no thread at all.
    assert!(update::start_background(&m2_launch::Config::parse(b"update=0\n")).is_none());
    // The test program's folder is not a release install: no thread either (and so no
    // network access).
    assert!(update::start_background(&m2_launch::Config::parse(b"")).is_none());
}
