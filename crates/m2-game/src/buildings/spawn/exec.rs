//! Program executors (`Game::SpawnProgramExecutor` vt 0x8b2c0c) and
//! `Game::SpawnerExtender` (vt 0x8b3028, OnNotify 0x68a8d0, tick 0x68a740).
//! Time is the quant `delta` in seconds (gembase `eQuantImpl::delta`).

use super::data::{split_names, BuildingType, ProgramDb, SpawnProgram, SpawnType, SpawnerDef, UnitType};
use super::finder::{rand_turn_angle, rotate_dir, Delivery, FinderSettings, PlaceArgs, PlaceFinder};
use super::{BuildingSpawn, EntityId, KingdomId, SpawnAt, SpawnWorld, UnitSpawn};
use m2_sim::num::{st, Lcg};

/// A same-kingdom building closer than this can seed a retry (f32 50.0 at 0x882b6c).
pub const RETRY_RADIUS: f64 = 50.0;
/// Picks tried for a live retry building (0x68ff85).
pub const RETRY_TRIES: u32 = 5;

/// 0x687d40: how many to spawn in one firing. min == max: min, no draw; else one
/// synced draw r = (s >> 8) % |min - max| and lo + r + 1 (so "1 2" always gives 2).
pub fn draw_count(min: i32, max: i32, rng: &mut Lcg) -> u32 {
    if min == max {
        return min as u32;
    }
    let d = (min as i64 - max as i64).unsigned_abs() as u32;
    let r = (rng.next_raw() >> 8) % d;
    (min.min(max) as u32).wrapping_add(r).wrapping_add(1)
}

/// Address of an executor, used as the place-finder callback.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ExecRef {
    /// Spawner entity.
    pub owner: EntityId,
    /// In the global list (else the local one).
    pub global: bool,
    /// Index in that list.
    pub index: usize,
}

/// Everything a spawner step touches.
pub struct SpawnCtx<'a, W: SpawnWorld> {
    /// Engine services.
    pub world: &'a mut W,
    /// GlobalSpawnProgramsDB.
    pub globals: &'a ProgramDb,
    /// The map's SpawnProgramCollection (scene extender 0xad85dc).
    pub locals: &'a ProgramDb,
    /// Synced RNG (`xRnd::randomizer` inside the quant).
    pub rng: &'a mut Lcg,
    /// `xRnd::std` (only place-finder queue B).
    pub rng_std: &'a mut Lcg,
    /// Scene place finder.
    pub finder: &'a mut PlaceFinder<ExecRef>,
    /// Finder console settings.
    pub finder_settings: FinderSettings,
    /// Quant delta, seconds (f32).
    pub delta: f32,
}

fn unit_req<'a>(u: &'a UnitType, owner: EntityId, at: SpawnAt) -> UnitSpawn<'a> {
    UnitSpawn { owner, raw: &u.raw, name: &u.name, tag: &u.tag, relation: u.relation, level: u.level, ai_task: &u.ai_task, at }
}

/// `Game::LairSpawnProgramExecutor` (vt 0x8b310c, ctor 0x68b850, Init 0x68b5e0,
/// tick 0x68bbf0). Saved: `spawned_entities`, `first_execute` (Store 0x68b7a0);
/// the timer is not saved and restarts at 0.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub struct LairExecutor {
    /// Program name (tag +0x08).
    pub program: String,
    /// f32 timer (+0x24).
    pub timer: f32,
    /// +0x44, true after Init; cleared on the first firing (and by event 0x6ad199 when the program changed).
    pub first_execute: bool,
    /// Spawned units (EntitySmartVector +0x28).
    pub spawned: Vec<EntityId>,
}

impl LairExecutor {
    /// Init 0x68b5e0.
    pub fn new(program: &str) -> LairExecutor {
        LairExecutor { program: program.to_string(), timer: 0.0, first_execute: true, spawned: Vec::new() }
    }

    /// 0x68bbf0 [O asm]. Timer `t = f32(t + delta)`, compared unrounded; fires
    /// when t >= spawn time or (First wave and first_execute). On fire: timer 0,
    /// drop gone units and units in UnitDeath state 7, draw the count, then per
    /// unit: stop at max count, stop if prerequisites fail, spawn at the door
    /// (0x687dd0: + gold), keep it and join the owner's guild.
    pub fn tick<W: SpawnWorld>(&mut self, prog: Option<&SpawnProgram>, owner: EntityId, delta: f32, rng: &mut Lcg, world: &mut W) {
        if world.has_death(owner) && !world.alive(owner) {
            return;
        }
        let Some(p) = prog else { return };
        let sum = self.timer as f64 + delta as f64;
        self.timer = st(sum);
        if !(sum >= p.spawn_time as f64 || (p.first_wave && self.first_execute)) {
            return;
        }
        self.timer = 0.0;
        self.first_execute = false;
        let w = &*world;
        self.spawned.retain(|&e| w.exists(e) && w.death_state(e) != Some(7));
        let SpawnType::Unit(u) = &p.ty else { return };
        let n = draw_count(p.count.0, p.count.1, rng);
        for _ in 0..n {
            if self.spawned.len() as u32 >= p.max_count as u32 {
                return;
            }
            if !u.prereqs.pass(&*world, owner) {
                return;
            }
            if let Some(e) = world.spawn_unit(&unit_req(u, owner, SpawnAt::Door)) {
                world.raise_unit_gold(e, p.gold);
                self.spawned.push(e);
                world.join_guild(e, owner);
            }
        }
    }
}

/// `Game::CitySpawnProgramExecutor` (vt 0x8b3624, ctor 0x68fb30, Init 0x68f7b0,
/// tick 0x68f840, callback 0x68fe30). Saved: `spawned_entities` (0x68fac0); the
/// timer is not saved. Event 0x6ad199 is ignored (0x68f760).
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub struct CityExecutor {
    /// Program name (tag +0x08).
    pub program: String,
    /// f32 timer (+0x28).
    pub timer: f32,
    /// Spawned buildings (vector +0x3c).
    pub spawned: Vec<EntityId>,
}

impl CityExecutor {
    /// Init 0x68f7b0.
    pub fn new(program: &str) -> CityExecutor {
        CityExecutor { program: program.to_string(), timer: 0.0, spawned: Vec::new() }
    }

    /// vt[6] 0x68fd30: drop gone entries, count the rest.
    pub fn live<W: SpawnWorld + ?Sized>(&mut self, world: &W) -> u32 {
        self.spawned.retain(|&e| world.exists(e));
        self.spawned.len() as u32
    }

    /// 0x68f840 [O asm]: owner alive, program, prerequisites (checked every tick,
    /// the timer only runs while they pass), `t = f32(t + delta)`, fire when
    /// t >= spawn time: timer 0; stop if live >= max count; draw the count; queue
    /// that many place searches from the owner's position (queue A).
    pub fn tick<W: SpawnWorld>(&mut self, prog: Option<&SpawnProgram>, owner: EntityId, me: ExecRef, ctx: &mut SpawnCtx<'_, W>) {
        if !ctx.world.alive(owner) {
            return;
        }
        let Some(p) = prog else { return };
        let SpawnType::Building(b) = &p.ty else { return };
        if !b.prereqs.pass(&*ctx.world, owner) {
            return;
        }
        let sum = self.timer as f64 + ctx.delta as f64;
        self.timer = st(sum);
        if !(sum >= p.spawn_time as f64) {
            return;
        }
        self.timer = 0.0;
        if self.live(&*ctx.world) >= p.max_count as u32 {
            return;
        }
        let n = draw_count(p.count.0, p.count.1, &mut *ctx.rng);
        let origin = ctx.world.position(owner);
        let kingdom = ctx.world.kingdom(owner);
        for _ in 0..n {
            let args = PlaceArgs { raw: &b.raw, origin, remoutness: b.remoutness, callback: me, kingdom, alt: false, rand_turn: b.rand_turn };
            ctx.finder.add(args, &ctx.finder_settings, &mut *ctx.rng, &mut *ctx.rng_std, &mut *ctx.world);
        }
    }

    /// 0x68fe30 [O asm]: a fresh (unturned) probe at `pos` must fit for the
    /// owner's kingdom. If not: pick a random same-kingdom observed building
    /// within 50 of the owner (one synced draw per try, up to 5) and search again
    /// from it. If it fits (or no probe): spawn when live < max count and the
    /// owner exists.
    pub fn on_place_found<W: SpawnWorld>(&mut self, prog: Option<&SpawnProgram>, owner: Option<EntityId>, d: &Delivery<ExecRef>, ctx: &mut SpawnCtx<'_, W>) {
        let Some(p) = prog else { return };
        let SpawnType::Building(b) = &p.ty else { return };
        let k_owner = owner.map_or(0, |o| ctx.world.kingdom(o));
        let probe = ctx.world.probe_create(&d.raw);
        if let Some(pr) = probe {
            if !ctx.world.probe_fits(pr, d.pos, k_owner) {
                ctx.world.probe_destroy(pr);
                retry(b, owner, k_owner, d.callback, ctx);
                return;
            }
        }
        let live = self.live(&*ctx.world);
        if let Some(pr) = probe {
            ctx.world.probe_destroy(pr);
        }
        if let (true, Some(o)) = (live < p.max_count as u32, owner) {
            if let Some(e) = spawn_building(p, b, o, d.pos, &mut *ctx.rng, &mut *ctx.world) {
                self.spawned.push(e);
            }
        }
    }
}

fn dist3(a: [f32; 3], b: [f32; 3]) -> f64 {
    let (dx, dy, dz) = (a[0] as f64 - b[0] as f64, a[1] as f64 - b[1] as f64, a[2] as f64 - b[2] as f64);
    (dx * dx + dy * dy + dz * dz).sqrt()
}

fn retry<W: SpawnWorld>(b: &BuildingType, owner: Option<EntityId>, k_owner: KingdomId, me: ExecRef, ctx: &mut SpawnCtx<'_, W>) {
    let opos = owner.map(|o| ctx.world.position(o));
    let mut cands = Vec::new();
    for e in ctx.world.observed_buildings() {
        if ctx.world.kingdom(e) != k_owner {
            continue;
        }
        if opos.map_or(true, |o| dist3(o, ctx.world.position(e)) < RETRY_RADIUS) {
            cands.push(e);
        }
    }
    if cands.is_empty() {
        return;
    }
    let mut tries = RETRY_TRIES;
    loop {
        tries -= 1;
        let n = cands.len() as u32;
        let idx = if n != 0 { (ctx.rng.next_raw() >> 8) % n } else { 0 };
        let e = cands[idx as usize];
        if ctx.world.exists(e) {
            let args = PlaceArgs {
                raw: &b.raw,
                origin: ctx.world.position(e),
                remoutness: b.remoutness,
                callback: me,
                kingdom: ctx.world.kingdom(e),
                alt: false,
                rand_turn: b.rand_turn,
            };
            ctx.finder.add(args, &ctx.finder_settings, &mut *ctx.rng, &mut *ctx.rng_std, &mut *ctx.world);
            return;
        }
        if tries == 0 {
            return;
        }
    }
}

/// 0x687b50 -> 0x49e3c0: one synced draw for the turn (taken before the kingdom
/// check), owner direction turned, spawn, then the building's treasury gold.
fn spawn_building<W: SpawnWorld>(p: &SpawnProgram, b: &BuildingType, owner: EntityId, pos: [f32; 3], rng: &mut Lcg, world: &mut W) -> Option<EntityId> {
    let r24 = rng.next_raw() >> 8;
    let dir = rotate_dir(world.direction(owner), rand_turn_angle(b.rand_turn, r24));
    let e = world.spawn_building(&BuildingSpawn { owner, raw: &b.raw, relation: b.relation, pos, dir })?;
    world.set_building_gold(e, p.gold);
    Some(e)
}

/// An executor of one program (made by the type's vt[4]: units 0x680e60, buildings 0x49e330).
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub enum Executor {
    /// Unit program.
    Lair(LairExecutor),
    /// Building program.
    City(CityExecutor),
}

impl Executor {
    /// Executor for a program.
    pub fn for_program(p: &SpawnProgram) -> Executor {
        match p.ty {
            SpawnType::Unit(_) => Executor::Lair(LairExecutor::new(&p.name)),
            SpawnType::Building(_) => Executor::City(CityExecutor::new(&p.name)),
        }
    }

    /// Program name.
    pub fn program(&self) -> &str {
        match self {
            Executor::Lair(l) => &l.program,
            Executor::City(c) => &c.program,
        }
    }
}

fn run<W: SpawnWorld>(ex: &mut Executor, prog: Option<&SpawnProgram>, owner: EntityId, me: ExecRef, ctx: &mut SpawnCtx<'_, W>) {
    match ex {
        Executor::Lair(l) => l.tick(prog, owner, ctx.delta, &mut *ctx.rng, &mut *ctx.world),
        Executor::City(c) => c.tick(prog, owner, me, ctx),
    }
}

/// `Game::SpawnerExtender`: `spawn_progs` (+0x18, map programs) and
/// `global_spawn_progs` (+0x34, DB programs), executor lists +0x50 / +0x60.
/// Saved: both name strings and per executor a `sp_executor` /
/// `sp_global_executor` block (name, class, executor state; Store 0x688d40).
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Default)]
pub struct SpawnerExtender {
    /// Local program names.
    pub local_names: String,
    /// Global program names.
    pub global_names: String,
    /// Local executors (None where the name was not found).
    pub locals: Vec<Option<Executor>>,
    /// Global executors.
    pub globals: Vec<Option<Executor>>,
}

impl SpawnerExtender {
    /// Extender with the two name lists; executors are built on the first tick.
    pub fn new(local_names: &str, global_names: &str) -> SpawnerExtender {
        SpawnerExtender { local_names: local_names.to_string(), global_names: global_names.to_string(), ..Default::default() }
    }

    /// From a `.def` node.
    pub fn from_def(d: &SpawnerDef) -> SpawnerExtender {
        Self::new(d.local_progs.as_deref().unwrap_or(""), d.global_progs.as_deref().unwrap_or(""))
    }

    /// 0x68a340 / 0x689dd0: one slot per name, None when the DB lacks it.
    pub fn build(names: &str, db: &ProgramDb) -> Vec<Option<Executor>> {
        split_names(names).into_iter().map(|n| db.find(n).map(Executor::for_program)).collect()
    }

    /// NC 9 in GameMode -> 0x68a740 [O asm]: skip if `spawner_blocked`; build
    /// lists lazily; tick locals (a local whose program is gone rebuilds the
    /// list and ends the local pass), then globals. Empty slots are skipped.
    pub fn tick<W: SpawnWorld>(&mut self, owner: EntityId, ctx: &mut SpawnCtx<'_, W>) {
        if ctx.world.spawner_blocked(owner) {
            return;
        }
        let (ldb, gdb) = (ctx.locals, ctx.globals);
        if self.locals.is_empty() && !self.local_names.is_empty() {
            self.locals = Self::build(&self.local_names, ldb);
        }
        for i in 0..self.locals.len() {
            let missing = match &self.locals[i] {
                Some(ex) => ldb.find(ex.program()).is_none(),
                None => continue,
            };
            if missing {
                self.locals = Self::build(&self.local_names, ldb);
                break;
            }
            if let Some(ex) = &mut self.locals[i] {
                let prog = ldb.find(ex.program());
                run(ex, prog, owner, ExecRef { owner, global: false, index: i }, ctx);
            }
        }
        if self.globals.is_empty() && !self.global_names.is_empty() {
            self.globals = Self::build(&self.global_names, gdb);
        }
        for i in 0..self.globals.len() {
            if let Some(ex) = &mut self.globals[i] {
                let prog = gdb.find(ex.program());
                run(ex, prog, owner, ExecRef { owner, global: true, index: i }, ctx);
            }
        }
    }

    /// Notify 0x50 (owner killed) [O asm]: executors (locals, then globals) whose
    /// program is a unit program with postspawn; if any, one synced draw picks
    /// one, which spawns `max count` units at the owner's position (0x680ed0:
    /// no prerequisites, not kept, no gold).
    pub fn on_owner_killed<W: SpawnWorld>(&mut self, owner: EntityId, ctx: &mut SpawnCtx<'_, W>) {
        let (ldb, gdb) = (ctx.locals, ctx.globals);
        let mut list: Vec<&SpawnProgram> = Vec::new();
        for (exs, db) in [(&self.locals, ldb), (&self.globals, gdb)] {
            for ex in exs.iter().flatten() {
                if let Some(p) = db.find(ex.program()) {
                    if let SpawnType::Unit(u) = &p.ty {
                        if u.postspawn {
                            list.push(p);
                        }
                    }
                }
            }
        }
        if list.is_empty() {
            return;
        }
        let p = list[((ctx.rng.next_raw() >> 8) % list.len() as u32) as usize];
        if let SpawnType::Unit(u) = &p.ty {
            let pos = ctx.world.position(owner);
            for _ in 0..(p.max_count as u32) {
                ctx.world.spawn_unit(&unit_req(u, owner, SpawnAt::Pos(pos)));
            }
        }
    }

    /// Route a finder delivery to its city executor (0x68fe30).
    pub fn on_place_found<W: SpawnWorld>(&mut self, d: &Delivery<ExecRef>, ctx: &mut SpawnCtx<'_, W>) {
        let r = d.callback;
        let db = if r.global { ctx.globals } else { ctx.locals };
        let owner = if ctx.world.exists(r.owner) { Some(r.owner) } else { None };
        let list = if r.global { &mut self.globals } else { &mut self.locals };
        if let Some(Some(Executor::City(c))) = list.get_mut(r.index) {
            let prog = db.find(&c.program);
            c.on_place_found(prog, owner, d, ctx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::prereq::BuildingWorth;
    use super::super::{PlaceWorld, ProbeId};
    use super::*;

    #[derive(Default)]
    struct World {
        next: u32,
        units: Vec<(EntityId, SpawnAt)>,
        buildings: Vec<(EntityId, [f32; 3], [f32; 3])>,
        city: f32,
    }

    impl PlaceWorld for World {
        fn clipper(&self) -> [f32; 4] {
            [0.0, 0.0, 200.0, 200.0]
        }
        fn probe_create(&mut self, _raw: &str) -> Option<ProbeId> {
            Some(9)
        }
        fn probe_turn(&mut self, _p: ProbeId, _a: f32) {}
        fn probe_hide(&mut self, _p: ProbeId) {}
        fn probe_fits(&mut self, _p: ProbeId, pos: [f32; 3], _k: KingdomId) -> bool {
            pos[0] != 100.0 || pos[1] != 100.0
        }
        fn probe_destroy(&mut self, _p: ProbeId) {}
        fn buildings_touching(&self, _xy: [f32; 2], _r: f32) -> u32 {
            0
        }
        fn sewers_within(&self, _xy: [f32; 2], _r: f32) -> u32 {
            0
        }
        fn land_altitude(&self, _xy: [f32; 2]) -> f32 {
            0.0
        }
    }

    impl SpawnWorld for World {
        fn exists(&self, _e: EntityId) -> bool {
            true
        }
        fn alive(&self, _e: EntityId) -> bool {
            true
        }
        fn has_death(&self, _e: EntityId) -> bool {
            true
        }
        fn death_state(&self, _e: EntityId) -> Option<u32> {
            None
        }
        fn kingdom(&self, _e: EntityId) -> KingdomId {
            1
        }
        fn position(&self, _e: EntityId) -> [f32; 3] {
            [100.0, 100.0, 0.0]
        }
        fn direction(&self, _e: EntityId) -> [f32; 3] {
            [1.0, 0.0, 0.0]
        }
        fn city_buildings(&self, _k: KingdomId) -> Vec<BuildingWorth> {
            vec![BuildingWorth { value: self.city, ..Default::default() }]
        }
        fn dead_heroes(&self, _k: KingdomId) -> u32 {
            0
        }
        fn building_level(&self, _e: EntityId) -> Option<i64> {
            Some(1)
        }
        fn spawner_blocked(&self, _e: EntityId) -> bool {
            false
        }
        fn observed_buildings(&self) -> Vec<EntityId> {
            vec![1]
        }
        fn spawn_unit(&mut self, r: &UnitSpawn<'_>) -> Option<EntityId> {
            self.next += 1;
            self.units.push((100 + self.next, r.at));
            Some(100 + self.next)
        }
        fn raise_unit_gold(&mut self, _u: EntityId, _g: f32) {}
        fn join_guild(&mut self, _u: EntityId, _o: EntityId) {}
        fn spawn_building(&mut self, r: &BuildingSpawn<'_>) -> Option<EntityId> {
            self.next += 1;
            self.buildings.push((100 + self.next, r.pos, r.dir));
            Some(100 + self.next)
        }
        fn set_building_gold(&mut self, _b: EntityId, _g: f32) {}
    }

    fn db() -> ProgramDb {
        ProgramDb::parse(
            br#"{"houses" {"spawn type" buildings} {raw hut} {"Rand turn" 30} {Remoutness 6} {Prerequsities_list city_value} {Prerequsities {city_value {Min_city_summ 1} {Max_city_summ 10}}} {count "1 1"} {"spawn time" 10} {"max count" 1}}
{"imps" {raw imp} {"First wave"} {count "1 2"} {"spawn time" 4} {"max count" 3}}"#,
        )
        .unwrap()
    }

    #[test]
    fn count_draw() {
        let mut r = Lcg::new(1);
        assert_eq!((draw_count(1, 1, &mut r), r.counter), (1, 0));
        // first state 0xaa98c11e: (0xaa98c1 = 11180225) % 3 = 2 -> 2 + 2 + 1
        assert_eq!((draw_count(2, 5, &mut r), r.counter), (5, 1));
        assert_eq!(draw_count(0, 0, &mut r), 0);
    }

    #[test]
    fn lair_first_wave_and_cap() {
        let db = db();
        let p = db.find("imps");
        let mut w = World::default();
        let mut rng = Lcg::new(5);
        let mut l = LairExecutor::new("imps");
        l.tick(p, 1, 0.5, &mut rng, &mut w);
        assert_eq!((w.units.len(), rng.counter, l.timer, l.first_execute), (2, 1, 0.0, false));
        l.tick(p, 1, 3.0, &mut rng, &mut w);
        assert_eq!((w.units.len(), l.timer), (2, 3.0));
        l.tick(p, 1, 1.0, &mut rng, &mut w);
        assert_eq!((w.units.len(), rng.counter, l.spawned.len()), (3, 2, 3));
        assert_eq!(w.units[0].1, SpawnAt::Door);
    }

    #[test]
    fn city_spawn_through_finder() {
        let (db, empty) = (db(), ProgramDb::default());
        let mut w = World { city: 2.0, ..Default::default() };
        let (mut rng, mut rs) = (Lcg::new(11), Lcg::new(12));
        let mut finder = PlaceFinder::new();
        let mut ext = SpawnerExtender::new("", "houses");
        let mut ctx = SpawnCtx { world: &mut w, globals: &db, locals: &empty, rng: &mut rng, rng_std: &mut rs, finder: &mut finder, finder_settings: FinderSettings::default(), delta: 10.0 };
        ext.tick(1, &mut ctx);
        assert_eq!((ctx.rng.counter, ctx.finder.queue_a.len()), (1932, 1));
        let d = ctx.finder.quant(&ctx.finder_settings, &mut *ctx.world).expect("a spot in the first 25");
        ext.on_place_found(&d, &mut ctx);
        assert_eq!(ctx.rng.counter, 1933);
        ext.tick(1, &mut ctx);
        assert_eq!(ctx.rng.counter, 1933);
        assert_eq!(w.buildings.len(), 1);
        assert_eq!(w.buildings[0].1, d.pos);
    }

    #[test]
    fn city_value_gate_freezes_timer() {
        let (db, empty) = (db(), ProgramDb::default());
        let mut w = World { city: 0.5, ..Default::default() };
        let (mut rng, mut rs) = (Lcg::new(11), Lcg::new(12));
        let mut finder = PlaceFinder::new();
        let mut ext = SpawnerExtender::new("", "houses");
        let mut ctx = SpawnCtx { world: &mut w, globals: &db, locals: &empty, rng: &mut rng, rng_std: &mut rs, finder: &mut finder, finder_settings: FinderSettings::default(), delta: 10.0 };
        ext.tick(1, &mut ctx);
        assert_eq!(ctx.rng.counter, 0);
        match &ext.globals[0] {
            Some(Executor::City(c)) => assert_eq!(c.timer, 0.0),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn on_killed_spawns_max_count() {
        let (db, empty) = (db(), ProgramDb::default());
        let mut w = World::default();
        let (mut rng, mut rs) = (Lcg::new(3), Lcg::new(4));
        let mut finder = PlaceFinder::new();
        let mut ext = SpawnerExtender::new("", "houses imps nosuch");
        ext.globals = SpawnerExtender::build(&ext.global_names, &db);
        assert_eq!((ext.globals.len(), ext.globals[2].is_none()), (3, true));
        let mut ctx = SpawnCtx { world: &mut w, globals: &db, locals: &empty, rng: &mut rng, rng_std: &mut rs, finder: &mut finder, finder_settings: FinderSettings::default(), delta: 0.0 };
        ext.on_owner_killed(1, &mut ctx);
        assert_eq!(ctx.rng.counter, 1);
        assert_eq!(w.units.len(), 3);
        assert_eq!(w.units[0].1, SpawnAt::Pos([100.0, 100.0, 0.0]));
    }
}
