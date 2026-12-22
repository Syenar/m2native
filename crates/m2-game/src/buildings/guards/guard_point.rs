//! `Game::GuardPoint` (vt 0x89b4a4, size 0x38, ctor 0x56e0f0): the ring
//! around a building that its guards walk (zone radius) and defend (guard
//! radius), plus the list of guards currently assigned to it.
//!
//! Who is assigned: a guard's `GuardTask` (0x527d50, tasks area) takes the
//! guard point of the unit's owner building (Unit +0x58 soft link, copied
//! into the task at +0x50 by 0x528220) and adds the unit to that building's
//! list. So royal guards guard the castle, tower guards their tower and lair
//! monsters their lair. The extender has no tick, no timer and no RNG of its
//! own; the only synced draw is in [`GuardPoint::patrol_points`].

use m2_sdl::Node;
use m2_sim::num::{st, trunc0, Lcg};

use super::super::sdl;
use super::EntityId;

/// Compiled default of `deltaangle`, degrees (ctor 0x56e0f0, 0x43100000).
pub const DEFAULT_DELTA_ANGLE: f32 = 144.0;
/// Compiled default of `startangle`, degrees (ctor 0x56e0f0).
pub const DEFAULT_START_ANGLE: f32 = 0.0;
/// Compiled default zone radius (ctor 0x56e0f0).
pub const DEFAULT_ZONE_RADIUS: f32 = 5.0;
/// Compiled default guard radius (ctor 0x56e0f0).
pub const DEFAULT_GUARD_RADIUS: f32 = 10.0;
/// Smallest zone radius the loader and the DDA accept (`fld1` at 0x56e650).
pub const MIN_ZONE_RADIUS: f64 = 1.0;
/// Required gap between guard radius and zone radius (0x56e650, 0x56e3e0).
pub const MIN_RADIUS_GAP: f64 = 5.0;
/// Degrees to radians as the exe stores it (0x9bab0c, bits 0x3c8efa35).
pub const DEG_TO_RAD: f32 = f32::from_bits(0x3c8e_fa35);
/// Angle between consecutive patrol points, degrees (0x89b4d4).
pub const PATROL_STEP: f32 = 120.0;
/// Full turn that wraps the start angle once, degrees (0x89b4d0).
pub const FULL_TURN: f32 = 360.0;
/// Number of patrol points one request produces (0x56e280).
pub const PATROL_POINT_COUNT: usize = 3;

/// A loader value that was refused; the field keeps its previous value
/// (0x56e650 writes a console warning and goes on).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum GuardPointWarning {
    /// `zoneradius` below 1.0 (warning "Uses (minRadius >= 1.0fm)").
    ZoneRadiusTooSmall(f32),
    /// `guardradius` below the current zone radius + 5.0.
    GuardRadiusTooSmall(f32),
}

/// The fields of a `guard_point` node (loader 0x56e650 via LoadIt 0x56eed0).
#[derive(Debug, Clone, PartialEq)]
pub struct GuardPointDef {
    /// +0x18: degrees added to the start angle after every patrol request.
    pub delta_angle: f32,
    /// +0x1c: angle of the first patrol point, degrees.
    pub start_angle: f32,
    /// +0x20: radius of the patrol ring's inner edge.
    pub zone_radius: f32,
    /// +0x24: radius inside which guards attack.
    pub guard_radius: f32,
    /// +0x34: draw both circles (debug paint 0x56dbc0).
    pub debug_info: bool,
    /// `guards` of a saved game: entity ids (+0xa8) that replace the list.
    pub guards: Option<Vec<EntityId>>,
    /// Values refused while loading, in file order.
    pub warnings: Vec<GuardPointWarning>,
}

impl Default for GuardPointDef {
    fn default() -> Self {
        GuardPointDef {
            delta_angle: DEFAULT_DELTA_ANGLE,
            start_angle: DEFAULT_START_ANGLE,
            zone_radius: DEFAULT_ZONE_RADIUS,
            guard_radius: DEFAULT_GUARD_RADIUS,
            debug_info: false,
            guards: None,
            warnings: Vec::new(),
        }
    }
}

/// Zone radius test of the loader (0x56e650): `v >= 1.0`; NaN is refused.
pub fn accept_zone_radius(v: f32) -> bool {
    v as f64 >= MIN_ZONE_RADIUS
}

/// Guard radius test of the loader (0x56e650): `v >= zone + 5.0` with the
/// zone radius loaded so far (so field order matters); NaN is refused.
pub fn accept_guard_radius(v: f32, zone: f32) -> bool {
    v as f64 >= zone as f64 + MIN_RADIUS_GAP
}

impl GuardPointDef {
    /// Defaults (ctor 0x56e0f0) with one node applied (0x56e650).
    pub fn from_node(node: &Node) -> Self {
        let mut d = GuardPointDef::default();
        d.apply_node(node);
        d
    }

    /// Apply one node on top of the current values, field by field in file
    /// order (0x56e650); names are compared lowercase. A second node of the
    /// same def (logovo_bear has two) loads into the same extender.
    pub fn apply_node(&mut self, node: &Node) {
        for c in node.children() {
            match c.name.to_ascii_lowercase().as_str() {
                "deltaangle" => {
                    if let Some(v) = sdl::f32_at(c, 0) {
                        self.delta_angle = v;
                    }
                }
                "startangle" => {
                    if let Some(v) = sdl::f32_at(c, 0) {
                        self.start_angle = v;
                    }
                }
                "zoneradius" => {
                    if let Some(v) = sdl::f32_at(c, 0) {
                        if accept_zone_radius(v) {
                            self.zone_radius = v;
                        } else {
                            self.warnings.push(GuardPointWarning::ZoneRadiusTooSmall(v));
                        }
                    }
                }
                "guardradius" => {
                    if let Some(v) = sdl::f32_at(c, 0) {
                        if accept_guard_radius(v, self.zone_radius) {
                            self.guard_radius = v;
                        } else {
                            self.warnings.push(GuardPointWarning::GuardRadiusTooSmall(v));
                        }
                    }
                }
                "guards" => {
                    // 0x56ee10 clears the list, then one u16 id per value.
                    let ids = (0..c.values().count()).filter_map(|i| sdl::i64_at(c, i)).map(|v| v as u16).collect();
                    self.guards = Some(ids);
                }
                "debuginfo" => {
                    // bool reader 0x4238c0; a bare flag is taken as set [I].
                    self.debug_info = sdl::i64_at(c, 0).map(|v| v != 0).unwrap_or(true);
                }
                _ => {}
            }
        }
    }
}

/// Live state of one guard point extender (layout of ctor 0x56e0f0).
#[derive(Debug, Clone, PartialEq)]
pub struct GuardPoint {
    /// +0x18, degrees.
    pub delta_angle: f32,
    /// +0x1c, degrees; advanced by every [`GuardPoint::patrol_points`] call.
    pub start_angle: f32,
    /// +0x20.
    pub zone_radius: f32,
    /// +0x24.
    pub guard_radius: f32,
    /// +0x34.
    pub debug_info: bool,
    /// +0x28 list of guard soft links (ids at +0xa8), in insertion order;
    /// its length is the "guards count" (+0x30, debug text 0x570060).
    pub guards: Vec<EntityId>,
}

impl GuardPoint {
    /// The extender as created from its def (copy 0x56e980).
    pub fn new(def: &GuardPointDef) -> Self {
        GuardPoint {
            delta_angle: def.delta_angle,
            start_angle: def.start_angle,
            zone_radius: def.zone_radius,
            guard_radius: def.guard_radius,
            debug_info: def.debug_info,
            guards: def.guards.clone().unwrap_or_default(),
        }
    }

    /// Is this unit in the list (find by id 0x56ddc0 / 0x56dd40).
    pub fn contains(&self, id: EntityId) -> bool {
        self.guards.contains(&id)
    }

    /// Number of assigned guards (+0x30).
    pub fn count(&self) -> usize {
        self.guards.len()
    }

    /// Add a guard unless already listed (0x56dfd0, called at GuardTask
    /// start 0x527d50); true when added.
    pub fn add_guard(&mut self, id: EntityId) -> bool {
        if self.contains(id) {
            return false;
        }
        self.guards.push(id);
        true
    }

    /// Remove a guard (0x56e070, called when the GuardTask ends 0x5278a0);
    /// false when it was not listed (console warning "Is not removed guard.").
    pub fn remove_guard(&mut self, id: EntityId) -> bool {
        match self.guards.iter().position(|&g| g == id) {
            Some(i) => {
                self.guards.remove(i);
                true
            }
            None => false,
        }
    }

    /// The three patrol points of one request (0x56e280), and advance the
    /// start angle. Spread `n = trunc(guard - zone)` (low 32 bits); when
    /// `n != 0` one synced draw picks the ring `zone + r24 % n` (stored f32),
    /// else the ring is the zone radius. Points are at start, start+120 and
    /// start+240 degrees around the owner's ground position (+0x54/+0x58),
    /// each coordinate stored f32. Then start = f32(start + delta), minus 360
    /// once when the unrounded sum is >= 360.
    pub fn patrol_points(&mut self, owner_x: f32, owner_y: f32, rng: &mut Lcg) -> [[f32; 2]; PATROL_POINT_COUNT] {
        let n = trunc0(self.guard_radius as f64 - self.zone_radius as f64) as u32;
        let k = if n != 0 { (rng.next_raw() >> 8) % n } else { 0 };
        let ring = st(k as f64 + self.zone_radius as f64);
        let c = DEG_TO_RAD as f64;
        let mut a = self.start_angle as f64;
        let mut pts = [[owner_x, owner_y]; PATROL_POINT_COUNT];
        for p in pts.iter_mut() {
            let t = c * a;
            p[0] = st(t.cos() * ring as f64 + owner_x as f64);
            p[1] = st(t.sin() * ring as f64 + owner_y as f64);
            a += PATROL_STEP as f64;
        }
        let s = self.delta_angle as f64 + self.start_angle as f64;
        self.start_angle = st(s);
        if s >= FULL_TURN as f64 {
            self.start_angle = st(s - FULL_TURN as f64);
        }
        pts
    }

    /// Editor/console "zone radius" (DDA 0x56e3e0): taken only when
    /// `1.0 <= v <= guard - 5.0`; false = refused (warning, line 0x87).
    pub fn dda_set_zone_radius(&mut self, v: f32) -> bool {
        let ok = v as f64 >= MIN_ZONE_RADIUS && v as f64 <= self.guard_radius as f64 - MIN_RADIUS_GAP;
        if ok {
            self.zone_radius = v;
        }
        ok
    }

    /// Editor/console "guard radius" (DDA 0x56e3e0): taken only when
    /// `v >= zone + 5.0`; false = refused (warning, line 0x92).
    pub fn dda_set_guard_radius(&mut self, v: f32) -> bool {
        let ok = accept_guard_radius(v, self.zone_radius);
        if ok {
            self.guard_radius = v;
        }
        ok
    }

    /// Script `SC_MakeGuardPoint` (0x6c4d80 by name, 0x6c4ea0 by tag):
    /// creates or reuses the extender and writes both radii without checks.
    pub fn set_radii_unchecked(&mut self, zone: f32, guard: f32) {
        self.zone_radius = zone;
        self.guard_radius = guard;
    }
}

/// GuardTask start (0x527dfc, tasks area): one synced draw; the three
/// patrol points are walked in reverse order when bit 8 of the new state
/// (bit 0 of r24) is set (reversal 0x528350).
pub fn patrol_reversed(rng: &mut Lcg) -> bool {
    rng.next_raw() & 0x100 != 0
}

/// PatrolTask test (0x527120): the guard defends (AttackEntityInZone
/// params 0x526d00 with centre = the guard's own position and radii
/// zone/guard) when its 2-D distance to the guard point's building is
/// `<= guard radius`; NaN fails.
pub fn within_guard_radius(unit: [f32; 2], building: [f32; 2], guard_radius: f32) -> bool {
    let dx = unit[0] as f64 - building[0] as f64;
    let dy = unit[1] as f64 - building[1] as f64;
    (dx * dx + dy * dy).sqrt() <= guard_radius as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(text: &str) -> Node {
        sdl::parse(text.as_bytes()).unwrap().remove(0)
    }

    #[test]
    fn constants_match_exe_bits() {
        assert_eq!(DEG_TO_RAD.to_bits(), 0x3c8e_fa35);
        assert_eq!(DEFAULT_DELTA_ANGLE.to_bits(), 0x4310_0000);
        assert_eq!(PATROL_STEP.to_bits(), 0x42f0_0000);
        assert_eq!(FULL_TURN.to_bits(), 0x43b4_0000);
    }

    #[test]
    fn loader_validates_in_field_order() {
        let d = GuardPointDef::from_node(&node("{\"guard_point\" {ZoneRadius 15.0}{GuardRadius 20.0}}"));
        assert_eq!((d.zone_radius, d.guard_radius), (15.0, 20.0));
        assert!(d.warnings.is_empty());
        // guard radius checked against the default zone (5) when it comes first
        let d = GuardPointDef::from_node(&node("{\"guard_point\" {GuardRadius 12.0}{ZoneRadius 9.0}}"));
        assert_eq!((d.zone_radius, d.guard_radius), (9.0, 12.0));
        // 19.9 < 15 + 5 refused, old 10 kept; 0.5 < 1 refused
        let d = GuardPointDef::from_node(&node("{\"guard_point\" {ZoneRadius 15.0}{GuardRadius 19.9}{zoneradius 0.5}}"));
        assert_eq!((d.zone_radius, d.guard_radius), (15.0, 10.0));
        assert_eq!(d.warnings, vec![GuardPointWarning::GuardRadiusTooSmall(19.9), GuardPointWarning::ZoneRadiusTooSmall(0.5)]);
        // boundaries are inclusive
        assert!(accept_zone_radius(1.0) && accept_guard_radius(20.0, 15.0));
        assert!(!accept_zone_radius(f32::NAN) && !accept_guard_radius(f32::NAN, 1.0));
        let d = GuardPointDef::from_node(&node("{\"guard_point\" {guards 12 13} {debuginfo 1} {deltaangle 90} {startangle 45}}"));
        assert_eq!(d.guards, Some(vec![12, 13]));
        assert!(d.debug_info);
        assert_eq!((d.delta_angle, d.start_angle), (90.0, 45.0));
    }

    #[test]
    fn guard_list() {
        let mut g = GuardPoint::new(&GuardPointDef::default());
        assert!(g.add_guard(7));
        assert!(!g.add_guard(7));
        assert!(g.add_guard(9));
        assert_eq!(g.count(), 2);
        assert!(g.remove_guard(7));
        assert!(!g.remove_guard(7));
        assert_eq!(g.guards, vec![9]);
    }

    // Expected values from an independent model of the asm at 0x56e280
    // (sub_guards/tools/check_patrol.py), compared bit for bit.
    #[test]
    fn patrol_points_castle_seed1() {
        let mut g = GuardPoint::new(&GuardPointDef { zone_radius: 15.0, guard_radius: 20.0, ..Default::default() });
        let mut rng = Lcg::new(1);
        let p = g.patrol_points(100.0, 200.0, &mut rng);
        assert_eq!(rng.state, 0xaa98_c11e);
        assert_eq!(rng.counter, 1);
        let bits: Vec<[u32; 2]> = p.iter().map(|q| [q[0].to_bits(), q[1].to_bits()]).collect();
        assert_eq!(bits, vec![[0x42e6_0000, 0x4348_0000], [0x42b9_0000, 0x4354_fd8a], [0x42b9_0000, 0x433b_0276]]);
        assert_eq!(g.start_angle, 144.0);
    }

    #[test]
    fn patrol_points_ring_and_wrap() {
        let mut g = GuardPoint::new(&GuardPointDef { zone_radius: 20.0, guard_radius: 25.0, start_angle: 144.0, ..Default::default() });
        let mut rng = Lcg::new(0x1234_5678);
        let p = g.patrol_points(37.25, -12.5, &mut rng);
        let bits: Vec<[u32; 2]> = p.iter().map(|q| [q[0].to_bits(), q[1].to_bits()]).collect();
        assert_eq!(bits, vec![[0x4195_2410, 0x3f82_7099], [0x420b_6225, 0xc20d_7efb], [0x4269_0bd3, 0xc049_48a3]]);
        assert_eq!(g.start_angle, 288.0);
        let mut g = GuardPoint::new(&GuardPointDef { zone_radius: 12.0, guard_radius: 18.0, start_angle: 288.0, ..Default::default() });
        let mut rng = Lcg::new(7);
        let p = g.patrol_points(0.0, 0.0, &mut rng);
        assert_eq!([p[2][0].to_bits(), p[2][1].to_bits()], [0xc17a_67e1, 0x4054_e6d2]);
        assert_eq!(g.start_angle, 72.0);
        // 216 + 144 = 360 wraps to exactly 0
        g.start_angle = 216.0;
        g.patrol_points(0.0, 0.0, &mut rng);
        assert_eq!(g.start_angle, 0.0);
    }

    #[test]
    fn patrol_points_no_draw_when_spread_below_one() {
        let mut g = GuardPoint::new(&GuardPointDef::default());
        g.set_radii_unchecked(3.0, 3.5); // trunc(0.5) = 0: no draw, ring = zone
        let mut rng = Lcg::new(5);
        let p = g.patrol_points(0.0, 0.0, &mut rng);
        assert_eq!(rng.counter, 0);
        assert_eq!(p[0], [3.0, 0.0]);
    }

    #[test]
    fn dda_setters_and_tests() {
        let mut g = GuardPoint::new(&GuardPointDef { zone_radius: 15.0, guard_radius: 20.0, ..Default::default() });
        assert!(!g.dda_set_zone_radius(15.5));
        assert!(g.dda_set_zone_radius(15.0));
        assert!(!g.dda_set_guard_radius(19.0));
        assert!(g.dda_set_guard_radius(30.0));
        assert!(within_guard_radius([3.0, 4.0], [0.0, 0.0], 5.0));
        assert!(!within_guard_radius([3.0, 4.0001], [0.0, 0.0], 5.0));
        // patrol direction: bit 8 of the new state
        let mut r = Lcg::new(1); // state 0xaa98c11e: bit 8 set
        assert!(patrol_reversed(&mut r));
    }
}
