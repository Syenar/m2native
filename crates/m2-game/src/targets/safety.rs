//! The safety field: a per-kingdom grid of how safe each map cell is.
//! `Game::AI::SafetyField` scene extender ("safety_field" @0xac51c4, vt
//! 0x892a4c, factory 0x501e10, ctor 0x500c40) and the `safety_emitter`
//! entity extender (`Game::AI::SafetyEmitter`, vt 0x892b20, ctor 0x5020c0).
//!
//! Every `m2SafetyField_UpdatePeriod` seconds (quant 0x501160) the field
//! zeroes every grid, raises the emit event 0x6ad095 (every active emitter
//! and fear flag adds its power over a square of cells) and then 0x6ad096
//! (heroes' SafetyReflex 0x4ee120 reads the result; `crate::behaviour::modifiers`).
//! Friends add, enemies subtract, so a negative cell is dangerous; the
//! danger a hero's scorers use is `-value` there (0x4c49e0).

use m2_sim::num::{st, trunc0, Lcg};
use m2_sim::timers::Periodic;

/// The map's grid settings (`{"safety_field" {widthresolution ..}
/// {heightresolution ..} {widthcellspacing ..} {heightcellspacing ..}}` in
/// the .mi, loader 0x4ffef0). The cell spacings are replaced at init.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SafetyFieldDef {
    /// +0x1c `widthresolution` (ctor 32.0)
    pub nx: f32,
    /// +0x20 `heightresolution` (ctor 32.0)
    pub ny: f32,
    /// +0x24 `widthcellspacing` (ctor 1.0)
    pub cw: f32,
    /// +0x28 `heightcellspacing` (ctor 1.0)
    pub ch: f32,
}

impl Default for SafetyFieldDef {
    fn default() -> Self {
        SafetyFieldDef { nx: 32.0, ny: 32.0, cw: 1.0, ch: 1.0 }
    }
}

/// The field. Grids are kept in the order their kingdoms were added
/// (event 0x6ad079 add 0x500d60, 0x6ad07a remove 0x500bf0); each is
/// `trunc(nx)` columns of `trunc(ny)` cells, indexed `[ix][iy]`.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SafetyField<K> {
    pub def: SafetyFieldDef,
    /// +0x2c map width (clip x1 - x0), set at init; the ctor 0x500c40
    /// stores 1.0.
    pub w: f32,
    /// +0x30 map height (clip y1 - y0); ctor 1.0.
    pub h: f32,
    /// +0x34
    pub initialized: bool,
    /// +0x38 the rebuild timer.
    pub timer: Periodic,
    pub grids: Vec<(K, Vec<f32>)>,
}

impl<K: Copy + PartialEq> SafetyField<K> {
    pub fn new(def: SafetyFieldDef) -> Self {
        SafetyField { def, w: 1.0, h: 1.0, initialized: false, timer: Periodic::default(), grids: Vec::new() }
    }

    fn cols(&self) -> usize {
        trunc0(self.def.nx as f64).max(0) as usize
    }

    fn rows(&self) -> usize {
        trunc0(self.def.ny as f64).max(0) as usize
    }

    /// 0x501110: size from the map clip rectangle (ClipperCommon x0, y0,
    /// x1, y1), `cw = st(w / nx)`, `ch = st(h / ny)`, a grid per kingdom.
    pub fn init(&mut self, clip: [f32; 4], kingdoms: &[K]) {
        self.w = st(clip[2] as f64 - clip[0] as f64);
        self.h = st(clip[3] as f64 - clip[1] as f64);
        self.def.cw = st(self.w as f64 / self.def.nx as f64);
        self.def.ch = st(self.h as f64 / self.def.ny as f64);
        for &k in kingdoms {
            self.add_kingdom(k);
        }
        self.initialized = true;
    }

    /// 0x500d60 (event 0x6ad079): append a zeroed grid for the kingdom.
    pub fn add_kingdom(&mut self, k: K) {
        if self.grids.iter().any(|g| g.0 == k) {
            return;
        }
        let n = self.cols() * self.rows();
        self.grids.push((k, vec![0.0; n]));
    }

    /// 0x500bf0 (event 0x6ad07a).
    pub fn remove_kingdom(&mut self, k: K) {
        self.grids.retain(|g| g.0 != k);
    }

    /// 0x500bb0: zero every grid.
    pub fn clear(&mut self) {
        for g in &mut self.grids {
            g.1.iter_mut().for_each(|c| *c = 0.0);
        }
    }

    /// The quant 0x501160: true when a rebuild is due (the caller then
    /// runs [`SafetyField::rebuild`]). The first poll starts the timer at a
    /// random phase (one synced draw) and fires.
    pub fn poll(&mut self, now_ms: i64, period: f32, rng: &mut Lcg) -> bool {
        self.timer.poll(now_ms, period, rng)
    }

    /// One rebuild: zero the grids, then `emit_all` plays event 0x6ad095
    /// (every active emitter, in the event router's order, calls
    /// [`SafetyField::emit`]). Event 0x6ad096 follows (not modelled here).
    pub fn rebuild(&mut self, mut emit_all: impl FnMut(&mut Self)) {
        self.clear();
        emit_all(self);
    }

    fn axis(p: f32, size: f32, cell: f32, n: f32) -> usize {
        let a = (size as f64 * 0.5 + p as f64) / cell as f64;
        let max = n as f64 - 1.0;
        let v = if a < 0.0 || a.is_nan() {
            0.0
        } else if a > max {
            st(max)
        } else {
            st(a)
        };
        trunc0(v as f64).max(0) as usize
    }

    /// 0x500000: the cell holding a position (x, y), clamped to the grid.
    pub fn cell_of(&self, p: [f32; 2]) -> (usize, usize) {
        (Self::axis(p[0], self.w, self.def.cw, self.def.nx), Self::axis(p[1], self.h, self.def.ch, self.def.ny))
    }

    /// 0x500200: the kingdom's value in a cell; 0 without a grid.
    pub fn value(&self, k: K, ix: usize, iy: usize) -> f32 {
        let rows = self.rows();
        self.grids
            .iter()
            .find(|g| g.0 == k)
            .and_then(|g| g.1.get(ix * rows + iy).copied())
            .unwrap_or(0.0)
    }

    /// The value for kingdom `k` at a position (what 0x4c49e0 reads with the
    /// owner's kingdom and the target's position).
    pub fn value_at(&self, k: K, p: [f32; 2]) -> f32 {
        let (ix, iy) = self.cell_of(p);
        self.value(k, ix, iy)
    }

    /// The cell box an emission covers (0x500830): with `inv = 1/cw`,
    /// `rx = r*inv`, `cx = (w*0.5 + px)*inv` (all in the register),
    /// `x0 = clamp(trunc(cx - rx), 0, trunc(nx)-1)`,
    /// `x1 = clamp(trunc(cx + rx), 0, trunc(nx)-1)`; same for y. Inclusive.
    pub fn emission_box(&self, p: [f32; 2], r: f32) -> ([usize; 2], [usize; 2]) {
        let one = |pos: f32, size: f32, cell: f32, n: f32| {
            let inv = 1.0 / cell as f64;
            let rr = r as f64 * inv;
            let c = (size as f64 * 0.5 + pos as f64) * inv;
            let max = trunc0(n as f64) - 1;
            let lo = trunc0(c - rr).clamp(0, max.max(0));
            let hi = trunc0(c + rr).clamp(0, max.max(0));
            [lo as usize, hi as usize]
        };
        (one(p[0], self.w, self.def.cw, self.def.nx), one(p[1], self.h, self.def.ch, self.def.ny))
    }

    /// 0x500830: add an emitter. `own_only` false (emitters): every grid
    /// gets `cell = st(sign * power + cell)` with sign by the diplomacy code
    /// between the grid's kingdom and the emitter's (0 -> 0, 1 -> -1,
    /// 2 or 3 -> +1; unknown codes warn and reuse the previous sign).
    /// `own_only` true (fear flags): only the emitter kingdom's grid,
    /// `cell = st(power + cell)`.
    pub fn emit(&mut self, k: K, p: [f32; 2], r: f32, power: f32, own_only: bool, relation: impl Fn(K, K) -> u8) {
        let (xs, ys) = self.emission_box(p, r);
        let rows = self.rows();
        let mut sign = 0.0f64;
        for g in &mut self.grids {
            let s = if own_only {
                if g.0 != k {
                    continue;
                }
                1.0
            } else {
                sign = match relation(g.0, k) {
                    0 => 0.0,
                    1 => -1.0,
                    2 | 3 => 1.0,
                    _ => sign,
                };
                sign
            };
            let add = s * power as f64;
            for ix in xs[0]..=xs[1] {
                for iy in ys[0]..=ys[1] {
                    if let Some(c) = g.1.get_mut(ix * rows + iy) {
                        *c = st(add + *c as f64);
                    }
                }
            }
            if own_only {
                break;
            }
        }
    }
}

/// `safety_emitter` extender (size 0x2c, factory 0x502630, load 0x502140
/// keys `is_active`/`isactive`, `power`/`emissionpower`,
/// `radius`/`emissionradius`; DDA 0x5023e0 wants power >= 0, radius >= 1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SafetyEmitter {
    /// +0x20 (default true)
    pub is_active: bool,
    /// +0x24
    pub power: f32,
    /// +0x28
    pub radius: f32,
}

impl Default for SafetyEmitter {
    fn default() -> Self {
        SafetyEmitter { is_active: true, power: 0.0, radius: 0.0 }
    }
}

impl SafetyEmitter {
    /// 0x5022d0: heroes add their level (`Level` +0x1c) to the power.
    /// Passed on as `st(...)` (handler 0x502320).
    pub fn emit_power(&self, hero_level: Option<i32>) -> f32 {
        st(hero_level.unwrap_or(0) as f64 + self.power as f64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field() -> SafetyField<u8> {
        let mut f = SafetyField::new(SafetyFieldDef::default());
        // 256 x 256 map centred on 0: cells of 8.
        f.init([-128.0, -128.0, 128.0, 128.0], &[0, 1]);
        f
    }

    #[test]
    fn ctor_defaults_before_init() {
        // Ctor 0x500c40: nx = ny = 32, cw = ch = W = H = 1.0, not initialised.
        let mut f = SafetyField::<u8>::new(SafetyFieldDef::default());
        assert_eq!((f.w, f.h, f.def.cw, f.def.ch), (1.0, 1.0, 1.0, 1.0));
        assert!(!f.initialized);
        // A grid added before init (event 0x6ad079): cell = trunc((W/2 + p)/cw).
        f.add_kingdom(0);
        assert_eq!(f.cell_of([1.6, 0.6]), (2, 1));
        assert_eq!(f.cell_of([40.0, 31.4]), (31, 31));
    }

    #[test]
    fn cells_clamp() {
        let f = field();
        assert_eq!(f.def.cw, 8.0);
        assert_eq!(f.cell_of([0.0, 0.0]), (16, 16));
        assert_eq!(f.cell_of([-500.0, 500.0]), (0, 31));
        assert_eq!(f.cell_of([-120.0, 7.9]), (1, 16));
    }

    #[test]
    fn emitters_sign_by_relation() {
        let mut f = field();
        let rel = |a: u8, b: u8| if a == b { 3 } else { 1 };
        // Hero of kingdom 1 at the centre: power 15 + level 3, radius 10.
        let e = SafetyEmitter { is_active: true, power: 15.0, radius: 10.0 };
        f.emit(1, [0.0, 0.0], e.radius, e.emit_power(Some(3)), false, rel);
        assert_eq!(f.emission_box([0.0, 0.0], 10.0), ([14, 17], [14, 17]));
        assert_eq!(f.value_at(1, [0.0, 0.0]), 18.0);
        assert_eq!(f.value_at(0, [0.0, 0.0]), -18.0);
        assert_eq!(f.value_at(0, [40.0, 0.0]), 0.0);
        // A fear flag of kingdom 0 only touches kingdom 0.
        f.emit(0, [0.0, 0.0], 20.0, -25.0, true, rel);
        assert_eq!(f.value_at(0, [0.0, 0.0]), -43.0);
        assert_eq!(f.value_at(1, [0.0, 0.0]), 18.0);
        f.clear();
        assert_eq!(f.value_at(1, [0.0, 0.0]), 0.0);
        assert_eq!(f.value(7, 0, 0), 0.0);
    }

    #[test]
    fn first_poll_draws_and_fires() {
        let mut f = field();
        let mut rng = Lcg::new(1);
        assert!(f.poll(0, 2.0, &mut rng));
        assert_eq!(rng.counter, 1);
    }
}
