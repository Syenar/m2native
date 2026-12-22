//! The `m2launch` program itself, run with its settings in a temporary folder. Only
//! commands that don't search the computer for installs (or go online) are run.

mod common;

use std::fs;
use std::path::Path;
use std::process::{Output, Stdio};

use common::*;
use m2_launch::update::{self, Version};

const BIN: &str = env!("CARGO_BIN_EXE_m2launch");

/// Run `program` with the settings file in `t` and home folders pointing into `t`.
fn run_in(program: &Path, t: &TempDir, args: &[&str]) -> Output {
    spawn_retrying(|| {
        quiet_command(program)
            .args(args)
            .env("M2NATIVE_CONFIG", t.join("m2native.ini"))
            .env("HOME", t.join("home"))
            .env("USERPROFILE", t.join("home"))
            .env("APPDATA", t.join("appdata"))
            .env("XDG_CONFIG_HOME", t.join("xdg-config"))
            .env("XDG_DATA_HOME", t.join("xdg-data"))
            .stdin(Stdio::null())
            .output()
    })
}

fn run(t: &TempDir, args: &[&str]) -> Output {
    run_in(Path::new(BIN), t, args)
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

#[test]
fn version_help_and_unknown_commands() {
    let t = TempDir::new("cli-version");
    let o = run(&t, &["--version"]);
    assert!(o.status.success());
    assert_eq!(stdout(&o), format!("m2launch {} ({})\n", m2_launch::VERSION, m2_launch::TARGET));
    let o = run(&t, &["help"]);
    assert!(o.status.success() && stdout(&o).contains("Usage:"));
    for args in [&["frobnicate"][..], &["status", "extra"], &["update", "--bogus"], &["open-link"], &["config", "a", "b", "c"], &["setup", "--expansion", "7"]] {
        let o = run(&t, args);
        assert_eq!(o.status.code(), Some(1), "{args:?}");
        assert!(stderr(&o).starts_with("m2launch: "), "{args:?}: {}", stderr(&o));
    }
    assert!(!t.join("m2native.ini").exists());
}

#[test]
fn the_built_program_carries_its_version_marker() {
    let bytes = fs::read(BIN).unwrap();
    update::check_binary(&bytes, m2_launch::TARGET, &Version::current()).unwrap();
    // A release with a higher version would not accept this program as its m2launch.
    let next = Version { patch: Version::current().patch + 1, ..Version::current() };
    assert!(update::check_binary(&bytes, m2_launch::TARGET, &next).is_err());
}

#[test]
fn config_command() {
    let t = TempDir::new("cli-config");
    let o = run(&t, &["config", "room", "friends"]);
    assert!(o.status.success(), "{}", stderr(&o));
    assert_eq!(stdout(&o), "room=FRIENDS\n");
    assert!(fs::read_to_string(t.join("m2native.ini")).unwrap().contains("room=FRIENDS"));
    assert_eq!(stdout(&run(&t, &["config", "ROOM"])), "FRIENDS\n");
    assert_eq!(stdout(&run(&t, &["config", "listed"])), "0\n");
    assert_eq!(stdout(&run(&t, &["config", "update"])), "1\n");
    let o = run(&t, &["config", "expansion", "9"]);
    assert_eq!(o.status.code(), Some(1));
    assert!(stderr(&o).contains("expansion is 0"), "{}", stderr(&o));
    let o = run(&t, &["config", "custom.key", "x"]);
    assert!(o.status.success() && stderr(&o).contains("not a key m2native knows"));
    let o = run(&t, &["config"]);
    let out = stdout(&o);
    assert!(out.contains("room=FRIENDS") && out.contains("custom.key=x") && out.contains("Keys:"), "{out}");
    let o = run(&t, &["config", "never.set"]);
    assert_eq!(o.status.code(), Some(1));
    // Clearing.
    assert_eq!(stdout(&run(&t, &["config", "room", ""])), "room=\n");
    assert_eq!(stdout(&run(&t, &["config", "room"])), "PUBLIC\n");
}

#[test]
fn setup_command() {
    let t = TempDir::new("cli-setup");
    t.file("game/Majesty2.exe", b"MZ not the real one");
    t.file("game/resource/resource.pak", b"PK");
    t.file("game/resource.expansion_1/resource.expansion_1.pak", b"PK");
    let game = t.join("game");
    let o = run(&t, &["setup", "--game", game.to_str().unwrap(), "--expansion", "1"]);
    assert!(o.status.success(), "{}", stderr(&o));
    assert!(stderr(&o).contains("pak keys"), "a fake Majesty2.exe is reported: {}", stderr(&o));
    let saved = fs::read_to_string(t.join("m2native.ini")).unwrap();
    assert!(saved.contains(&format!("game={}", game.display())) && saved.contains("expansion=1"), "{saved}");
    let o = run(&t, &["setup", "--game", game.to_str().unwrap(), "--expansion", "2"]);
    assert_eq!(o.status.code(), Some(1));
    assert!(stderr(&o).contains("expansion 2 is not installed"), "{}", stderr(&o));
    let o = run(&t, &["setup", "--game", t.dir("empty").to_str().unwrap()]);
    assert_eq!(o.status.code(), Some(1));
    assert!(stderr(&o).contains("no Majesty2.exe"), "{}", stderr(&o));
    assert_eq!(fs::read_to_string(t.join("m2native.ini")).unwrap(), saved, "failed setups change nothing");
}

#[test]
fn open_link_command() {
    let t = TempDir::new("cli-link");
    // Run a copy, so that no game program that happens to sit next to the build is
    // started.
    let copy = t.join(&format!("bin/{}", update::exe_name("m2launch", m2_launch::TARGET)));
    fs::create_dir_all(copy.parent().unwrap()).unwrap();
    fs::copy(BIN, &copy).unwrap();
    let o = run_in(&copy, &t, &["open-link", "m2native://join/abc?listed=1"]);
    assert!(o.status.success(), "{}", stderr(&o));
    assert!(stdout(&o).contains("Room ABC"), "{}", stdout(&o));
    let saved = fs::read_to_string(t.join("m2native.ini")).unwrap();
    assert!(saved.contains("room=ABC") && saved.contains("listed=1"), "{saved}");
    let o = run_in(&copy, &t, &["open-link", "m2native://join/no spaces"]);
    assert_eq!(o.status.code(), Some(1));
    assert!(stderr(&o).contains("not an m2native join link"), "{}", stderr(&o));
}
