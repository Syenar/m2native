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

impl PlaceWorld for SpawnAdapter<'_> {
    fn clipper(&self) -> [f32; 4] {
        self.w.clip_world
    }
    fn probe_create(&mut self, raw: &str) -> Option<ProbeId> {
        let _ = Probe;
        let vfs = self.w.vfs.clone();
        let d = self.w.defs.get(&vfs, raw)?;
        // The probe id carries the footprint radius (cm) for probe_fits.
        Some((d.radius.max(2.0) * 100.0) as u32)
    }
    fn probe_turn(&mut self, _probe: ProbeId, _ang: f32) {}
    fn probe_hide(&mut self, _probe: ProbeId) {}
    /// Free from other buildings, on dry walkable land inside the map.
    fn probe_fits(&mut self, probe: ProbeId, pos: [f32; 3], _kingdom: KingdomId) -> bool {
        let r = probe as f32 / 100.0;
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
    fn probe_destroy(&mut self, _probe: ProbeId) {}
    fn buildings_touching(&self, xy: [f32; 2], r: f32) -> u32 {
        let p = V2::new(xy[0], xy[1]);
        self.w.ents.values().filter(|e| e.kind == Kind::Building && nav::dist(e.pos, p) < r + e.def.radius).count() as u32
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
        let x = self.w.ents.get(&e)?;
        x.is_unit().then_some(if x.alive { 0 } else { 7 })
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
        self.events.push(Event::Spawned(id));
        Some(id)
    }
}
