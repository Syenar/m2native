//! Target managers: the score ("allure") of one task candidate.
//!
//! The engine's `Task::Evaluate` (0x4271a0 -> 0x426f90) gathers candidates
//! and asks the behaviour's target manager (`Task+0x30`, vt[3]) for each
//! one's allure, sorts descending (see [`super::sort`]) and tries them in
//! order. The managers here are those vt[3] functions. None of them draws
//! from the RNG. Each returns the x87 register value (53-bit, unrounded);
//! the caller stores it to an f32 (`st`).
//!
//! Rounding follows the asm: `st()` marks every `fstp dword`, everything
//! else stays in f64 (the engine runs x87 at 53-bit precision).

use m2_sim::num::st;

use super::consts::Settings;

/// The task ids the managers switch on. The engine compares the id pointer
/// with the string literal (pointer identity), e.g. "AttackQuest" @0x88e1e0.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TaskKind {
    /// "AttackQuest" @0x88e1e0 (attack bounty).
    AttackQuest,
    /// "ProtectQuest" @0x88e1ec.
    ProtectQuest,
    /// "ExploreQuest" @0x88e1fc.
    ExploreQuest,
    /// "TheftTask" @0x88e1a8.
    TheftTask,
    /// "AttackEntityTask" @0x88cdd4.
    AttackEntityTask,
    /// "AttackEntityInZoneTask" @0x88cde8.
    AttackEntityInZoneTask,
    /// "CollectLootTask" @0x88e1d0.
    CollectLootTask,
    /// "PayDutyTask" @0x88dfa4.
    PayDutyTask,
    /// "PurchaseTask" @0x88e1c0.
    PurchaseTask,
    /// "UndergoTreatmentTask" @0x88e190.
    UndergoTreatmentTask,
    /// "CastingTask" @0x88e1b4.
    CastingTask,
    /// "BuffEntityTask" @0x88e180.
    BuffEntityTask,
    /// "HealEntityTask" @0x88e170.
    HealEntityTask,
    /// "GoSafetyBuildingTask" @0x88ce20.
    GoSafetyBuildingTask,
    /// "GoSafetyBuildingFearTask" @0x88ce38.
    GoSafetyBuildingFearTask,
    /// "RepairBuildingTask" (peasants; literal compared at 0x4c0aa0).
    RepairBuildingTask,
    /// "CollectDutyTask" (tax collectors; with PayDutyTask in 0x4c06c0).
    CollectDutyTask,
    /// Any other id: the managers raise `xDebug::Error("Udefined task id")`
    /// and return 0.
    Other,
}

impl TaskKind {
    /// The engine's id string.
    pub fn id(self) -> &'static str {
        use TaskKind::*;
        match self {
            AttackQuest => "AttackQuest",
            ProtectQuest => "ProtectQuest",
            ExploreQuest => "ExploreQuest",
            TheftTask => "TheftTask",
            AttackEntityTask => "AttackEntityTask",
            AttackEntityInZoneTask => "AttackEntityInZoneTask",
            CollectLootTask => "CollectLootTask",
            PayDutyTask => "PayDutyTask",
            PurchaseTask => "PurchaseTask",
            UndergoTreatmentTask => "UndergoTreatmentTask",
            CastingTask => "CastingTask",
            BuffEntityTask => "BuffEntityTask",
            HealEntityTask => "HealEntityTask",
            GoSafetyBuildingTask => "GoSafetyBuildingTask",
            GoSafetyBuildingFearTask => "GoSafetyBuildingFearTask",
            RepairBuildingTask => "RepairBuildingTask",
            CollectDutyTask => "CollectDutyTask",
            Other => "",
        }
    }

    /// Parse an id string (exact, as the literals are).
    pub fn from_id(s: &str) -> TaskKind {
        use TaskKind::*;
        [
            AttackQuest,
            ProtectQuest,
            ExploreQuest,
            TheftTask,
            AttackEntityTask,
            AttackEntityInZoneTask,
            CollectLootTask,
            PayDutyTask,
            PurchaseTask,
            UndergoTreatmentTask,
            CastingTask,
            BuffEntityTask,
            HealEntityTask,
            GoSafetyBuildingTask,
            GoSafetyBuildingFearTask,
            RepairBuildingTask,
            CollectDutyTask,
        ]
        .into_iter()
        .find(|k| k.id() == s)
        .unwrap_or(Other)
    }
}

/// The allure every candidate gets when the task has no target manager
/// (`Task+0x30` null; f32 100.0 @0x880a30, 0x427142).
pub const NO_MANAGER_ALLURE: f32 = 100.0;

/// `Task::Evaluate` order (0x426f90): the scored candidates
/// `(st(allure), candidate)` (the store at 0x427052) sorted by MSVC
/// `std::sort` (0x427a70) with "greater allure first". With 32 or fewer
/// candidates this is a stable insertion sort, so equal scores keep the
/// gather order; larger sets go through introsort and ties are not stable.
/// The engine then walks this order: a candidate with allure <= 0 (or NaN) is skipped
/// when the task's vt[16] says so (only the 0x6e49c0 prototypes), otherwise
/// vt[21] tries to create the task and the first success wins.
pub fn rank<T: Clone>(cands: &mut [(f32, T)]) {
    super::sort::msvc_sort(cands, |a, b| a.0 > b.0);
}

/// `ChooseBest` 0x427c40 across task kinds: the strictly greatest allure
/// (task+4) wins, ties keep the earlier one. NaN never wins.
pub fn choose_best(allures: &[f32]) -> Option<usize> {
    let mut best: Option<usize> = None;
    for (i, &a) in allures.iter().enumerate() {
        match best {
            None => best = Some(i),
            Some(b) if a > allures[b] => best = Some(i),
            _ => {}
        }
    }
    best
}

/// Global hero allure factors, `Game::AI::HeroAllureFactors` (static object
/// 0x9b5384, vt 0x88e210). Loaded once (flag 0xabf068) by 0x4c12f0 from
/// `/set/ai_hero_allure_factors.set`, block `allure_factors` (0x4c0fc0).
/// Compiled defaults are all 1.0.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HeroAllureFactors {
    /// +4 `dist`
    pub dist: f32,
    /// +8 `loot`
    pub loot: f32,
    /// +0xc `danger_1`
    pub danger_1: f32,
    /// +0x10 `danger_2`
    pub danger_2: f32,
    /// +0x14 `flag_attack`
    pub flag_attack: f32,
    /// +0x18 `flag_protect`
    pub flag_protect: f32,
    /// +0x1c `flag_explore`
    pub flag_explore: f32,
    /// +0x20 `theft`
    pub theft: f32,
    /// +0x24 `building` (loaded, read by no formula found [I])
    pub building: f32,
    /// +0x28 `research` (loaded, read by no formula found [I])
    pub research: f32,
}

impl Default for HeroAllureFactors {
    fn default() -> Self {
        HeroAllureFactors {
            dist: 1.0,
            loot: 1.0,
            danger_1: 1.0,
            danger_2: 1.0,
            flag_attack: 1.0,
            flag_protect: 1.0,
            flag_explore: 1.0,
            theft: 1.0,
            building: 1.0,
            research: 1.0,
        }
    }
}

/// Global factors for hero-hunting monsters and guards,
/// `Game::AI::HeroMonsterAllureFactors` (static 0x9b5410, vt 0x88e408),
/// loaded once (flag 0xabf0cc) by 0x4c3a90 from
/// `/set/ai_hero_monster_allure_factors.set` (loader 0x4c38f0). Defaults 1.0.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HeroMonsterAllureFactors {
    /// +4 `dist`
    pub dist: f32,
    /// +8 `loot`
    pub loot: f32,
    /// +0xc `danger_1`
    pub danger_1: f32,
    /// +0x10 `danger_2`
    pub danger_2: f32,
}

impl Default for HeroMonsterAllureFactors {
    fn default() -> Self {
        HeroMonsterAllureFactors { dist: 1.0, loot: 1.0, danger_1: 1.0, danger_2: 1.0 }
    }
}

/// A relation table (`std::map<tag, f32>` keyed by the eTagCache tag): kept
/// sorted by the tag's name with `std::string` `operator<` (byte order), the
/// first value kept for a repeated name (`map::insert`, 0x4c30f0). Iteration
/// order decides the order of the f32 products.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Relations(pub Vec<(String, f32)>);

impl Relations {
    /// Insert like `std::map::insert`: no overwrite. Names are compared as
    /// written, lowercased (the class tags are lowercase in the shipped data).
    pub fn insert(&mut self, name: &str, value: f32) {
        let key = name.to_ascii_lowercase();
        match self.0.binary_search_by(|(k, _)| k.as_bytes().cmp(key.as_bytes())) {
            Ok(_) => {}
            Err(i) => self.0.insert(i, (key, value)),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The relation chain shared by the loot and theft terms: `m = st(v)`,
    /// then `m = st(rel * m)` for every relation the target has the class of,
    /// in map order.
    pub fn chain(&self, v: f64, has_class: &dyn Fn(&str) -> bool) -> f32 {
        let mut m = st(v);
        for (k, r) in &self.0 {
            if has_class(k) {
                m = st(*r as f64 * m as f64);
            }
        }
        m
    }
}

/// One bounty as a hero sees it: the order's prize (`Order+0x24`, OrderInfo
/// prize) and how many heroes are already assigned (`Order+0x10..+0x14`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OrderView {
    pub prize: f32,
    pub assigned: usize,
}

/// Which bounty an order view is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrderKind {
    Attack,
    Protect,
    Explore,
}

/// What the scorers read from the world. One call per input the engine
/// reads; ids are whatever the caller uses for entities.
pub trait TargetWorld {
    type Id: Copy;
    /// Entity position x, y (+0x54, +0x58; the world is Z-up).
    fn pos2(&self, e: Self::Id) -> [f32; 2];
    /// `Level` extender +0x1c, or -1 without one (0x56a490).
    fn level(&self, e: Self::Id) -> i32;
    /// The owner kingdom's safety field value at the target's position
    /// (0x4c49e0: SafetyField 0x500000 cell, 0x500200 value; 0 when the
    /// kingdom has no grid). See [`super::safety::SafetyField::value_at`].
    fn safety_at(&self, owner: Self::Id, target: Self::Id) -> f32;
    /// `Game::EntityPrimeCost` +0x18 (`prime cost` / `cost`), 0 without the
    /// extender (0x4c4620, index getter 0x4c4d20).
    fn prime_cost(&self, e: Self::Id) -> f32;
    /// `EntityClasses` lookup (0x571fe0). Class names come lowercase.
    fn has_class(&self, e: Self::Id, class: &str) -> bool;
    /// 0x4d2960: the target holds gold (its Unit purse +0x44/+0x48 or its
    /// building treasury +0x7c has money > 0).
    fn has_gold(&self, e: Self::Id) -> bool;
    /// 0x5575d0(a, b, 3): both have a fatherland and diplomacy says 3
    /// (same kingdom).
    fn same_kingdom(&self, a: Self::Id, b: Self::Id) -> bool;
    /// `Health` extender (+0x1c current, +0x24 max).
    fn health(&self, e: Self::Id) -> Option<(f32, f32)>;
    /// The bounty on `target` for the owner: attack/protect orders of the
    /// owner's kingdom (OrderFlag lists at obj+0x28 / obj+0x38, matched by
    /// kingdom tag at order+0x30); for Explore the flag's single order
    /// (ExploreFlag obj+0x48 prize, +0x34/+0x38 heroes; no kingdom check).
    fn order(&self, owner: Self::Id, target: Self::Id, kind: OrderKind) -> Option<OrderView>;
    /// The owner's kingdom exists and has a statue (kingdom+0x40550).
    fn has_statue(&self, owner: Self::Id) -> bool;
    /// Peasants and tax collectors: the target's `Home` extender lists the
    /// owner as a resident (0x56ba50 over +0x3c..+0x40).
    fn home_lists(&self, _target: Self::Id, _owner: Self::Id) -> bool {
        false
    }
    /// Peasants: the target's `Building` extender (hp +0x30, max +0x38).
    fn building_hp(&self, _target: Self::Id) -> Option<(f32, f32)> {
        None
    }
    /// Tax collectors: gold in the target's building treasury (+0x7c,
    /// vt+0x14(0), then 0x4b1120), 0 without one.
    fn treasury(&self, _target: Self::Id) -> f32 {
        0.0
    }
}

/// 0x4c4590: horizontal distance owner -> target, in the register:
/// `sqrt(dx*dx + dy*dy)` with `dx = t.x - o.x` evaluated in f64.
pub fn dist2d(owner: [f32; 2], target: [f32; 2]) -> f64 {
    let dx = target[0] as f64 - owner[0] as f64;
    let dy = target[1] as f64 - owner[1] as f64;
    (dx * dx + dy * dy).sqrt()
}

/// 0x4c49e0: danger from a safety value: `-v` when `v < 0`, else 0 (NaN 0).
pub fn danger_of(v: f32) -> f64 {
    if v < 0.0 {
        -(v as f64)
    } else {
        0.0
    }
}

/// Flag reward value (0x4c4780 attack, 0x4c48b0 protect, 0x4c4670 explore):
/// `trunc(prize) / ((min(level, maxHeroLevel) + 5) * min(assigned + 1, 20))`,
/// the divisor an int product; no order -> 0.
pub fn order_reward(order: Option<OrderView>, level: i32, max_hero_level: i32) -> f64 {
    let lc = level.min(max_hero_level);
    let (money, cnt) = match order {
        Some(o) => (m2_sim::num::trunc0(o.prize as f64) as f64, (o.assigned as i64 + 1).min(20)),
        None => (0.0, 1),
    };
    let div = (lc as i64 + 5) * cnt;
    money / div as f64
}

/// `Game::AI::HeroTargetManager` (vt 0x88e330, ctor 0x4c2c20, loader
/// 0x4c13d0 block `allurefactors`), embedded in `HeroBehaviour` at +0x1e4.
/// All `cl_*` default to 1.0.
#[derive(Debug, Clone, PartialEq)]
pub struct HeroTargetManager {
    /// +8 `cl_dist`
    pub cl_dist: f32,
    /// +0xc `cl_danger`
    pub cl_danger: f32,
    /// +0x10 `cl_flag_attack`
    pub cl_flag_attack: f32,
    /// +0x14 `cl_flag_protect`
    pub cl_flag_protect: f32,
    /// +0x18 `cl_flag_explore`
    pub cl_flag_explore: f32,
    /// +0x1c `cl_loot`
    pub cl_loot: f32,
    /// +0x20 `cl_theft`
    pub cl_theft: f32,
    /// +0x24 `cl_building` (loaded, unused [I])
    pub cl_building: f32,
    /// +0x28 `cl_research` (loaded, unused [I])
    pub cl_research: f32,
    /// +0x30 `loot_relations` (class -> multiplier)
    pub loot_relations: Relations,
    /// +0x3c `theft_relations`
    pub theft_relations: Relations,
}

impl Default for HeroTargetManager {
    fn default() -> Self {
        HeroTargetManager {
            cl_dist: 1.0,
            cl_danger: 1.0,
            cl_flag_attack: 1.0,
            cl_flag_protect: 1.0,
            cl_flag_explore: 1.0,
            cl_loot: 1.0,
            cl_theft: 1.0,
            cl_building: 1.0,
            cl_research: 1.0,
            loot_relations: Relations::default(),
            theft_relations: Relations::default(),
        }
    }
}

impl HeroTargetManager {
    /// 0x4c1de0: `-(dist * cl_dist * st(dist2d))`, unrounded.
    pub fn dist_term(&self, g: &HeroAllureFactors, d: f64) -> f64 {
        -((g.dist as f64 * self.cl_dist as f64) * st(d) as f64)
    }

    /// 0x4c1d70: `t = st(danger_1 * st(danger) / level)` (fidiv by the int
    /// level), `u = t - danger_2`, result `-(cl_danger * st(u))` when
    /// `0 < u`, else `-(cl_danger * 0)` (NaN -> 0).
    pub fn danger_term(&self, g: &HeroAllureFactors, level: i32, danger: f64) -> f64 {
        let d = st(danger) as f64;
        let t = st(g.danger_1 as f64 * d / level as f64);
        // 0x4c1db4: `fst` keeps the unrounded difference in ST0 for the
        // `0 < u` test; the multiply reads the stored (rounded) copy.
        let u = t as f64 - g.danger_2 as f64;
        let v = if 0.0 < u { st(u) as f64 } else { 0.0 };
        -(self.cl_danger as f64 * v)
    }

    /// 0x4c1bc0: `v = st(prime cost) * loot * cl_loot / (level + 5)`; when
    /// `v > 0` and there are loot relations, the relation chain (rounded).
    pub fn loot_term(&self, g: &HeroAllureFactors, level: i32, prime_cost: f32, has_class: &dyn Fn(&str) -> bool) -> f64 {
        let v = (prime_cost as f64 * g.loot as f64) * self.cl_loot as f64 / (level as i64 + 5) as f64;
        if !(0.0 < v) || self.loot_relations.is_empty() {
            return v;
        }
        self.loot_relations.chain(v, has_class) as f64
    }

    /// 0x4c1c90: `v = st(loot term) * theft * cl_theft * (has gold ? 1 : 0)`;
    /// when `v > 0` and there are theft relations, the chain over them.
    pub fn theft_term(
        &self,
        g: &HeroAllureFactors,
        level: i32,
        prime_cost: f32,
        has_gold: bool,
        has_class: &dyn Fn(&str) -> bool,
    ) -> f64 {
        let can = if has_gold { 1.0 } else { 0.0 };
        let t0 = st(self.loot_term(g, level, prime_cost, has_class)) as f64;
        let v = ((t0 * g.theft as f64) * self.cl_theft as f64) * can;
        if !(0.0 < v) || self.theft_relations.is_empty() {
            return v;
        }
        self.theft_relations.chain(v, has_class) as f64
    }

    /// 0x4c1280: for a same-kingdom target with `Health`,
    /// `100 - (hp / max) * 100`; else 0.
    pub fn heal_term(same_kingdom: bool, health: Option<(f32, f32)>) -> f64 {
        match (same_kingdom, health) {
            (true, Some((hp, max))) => 100.0 - (hp as f64 / max as f64) * 100.0,
            _ => 0.0,
        }
    }

    /// 0x4c1e10 / 0x4c2050 / 0x4c2290: `st(reward) * flag_X * cl_flag_X *
    /// statue`, statue = m2StatueAllure when the kingdom has one, else 1.
    pub fn flag_term(&self, g: &HeroAllureFactors, s: &Settings, kind: OrderKind, reward: f64, statue: bool) -> f64 {
        let (gf, cl) = match kind {
            OrderKind::Attack => (g.flag_attack, self.cl_flag_attack),
            OrderKind::Protect => (g.flag_protect, self.cl_flag_protect),
            OrderKind::Explore => (g.flag_explore, self.cl_flag_explore),
        };
        let sf = if statue { s.statue_allure as f64 } else { 1.0 };
        ((st(reward) as f64 * gf as f64) * cl as f64) * sf
    }

    /// vt[3] `Evaluate` 0x4c2580: the allure of `cand` for task `kind`.
    pub fn evaluate<W: TargetWorld>(&self, g: &HeroAllureFactors, s: &Settings, w: &W, kind: TaskKind, owner: W::Id, cand: W::Id) -> f64 {
        use TaskKind::*;
        let level = || w.level(owner);
        let d = || dist2d(w.pos2(owner), w.pos2(cand));
        let danger = || st(self.danger_term(g, level(), danger_of(w.safety_at(owner, cand)))) as f64;
        let dist_t = || self.dist_term(g, d());
        let classes = |c: &str| w.has_class(cand, c);
        let quest = |k: OrderKind| {
            let reward = order_reward(w.order(owner, cand, k), level(), s.max_hero_level);
            self.flag_term(g, s, k, reward, w.has_statue(owner))
        };
        match kind {
            AttackQuest | ProtectQuest => {
                let dz = danger();
                let ds = st(dist_t()) as f64;
                let k = if kind == AttackQuest { OrderKind::Attack } else { OrderKind::Protect };
                (quest(k) + ds) + dz
            }
            ExploreQuest => {
                let ds = st(dist_t()) as f64;
                quest(OrderKind::Explore) + ds
            }
            TheftTask => {
                let th = st(self.theft_term(g, level(), w.prime_cost(cand), w.has_gold(cand), &classes)) as f64;
                let dz = danger();
                (dist_t() + dz) + th
            }
            AttackEntityTask | AttackEntityInZoneTask | CollectLootTask => {
                let lt = st(self.loot_term(g, level(), w.prime_cost(cand), &classes)) as f64;
                let dz = danger();
                (dist_t() + dz) + lt
            }
            PayDutyTask | PurchaseTask | UndergoTreatmentTask => {
                let dz = danger();
                dist_t() + dz
            }
            CastingTask => s.casting_task_total_allure as f64,
            BuffEntityTask => {
                let dz = danger();
                dist_t() - dz
            }
            HealEntityTask => {
                let h = st(Self::heal_term(w.same_kingdom(owner, cand), w.health(cand))) as f64;
                let dz = danger();
                (dist_t() + dz) + h
            }
            GoSafetyBuildingTask | GoSafetyBuildingFearTask => dist_t(),
            _ => 0.0,
        }
    }
}

/// `Game::AI::HeroMonsterTargetManager` (vt 0x88e448, ctor 0x4c4410, loader
/// 0x4c3b70): monsters and guards that hunt heroes.
#[derive(Debug, Clone, PartialEq)]
pub struct HeroMonsterTargetManager {
    /// +8 `cl_dist` (default 1)
    pub cl_dist: f32,
    /// +0xc `cl_danger` (default 1)
    pub cl_danger: f32,
    /// +0x14 `relations` (class -> loot multiplier)
    pub relations: Relations,
}

impl Default for HeroMonsterTargetManager {
    fn default() -> Self {
        HeroMonsterTargetManager { cl_dist: 1.0, cl_danger: 1.0, relations: Relations::default() }
    }
}

impl HeroMonsterTargetManager {
    /// Distance part of 0x4c4130: `-(dist * cl_dist * st(dist2d))`.
    pub fn dist_term(&self, g: &HeroMonsterAllureFactors, d: f64) -> f64 {
        -((g.dist as f64 * self.cl_dist as f64) * st(d) as f64)
    }

    /// 0x4c4010: as the hero danger term, with the monster factors.
    pub fn danger_term(&self, g: &HeroMonsterAllureFactors, level: i32, danger: f64) -> f64 {
        let d = st(danger) as f64;
        let t = st(g.danger_1 as f64 * d / level as f64);
        // 0x4c1db4: `fst` keeps the unrounded difference in ST0 for the
        // `0 < u` test; the multiply reads the stored (rounded) copy.
        let u = t as f64 - g.danger_2 as f64;
        let v = if 0.0 < u { st(u) as f64 } else { 0.0 };
        -(self.cl_danger as f64 * v)
    }

    /// 0x4c3f40: `v = st(prime cost) * loot / (level + 5)`; with relations the
    /// chain is applied whatever the sign of `v` (no positivity check here).
    pub fn loot_term(&self, g: &HeroMonsterAllureFactors, level: i32, prime_cost: f32, has_class: &dyn Fn(&str) -> bool) -> f64 {
        let v = (prime_cost as f64 * g.loot as f64) / (level as i64 + 5) as f64;
        if self.relations.is_empty() {
            return v;
        }
        self.relations.chain(v, has_class) as f64
    }

    /// vt[3] 0x4c4130.
    pub fn evaluate<W: TargetWorld>(&self, g: &HeroMonsterAllureFactors, w: &W, kind: TaskKind, owner: W::Id, cand: W::Id) -> f64 {
        use TaskKind::*;
        let level = w.level(owner);
        let classes = |c: &str| w.has_class(cand, c);
        match kind {
            AttackEntityTask | AttackEntityInZoneTask => {
                let lt = st(self.loot_term(g, level, w.prime_cost(cand), &classes)) as f64;
                let dz = st(self.danger_term(g, level, danger_of(w.safety_at(owner, cand)))) as f64;
                (self.dist_term(g, dist2d(w.pos2(owner), w.pos2(cand))) + dz) + lt
            }
            BuffEntityTask => {
                let dz = st(self.danger_term(g, level, danger_of(w.safety_at(owner, cand)))) as f64;
                self.dist_term(g, dist2d(w.pos2(owner), w.pos2(cand))) - dz
            }
            _ => 0.0,
        }
    }
}

/// `Game::AI::PeasantTargetManager` (vt 0x88e07c, ctor 0x4c0800, loader
/// 0x4c0900 key `building`; `dist` is skipped). No shipped def configures
/// one, so the ctor default applies.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PeasantTargetManager {
    /// +8 `building` (default 1.0)
    pub building: f32,
}

impl Default for PeasantTargetManager {
    fn default() -> Self {
        PeasantTargetManager { building: 1.0 }
    }
}

impl PeasantTargetManager {
    /// vt[3] 0x4c0aa0.
    pub fn evaluate<W: TargetWorld>(&self, w: &W, kind: TaskKind, owner: W::Id, cand: W::Id) -> f64 {
        match kind {
            TaskKind::RepairBuildingTask => {
                if w.home_lists(cand, owner) {
                    return 1000.0; // f32 const @0x882d9c
                }
                // 0x4c4de0 / 0x4c4750: missing hit points times `building`.
                let missing = match w.building_hp(cand) {
                    Some((hp, max)) if !(max <= hp) => max as f64 - hp as f64,
                    _ => 0.0,
                };
                missing * self.building as f64
            }
            TaskKind::GoSafetyBuildingTask | TaskKind::GoSafetyBuildingFearTask => -dist2d(w.pos2(owner), w.pos2(cand)),
            _ => 0.0,
        }
    }
}

/// `Game::AI::TaxerTargetManager` (vt 0x88dfc4, ctor 0x4c03f0, loader
/// 0x4c0560 keys `dist`, `taxes`). No shipped def configures one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TaxerTargetManager {
    /// +8 `dist` (default 1)
    pub dist: f32,
    /// +0xc `taxes` (default 1)
    pub taxes: f32,
}

impl Default for TaxerTargetManager {
    fn default() -> Self {
        TaxerTargetManager { dist: 1.0, taxes: 1.0 }
    }
}

impl TaxerTargetManager {
    /// vt[3] 0x4c06c0. The taxes value (0x4c4a80) is 10000 when the target's
    /// Home lists the collector, else the building treasury.
    pub fn evaluate<W: TargetWorld>(&self, w: &W, kind: TaskKind, owner: W::Id, cand: W::Id) -> f64 {
        let d = dist2d(w.pos2(owner), w.pos2(cand));
        match kind {
            TaskKind::PayDutyTask | TaskKind::CollectDutyTask => {
                let taxes = if w.home_lists(cand, owner) { 10000.0 } else { w.treasury(cand) as f64 };
                taxes * self.taxes as f64 + st(d * self.dist as f64 * -1.0) as f64
            }
            TaskKind::GoSafetyBuildingTask | TaskKind::GoSafetyBuildingFearTask => d * self.dist as f64 * -1.0,
            _ => 0.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct W {
        pos: Vec<[f32; 2]>,
        level: i32,
        safety: f32,
        cost: f32,
        classes: Vec<&'static str>,
        gold: bool,
        order: Option<OrderView>,
        statue: bool,
    }

    impl TargetWorld for W {
        type Id = usize;
        fn pos2(&self, e: usize) -> [f32; 2] {
            self.pos[e]
        }
        fn level(&self, _: usize) -> i32 {
            self.level
        }
        fn safety_at(&self, _: usize, _: usize) -> f32 {
            self.safety
        }
        fn prime_cost(&self, _: usize) -> f32 {
            self.cost
        }
        fn has_class(&self, _: usize, c: &str) -> bool {
            self.classes.contains(&c)
        }
        fn has_gold(&self, _: usize) -> bool {
            self.gold
        }
        fn same_kingdom(&self, _: usize, _: usize) -> bool {
            true
        }
        fn health(&self, _: usize) -> Option<(f32, f32)> {
            Some((30.0, 120.0))
        }
        fn order(&self, _: usize, _: usize, _: OrderKind) -> Option<OrderView> {
            self.order
        }
        fn has_statue(&self, _: usize) -> bool {
            self.statue
        }
    }

    fn shipped_globals() -> HeroAllureFactors {
        HeroAllureFactors {
            dist: 0.1,
            loot: 1.0,
            danger_1: 30.0,
            danger_2: 20.0,
            flag_attack: 2.0,
            flag_protect: 1.5,
            flag_explore: 1.0,
            theft: 1.0,
            building: 0.0,
            research: 0.0,
        }
    }

    #[test]
    fn attack_entity_hand_checked() {
        // Beastmaster-like class factors: cl_dist 3, cl_danger 1.
        let tm = HeroTargetManager { cl_dist: 3.0, ..Default::default() };
        let g = shipped_globals();
        let w = W {
            pos: vec![[0.0, 0.0], [3.0, 4.0]],
            level: 2,
            safety: -4.0,
            cost: 70.0,
            classes: vec![],
            gold: false,
            order: None,
            statue: false,
        };
        // dist: D = 5, -(0.1f*3*5); 0.1f = 0.100000001490116...
        let dist = -((0.1f32 as f64 * 3.0) * 5.0);
        // danger: 30*4/2 = 60; 60-20 = 40; -(1*40) = -40.
        // loot: 70*1*1/(2+5) = 10.
        let want = (dist + -40.0) + 10.0;
        let got = tm.evaluate(&g, &Settings::SHIPPED, &w, TaskKind::AttackEntityTask, 0, 1);
        assert_eq!(got, want);
        assert_eq!(st(got), -31.5f32);
        // Safe ground: danger term is 0.
        let w2 = W { safety: 3.0, ..w };
        assert_eq!(tm.evaluate(&g, &Settings::SHIPPED, &w2, TaskKind::PurchaseTask, 0, 1), dist);
    }

    #[test]
    fn attack_quest_with_statue() {
        let tm = HeroTargetManager { cl_dist: 3.0, cl_flag_attack: 1.3, ..Default::default() };
        let g = shipped_globals();
        let w = W {
            pos: vec![[0.0, 0.0], [0.0, 10.0]],
            level: 3,
            safety: 0.0,
            cost: 0.0,
            classes: vec![],
            gold: false,
            order: Some(OrderView { prize: 400.9, assigned: 1 }),
            statue: true,
        };
        // reward = trunc(400.9) / ((3+5) * 2) = 25; st(25) * 2 * 1.3f * 1.5
        let flag = ((25.0 * 2.0) * 1.3f32 as f64) * 1.5;
        let ds = st(-((0.1f32 as f64 * 3.0) * 10.0)) as f64;
        let want = (flag + ds) + 0.0;
        assert_eq!(tm.evaluate(&g, &Settings::SHIPPED, &w, TaskKind::AttackQuest, 0, 1), want);
        // Level cap: level 40 counts as 20.
        assert_eq!(order_reward(Some(OrderView { prize: 500.0, assigned: 30 }), 40, 20), 500.0 / (25.0 * 20.0));
    }

    #[test]
    fn loot_relations_chain_rounds_each_step() {
        let mut tm = HeroTargetManager::default();
        tm.loot_relations.insert("monster", 2.0);
        tm.loot_relations.insert("building", 2.0);
        tm.loot_relations.insert("Monster", 9.0); // duplicate: first kept
        assert_eq!(tm.loot_relations.0, vec![("building".to_string(), 2.0), ("monster".to_string(), 2.0)]);
        let g = HeroAllureFactors::default();
        let has = |c: &str| c == "monster";
        // v = 10/(1+5) = 1.666..., st -> 1.6666666f, * 2 -> 3.3333333f
        let v = tm.loot_term(&g, 1, 10.0, &has);
        assert_eq!(v, st(2.0 * st(10.0 / 6.0) as f64) as f64);
        // Non-positive v skips the chain.
        assert_eq!(tm.loot_term(&g, 1, 0.0, &has), 0.0);
    }

    #[test]
    fn theft_needs_gold() {
        let mut tm = HeroTargetManager::default();
        tm.theft_relations.insert("unit", 7.0);
        let g = HeroAllureFactors::default();
        let has = |c: &str| c == "unit";
        assert_eq!(tm.theft_term(&g, 1, 60.0, false, &has), 0.0);
        assert_eq!(tm.theft_term(&g, 1, 60.0, true, &has), 70.0);
    }

    #[test]
    fn ranking_keeps_gather_order_on_ties() {
        let mut c = vec![(1.0f32, 'a'), (5.0, 'b'), (1.0, 'c'), (5.0, 'd')];
        rank(&mut c);
        assert_eq!(c.iter().map(|x| x.1).collect::<String>(), "bdac");
        assert_eq!(choose_best(&[3.0, 7.0, 7.0, 1.0]), Some(1));
    }

    #[test]
    fn task_ids_round_trip() {
        for k in [TaskKind::AttackQuest, TaskKind::GoSafetyBuildingFearTask, TaskKind::CastingTask] {
            assert_eq!(TaskKind::from_id(k.id()), k);
        }
        assert_eq!(TaskKind::from_id("Nope"), TaskKind::Other);
    }

    #[test]
    fn monster_loot_ignores_sign_check() {
        let mut tm = HeroMonsterTargetManager::default();
        tm.relations.insert("hero", 3.0);
        let g = HeroMonsterAllureFactors { dist: 0.1, loot: 2.0, danger_1: 0.0, danger_2: 0.0 };
        let has = |c: &str| c == "hero";
        assert_eq!(tm.loot_term(&g, 5, 50.0, &has), st(3.0 * st(100.0 / 10.0) as f64) as f64);
    }
}
