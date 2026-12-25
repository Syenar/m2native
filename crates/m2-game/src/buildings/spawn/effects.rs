//! `Game::BuildingSpawnEffects` (extender `building_spawn_effects`, ctor
//! 0x5397d0, factory 0x5398b0) and its WoodCutter effect, read from
//! Majesty2.exe through REA:
//!
//! - 0x539730 fills the extender with one effect from each factory of the
//!   list at DAT_00a0f6dc (WoodCutter 0x42f380, DonkeyKiller, EntityPreparer)
//!   and listens for events 0x6ad10f and 0x6ad107 [O].
//! - 0x5396d0: event 0x6ad10f (data: the building entity) runs slot 3 of
//!   every effect (0x539640); 0x6ad107 runs slot 4 (0x539670) [O].
//! - 0x6ad10f is sent by 0x54e8b0, which the building extender runs from
//!   0x546e00 when it lays down the building's ground stamp and
//!   `buildground` (0x547850, on notify 7 of the building extender,
//!   0x54b080, and from 0x41b1c0) and on notify 7 of `buildground`
//!   (0x54f030) [O]. Notify 7 is taken to be the start every entity gets
//!   when it enters the world, map-loaded or spawned [I].
//! - WoodCutter slot 3 is 0x42f8f0 (vftable 0x8843c8) [O]: it takes the
//!   building's `build_area` zone (tag 0x42f4c0; none: logs "Can't find build
//!   area zone in building"), copies its oriented box with both half extents
//!   times 1.5, intersects the scene with it (0x42f8a0 -> `_IntersectMain`,
//!   mask 1) and for each hit entity that has a `tree_extender` (id
//!   DAT_00a0f0dc, name fn 0x65dec0) calls 0x65d850 on it [O].
//! - 0x65d850 knocks the tree over: the pillar simulator gets a fall
//!   direction (three draws of the synced randomizer when the notify carries
//!   no `position`), flag 8, and, when SimulationTry succeeds, a fourth draw
//!   for the spin [O]; the tree then fades (`tree_extender {FadeTime 9}`).
//!
//! - 0x65d850 runs `SoftDeleter` (0x745080 -> 0x744ff0, unless the tree has
//!   one) with the tree's FadeTime: it ends `round(FadeTime * 1000)` ms on
//!   and 0x744ca0 draws the tree at `max(left / FadeTime, 0.01)`, then
//!   deletes it [O]. Every tree def says `{FadeTime 9}` (`properties/tree.inc`
//!   and 24 more defs) [O, game data].
//!
//! The port draws the same RNG values in the same order ([`fall_spin`]),
//! hides the tree's static model, and draws it falling and fading for
//! FadeTime. The hit is the tree's trunk point inside the box (the trunk's
//! cylinder volume is left out), the trees are visited in map order (the
//! order of `_IntersectMain` is not read), SimulationTry is taken to succeed
//! (every tree has `simulator.pillar {able 1}`), and the topple itself
//! (physics.dll's pillar body under gravity) is modelled as a rod turning
//! about its foot ([`fall_angle`]) [I].

/// WoodCutter's growth of the `build_area` half extents (0x42f8f0: `* 1.5`).
pub const AREA_GROWTH: f32 = 1.5;

/// FadeTime of every tree def (`tree_extender {FadeTime 9}`), seconds.
pub const TREE_FADE_S: f32 = 9.0;
/// The SoftDeleter's run, ms (0x744ff0: `round(fade * 1000)`).
pub const TREE_FADE_MS: i64 = 9000;

/// The draw `((r >> 8) - 2^23 + 0.5) * 2^-23` (0x65d850; constants at
/// 0x9c381c = 8388608.0 and 1.1920929e-07): uniform in [-1, 1).
fn signed_unit(r: u32) -> f32 {
    (((r >> 8) as f32 - 8388608.0) + 0.5) * 1.1920929e-07
}

/// 0x65d850 without a `position` in the notify: the spin (angular velocity,
/// rad/s, about a horizontal axis; z is 0) the tree's body gets from the
/// four synced draws `r` in order. Draws 1..3 are z, y, x of a direction
/// in the cube; below |d|² = 1e-10 (0x9c3818) the direction is K's x, y
/// (0, 0). Draw 4 is made whether or not it is used: with |d.xy|² <= 1e-5
/// the spin axis comes from I (1, 0, 0) unscaled, else d.xy is scaled to
/// `(r4 >> 8) * 7.490141e-08 + 1.0681416` (1.068..2.325 rad/s). The spin is
/// K x (d.x, d.y, 0) = (-d.y, d.x, 0), so the top moves along d [O].
pub fn fall_spin(r: [u32; 4]) -> [f32; 2] {
    let (z, y, x) = (signed_unit(r[0]), signed_unit(r[1]), signed_unit(r[2]));
    let l2 = x * x + y * y + z * z;
    let (mut dx, mut dy) = if l2 <= 1e-10 { (0.0, 0.0) } else { let k = 1.0 / l2.sqrt(); (x * k, y * k) };
    let h2 = dx * dx + dy * dy;
    if h2 <= 1e-5 {
        dx = 1.0;
        dy = 0.0;
    } else {
        let k = ((r[3] >> 8) as f32 * 7.490141e-08 + 1.0681416) / h2.sqrt();
        dx *= k;
        dy *= k;
    }
    [-dy, dx]
}

/// The tree's lean (radians from upright) `t` s after it was felled with
/// spin `w0` rad/s, as a rod of length `len` m turning about its foot under
/// gravity (`θ'' = 3g / (2 len) · sin θ`), stopping on the ground at π/2
/// [I: the pillar body lives in physics.dll, not read]. Fixed 10 ms steps,
/// so the same `t` always gives the same angle.
pub fn fall_angle(t: f32, w0: f32, len: f32) -> f32 {
    let k = 3.0 * 9.81 / (2.0 * len.max(0.5));
    let (mut a, mut w) = (0.0f32, w0.abs());
    let steps = (t.max(0.0) / 0.01) as u32;
    for _ in 0..steps {
        w += k * a.sin() * 0.01;
        a += w * 0.01;
        if a >= std::f32::consts::FRAC_PI_2 {
            return std::f32::consts::FRAC_PI_2;
        }
    }
    a
}

/// SoftDeleter's opacity (0x744ca0) `ms` after the start of a `total_ms` run.
pub fn fade_opacity(ms: i64, total_ms: i64) -> f32 {
    let left = (total_ms - ms) as f32 / 1000.0;
    let total = total_ms as f32 / 1000.0;
    let done = ((total - left) / total.max(1.1920929e-07)).max(1.1920929e-07);
    (1.0 - done).max(0.01)
}

/// Whether WoodCutter (0x42f8f0) of a building at `pos` facing `fwd` fells a
/// tree whose trunk stands at `tree`. `area` is the building's `build_area`
/// zone in model space, scale applied: centre x, y and half extents along the
/// model's forward and side axes. The model frame is (forward, side) with
/// side = (-fwd.y, fwd.x), as the building is placed.
pub fn fells(pos: [f32; 2], fwd: [f32; 2], area: [f32; 4], tree: [f32; 2]) -> bool {
    let l = (fwd[0] * fwd[0] + fwd[1] * fwd[1]).sqrt();
    let (fx, fy) = if l > 1e-6 { (fwd[0] / l, fwd[1] / l) } else { (1.0, 0.0) };
    let (sx, sy) = (-fy, fx);
    let [cx, cy, ex, ey] = area;
    let centre = [pos[0] + fx * cx + sx * cy, pos[1] + fy * cx + sy * cy];
    let (dx, dy) = (tree[0] - centre[0], tree[1] - centre[1]);
    let (u, v) = (dx * fx + dy * fy, dx * sx + dy * sy);
    u.abs() <= ex * AREA_GROWTH && v.abs() <= ey * AREA_GROWTH
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The draws inside eight tree falls' SimulationTry of run tf-13292
    /// (tools/oracle/record_treefall.js: the generator state at entry and
    /// the counter's step, all charged to traceable.dll 0x1000b768) [R].
    #[test]
    fn trunk_random_points_draw_as_the_game() {
        let runs = [(3413914063u32, 60u32), (2140987279, 60), (763972943, 63), (4114242112, 63), (1156717991, 54), (1678071509, 51), (2242145586, 66), (76988107, 60)];
        for (state, want) in runs {
            let mut s = state;
            let n = cylinder_random_points(0.98425, 8.85825, || {
                s = s.wrapping_mul(0x7FF8_A3ED).wrapping_add(0x2AA0_1D31);
                s
            });
            assert_eq!(n, want, "state {state}");
        }
    }

    /// peasant_house1's `build_area` (centre 0 0.56, extent 3.5 4) at the
    /// def's 0.9: the box grows by half on each axis.
    #[test]
    fn woodcutter_box_is_half_as_big_again() {
        let area = [0.0, 0.5055, 3.15, 3.6];
        let at = [45.83, 43.75];
        let x = [1.0, 0.0];
        // 3.15 * 1.5 = 4.725 along forward, (0.5055 ± 5.4) along side.
        assert!(fells(at, x, area, [45.83 + 4.7, 43.75]));
        assert!(!fells(at, x, area, [45.83 + 4.8, 43.75]));
        assert!(fells(at, x, area, [45.83, 43.75 + 0.5055 + 5.39]));
        assert!(!fells(at, x, area, [45.83, 43.75 + 0.5055 + 5.41]));
        assert!(fells(at, x, area, [45.83, 43.75 - 4.89]));
        assert!(!fells(at, x, area, [45.83, 43.75 - 4.91]));
    }

    #[test]
    fn the_spin_follows_the_draws() {
        // z, y, x = 0, 0, +0.5 (r>>8 = 0x800000 gives +0.5 * 2^-23 ~ 0):
        // x = (0xC00000 - 2^23 + 0.5) * 2^-23 ~ 0.5 -> d = (1, 0) after the
        // 3-D normalisation; r4 = 0 gives |w| = 1.0681416 about +y.
        let mid = 0x8000_0000u32;
        let w = fall_spin([mid, mid, 0xC000_0000, 0]);
        assert!(w[0].abs() < 1e-5 && (w[1] - 1.0681416).abs() < 1e-5, "{w:?}");
        // All draws at the middle: |d|² ~ 3·(2^-24)² > 1e-10? No: below,
        // so d = K's (0, 0) and the spin comes from I: (0, 1).
        let w = fall_spin([mid, mid, mid, 0xffff_ffff]);
        assert_eq!(w, [0.0, 1.0]);
        // The top of the range: r4 >> 8 = 2^24 - 1.
        let w = fall_spin([mid, 0xffff_ff00, mid, 0xffff_ffff]);
        let m = (w[0] * w[0] + w[1] * w[1]).sqrt();
        assert!((m - (16777215.0 * 7.490141e-08 + 1.0681416)).abs() < 1e-4, "{m}");
        assert!(w[0] < 0.0 && w[1].abs() < 1e-5, "top moves along +y: {w:?}");
    }

    #[test]
    fn the_tree_falls_and_fades() {
        assert_eq!(fall_angle(0.0, 1.5, 12.0), 0.0);
        let a1 = fall_angle(0.5, 1.5, 12.0);
        assert!(a1 > 0.75 && a1 < std::f32::consts::FRAC_PI_2, "{a1}");
        assert_eq!(fall_angle(3.0, 1.5, 12.0), std::f32::consts::FRAC_PI_2);
        assert_eq!(fade_opacity(0, TREE_FADE_MS), 1.0 - 1.1920929e-07);
        assert!((fade_opacity(4500, TREE_FADE_MS) - 0.5).abs() < 1e-6);
        assert_eq!(fade_opacity(9000, TREE_FADE_MS), 0.01);
    }

    #[test]
    fn the_box_turns_with_the_building() {
        let area = [1.0, 0.0, 4.0, 1.0];
        // Facing +y: forward is +y, side is -x; the centre is 1 m ahead.
        let up = [0.0, 2.0];
        assert!(fells([0.0, 0.0], up, area, [0.0, 6.9]));
        assert!(!fells([0.0, 0.0], up, area, [0.0, 7.1]));
        assert!(fells([0.0, 0.0], up, area, [1.4, 1.0]));
        assert!(!fells([0.0, 0.0], up, area, [1.6, 1.0]));
    }
}

/// xTraceable::eObject::CalculateRandomPoints (traceable.dll 0x1000b710)
/// for an eCylinder of radius `r` and height `h` (0x1000a840: bounds
/// (-r, -r, -h/2)..(r, r, h/2)): until 16 points are inside, three synced
/// draws (z, y, x in that order) make a point `(s >> 8) * size * 2^-24 +
/// min` per axis, kept when eCylinder::Intersecting (0x1000a450) finds it
/// inside: |z| < h/2 and sqrt(x² + y²) < r [O]. Returns the draws made.
pub fn cylinder_random_points(r: f32, h: f32, mut next: impl FnMut() -> u32) -> u32 {
    let hh = h * 0.5;
    let (min, size) = ([-r, -r, -hh], [r - -r, r - -r, hh - -hh]);
    let axis = |s: u32, k: usize| ((s >> 8) as f64 * size[k] as f64 * 5.960_464_5e-8 + min[k] as f64) as f32;
    let (mut kept, mut draws) = (0, 0);
    while kept < 16 {
        let (s1, s2, s3) = (next(), next(), next());
        draws += 3;
        let (x, y, z) = (axis(s3, 0), axis(s2, 1), axis(s1, 2));
        let d = ((x as f64 * x as f64 + y as f64 * y as f64) as f32 as f64).sqrt();
        if -hh < z && z < hh && (r as f64) > d {
            kept += 1;
        }
    }
    draws
}
