//! Guild unit lists, Home residents and visitors, KeepPopulation (with the EntitySpawner schedule it
//! feeds) and the PopulationManager.

use std::collections::BTreeMap;

use m2_sdl::Node;
use m2_sim::{num::st, timers};

use super::super::sdl;
use super::{EntityId, Event};

/// Which guild object owns a unit list; they differ in AddUnit [O].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GuildKind {
    /// Building guild (Building+0x20, vt 0x897750): AddUnit 0x5479b0 skips duplicates, always notifies 0x5f.
    Building,
    /// GuildExtender guild (index 0x413b10, +0x18, vt 0x881ac4): AddUnit 0x413840 plain push.
    Extender,
    /// Sewers guild (index 0x42fce0, +0x18, vt 0x896f04): AddUnit 0x53d760 plain push.
    Sewers,
}

/// A guild unit list (EntitySmartVector ctor 0x413560; UnitsList vt 0x881a64) [O]: a deleted unit
/// leaves a None slot (0x413480); no compaction of guild lists was found.
#[derive(Clone, Debug)]
pub struct GuildUnits {
    /// Kind of guild.
    pub kind: GuildKind,
    /// Slots in insertion order.
    pub slots: Vec<Option<EntityId>>,
}

impl GuildUnits {
    /// Empty list.
    pub fn new(kind: GuildKind) -> Self {
        GuildUnits { kind, slots: Vec::new() }
    }

    /// AddUnit (guild vt[0]) [O]; returns true when notify 0x5f {unit} goes to the building owner
    /// (Building kind, sent even for a duplicate).
    pub fn add(&mut self, unit: EntityId) -> bool {
        match self.kind {
            GuildKind::Building => {
                if !self.slots.contains(&Some(unit)) {
                    self.slots.push(Some(unit));
                }
                true
            }
            GuildKind::Extender | GuildKind::Sewers => {
                self.slots.push(Some(unit));
                false
            }
        }
    }

    /// RemoveUnit (0x544260 / 0x4137b0 / 0x53ce40) [O]: erases the unit ([I] first match).
    pub fn remove(&mut self, unit: EntityId) -> bool {
        match self.slots.iter().position(|s| *s == Some(unit)) {
            Some(i) => {
                self.slots.remove(i);
                true
            }
            None => false,
        }
    }

    /// Entity deleted (event 0x32e7 → 0x413480) [O]: the slot becomes None and UnitsList vt[3]
    /// (0x4135c0) sends 0x6ad11c {unit's owner building (Unit ext +0x50), unit}.
    pub fn on_deleted(&mut self, unit: EntityId, owner_building: Option<EntityId>) -> Option<Event> {
        let slot = self.slots.iter_mut().find(|s| **s == Some(unit))?;
        *slot = None;
        Some(Event::GuildUnitLost { building: owner_building, unit })
    }

    /// Live members in list order.
    pub fn live(&self) -> impl Iterator<Item = EntityId> + '_ {
        self.slots.iter().flatten().copied()
    }
}

/// Perk slots per Home perk list (StackArray<tag,4>, counts +0x48 / +0x5c) [O].
pub const HOME_PERK_SLOTS: usize = 4;

/// Home extender (vt 0x89b264, ctor 0x56bd50, index 0x429310) [O]. No capacity field exists.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Home {
    /// Residents, sorted by level ascending (smart vector +0x18).
    pub units: Vec<Option<EntityId>>,
    /// Visitors (smart vector +0x30).
    pub visitors: Vec<Option<EntityId>>,
    /// enter_perks (RPGModule perks applied on Enter).
    pub enter_perks: Vec<String>,
    /// leave_perks (applied on Leave).
    pub leave_perks: Vec<String>,
}

impl Home {
    /// Reader 0x56bec0 [O]: enter_perks / leave_perks tags ([I] extra tags beyond 4 dropped); the
    /// `unit`, `visitor` and `empty` keys are save state.
    pub fn from_node(n: &Node) -> Home {
        let perks = |key: &str| {
            let mut v: Vec<String> = sdl::children(n, key).flat_map(sdl::strings).collect();
            v.truncate(HOME_PERK_SLOTS);
            v
        };
        Home { enter_perks: perks("enter_perks"), leave_perks: perks("leave_perks"), ..Home::default() }
    }

    /// Whether the unit lives here.
    pub fn is_inside(&self, unit: EntityId) -> bool {
        self.units.contains(&Some(unit))
    }

    /// Enter 0x56c2f0 (from task 0x522e40) [O]: false if already inside; else drop from visitors, push,
    /// stable sort by Level+0x1c ascending (0x56cd90; MSVC insertion sort up to 32, [U] above). The
    /// caller then applies enter_perks (RPGModule 0x66dfc0) and, for Building owners, 0x535720,
    /// 0x4e2000 and event 0x6ad112. [U] None slots sort first here.
    pub fn enter(&mut self, unit: EntityId, level: impl Fn(EntityId) -> i64) -> bool {
        if self.is_inside(unit) {
            return false;
        }
        self.remove_visitor(unit);
        self.units.push(Some(unit));
        self.units.sort_by_key(|s| s.map_or(i64::MIN, &level));
        true
    }

    /// Leave 0x56ba80 [O]: erase; the caller applies leave_perks, 0x5352d0, 0x4e2030, event 0x6ad113.
    pub fn leave(&mut self, unit: EntityId) -> bool {
        match self.units.iter().position(|s| *s == Some(unit)) {
            Some(i) => {
                self.units.remove(i);
                true
            }
            None => false,
        }
    }

    /// AddVisitor 0x56be80 [O] ([I] no duplicate check traced).
    pub fn add_visitor(&mut self, unit: EntityId) {
        self.visitors.push(Some(unit));
    }

    /// RemoveVisitor 0x56bc00 [O].
    pub fn remove_visitor(&mut self, unit: EntityId) {
        if let Some(i) = self.visitors.iter().position(|s| *s == Some(unit)) {
            self.visitors.remove(i);
        }
    }

    /// IsVisitor 0x56ba50 [O].
    pub fn is_visitor(&self, unit: EntityId) -> bool {
        self.visitors.contains(&Some(unit))
    }

    /// Entity deleted: smart-vector slots become None (plain vt[3] 0x562b30 sends nothing) [O].
    pub fn on_deleted(&mut self, unit: EntityId) {
        for s in self.units.iter_mut().chain(self.visitors.iter_mut()) {
            if *s == Some(unit) {
                *s = None;
            }
        }
    }

    /// NC 9 (scene+0x504) → 0x4304b0 on both vectors: drop None, keep order [O].
    pub fn compact(&mut self) {
        self.units.retain(Option::is_some);
        self.visitors.retain(Option::is_some);
    }
}

/// KeepPopulation tick interval in seconds (f32 at 0x883334; InfrequentQuants subscribe on NC 7) [O].
pub const KEEP_POPULATION_PERIOD: f32 = 1.5;
/// First spawn delay a tick schedules, in seconds (f32 at 0x8970ac) [O].
pub const KEEP_POPULATION_FIRST_DELAY: f32 = 15.0;
/// Delay added per scheduled unit, shared across all types of one tick (f32 at 0x8970b0) [O].
pub const KEEP_POPULATION_DELAY_STEP: f32 = 2.0;

/// One targetpopulation entry (0x20 bytes: eId + count at +0x1c) [O].
#[derive(Clone, Debug, PartialEq)]
pub struct PopulationTarget {
    /// Unit type (entity id).
    pub unit: String,
    /// Wanted count.
    pub target: i64,
}

/// The spawner calls KeepPopulation makes (EntitySpawner, static index DAT_00abecd8).
pub trait Spawner {
    /// Scheduled entries of this type (0x68c940).
    fn pending(&self, unit: &str) -> i64;
    /// Schedule one spawn after `delay` seconds with an empty tag (0x68d010).
    fn schedule(&mut self, unit: &str, delay: f32);
}

/// KeepPopulation extender (vt 0x89710c, ctor 0x53ecc0) [O].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct KeepPopulation {
    /// Targets (+0x24..+0x28).
    pub targets: Vec<PopulationTarget>,
    /// Counts (+0x34..+0x38), same types as targets; only membership is read elsewhere (notify 0x4c).
    pub counts: Vec<(String, i64)>,
}

impl KeepPopulation {
    /// Reader 0x53ee60 [O]: "targetpopulation" (string, int) pairs; counts := targets (0x53f510).
    pub fn from_node(n: &Node) -> KeepPopulation {
        let targets: Vec<PopulationTarget> = sdl::children(n, "targetpopulation")
            .flat_map(sdl::pairs)
            .map(|(unit, c)| PopulationTarget { unit, target: c as i64 })
            .collect();
        let counts = targets.iter().map(|t| (t.unit.clone(), t.target)).collect();
        KeepPopulation { targets, counts }
    }

    /// Notify 0x4c {spawned unit} (0x53e780) [O]: true when the guild must AddUnit it (RawId listed).
    pub fn wants(&self, raw_id: &str) -> bool {
        self.counts.iter().any(|(u, _)| u == raw_id)
    }

    /// Tick 0x53e940 [O]. `guild_units` = RawIds of live members of the Building guild, else the
    /// Sewers guild (the exe crashes at 0x53ea0b with neither). Per target in order: deficit = target
    /// - live - pending; each missing unit is scheduled at the running delay (15 s, +2 s each). No RNG.
    pub fn tick<'a>(&mut self, guild_units: impl IntoIterator<Item = &'a str>, spawner: &mut impl Spawner) {
        let mut live = vec![0i64; self.counts.len()];
        for raw in guild_units {
            if let Some(i) = self.counts.iter().position(|(u, _)| u == raw) {
                live[i] += 1;
            }
        }
        let mut delay = KEEP_POPULATION_FIRST_DELAY;
        for (i, t) in self.targets.iter().enumerate() {
            let pending = spawner.pending(&t.unit);
            let have = live.get(i).copied().unwrap_or(0);
            for _ in 0..(t.target - have - pending).max(0) {
                spawner.schedule(&t.unit, delay);
                delay = st(delay as f64 + KEEP_POPULATION_DELAY_STEP as f64);
            }
            if let Some(c) = self.counts.get_mut(i) {
                c.1 = t.target - pending;
            }
        }
    }
}

/// One EntitySpawner schedule entry (list +0x54, size +0x58) [O].
#[derive(Clone, Debug, PartialEq)]
pub struct SpawnEntry {
    /// Unit type.
    pub unit: String,
    /// Due game ms (u32 in the exe); 0 once handled.
    pub time: i64,
    /// Tag given to the spawned entity.
    pub tag: String,
}

/// EntitySpawner schedule (spawn-one 0x68ca70; crowd timer +0x3c and 0x68d290 [U]) [O].
#[derive(Clone, Debug, PartialEq)]
pub struct SpawnSchedule {
    /// Current game ms used when scheduling.
    pub now: i64,
    /// Enabled flag (+0x68).
    pub enabled: bool,
    /// Entries in order.
    pub entries: Vec<SpawnEntry>,
}

impl Spawner for SpawnSchedule {
    fn pending(&self, unit: &str) -> i64 {
        self.entries.iter().filter(|e| e.unit == unit).count() as i64
    }
    fn schedule(&mut self, unit: &str, delay: f32) {
        // 0x68e751: current - trunc(delay * -1000) (f64 at 0x882da0, chop) = timers::set.
        self.entries.push(SpawnEntry { unit: unit.into(), time: timers::set(self.now, delay), tag: String::new() });
    }
}

impl SpawnSchedule {
    /// Spawner quant 0x68d540 entries part [O]: each entry with time != 0 and time <= now gets time 0;
    /// if enabled it is returned for spawn-one 0x68ca70 and erased, else it stays and keeps counting as
    /// pending. Gate first with [`spawner_active`].
    pub fn due(&mut self, now: i64) -> Vec<SpawnEntry> {
        self.now = now;
        let mut out = Vec::new();
        let mut i = 0;
        while i < self.entries.len() {
            let e = &mut self.entries[i];
            if e.time != 0 && e.time <= now {
                e.time = 0;
                if self.enabled {
                    out.push(self.entries.remove(i));
                    continue;
                }
            }
            i += 1;
        }
        out
    }
}

/// Spawner quant gate 0x68d540 [O]: owner has no Death ext or Death+0x18 != 0, and Health% > 0, NaN or
/// no Health (scene+0x504 also gates NC 9).
pub fn spawner_active(death_flag: Option<bool>, health_pct: Option<f32>) -> bool {
    death_flag.unwrap_or(true) && health_pct.map_or(true, |h| !(h <= 0.0))
}

/// Per-kingdom population record (+0 max, +4 reserved, +8 smart vector) [O].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct KingdomPopulation {
    /// Sum of building population_points.
    pub max: i64,
    /// Hires in progress.
    pub reserved: i64,
    /// Members; deleted units leave None slots that still count ([I] no compaction found).
    pub members: Vec<Option<EntityId>>,
}

/// PopulationManager (SE DAT_00a0f13c, vt 0x882594, HandleEvent 0x4188b0, map 0x419ff0) [O].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PopulationManager {
    /// Records by kingdom.
    pub kingdoms: BTreeMap<u32, KingdomPopulation>,
}

impl PopulationManager {
    /// free 0x418860 = max - reserved - members (None slots count) [O].
    pub fn free(&self, kingdom: u32) -> i64 {
        self.kingdoms.get(&kingdom).map_or(0, |k| k.max - k.reserved - k.members.len() as i64)
    }
    /// Reserve++ 0x418cc0 (CommodityUnit vt[13] 0x441030) [O].
    pub fn reserve(&mut self, kingdom: u32) {
        self.kingdoms.entry(kingdom).or_default().reserved += 1;
    }
    /// Reserve-- 0x418ce0 (hire done or cancel) [O] ([I] no clamp).
    pub fn release(&mut self, kingdom: u32) {
        self.kingdoms.entry(kingdom).or_default().reserved -= 1;
    }
    /// Add 0x418c60, skipping duplicates [O].
    pub fn add(&mut self, kingdom: u32, unit: EntityId) {
        let k = self.kingdoms.entry(kingdom).or_default();
        if !k.members.contains(&Some(unit)) {
            k.members.push(Some(unit));
        }
    }
    /// Event 0x6ad110 {Building}: owner kingdom max += population_points (+0x138) [O].
    pub fn on_building_added(&mut self, kingdom: u32, points: i64) {
        self.kingdoms.entry(kingdom).or_default().max += points;
    }
    /// Event 0x6ad0c3 {building, old, new}: if not in_build (+0x74 == 0), move points old → new [O].
    pub fn on_building_kingdom_changed(&mut self, old: u32, new: u32, points: i64, in_build: bool) {
        if !in_build {
            self.kingdoms.entry(old).or_default().max -= points;
            self.kingdoms.entry(new).or_default().max += points;
        }
    }
    /// Entity deleted: member slot becomes None [I].
    pub fn on_deleted(&mut self, unit: EntityId) {
        for k in self.kingdoms.values_mut() {
            for s in k.members.iter_mut().filter(|s| **s == Some(unit)) {
                *s = None;
            }
        }
    }
}

/// Population prerequisite 0x40f9c0 [O]: passes when the commodity has no need_population flag
/// (+0x28), else when free != 0 (a negative free value passes).
pub fn population_prerequisite(need_population: bool, free: i64) -> bool {
    !need_population || free != 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guild_lists() {
        let mut b = GuildUnits::new(GuildKind::Building);
        assert!(b.add(EntityId(1)) && b.add(EntityId(1)));
        assert_eq!(b.slots.len(), 1);
        let mut s = GuildUnits::new(GuildKind::Sewers);
        assert!(!s.add(EntityId(1)) && !s.add(EntityId(1)));
        assert_eq!(s.slots.len(), 2);
        assert_eq!(b.on_deleted(EntityId(1), None).unwrap().id(), 0x6ad11c);
        assert_eq!(b.slots, [None]);
        assert_eq!(b.live().count(), 0);
    }

    #[test]
    fn home_enter_sorts_by_level() {
        let mut h = Home::default();
        h.add_visitor(EntityId(2));
        let lvl = |e: EntityId| [0, 5, 3, 3][e.0 as usize];
        assert!(h.enter(EntityId(1), lvl));
        assert!(h.enter(EntityId(2), lvl));
        assert!(h.enter(EntityId(3), lvl));
        assert!(!h.enter(EntityId(3), lvl));
        assert_eq!(h.units, [Some(EntityId(2)), Some(EntityId(3)), Some(EntityId(1))]);
        assert!(!h.is_visitor(EntityId(2)));
        h.on_deleted(EntityId(3));
        h.compact();
        assert_eq!(h.units, [Some(EntityId(2)), Some(EntityId(1))]);
        assert!(h.leave(EntityId(1)) && !h.leave(EntityId(1)));
    }

    #[test]
    fn keep_population_schedules_with_shared_delay() {
        let mut kp = KeepPopulation {
            targets: vec![
                PopulationTarget { unit: "a".into(), target: 2 },
                PopulationTarget { unit: "b".into(), target: 1 },
            ],
            counts: vec![("a".into(), 2), ("b".into(), 1)],
        };
        let mut sp = SpawnSchedule { now: 1000, enabled: true, entries: vec![] };
        kp.tick([], &mut sp);
        let t: Vec<_> = sp.entries.iter().map(|e| (e.unit.as_str(), e.time)).collect();
        assert_eq!(t, [("a", 16000), ("a", 18000), ("b", 20000)]);
        kp.tick(["b"], &mut sp);
        assert_eq!(sp.entries.len(), 3);
        assert!(sp.due(15999).is_empty());
        assert_eq!(sp.due(16000).len(), 1);
        sp.enabled = false;
        assert!(sp.due(18000).is_empty());
        assert_eq!(sp.pending("a"), 1);
        assert_eq!(sp.entries[0].time, 0);
        assert!(kp.wants("a") && !kp.wants("c"));
        assert!(spawner_active(None, None) && !spawner_active(Some(false), None));
        assert!(!spawner_active(None, Some(0.0)) && spawner_active(None, Some(f32::NAN)));
    }

    #[test]
    fn population() {
        let mut pm = PopulationManager::default();
        pm.on_building_added(1, 2);
        pm.reserve(1);
        assert_eq!(pm.free(1), 1);
        pm.release(1);
        pm.add(1, EntityId(4));
        pm.add(1, EntityId(4));
        pm.on_deleted(EntityId(4));
        assert_eq!(pm.free(1), 1);
        pm.on_building_kingdom_changed(1, 2, 2, false);
        assert_eq!((pm.free(1), pm.free(2)), (-1, 2));
        assert!(population_prerequisite(true, -1) && !population_prerequisite(true, 0));
        assert!(population_prerequisite(false, 0));
    }
}
