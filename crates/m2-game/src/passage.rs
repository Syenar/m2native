//! The pather's cost for crossing other entities' areas: the input that
//! m2_sim's terrain cost walks take as "area cost" (scene.dll
//! `xPather::PassageCost(eHandle, eArea)` 0x100ee9f0 per area and the sum
//! over the met areas 0x100eeb30). Which areas a step meets is a spatial
//! query (`xSpatial`); this module decides what each met area costs, from
//! the entity data the gameplay model holds. See docs/gameplay.md,
//! "Entity areas".

/// The cost at and above which a passage is blocked (scene 0x10126564).
pub const BLOCKED: f32 = 100000.0;

/// An entity that owns areas, as 0x100ee9f0 reads it.
#[derive(Debug, Clone, PartialEq)]
pub struct AreaOwner {
    pub id: u32,
    /// `xEntity::Uplink` (0x1008bcf0): the entity this one is linked under.
    pub uplink: Option<u32>,
    /// Entity +0xb7 bit 0 (set for units).
    pub unit: bool,
    /// `xEntity::Stationary` (0x1005dec0): zones extender +0xdf bit 4.
    pub stationary: bool,
    /// Entity +0x54..+0x5c.
    pub pos: [f32; 3],
    /// Entity +0xb0: the player (kingdom) id.
    pub player: u8,
    /// The zones' collider id tag (set/colliders.set `colliderId`).
    pub collider_id: Option<String>,
}

/// The walker side (`xPather::eHandle`): +0 owner, +4 profile, +9 flags,
/// +0xa ignore mask.
#[derive(Debug, Clone, PartialEq)]
pub struct Walker {
    /// The walking entity (`handle+0`); None for queries without one.
    pub entity: Option<AreaOwner>,
    /// The walker's collider `collideWith` tags (its zones collider +8 mask).
    pub collide_with: Vec<String>,
    /// `handle+9` bit 0: count blockers.
    pub use_blockers: bool,
    /// `handle+0xa`: obstacle flag bits to ignore.
    pub ignore_mask: u16,
}

/// The profile side: obstacle costs by class id (`eProfile` +0x54 vector)
/// and the blockers mask (`eProfile` +0xc).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ObstacleCosts {
    pub costs: Vec<f32>,
    pub blockers: u16,
}

impl ObstacleCosts {
    /// `eProfile::ObstacleCost` (0x1005f2a0): out of range is BLOCKED.
    pub fn cost(&self, id: u8) -> f32 {
        self.costs.get(id as usize).copied().unwrap_or(BLOCKED)
    }
}

/// One met area: its owner (None for ownerless areas) and obstacle class
/// (0xFF = none).
#[derive(Debug, Clone, PartialEq)]
pub struct Area<'a> {
    pub owner: Option<&'a AreaOwner>,
    pub obstacle: u8,
}

/// `xScene::Relation(a, b)` through `ePlayers::DiplomacyGet` (0x100c2600):
/// 2 when the ids are equal, else `matrix[b][a]` for ids below 0x12, else 0.
pub fn relation(matrix: &[[i32; 18]; 18], a: u8, b: u8) -> i32 {
    if a == b {
        2
    } else if a < 0x12 && b < 0x12 {
        matrix[b as usize][a as usize]
    } else {
        0
    }
}

/// 0x100ee9f0: the cost of one met area. `flags(id)` is the obstacle
/// descriptor's flag word (+0x1c; 0 for every class in the shipped
/// obstacles.set), `rel(a, b)` is [`relation`].
pub fn area_cost(w: &Walker, area: &Area, p: &ObstacleCosts, flags: &dyn Fn(u8) -> u16, rel: &dyn Fn(u8, u8) -> i32) -> f32 {
    let owner = area.owner;
    if let (Some(o), Some(me)) = (owner, w.entity.as_ref()) {
        if o.id == me.id {
            return 0.0;
        }
    }
    if area.obstacle == 0xff {
        return 0.0;
    }
    if let (Some(o), Some(me)) = (owner, w.entity.as_ref()) {
        if o.uplink == Some(me.id) {
            return 0.0;
        }
        if o.unit {
            if !o.stationary {
                // x87: (dz² + dy²) + dx² against 0.5² (0x101aed3c).
                let d = |i: usize| o.pos[i] as f64 - me.pos[i] as f64;
                let d2 = d(2) * d(2) + d(1) * d(1) + d(0) * d(0);
                if 0.25 <= d2 {
                    return 0.0;
                }
            }
            let collides = o.collider_id.as_ref().is_some_and(|c| w.collide_with.iter().any(|t| t.eq_ignore_ascii_case(c)));
            if collides && rel(o.player, me.player) != 2 {
                return 0.0;
            }
        }
    }
    let f = flags(area.obstacle);
    if w.ignore_mask & f != 0 {
        return 0.0;
    }
    if w.use_blockers && p.blockers & f != 0 {
        return BLOCKED;
    }
    p.cost(area.obstacle)
}

/// 0x100eeb30: the met areas from last to first, summed into an f32; at a
/// running total >= BLOCKED (compared before rounding) it returns exactly
/// BLOCKED and the blocking area's owner. Otherwise it returns the last
/// sum unrounded (the x87 value left in st0), as m2_sim's cost walk takes it.
pub fn areas_cost(w: &Walker, areas: &[Area], p: &ObstacleCosts, flags: &dyn Fn(u8) -> u16, rel: &dyn Fn(u8, u8) -> i32) -> (f64, Option<Option<u32>>) {
    let mut acc: f32 = 0.0;
    let mut last = 0.0f64;
    for a in areas.iter().rev() {
        let sum = area_cost(w, a, p, flags, rel) as f64 + acc as f64;
        acc = sum as f32;
        if sum >= BLOCKED as f64 {
            return (BLOCKED as f64, Some(a.owner.map(|o| o.id)));
        }
        last = sum;
    }
    (last, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unit(id: u32, pos: [f32; 3], player: u8) -> AreaOwner {
        AreaOwner { id, uplink: None, unit: true, stationary: false, pos, player, collider_id: Some("default".into()) }
    }

    #[test]
    fn rules() {
        let p = ObstacleCosts { costs: vec![0.0, BLOCKED, 1.0, BLOCKED], blockers: 0 };
        let me = unit(1, [0.0, 0.0, 0.0], 0);
        let w = Walker { entity: Some(me.clone()), collide_with: vec!["destroyer".into(), "default".into()], use_blockers: false, ignore_mask: 0 };
        let none = |_: u8| 0u16;
        let m = [[0i32; 18]; 18];
        let rel = |a, b| relation(&m, a, b);
        let c = |o: &AreaOwner, id| area_cost(&w, &Area { owner: Some(o), obstacle: id }, &p, &none, &rel);
        // Own areas and class 0xFF are free.
        assert_eq!(c(&me, 2), 0.0);
        let mut b = AreaOwner { unit: false, ..unit(7, [3.0, 0.0, 0.0], 1) };
        assert_eq!(c(&b, 0xff), 0.0);
        // A building of another player costs its class.
        assert_eq!(c(&b, 2), 1.0);
        assert_eq!(c(&b, 1), BLOCKED);
        // Linked under the walker: free.
        b.uplink = Some(1);
        assert_eq!(c(&b, 2), 0.0);
        // A moving unit 0.5 m or more away is free; nearer, an enemy that
        // collides is free too, a friend costs.
        let far = unit(8, [0.5, 0.0, 0.0], 0);
        assert_eq!(c(&far, 2), 0.0);
        let near_friend = unit(9, [0.3, 0.3, 0.0], 0);
        assert_eq!(c(&near_friend, 2), 1.0);
        let near_enemy = unit(10, [0.3, 0.3, 0.0], 5);
        assert_eq!(c(&near_enemy, 2), 0.0);
        // Stationary units skip the distance test.
        let parked = AreaOwner { stationary: true, ..unit(11, [9.0, 0.0, 0.0], 0) };
        assert_eq!(c(&parked, 2), 1.0);
        // Out-of-range class id.
        assert_eq!(c(&parked, 9), BLOCKED);
        // Flag masks.
        let fl = |_: u8| 4u16;
        let w2 = Walker { ignore_mask: 4, ..w.clone() };
        assert_eq!(area_cost(&w2, &Area { owner: Some(&parked), obstacle: 2 }, &p, &fl, &rel), 0.0);
        let w3 = Walker { use_blockers: true, ..w.clone() };
        let p3 = ObstacleCosts { blockers: 4, ..p.clone() };
        assert_eq!(area_cost(&w3, &Area { owner: Some(&parked), obstacle: 2 }, &p3, &fl, &rel), BLOCKED);
        // No walker entity: only the class matters.
        let w4 = Walker { entity: None, ..w.clone() };
        assert_eq!(area_cost(&w4, &Area { owner: Some(&far), obstacle: 2 }, &p, &none, &rel), 1.0);
    }

    #[test]
    fn sums() {
        let p = ObstacleCosts { costs: vec![0.1, BLOCKED, 0.2, 99999.9], blockers: 0 };
        let w = Walker { entity: None, collide_with: vec![], use_blockers: false, ignore_mask: 0 };
        let none = |_: u8| 0u16;
        let rel = |_, _| 2;
        let o = [AreaOwner { unit: false, ..unit(3, [0.0; 3], 0) }, AreaOwner { unit: false, ..unit(4, [0.0; 3], 0) }];
        let a = |i: usize, id| Area { owner: Some(&o[i]), obstacle: id };
        assert_eq!(areas_cost(&w, &[], &p, &none, &rel), (0.0, None));
        // Last to first; the result is the unrounded last sum.
        let (v, b) = areas_cost(&w, &[a(0, 0), a(1, 2)], &p, &none, &rel);
        assert_eq!(b, None);
        assert_eq!(v, 0.1f32 as f64 + (0.2f32 as f64) as f32 as f64);
        assert_ne!(v, (v as f32) as f64);
        // Blocking reports the area's owner and returns exactly BLOCKED.
        assert_eq!(areas_cost(&w, &[a(0, 1), a(1, 0)], &p, &none, &rel), (100000.0, Some(Some(3))));
        // The compare uses the unrounded sum: 99999.9f + 0.1f is just
        // below 1e5 in f64 but would round to 1e5 as f32.
        let s = 99999.9f32 as f64 + 0.1f32 as f64;
        assert!(s < 100000.0 && s as f32 == 100000.0);
        assert_eq!(areas_cost(&w, &[a(0, 3), a(1, 0)], &p, &none, &rel), (s, None));
    }
}
