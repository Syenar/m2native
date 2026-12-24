//! The graphical launcher's state and actions (`m2_launch::panel`), without a window.

mod common;

use common::TempDir;
use m2_launch::config::Config;
use m2_launch::panel::{Panel, UpdateState};
use m2_launch::update::Selection;

/// A Majesty 2 folder with the files the check looks for and expansion 2.
fn fake_game(t: &TempDir, rel: &str) -> std::path::PathBuf {
    t.file(&format!("{rel}/Majesty2.exe"), b"MZ not the real game");
    t.file(&format!("{rel}/resource/resource.pak"), b"pak");
    t.file(&format!("{rel}/resource.expansion_2/resource.expansion_2.pak"), b"pak");
    t.join(rel)
}

fn panel(t: &TempDir, exe_dir: Option<std::path::PathBuf>) -> Panel {
    Panel::new(Config::new_at(&t.join("settings/m2native.ini")), Vec::new(), exe_dir)
}

#[test]
fn choosing_a_folder_saves_it_and_refuses_one_without_the_game() {
    let t = TempDir::new("panel-choose");
    let game = fake_game(&t, "Majesty 2");
    let mut p = panel(&t, None);
    assert_eq!(p.game(), None);
    assert!(p.play().is_err_and(|e| e.contains("Choose the Majesty 2 folder")));

    let e = p.choose(&t.join("empty")).unwrap_err();
    assert!(e.contains("No Majesty2.exe"), "{e}");
    assert!(!t.join("settings/m2native.ini").exists(), "nothing saved");

    p.choose(&game).unwrap();
    assert!(p.configured());
    assert_eq!(p.game().as_deref(), Some(game.as_path()));
    assert_eq!(p.editions(), [0, 2]);
    assert_eq!(p.installs.len(), 1);
    let saved = Config::load(&t.join("settings/m2native.ini")).unwrap();
    assert_eq!(saved.game().as_deref(), Some(game.as_path()));
}

#[test]
fn editions_must_be_installed_and_fall_back_to_the_base_game() {
    let t = TempDir::new("panel-edition");
    let game = fake_game(&t, "g");
    let mut p = panel(&t, None);
    p.choose(&game).unwrap();
    assert!(p.set_expansion(3).is_err());
    p.set_expansion(2).unwrap();
    assert_eq!(Config::load(&t.join("settings/m2native.ini")).unwrap().expansion(), 2);
    // A folder without expansion 2 puts the base game back.
    let other = t.join("plain");
    t.file("plain/Majesty2.exe", b"MZ");
    p.choose(&other).unwrap();
    assert_eq!(p.cfg.expansion(), 0);
    assert_eq!(p.editions(), [0]);
}

#[test]
fn play_needs_the_game_program_next_to_the_launcher() {
    let t = TempDir::new("panel-play");
    let game = fake_game(&t, "g");
    let bin = t.dir("bin");
    let mut p = panel(&t, Some(bin.clone()));
    p.choose(&game).unwrap();
    assert!(p.play().is_err_and(|e| e.contains("No m2 program")));
    let m2 = t.file(if cfg!(windows) { "bin/m2.exe" } else { "bin/m2" }, b"");
    assert_eq!(p.play(), Ok(m2));
    p.update = UpdateState::Installing("...".into());
    assert!(p.play().is_err_and(|e| e.contains("update")));
}

#[test]
fn update_results_become_states() {
    let t = TempDir::new("panel-update");
    let mut p = panel(&t, None);
    p.checked(Ok(Selection::default()), "0.1.0", true);
    assert_eq!(p.update, UpdateState::UpToDate("m2native 0.1.0 is up to date.".into()));
    p.checked(Err(anyhow::anyhow!("HTTP 403")), "0.1.0", true);
    assert_eq!(p.update, UpdateState::Failed("HTTP 403".into()));
    p.applied(Ok("0.2.0".into()));
    assert!(matches!(&p.update, UpdateState::Installed(s) if s.contains("0.2.0")));
}
