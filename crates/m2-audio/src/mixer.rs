//! The Miles digital driver as mss.dll uses it: sample handles in a 3-D and
//! a 2-D pool, per-sample volume levels, loop counts, 3-D positions and
//! distances, and a software mixer to interleaved 16-bit stereo.
//!
//! Traced: the gain of each output channel is quantised to 1/2048 steps
//! ([`miles::gain_q11`], mss32 0x21130720), a 3-D sample's channel gain is
//! its speaker level times its volume level ([`Listener3d::levels`]), a mono
//! sample feeds both channels, a stereo one keeps its sides (0x21128f60).
//! Traced since: a gain change ramps over 32 frames in 16.16 steps, then
//! the frames mix at the new gain (`out += s * gain`, kernel 0x2114c358 for
//! a mono 16-bit source; [`Ramp`]), the resampler ([`Voice::next_frame`])
//! and the final `>> 11` with saturation to 16 bits (MIXER_copy, 0x2114edff).

use std::sync::Arc;

use crate::miles::{gain_q11, Listener3d, Vec3};
use crate::sound::{Samples, Sound};
use crate::stream::PcmStream;

/// Output frames between gain updates.
pub const BLOCK: usize = 256;

/// What a sample plays.
pub enum Source {
    /// Decoded in memory. Must hold [`Samples::I16`]; other forms are
    /// converted when set.
    Static(Arc<Sound>),
    Stream(Box<dyn PcmStream>),
}

/// A sample handle.
pub type VoiceId = usize;

struct Voice {
    in_use: bool,
    pool: Pool,
    source: Option<Source>,
    rate: u32,
    channels: u16,
    len: u64,
    /// Position in frames, 16.16.
    pos: u64,
    step: u64,
    playing: bool,
    paused: bool,
    looping: bool,
    vol: [f32; 2],
    pos3d: Option<Vec3>,
    min: f32,
    max: f32,
    prev: Option<[i32; 2]>,
    /// Resampler history (mss32 sample +0xd0/+0xd4): the source frame
    /// before the current one, or the part-used frame when downsampling.
    hist: (i32, i32),
    /// Source frame `hist_at - 1` is in `hist` (upsampling).
    hist_at: u64,
    sbuf: Vec<i16>,
    sbuf_start: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pool {
    ThreeD,
    TwoD,
    Extra,
}

impl Voice {
    fn new(pool: Pool) -> Self {
        Voice {
            in_use: false,
            pool,
            source: None,
            rate: 0,
            channels: 1,
            len: 0,
            pos: 0,
            step: 0x10000,
            playing: false,
            paused: false,
            looping: false,
            vol: [1.0, 1.0],
            pos3d: None,
            min: 1.0,
            max: 1e38,
            prev: None,
            hist: (0, 0),
            hist_at: 0,
            sbuf: Vec::new(),
            sbuf_start: 0,
        }
    }

    fn frame_static(s: &Sound, f: u64) -> Option<(i32, i32)> {
        let Samples::I16(d) = &s.samples else { return None };
        let ch = s.channels.max(1) as usize;
        let i = f as usize * ch;
        if i + ch > d.len() {
            return None;
        }
        Some(if ch == 1 { (d[i] as i32, d[i] as i32) } else { (d[i] as i32, d[i + 1] as i32) })
    }

    /// Frame `f`, pulling from a stream as needed.
    fn get(&mut self, f: u64) -> Option<(i32, i32)> {
        match self.source.as_mut()? {
            Source::Static(s) => Voice::frame_static(s, f),
            Source::Stream(st) => {
                let ch = self.channels.max(1) as usize;
                if f < self.sbuf_start {
                    return None;
                }
                loop {
                    let have = (self.sbuf.len() / ch) as u64;
                    if f < self.sbuf_start + have {
                        break;
                    }
                    // drop what is behind the read position, keep one frame
                    let keep_from = (self.pos >> 16).saturating_sub(1).max(self.sbuf_start);
                    let drop = (keep_from - self.sbuf_start) as usize;
                    if drop > 0 {
                        self.sbuf.drain(..drop * ch);
                        self.sbuf_start += drop as u64;
                    }
                    if st.fill(&mut self.sbuf, BLOCK * 4) == 0 {
                        return None;
                    }
                }
                let i = (f - self.sbuf_start) as usize * ch;
                let d = &self.sbuf;
                Some(if ch == 1 { (d[i] as i32, d[i] as i32) } else { (d[i] as i32, d[i + 1] as i32) })
            }
        }
    }

    fn stream_ended(&self) -> bool {
        match &self.source {
            Some(Source::Stream(s)) => s.ended(),
            _ => true,
        }
    }

    /// Back to the first frame for another loop. False when impossible.
    fn wrap(&mut self) -> bool {
        match self.source.as_mut() {
            Some(Source::Static(_)) => {
                if self.len == 0 {
                    return false;
                }
                let whole = self.pos >> 16;
                self.pos = ((whole % self.len) << 16) | (self.pos & 0xffff);
                true
            }
            Some(Source::Stream(s)) => {
                if !s.rewind() {
                    return false;
                }
                self.sbuf.clear();
                self.sbuf_start = 0;
                self.pos &= 0xffff;
                true
            }
            None => false,
        }
    }

    fn gains(&self, listener: &Listener3d) -> [i32; 2] {
        match self.pos3d {
            Some(p) => {
                let mut lv = [0f32; 2];
                listener.levels(p, self.min, self.max, &mut lv);
                [gain_q11(lv[0] as f64 * self.vol[0] as f64), gain_q11(lv[1] as f64 * self.vol[1] as f64)]
            }
            None => [gain_q11(self.vol[0] as f64), gain_q11(self.vol[1] as f64)],
        }
    }

    fn mix(&mut self, acc: &mut [i32], listener: &Listener3d) {
        let n = acc.len() / 2;
        let g = self.gains(listener);
        let p = self.prev.unwrap_or(g);
        self.prev = Some(g);
        let ramp = Ramp::new(p, g, n);
        let mut t = 0;
        let mut guard = 0;
        while t < n {
            let (l, r) = match self.next_frame() {
                Fetch::Frame(f) => {
                    self.fold();
                    f
                }
                Fetch::Starved => return, // live stream: wait for data
                Fetch::End => {
                    guard += 1;
                    if self.looping && guard < 3 && self.wrap() {
                        continue;
                    }
                    self.playing = false;
                    return;
                }
            };
            guard = 0;
            let (gl, gr) = ramp.gain(t);
            acc[2 * t] += (l as i64 * gl as i64) as i32;
            acc[2 * t + 1] += (r as i64 * gr as i64) as i32;
            t += 1;
        }
    }

    /// A looping static sound's position back inside the sound.
    fn fold(&mut self) {
        if self.looping && self.len > 0 && matches!(self.source, Some(Source::Static(_))) && (self.pos >> 16) >= self.len {
            self.pos -= self.len << 16;
            self.hist_at = self.hist_at.saturating_sub(self.len);
        }
    }

    /// Source frame `i`; a looping static sound reads on from its start.
    fn fetch(&mut self, i: u64) -> Fetch {
        let static_loop = self.looping && self.len > 0 && matches!(self.source, Some(Source::Static(_)));
        let j = if static_loop { i % self.len } else { i };
        match self.get(j) {
            Some(a) => Fetch::Frame(a),
            None if matches!(self.source, Some(Source::Stream(_))) && !self.stream_ended() => Fetch::Starved,
            None => Fetch::End,
        }
    }

    /// The next 16-bit frame of the sample at the output rate: mss32's
    /// format pass (kernels 0x40-0x5f, called by 0x21130720 with flags |
    /// 0x40) [O, REA `instructions` of 0x2114d892, 0x2114db1d, 0x2114df8d].
    /// At unity step a frame is copied. Resampling always takes the
    /// filtered kernels (flags 0x14: preference DAT_21169af4 = 1 from
    /// 0x21101100, never changed by the game):
    /// * up (step < 1): `h + ((s - h) * (frac >> 1) >> 15)` from the
    ///   frame before (`h`, the history, 0 at the start) to the current one;
    /// * down (step > 1): the box average of the frames under the step,
    ///   the first and last weighted by the parts covered (`>> 16` each),
    ///   times `0x8000000 / step - 1`, `>> 11`.
    /// A stereo source is done per side ([I]: the stereo kernels were not
    /// read).
    fn next_frame(&mut self) -> Fetch {
        let step = self.step;
        if step == 0x10000 {
            let f = self.fetch(self.pos >> 16);
            if let Fetch::Frame(_) = f {
                self.pos += step;
            }
            return f;
        }
        if step < 0x10000 {
            let i = self.pos >> 16;
            let cur = match self.fetch(i) {
                Fetch::Frame(a) => a,
                other => return other,
            };
            if self.hist_at != i {
                // moved on: the frame before is the history
                if i > 0 {
                    if let Fetch::Frame(b) = self.fetch(i - 1) {
                        self.hist = b;
                    }
                }
                self.hist_at = i;
            }
            let f = ((self.pos & 0xffff) >> 1) as i32;
            let lerp = |h: i32, c: i32| (h + ((c - h) * f >> 15)) as i16 as i32;
            let out = (lerp(self.hist.0, cur.0), lerp(self.hist.1, cur.1));
            self.pos += step;
            return Fetch::Frame(out);
        }
        // Downsampling: pos is (next unread frame, part of `hist` used).
        let i = self.pos >> 16;
        let f = (self.pos & 0xffff) as i64;
        let mut e = f + step as i64;
        let full = ((e - 0x10000) >> 16) as u64; // whole frames inside
        let mut frames = Vec::with_capacity(full as usize + 1);
        for k in 0..=full {
            match self.fetch(i + k) {
                Fetch::Frame(a) => frames.push(a),
                other => return other,
            }
        }
        let norm = (0x800_0000u64 / step) as i64 - 1;
        let side = |h: i32, pick: &dyn Fn(&(i32, i32)) -> i32| {
            let mut sum = (h as i64 * (0x10000 - f)) >> 16;
            for a in &frames[..full as usize] {
                sum += pick(a) as i64;
            }
            let last = pick(&frames[full as usize]) as i64;
            sum += (last * ((f + step as i64 - 0x10000) & 0xffff)) >> 16;
            ((sum as i32).wrapping_mul(norm as i32) >> 11) as i16 as i32
        };
        let out = (side(self.hist.0, &|a| a.0), side(self.hist.1, &|a| a.1));
        e -= 0x10000 * (full as i64 + 1);
        self.hist = frames[full as usize];
        self.pos = ((i + full + 1) << 16) | e as u64;
        Fetch::Frame(out)
    }
}

enum Fetch {
    Frame((i32, i32)),
    Starved,
    End,
}

/// Step tolerance around unity: within it a sample plays at step 1 (mss32
/// 0x21130720 against DAT_21169a78 = 0x83, set by 0x21101100) [O].
pub const UNITY_TOLERANCE: u64 = 0x83;

/// The 16.16 step for a source rate at an output rate: rounded, as
/// 0x21130720 does (`ROUND(rate * 65536 / out)`), and 1 within
/// [`UNITY_TOLERANCE`].
pub fn step_for(rate: u32, out_rate: u32) -> u64 {
    if rate == 0 || out_rate == 0 {
        return 0x10000;
    }
    let s = ((rate as f64 * 65536.0) / out_rate as f64).round() as u64;
    if s.abs_diff(0x10000) <= UNITY_TOLERANCE { 0x10000 } else { s }
}

/// Frames a gain change is ramped over: DAT_21169b38, set to 0x20 by the
/// driver's start-up (mss32 0x21101100) and only read by the bus mix
/// 0x211301d0 [O].
pub const RAMP_FRAMES: usize = 32;

/// A gain change across the first [`RAMP_FRAMES`] frames of a block, as
/// mss32 0x2112fe90 steps it [O]: each gain is held in 16.16, the step is
/// `((new - old) << 16) / n` truncated (not divided when n is 1), a frame
/// uses the gain before the step (`g >> 16`, arithmetic), and the frames
/// after the ramp mix at the new gain exactly (the constant-gain kernels,
/// e.g. 0x2114c358 for a mono 16-bit source: `out += s * gain`). 0x211301d0
/// ramps from the current gain (sample +0x130) by `target (+0x108) -
/// current` and keeps the frames left in a per-sample counter (+0x158), so a
/// ramp cut by a short block goes on in the next; the port's blocks are
/// always 256 frames, so it never is. The 1 to 3 extra frames 0x2112fe90
/// adds to end its loop on a 16-byte boundary are left out.
#[derive(Clone, Copy)]
struct Ramp {
    old: [i32; 2],
    new: [i32; 2],
    step: [i64; 2],
    len: usize,
}

impl Ramp {
    fn new(old: [i32; 2], new: [i32; 2], frames: usize) -> Ramp {
        let len = if old == new { 0 } else { RAMP_FRAMES.min(frames) };
        let step = |c: usize| {
            let d = ((new[c] - old[c]) as i64) << 16;
            if len > 1 { d / len as i64 } else { d }
        };
        Ramp { old, new, step: [step(0), step(1)], len }
    }

    /// The gains of frame `t` of the block.
    fn gain(&self, t: usize) -> (i32, i32) {
        if t >= self.len {
            return (self.new[0], self.new[1]);
        }
        let g = |c: usize| ((((self.old[c] as i64) << 16) + self.step[c] * t as i64) >> 16) as i32;
        (g(0), g(1))
    }
}

/// The digital driver: sample pools and the mixer.
pub struct Driver {
    pub rate: u32,
    pub listener: Listener3d,
    voices: Vec<Voice>,
    free3d: Vec<VoiceId>,
    free2d: Vec<VoiceId>,
    acc: Vec<i32>,
    /// Output frames rendered so far.
    pub frames: u64,
}

impl Driver {
    /// A driver at `rate` Hz with `n3d` 3-D and `n2d` 2-D sample handles
    /// (audio.dll 0x1000e870 allocates both pools up front).
    pub fn new(rate: u32, n3d: usize, n2d: usize) -> Self {
        let mut d = Driver { rate, listener: Listener3d::stereo(), voices: Vec::new(), free3d: Vec::new(), free2d: Vec::new(), acc: Vec::new(), frames: 0 };
        for _ in 0..n3d {
            d.voices.push(Voice::new(Pool::ThreeD));
        }
        for _ in 0..n2d {
            d.voices.push(Voice::new(Pool::TwoD));
        }
        d.free3d = (0..n3d).rev().collect();
        d.free2d = (n3d..n3d + n2d).rev().collect();
        d
    }

    pub fn pool_sizes(&self) -> (usize, usize) {
        let c = |p| self.voices.iter().filter(|v| v.pool == p).count();
        (c(Pool::ThreeD), c(Pool::TwoD))
    }

    /// Take a handle from the 3-D or the 2-D pool.
    pub fn alloc(&mut self, three_d: bool) -> Option<VoiceId> {
        let id = if three_d { self.free3d.pop() } else { self.free2d.pop() }?;
        let v = &mut self.voices[id];
        let pool = v.pool;
        *v = Voice::new(pool);
        v.in_use = true;
        Some(id)
    }

    /// A handle outside the pools, as `AIL_open_stream` allocates for music
    /// and the movie player's buffer-queue sample.
    pub fn alloc_extra(&mut self) -> VoiceId {
        if let Some(i) = self.voices.iter().position(|v| v.pool == Pool::Extra && !v.in_use) {
            self.voices[i] = Voice::new(Pool::Extra);
            self.voices[i].in_use = true;
            return i;
        }
        let mut v = Voice::new(Pool::Extra);
        v.in_use = true;
        self.voices.push(v);
        self.voices.len() - 1
    }

    pub fn release(&mut self, id: VoiceId) {
        let Some(v) = self.voices.get_mut(id) else { return };
        if !v.in_use {
            return;
        }
        let pool = v.pool;
        *v = Voice::new(pool);
        match pool {
            Pool::ThreeD => self.free3d.push(id),
            Pool::TwoD => self.free2d.push(id),
            Pool::Extra => {}
        }
    }

    /// `AIL_set_sample_info` and address: new data, defaults for the rest
    /// (volume 1, no loop, not 3-D).
    pub fn set_source(&mut self, id: VoiceId, src: Source) {
        let out_rate = self.rate;
        let v = &mut self.voices[id];
        let pool = v.pool;
        *v = Voice::new(pool);
        v.in_use = true;
        let src = match src {
            Source::Static(s) if !matches!(s.samples, Samples::I16(_)) => {
                Source::Static(Arc::new(Sound::new_i16(s.rate, s.channels, s.to_i16())))
            }
            s => s,
        };
        let (rate, ch, len) = match &src {
            Source::Static(s) => (s.rate, s.channels, s.frames() as u64),
            Source::Stream(s) => (s.rate(), s.channels(), 0),
        };
        v.rate = rate;
        v.channels = ch.max(1);
        v.len = len;
        v.step = step_for(rate, out_rate);
        v.source = Some(src);
    }

    /// Start from the first frame.
    pub fn start(&mut self, id: VoiceId) {
        let v = &mut self.voices[id];
        if v.source.is_none() {
            return;
        }
        if v.pos != 0 {
            if let Some(Source::Stream(s)) = v.source.as_mut() {
                s.rewind();
                v.sbuf.clear();
                v.sbuf_start = 0;
            }
        }
        v.pos = 0;
        v.prev = None;
        v.hist = (0, 0);
        v.hist_at = 0;
        v.playing = true;
        v.paused = false;
    }

    /// Start or resume without rewinding.
    pub fn resume(&mut self, id: VoiceId) {
        let v = &mut self.voices[id];
        if v.source.is_some() {
            v.playing = true;
            v.paused = false;
        }
    }

    /// `AIL_end_sample`.
    pub fn end(&mut self, id: VoiceId) {
        let v = &mut self.voices[id];
        v.playing = false;
        v.paused = false;
    }

    /// `AIL_stop_sample` (pause) or `AIL_resume_sample`.
    pub fn pause(&mut self, id: VoiceId, paused: bool) {
        self.voices[id].paused = paused;
    }

    pub fn set_volume(&mut self, id: VoiceId, left: f32, right: f32) {
        self.voices[id].vol = [left, right];
    }

    pub fn set_loop(&mut self, id: VoiceId, looping: bool) {
        self.voices[id].looping = looping;
    }

    /// `AIL_set_sample_3D_distances`: the pair is ordered so min <= max.
    pub fn set_distances(&mut self, id: VoiceId, min: f32, max: f32) {
        let v = &mut self.voices[id];
        let (a, b) = if max < min { (max, min) } else { (min, max) };
        v.min = a;
        v.max = b;
    }

    /// `AIL_set_sample_3D_position`; from then on the sample is 3-D.
    pub fn set_position(&mut self, id: VoiceId, pos: Vec3) {
        self.voices[id].pos3d = Some(pos);
    }

    pub fn is_playing(&self, id: VoiceId) -> bool {
        self.voices.get(id).is_some_and(|v| v.in_use && v.playing)
    }

    pub fn is_paused(&self, id: VoiceId) -> bool {
        self.voices.get(id).is_some_and(|v| v.paused)
    }

    /// Current frame.
    pub fn position(&self, id: VoiceId) -> u64 {
        self.voices.get(id).map_or(0, |v| v.pos >> 16)
    }

    /// Length in frames (0 for streams).
    pub fn length(&self, id: VoiceId) -> u64 {
        self.voices.get(id).map_or(0, |v| v.len)
    }

    /// `AIL_sample_ms_position` current, in whole milliseconds.
    pub fn ms_position(&self, id: VoiceId) -> u32 {
        self.voices.get(id).map_or(0, |v| if v.rate == 0 { 0 } else { ((v.pos >> 16) * 1000 / v.rate as u64) as u32 })
    }

    pub fn volume(&self, id: VoiceId) -> [f32; 2] {
        self.voices.get(id).map_or([0.0; 2], |v| v.vol)
    }

    /// Current output gains of a sample in 1/2048 steps.
    pub fn gains(&self, id: VoiceId) -> [i32; 2] {
        self.voices.get(id).map_or([0; 2], |v| v.gains(&self.listener))
    }

    /// Voices currently mixed.
    pub fn active(&self) -> usize {
        self.voices.iter().filter(|v| v.in_use && v.playing && !v.paused).count()
    }

    /// Mix into interleaved stereo. `out.len()` must be even.
    pub fn render(&mut self, out: &mut [i16]) {
        let mut done = 0;
        while done < out.len() {
            let n = ((out.len() - done) / 2).min(BLOCK);
            if n == 0 {
                break;
            }
            self.acc.clear();
            self.acc.resize(n * 2, 0);
            let listener = &self.listener;
            for v in self.voices.iter_mut() {
                if v.in_use && v.playing && !v.paused {
                    v.mix(&mut self.acc, listener);
                }
            }
            for (o, a) in out[done..done + n * 2].iter_mut().zip(&self.acc) {
                *o = (a >> 11).clamp(-32768, 32767) as i16;
            }
            done += n * 2;
            self.frames += n as u64;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(n: usize, ch: u16) -> Arc<Sound> {
        let d: Vec<i16> = (0..n * ch as usize).map(|i| ((i * 37 % 2000) as i16) - 1000).collect();
        Arc::new(Sound::new_i16(44_100, ch, d))
    }

    #[test]
    fn gain_ramps_like_0x2112fe90() {
        let r = Ramp::new([0, 2048], [2048, 0], 256);
        assert_eq!(r.gain(0), (0, 2048));
        assert_eq!(r.gain(1), (64, 1984));
        assert_eq!(r.gain(31), (1984, 64));
        assert_eq!(r.gain(32), (2048, 0));
        // 100 / 32 per frame, truncated in 16.16.
        let r = Ramp::new([0, 0], [100, 100], 256);
        assert_eq!((r.gain(1).0, r.gain(3).0, r.gain(31).0), (3, 9, 96));
        // A block shorter than the ramp ramps over the block.
        let r = Ramp::new([0, 0], [100, 100], 1);
        assert_eq!(r.gain(0), (0, 0));
        assert_eq!(r.gain(1), (100, 100));
        assert_eq!(Ramp::new([5, 5], [5, 5], 256).gain(0), (5, 5));
    }

    #[test]
    fn unity_2d_is_bit_exact() {
        let mut d = Driver::new(44_100, 2, 2);
        let s = tone(1000, 2);
        let v = d.alloc(false).unwrap();
        d.set_source(v, Source::Static(s.clone()));
        d.start(v);
        let mut out = vec![0i16; 2400];
        d.render(&mut out);
        let Samples::I16(src) = &s.samples else { unreachable!() };
        assert_eq!(&out[..2000], &src[..]);
        assert!(out[2000..].iter().all(|&x| x == 0));
        assert!(!d.is_playing(v));
    }

    #[test]
    fn mono_feeds_both_sides_and_loops() {
        let mut d = Driver::new(44_100, 1, 1);
        let s = tone(100, 1);
        let v = d.alloc(false).unwrap();
        d.set_source(v, Source::Static(s.clone()));
        d.set_loop(v, true);
        d.set_volume(v, 0.5, 0.5);
        d.start(v);
        let mut out = vec![0i16; 2 * 250];
        d.render(&mut out);
        let Samples::I16(src) = &s.samples else { unreachable!() };
        for f in 0..250 {
            let want = ((src[f % 100] as i32 * 1024) >> 11) as i16;
            assert_eq!((out[2 * f], out[2 * f + 1]), (want, want), "frame {f}");
        }
        assert!(d.is_playing(v));
    }

    #[test]
    fn pools_are_separate() {
        let mut d = Driver::new(44_100, 2, 1);
        assert!(d.alloc(false).is_some());
        assert!(d.alloc(false).is_none());
        let a = d.alloc(true).unwrap();
        assert!(d.alloc(true).is_some());
        assert!(d.alloc(true).is_none());
        d.release(a);
        assert_eq!(d.alloc(true), Some(a));
    }

    #[test]
    fn steps_round_and_snap_to_unity() {
        assert_eq!(step_for(22_050, 44_100), 0x8000);
        assert_eq!(step_for(44_100, 44_100), 0x10000);
        // 44 100 / 44 000 is 0x10095: outside the 0x83 tolerance.
        assert_eq!(step_for(44_100, 44_000), 0x10095);
        assert_eq!(step_for(44_100, 44_050), 0x10000);
    }

    #[test]
    fn downsampling_averages_like_0x2114df8d() {
        // 88.2 kHz into 44.1 kHz: step 2, norm 0x8000000 / 0x20000 - 1.
        let mut d = Driver::new(44_100, 0, 1);
        let s = Arc::new(Sound::new_i16(88_200, 1, vec![1000, 3000, 5000, 7000, 9000, 11000]));
        let v = d.alloc(false).unwrap();
        d.set_source(v, Source::Static(s));
        d.start(v);
        let mut out = vec![0i16; 2 * 4];
        d.render(&mut out);
        let left: Vec<i16> = out.iter().step_by(2).copied().collect();
        // Boxes [h=0, 1000], [3000, 5000], [7000, 9000]: sums 1000, 8000,
        // 16000, times 1023 >> 11.
        let n = |s: i32| ((s * 1023) >> 11) as i16;
        assert_eq!(&left[..3], &[n(1000), n(8000), n(16000)]);
    }

    #[test]
    fn upsampling_steps() {
        let mut d = Driver::new(44_100, 0, 1);
        let s = Arc::new(Sound::new_i16(11_025, 1, vec![0, 4000, 0, -4000]));
        let v = d.alloc(false).unwrap();
        d.set_source(v, Source::Static(s));
        d.start(v);
        let mut out = vec![0i16; 2 * 16];
        d.render(&mut out);
        let left: Vec<i16> = out.iter().step_by(2).copied().collect();
        // mss32 0x2114df8d: from the frame before (0 at the start) to the
        // current one, so the source comes one frame late.
        assert_eq!(&left[..12], &[0, 0, 0, 0, 0, 1000, 2000, 3000, 4000, 3000, 2000, 1000]);
    }
}
