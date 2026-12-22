//! `m2sensor`: what a unit sees. `Game::AI::Sensor` (vt 0x8959cc, ctor
//! 0x52a690, size 0xb0, factory 0x52b7b0, load 0x52b860 -> 0x52aba0).
//!
//! Every 0.5 s (the f32 constant 0.5 @0x880130, not the loaded
//! `updateperiod`) and once at activation (notify 7, OnNotify 0x52a9b0) the
//! sensor clears its four lists and, if its owner is alive (Death extender
//! +0x18 != 0), runs its visors in def order (0x52a750). Each visor appends
//! to its own list. No RNG.

/// Which list a visor fills and which diplomacy code it matches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VisorKind {
    /// `AllyVisor` (ctor 0x42a7d0): relation 2, list +0x54.
    Ally,
    /// `EnemyVisor` (ctor 0x42a6c0): relation 1, list +0x6c.
    Enemy,
    /// `NeutralVisor` (ctor 0x429f40): relation 0, list +0x84.
    Neutral,
    /// `FellowVisor` (ctor 0x42a040, collect 0x42a100): the owner's own
    /// kingdom's units, the owner included; list +0x9c.
    Fellow,
}

impl VisorKind {
    pub fn from_name(s: &str) -> Option<VisorKind> {
        match s.to_ascii_lowercase().as_str() {
            "allyvisor" => Some(VisorKind::Ally),
            "enemyvisor" => Some(VisorKind::Enemy),
            "neutralvisor" => Some(VisorKind::Neutral),
            "fellowvisor" => Some(VisorKind::Fellow),
            _ => None,
        }
    }

    /// Diplomacy code matched by the entity visors (0x42a330).
    pub fn relation(self) -> Option<u8> {
        match self {
            VisorKind::Neutral => Some(0),
            VisorKind::Enemy => Some(1),
            VisorKind::Ally => Some(2),
            VisorKind::Fellow => None,
        }
    }
}

/// One visor: its kind and its own radius (visor+8; 0 = use the sensor's
/// `ViewRadius`, which is what every shipped def does).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Visor {
    pub kind: VisorKind,
    pub radius: f32,
}

/// Sensor settings: +0xa8 `ViewRadius` (default 100.0), +0xac
/// `updateperiod` (default 0.5, loaded but unused), visors at +0x24..+0x28.
#[derive(Debug, Clone, PartialEq)]
pub struct Sensor {
    pub view_radius: f32,
    pub update_period: f32,
    pub visors: Vec<Visor>,
}

impl Default for Sensor {
    fn default() -> Self {
        Sensor { view_radius: 100.0, update_period: 0.5, visors: Vec::new() }
    }
}

/// Seconds between sensor refreshes (f32 0.5 @0x880130, subscribed to the
/// InfrequentQuantManager by 0x52a9b0).
pub const SENSOR_PERIOD: f32 = 0.5;

/// The four lists, in the engine's slot order (+0x54, +0x6c, +0x84, +0x9c).
#[derive(Debug, Clone, PartialEq)]
pub struct SensorLists<E> {
    pub ally: Vec<E>,
    pub enemy: Vec<E>,
    pub neutral: Vec<E>,
    pub fellow: Vec<E>,
}

impl<E> Default for SensorLists<E> {
    fn default() -> Self {
        SensorLists { ally: Vec::new(), enemy: Vec::new(), neutral: Vec::new(), fellow: Vec::new() }
    }
}

/// What the visors read.
pub trait SensorWorld {
    type Id: Copy;
    type Kingdom: Copy + PartialEq;
    /// Position (+0x54, +0x58, +0x5c).
    fn pos3(&self, e: Self::Id) -> [f32; 3];
    /// Death extender +0x18 != 0.
    fn alive(&self, e: Self::Id) -> bool;
    /// The entity's kingdom when its nationality has a fatherland
    /// (EntityNationality +0x2c), else None.
    fn kingdom_of(&self, e: Self::Id) -> Option<Self::Kingdom>;
    /// The kingdoms in the "kingdoms" scene extender order (+0x18..+0x1c).
    fn kingdoms(&self) -> Vec<Self::Kingdom>;
    /// Diplomacy code between two kingdoms (0x557310 via 0x42a650;
    /// 3 for the same kingdom).
    fn relation(&self, a: Self::Kingdom, b: Self::Kingdom) -> u8;
    /// The kingdom's units in unit_observer order (0x466320 / 0x42a2c0 ->
    /// vector +0xc..+0x10).
    fn units_of(&self, k: Self::Kingdom) -> Vec<Self::Id>;
    /// Every building in building_observer order (list +0x38..+0x3c).
    fn buildings(&self) -> Vec<Self::Id>;
}

fn diff(a: [f32; 3], b: [f32; 3]) -> [f64; 3] {
    [b[0] as f64 - a[0] as f64, b[1] as f64 - a[1] as f64, b[2] as f64 - a[2] as f64]
}

impl Sensor {
    /// The visor's radius as 0x42b570 returns it: its own when > 0, else
    /// the sensor's `ViewRadius`; stored as f32.
    pub fn radius_of(&self, v: &Visor) -> f32 {
        if v.radius > 0.0 {
            v.radius
        } else {
            self.view_radius
        }
    }

    /// One refresh (0x52a750).
    pub fn update<W: SensorWorld>(&self, w: &W, owner: W::Id) -> SensorLists<W::Id> {
        let mut out = SensorLists::default();
        if !w.alive(owner) {
            return out;
        }
        for v in &self.visors {
            let r = self.radius_of(v) as f64;
            let list = match v.kind {
                VisorKind::Ally => &mut out.ally,
                VisorKind::Enemy => &mut out.enemy,
                VisorKind::Neutral => &mut out.neutral,
                VisorKind::Fellow => &mut out.fellow,
            };
            collect(w, owner, v.kind, r, list);
        }
        out
    }
}

/// One visor's pass. Entity visors (0x42a330): for each kingdom whose
/// relation to the owner's is the visor's code, that kingdom's units with
/// `sqrt((dx*dx + dy*dy) + dz*dz) < r`; then every building with a kingdom
/// of that relation and `sqrt((dx*dx + dz*dz) + dy*dy) < r`. Fellow visor
/// (0x42a100): the owner kingdom's units only, `sqrt((dy*dy + dz*dz) +
/// dx*dx) < r` (the owner itself is at distance 0). Summation orders as
/// decompiled; they only matter on the exact boundary.
pub fn collect<W: SensorWorld>(w: &W, owner: W::Id, kind: VisorKind, r: f64, list: &mut Vec<W::Id>) {
    let Some(own) = w.kingdom_of(owner) else { return };
    let o = w.pos3(owner);
    match kind.relation() {
        None => {
            for u in w.units_of(own) {
                let d = diff(o, w.pos3(u));
                if ((d[1] * d[1] + d[2] * d[2]) + d[0] * d[0]).sqrt() < r {
                    list.push(u);
                }
            }
        }
        Some(code) => {
            for k in w.kingdoms() {
                if w.relation(own, k) != code {
                    continue;
                }
                for u in w.units_of(k) {
                    let d = diff(o, w.pos3(u));
                    if ((d[0] * d[0] + d[1] * d[1]) + d[2] * d[2]).sqrt() < r {
                        list.push(u);
                    }
                }
            }
            for b in w.buildings() {
                let Some(k) = w.kingdom_of(b) else { continue };
                if w.relation(own, k) != code {
                    continue;
                }
                let d = diff(o, w.pos3(b));
                if ((d[0] * d[0] + d[2] * d[2]) + d[1] * d[1]).sqrt() < r {
                    list.push(b);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct W;
    // entities: 0 owner (k0), 1 enemy unit (k1) at 5, 2 enemy unit far,
    // 3 fellow unit (k0) at 3, 4 enemy building (k1) at 4.
    impl SensorWorld for W {
        type Id = usize;
        type Kingdom = u8;
        fn pos3(&self, e: usize) -> [f32; 3] {
            [[0.0, 0.0, 0.0], [3.0, 4.0, 0.0], [30.0, 0.0, 0.0], [0.0, 3.0, 0.0], [0.0, 4.0, 0.0]][e]
        }
        fn alive(&self, _: usize) -> bool {
            true
        }
        fn kingdom_of(&self, e: usize) -> Option<u8> {
            Some([0, 1, 1, 0, 1][e])
        }
        fn kingdoms(&self) -> Vec<u8> {
            vec![0, 1]
        }
        fn relation(&self, a: u8, b: u8) -> u8 {
            if a == b {
                3
            } else {
                1
            }
        }
        fn units_of(&self, k: u8) -> Vec<usize> {
            if k == 0 {
                vec![0, 3]
            } else {
                vec![1, 2]
            }
        }
        fn buildings(&self) -> Vec<usize> {
            vec![4]
        }
    }

    #[test]
    fn lists_by_relation_and_radius() {
        let s = Sensor {
            view_radius: 10.0,
            update_period: 0.5,
            visors: vec![
                Visor { kind: VisorKind::Ally, radius: 0.0 },
                Visor { kind: VisorKind::Enemy, radius: 0.0 },
                Visor { kind: VisorKind::Fellow, radius: 0.0 },
            ],
        };
        let l = s.update(&W, 0);
        assert_eq!(l.enemy, vec![1, 4]);
        assert_eq!(l.fellow, vec![0, 3]);
        assert!(l.ally.is_empty());
        // Strictly inside: radius 5 drops the unit at exactly 5.
        let s5 = Sensor { view_radius: 5.0, ..s };
        assert_eq!(s5.update(&W, 0).enemy, vec![4]);
    }
}
