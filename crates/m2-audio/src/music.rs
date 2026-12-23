//! Music: the streamed channels of audio.dll (`xAudio::xMusic::eManager`),
//! the game's track sequencer for mission music (exe 0x494b80..0x494ed0)
//! and the ducking controller (exe 0x49a7c0..0x49b6b0).

use crate::defs::DuckingTable;
use crate::manager::Loader;
use crate::mixer::{Driver, Source, VoiceId};
use crate::rng::StdRandom;
use crate::stream::{Mp3Stream, PcmStream};
use crate::AudioError;

/// Normalise a music name as the game writes it (`/music/a.mp3`).
/// The exe also names tracks without the extension
/// (`/music/main_menu_music`); those are MP3 files.
pub fn music_path(name: &str) -> String {
    let n = name.trim().trim_start_matches(['/', '\\']).replace('\\', "/").to_ascii_lowercase();
    let mut n = if n.contains('/') { n } else { format!("music/{n}") };
    if !n.rsplit('/').next().unwrap_or("").contains('.') {
        n.push_str(".mp3");
    }
    n
}

#[derive(Debug, Clone, PartialEq)]
pub struct MusicChannel {
    pub tag: String,
    pub volume: f32,
}

struct Slot {
    channel: usize,
    name: String,
    voice: VoiceId,
    active: bool,
    looping: bool,
    /// Fade level (+0x34).
    vol: f32,
    /// Fade speed per second (+0x38): 1/fade in, -1/fade out.
    rate: f32,
    paused: bool,
}

/// Something the music code reports back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MusicEvent {
    /// A non-looping stream reached its end (event 0x2723).
    Finished { channel: String, name: String },
}

/// The music manager: named streams on channels from music.set.
pub struct MusicManager {
    pub channels: Vec<MusicChannel>,
    slots: Vec<Slot>,
    loader: Loader,
    pub events: Vec<MusicEvent>,
    paused: bool,
}

impl MusicManager {
    pub fn new(channels: &[String], loader: Loader) -> Self {
        MusicManager {
            channels: channels.iter().map(|t| MusicChannel { tag: t.to_ascii_lowercase(), volume: 1.0 }).collect(),
            slots: Vec::new(),
            loader,
            events: Vec::new(),
            paused: false,
        }
    }

    pub fn channel_index(&self, tag: &str) -> Option<usize> {
        self.channels.iter().position(|c| c.tag.eq_ignore_ascii_case(tag))
    }

    fn apply(drv: &mut Driver, s: &Slot, ch: f32) {
        let v = (s.vol * ch).clamp(0.0, 1.0);
        drv.set_volume(s.voice, v, v);
    }

    /// `SetVolume(channel, v)`: every stream of the channel plays at its
    /// fade level times `v`.
    pub fn set_volume(&mut self, drv: &mut Driver, tag: &str, v: f32) {
        let Some(c) = self.channel_index(tag) else { return };
        self.channels[c].volume = v;
        for s in self.slots.iter().filter(|s| s.channel == c && s.active) {
            Self::apply(drv, s, v);
        }
    }

    pub fn channel_volume(&self, tag: &str) -> Option<f32> {
        self.channel_index(tag).map(|c| self.channels[c].volume)
    }

    fn find(&self, c: usize, name: &str) -> Option<usize> {
        self.slots.iter().position(|s| s.channel == c && s.name == name)
    }

    fn start_slot(&mut self, drv: &mut Driver, i: usize, looped: bool, fade: f32) {
        let ch = self.channels[self.slots[i].channel].volume;
        let focus_paused = self.paused;
        let s = &mut self.slots[i];
        s.looping = looped;
        if !s.active {
            drv.start(s.voice);
            s.vol = 0.0;
        }
        drv.set_loop(s.voice, looped);
        if focus_paused {
            drv.pause(s.voice, true);
        }
        s.paused = false;
        if fade <= 0.0 {
            s.vol = 1.0;
            s.rate = 0.0;
        } else {
            s.rate = 1.0 / fade;
        }
        s.active = true;
        Self::apply(drv, s, ch);
    }

    /// `Play` (0x100104e0 / 0x1000f350): start `name` on `channel`, fading
    /// in over `fade` seconds. Playing it again while it fades out turns it
    /// back up without restarting.
    pub fn play(&mut self, drv: &mut Driver, channel: &str, name: &str, looped: bool, fade: f32) -> Result<(), AudioError> {
        let c = self.channel_index(channel).ok_or_else(|| AudioError::Format(format!("no music channel '{channel}'")))?;
        let path = music_path(name);
        let i = match self.find(c, &path) {
            Some(i) => i,
            None => {
                let data = (self.loader)(&path)?;
                let st = Mp3Stream::new(data)?;
                let voice = drv.alloc_extra();
                drv.set_source(voice, Source::Stream(Box::new(st)));
                self.slots.push(Slot { channel: c, name: path, voice, active: false, looping: false, vol: 0.0, rate: 0.0, paused: false });
                self.slots.len() - 1
            }
        };
        self.start_slot(drv, i, looped, fade);
        Ok(())
    }

    /// Play PCM pushed from elsewhere (a movie's sound track) on a channel.
    pub fn play_stream(&mut self, drv: &mut Driver, channel: &str, tag: &str, stream: Box<dyn PcmStream>, fade: f32) -> Result<(), AudioError> {
        let c = self.channel_index(channel).ok_or_else(|| AudioError::Format(format!("no music channel '{channel}'")))?;
        if let Some(i) = self.find(c, tag) {
            self.remove(drv, i);
        }
        let voice = drv.alloc_extra();
        drv.set_source(voice, Source::Stream(stream));
        self.slots.push(Slot { channel: c, name: tag.to_owned(), voice, active: false, looping: false, vol: 0.0, rate: 0.0, paused: false });
        let i = self.slots.len() - 1;
        self.start_slot(drv, i, false, fade);
        Ok(())
    }

    fn remove(&mut self, drv: &mut Driver, i: usize) {
        let s = self.slots.swap_remove(i);
        drv.end(s.voice);
        drv.release(s.voice);
    }

    /// `Stop` (0x1000fab0): stop the channel's streams (or only `name`),
    /// fading out over `fade` seconds; without a fade the stream is paused
    /// where it is.
    pub fn stop(&mut self, drv: &mut Driver, channel: &str, name: Option<&str>, fade: f32) {
        let Some(c) = self.channel_index(channel) else { return };
        let path = name.map(music_path);
        for s in self.slots.iter_mut() {
            if s.channel != c || !s.active {
                continue;
            }
            if let Some(p) = &path {
                if &s.name != p && s.name != name.unwrap_or_default() {
                    continue;
                }
            }
            s.active = false;
            s.looping = false;
            drv.set_loop(s.voice, false);
            if fade <= 0.0 {
                drv.pause(s.voice, true);
                s.paused = true;
                s.vol = 0.0;
                s.rate = 0.0;
                drv.set_volume(s.voice, 0.0, 0.0);
            } else {
                s.rate = -1.0 / fade;
            }
        }
    }

    /// Something audible is playing on the channel.
    pub fn is_active(&self, drv: &Driver, tag: &str) -> bool {
        let Some(c) = self.channel_index(tag) else { return false };
        self.slots.iter().any(|s| s.channel == c && s.active && drv.is_playing(s.voice))
    }

    /// Names playing on a channel.
    pub fn playing(&self, drv: &Driver, tag: &str) -> Vec<String> {
        let Some(c) = self.channel_index(tag) else { return Vec::new() };
        self.slots.iter().filter(|s| s.channel == c && s.active && drv.is_playing(s.voice)).map(|s| s.name.clone()).collect()
    }

    /// Focus loss pauses every stream (events 0x12/0x13, 0x1000fc90).
    pub fn pause(&mut self, drv: &mut Driver, paused: bool) {
        self.paused = paused;
        for s in &self.slots {
            if !s.paused {
                drv.pause(s.voice, paused);
            }
        }
    }

    /// Per-frame fades (0x1000ef10). Finished streams are reported in
    /// [`MusicManager::events`] (the caller clears them).
    pub fn update(&mut self, drv: &mut Driver, dt: f32) {
        let mut i = 0;
        while i < self.slots.len() {
            let ch = self.channels[self.slots[i].channel].volume;
            let (voice, paused, active) = (self.slots[i].voice, self.slots[i].paused, self.slots[i].active);
            if !drv.is_playing(voice) && !paused {
                // ran out (also a looping stream that cannot rewind)
                if active {
                    let s = &self.slots[i];
                    self.events.push(MusicEvent::Finished { channel: self.channels[s.channel].tag.clone(), name: s.name.clone() });
                }
                self.remove(drv, i);
                continue;
            }
            let s = &mut self.slots[i];
            let mut gone = false;
            if s.rate != 0.0 {
                s.vol += dt * s.rate;
                if s.rate > 0.0 && s.vol >= 1.0 {
                    s.vol = 1.0;
                    s.rate = 0.0;
                } else if s.rate < 0.0 && s.vol <= 0.0 {
                    s.vol = 0.0;
                    s.rate = 0.0;
                    s.active = false;
                    gone = true;
                }
                if !gone {
                    Self::apply(drv, s, ch);
                }
            }
            if gone {
                self.remove(drv, i);
                continue;
            }
            i += 1;
        }
    }
}

/// A track name as the mission actions and the sequencer use it: the
/// extension is dropped (`xIo::GetItem(name, 3)`, exe 0x6e8120) and `.mp3`
/// appended when the track starts (exe 0x495200). So the two missions that
/// name `.ogg` ambience still play the MP3 files.
pub fn track_path(name: &str) -> String {
    let p = music_path(name);
    let stem = match p.rfind('.') {
        Some(i) if !p[i..].contains('/') => &p[..i],
        _ => &p,
    };
    format!("{stem}.mp3")
}

/// A mission's "Play music" action, or the menu playlist.
#[derive(Debug, Clone, PartialEq)]
pub struct MusicRequest {
    pub tracks: Vec<String>,
    /// Seconds of silence between tracks, drawn from [min, max).
    pub pause_min: f32,
    pub pause_max: f32,
    /// Not read by [`MusicPlayer`]: playlist tracks fade in over 0.1 s and
    /// out over 0.1 s (0x495200, 0x494b80).
    pub fade_in: f32,
    pub fade_out: f32,
}

/// The game's track sequencer `M2Music` slot (ctor 0x494980): slot 0 holds
/// the `action` track (`sc_play_action_music` 0x6e8120 → 0x494d50, with its
/// fade in and out), slots 1.. the `fallback` playlist
/// (`sc_play_fallback_music` 0x6e8490 → 0x494ed0, with its pauses). Traced:
/// same-request detection (0x4948e0, 0x494d50), the stop-and-wait on a new
/// request (0x494b80: the action's fade out while it plays, else 0.1 s),
/// the advance (0x494c90: action → first playlist track after 0.0001 s,
/// then round the playlist with a random pause from the std.dll generator,
/// 0x494aa0, at least 0.0001 s) and the track start (0x495200: the action
/// fades in over its Fade_in, playlist tracks over 0.1 s). The timer is a
/// linear ramp of a 0/1 phase as in the original (+0x58..+0x64).
pub struct MusicPlayer {
    pub channel: String,
    req: Option<MusicRequest>,
    /// Slot 0: the action track, its fade in and fade out.
    action: Option<(String, f32, f32)>,
    /// -1 before the first request, 0 the action, else the playlist track
    /// (1-based).
    index: i32,
    phase: f32,
    target: f32,
    rate: f32,
    remaining: f32,
    current: Option<String>,
    waiting: bool,
}

impl MusicPlayer {
    pub fn new(channel: &str) -> Self {
        MusicPlayer { channel: channel.to_owned(), req: None, action: None, index: -1, phase: 0.0, target: 0.0, rate: 0.0, remaining: 0.0, current: None, waiting: false }
    }

    fn set_timer(&mut self, t: f32) {
        let to = 1.0 - self.phase;
        if t > 0.0 {
            self.remaining = t;
            self.target = to;
            self.rate = (to - self.phase) / t;
        } else {
            self.phase = to;
            self.target = to;
            self.remaining = 0.0;
        }
        self.waiting = true;
    }

    pub fn current(&self) -> Option<&str> {
        self.current.as_deref()
    }

    /// 0x494b80: stop the playing track, the action's fade out when it is
    /// the action, else 0.1 s, and wait that long.
    fn stop_current(&mut self, mm: &mut MusicManager, drv: &mut Driver) {
        if let Some(c) = self.current.take() {
            let fade = match (&self.action, self.index) {
                (Some(a), 0) => a.2,
                _ => 0.1,
            };
            mm.stop(drv, &self.channel, Some(&c), fade);
            self.set_timer(fade);
        }
    }

    /// The `fallback` playlist; the same request again changes nothing. A
    /// playing action track goes on and the playlist follows it.
    pub fn request(&mut self, mm: &mut MusicManager, drv: &mut Driver, req: MusicRequest) {
        if let Some(r) = &self.req {
            if r.tracks == req.tracks && (r.pause_min - req.pause_min).abs() < 1e-5 && (r.pause_max - req.pause_max).abs() < 1e-5 {
                return;
            }
        }
        if self.index == -1 {
            self.set_timer(0.0001);
        }
        if self.index > 0 {
            self.stop_current(mm, drv);
        }
        self.index = (self.index != 0) as i32;
        self.req = Some(req);
    }

    /// An `action` track: stops what plays (after its fade) and plays once,
    /// then the playlist starts again from its first track. The same track
    /// and fades again change nothing (0x494d50).
    pub fn action(&mut self, mm: &mut MusicManager, drv: &mut Driver, track: &str, fade_in: f32, fade_out: f32) {
        if let Some(a) = &self.action {
            if a.0 == track && (a.1 - fade_in).abs() <= 1e-5 && (a.2 - fade_out).abs() <= 1e-5 {
                return;
            }
        }
        self.set_timer(0.0001);
        self.stop_current(mm, drv);
        self.index = 0;
        self.action = Some((track.to_owned(), fade_in, fade_out));
    }

    /// Stop the music.
    pub fn stop(&mut self, mm: &mut MusicManager, drv: &mut Driver, fade: f32) {
        if let Some(c) = self.current.take() {
            mm.stop(drv, &self.channel, Some(&c), fade);
        }
        self.req = None;
        self.action = None;
        self.index = -1;
        self.waiting = false;
    }

    /// 0x494c90: the next track, after 0.0001 s from the action or a pause
    /// drawn from the playlist's range.
    fn advance(&mut self, rng: &mut StdRandom) {
        self.current = None;
        let n = self.req.as_ref().map_or(0, |r| r.tracks.len()) as i32 + 1;
        let prev = self.index;
        if prev == -1 {
            self.index = 0;
            self.set_timer(0.0);
            return;
        }
        if n <= 1 {
            // An empty playlist (one empty slot): nothing more plays.
            self.index = 1;
            self.waiting = false;
            return;
        }
        self.index = if prev + 1 >= n { 1 } else { prev + 1 };
        let t = if prev == 0 {
            0.0001
        } else {
            let (lo, hi) = self.req.as_ref().map_or((0.0, 0.0), |r| (r.pause_min, r.pause_max));
            let p = rng.range(lo, hi);
            if p < 0.0001 {
                0.0001
            } else {
                p
            }
        };
        self.set_timer(t);
    }

    /// The track in the current slot and its fade in (0x495200).
    fn slot(&self) -> Option<(String, f32)> {
        if self.index == 0 {
            return self.action.as_ref().map(|a| (track_path(&a.0), a.1));
        }
        let r = self.req.as_ref()?;
        r.tracks.get((self.index - 1) as usize).map(|t| (track_path(t), 0.1))
    }

    /// Call after [`MusicManager::update`] and before its events are
    /// cleared.
    pub fn update(&mut self, mm: &mut MusicManager, drv: &mut Driver, rng: &mut StdRandom, dt: f32) {
        if self.req.is_none() && self.action.is_none() {
            return;
        }
        if let Some(c) = &self.current {
            let ended = mm.events.iter().any(|e| match e {
                MusicEvent::Finished { channel, name } => channel.eq_ignore_ascii_case(&self.channel) && name == c,
            });
            if ended {
                self.advance(rng);
            }
        }
        if self.waiting {
            if self.remaining > 0.0 {
                self.phase += self.rate * dt;
                self.remaining -= dt;
            }
            if self.remaining <= 0.0 {
                self.phase = self.target;
                self.waiting = false;
                if self.index >= 0 && self.current.is_none() {
                    match self.slot() {
                        Some((name, fade)) => match mm.play(drv, &self.channel, &name, false, fade) {
                            Ok(()) => self.current = Some(name),
                            // The original waits for ever on a missing
                            // file; this moves on [I].
                            Err(_) => self.advance(rng),
                        },
                        // No action track in slot 0: on to the playlist.
                        None if self.index == 0 => self.advance(rng),
                        None => {}
                    }
                }
            }
        }
    }

    /// The slot playing or next (-1, 0 action, 1.. playlist).
    pub fn index(&self) -> i32 {
        self.index
    }
}

/// Ducking: while a channel is active, the others are turned down by the
/// factors of ducking.xml, ramping over `duck_in` (down) or `duck_out` (up)
/// seconds (exe 0x49a980, 0x49ac90).
pub struct Ducking {
    pub table: DuckingTable,
    /// Volume before ducking of each row (the option volume).
    pub base: Vec<f32>,
    pub current: Vec<f32>,
    target: Vec<f32>,
    rate: Vec<f32>,
    remaining: Vec<f32>,
    pub duck_in: f32,
    pub duck_out: f32,
}

impl Ducking {
    pub fn new(table: DuckingTable, duck_in: f32, duck_out: f32) -> Self {
        let n = table.channels.len();
        Ducking { table, base: vec![1.0; n], current: vec![1.0; n], target: vec![1.0; n], rate: vec![0.0; n], remaining: vec![0.0; n], duck_in, duck_out }
    }

    pub fn row(&self, tag: &str) -> Option<usize> {
        self.table.channels.iter().position(|c| c.eq_ignore_ascii_case(tag))
    }

    /// Step by `dt` seconds given which rows are active; returns the volume
    /// of every row, `clamp(base * duck, 0, 1)`.
    pub fn update(&mut self, active: &[bool], dt: f32) -> Vec<(String, f32)> {
        let n = self.table.channels.len();
        let mut out = Vec::with_capacity(n);
        for i in 0..n {
            let mut t = 1.0f32;
            for j in 0..n {
                if active.get(j).copied().unwrap_or(false) {
                    t = t.min(self.table.factor[i][j]);
                }
            }
            if (t - self.target[i]).abs() >= 1e-5 {
                let time = if t < self.target[i] { self.duck_in } else { self.duck_out };
                self.target[i] = t;
                if time > 0.0 {
                    self.remaining[i] = time;
                    self.rate[i] = (t - self.current[i]) / time;
                } else {
                    self.remaining[i] = 0.0;
                    self.current[i] = t;
                }
            }
            if self.remaining[i] > 0.0 {
                self.current[i] += self.rate[i] * dt;
                self.remaining[i] -= dt;
                if self.remaining[i] <= 0.0 {
                    self.current[i] = self.target[i];
                }
            }
            out.push((self.table.channels[i].clone(), (self.base[i] * self.current[i]).clamp(0.0, 1.0)));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table() -> DuckingTable {
        let names = ["main_music", "ambience", "message", "log", "sound"];
        let f = [[1.0, 1.0, 0.5, 1.0, 1.0], [1.0, 1.0, 0.6, 1.0, 1.0], [1.0; 5], [1.0, 1.0, 0.1, 1.0, 1.0], [1.0, 1.0, 0.3, 0.3, 1.0]];
        DuckingTable { channels: names.iter().map(|s| s.to_string()).collect(), factor: f.iter().map(|r| r.to_vec()).collect() }
    }

    #[test]
    fn ducking_ramps() {
        let mut d = Ducking::new(table(), 0.5, 2.0);
        d.base[0] = 0.8;
        let act = [false, false, true, false, false];
        let v = d.update(&act, 0.25);
        assert!((d.current[0] - 0.75).abs() < 1e-6, "{}", d.current[0]);
        assert!((v[0].1 - 0.6).abs() < 1e-6);
        d.update(&act, 0.25);
        assert_eq!(d.current[0], 0.5);
        assert_eq!(d.current[4], 0.3);
        // back up over duck_out
        let idle = [false; 5];
        d.update(&idle, 1.0);
        assert!((d.current[0] - 0.75).abs() < 1e-6);
        d.update(&idle, 1.0);
        assert_eq!(d.current[0], 1.0);
    }

    #[test]
    fn paths() {
        assert_eq!(music_path("/Music/A.mp3"), "music/a.mp3");
        assert_eq!(music_path("b.mp3"), "music/b.mp3");
        assert_eq!(music_path("/music/main_menu_music"), "music/main_menu_music.mp3");
        assert_eq!(track_path("/music/ambient/amb_mixed1.ogg"), "music/ambient/amb_mixed1.mp3");
        assert_eq!(track_path("/music/ge1.mp3"), "music/ge1.mp3");
    }
}
