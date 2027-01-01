//! The audio engine as the rest of the game sees it: sounds (2-D interface
//! sounds, 3-D world sounds, playlist templates, effects, hits and unit
//! asks), music (channels, the mission track sequencer, ambience), ducking,
//! option volumes, the listener, and PCM streams for movies. Output is
//! rendered on demand, by an audio device callback (feature `output`) or
//! offline.

use std::collections::HashMap;
use std::sync::Arc;

use m2_vfs::Vfs;

use crate::defs::{AudioOptions, SoundDefs};
use crate::manager::{Loader, SoundConfig, SoundHandle, SoundManager, INVALID};
use crate::miles::Vec3;
use crate::mixer::{Driver, Source, VoiceId};
use crate::music::{Ducking, MusicManager, MusicPlayer, MusicRequest};
use crate::rng::CrtRand;
use crate::stream::{push_stream, StreamWriter};
use crate::AudioError;

/// Frames per game frame used by [`Engine::render_offline`] (60 Hz).
pub const OFFLINE_FRAME: usize = 735;

/// A raw stream voice (see [`Engine::open_stream`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct StreamId(VoiceId);

pub struct Engine {
    pub driver: Driver,
    pub sound: SoundManager,
    pub music: MusicManager,
    /// Mission and menu music on `main_music`.
    pub main_music: MusicPlayer,
    pub ducking: Option<Ducking>,
    /// The CRT `rand()` the template chooser uses.
    pub crt: CrtRand,
    defs: Arc<SoundDefs>,
    /// Option volumes of the sound channels, before ducking.
    sound_volumes: HashMap<String, f32>,
    applied: HashMap<String, f32>,
    ambient: Option<String>,
    streams: Vec<VoiceId>,
    /// `m2_audio/master` of the options: the movies' volume (Game::Ui::Video
    /// sets it from there, exe 0x6398f0).
    pub master: f32,
}

impl Engine {
    pub fn new(defs: Arc<SoundDefs>, loader: Loader, config: SoundConfig) -> Self {
        let (n3, n2) = config.pools();
        let mut driver = Driver::new(config.rate, n3, n2);
        let mut cfg = config;
        cfg.updates_per_sec = defs.console.updates_per_sec;
        let mut sound = SoundManager::new(defs.clone(), loader.clone(), cfg);
        let music = MusicManager::new(&defs.music_channels, loader);
        let ducking = defs.ducking.clone().map(|t| Ducking::new(t, defs.console.duck_in, defs.console.duck_out));
        sound.configure_driver(&mut driver);
        sound.set_listener(&mut driver, [0.0; 3], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]);
        let mut e = Engine {
            driver,
            sound,
            music,
            main_music: MusicPlayer::new("main_music"),
            ducking,
            crt: CrtRand::default(),
            defs,
            sound_volumes: HashMap::new(),
            applied: HashMap::new(),
            ambient: None,
            streams: Vec::new(), master: 1.0,
        };
        let opts = e.defs.options;
        e.apply_options(&opts);
        e
    }

    /// Load the definitions from mounted game data and read sounds from it.
    pub fn from_vfs(vfs: Arc<Vfs>, config: SoundConfig) -> Self {
        let defs = Arc::new(SoundDefs::load(&vfs));
        let loader: Loader = Arc::new(move |name: &str| vfs.read(name).map_err(AudioError::from));
        Engine::new(defs, loader, config)
    }

    pub fn defs(&self) -> &SoundDefs {
        &self.defs
    }

    /// Options volumes (exe 0x65f4a0): sound channels and music channels.
    pub fn apply_options(&mut self, o: &AudioOptions) {
        self.master = o.master.clamp(0.0, 1.0);
        for (key, v) in o.channel_volumes() {
            if let Some(tag) = key.strip_prefix("sound/") {
                self.sound_volumes.insert(tag.to_owned(), v);
            } else if let Some(ch) = key.strip_prefix("music/") {
                match self.ducking.as_mut().and_then(|d| d.row(ch).map(|r| (d, r))) {
                    Some((d, r)) => d.base[r] = v,
                    None => self.music.set_volume(&mut self.driver, ch, v),
                }
            }
        }
        self.applied.clear();
        self.apply_volumes(&[]);
    }

    fn apply_volumes(&mut self, ducked: &[(String, f32)]) {
        let sound_duck = ducked.iter().find(|(t, _)| t == "sound").map_or(1.0, |d| d.1);
        let mut set: Vec<(String, f32)> = Vec::new();
        for (tag, &v) in &self.sound_volumes {
            set.push((format!("sound/{tag}"), v * sound_duck));
        }
        if let Some(d) = &self.ducking {
            for (i, ch) in d.table.channels.iter().enumerate() {
                if ch != "sound" {
                    let v = ducked.iter().find(|(t, _)| t == ch).map_or((d.base[i] * d.current[i]).clamp(0.0, 1.0), |x| x.1);
                    set.push((format!("music/{ch}"), v));
                }
            }
        }
        for (key, v) in set {
            if self.applied.get(&key) == Some(&v) {
                continue;
            }
            self.applied.insert(key.clone(), v);
            if let Some(tag) = key.strip_prefix("sound/") {
                self.sound.set_volume(&mut self.driver, tag, v);
            } else if let Some(ch) = key.strip_prefix("music/") {
                self.music.set_volume(&mut self.driver, ch, v);
            }
        }
    }

    /// Listener position and direction (z up).
    pub fn set_listener(&mut self, pos: Vec3, dir: Vec3, up: Vec3) {
        self.sound.set_listener(&mut self.driver, pos, dir, up);
    }

    /// The audibility factor from the render camera (exe 0x49d4e0).
    pub fn set_camera(&mut self, camera: Option<Vec3>) {
        self.sound.set_audibility(camera.map(|c| {
            Box::new(move |p: Vec3, min: f32, max: f32| crate::manager::camera_audibility(c, p, min, max)) as crate::manager::Audibility
        }));
    }

    /// A 2-D sound such as an interface click (`interface/...`).
    pub fn play_2d(&mut self, name: &str, looped: bool) -> SoundHandle {
        self.sound.start_2d(&mut self.driver, name, looped)
    }

    /// A 3-D sound at `pos`.
    pub fn play_3d(&mut self, name: &str, pos: Vec3, looped: bool) -> SoundHandle {
        self.sound.start_3d(&mut self.driver, name, pos, looped)
    }

    /// A playlist template: one desc by `rand() % n` (exe 0x496430, always
    /// random from its one caller 0x67a835), 3-D at `pos` when the desc is
    /// positional, else 2-D (0x67a800).
    pub fn play_template(&mut self, template: &str, pos: Vec3) -> SoundHandle {
        let Some(d) = self.defs.playlists.choose(template, true, &mut self.crt).cloned() else { return INVALID };
        if d.posi {
            self.play_3d(&d.name, pos, d.looped)
        } else {
            self.play_2d(&d.name, d.looped)
        }
    }

    /// The playlist of an effect (snd_effect.xml).
    pub fn play_effect(&mut self, effect: &str, pos: Vec3) -> SoundHandle {
        match self.defs.effects.playlist(effect).map(str::to_owned) {
            Some(p) => self.play_template(&p, pos),
            None => INVALID,
        }
    }

    /// A weapon hitting an armour material (snd_material_playlists.xml).
    pub fn play_hit(&mut self, weapon: &str, armour: &str, pos: Vec3) -> SoundHandle {
        match self.defs.materials.as_ref().and_then(|m| m.playlist(weapon, armour)).map(str::to_owned) {
            Some(p) => self.play_template(&p, pos),
            None => INVALID,
        }
    }

    /// A unit's ask for an event (ask.xml), at the unit.
    pub fn play_ask(&mut self, unit: &str, event: &str, pos: Vec3) -> SoundHandle {
        let name = self.defs.asks.event(unit, event).and_then(|e| e.choose(&mut self.sound.rng)).map(str::to_owned);
        match name {
            Some(n) => self.play_3d(&n, pos, false),
            None => INVALID,
        }
    }

    pub fn stop(&mut self, h: SoundHandle) {
        self.sound.stop(&mut self.driver, h);
    }

    pub fn is_playing(&self, h: SoundHandle) -> bool {
        self.sound.is_playing(&self.driver, h)
    }

    pub fn update_position(&mut self, h: SoundHandle, pos: Vec3) {
        self.sound.update_position(&mut self.driver, h, pos);
    }

    /// Start a music file on a channel of music.set.
    pub fn music_play(&mut self, channel: &str, name: &str, looped: bool, fade: f32) -> Result<(), AudioError> {
        self.music.play(&mut self.driver, channel, name, looped, fade)
    }

    pub fn music_stop(&mut self, channel: &str, name: Option<&str>, fade: f32) {
        self.music.stop(&mut self.driver, channel, name, fade);
    }

    /// Mission or menu music: a track list with pauses.
    pub fn play_music(&mut self, req: MusicRequest) {
        self.main_music.request(&mut self.music, &mut self.driver, req);
    }

    /// Mission `action` music: one track that interrupts the playlist.
    pub fn play_action_music(&mut self, track: &str, fade_in: f32, fade_out: f32) {
        self.main_music.action(&mut self.music, &mut self.driver, track, fade_in, fade_out);
    }

    pub fn stop_music(&mut self, fade: f32) {
        self.main_music.stop(&mut self.music, &mut self.driver, fade);
    }

    /// Looping ambience ("Play ambient"); replaces the previous one.
    pub fn play_ambient(&mut self, name: &str, fade: f32) -> Result<(), AudioError> {
        let path = crate::music::track_path(name);
        if self.ambient.as_deref() == Some(path.as_str()) {
            return Ok(());
        }
        if let Some(old) = self.ambient.take() {
            self.music.stop(&mut self.driver, "ambience", Some(&old), fade);
        }
        self.music.play(&mut self.driver, "ambience", &path, true, fade)?;
        self.ambient = Some(path);
        Ok(())
    }

    /// Something is playing on the message channel (the voice notifier's
    /// channel check, 0x4947f0: the channel's handle +0x68 is set).
    pub fn message_playing(&self) -> bool {
        self.music.is_active(&self.driver, "message")
    }

    /// A voice message (`music/voice/#<id>.mp3`) on the message channel;
    /// it ducks the other channels while it plays.
    pub fn play_message(&mut self, name: &str) -> Result<(), AudioError> {
        self.music.play(&mut self.driver, "message", name, false, 0.0)
    }

    /// A PCM stream played at `volume` outside every channel, for a
    /// movie's sound track. Push interleaved frames into the writer;
    /// close it at the end.
    pub fn open_stream(&mut self, rate: u32, channels: u16, volume: f32) -> (StreamId, StreamWriter) {
        let (w, r) = push_stream(rate, channels);
        let v = self.driver.alloc_extra();
        self.driver.set_source(v, Source::Stream(Box::new(r)));
        self.driver.set_volume(v, volume, volume);
        self.driver.start(v);
        self.streams.push(v);
        (StreamId(v), w)
    }

    pub fn stream_volume(&mut self, id: StreamId, volume: f32) {
        self.driver.set_volume(id.0, volume, volume);
    }

    /// Still playing (queued data left, or not closed yet).
    pub fn stream_playing(&self, id: StreamId) -> bool {
        self.streams.contains(&id.0) && self.driver.is_playing(id.0)
    }

    pub fn close_stream(&mut self, id: StreamId) {
        if let Some(i) = self.streams.iter().position(|&v| v == id.0) {
            self.streams.swap_remove(i);
            self.driver.end(id.0);
            self.driver.release(id.0);
        }
    }

    /// Focus loss: pause or resume everything.
    pub fn pause(&mut self, paused: bool) {
        self.sound.pause(&mut self.driver, paused);
        self.music.pause(&mut self.driver, paused);
    }

    /// One game frame of `dt` seconds.
    pub fn update(&mut self, dt: f32) {
        self.sound.quant(&mut self.driver, dt as f64 * 1000.0);
        self.music.update(&mut self.driver, dt);
        self.main_music.update(&mut self.music, &mut self.driver, &mut self.sound.rng, dt);
        self.music.events.clear();
        if let Some(d) = self.ducking.as_mut() {
            let active: Vec<bool> = d.table.channels.iter().map(|c| self.music.is_active(&self.driver, c)).collect();
            let v = d.update(&active, dt);
            self.apply_volumes(&v);
        }
        for i in (0..self.streams.len()).rev() {
            let v = self.streams[i];
            if !self.driver.is_playing(v) {
                self.streams.swap_remove(i);
                self.driver.release(v);
            }
        }
    }

    /// Mix interleaved stereo at the driver rate.
    pub fn render(&mut self, out: &mut [i16]) {
        self.driver.render(out);
    }

    /// Run `frames` output frames as 60 Hz game frames (update, then mix).
    pub fn render_offline(&mut self, frames: usize) -> Vec<i16> {
        let mut out = vec![0i16; frames * 2];
        let mut done = 0;
        while done < frames {
            let n = OFFLINE_FRAME.min(frames - done);
            self.update(n as f32 / self.driver.rate as f32);
            self.render(&mut out[done * 2..(done + n) * 2]);
            done += n;
        }
        out
    }
}

/// Encode rendered output as a 16-bit stereo WAV file.
pub fn to_wav(rate: u32, pcm: &[i16]) -> Vec<u8> {
    crate::wav::write_i16(rate, 2, pcm)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::defs::{Catalog, FolderSettings, SoundSet};

    fn engine() -> Engine {
        let mut d = SoundDefs::default();
        d.sound_set = SoundSet::parse(b"{percent \"sfx\" 63 32}{percent \"interface\" 9 32}{loudness \"default\" 15 100}").unwrap();
        d.folder_sets.insert("".into(), FolderSettings::parse(b"{tag sfx}{loudness \"default\"}").unwrap());
        d.folder_sets.insert("interface".into(), FolderSettings::parse(b"{tag interface}").unwrap());
        d.catalog = Catalog::from_names(["sound/interface/click.wav", "sound/world/boom.wav"]);
        d.options.master = 1.0;
        d.options.interface = 1.0;
        d.options.sfx = 0.5;
        let loader: Loader = Arc::new(|_name: &str| Ok(crate::wav::write_i16(44_100, 1, &vec![8192i16; 4410])));
        Engine::new(Arc::new(d), loader, SoundConfig::default())
    }

    #[test]
    fn interface_click_is_centred_2d() {
        let mut e = engine();
        let h = e.play_2d("interface/click", false);
        assert_ne!(h, INVALID);
        let pcm = e.render_offline(1000);
        assert_eq!((pcm[100], pcm[101]), (8192, 8192));
    }

    #[test]
    fn world_sound_pans_and_follows_volume() {
        let mut e = engine();
        e.set_listener([0.0; 3], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]);
        // to the listener's right: Miles' right is up x face, so facing +x
        // with z up it is +y
        let h = e.play_3d("world/boom", [0.0, 5.0, 0.0], false);
        assert_ne!(h, INVALID);
        let pcm = e.render_offline(2000);
        let (l, r) = (pcm[2 * 1500] as i32, pcm[2 * 1500 + 1] as i32);
        assert!(r > l, "right louder: {l} {r}");
        // sfx at 0.5: the louder side is 8192 * 0.5
        assert!((r - 4096).abs() <= 2, "{r}");
    }

    #[test]
    fn rolloff_is_snd_rolloff() {
        let mut e = engine();
        // 30 m ahead, folder min 15: Miles gives 15 / ((30 - 15) * 5 + 15)
        let h = e.play_3d("world/boom", [30.0, 0.0, 0.0], false);
        assert_ne!(h, INVALID);
        e.update(0.016);
        let mut lv = [0f32; 2];
        e.driver.listener.levels([30.0, 0.0, 0.0], 15.0, 1e38, &mut lv);
        let ahead = lv[0] / (15.0 / 90.0);
        assert!((ahead - 0.9617).abs() < 1e-3, "{ahead}");
        let g = e.driver.gains(0);
        assert_eq!(g[0], crate::miles::gain_q11(lv[0] as f64 * 0.5));
    }

    #[test]
    fn pushed_stream_plays() {
        let mut e = engine();
        let (id, w) = e.open_stream(44_100, 2, 1.0);
        w.push(&[1000, -1000, 2000, -2000]);
        w.close();
        let pcm = e.render_offline(4);
        assert_eq!(&pcm[..4], &[1000, -1000, 2000, -2000]);
        e.update(0.016);
        assert!(!e.stream_playing(id));
    }
}
