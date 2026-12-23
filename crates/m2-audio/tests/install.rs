//! Tests against an installed game. They skip (and pass) when there is no
//! install: set `M2_GAME` to the folder holding Majesty2.exe.

use std::path::PathBuf;
use std::sync::Arc;

use m2_audio::engine::Engine;
use m2_audio::manager::{SoundConfig, INVALID};
use m2_audio::music::MusicRequest;
use m2_audio::validate;
use m2_vfs::{Edition, Vfs};

fn game() -> Option<PathBuf> {
    let p = std::env::var_os("M2_GAME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"D:\SteamLibrary\steamapps\common\Majesty 2 Collection"));
    if p.join("Majesty2.exe").is_file() {
        Some(p)
    } else {
        eprintln!("skipping: no Majesty 2 install at {} (set M2_GAME)", p.display());
        None
    }
}

fn loud(pcm: &[i16]) -> i32 {
    pcm.iter().map(|&s| (s as i32).abs()).max().unwrap_or(0)
}

#[test]
fn every_file_decodes_and_every_reference_resolves() {
    let Some(g) = game() else { return };
    let r = validate::validate(&g, &mut |_| {}).unwrap();
    assert_eq!(r.editions.len(), 4);
    for e in &r.editions {
        for c in &e.checks {
            assert!(c.missing.is_empty(), "{} / {}: {:?}", e.edition, c.kind, c.missing);
            assert!(c.checked > 0 || c.kind.contains("template"), "{} / {}: nothing checked", e.edition, c.kind);
        }
    }
    assert!(r.decode_failures.is_empty(), "{:?}", r.decode_failures);
    assert!(r.decoded.len() > 2000, "{} files", r.decoded.len());
    assert!(r.decoded.iter().all(|d| d.bad_packets == 0), "MP3 frames failed to decode");
}

#[test]
fn engine_plays_sounds_templates_and_music() {
    let Some(g) = game() else { return };
    let vfs = Arc::new(Vfs::mount_install(&g, Edition::Expansion(3)).unwrap());
    let mut e = Engine::from_vfs(vfs, SoundConfig::default());
    e.set_listener([0.0; 3], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]);

    let h = e.play_2d("interface/samples/sample_interface/sample_interface", false);
    assert_ne!(h, INVALID, "{:?}", e.sound.warnings);
    assert!(loud(&e.render_offline(22_050)) > 100);
    e.stop(h);

    // the first positional template, at the listener's right
    let t = e.defs().playlists.templates.iter().find(|t| !t.descs.is_empty() && t.descs.iter().all(|d| d.posi && !d.looped)).unwrap().name.clone();
    let h = e.play_template(&t, [0.0, 3.0, 0.0]);
    assert_ne!(h, INVALID, "{t}: {:?}", e.sound.warnings);
    let pcm = e.render_offline(44_100);
    let (l, r): (i64, i64) = pcm.chunks(2).fold((0, 0), |a, f| (a.0 + (f[0] as i64).abs(), a.1 + (f[1] as i64).abs()));
    assert!(r > l, "{t}: right {r} should be louder than left {l}");

    e.play_music(MusicRequest { tracks: vec!["/music/main_menu_music".into()], pause_min: 0.0, pause_max: 0.0, fade_in: 0.0, fade_out: 0.0 });
    let pcm = e.render_offline(44_100 * 3);
    assert!(loud(&pcm[44_100..]) > 100, "menu music is silent");
    assert_eq!(e.main_music.current(), Some("music/main_menu_music.mp3"));
}

/// `action` music (14_ratking.mi: epq after a fallback playlist of ge2,
/// ge3, gm) stops the playlist track and plays; the fallback playlist
/// waits behind a playing action and starts from its first track.
#[test]
fn action_music_interrupts_the_fallback_playlist() {
    let Some(g) = game() else { return };
    let vfs = Arc::new(Vfs::mount_install(&g, Edition::Base).unwrap());
    let mut e = Engine::from_vfs(vfs, SoundConfig::default());
    let list = |t: &[&str]| MusicRequest { tracks: t.iter().map(|s| s.to_string()).collect(), pause_min: 50.0, pause_max: 80.0, fade_in: 0.0, fade_out: 0.0 };
    e.play_music(list(&["/music/ge2.mp3", "/music/ge3.mp3", "/music/gm.mp3"]));
    e.render_offline(4_410);
    assert_eq!(e.main_music.current(), Some("music/ge2.mp3"));
    e.play_action_music("/music/epq.mp3", 1.0, 2.0);
    assert_eq!((e.main_music.index(), e.main_music.current()), (0, None));
    // ge2 fades out over 0.1 s, then epq starts.
    e.render_offline(22_050);
    assert_eq!(e.main_music.current(), Some("music/epq.mp3"));
    // The same action again changes nothing; a new playlist waits for it.
    e.play_action_music("/music/epq.mp3", 1.0, 2.0);
    e.play_music(list(&["/music/gm.mp3"]));
    assert_eq!((e.main_music.index(), e.main_music.current()), (0, Some("music/epq.mp3")));
}
