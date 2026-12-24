//! Guards, patrols, waypoints, zones, protection and repair.

use super::geom::P2;
use m2_sim::num::{st, trunc0, Lcg};

/// Degrees to radians as the exe stores it (f32 0.0174532924 at 0x9bab0c).
pub const DEG2RAD: f32 = 0.017_453_292;

/// `Game::GuardPoint` extender (ctor 0x56e0f0, getter 0x528290) of a guard
/// post (the guard's home building). +0x18 step 144, +0x1c phase 0, +0x20
/// zone radius 5, +0x24 guard radius 10 by default; the def's
/// `guard_point` node sets them (`load`). Shipped: castles 15 / 20,
/// guard towers 12 / 18, lairs and guilds 20 / 25.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq)]
pub struct GuardPoint {
    pub step: f32,
    pub phase: f32,
    pub zone_radius: f32,
    pub guard_radius: f32,
}

impl Default for GuardPoint {
    fn default() -> Self {
        GuardPoint { step: 144.0, phase: 0.0, zone_radius: 5.0, guard_radius: 10.0 }
    }
}

impl GuardPoint {
    /// The SDL loader (GuardPoint.cpp, decomp all.c 342420): `deltaangle`
    /// → step, `startangle` → phase, `zoneradius` taken when >= 1,
    /// `guardradius` when >= zone radius + 5 (else a warning, unchanged).
    pub fn load(&mut self, delta: Option<f32>, start: Option<f32>, zone: Option<f32>, guard: Option<f32>) {
        if let Some(v) = delta {
            self.step = v;
        }
        if let Some(v) = start {
            self.phase = v;
        }
        if let Some(v) = zone.filter(|v| *v >= 1.0) {
            self.zone_radius = v;
        }
        if let Some(v) = guard.filter(|v| *v >= self.zone_radius + 5.0) {
            self.guard_radius = v;
        }
    }

    /// 0x56e280: three patrol points around the post.
    /// * `n = trunc(guard − zone)`; if `n != 0` one synced draw,
    ///   `k = (raw >> 8) % n` (unsigned), else `k = 0`.
    /// * point i = post + (cos, sin)(DEG2RAD · (phase + 120·i)) · (k + zone),
    ///   each component stored as f32 (fcos / fsin of the x87 product).
    /// * then phase = f32(phase + step), minus 360 if it reached 360.
    pub fn patrol_points(&mut self, post: P2, rng: &mut Lcg) -> [P2; 3] {
        let n = trunc0(self.guard_radius as f64 - self.zone_radius as f64) as u32;
        let k = if n != 0 { (rng.next_raw() >> 8) % n } else { 0 };
        let r = st(k as f64) as f64 + self.zone_radius as f64;
        let mut out = [post; 3];
        let mut a = self.phase as f64;
        for p in out.iter_mut() {
            let ang = DEG2RAD as f64 * a;
            p.0 = st(ang.cos() * r + post.0 as f64);
            p.1 = st(ang.sin() * r + post.1 as f64);
            a += 120.0;
        }
        let ph = st(self.step as f64 + self.phase as f64);
        self.phase = if ph >= 360.0 { st(ph as f64 - 360.0) } else { ph };
        out
    }
}

/// GuardTask (ctor 0x527b50; vtable 0x89565c) OnStart 0x528220 → 0x527d50:
/// register at the GuardPoint, take its three points, then one more draw:
/// if bit 8 of the raw state is set the order is reversed. The task walks
/// point to point (cyclic, +0x3c index) and waits 2.0 s at each.
pub fn guard_route(gp: &mut GuardPoint, post: P2, rng: &mut Lcg) -> Vec<P2> {
    let mut pts = gp.patrol_points(post, rng).to_vec();
    if rng.next_raw() & 0x100 != 0 {
        pts.reverse();
    }
    pts
}

/// Wait at each guard point (0x40000000).
pub const GUARD_WAIT: f32 = 2.0;

/// PatrolTask (ctor 0x526a90; vtable 0x8954f4): GuardTask + AttackInZone.
/// In the guard phase, when the guard is within the post's guard radius it
/// runs AttackEntityInZone(aggressive, centre = own position, zone radius,
/// guard radius).
pub fn patrol_zone(owner: P2, gp: &GuardPoint) -> ZoneParams {
    ZoneParams { center: owner, aggressive: true, internal: gp.zone_radius, external: gp.guard_radius }
}

/// `AttackEntityInZoneStaticParams` (0x427f80/0x427fc0): +4/+8 centre,
/// +0xc is_aggressive (1), +0x10 internal (−1), +0x14 external (−1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ZoneParams {
    pub center: P2,
    pub aggressive: bool,
    pub internal: f32,
    pub external: f32,
}

impl ZoneParams {
    /// 0x427f40.
    pub fn valid(&self) -> bool {
        0.0 < self.internal && 0.0 < self.external && self.internal <= self.external
    }
}

/// WaypointBoldTask (ctor 0x525780) 0x525040: zone around the current
/// waypoint (or the owner) with `m2WaypointBoldTask_InternalRadius` 15 and
/// `ExternalRadius` 20; its reaction (0x524db0) attacks when forced by a flag
/// or when the entity is within the external radius of the waypoint.
pub fn waypoint_zone(center: P2, internal: f32, external: f32) -> ZoneParams {
    ZoneParams { center, aggressive: true, internal, external }
}

/// ProtectEntityTask (ctor 0x517ae0) synced draws: Activate takes one
/// (`side = (raw >> 8) & 1`, +0x3c), OnStart one more (start angle =
/// `((raw >> 8) % 360)` degrees). Returns (side, angle in degrees).
pub fn protect_entity_draws(rng: &mut Lcg) -> (u32, u32) {
    let side = (rng.next_raw() >> 8) & 1;
    let angle = (rng.next_raw() >> 8) % 360;
    (side, angle)
}

/// RepairBuildingTask (ctor 0x51ae30; vtable 0x8946cc), peasants. Process
/// 0x51bb70: walk to the building, turn, then every update while the
/// building exists, is alive (0x461850) and is not at full health:
/// `health += f32(eQuantImpl::delta · m2Repair_Speed)` through
/// ValueBounds 0x443070 (clamped to the bounds, 0x442f50) and
/// Health::Set 0x56d260(value, 0), which does nothing while the health is
/// locked (+0x2d/+0x2e) and otherwise sends event 0x6ad122 with the change.
/// Done when the building is gone, dead or full.
pub fn repair_step(quant_delta: f32, repair_speed: f32) -> f32 {
    st(quant_delta as f64 * repair_speed as f64)
}

/// Party settings and periods (Party 0x4bf3e0/0x4bf720/0x4c0260, speed
/// timer 0x4c00e0): see consts `m2Party_*`. Only the constants are covered
/// here. [U] for the party movement rules.
pub const PARTY_FUNCTIONS: [u32; 4] = [0x4bf3e0, 0x4bf720, 0x4c0260, 0x4c00e0];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guard_points() {
        let mut gp = GuardPoint::default();
        let mut rng = Lcg::new(0);
        // raw 0x2AA01D31 >> 8 = 2793501, % 5 = 1 → radius 6
        let pts = gp.patrol_points((100.0, 100.0), &mut rng);
        assert_eq!(rng.counter, 1);
        assert_eq!(pts[0], (106.0, 100.0));
        let r = 6.0f64;
        let a1 = DEG2RAD as f64 * 120.0;
        assert_eq!(pts[1], ((a1.cos() * r + 100.0) as f32, (a1.sin() * r + 100.0) as f32));
        assert_eq!(gp.phase, 144.0);
        gp.patrol_points((0.0, 0.0), &mut rng);
        gp.patrol_points((0.0, 0.0), &mut rng);
        assert_eq!(gp.phase, 72.0); // 432 − 360
        // equal radii: no draw
        let mut flat = GuardPoint { guard_radius: 5.0, ..GuardPoint::default() };
        let c = rng.counter;
        flat.patrol_points((0.0, 0.0), &mut rng);
        assert_eq!(rng.counter, c);
    }

    #[test]
    fn route_reverse_draw() {
        let mut rng = Lcg::new(0);
        let mut probe = rng;
        probe.next_raw();
        let rev = probe.next_raw() & 0x100 != 0;
        let mut gp = GuardPoint::default();
        let route = guard_route(&mut gp, (0.0, 0.0), &mut rng);
        assert_eq!(rng.counter, 2);
        let mut gp2 = GuardPoint::default();
        let mut pts = gp2.patrol_points((0.0, 0.0), &mut Lcg::new(0)).to_vec();
        if rev {
            pts.reverse();
        }
        assert_eq!(route, pts);
    }

    #[test]
    fn zones_and_draws() {
        assert!(waypoint_zone((0.0, 0.0), 15.0, 20.0).valid());
        assert!(!ZoneParams { center: (0.0, 0.0), aggressive: true, internal: -1.0, external: -1.0 }.valid());
        let mut rng = Lcg::new(0);
        let (side, ang) = protect_entity_draws(&mut rng);
        assert_eq!(side, 2793501 & 1);
        assert!(ang < 360);
        assert_eq!(repair_step(0.05, 45.0), (0.05f32 as f64 * 45.0) as f32);
    }
}
