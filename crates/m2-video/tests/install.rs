//! Checks against the player's own install. Each test returns early when the
//! game is not there (set M2_GAME to its folder).

use std::path::PathBuf;

use m2_vfs::{Edition, Vfs};
use m2_video::playlist::{self, PlayMode, PlaylistPlayer, GAME_PLAYLISTS};
use m2_video::theora::FrameKind;
use m2_video::{Movie, Pacing, PlayState, Player, PlayerOptions};

fn install() -> Option<PathBuf> {
    let p = std::env::var_os("M2_GAME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"D:\SteamLibrary\steamapps\common\Majesty 2 Collection"));
    if p.join("Majesty2.exe").is_file() {
        Some(p)
    } else {
        eprintln!("Majesty 2 install not found; skipping");
        None
    }
}

fn error_movie(game: &PathBuf) -> Movie {
    let vfs = Vfs::mount_install(game, Edition::Base).unwrap();
    Movie::open(vfs.read(playlist::ERROR_VIDEO).unwrap()).unwrap()
}

#[test]
fn error_movie_decodes_and_seeks() {
    let Some(game) = install() else { return };
    let mut m = error_movie(&game);
    assert_eq!((m.info().frame_width, m.info().frame_height), (368, 272));
    assert_eq!(m.picture_rect(), m2_video::Rect { x: 0, y: 0, width: 356, height: 266 });
    assert!(m.audio_info().is_none());
    let n = m.frame_count();
    let mut frames = Vec::new();
    let mut keys = 0;
    while let Some(step) = m.next_frame().unwrap() {
        keys += (step.kind == FrameKind::Key) as u32;
        if step.index % 37 == 5 {
            frames.push((step.index, m.frame().unwrap().clone()));
        }
    }
    assert_eq!(m.position(), n);
    assert!(keys >= 1);
    // Seeking lands on the same pictures as decoding straight through.
    for (i, f) in frames.iter().rev() {
        m.seek_frame(*i).unwrap();
        assert_eq!(m.frame().unwrap(), f, "frame {i}");
    }
    assert!(m.seek_frame(n).is_err());
}

#[test]
fn game_pacing_matches_rk_theora() {
    let Some(game) = install() else { return };
    let m = error_movie(&game);
    let n = m.frame_count();
    let fd = m.info().frame_duration();
    let mut p = Player::new(m, PlayerOptions { looping: true, pacing: Pacing::Game, mute: false });
    assert_eq!(p.state(), PlayState::Stopped);
    assert_eq!(p.shown_frame(), None);
    p.play();
    // Frame 0 was decoded at creation but is never shown; frame 1 comes first.
    p.update(0.0);
    assert_eq!(p.shown_frame(), Some(1));
    // At 100 draws a second frame j stays up from (j-1)/fps to j/fps.
    let dt = 0.01;
    let mut seen = vec![0u32; n as usize];
    let mut finished_at = None;
    for draw in 1..2000 {
        let u = p.update(dt);
        if u.finished {
            finished_at = Some(draw);
            break;
        }
        let f = p.shown_frame().unwrap();
        seen[f as usize] += 1;
        let clock = p.clock();
        assert!(clock >= (f as f64 - 1.0) * fd - 1e-9 && clock < f as f64 * fd + dt, "frame {f} at {clock}");
    }
    assert!(finished_at.is_some());
    assert_eq!(seen[0], 0);
    assert!(seen[1..].iter().all(|&c| c >= 3), "{seen:?}");
    // The loop: three header steps on the old last frame, frame 0 for one
    // draw, then frames 1 and 2 back to back to catch up with the clock.
    let mut p2 = Player::new(error_movie(&game), PlayerOptions { looping: true, pacing: Pacing::Game, mute: true });
    p2.play();
    let mut shown = Vec::new();
    let mut restarted = false;
    for _ in 0..100_000 {
        let u = p2.update(dt);
        if u.restarted {
            restarted = true;
        }
        if restarted {
            shown.push(p2.shown_frame().unwrap());
            if shown.len() == 8 {
                break;
            }
        }
    }
    assert_eq!(shown, [n - 1, n - 1, n - 1, 0, 1, 2, 2, 3]);
}

#[test]
fn every_playlist_parses_and_resolves() {
    let Some(game) = install() else { return };
    for e in [Edition::Base, Edition::Expansion(1), Edition::Expansion(2), Edition::Expansion(3)] {
        let Ok(vfs) = Vfs::mount_install(&game, e) else { continue };
        assert!(vfs.exists(playlist::ERROR_VIDEO));
        for gp in GAME_PLAYLISTS {
            let Ok(bytes) = vfs.read(gp.path) else { continue };
            for entry in playlist::parse(&bytes) {
                assert!(vfs.exists(&entry.path()), "{e:?} {}: {}", gp.path, entry.path());
            }
            let mut pl = PlaylistPlayer::new(&bytes, gp.mode, false);
            if let Some(first) = pl.start() {
                assert!(vfs.exists(&first.path));
                assert_eq!(first.skippable(), !gp.mode.contains(PlayMode::NO_FOCUS));
            }
        }
    }
}
