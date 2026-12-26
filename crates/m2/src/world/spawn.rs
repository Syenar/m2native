//! The engine side of m2-game's spawning: `SpawnWorld` and `PlaceWorld`
//! over the world's entities.

use m2_game::buildings::spawn::data::Relation;
use m2_game::buildings::spawn::prereq::BuildingWorth;
use m2_game::buildings::spawn::{BuildingSpawn, EntityId, KingdomId, PlaceWorld, ProbeId, SpawnAt, SpawnWorld, UnitSpawn};
use m2_sim::loco::V2;

use super::{nav, Event, Fighter, Id, Kind, World};

/// Kingdom index to the engine's id (0: none).
pub fn kid(k: Option<usize>) -> KingdomId {
    k.map_or(0, |k| k as u32 + 1)
}

pub struct SpawnAdapter<'a> {
    pub w: &'a mut World,
}

/// Placement probes: the building def and where it would stand.
struct Probe;

impl SpawnAdapter<'_> {
    fn resolve(&self, owner: EntityId, rel: Option<Relation>) -> Option<Option<usize>> {
        match rel? {
            Relation::Same => Some(self.w.ents.get(&owner)?.kingdom),
            // Other relations need the mission's diplomacy table, which the
            // world does not read yet: no kingdom, no spawn.
            _ => None,
        }
    }
}

/// Probe id bit: the def has a `build_area` zone (see `probe_allowed`).
pub(super) const HAS_BUILD_AREA: ProbeId = 1 << 31;

impl SpawnAdapter<'_> {
    /// The port's own placement test (a player's or a script's building):
    /// on dry walkable land (or a place marker that permits a body) at the
    /// centre and eight points of the footprint circle, free from other
    /// buildings by radius + 2 m [I].
    pub(super) fn footprint_fits(&self, probe: ProbeId, pos: [f32; 3]) -> bool {
        let r = (probe & !HAS_BUILD_AREA) as f32 / 100.0;
        let p = V2::new(pos[0], pos[1]);
        // Land under a map object that permits a building body
        // (place_tradepost: `body {permit body}`) takes the building [I]:
        // the tradepost stands on its marker - TradepostsObserver (0x670430)
        // spawns a place_tradepost at a dead tradepost's position [O].
        let permitted = |q: V2| self.w.permits.iter().any(|(c, pr)| nav::dist(*c, q) <= *pr + 0.5);
        for k in 0..8 {
            let a = k as f32 * std::f32::consts::FRAC_PI_4;
            let q = V2::new(p.x + a.cos() * r, p.y + a.sin() * r);
            if !self.w.walkable(q) && !permitted(q) {
                return false;
            }
        }
        if !self.w.walkable(p) && !permitted(p) {
            return false;
        }
        self.w.ents.values().filter(|e| e.kind == Kind::Building && e.alive).all(|e| nav::dist(e.pos, p) > r + e.def.radius.max(2.0) + 2.0)
    }
}

impl PlaceWorld for SpawnAdapter<'_> {
    fn clipper(&self) -> [f32; 4] {
        self.w.clip_world
    }
    fn probe_create(&mut self, raw: &str) -> Option<ProbeId> {
        let _ = Probe;
        let vfs = self.w.vfs.clone();
        let d = self.w.defs.get(&vfs, raw)?;
        // The probe id carries the footprint radius (cm) for probe_fits,
        // and whether the def has a build area.
        Some((d.radius.max(2.0) * 100.0) as u32 | if d.build_area.is_some() { HAS_BUILD_AREA } else { 0 })
    }
    fn probe_turn(&mut self, _probe: ProbeId, _ang: f32) {}
    fn probe_hide(&mut self, _probe: ProbeId) {}
    /// A def without a build area keeps the port's footprint test; one
    /// with a build area is tested in `probe_allowed` alone.
    fn probe_fits(&mut self, probe: ProbeId, pos: [f32; 3], _kingdom: KingdomId) -> bool {
        probe & HAS_BUILD_AREA != 0 || self.footprint_fits(probe, pos)
    }
    /// The BuildingCondition list of 0x5420a0 for a probe with a build area
    /// (BuildAreaStorage, filled by 0x545010 from the def's `build_area`
    /// zone; 0x541ed0 puts it at the probe's position along its direction)
    /// [O]:
    /// - FreeFromOtherBuilding 0x4ca090: the box shrunk by
    ///   m2BuildingsDistance (0.8 shipped) meets no other building's build
    ///   area box (0x4c9330 -> 0x541ed0: at the building's position, along
    ///   its direction; the zone's own centre offset is not used);
    /// - AllowedZone 0x4c9ea0: geometry.dll `Intersecting` (0x4c9920) of
    ///   the box and each zone's area of the prohibited-buildings registry
    ///   0xacad80 (`no_build_polys`) must be false [O]. The port tests the
    ///   box's centre inside the polygon: the whole box rejects places the
    ///   game took, and the centre (or a box of up to 0.6 of the extents)
    ///   gives all 16 moves of rnd-3120 [R]; what the polygon test does
    ///   with the box is not traced (geometry.dll) [I].
    /// FreeFromBigObjects (0x4ca240) always passes [O]. Not modelled [I]:
    /// FreeFromUnits 0x4c9b70 (enemy units in the box), FreeFromSewers
    /// 0x4c9d30 (sewers' boxes, mostly buildings already), FogOfWar,
    /// EnoughtMoney and CheckSpecialZone 0x4ca2d0. There is no walkability
    /// test, and buildings without a build area (chests) do not block
    /// [R rnd-3120: the game put lairs where the port's eight-point
    /// walkability test failed, and next to chests].
    fn probe_allowed(&mut self, raw: &str, pos: [f32; 3], turn: f32) -> bool {
        let vfs = self.w.vfs.clone();
        let Some(d) = self.w.defs.get(&vfs, raw) else { return true };
        let Some([_, _, ex, ey]) = d.build_area else { return true };
        let a = m2_game::buildings::spawn::finder::rotate_dir([1.0, 0.0, 0.0], turn);
        let (c, ax) = (V2::new(pos[0], pos[1]), V2::new(a[0], a[1]));
        if self.w.no_build_polys.iter().any(|p| super::randomize::circle_hits_poly(c, 0.0, p)) {
            return false;
        }
        let k = m2_game::buildings::consts::BUILDINGS_DISTANCE.value();
        let half = [ex * k, ey * k];
        !self.w.ents.values().filter(|e| e.alive && e.kind == Kind::Building).any(|e| {
            let Some([_, _, bex, bey]) = e.def.build_area else { return false };
            super::randomize::obb_hits_obb(c, ax, half, e.pos, e.fwd, [bex, bey])
        })
    }
    fn probe_destroy(&mut self, _probe: ProbeId) {}
    /// 0x5387c0 [O]: buildings whose build area box (0x5390b0: the
    /// `build_area` zone along the building's direction) meets the disc.
    /// A building without one (a chest: 0x5390b0 finds no zone) does not
    /// count [R rnd-3120: two lairs put within 5 of a chest].
    fn buildings_touching(&self, xy: [f32; 2], r: f32) -> u32 {
        let p = V2::new(xy[0], xy[1]);
        self.w
            .ents
            .values()
            .filter(|e| e.kind == Kind::Building)
            .filter(|e| {
                let Some([bx, by, ex, ey]) = e.def.build_area else { return false };
                let s = V2::new(-e.fwd.y, e.fwd.x);
                let c = V2::new(e.pos.x + e.fwd.x * bx + s.x * by, e.pos.y + e.fwd.y * bx + s.y * by);
                super::randomize::obb_hits_disc(c, e.fwd, [ex, ey], p, r)
            })
            .count() as u32
    }
    /// Sewers count within a radius (0x53cdd0) [O]: the entries of the
    /// Sewers scene list (every entity with a `Sewers` extender, graveyards
    /// included; notify 9 drops dead links), `sqrt(dx² + dy² + z²) < r`
    /// with the entry's own height z not differenced (a quirk).
    fn sewers_within(&self, xy: [f32; 2], r: f32) -> u32 {
        self.w
            .ents
            .values()
            .filter(|e| e.def.sewers && e.alive)
            .filter(|e| {
                let (dx, dy) = (e.pos.x - xy[0], e.pos.y - xy[1]);
                (dx * dx + dy * dy + e.z * e.z).sqrt() < r
            })
            .count() as u32
    }
    fn land_altitude(&self, xy: [f32; 2]) -> f32 {
        self.w.heightmap.ground(xy[0], xy[1])
    }
}

impl SpawnWorld for SpawnAdapter<'_> {
    fn exists(&self, e: EntityId) -> bool {
        self.w.ents.contains_key(&e)
    }
    fn alive(&self, e: EntityId) -> bool {
        self.w.ents.get(&e).is_none_or(|x| x.alive)
    }
    fn has_death(&self, e: EntityId) -> bool {
        self.w.ents.contains_key(&e)
    }
    /// UnitDeath state 7 is "dead and gone"; the world has no other states.
    fn death_state(&self, e: EntityId) -> Option<u32> {
        // UnitDeath reaches state 7 (gone) only when the corpse goes, after
        // the death clip and the putrefaction / grave phases (`corpse_ms`,
        // the same rule that removes it); until then the lair still counts
        // it (0x68bbf0 drops only state 7, 0x552c80) [O]. The port had given
        // every dead unit 7, so a lair refilled at each firing: 81 bears
        // from one logovo_bear in 8 minutes of 12_trade_posts [R, port].
        // The phases before 7 are not told apart here [I: 2 for all].
        let x = self.w.ents.get(&e)?;
        if !x.is_unit() {
            return None;
        }
        if x.alive {
            return Some(0);
        }
        let gone = x.unit.as_ref().and_then(|u| u.died).is_some_and(|t| self.w.now() - t > x.def.corpse_ms);
        Some(if gone { 7 } else { 2 })
    }
    fn kingdom(&self, e: EntityId) -> KingdomId {
        kid(self.w.ents.get(&e).and_then(|x| x.kingdom))
    }
    fn position(&self, e: EntityId) -> [f32; 3] {
        self.w.ents.get(&e).map_or([0.0; 3], |x| [x.pos.x, x.pos.y, x.z])
    }
    fn direction(&self, e: EntityId) -> [f32; 3] {
        self.w.ents.get(&e).map_or([1.0, 0.0, 0.0], |x| [x.fwd.x, x.fwd.y, 0.0])
    }
    fn city_buildings(&self, k: KingdomId) -> Vec<BuildingWorth> {
        self.w
            .ents
            .values()
            .filter(|e| e.kind == Kind::Building && e.alive && kid(e.kingdom) == k)
            .map(|e| BuildingWorth { value: e.def.building_value, slot_values: e.def.slot_values.clone(), upgrade: e.upgrade.unwrap_or(0) as i32 })
            .collect()
    }
    fn dead_heroes(&self, _k: KingdomId) -> u32 {
        0
    }
    fn building_level(&self, e: EntityId) -> Option<i64> {
        let x = self.w.ents.get(&e)?;
        (x.kind == Kind::Building).then(|| x.upgrade.unwrap_or(0) + 1)
    }
    /// Unbuilt `BuildingPiece`s (flag `built` +0x3b clear) at upgrade
    /// index 0: the first construction is unfinished [I], as for the
    /// jailer's 0x449ef0.
    fn spawner_blocked(&self, e: EntityId) -> bool {
        self.w.ents.get(&e).is_some_and(|x| x.in_build && x.upgrade.unwrap_or(0) <= 0)
    }
    fn observed_buildings(&self) -> Vec<EntityId> {
        self.w.ents.values().filter(|e| e.kind == Kind::Building).map(|e| e.id).collect()
    }
    fn spawn_unit(&mut self, req: &UnitSpawn<'_>) -> Option<EntityId> {
        let kingdom = self.resolve(req.owner, req.relation)?;
        let owner = self.w.ents.get(&req.owner)?;
        let at = match req.at {
            SpawnAt::Door => owner.approach.or(owner.door).unwrap_or(owner.pos),
            SpawnAt::Pos(p) => V2::new(p[0], p[1]),
        };
        let id = self.w.spawn_unit_at(req.raw, at, kingdom, Some(req.owner))?;
        self.w.set_level(id, req.level);
        let e = self.w.ents.get_mut(&id)?;
        if !req.tag.is_empty() {
            e.tags.push(req.tag.to_owned());
        }
        if let Some(u) = e.unit.as_mut() {
            u.ai_task = req.ai_task.task.clone();
            u.ai_zone = req.ai_task.target_zone.clone();
        }
        super::orders::from_spawn(self.w, id, &req.ai_task);
        Some(id)
    }
    fn raise_unit_gold(&mut self, unit: EntityId, gold: f32) {
        if let Some(e) = self.w.ents.get_mut(&unit) {
            if e.gold < gold {
                e.gold = gold;
            }
        }
    }
    fn join_guild(&mut self, unit: EntityId, owner: EntityId) {
        if let Some(e) = self.w.ents.get_mut(&unit) {
            e.home = Some(owner);
        }
    }
    fn spawn_building(&mut self, req: &BuildingSpawn<'_>) -> Option<EntityId> {
        let kingdom = self.resolve(req.owner, req.relation)?;
        self.w.spawn_building_at(req.raw, V2::new(req.pos[0], req.pos[1]), V2::new(req.dir[0], req.dir[1]), kingdom)
    }
    fn set_building_gold(&mut self, building: EntityId, gold: f32) {
        if let Some(e) = self.w.ents.get_mut(&building) {
            e.gold = gold;
        }
    }
}

impl World {
    /// A finished building of def `raw` put down at `pos` facing `dir` (a
    /// spawner's BuildingSpawn, a script's Spawn of a building def).
    pub fn spawn_building_at(&mut self, raw: &str, pos: V2, dir: V2, kingdom: Option<usize>) -> Option<Id> {
        let vfs = self.vfs.clone();
        let d = self.defs.get(&vfs, raw)?;
        let id: Id = self.alloc_id();
        let l = (dir.x * dir.x + dir.y * dir.y).sqrt().max(1e-6);
        let fwd = V2::new(dir.x / l, dir.y / l);
        // The door bone turned with the building (rows: forward, side).
        let door = d.door.map(|p| V2::new(pos.x + p[0] * fwd.x - p[1] * fwd.y, pos.y + p[0] * fwd.y + p[1] * fwd.x));
        let e = super::Ent {
            id,
            def: d.clone(),
            kind: Kind::Building,
            kingdom,
            pos,
            z: self.ground(pos),
            fwd,
            alive: true,
            hp: d.max_health,
            max_hp: d.max_health,
            fighter: Fighter::new(&d),
            gold: 0.0,
            tax_gold: 0.0,
            tags: Vec::new(),
            level: 1,
            upgrade: Some(0),
            home: None,
            door,
            approach: door,
            spawner: d.spawner.as_ref().map(|(l, g)| m2_game::buildings::spawn::exec::SpawnerExtender::new(l, g)),
            spawner_on: true,
            generator: d.generator,
            unit: None,
            inside: None,
            spawned: true,
            visor: d.fog.visor(None, 1.0),
            in_build: false,
            site: None,
            hire: Vec::new(),
            obstacles: Vec::new(),
            ruined: None,
            tower: Default::default(),
            hp_last: f32::NAN,
            mood: 80.0,
            mood_factor: 1.0,
            repair_claim: None,
        };
        self.name_spawned(&e);
        self.ents.insert(id, e);
        self.flatten_ground(id);
        self.raise_obstacles(id);
        self.fell(id);
        self.take_markers(id);
        self.fx_start_draws(id);
        self.events.push(Event::Spawned(id));
        Some(id)
    }
}
