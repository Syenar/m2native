//! The sound manager of audio.dll (`xAudio::xSound::eManager`): channels
//! with volumes and voice quotas, folders with their files and shuffle bags,
//! sound instances, and the per-frame voice management (`Quant`,
//! 0x1000d140) that decides which 3-D sounds get one of the Miles voices.

use std::collections::HashMap;
use std::sync::Arc;

use crate::defs::{FolderInfo, SoundDefs};
use crate::miles::Vec3;
use crate::mixer::{Driver, Source, VoiceId};
use crate::msvc_sort;
use crate::rng::StdRandom;
use crate::sound::Sound;
use crate::AudioError;

/// A sound instance handle: slot index in the low 16 bits, serial above.
pub type SoundHandle = u32;
pub const INVALID: SoundHandle = u32::MAX;

/// `Alloc` flags (0x1000caf0).
pub const PLAY: u32 = 1;
pub const LOOP: u32 = 2;
/// 2-D: no position, the 2-D pool, never virtualised.
pub const AMBIENT: u32 = 4;

// slot flags (+0x30)
const F_PLAY: u8 = 0x01;
const F_LOOP: u8 = 0x02;
const F_PENDING: u8 = 0x04;
const F_HELD: u8 = 0x08;

/// Settings of the sound code, with the shipped values.
#[derive(Debug, Clone, PartialEq)]
pub struct SoundConfig {
    /// The `max_buffers` option (DDA enum, default 32); the 3-D pool size.
    pub max_buffers: usize,
    /// `maxAmbientBuffers` (0x10016138 = 5), the 2-D pool size.
    pub max_ambient_buffers: usize,
    /// What Miles reports as "Maximum supported samples", when it does: the
    /// 3-D pool is then capped at that minus 4 (0x1000e870).
    pub max_supported_samples: Option<usize>,
    /// `snd_rolloff` (0x10016844).
    pub rolloff: f32,
    /// `snd_useMaxDistance` (0x10016874): give Miles the folder's max
    /// distance instead of "infinite".
    pub use_max_distance: bool,
    /// `snd_cutoffPart` (0x100168b8).
    pub cutoff_part: f32,
    /// `snd_keepTime` in ms (0x100168e8).
    pub keep_time: f32,
    /// `snd_antiReverbThreshold` in ms (0x10016918).
    pub anti_reverb: i32,
    /// `snd_updatesPerSec` (0x10016130): how often volumes are refreshed
    /// through the audibility handler.
    pub updates_per_sec: i32,
    /// `snd_disable` (0x10016948).
    pub disabled: bool,
    /// The `frequency` option (44_khz).
    pub rate: u32,
}

impl Default for SoundConfig {
    fn default() -> Self {
        SoundConfig {
            max_buffers: 32,
            max_ambient_buffers: 5,
            max_supported_samples: None,
            rolloff: 5.0,
            use_max_distance: false,
            cutoff_part: 0.5,
            keep_time: 200.0,
            anti_reverb: 100,
            updates_per_sec: 3,
            disabled: false,
            rate: 44_100,
        }
    }
}

impl SoundConfig {
    /// 3-D and 2-D pool sizes.
    pub fn pools(&self) -> (usize, usize) {
        let n3 = match self.max_supported_samples {
            Some(s) if s > 0 => self.max_buffers.min(s.saturating_sub(4)),
            _ => self.max_buffers,
        };
        (n3, self.max_ambient_buffers)
    }
}

/// A channel at run time.
#[derive(Debug, Clone, PartialEq)]
pub struct Channel {
    pub tag: String,
    /// Starts at 0.5 (LoadLocal) until the game applies the options.
    pub volume: f32,
    pub share: f32,
    pub cap: i32,
    quota: i32,
}

#[derive(Debug, Clone)]
struct FileEntry {
    name: String,
    /// Per-file volume (+0x20); nothing in the data sets it.
    volume: f32,
    /// Voices granted this Quant.
    count: i32,
    /// Start positions (ms) of the voices granted this Quant.
    granted: Vec<i32>,
}

#[derive(Debug, Clone)]
struct Folder {
    info: FolderInfo,
    channel: usize,
    files: Vec<FileEntry>,
    bag: usize,
}

#[derive(Debug, Clone)]
struct Slot {
    serial: u16,
    allocated: bool,
    flags: u8,
    ambient: bool,
    folder: usize,
    file: String,
    sound: Arc<Sound>,
    channel: usize,
    base: f32,
    /// The eBuffer volume (clamped to [0, 1]).
    volume: f32,
    position: Vec3,
    min: f32,
    max: f32,
    voice: Option<VoiceId>,
    /// eBuffer "playing" bit.
    playing: bool,
}

/// Reads a file from the game data by its normalised name.
pub type Loader = Arc<dyn Fn(&str) -> Result<Vec<u8>, AudioError> + Send + Sync>;

/// `handler(position, folder min, folder max) -> factor` (the game's is at
/// exe 0x49d4e0, see [`camera_audibility`]).
pub type Audibility = Box<dyn Fn(Vec3, f32, f32) -> f32 + Send>;

/// The game's audibility handler (exe 0x49d4e0): with `t = (|camera -
/// pos|^2 - min^2) / (max^2 - min^2)`, 1 when `t < 0`, else `1 - min(t, 1)`.
/// `camera` is the render camera's origin, not the listener.
pub fn camera_audibility(camera: Vec3, pos: Vec3, min: f32, max: f32) -> f32 {
    let d2: f64 = (0..3).map(|i| (camera[i] as f64 - pos[i] as f64).powi(2)).sum();
    let t = ((d2 - min as f64 * min as f64) / (max as f64 * max as f64 - min as f64 * min as f64)) as f32;
    if t < 0.0 {
        1.0
    } else {
        1.0 - t.min(1.0)
    }
}

/// Where app.dll puts the listener (0x1000dc40): between two camera points
/// `a` and `b` by the camera angle `v`: `k = 0.1` for `v <= 0`,
/// `v * 0.50929576 + 0.1` below pi/2, else 0.9.
pub fn listener_between(a: Vec3, b: Vec3, v: f32) -> Vec3 {
    let k = if v <= 0.0 {
        0.1
    } else if v < std::f32::consts::FRAC_PI_2 {
        v * 0.509_295_76 + 0.1
    } else {
        0.9
    };
    [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k, a[2] + (b[2] - a[2]) * k]
}

#[derive(Debug, Clone, Copy)]
struct Candidate {
    handle: SoundHandle,
    atten: f32,
    progress: f32,
    priority: i32,
    looping: bool,
}

/// The comparator of Quant's sort: louder first (attenuations within 1e-5
/// tie), then higher priority, then (when neither loops) less progress,
/// then older instance.
fn candidate_less(a: &Candidate, b: &Candidate) -> bool {
    if ((a.atten - b.atten) as f64).abs() > 1e-5 {
        return a.atten > b.atten;
    }
    if a.priority != b.priority {
        return a.priority > b.priority;
    }
    if !a.looping && !b.looping {
        return a.progress < b.progress;
    }
    (a.handle >> 16) < (b.handle >> 16)
}

/// Instance counts, for diagnostics.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SoundStats {
    pub instances: usize,
    pub voiced: usize,
    pub pending: usize,
}

pub struct SoundManager {
    pub config: SoundConfig,
    defs: Arc<SoundDefs>,
    loader: Loader,
    pub channels: Vec<Channel>,
    folders: Vec<Folder>,
    folder_index: HashMap<String, usize>,
    buffers: HashMap<String, Arc<Sound>>,
    slots: Vec<Slot>,
    free: Vec<usize>,
    serial: u16,
    pub rng: StdRandom,
    audibility: Option<Audibility>,
    paused: bool,
    listener: [Vec3; 3],
    clock_ms: f64,
    last_refresh_ms: f64,
    pub warnings: Vec<String>,
}

fn dist2(a: Vec3, b: Vec3) -> f64 {
    (0..3).map(|i| (a[i] as f64 - b[i] as f64).powi(2)).sum()
}

impl SoundManager {
    pub fn new(defs: Arc<SoundDefs>, loader: Loader, config: SoundConfig) -> Self {
        let channels = defs
            .sound_set
            .channels
            .iter()
            .map(|c| Channel { tag: c.tag.clone(), volume: 0.5, share: c.share, cap: c.cap, quota: 0 })
            .collect();
        SoundManager {
            config,
            defs,
            loader,
            channels,
            folders: Vec::new(),
            folder_index: HashMap::new(),
            buffers: HashMap::new(),
            slots: Vec::new(),
            free: Vec::new(),
            serial: 0,
            rng: StdRandom::new(0),
            audibility: None,
            paused: false,
            listener: [[0.0; 3], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]],
            clock_ms: 0.0,
            last_refresh_ms: f64::NEG_INFINITY,
            warnings: Vec::new(),
        }
    }

    pub fn defs(&self) -> &SoundDefs {
        &self.defs
    }

    /// What `Init` (0x1000c970) sets on the provider: distance factor 1
    /// (provider +0x18, `AIL_set_3D_distance_factor`) and rolloff
    /// `snd_rolloff` (provider +0x1c, `AIL_set_3D_rolloff_factor`).
    pub fn configure_driver(&self, drv: &mut Driver) {
        drv.listener.distance_factor = 1.0;
        drv.listener.rolloff = self.config.rolloff;
    }

    pub fn set_audibility(&mut self, h: Option<Audibility>) {
        self.audibility = h;
    }

    fn audible(&self, pos: Vec3, min: f32, max: f32) -> f32 {
        self.audibility.as_ref().map_or(1.0, |h| h(pos, min, max))
    }

    /// `Listener` (0x1000b9c0) and `OnListenerChanged` (0x1000b8c0): Miles
    /// gets the position, `face = normalize(dir.x, dir.y, 0)` (or +z when
    /// that is degenerate) and `up = +z`.
    pub fn set_listener(&mut self, drv: &mut Driver, pos: Vec3, dir: Vec3, up: Vec3) {
        self.listener = [pos, dir, up];
        if self.config.disabled {
            return;
        }
        let xy2 = dir[0] as f64 * dir[0] as f64 + dir[1] as f64 * dir[1] as f64;
        let face = if xy2 <= 1e-10 {
            [0.0, 0.0, 1.0]
        } else {
            let l = xy2.sqrt();
            [(dir[0] as f64 / l) as f32, (dir[1] as f64 / l) as f32, 0.0]
        };
        drv.listener.set_orientation(face, [0.0, 0.0, 1.0]);
        drv.listener.position = pos;
    }

    pub fn listener(&self) -> [Vec3; 3] {
        self.listener
    }

    /// Channel volume (`SetVolume`, 0x1000ba90): every instance of the
    /// channel gets `file volume * channel volume`, times the audibility
    /// factor unless it is 2-D.
    pub fn set_volume(&mut self, drv: &mut Driver, tag: &str, v: f32) {
        let Some(ci) = self.channels.iter().position(|c| c.tag.eq_ignore_ascii_case(tag)) else { return };
        self.channels[ci].volume = v;
        for i in 0..self.slots.len() {
            let s = &self.slots[i];
            if !s.allocated || s.channel != ci {
                continue;
            }
            let fv = self.folders[s.folder].files.iter().find(|f| f.name == s.file).map_or(1.0, |f| f.volume);
            let base = fv * v;
            let info = &self.folders[s.folder].info;
            let vol = if s.ambient { base } else { base * self.audible(s.position, info.min, info.max) };
            let s = &mut self.slots[i];
            s.base = base;
            Self::apply_volume(drv, s, vol);
        }
    }

    pub fn channel_volume(&self, tag: &str) -> Option<f32> {
        self.channels.iter().find(|c| c.tag.eq_ignore_ascii_case(tag)).map(|c| c.volume)
    }

    fn apply_volume(drv: &mut Driver, s: &mut Slot, v: f32) {
        // eBuffer::Volume (0x1000e3e0) clamps and sets both sides
        let v = v.clamp(0.0, 1.0);
        s.volume = v;
        if let Some(id) = s.voice {
            drv.set_volume(id, v, v);
        }
    }

    fn folder(&mut self, key: &str) -> usize {
        if let Some(&i) = self.folder_index.get(key) {
            return i;
        }
        let info = self.defs.folder_info(key);
        let channel = match self.defs.sound_set.channel_index(&info.tag) {
            Some(c) => c,
            None => {
                self.warnings.push(format!("sound/{key}: unknown channel '{}', using channel 0", info.tag));
                0
            }
        };
        let files = self
            .defs
            .catalog
            .files(key)
            .iter()
            .map(|n| FileEntry { name: n.clone(), volume: 1.0, count: 0, granted: Vec::new() })
            .collect();
        self.folders.push(Folder { info, channel, files, bag: 0 });
        self.folder_index.insert(key.to_owned(), self.folders.len() - 1);
        self.folders.len() - 1
    }

    /// File choice (0x1000deb0): by name; the only file; else a shuffle bag
    /// drawing `(rng >> 8) % left` and swapping the pick to the end.
    fn pick(&mut self, fi: usize, file: &str) -> Option<String> {
        let f = &mut self.folders[fi];
        if f.files.is_empty() {
            return None;
        }
        if !file.is_empty() {
            return f.files.iter().find(|e| e.name == file).map(|e| e.name.clone());
        }
        if f.files.len() == 1 {
            return Some(f.files[0].name.clone());
        }
        if f.bag == 0 {
            f.bag = f.files.len();
        }
        let r = self.rng.below(f.bag as u32) as usize;
        f.bag -= 1;
        f.files.swap(r, f.bag);
        Some(f.files[f.bag].name.clone())
    }

    fn buffer(&mut self, path: &str) -> Result<Arc<Sound>, AudioError> {
        if let Some(b) = self.buffers.get(path) {
            return Ok(b.clone());
        }
        let data = (self.loader)(path)?;
        let s = crate::decode(path, &data)?;
        let s = Arc::new(match s.samples {
            crate::Samples::I16(_) => s,
            _ => Sound::new_i16(s.rate, s.channels, s.to_i16()),
        });
        self.buffers.insert(path.to_owned(), s.clone());
        Ok(s)
    }

    /// Load a sound (or every file of a folder) ahead of time (`Preload`).
    pub fn preload(&mut self, name: &str) -> Result<usize, AudioError> {
        let (folder, file) = self.defs.catalog.split(name);
        let fi = self.folder(&folder);
        let names: Vec<String> = self.folders[fi].files.iter().filter(|f| file.is_empty() || f.name == file).map(|f| f.name.clone()).collect();
        for n in &names {
            self.buffer(&Self::path(&folder, n))?;
        }
        Ok(names.len())
    }

    fn path(folder: &str, file: &str) -> String {
        if folder.is_empty() {
            format!("sound/{file}.wav")
        } else {
            format!("sound/{folder}/{file}.wav")
        }
    }

    /// The handle's slot, if it is still that instance.
    fn slot_of(&self, h: SoundHandle) -> Option<usize> {
        if h == INVALID {
            return None;
        }
        let i = (h & 0xffff) as usize;
        let s = self.slots.get(i)?;
        (s.allocated && s.serial == (h >> 16) as u16).then_some(i)
    }

    /// `Alloc` (0x1000caf0). Returns [`INVALID`] when sound is off, the name
    /// does not resolve, or a 3-D sound starts beyond its folder's max
    /// distance from the listener.
    pub fn alloc(&mut self, drv: &mut Driver, name: &str, flags: u32, pos: Vec3) -> SoundHandle {
        if self.paused || self.config.disabled {
            return INVALID;
        }
        let ambient = flags & AMBIENT != 0;
        let (folder, file) = self.defs.catalog.split(name);
        let fi = self.folder(&folder);
        let info = self.folders[fi].info.clone();
        if !ambient && info.max > 0.0 && dist2(pos, self.listener[0]) > info.max as f64 * info.max as f64 {
            return INVALID;
        }
        let Some(file) = self.pick(fi, &file) else {
            self.warnings.push(format!("sound '{name}': no such file"));
            return INVALID;
        };
        let path = Self::path(&folder, &file);
        let sound = match self.buffer(&path) {
            Ok(s) => s,
            Err(e) => {
                self.warnings.push(format!("{path}: {e}"));
                return INVALID;
            }
        };
        let idx = match self.free.pop() {
            Some(i) => i,
            None => {
                self.slots.push(Slot {
                    serial: 0,
                    allocated: false,
                    flags: 0,
                    ambient: false,
                    folder: 0,
                    file: String::new(),
                    sound: sound.clone(),
                    channel: 0,
                    base: 0.0,
                    volume: 0.0,
                    position: [0.0; 3],
                    min: 1.0,
                    max: 1e38,
                    voice: None,
                    playing: false,
                });
                self.slots.len() - 1
            }
        };
        self.serial = self.serial.wrapping_add(1);
        let channel = self.folders[fi].channel;
        let fvol = self.folders[fi].files.iter().find(|f| f.name == file).map_or(1.0, |f| f.volume);
        let base = self.channels.get(channel).map_or(1.0, |c| c.volume) * fvol;
        // eBuffer::SetDistances (0x1000e460): max <= 0 means "none"
        let (mut min, mut max) = (info.min, if self.config.use_max_distance { info.max } else { 0.0 });
        if max <= 0.0 {
            max = 1e38;
        }
        if min <= 0.0 {
            min = 1.0;
        }
        let vol = if ambient { base } else { base * self.audible(pos, info.min, info.max) };
        self.slots[idx] = Slot {
            serial: self.serial,
            allocated: true,
            flags: 0,
            ambient,
            folder: fi,
            file,
            sound,
            channel,
            base,
            volume: vol.clamp(0.0, 1.0),
            position: pos,
            min,
            max,
            voice: None,
            playing: false,
        };
        let h = idx as u32 | (self.serial as u32) << 16;
        if flags & PLAY != 0 {
            let s = &mut self.slots[idx];
            s.flags |= F_PLAY | if flags & LOOP != 0 { F_LOOP } else { 0 };
            if ambient {
                self.start_voice(drv, idx);
            } else {
                s.flags |= F_PENDING;
            }
        }
        h
    }

    /// PrepareMixing + Play (0x1000eb60, 0x1000ecf0).
    fn start_voice(&mut self, drv: &mut Driver, idx: usize) -> bool {
        let s = &mut self.slots[idx];
        let Some(id) = drv.alloc(!s.ambient) else {
            if s.ambient {
                self.warnings.push("No more 2D audio sample handles available".into());
            }
            return false;
        };
        drv.set_source(id, Source::Static(s.sound.clone()));
        drv.set_volume(id, s.volume, s.volume);
        if !s.ambient {
            drv.set_distances(id, s.min, s.max);
            drv.set_position(id, s.position);
        }
        drv.set_loop(id, s.flags & F_LOOP != 0);
        drv.start(id);
        s.voice = Some(id);
        s.playing = true;
        s.flags &= !F_PENDING;
        true
    }

    fn stop_voice(drv: &mut Driver, s: &mut Slot) {
        if let Some(id) = s.voice.take() {
            drv.end(id);
            drv.release(id);
        }
        s.playing = false;
    }

    fn free_slot(&mut self, drv: &mut Driver, i: usize) {
        let s = &mut self.slots[i];
        Self::stop_voice(drv, s);
        s.allocated = false;
        s.flags = 0;
        self.free.push(i);
    }

    /// 2-D sound (scene.dll 0x100c9280: flags 5 | loop).
    pub fn start_2d(&mut self, drv: &mut Driver, name: &str, looped: bool) -> SoundHandle {
        self.alloc(drv, name, PLAY | AMBIENT | if looped { LOOP } else { 0 }, [0.0; 3])
    }

    /// 3-D sound at `pos`.
    pub fn start_3d(&mut self, drv: &mut Driver, name: &str, pos: Vec3, looped: bool) -> SoundHandle {
        self.alloc(drv, name, PLAY | if looped { LOOP } else { 0 }, pos)
    }

    pub fn stop(&mut self, drv: &mut Driver, h: SoundHandle) {
        if let Some(i) = self.slot_of(h) {
            let s = &mut self.slots[i];
            Self::stop_voice(drv, s);
            s.flags &= !(F_PLAY | F_PENDING | F_HELD);
        }
    }

    /// Requested to play and either voiced or waiting for a voice.
    pub fn is_playing(&self, drv: &Driver, h: SoundHandle) -> bool {
        self.slot_of(h).is_some_and(|i| {
            let s = &self.slots[i];
            s.flags & F_PLAY != 0 && (s.flags & F_PENDING != 0 || s.voice.is_some_and(|v| drv.is_playing(v)))
        })
    }

    pub fn has_voice(&self, h: SoundHandle) -> bool {
        self.slot_of(h).is_some_and(|i| self.slots[i].voice.is_some())
    }

    /// `eBuffer::Position` (0x1000e5f0): ignored for 2-D sounds.
    pub fn update_position(&mut self, drv: &mut Driver, h: SoundHandle, pos: Vec3) {
        if let Some(i) = self.slot_of(h) {
            let s = &mut self.slots[i];
            if s.ambient {
                return;
            }
            s.position = pos;
            if let Some(id) = s.voice {
                drv.set_position(id, pos);
            }
        }
    }

    /// Keep an instance alive without a voice (flag 0x08 of the slot).
    pub fn hold(&mut self, h: SoundHandle, held: bool) {
        if let Some(i) = self.slot_of(h) {
            let s = &mut self.slots[i];
            s.flags = if held { s.flags | F_HELD } else { s.flags & !F_HELD };
        }
    }

    /// Pause everything (focus loss): no new instances, voices paused.
    pub fn pause(&mut self, drv: &mut Driver, paused: bool) {
        self.paused = paused;
        for s in &self.slots {
            if let Some(id) = s.voice {
                drv.pause(id, paused);
            }
        }
    }

    pub fn stats(&self) -> SoundStats {
        let mut st = SoundStats::default();
        for s in self.slots.iter().filter(|s| s.allocated) {
            st.instances += 1;
            st.voiced += s.voice.is_some() as usize;
            st.pending += (s.flags & F_PENDING != 0) as usize;
        }
        st
    }

    /// One frame of voice management (`Quant`, 0x1000d140); `dt_ms` is the
    /// frame time.
    pub fn quant(&mut self, drv: &mut Driver, dt_ms: f64) {
        self.clock_ms += dt_ms;
        // 1. refresh volumes through the audibility handler
        let period = 1000.0 / self.config.updates_per_sec.max(1) as f64;
        if self.audibility.is_some() && self.clock_ms - self.last_refresh_ms >= period {
            self.last_refresh_ms = self.clock_ms;
            for i in 0..self.slots.len() {
                let s = &self.slots[i];
                if !s.allocated || s.ambient || !s.playing {
                    continue;
                }
                let info = &self.folders[s.folder].info;
                let v = s.base * self.audible(s.position, info.min, info.max);
                Self::apply_volume(drv, &mut self.slots[i], v);
            }
        }
        // 2. retire finished instances, collect 3-D candidates
        let lp = self.listener[0];
        let mut cands = Vec::new();
        for i in (0..self.slots.len()).rev() {
            if !self.slots[i].allocated {
                continue;
            }
            {
                let s = &mut self.slots[i];
                if s.playing && !s.voice.is_some_and(|v| drv.is_playing(v)) {
                    s.playing = false;
                    if let Some(id) = s.voice.take() {
                        drv.release(id);
                    }
                }
            }
            let s = &self.slots[i];
            let play = s.flags & F_PLAY != 0;
            let looping = s.flags & F_LOOP != 0;
            if !(play && s.playing) && s.flags & (F_PENDING | F_HELD) == 0 && !(play && looping) {
                self.free_slot(drv, i);
                continue;
            }
            if !play || s.ambient || self.paused || s.flags & F_HELD != 0 {
                continue;
            }
            let f = &self.folders[s.folder];
            let dist = dist2(s.position, lp).sqrt() as f32;
            let min = f.info.min;
            let atten = if dist < min { 1.0 } else { (1.0 / 2f64.powf(dist as f64 / min as f64)) as f32 };
            let (pos, len) = match s.voice {
                Some(v) => (drv.position(v) as u32, s.sound.frames() as u32),
                None => (0, s.sound.frames() as u32),
            };
            let mut progress = (pos as f64 / len.max(1) as f64) as f32;
            let mut priority = f.info.priority;
            if !looping {
                if (progress as f64).abs() < 1e-5 {
                    progress = 5e37;
                } else if progress > self.config.cutoff_part {
                    priority = 0;
                } else if s.voice.map_or(0, |v| drv.ms_position(v)) as f32 > self.config.keep_time {
                    progress = 1e38;
                }
            }
            let fi = s.folder;
            let file = s.file.clone();
            if let Some(e) = self.folders[fi].files.iter_mut().find(|e| e.name == file) {
                e.count = 0;
                e.granted.clear();
            }
            cands.push(Candidate { handle: i as u32 | (s.serial as u32) << 16, atten, progress, priority, looping });
        }
        // 3. sort and hand out voices by channel quota
        msvc_sort::sort(&mut cands, candidate_less);
        let (n3, _) = drv.pool_sizes();
        for c in self.channels.iter_mut() {
            let q = ((n3 as f32 * c.share) as f64).max(1.0).min(c.cap as f64);
            c.quota = (q + 0.5) as i32;
        }
        for c in &cands {
            let i = (c.handle & 0xffff) as usize;
            let (fi, ch) = (self.slots[i].folder, self.slots[i].channel);
            let file = self.slots[i].file.clone();
            let pos_ms = self.slots[i].voice.map_or(0, |v| drv.ms_position(v)) as i32;
            let quota_ok = self.channels.get(ch).is_some_and(|c| c.quota != 0);
            let entry = self.folders[fi].files.iter().position(|e| e.name == file);
            let ok = quota_ok
                && entry.is_some_and(|e| {
                    let e = &self.folders[fi].files[e];
                    e.count < 2 && !e.granted.iter().any(|&g| (g - pos_ms).abs() < self.config.anti_reverb)
                });
            let mut granted = false;
            if ok {
                granted = self.slots[i].playing || self.start_voice(drv, i);
            }
            if granted {
                let e = &mut self.folders[fi].files[entry.unwrap()];
                e.granted.push(pos_ms);
                e.count += 1;
                if let Some(c) = self.channels.get_mut(ch) {
                    c.quota -= 1;
                }
            } else {
                let s = &mut self.slots[i];
                let looping = s.flags & F_LOOP != 0;
                if !(s.flags & F_PENDING != 0 && looping) {
                    Self::stop_voice(drv, s);
                    s.flags = (s.flags & !F_PENDING) | if looping { F_PENDING } else { 0 };
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::defs::{Catalog, FolderSettings, SoundSet};

    fn defs() -> Arc<SoundDefs> {
        let mut d = SoundDefs::default();
        d.sound_set = SoundSet::parse(
            b"{percent \"sfx\" 63 32}{percent \"environment\" 19 32}{percent \"voice\" 9 32}{percent \"interface\" 9 32}\
              {loudness \"default\" 15 100}{loudness \"near\" 10 50 7}",
        )
        .unwrap();
        d.folder_sets.insert("".into(), FolderSettings::parse(b"{tag sfx}{loudness \"default\"}").unwrap());
        d.folder_sets.insert("ui".into(), FolderSettings::parse(b"{tag interface}").unwrap());
        d.folder_sets.insert("near".into(), FolderSettings::parse(b"{loudness \"near\"}").unwrap());
        let names = ["sound/a/x.wav", "sound/a/y.wav", "sound/a/z.wav", "sound/ui/click.wav", "sound/ui/q1.wav", "sound/ui/q2.wav", "sound/ui/q3.wav", "sound/ui/q4.wav", "sound/near/n.wav", "sound/long/l.wav"];
        d.catalog = Catalog::from_names(names.iter().copied());
        Arc::new(d)
    }

    fn loader() -> Loader {
        Arc::new(|name: &str| {
            let frames = if name.contains("long") || name.contains("/q") { 44_100 } else { 4410 };
            let pcm: Vec<i16> = (0..frames).map(|i| ((i % 100) * 100) as i16).collect();
            Ok(crate::wav::write_i16(44_100, 1, &pcm))
        })
    }

    fn setup(cfg: SoundConfig) -> (SoundManager, Driver) {
        let (n3, n2) = cfg.pools();
        let m = SoundManager::new(defs(), loader(), cfg);
        (m, Driver::new(44_100, n3, n2))
    }

    #[test]
    fn quotas_from_shares() {
        let (mut m, mut d) = setup(SoundConfig::default());
        m.quant(&mut d, 16.0);
        let q: Vec<i32> = m.channels.iter().map(|c| c.quota).collect();
        assert_eq!(q, [20, 6, 3, 3]);
    }

    #[test]
    fn shuffle_bag_visits_every_file() {
        let (mut m, mut d) = setup(SoundConfig::default());
        let mut seen = std::collections::BTreeSet::new();
        for _ in 0..3 {
            let h = m.start_3d(&mut d, "a", [0.0; 3], false);
            let i = (h & 0xffff) as usize;
            seen.insert(m.slots[i].file.clone());
        }
        assert_eq!(seen.len(), 3);
    }

    #[test]
    fn two_d_plays_at_once_three_d_on_quant() {
        let (mut m, mut d) = setup(SoundConfig::default());
        let ui = m.start_2d(&mut d, "ui/click", false);
        assert!(m.has_voice(ui));
        let s = m.start_3d(&mut d, "near/n", [1.0, 0.0, 0.0], false);
        assert!(!m.has_voice(s) && m.is_playing(&d, s));
        m.quant(&mut d, 16.0);
        assert!(m.has_voice(s));
        // finish both, then they are retired
        let mut out = vec![0i16; 2 * 8192];
        d.render(&mut out);
        m.quant(&mut d, 16.0);
        assert_eq!(m.stats().instances, 0);
    }

    #[test]
    fn culled_beyond_max_distance() {
        let (mut m, mut d) = setup(SoundConfig::default());
        assert_eq!(m.start_3d(&mut d, "near/n", [60.0, 0.0, 0.0], false), INVALID);
        assert_ne!(m.start_3d(&mut d, "near/n", [40.0, 0.0, 0.0], false), INVALID);
    }

    #[test]
    fn anti_reverb_and_per_file_limit() {
        let (mut m, mut d) = setup(SoundConfig::default());
        let a = m.start_3d(&mut d, "near/n", [1.0, 0.0, 0.0], false);
        let b = m.start_3d(&mut d, "near/n", [1.0, 0.0, 0.0], false);
        m.quant(&mut d, 16.0);
        // equally ranked candidates keep the order Quant collects them in
        // (slots from the end), so the later slot gets the voice and the
        // other, starting at the same moment, is dropped (anti-reverb)
        assert!(m.has_voice(b));
        assert!(!m.has_voice(a));
        m.quant(&mut d, 16.0);
        assert!(!m.is_playing(&d, a));
    }

    #[test]
    fn channel_quota_limits_voices() {
        let (mut m, mut d) = setup(SoundConfig::default());
        // interface quota is 3 of 32: five different looping 3-D ui sounds
        let names = ["ui/click", "ui/q1", "ui/q2", "ui/q3", "ui/q4"];
        let hs: Vec<_> = names.iter().enumerate().map(|(i, n)| m.start_3d(&mut d, n, [i as f32, 0.0, 0.0], true)).collect();
        m.quant(&mut d, 16.0);
        let voiced: Vec<bool> = hs.iter().map(|&h| m.has_voice(h)).collect();
        assert_eq!(voiced, [true, true, true, false, false], "equally loud: oldest first");
        assert!(hs.iter().all(|&h| m.is_playing(&d, h)), "looping sounds wait for a voice");
        // two instances of one file: the second waits out the anti-reverb window
        let a = m.start_3d(&mut d, "long/l", [0.0; 3], true);
        let b = m.start_3d(&mut d, "long/l", [0.0; 3], true);
        m.quant(&mut d, 16.0);
        assert!(m.has_voice(a) && !m.has_voice(b));
        let mut out = vec![0i16; 2 * 4500];
        d.render(&mut out);
        m.quant(&mut d, 102.0);
        assert!(m.has_voice(a) && m.has_voice(b));
    }

    #[test]
    fn volume_follows_channel_and_audibility() {
        let (mut m, mut d) = setup(SoundConfig::default());
        m.set_volume(&mut d, "sfx", 0.8);
        m.set_audibility(Some(Box::new(|p, min, max| camera_audibility([0.0; 3], p, min, max))));
        let h = m.start_3d(&mut d, "near/n", [30.0, 0.0, 0.0], true);
        m.quant(&mut d, 16.0);
        let i = (h & 0xffff) as usize;
        let t = ((900.0f64 - 100.0) / (2500.0 - 100.0)) as f32;
        assert_eq!(m.slots[i].volume, 0.8 * (1.0 - t));
        m.set_volume(&mut d, "sfx", 0.4);
        assert_eq!(m.slots[i].volume, 0.4 * (1.0 - t));
    }

    #[test]
    fn listener_between_camera_points() {
        let p = listener_between([0.0, 0.0, 0.0], [10.0, 0.0, 0.0], 0.0);
        assert_eq!(p, [1.0, 0.0, 0.0]);
        let p = listener_between([0.0, 0.0, 0.0], [10.0, 0.0, 0.0], 3.0);
        assert_eq!(p, [9.0, 0.0, 0.0]);
    }
}
