//! The settings file on disk: where it is, round trips, refusing to destroy a file that
//! couldn't be read.

mod common;

use std::fs;

use common::*;
use m2_launch::config::{self, Config};
use m2_launch::locate::{Os, SearchEnv};

#[test]
fn location_order() {
    let t = TempDir::new("cfg-location");
    let mut env = SearchEnv::new(Os::Linux);
    env.home = Some(t.join("home"));
    assert_eq!(Config::default_path(&env), Some(t.join("home/.config/m2native/m2native.ini")));
    env.set_var("XDG_CONFIG_HOME", t.join("xdg").into_os_string());
    assert_eq!(Config::default_path(&env), Some(t.join("xdg/m2native/m2native.ini")));
    // A settings file next to the program makes a portable install...
    env.exe_dir = Some(t.dir("portable"));
    assert_eq!(Config::default_path(&env), Some(t.join("xdg/m2native/m2native.ini")), "only once it exists");
    t.file("portable/m2native.ini", "");
    assert_eq!(Config::default_path(&env), Some(t.join("portable/m2native.ini")));
    // ... and M2NATIVE_CONFIG beats everything.
    env.set_var(config::ENV_VAR, t.join("elsewhere.ini").into_os_string());
    assert_eq!(Config::default_path(&env), Some(t.join("elsewhere.ini")));

    let mut env = SearchEnv::new(Os::Windows);
    env.set_var("APPDATA", t.join("Roaming").into_os_string());
    assert_eq!(Config::default_path(&env), Some(t.join("Roaming/m2native/m2native.ini")));
    let mut env = SearchEnv::new(Os::MacOs);
    env.home = Some(t.join("home"));
    assert_eq!(Config::default_path(&env), Some(t.join("home/Library/Application Support/m2native/m2native.ini")));
    assert_eq!(Config::default_path(&SearchEnv::new(Os::Linux)), None);
}

#[test]
fn round_trip_keeps_comments_order_and_line_endings() {
    let t = TempDir::new("cfg-roundtrip");
    let original = "\u{feff}# m2native settings\r\n; written by hand\r\n\r\n[network]\r\nRoom = friends\r\nrelay=old.example:1\r\nmystery=42\r\nname=Ann Bee\r\n";
    let path = t.file("m2native.ini", original);
    let c = Config::load(&path).unwrap();
    assert_eq!(c.to_bytes(), original.as_bytes(), "unchanged settings are written back byte for byte");
    let mut c = c;
    c.set_checked("relay", "relay.example.org:27777").unwrap();
    c.set_checked("expansion", "2").unwrap();
    c.save().unwrap();
    let text = fs::read_to_string(&path).unwrap();
    assert_eq!(
        text,
        "\u{feff}# m2native settings\r\n; written by hand\r\n\r\n[network]\r\nRoom = friends\r\nrelay=relay.example.org:27777\r\nmystery=42\r\nname=Ann Bee\r\nexpansion=2\r\n"
    );
    let c = Config::load(&path).unwrap();
    assert_eq!((c.room().as_str(), c.relay().as_deref(), c.expansion(), c.get("mystery")), ("FRIENDS", Some("relay.example.org:27777"), 2, Some("42")));
    // Clearing a value leaves the key in place, empty.
    let mut c = c;
    c.set_checked("relay", "").unwrap();
    c.save().unwrap();
    let c = Config::load(&path).unwrap();
    assert_eq!(c.relay(), None);
    // No temporary files left behind.
    assert_eq!(names(&snapshot(t.path())), ["m2native.ini"]);
}

#[test]
fn new_file_and_folders_are_created() {
    let t = TempDir::new("cfg-new");
    let path = t.join("a/b/m2native.ini");
    let mut c = Config::load(&path).unwrap();
    assert!(!c.exists());
    c.set_checked("room", "lan-party").unwrap();
    c.save().unwrap();
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.starts_with("# m2native settings.") && text.contains("room=LAN-PARTY"), "{text}");
    assert!(Config::load(&path).unwrap().exists());
}

#[test]
fn unreadable_settings_are_never_overwritten() {
    let t = TempDir::new("cfg-unreadable");
    // A folder where the file should be.
    let mut env = SearchEnv::new(Os::Linux);
    env.set_var(config::ENV_VAR, t.dir("m2native.ini").into_os_string());
    let mut c = Config::load_from(&env);
    assert!(c.load_error().is_some());
    c.set("room", "X").unwrap();
    assert!(c.save().is_err());
    // A file far too large to be settings.
    let big = t.file("big.ini", vec![b'#'; (1 << 20) + 1]);
    env.set_var(config::ENV_VAR, big.clone().into_os_string());
    let c = Config::load_from(&env);
    assert!(c.load_error().unwrap().contains("larger"));
    assert!(c.save().is_err());
    assert_eq!(fs::metadata(&big).unwrap().len(), (1 << 20) + 1);
}

#[test]
fn checked_values() {
    let t = TempDir::new("cfg-checked");
    let mut c = Config::new_at(&t.join("m2native.ini"));
    assert!(c.set_checked("game", t.path().to_str().unwrap()).is_err(), "no Majesty2.exe there");
    t.file("game/Majesty2.exe", b"MZ");
    let g = t.join("game");
    assert_eq!(c.set_checked("game", &format!("\"{}\"", g.display())).unwrap(), g.display().to_string());
    assert_eq!(c.game(), Some(g));
    for (k, v) in [("expansion", "4"), ("room", "no spaces"), ("relay", "nohostport"), ("brokers", "a b"), ("listed", "maybe"), ("name", &"x".repeat(33))] {
        assert!(c.set_checked(k, v).is_err(), "{k}={v}");
    }
    assert_eq!(c.set_checked("brokers", " a.example , b.example:1883 ,").unwrap(), "a.example,b.example:1883");
    assert_eq!(c.brokers(), ["a.example", "b.example:1883"]);
    assert_eq!(c.set_checked("update", "off").unwrap(), "0");
    assert!(!c.update());
    assert_eq!(c.set_checked("custom", "anything").unwrap(), "anything");
}

#[test]
fn symlinked_settings_stay_a_link() {
    let t = TempDir::new("cfg-link");
    let real = t.file("real/m2native.ini", "room=A\n");
    let link = t.join("m2native.ini");
    #[cfg(unix)]
    let made = std::os::unix::fs::symlink("real/m2native.ini", &link);
    #[cfg(windows)]
    let made = std::os::windows::fs::symlink_file(&real, &link);
    if let Err(e) = made {
        // Windows without the right to make symbolic links (no developer mode).
        eprintln!("skipped: cannot make a symbolic link here: {e}");
        return;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&real, fs::Permissions::from_mode(0o600)).unwrap();
    }
    let mut c = Config::load(&link).unwrap();
    assert_eq!(c.room(), "A");
    c.set("room", "B").unwrap();
    c.save().unwrap();
    assert!(fs::symlink_metadata(&link).unwrap().file_type().is_symlink(), "the link stays a link");
    assert_eq!(fs::read_to_string(&real).unwrap(), "room=B\n");
    assert_eq!(names(&snapshot(&t.join("real"))), ["m2native.ini"], "no temporary file left");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(fs::metadata(&real).unwrap().permissions().mode() & 0o777, 0o600, "permissions kept");
    }
}
