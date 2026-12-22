//! `m2native://join/ROOM` links: settings, starting the game program, desktop entries.

mod common;

use std::fs;
use std::path::{Path, PathBuf};

use common::*;
use m2_launch::links::{self, JoinLink};
use m2_launch::Config;

#[test]
fn opening_a_link_sets_the_room_and_starts_m2() {
    let t = TempDir::new("open-link");
    let cfg_path = t.join("settings/m2native.ini");
    t.file("settings/m2native.ini", "# mine\nname=Ann\nroom=OLD\n");
    let bin = t.dir("bin");
    let game = t.file(&format!("bin/{}", if cfg!(windows) { "m2.exe" } else { "m2" }), b"game");
    // A Majesty2.exe next to the launcher is never started.
    t.file("bin/Majesty2.exe", b"MZ");

    let mut cfg = Config::load(&cfg_path).unwrap();
    let mut started: Vec<PathBuf> = Vec::new();
    let mut start = |p: &Path| {
        started.push(p.to_path_buf());
        Ok(())
    };
    let msg = links::open_link_with("m2native://join/friends?listed=1", &mut cfg, Some(&bin), &mut start).unwrap();
    assert_eq!(started, std::slice::from_ref(&game));
    assert!(msg.contains("FRIENDS") && msg.contains("listed"), "{msg}");
    let saved = fs::read_to_string(&cfg_path).unwrap();
    assert!(saved.starts_with("# mine\nname=Ann\nroom=FRIENDS\n") && saved.contains("listed=1"), "{saved}");

    // Without the game program the room is set and the player told what to do.
    let mut cfg = Config::load(&cfg_path).unwrap();
    let mut never = |_: &Path| -> std::io::Result<()> { panic!("nothing to start") };
    let msg = links::open_link_with("M2NATIVE://JOIN/quiet-room/", &mut cfg, Some(&t.join("settings")), &mut never).unwrap();
    assert!(msg.contains("QUIET-ROOM") && msg.contains("Start m2native"), "{msg}");
    let cfg = Config::load(&cfg_path).unwrap();
    assert_eq!((cfg.room().as_str(), cfg.listed(), cfg.is_listed()), ("QUIET-ROOM", None, false));

    // A failing start is reported (after the room was saved).
    let mut cfg = Config::load(&cfg_path).unwrap();
    let mut fails = |_: &Path| -> std::io::Result<()> { Err(std::io::Error::other("no luck")) };
    let err = format!("{:#}", links::open_link_with("m2native://join/public", &mut cfg, Some(&bin), &mut fails).unwrap_err());
    assert!(err.contains("no luck"), "{err}");
    let cfg = Config::load(&cfg_path).unwrap();
    assert_eq!((cfg.room().as_str(), cfg.listed()), ("PUBLIC", Some(true)));
}

#[test]
fn bad_links_change_nothing() {
    let t = TempDir::new("bad-link");
    let cfg_path = t.join("m2native.ini");
    for bad in ["m2native://join/", "m2native://join/a%20b", "m2native://join/abc?listed=yes", "https://example.com/", "m2native://join/toolongroomcode123"] {
        let mut cfg = Config::load(&cfg_path).unwrap();
        let mut never = |_: &Path| -> std::io::Result<()> { panic!("nothing to start") };
        assert!(links::open_link_with(bad, &mut cfg, Some(t.path()), &mut never).is_err(), "{bad}");
    }
    assert!(!cfg_path.exists(), "no settings file was written");
    assert_eq!(links::parse_link("m2native://join/a_b-C"), Ok(JoinLink { room: "A_B-C".into(), listed: false }));
}

#[test]
fn desktop_entry_is_written_and_removed() {
    let t = TempDir::new("desktop");
    let data = t.dir("data");
    let exe = Path::new("/home/ann/Games/m2 native/m2launch");
    let file = links::write_desktop_entry(&data, exe).unwrap();
    assert_eq!(file, data.join("applications").join(links::DESKTOP_FILE));
    let text = fs::read_to_string(&file).unwrap();
    for line in [
        "[Desktop Entry]",
        "Type=Application",
        "Exec=\"/home/ann/Games/m2 native/m2launch\" open-link %u",
        "MimeType=x-scheme-handler/m2native;",
        "NoDisplay=true",
        "Terminal=false",
    ] {
        assert!(text.lines().any(|l| l == line), "{line} missing in\n{text}");
    }
    // Writing again replaces it.
    links::write_desktop_entry(&data, Path::new("/opt/m2native/m2launch")).unwrap();
    assert!(fs::read_to_string(&file).unwrap().contains("Exec=/opt/m2native/m2launch open-link %u"));
    assert!(links::remove_desktop_entry(&data).unwrap());
    assert!(!file.exists());
    assert!(!links::remove_desktop_entry(&data).unwrap());
    // Someone else's file of that name is left alone.
    t.file(&format!("data/applications/{}", links::DESKTOP_FILE), "[Desktop Entry]\nName=not ours\n");
    assert!(links::remove_desktop_entry(&data).is_err());
    assert!(file.exists());
}

#[test]
fn windows_protocol_entries_quote_the_path() {
    let e = links::windows_entries(Path::new(r"C:\Program Files\m2native\m2launch.exe"));
    let cmd = &e.iter().find(|(k, n, _)| k.ends_with(r"\shell\open\command") && n.is_empty()).unwrap().2;
    assert_eq!(cmd, r#""C:\Program Files\m2native\m2launch.exe" open-link "%1""#);
    assert!(e.iter().any(|(k, n, v)| k == links::CLASS_KEY && n == "URL Protocol" && v.is_empty()));
    assert!(e.iter().any(|(k, n, v)| k == links::CLASS_KEY && n.is_empty() && v == "URL:m2native"));
}
