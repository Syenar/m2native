//! Unit ground movement: `Game::AI::FootMover` (Majesty2.exe 0x4eca80) and
//! the scene.dll trajectory and path controller. See docs/simulation.md §2.

use crate::num::st;

// The original multiplies by these as 32-bit floats (`fmul dword`), so they
// are widened from f32, not written as f64 decimals.
pub const DEG: f64 = 0.017453292_f32 as f64;
const HALF_DEG: f64 = 0.008726646_f32 as f64; // 0x88ebb4

/// Speed modes (table 0xac4f6c).
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpeedMode {
    Walk = 0,
    Run = 1,
    Slow = 2,
}

/// The movement fields of a FootMover, after its definition has loaded.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone)]
pub struct FootMover {
    pub speed: [f32; 3],
    /// Degrees per second.
    pub angle_speed: f32,
    pub step_length: f32,
    pub r_min: f32,
    pub r: f32,
    pub mode: SpeedMode,
    pub cur_speed: f32,
    /// `SpeedProperty.factor`, or `None` when the entity has no speed property.
    pub factor: Option<f32>,
    pub disabled: bool,
}

impl Default for FootMover {
    fn default() -> Self {
        let mut m = FootMover {
            speed: [1.0; 3],
            angle_speed: 45.0,
            step_length: 1.0,
            r_min: 0.0,
            r: 0.0,
            mode: SpeedMode::Walk,
            cur_speed: 0.0,
            factor: None,
            disabled: false,
        };
        m.update_radii();
        m
    }
}

impl FootMover {
    /// From a definition's `{speed w r s}{angleSpeed}{stepLength}`.
    pub fn new(speed: [f32; 3], angle_speed: f32, step_length: f32, has_speed_property: bool) -> Self {
        let mut m = FootMover { speed, angle_speed, step_length, factor: has_speed_property.then_some(1.0), ..Default::default() };
        m.spawn();
        m
    }

    /// Turning radii (0x4eb460): k = 1 / (2 sin(angleSpeed/2)),
    /// R = stepLength * k, rMin = 0.25 * stepLength * k, in that order.
    pub fn update_radii(&mut self) {
        let s = (self.angle_speed as f64 * HALF_DEG).sin();
        let k = 1.0 / (s + s);
        let step = self.step_length as f64;
        self.r = st(step * k);
        self.r_min = st(0.25 * step * k);
    }

    /// `NC_Spawn`: radii and effective speed.
    pub fn spawn(&mut self) {
        self.update_radii();
        self.update_speed();
    }

    /// 0x4ebd30: `curSpeed = speed[mode] * factor`.
    pub fn update_speed(&mut self) {
        self.cur_speed = st(self.speed[self.mode as usize] as f64 * self.factor.unwrap_or(1.0) as f64);
    }

    pub fn set_speed_mode(&mut self, mode: SpeedMode) {
        self.mode = mode;
        self.update_speed();
    }

    /// `ApplySpeedFactor` (0x4eadc0). No-op without a speed property.
    pub fn apply_speed_factor(&mut self, f: f32) {
        if let Some(x) = self.factor.as_mut() {
            *x = snap_one(st(*x as f64 * f as f64));
            self.update_speed();
        }
    }

    /// `RemoveSpeedFactor` (0x4eae60).
    pub fn remove_speed_factor(&mut self, f: f32) {
        if let Some(x) = self.factor.as_mut() {
            *x = snap_one(st(*x as f64 / f as f64));
            self.update_speed();
        }
    }

    /// Largest heading change this quant, in radians (`MoveStep`).
    pub fn turn_step(&self, delta: f32) -> f32 {
        st(self.angle_speed as f64 * delta as f64 * DEG)
    }

    /// `NC_GetVelocity`: displacement this quant along the facing.
    pub fn step_distance(&self, delta: f32) -> f32 {
        st(self.cur_speed as f64 * delta as f64)
    }
}

fn snap_one(x: f32) -> f32 {
    if (x - 1.0).abs() <= 0.01 { 1.0 } else { x }
}

/// Wrap a heading error into (-π, π] with the single ±2π correction the
/// original applies.
pub fn wrap_once(mut a: f64) -> f64 {
    use std::f64::consts::PI;
    if a > PI {
        a -= 2.0 * PI;
    } else if a < -PI {
        a += 2.0 * PI;
    }
    a
}

/// `RotateStep`: clamp the heading error to ±step.
pub fn rotate_step(err: f32, step: f32) -> f32 {
    err.clamp(-step, step)
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq)]
pub struct V2 {
    pub x: f32,
    pub y: f32,
}

impl V2 {
    pub fn new(x: f32, y: f32) -> Self {
        V2 { x, y }
    }
}

/// A trajectory segment (`eLine` / `eArc`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Seg {
    Line { a: V2, b: V2 },
    /// Centre, radius, start angle, signed sweep (radians, stored as f32).
    Arc { c: V2, r: f32, a0: f32, sweep: f32 },
}

impl Seg {
    pub fn len(&self) -> f32 {
        match *self {
            Seg::Line { a, b } => st(((b.x - a.x) as f64).hypot((b.y - a.y) as f64)),
            Seg::Arc { r, sweep, .. } => st(r as f64 * (sweep as f64).abs()),
        }
    }
    pub fn pos(&self, t: f32) -> V2 {
        match *self {
            Seg::Line { a, b } => V2::new(st(a.x as f64 + (b.x - a.x) as f64 * t as f64), st(a.y as f64 + (b.y - a.y) as f64 * t as f64)),
            Seg::Arc { c, r, a0, sweep } => {
                let ang = a0 as f64 + t as f64 * sweep as f64;
                V2::new(st(c.x as f64 + r as f64 * ang.cos()), st(c.y as f64 + r as f64 * ang.sin()))
            }
        }
    }
    /// Unit tangent (facing mode 0). A degenerate line faces (1, 0).
    pub fn tangent(&self, t: f32) -> V2 {
        match *self {
            Seg::Line { a, b } => {
                let (dx, dy) = ((b.x - a.x) as f64, (b.y - a.y) as f64);
                let l = dx.hypot(dy);
                if l == 0.0 { V2::new(1.0, 0.0) } else { V2::new(st(dx / l), st(dy / l)) }
            }
            Seg::Arc { a0, sweep, .. } => {
                let ang = a0 as f64 + t as f64 * sweep as f64;
                let s = (sweep as f64).signum();
                V2::new(st(-ang.sin() * s), st(ang.cos() * s))
            }
        }
    }
}

pub const FLAG_CORNER: u8 = 1;
pub const FLAG_STOP: u8 = 2;

/// `ePath::Build` (scene 0x101068a0): segment flags.
pub fn build_flags(segs: &[Seg]) -> Vec<u8> {
    let n = segs.len();
    let mut f = vec![0u8; n];
    if n == 0 {
        return f;
    }
    f[0] |= FLAG_CORNER;
    let lim = (0.005f64).cos() as f32;
    for i in 0..n.saturating_sub(1) {
        let (a, b) = (segs[i].tangent(1.0), segs[i + 1].tangent(0.0));
        let dot = st(a.x as f64 * b.x as f64 + a.y as f64 * b.y as f64);
        if dot < lim {
            f[i] |= FLAG_STOP;
            f[i + 1] |= FLAG_CORNER;
        }
    }
    f[n - 1] |= FLAG_STOP;
    f
}

/// A simplified path controller over `Seg`. The engine-exact one, checked
/// against 30,000 recorded game steps, is `curve::Controller`.
#[derive(Debug, Clone)]
pub struct Controller {
    pub segs: Vec<Seg>,
    pub flags: Vec<u8>,
    pub seg: usize,
    pub t: f32,
}

impl Controller {
    pub fn new(segs: Vec<Seg>) -> Self {
        let flags = build_flags(&segs);
        Controller { segs, flags, seg: 0, t: 0.0 }
    }
    pub fn total(&self) -> f32 {
        st(self.segs.iter().map(|s| s.len() as f64).sum())
    }
    pub fn is_end(&self) -> bool {
        self.seg + 1 >= self.segs.len() && self.t >= 1.0
    }
    pub fn pos(&self) -> V2 {
        self.segs[self.seg].pos(self.t)
    }
    /// `MoveToEnd(d)`: advance `d` along the path, passing through corner and
    /// stop points; overshoot past the path end is dropped.
    pub fn move_to_end(&mut self, mut d: f32) {
        while d > 0.0 && !self.is_end() {
            let len = self.segs[self.seg].len();
            let left = st(len as f64 * (1.0 - self.t as f64));
            if d < left && len > 0.0 {
                self.t = st(self.t as f64 + d as f64 / len as f64);
                return;
            }
            d = st(d as f64 - left as f64);
            if self.seg + 1 < self.segs.len() {
                self.seg += 1;
                self.t = 0.0;
            } else {
                self.t = 1.0;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn radii_match_traced_values() {
        let m = FootMover::default();
        assert!((m.r_min - 0.3266407).abs() < 1e-6 && (m.r - 1.3065630).abs() < 1e-6);
        let g = FootMover::new([2.5, 3.0, 1.5], 300.0, 2.0, true);
        assert!((g.r_min - 0.5).abs() < 1e-6 && (g.r - 2.0).abs() < 1e-6);
        assert_eq!(g.cur_speed, 2.5);
    }

    #[test]
    fn per_quant_steps() {
        let g = FootMover::new([2.5, 3.0, 1.5], 300.0, 2.0, false);
        assert!((g.turn_step(0.016) - 0.0837758).abs() < 1e-6);
        let w = FootMover::new([2.4, 3.0, 1.0], 45.0, 1.0, false);
        assert!((w.step_distance(1.0 / 60.0) - 0.04).abs() < 1e-6);
    }

    #[test]
    fn speed_factor_snaps_to_one() {
        let mut m = FootMover::new([2.0, 3.0, 1.0], 90.0, 1.0, true);
        m.apply_speed_factor(1.5);
        assert_eq!(m.cur_speed, 3.0);
        m.remove_speed_factor(1.5);
        assert_eq!(m.factor, Some(1.0));
        m.set_speed_mode(SpeedMode::Run);
        assert_eq!(m.cur_speed, 3.0);
    }

    #[test]
    fn path_flags_and_controller() {
        let p = |x, y| V2::new(x, y);
        let segs = vec![Seg::Line { a: p(0.0, 0.0), b: p(3.0, 0.0) }, Seg::Line { a: p(3.0, 0.0), b: p(3.0, 4.0) }];
        let mut c = Controller::new(segs);
        assert_eq!(c.flags, vec![FLAG_CORNER | FLAG_STOP, FLAG_CORNER | FLAG_STOP]);
        assert_eq!(c.total(), 7.0);
        c.move_to_end(4.0);
        assert_eq!((c.seg, c.t), (1, 0.25));
        c.move_to_end(100.0);
        assert!(c.is_end());
        assert_eq!(c.pos(), p(3.0, 4.0));
    }
}
