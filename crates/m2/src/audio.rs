//! Sound output: m2-audio's engine on the default device.

use std::sync::{Arc, Mutex};

use glam::Vec3;
use m2_audio::engine::Engine;
use m2_audio::manager::SoundConfig;
use m2_audio::music::MusicRequest;
use m2_audio::output::Output;
use m2_vfs::Vfs;

pub struct Audio {
    engine: Arc<Mutex<Engine>>,
    _out: Output,
}

impl Audio {
    /// None when there is no output device (the game runs silent).
    pub fn new(vfs: Arc<Vfs>) -> Option<Audio> {
        // Shared-mode devices only accept their own mix rate, so the mixer runs at it.
        let mut config = SoundConfig::default();
        if let Some(rate) = m2_audio::output::default_rate() {
            config.rate = rate;
        }
        let engine = Arc::new(Mutex::new(Engine::from_vfs(vfs, config)));
        match Output::open(engine.clone()) {
            Ok(out) => Some(Audio { engine, _out: out }),
            Err(e) => {
                eprintln!("sound: {e}");
                None
            }
        }
    }

    /// Run `f` on the engine (world sound drives it directly).
    pub fn engine(&self, f: impl FnOnce(&mut Engine)) {
        self.with(f)
    }

    fn with(&self, f: impl FnOnce(&mut Engine)) {
        if let Ok(mut e) = self.engine.lock() {
            f(&mut e);
        }
    }

    /// The player's volumes (`m2_audio` of the options).
    pub fn apply_options(&self, o: &m2_audio::defs::AudioOptions) {
        self.with(|e| e.apply_options(o));
    }

    /// An interface sound by its GUI name (`PUSH_BUTTON`).
    pub fn ui(&self, name: &str) {
        let path = format!("interface/gui_button/{}", name.to_ascii_lowercase());
        self.with(|e| {
            e.play_2d(&path, false);
        });
    }

    pub fn menu_music(&self) {
        self.with(|e| {
            e.stop_music(0.5);
            if let Err(err) = e.music_play("main_music", "/music/main_menu_music", true, 0.0) {
                eprintln!("menu music: {err}");
            }
        });
    }

    pub fn stop_menu_music(&self) {
        self.with(|e| e.music_stop("main_music", None, 0.5));
    }

    pub fn game_music(&self, tracks: Vec<String>, pause_min: f32, pause_max: f32) {
        self.with(|e| e.play_music(MusicRequest { tracks, pause_min, pause_max, fade_in: 1.0, fade_out: 1.0 }));
    }

    pub fn action_music(&self, track: &str, fade_in: f32, fade_out: f32) {
        self.with(|e| e.play_action_music(track, fade_in, fade_out));
    }

    pub fn ambient(&self, name: &str) {
        self.with(|e| {
            if let Err(err) = e.play_ambient(name, 1.0) {
                eprintln!("ambient {name}: {err}");
            }
        });
    }

    pub fn listener(&self, eye: Vec3, target: Vec3) {
        let dir = (target - eye).normalize_or(Vec3::X);
        self.with(|e| {
            e.set_listener(eye.to_array(), dir.to_array(), [0.0, 0.0, 1.0]);
            e.set_camera(Some(eye.to_array()));
        });
    }

    pub fn update(&self, dt: f32) {
        self.with(|e| e.update(dt));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The names the front end plays resolve in the install's sound data,
    /// and the menu music starts (no output device needed).
    #[test]
    fn install_menu_sounds_resolve() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let mut e = Engine::from_vfs(Arc::new(vfs), SoundConfig::default());
        for n in ["PUSH_BUTTON", "SELECT_BUTTON"] {
            let path = format!("interface/gui_button/{}", n.to_ascii_lowercase());
            assert!(e.defs().catalog.resolves(&path), "{path}");
        }
        e.music_play("main_music", "/music/main_menu_music", true, 0.0).expect("menu music");
    }
}
