//! render.dll sprites: bitmaps (`.ebm` / `.dds`), `xSprite` definitions and
//! the `eFXAnimator` channels with their `eTimer`.
//!
//! * `eBitmap::LoadLocal` (0x10001b00): `axis`, `blend`, `animation`, `frame`.
//! * Frame lookup `GetFrameIndexByTime` / `ByTau` (0x10001710 / 0x10001790).
//! * `xSprite::Load` (0x10012c50); `eFXAnimator` LoadLocal (0x100193b0),
//!   functional loader (0x10018fb0), `GetChannelValues` (0x10018590),
//!   `GetMatrix` (0x10018860), `Update` (0x10018cc0).
//! * `eTimer::Load` / `Tau` (0x10019850 / 0x100196e0).

use std::sync::Arc;

use m2_vfs::Vfs;

use crate::math::Mat;
use crate::rng::{Lcg, Rp};
use crate::sdl::{argb, el, El};
use crate::{Blend, Loader};

/// One frame of a bitmap: a texture and how long it shows.
#[derive(Debug, Clone, PartialEq)]
pub struct Frame {
    /// VFS path of the `.dds`.
    pub texture: String,
    /// Pixel size from the DDS header; the sprite rectangle.
    pub size: [u32; 2],
    /// Seconds (the `.ebm` gives whole milliseconds).
    pub duration: f32,
}

/// `eBitmap` animation flags (bitmap+0x20).
pub mod anim {
    pub const PLAY: u16 = 0x40;
    pub const REVERSE: u16 = 0x80;
    pub const LOOP: u16 = 0x100;
    pub const PINGPONG: u16 = 0x200;
    pub const ASYNC_START: u16 = 0x400;
}

/// A loaded `eBitmap`: a `.ebm` description, or a bare `.dds`.
#[derive(Debug, Clone, PartialEq)]
pub struct Bitmap {
    /// The `.ebm` or `.dds` that was found.
    pub path: String,
    /// Hot spot in pixels (`{Axis x y}`, default 0 0: the top-left corner).
    pub axis: [i32; 2],
    /// `{Blend ...}`; NONE when absent, as the constructor (0x10001800) leaves it.
    pub blend: Blend,
    /// [`anim`] flags.
    pub anim: u16,
    pub frames: Vec<Frame>,
    /// Sum of frame durations, seconds (bitmap+0x5c).
    pub total: f32,
}

impl Bitmap {
    /// GetFrameIndexByTime: the first frame whose running total reaches `t`,
    /// else the last one.
    pub fn frame_by_time(&self, t: f32) -> usize {
        let mut acc = 0.0;
        for (i, f) in self.frames.iter().enumerate() {
            acc += f.duration;
            if t <= acc {
                return i;
            }
        }
        self.frames.len().saturating_sub(1)
    }

    /// GetFrameIndexByTau: `frame_by_time(tau * total)`.
    pub fn frame_by_tau(&self, tau: f32) -> usize {
        self.frame_by_time(self.total * tau)
    }

    /// The frame a pf `frame` channel value selects (pf.dll 0x1000d290):
    /// `f >= 0` is a tau, a negative value is minus a time in seconds.
    pub fn frame_for_channel(&self, f: f32) -> usize {
        if f >= 0.0 {
            self.frame_by_tau(f)
        } else {
            self.frame_by_time(-f)
        }
    }
}

/// Resolve a sprite name as `xSprite::Load` does under `{fx}`, where the fx
/// loader pushes `/texture/fx/` as the bitmap default path (scene
/// FUN_1006ae50): `$/x` is `x` under the default path (xBitmap::ExpandName
/// render 0x10005710 drops the first two characters), other names not
/// starting with `/` are relative to it too; the extension is dropped.
pub fn resolve(name: &str) -> String {
    let n = name.trim().replace('\\', "/");
    let full = if let Some(rest) = n.strip_prefix('$') {
        format!("/texture/fx/{}", rest.chars().skip(1).collect::<String>())
    } else if n.starts_with('/') {
        n
    } else {
        format!("/texture/fx/{n}")
    };
    let norm = m2_vfs::normalize(&full);
    match norm.rfind('.') {
        Some(dot) if !norm[dot..].contains('/') => norm[..dot].to_string(),
        _ => norm,
    }
}

/// Width and height from a DDS header (`DDS `, then height at 12, width at 16).
pub fn dds_size(b: &[u8]) -> Option<[u32; 2]> {
    if b.len() < 20 || &b[..4] != b"DDS " {
        return None;
    }
    let u = |o: usize| u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
    Some([u(16), u(12)])
}

pub(crate) fn parse_blend(s: &str) -> Option<Blend> {
    Some(match s.to_ascii_uppercase().as_str() {
        "NONE" => Blend::None,
        "TEST_EQUAL" => Blend::TestEqual,
        "TEST" => Blend::Test,
        "BLEND" => Blend::Blend,
        "ADD" => Blend::Add,
        "SUB" => Blend::Sub,
        "MOD2X" => Blend::Mod2x,
        _ => return None,
    })
}

fn frame_texture(vfs: &Vfs, ebm_dir: &str, file: &str) -> Option<String> {
    let f = file.trim().replace('\\', "/");
    let mut tries = Vec::new();
    if let Some(abs) = f.strip_prefix('/') {
        tries.push(abs.to_ascii_lowercase());
    } else {
        tries.push(m2_vfs::normalize(&format!("{ebm_dir}/{f}")));
        tries.push(m2_vfs::normalize(&format!("texture/fx/{f}")));
        tries.push(m2_vfs::normalize(&format!("texture/{f}")));
    }
    let with_ext: Vec<String> =
        tries.iter().flat_map(|t| if t.ends_with(".dds") { vec![t.clone()] } else { vec![format!("{t}.dds"), t.clone()] }).collect();
    with_ext.into_iter().find(|t| vfs.exists(t))
}

/// Load a bitmap by its resolved base name (no extension): `<base>.ebm`,
/// else `<base>.dds`.
pub(crate) fn load_bitmap(vfs: &Vfs, base: &str) -> anyhow::Result<Bitmap> {
    let ebm = format!("{base}.ebm");
    let dds = format!("{base}.dds");
    let size_of = |tex: &str| -> anyhow::Result<[u32; 2]> {
        let b = vfs.read(tex)?;
        dds_size(&b).ok_or_else(|| anyhow::anyhow!("{tex}: not a DDS file"))
    };
    if !vfs.exists(&ebm) {
        anyhow::ensure!(vfs.exists(&dds), "sprite {base}: no .ebm or .dds");
        let size = size_of(&dds)?;
        return Ok(Bitmap {
            path: dds.clone(),
            axis: [0, 0],
            blend: Blend::None,
            anim: 0,
            frames: vec![Frame { texture: dds, size, duration: 0.0 }],
            total: 0.0,
        });
    }
    let doc = m2_sdl::parse(&vfs.read(&ebm)?).map_err(|e| anyhow::anyhow!("{ebm}: {e}"))?;
    let root = doc.nodes().find_map(el).ok_or_else(|| anyhow::anyhow!("{ebm}: empty"))?;
    let dir = ebm.rsplit_once('/').map(|(d, _)| d).unwrap_or("");
    let mut b = Bitmap { path: ebm.clone(), axis: [0, 0], blend: Blend::None, anim: 0, frames: Vec::new(), total: 0.0 };
    for c in root.children() {
        match c.key().as_str() {
            "axis" => b.axis = [c.f32(0).unwrap_or(0.0) as i32, c.f32(1).unwrap_or(0.0) as i32],
            "blend" => {
                if let Some(m) = c.str(0).and_then(parse_blend) {
                    b.blend = m;
                }
            }
            "animation" => {
                for v in c.values() {
                    b.anim |= match v.as_str().map(|s| s.to_ascii_lowercase()).as_deref() {
                        Some("play") => anim::PLAY,
                        Some("reverse") => anim::REVERSE,
                        Some("loop") => anim::LOOP,
                        Some("pingpong") => anim::PINGPONG,
                        Some("asyncstart") => anim::ASYNC_START,
                        _ => 0,
                    };
                }
            }
            "frame" => {
                let Some(file) = c.str(0) else { continue };
                let tex = frame_texture(vfs, dir, file).ok_or_else(|| anyhow::anyhow!("{ebm}: frame {file} not found"))?;
                let size = size_of(&tex)?;
                // Whole milliseconds, then seconds (frame ms * 0.001).
                let duration = c.f32(1).map(|ms| ms.trunc() * 0.001).unwrap_or(0.0);
                b.total += duration;
                b.frames.push(Frame { texture: tex, size, duration });
            }
            _ => {}
        }
    }
    if b.frames.is_empty() {
        anyhow::ensure!(vfs.exists(&dds), "{ebm}: no frames");
        let size = size_of(&dds)?;
        b.frames.push(Frame { texture: dds, size, duration: 0.0 });
    }
    Ok(b)
}

/// `eTimer`: `{timer {mode play|loop|pingpong|reverse}{duration D [S]}}`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Timer {
    /// Seconds.
    pub duration: Rp,
    /// 1 reverse, 2 loop, 4 pingpong.
    pub flags: u8,
}

impl Timer {
    pub const REVERSE: u8 = 1;
    pub const LOOP: u8 = 2;
    pub const PINGPONG: u8 = 4;

    pub(crate) fn load(e: El) -> Timer {
        let mut t = Timer::default();
        for c in e.children() {
            if c.is("mode") {
                for v in c.values() {
                    t.flags |= match v.as_str().map(|s| s.to_ascii_lowercase()).as_deref() {
                        Some("loop") => Self::LOOP,
                        Some("pingpong") => Self::PINGPONG,
                        Some("reverse") => Self::REVERSE,
                        _ => 0,
                    };
                }
            } else if c.is("duration") {
                t.duration = c.rp().unwrap_or_default();
            }
        }
        t
    }

    /// A timer the loader never set (zero duration) is not checked by the
    /// light view (scene 0x100326a0).
    pub fn is_set(&self) -> bool {
        self.duration.base != 0.0 || self.duration.spread != 0.0
    }

    /// eTimer::Tau at `elapsed_ms`: `(tau, running)`. The duration is drawn
    /// from `rng` when it has a spread. Once ended the tau is taken as the
    /// end of the run (1, or 0 when reversed) [inferred].
    pub fn tau(&self, elapsed_ms: u32, rng: &mut Lcg) -> (f32, bool) {
        let e = elapsed_ms as i64;
        let dur = (self.duration.sample(rng) as f64 * 1000.0) as i64;
        let rev = self.flags & Self::REVERSE != 0;
        let ping = self.flags & Self::PINGPONG != 0;
        let lp = self.flags & Self::LOOP != 0;
        let end = if rev != ping { 0.0 } else { 1.0 };
        if dur <= 0 {
            return (end, false);
        }
        let (r, odd) = if !ping {
            if dur < e && !lp {
                return (end, false);
            }
            (e % (dur + 1), false)
        } else {
            if 2 * dur < e && !lp {
                return (end, false);
            }
            (e % dur, (e / dur) & 1 == 1)
        };
        let tau = if rev == odd { r as f32 / dur as f32 } else { (dur - r) as f32 / dur as f32 };
        (tau, true)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FnKind {
    Const,
    Linear,
    Power,
    NPower,
    Peak,
}

/// A channel's value over the timer's tau.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Functional {
    pub kind: FnKind,
    pub min: Rp,
    pub max: Rp,
    pub pow: Rp,
}

impl Functional {
    /// GetChannelValues for one channel. Draw order: max, min, pow.
    pub fn eval(&self, t: f32, rng: &mut Lcg) -> f32 {
        if self.kind == FnKind::Const {
            return self.min.sample(rng);
        }
        let b = self.max.sample(rng);
        let a = self.min.sample(rng);
        match self.kind {
            FnKind::Linear | FnKind::Const => a + (b - a) * t,
            FnKind::Power => {
                let p = self.pow.sample(rng);
                let x = a + (b - a) * t;
                x.signum() * x.abs().powf(p)
            }
            FnKind::NPower => {
                let p = self.pow.sample(rng);
                a + (b - a) * t.max(0.0).powf(p)
            }
            FnKind::Peak => b - (a + 2.0 * (b - a) * t - b).abs(),
        }
    }
}

/// Animator channel names, by bit (render.dll table 0x100657b8).
pub const CHANNELS: [&str; 18] = [
    "light",
    "redlight",
    "greenlight",
    "bluelight",
    "visibility",
    "prescalex",
    "prescaley",
    "scale",
    "scalex",
    "scaley",
    "preturn",
    "turn",
    "preshiftx",
    "preshifty",
    "preshiftz",
    "shiftx",
    "shifty",
    "shiftz",
];

pub const CH_VISIBILITY: usize = 4;
pub const CH_SCALE: usize = 7;

/// `eFXAnimator`: a timer, a highlight colour and channel functionals.
#[derive(Debug, Clone, PartialEq)]
pub struct Animator {
    pub timer: Timer,
    /// 0xAARRGGBB, default white.
    pub highlight: u32,
    pub channels: [Option<Functional>; 18],
}

impl Default for Animator {
    fn default() -> Self {
        Animator { timer: Timer::default(), highlight: 0xFFFF_FFFF, channels: [None; 18] }
    }
}

/// Animator state at one moment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AnimState {
    pub tau: f32,
    /// The timer still runs (`Update`'s result).
    pub running: bool,
    /// Channel values, by bit; `present` says which were evaluated.
    pub vals: [f32; 18],
    pub present: u32,
}

impl Animator {
    /// One child of an animator block; false if the key is not an animator key.
    pub(crate) fn load_key(&mut self, c: &El) -> bool {
        let k = c.key();
        if k == "timer" {
            self.timer = Timer::load(*c);
            return true;
        }
        if k == "highlight" {
            if let Some(v) = c.value(0).and_then(argb) {
                self.highlight = v;
            }
            return true;
        }
        let Some(ch) = CHANNELS.iter().position(|n| *n == k) else { return false };
        // Functional loader 0x10018fb0: an optional number, then an optional
        // {linear|power|npower|peak|const {min}{max}{pow}{value}} block.
        let mut f = Functional { kind: FnKind::Const, min: c.rp().unwrap_or_default(), max: Rp::default(), pow: Rp::k(1.0) };
        for b in c.children() {
            let kind = match b.key().as_str() {
                "const" => FnKind::Const,
                "linear" => FnKind::Linear,
                "power" => FnKind::Power,
                "npower" => FnKind::NPower,
                "peak" => FnKind::Peak,
                _ => continue,
            };
            f.kind = kind;
            for p in b.children() {
                let v = p.rp().unwrap_or_default();
                match p.key().as_str() {
                    "min" | "value" => f.min = v,
                    "max" => f.max = v,
                    "pow" => f.pow = v,
                    _ => {}
                }
            }
        }
        // Turns are degrees; red/green/blue/visibility are 0..1 of 255.
        let unit = match ch {
            10 | 11 => std::f32::consts::PI / 180.0,
            1..=4 => 255.0,
            _ => 1.0,
        };
        f.min = f.min.scaled(unit);
        f.max = f.max.scaled(unit);
        self.channels[ch] = Some(f);
        true
    }

    /// Timer tau and channel values with the instance's seeded generator
    /// (render 0x10011860 seeds it from sprite+0xd8 for every evaluation).
    pub fn evaluate(&self, elapsed_ms: u32, seed: u32) -> AnimState {
        let mut rng = Lcg::new(seed);
        let (tau, running) = self.timer.tau(elapsed_ms, &mut rng);
        let mut s = AnimState { tau, running, vals: [0.0; 18], present: 0 };
        for (i, f) in self.channels.iter().enumerate() {
            if let Some(f) = f {
                s.vals[i] = f.eval(tau, &mut rng);
                s.present |= 1 << i;
            }
        }
        s
    }
}

impl AnimState {
    pub fn get(&self, ch: usize) -> Option<f32> {
        (self.present & (1 << ch) != 0).then_some(self.vals[ch])
    }

    /// Update's colour (RGBA bytes): the highlight, `light` scaling the
    /// red/green/blue values or the highlight bytes, `visibility` as alpha.
    /// Bytes are truncated and wrap, they are not clamped.
    pub fn color(&self, highlight: u32) -> [u8; 4] {
        let hb = |sh: u32| ((highlight >> sh) & 0xff) as f32;
        let (mut r, mut g, mut b, mut a) = (hb(16), hb(8), hb(0), hb(24));
        if let Some(l) = self.get(0) {
            r = self.get(1).unwrap_or(r) * l;
            g = self.get(2).unwrap_or(g) * l;
            b = self.get(3).unwrap_or(b) * l;
        } else {
            r = self.get(1).unwrap_or(r);
            g = self.get(2).unwrap_or(g);
            b = self.get(3).unwrap_or(b);
        }
        if let Some(v) = self.get(CH_VISIBILITY) {
            a = v;
        }
        [wrap(r), wrap(g), wrap(b), wrap(a)]
    }

    /// GetMatrix, built only when one of the transform channels (bits 5..17)
    /// is present.
    pub fn matrix(&self) -> Option<Mat> {
        if self.present & 0x3_FFE0 == 0 {
            return None;
        }
        let mut m = Mat::IDENTITY;
        let g = |c: usize| self.get(c);
        if let Some(v) = g(5) {
            m = m.then(&Mat::scale([v, 1.0, 1.0]));
        }
        if let Some(v) = g(6) {
            m = m.then(&Mat::scale([1.0, v, 1.0]));
        }
        if let Some(v) = g(10) {
            m = m.then(&Mat::rot_z(v));
        }
        if self.present & (7 << 12) != 0 {
            m = m.then(&Mat::translate([g(12).unwrap_or(0.0), g(13).unwrap_or(0.0), g(14).unwrap_or(0.0)]));
        }
        if let Some(v) = g(7) {
            m = m.then(&Mat::scale([v, v, 1.0]));
        } else {
            if let Some(v) = g(8) {
                m = m.then(&Mat::scale([v, 1.0, 1.0]));
            }
            if let Some(v) = g(9) {
                m = m.then(&Mat::scale([1.0, v, 1.0]));
            }
        }
        if let Some(v) = g(11) {
            m = m.then(&Mat::rot_z(v));
        }
        if self.present & (7 << 15) != 0 {
            m = m.then(&Mat::translate([g(15).unwrap_or(0.0), g(16).unwrap_or(0.0), g(17).unwrap_or(0.0)]));
        }
        Some(m)
    }
}

/// A colour float to a byte the way the game stores it: truncate, keep the
/// low 8 bits.
pub(crate) fn wrap(v: f32) -> u8 {
    if v.is_finite() {
        (v as i64) as u8
    } else {
        0
    }
}

/// An `xSprite` definition: a bitmap and an optional animator.
#[derive(Debug, Clone, PartialEq)]
pub struct SpriteDef {
    /// The name as written.
    pub name: String,
    pub bitmap: Option<Arc<Bitmap>>,
    /// `{material ... {Blend m}}` override.
    pub blend: Option<Blend>,
    /// `{material ... {diffuse "t" {Axis x y}}}` override.
    pub axis: Option<[i32; 2]>,
    pub animator: Option<Animator>,
}

impl SpriteDef {
    /// `xSprite::Load`: `{sprite "name" {material ...}{timer}{highlight}{channel}...}`.
    pub(crate) fn load(e: El, ld: &mut Loader) -> SpriteDef {
        let mut s = SpriteDef { name: e.str(0).unwrap_or("").to_string(), bitmap: None, blend: None, axis: None, animator: None };
        let mut tex = (!s.name.is_empty()).then(|| s.name.clone());
        for c in e.children() {
            if c.is("material") {
                for m in c.children() {
                    if m.is("diffuse") {
                        if let Some(t) = m.str(0) {
                            tex = Some(t.to_string());
                        }
                        if let Some(a) = m.child("axis") {
                            s.axis = Some([a.f32(0).unwrap_or(0.0) as i32, a.f32(1).unwrap_or(0.0) as i32]);
                        }
                    } else if m.is("blend") {
                        s.blend = m.str(0).and_then(parse_blend);
                    }
                }
                continue;
            }
            let a = s.animator.get_or_insert_with(Animator::default);
            if !a.load_key(&c) {
                ld.unknown("sprite", &c);
            }
        }
        match tex {
            Some(t) => s.bitmap = ld.bitmap(&t, e.line()),
            None => ld.warn(e.line(), "sprite without a texture".into()),
        }
        s
    }

    /// Hot spot and blend after material overrides.
    pub fn axis(&self) -> [i32; 2] {
        self.axis.or(self.bitmap.as_ref().map(|b| b.axis)).unwrap_or([0, 0])
    }

    pub fn blend(&self) -> Blend {
        self.blend.or(self.bitmap.as_ref().map(|b| b.blend)).unwrap_or(Blend::None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timer_modes() {
        let mut r = Lcg::new(0);
        let play = Timer { duration: Rp::k(2.0), flags: 0 };
        assert_eq!(play.tau(500, &mut r), (0.25, true));
        assert_eq!(play.tau(2000, &mut r), (1.0, true));
        assert!(!play.tau(2001, &mut r).1);
        let lp = Timer { duration: Rp::k(1.0), flags: Timer::LOOP };
        assert_eq!(lp.tau(1500, &mut r), (499.0 / 1000.0, true));
        let ping = Timer { duration: Rp::k(1.0), flags: Timer::PINGPONG };
        assert_eq!(ping.tau(250, &mut r), (0.25, true));
        assert_eq!(ping.tau(1250, &mut r), (0.75, true));
        assert!(!ping.tau(2001, &mut r).1);
        let rev = Timer { duration: Rp::k(1.0), flags: Timer::REVERSE };
        assert_eq!(rev.tau(250, &mut r), (0.75, true));
        assert!(!Timer::default().tau(0, &mut r).1);
        assert_eq!(r.draws, 0);
    }

    #[test]
    fn functionals() {
        let mut r = Lcg::new(0);
        let f = |kind, a, b, p| Functional { kind, min: Rp::k(a), max: Rp::k(b), pow: Rp::k(p) };
        assert_eq!(f(FnKind::Const, 3.0, 9.0, 1.0).eval(0.5, &mut r), 3.0);
        assert_eq!(f(FnKind::Linear, 1.0, 3.0, 1.0).eval(0.5, &mut r), 2.0);
        assert_eq!(f(FnKind::NPower, 0.0, 4.0, 2.0).eval(0.5, &mut r), 1.0);
        assert_eq!(f(FnKind::Power, -2.0, 2.0, 2.0).eval(0.25, &mut r), -1.0);
        let peak = f(FnKind::Peak, 0.0, 1.0, 1.0);
        assert_eq!([0.0, 0.25, 0.5, 0.75, 1.0].map(|t| peak.eval(t, &mut r)), [0.0, 0.5, 1.0, 0.5, 0.0]);
    }

    #[test]
    fn frames_by_time_and_tau() {
        let fr = |d| Frame { texture: String::new(), size: [1, 1], duration: d };
        let b =
            Bitmap { path: String::new(), axis: [0, 0], blend: Blend::None, anim: 0, frames: vec![fr(0.1), fr(0.1), fr(0.2)], total: 0.4 };
        assert_eq!(b.frame_by_time(0.0), 0);
        assert_eq!(b.frame_by_time(0.15), 1);
        assert_eq!(b.frame_by_time(0.39), 2);
        assert_eq!(b.frame_by_time(5.0), 2);
        assert_eq!(b.frame_by_tau(0.5), 1);
        assert_eq!(b.frame_for_channel(-0.05), 0);
        assert_eq!(b.frame_for_channel(-1e38), 2);
    }

    #[test]
    fn colour_and_matrix() {
        let mut a = AnimState { tau: 0.0, running: true, vals: [0.0; 18], present: 0 };
        assert_eq!(a.color(0xff10_2030), [0x10, 0x20, 0x30, 0xff]);
        a.vals[0] = 0.5;
        a.vals[4] = 300.0;
        a.present = 1 | 1 << 4;
        assert_eq!(a.color(0xff10_2030), [8, 16, 24, 44]);
        assert!(a.matrix().is_none());
        a.vals[7] = 2.0;
        a.vals[16] = 1.0;
        a.present |= 1 << 7 | 1 << 16;
        let m = a.matrix().unwrap();
        assert_eq!(m.point([1.0, 1.0, 1.0]), [2.0, 3.0, 1.0]);
    }

    #[test]
    fn names_resolve_under_texture_fx() {
        assert_eq!(resolve("/texture/fx/flares/_flare01_n"), "texture/fx/flares/_flare01_n");
        assert_eq!(resolve("smoke/smoke_turb2.dds"), "texture/fx/smoke/smoke_turb2");
        assert_eq!(resolve("\\Texture\\FX\\Rays"), "texture/fx/rays");
        assert_eq!(resolve("$/auras/aura_heal_n"), "texture/fx/auras/aura_heal_n");
    }
}
