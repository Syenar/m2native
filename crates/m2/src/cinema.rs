//! Cut-scenes and linked camera trajectories on screen (docs/missions.md
//! §5): the camera flies along the keys the world sends with
//! `Event::Script(ScriptFx::Camera | ScriptFx::CutScene)`, the HUD is
//! hidden, the interface is shuttered and locked, and the screen fader
//! darkens and clears around it. The world decides when the cinematic ends
//! and whether it is skipped; this module only shows it.
//!
//! Traced in scene.dll (REA decompile-all, exports named by the DLL):
//! `xHelper::xCamera::eTrajectory::Build` 0x100e9120 (tangents),
//! `eKeyFrame::Ease` 0x100e9060, `eKeyFrame::Calculate` 0x100e93b0 (cubic
//! Hermite), `eTrajectory::CalcFrame` 0x100e95b0, `ePlayer::HandleEvent`
//! 0x100e86e0 (the camera set from a frame); in Majesty2.exe the linked
//! player's quant 0x550800 (the entity's position added to the frame),
//! StartCSS 0x5516f0 / FinishCSS 0x551fc0 (camera saved and restored), and
//! the ScreenFader 0x550d50 / 0x550dd0 with its atoms 0x5513d0 / 0x551430.

use glam::Vec3;
use m2_render::camera::GameCamera;

use crate::world::mstate::CamKey;
use crate::world::{Id, World};

/// `eTrajectory` after `Build`: the keys with their tangents (eKeyFrame
/// +0x24 position, +0x30 look-at, +0x3c fov).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Trajectory {
    pub keys: Vec<CamKey>,
    tan_pos: Vec<[f32; 3]>,
    tan_look: Vec<[f32; 3]>,
    tan_fov: Vec<f32>,
}

/// One interpolated frame: eye, look-at point and field of view (radians).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    pub pos: [f32; 3],
    pub look: [f32; 3],
    pub fov: f32,
}

impl Trajectory {
    /// `eTrajectory::Build` (0x100e9120): with fewer than two keys nothing
    /// is built (zero tangents). Each key's tangent is divided by its
    /// tension (0.1 when |tension| < 1e-5): the first key's is `next - cur`,
    /// the last's `cur - prev`, the others' `(cur - prev) + (prev + (next -
    /// 2 cur)) * 0.5`.
    pub fn build(keys: Vec<CamKey>) -> Trajectory {
        let n = keys.len();
        let mut t = Trajectory { tan_pos: vec![[0.0; 3]; n], tan_look: vec![[0.0; 3]; n], tan_fov: vec![0.0; n], keys };
        if n < 2 {
            return t;
        }
        for i in 0..n {
            let k = t.keys[i];
            let ten = if k.tension.abs() >= 1e-5 { k.tension } else { 0.1 };
            let inv = 1.0 / ten;
            let tan = |c: f32, p: Option<f32>, nx: Option<f32>| -> f32 {
                match (p, nx) {
                    (None, Some(nx)) => (nx - c) * inv,
                    (Some(p), None) => (c - p) * inv,
                    (Some(p), Some(nx)) => ((c - p) + (p + (nx - c * 2.0)) * 0.5) * inv,
                    (None, None) => 0.0,
                }
            };
            let prev = (i > 0).then(|| t.keys[i - 1]);
            let next = (i + 1 < n).then(|| t.keys[i + 1]);
            for a in 0..3 {
                t.tan_pos[i][a] = tan(k.pos[a], prev.map(|p| p.pos[a]), next.map(|p| p.pos[a]));
                t.tan_look[i][a] = tan(k.look[a], prev.map(|p| p.look[a]), next.map(|p| p.look[a]));
            }
            t.tan_fov[i] = tan(k.fov, prev.map(|p| p.fov), next.map(|p| p.fov));
        }
        t
    }

    /// `eTrajectory::CalcFrame` (0x100e95b0) at `time` seconds: the segment
    /// whose start key is the last one before `time`, eased and Hermite
    /// interpolated; past the last key, the last key and `false` (the player
    /// stops) unless it loops. None without keys.
    pub fn frame(&self, time: &mut f32, looping: bool) -> Option<(Frame, bool)> {
        let n = self.keys.len();
        if n == 0 {
            return None;
        }
        let mut i = 0;
        while i < n && self.keys[i].time < *time {
            i += 1;
        }
        if i > 0 {
            i -= 1;
        }
        let k = &self.keys[i];
        if i + 1 < n {
            let nk = &self.keys[i + 1];
            if (nk.time - k.time).abs() < 1e-5 {
                return Some((key_frame(nk), true));
            }
            return Some((self.calculate(i, i + 1, (*time - k.time) / (nk.time - k.time)), true));
        }
        if looping {
            *time = 0.0;
            return Some((key_frame(k), true));
        }
        Some((key_frame(k), false))
    }

    /// `eKeyFrame::Calculate` (0x100e93b0): the eased parameter (the start
    /// key's `ease_from`, the end key's `ease_to`) through the cubic Hermite
    /// basis.
    fn calculate(&self, a: usize, b: usize, t: f32) -> Frame {
        let (ka, kb) = (&self.keys[a], &self.keys[b]);
        let s = ease(t, ka.ease_from, kb.ease_to);
        let s2 = s * s;
        let s3 = s2 * s;
        let h00 = (s3 * 2.0 - s2 * 3.0) + 1.0;
        let h10 = (s3 - s2 * 2.0) + s;
        let h01 = s2 * 3.0 - s3 * 2.0;
        let h11 = s3 - s2;
        let mix = |p0: f32, m0: f32, p1: f32, m1: f32| m0 * h10 + p0 * h00 + p1 * h01 + m1 * h11;
        let mut f = Frame { pos: [0.0; 3], look: [0.0; 3], fov: 0.0 };
        for i in 0..3 {
            f.pos[i] = mix(ka.pos[i], self.tan_pos[a][i], kb.pos[i], self.tan_pos[b][i]);
            f.look[i] = mix(ka.look[i], self.tan_look[a][i], kb.look[i], self.tan_look[b][i]);
        }
        f.fov = mix(ka.fov, self.tan_fov[a], kb.fov, self.tan_fov[b]);
        f
    }
}

fn key_frame(k: &CamKey) -> Frame {
    Frame { pos: k.pos, look: k.look, fov: k.fov }
}

/// `eKeyFrame::Ease` (0x100e9060): t unchanged when `from + to` is about
/// 0; both scaled down to sum 1 when they sum past 1; a quadratic ease in
/// over `from`, linear, a quadratic ease out over `to`.
pub fn ease(t: f32, from: f32, to: f32) -> f32 {
    let sum = from + to;
    if sum.abs() < 1e-5 {
        return t;
    }
    let (mut a, mut b) = (from, to);
    if 1.0 < sum {
        a *= 1.0 / sum;
        b *= 1.0 / sum;
    }
    let f = 1.0 / ((2.0 - a) - b);
    if t < a {
        return t * (f / a) * t;
    }
    if t < 1.0 - b {
        return f * (t * 2.0 - a);
    }
    if b == 0.0 {
        return 1.0;
    }
    1.0 - (f / b) * (1.0 - t) * (1.0 - t)
}

/// The camera of a frame (ePlayer::HandleEvent 0x100e86e0 and 0x550800):
/// the target is the look-at point (plus the linked entity's position), the
/// distance the eye to look-at length, the view angle `acos(d.z) - pi/2`
/// and the yaw `-pi/2 - atan2(d.y, d.x)` of the unit eye→target direction
/// d, and the frame's field of view.
pub fn apply(cam: &mut GameCamera, f: &Frame, offset: Vec3) {
    let d = Vec3::new(f.look[0] - f.pos[0], f.look[1] - f.pos[1], f.look[2] - f.pos[2]);
    let l2 = d.length_squared();
    let (dir, dist) = if l2 <= 1e-12 { (Vec3::new(0.0, 0.0, -1.0), 0.0) } else {
        let l = l2.sqrt();
        (d * (1.0 / l), l)
    };
    cam.target = Vec3::new(f.look[0], f.look[1], f.look[2]) + offset;
    cam.distance = dist;
    cam.pitch = (dir.z.clamp(-1.0, 1.0) as f64).acos() as f32 - std::f32::consts::FRAC_PI_2;
    cam.yaw = -std::f32::consts::FRAC_PI_2 - dir.y.atan2(dir.x);
    if f.fov > 0.0 {
        cam.fov = f.fov;
    }
}

/// The ScreenFader (Majesty2.exe 0x550ce0): a black sprite of alpha `a`.
/// `m2FadeOut t` (0x551430: a = 1, direction -1) clears the screen from
/// black over t seconds; `m2FadeIn t` (0x5513d0: a = 0, direction +1)
/// darkens it. Every quant (0x550d50) a += direction / t × delta while a is
/// in [0, 1]; once outside, the fader stops and is clear [O; which atom is
/// which name: I, from the CSS strings].
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Fader {
    pub alpha: f32,
    pub dir: i32,
    pub secs: f32,
}

impl Fader {
    pub fn fade_out(&mut self, secs: f32) {
        *self = Fader { alpha: 1.0, dir: -1, secs };
    }
    /// m2FadeIn (atom 0x5513d0: alpha 0, rising) [I: which atom is which].
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn fade_in(&mut self, secs: f32) {
        *self = Fader { alpha: 0.0, dir: 1, secs };
    }
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn active(&self) -> bool {
        self.dir != 0
    }
    /// One quant of `delta` game seconds.
    pub fn quant(&mut self, delta: f32) {
        if self.dir != 0 && (0.0..=1.0).contains(&self.alpha) {
            self.alpha += self.dir as f32 / self.secs * delta;
        } else {
            *self = Fader::default();
        }
    }
    /// The sprite's alpha byte (0x550dd0: alpha × 255 clamped, rounded).
    pub fn byte(&self) -> u8 {
        if self.dir == 0 {
            return 0;
        }
        (self.alpha * 255.0).clamp(0.0, 255.0).round() as u8
    }
}

/// A camera trajectory being shown.
#[derive(Debug, Clone)]
pub struct Playing {
    #[allow(dead_code)]
    pub name: String,
    pub traj: Trajectory,
    /// The linked entity (LinkedCameraPlayer +0x20); None: world keys.
    pub entity: Option<Id>,
    /// Game ms the trajectory started.
    pub start: i64,
    /// CalcFrame said stop: the camera holds the last key.
    pub stopped: bool,
}

/// The cinematic state of the screen.
#[derive(Debug, Clone, Default)]
pub struct Cinema {
    pub playing: Option<Playing>,
    /// The cinematic mode (HUD hidden, shutter, input locked) is on.
    pub active: bool,
    /// The game camera saved at StartCSS (0x434ee0) and put back at
    /// FinishCSS (0x435180).
    saved: Option<GameCamera>,
    pub fader: Fader,
    /// Game ms of the last quant seen (the fader's delta).
    last: Option<i64>,
}

/// The letterbox bars' share of the screen height, each [I: StartCSS sends
/// `shutter/on` to the scene view (0x63fba0); what the view draws for it
/// was not found in the decompiled modules].
pub const SHUTTER: f32 = 0.1;

impl Cinema {
    /// React to the world's script events of this quant.
    pub fn event(&mut self, fx: &crate::world::mstate::ScriptFx, now: i64, cam: &GameCamera) {
        use crate::world::mstate::ScriptFx as F;
        match fx {
            F::Camera { trajectory, entity, keys } => self.start(trajectory, keys, *entity, now, cam),
            F::CutScene { name, keys } => self.start(name, keys, None, now, cam),
            // 0x551c10: `{m2FadeOut 10000000}`: black for the rest.
            F::Skip => self.fader.fade_out(10_000_000.0),
            F::CinematicEnd => {}
            _ => {}
        }
    }

    fn start(&mut self, name: &str, keys: &[CamKey], entity: Option<Id>, now: i64, cam: &GameCamera) {
        if keys.is_empty() {
            return;
        }
        if !self.active {
            self.active = true;
            self.saved = Some(cam.clone());
            // StartCSS: `{m2FadeOut <m2CSSFadeTime>}` (1 s).
            self.fader.fade_out(crate::world::mstate::CSS_FADE_MS as f32 / 1000.0);
        }
        // ePlayer::Start (0x100e8900) replaces a camera still running.
        self.playing = Some(Playing { name: name.to_owned(), traj: Trajectory::build(keys.to_vec()), entity, start: now, stopped: false });
    }

    /// One frame: the fader runs on game time; the camera follows the
    /// trajectory; at the world's FinishCSS the camera comes back.
    pub fn frame(&mut self, w: &World, cam: &mut GameCamera) {
        let now = w.now();
        let delta = self.last.map_or(0, |l| (now - l).max(0));
        self.last = Some(now);
        if delta > 0 {
            self.fader.quant(delta as f32 / 1000.0);
        }
        if self.active && w.script.cinematic.is_none() {
            // FinishCSS: the camera saved at the start, a 1 s fade.
            self.active = false;
            self.playing = None;
            if let Some(c) = self.saved.take() {
                *cam = c;
            }
            self.fader.fade_out(crate::world::mstate::CSS_FADE_MS as f32 / 1000.0);
            return;
        }
        let Some(p) = self.playing.as_mut() else { return };
        let mut t = (now - p.start) as f32 / 1000.0;
        let Some((f, go)) = p.traj.frame(&mut t, false) else { return };
        p.stopped |= !go;
        let offset = match p.entity {
            None => Vec3::ZERO,
            Some(id) => w.ents.get(&id).map_or(Vec3::ZERO, |e| Vec3::new(e.pos.x, e.pos.y, e.z)),
        };
        apply(cam, &f, offset);
    }

    /// The HUD and the player's input are off (m2GUIVisible 0,
    /// m2LockGuiInput 1, scene control disabled).
    pub fn locked(&self) -> bool {
        self.active
    }

    /// The shutter bars and the fader over the frame.
    pub fn draw(&self, w: i32, h: i32) -> m2_ui::DrawList {
        let mut l = m2_ui::DrawList::default();
        let clip = m2_ui::Rect { x: 0, y: 0, w, h };
        let (wf, hf) = (w as f32, h as f32);
        if self.active {
            let bar = (hf * SHUTTER).round();
            l.cmds.push(m2_ui::DrawCmd::Fill { dst: [0.0, 0.0, wf, bar], color: 0xff00_0000, clip });
            l.cmds.push(m2_ui::DrawCmd::Fill { dst: [0.0, hf - bar, wf, hf], color: 0xff00_0000, clip });
        }
        let a = self.fader.byte();
        if a > 0 {
            l.cmds.push(m2_ui::DrawCmd::Fill { dst: [0.0, 0.0, wf, hf], color: (a as u32) << 24, clip });
        }
        l
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(time: f32, x: f32) -> CamKey {
        CamKey { time, pos: [x, 0.0, 10.0], look: [x, 10.0, 0.0], fov: 65.0f32 * 0.017453292, ease_from: 0.0, ease_to: 0.0, tension: 1.0 }
    }

    #[test]
    fn ease_shapes() {
        assert_eq!(ease(0.3, 0.0, 0.0), 0.3);
        // Ends are fixed; the middle is linear in t with slope 1/(1 - (a+b)/2).
        for (a, b) in [(0.5, 0.0), (0.0, 0.5), (0.25, 0.25), (2.0, 0.0)] {
            assert!(ease(0.0, a, b).abs() < 1e-6);
            assert!((ease(1.0, a, b) - 1.0).abs() < 1e-6, "{a} {b}");
        }
        assert!((ease(0.5, 0.25, 0.25) - 0.5).abs() < 1e-6);
        assert!(ease(0.1, 0.5, 0.0) < 0.1);
    }

    #[test]
    fn hermite_hits_the_keys_and_stops_after_the_last() {
        let t = Trajectory::build(vec![key(0.0, 0.0), key(1.0, 10.0), key(3.0, 20.0)]);
        // Tangents: first next-cur, middle (next-prev)/2, last cur-prev.
        assert_eq!(t.tan_pos[0][0], 10.0);
        assert_eq!(t.tan_pos[1][0], 10.0);
        assert_eq!(t.tan_pos[2][0], 10.0);
        for (time, x) in [(0.0, 0.0), (1.0, 10.0), (3.0, 20.0)] {
            let mut tt = time;
            let (f, go) = t.frame(&mut tt, false).unwrap();
            assert!((f.pos[0] - x).abs() < 1e-4, "{time}: {}", f.pos[0]);
            assert!(go);
        }
        let mut tt = 3.5;
        let (f, go) = t.frame(&mut tt, false).unwrap();
        assert_eq!(f.pos[0], 20.0);
        assert!(!go);
        let mut tt = 3.5;
        assert!(t.frame(&mut tt, true).unwrap().1);
        assert_eq!(tt, 0.0);
    }

    #[test]
    fn camera_from_frame() {
        let mut cam = GameCamera::new(Default::default());
        // Eye on +Y of the target, 45 degrees up: yaw 0, pitch pi/4.
        let f = Frame { pos: [0.0, 10.0, 10.0], look: [0.0, 0.0, 0.0], fov: 1.0 };
        apply(&mut cam, &f, Vec3::new(1.0, 2.0, 0.0));
        assert!((cam.pitch - std::f32::consts::FRAC_PI_4).abs() < 1e-5);
        assert!(cam.yaw.abs() < 1e-5);
        assert!((cam.distance - 200f32.sqrt()).abs() < 1e-4);
        assert_eq!(cam.target, Vec3::new(1.0, 2.0, 0.0));
        let e = cam.eye();
        assert!((e - Vec3::new(1.0, 12.0, 10.0)).length() < 1e-3, "{e:?}");
    }

    #[test]
    fn fader_runs_and_clears() {
        let mut f = Fader::default();
        f.fade_out(1.0);
        assert_eq!(f.byte(), 255);
        f.quant(0.5);
        assert_eq!(f.byte(), 128);
        f.quant(0.6);
        f.quant(0.05);
        assert!(!f.active());
        assert_eq!(f.byte(), 0);
    }
}
