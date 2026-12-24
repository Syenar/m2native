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
//! The port removes such a tree from the drawing at once; the fall, the fade
//! and the randomizer draws are not reproduced [I], and the hit is the tree's
//! trunk point inside the box (the trunk's cylinder volume is left out) [I].

/// WoodCutter's growth of the `build_area` half extents (0x42f8f0: `* 1.5`).
pub const AREA_GROWTH: f32 = 1.5;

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
