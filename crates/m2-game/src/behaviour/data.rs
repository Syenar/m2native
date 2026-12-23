//! Typed views of every `.def` component the behaviour code reads, parsed
//! the way the exe's readers parse them, and a loader over the install.
//!
//! Readers: Behaviour base 0x4b4550, Hero 0x4e6780, HeroMonster (key
//! `heromonstertargetmanager`), Peasant/Taxer (`smart`, target manager),
//! Guard 0x4e84e0, Motivator 0x4f0a60, MotivationModifierExtender 0x4f02c0
//! (HealthReflex 0x4ef830, SMM readers), SleepInGuild 0x513cb0,
//! EmotionsManager 0x4ed9b0, CitizenOptions 0x63ff30/0x63fc10, caravan
//! distance table 0x4e87e0 (`set/caravans.set`).

use super::ids::Motive;
use super::sdl;
use m2_def::EntityDef;
use m2_sdl::{Node, Value};

/// Errors from [`load`].
#[derive(Debug, thiserror::Error)]
pub enum DataError {
    /// A def failed to load.
    #[error("def: {0}")]
    Def(#[from] m2_def::DefError),
    /// A file could not be read.
    #[error("vfs: {0}")]
    Vfs(#[from] m2_vfs::VfsError),
    /// A file did not parse.
    #[error("sdl: {0}")]
    Sdl(#[from] m2_sdl::ParseError),
}

/// The behaviour classes (`Behaviour.<Class>` components) with their class vtable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum BehaviourClass {
    /// `HeroBehaviour`, vt 0x890c6c, 0x244 bytes.
    Hero,
    /// `HeroMonsterBehaviour`, vt 0x890ae4.
    HeroMonster,
    /// `PeasantBehaviour`, vt 0x890994, 0xb4 bytes.
    Peasant,
    /// `TaxerBehaviour`, vt 0x8906d4, 0xa8 bytes.
    Taxer,
    /// `GuardBehaviour`, vt 0x890e94, 0x90 bytes.
    Guard,
    /// `GuardTowerBehaviour`, vt 0x890da4, 0x94 bytes.
    GuardTower,
    /// `CaravanBehaviour`, vt 0x890fac, 0x90 bytes.
    Caravan,
    /// `SecurityGuardMonsterBehaviour`, vt 0x890884, 0x90 bytes.
    SecurityGuardMonster,
}

impl BehaviourClass {
    /// Every class.
    pub const ALL: [BehaviourClass; 8] = [
        BehaviourClass::Hero,
        BehaviourClass::HeroMonster,
        BehaviourClass::Peasant,
        BehaviourClass::Taxer,
        BehaviourClass::Guard,
        BehaviourClass::GuardTower,
        BehaviourClass::Caravan,
        BehaviourClass::SecurityGuardMonster,
    ];
    /// Component name in a `.def`.
    pub fn component(self) -> &'static str {
        match self {
            BehaviourClass::Hero => "Behaviour.HeroBehaviour",
            BehaviourClass::HeroMonster => "Behaviour.HeroMonsterBehaviour",
            BehaviourClass::Peasant => "Behaviour.PeasantBehaviour",
            BehaviourClass::Taxer => "Behaviour.TaxerBehaviour",
            BehaviourClass::Guard => "Behaviour.GuardBehaviour",
            BehaviourClass::GuardTower => "Behaviour.GuardTowerBehaviour",
            BehaviourClass::Caravan => "Behaviour.CaravanBehaviour",
            BehaviourClass::SecurityGuardMonster => "Behaviour.SecurityGuardMonsterBehaviour",
        }
    }
    /// Class from a component name (case-insensitive).
    pub fn from_component(name: &str) -> Option<Self> {
        BehaviourClass::ALL.iter().copied().find(|c| c.component().eq_ignore_ascii_case(name))
    }
    /// The class's extender vtable.
    pub fn vtable(self) -> u32 {
        match self {
            BehaviourClass::Hero => 0x890c6c,
            BehaviourClass::HeroMonster => 0x890ae4,
            BehaviourClass::Peasant => 0x890994,
            BehaviourClass::Taxer => 0x8906d4,
            BehaviourClass::Guard => 0x890e94,
            BehaviourClass::GuardTower => 0x890da4,
            BehaviourClass::Caravan => 0x890fac,
            BehaviourClass::SecurityGuardMonster => 0x890884,
        }
    }
    /// The reader key of the class's target manager block, if it has one.
    pub fn target_manager_key(self) -> Option<&'static str> {
        match self {
            BehaviourClass::Hero => Some("herotargetmanager"),
            BehaviourClass::HeroMonster => Some("heromonstertargetmanager"),
            BehaviourClass::Peasant => Some("peasanttargetmanager"),
            BehaviourClass::Taxer => Some("taxertargetmanager"),
            _ => None,
        }
    }
}

/// A `Behaviour.*` component (base reader 0x4b4550 plus the class reader).
#[derive(Debug, Clone, PartialEq)]
pub struct BehaviourDef {
    /// Which class.
    pub class: BehaviourClass,
    /// `{use_speed_elixir}`: presence sets +0x36 (base reader).
    pub use_speed_elixir: bool,
    /// `{is_dummy b}` (+0x32): a dummy guard never reacts (0x4e8280).
    pub is_dummy: bool,
    /// `{lock n}` (+0x2c).
    pub lock: i64,
    /// Hero `{crazy_factor f}` (+0x230; default -1.0).
    pub crazy_factor: Option<f32>,
    /// Hero `{party_id n}` (+0x228).
    pub party_id: Option<i64>,
    /// Hero `{party_rank n}` (+0x22c).
    pub party_rank: Option<i64>,
    /// Peasant/Taxer `{smart}`: presence clears `not_smart` (+0xa4); only a
    /// smart citizen reacts to attackers.
    pub smart: bool,
    /// The class's target manager block, raw (targets scope).
    pub target_manager: Option<Node>,
    /// Hero `PurchaseManager` block, raw (economy scope).
    pub purchase_manager: Option<Node>,
    /// Children no reader of this class handles (should be empty in shipped data).
    pub unknown: Vec<String>,
}

/// Keys the base reader accepts or skips; save-only keys are listed so a
/// def that sets them is not flagged.
const BASE_KEYS: &[&str] = &[
    "order", "lock", "is_lock", "is_start", "isstart", "is_force", "is_dummy", "is_attack_mode", "is_safety_mode",
    "is_lock_safety_mode", "use_speed_elixir", "safety_timer", "updatetimer", "current_task", "new_strategy",
    "current_strategy", "fighter", "attack_target", "is_timid", "path_name", "buypotions", "currentmotive",
    "motivationinfluence",
];

fn bool_of(n: &Node, name: &str) -> Option<bool> {
    sdl::child(n, name).map(|c| match c.value(0) {
        Some(Value::Int(v)) => *v != 0,
        Some(Value::Float(f)) => *f != 0.0,
        Some(Value::Word(w)) | Some(Value::Str(w)) => w.eq_ignore_ascii_case("true") || w == "1",
        None => true,
    })
}

impl BehaviourDef {
    /// Parse a `Behaviour.*` node.
    pub fn parse(node: &Node) -> Option<Self> {
        let class = BehaviourClass::from_component(&node.name)?;
        let mut d = BehaviourDef {
            class,
            use_speed_elixir: sdl::flag(node, "use_speed_elixir"),
            is_dummy: bool_of(node, "is_dummy").unwrap_or(false),
            lock: sdl::i64_of(node, "lock").unwrap_or(0),
            crazy_factor: None,
            party_id: None,
            party_rank: None,
            smart: false,
            target_manager: None,
            purchase_manager: None,
            unknown: Vec::new(),
        };
        let tm = class.target_manager_key();
        for c in node.children() {
            let k = c.name.to_ascii_lowercase();
            if BASE_KEYS.contains(&k.as_str()) {
                continue;
            }
            match (class, k.as_str()) {
                (BehaviourClass::Hero, "crazy_factor") => d.crazy_factor = sdl::f32_at(c, 0),
                (BehaviourClass::Hero, "party_id") => d.party_id = sdl::i64_at(c, 0),
                (BehaviourClass::Hero, "party_rank") => d.party_rank = sdl::i64_at(c, 0),
                (BehaviourClass::Hero, "purchasemanager") => d.purchase_manager = Some(c.clone()),
                (BehaviourClass::Peasant | BehaviourClass::Taxer, "smart") => d.smart = true,
                (BehaviourClass::Guard, "secperiod" | "timernewguardpoint") => {}
                _ if Some(k.as_str()) == tm => d.target_manager = Some(c.clone()),
                _ => d.unknown.push(c.name.clone()),
            }
        }
        Some(d)
    }
}

/// `ValueBounds<float>` as saved under `source_motives` (vt 0x8859f8).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ValueBoundsDef {
    /// `Value` (+4).
    pub value: Option<f32>,
    /// `UseMin` (+0x10).
    pub use_min: Option<bool>,
    /// `Min` (+8).
    pub min: Option<f32>,
    /// `UseMax` (+0x11).
    pub use_max: Option<bool>,
    /// `Max` (+0xc).
    pub max: Option<f32>,
}

/// A `Motivator` component (reader 0x4f0a60). Arrays are indexed by
/// [`Motive::index`]. `Motives` (designer template form) is not a reader
/// key and is ignored by the exe; it is kept in `unknown`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MotivatorDef {
    /// `current_motive`.
    pub current: Option<Motive>,
    /// `previous_motive`.
    pub previous: Option<Motive>,
    /// `max_tasks {work n} {relaxation n}` (+0x20).
    pub max_tasks: [Option<i64>; 2],
    /// `task_counters` (+0x28).
    pub task_counters: [Option<i64>; 2],
    /// `source_motives` (+0x30).
    pub source: [Option<ValueBoundsDef>; 2],
    /// `update_motives {work} {relaxation}`: motives whose refresh flag is set (+0x58).
    pub update: Option<[bool; 2]>,
    /// `change_factors` (+0x5c).
    pub change_factors: [Option<f32>; 2],
    /// Motive names no reader accepts ("safety" is skipped by the exe too).
    pub unknown_motives: Vec<String>,
    /// Unknown keys.
    pub unknown: Vec<String>,
}

impl MotivatorDef {
    /// Parse a `Motivator` node.
    pub fn parse(node: &Node) -> Self {
        let mut d = MotivatorDef::default();
        let motive = |name: &str, d: &mut MotivatorDef| -> Option<usize> {
            match Motive::from_name(&name.to_ascii_lowercase()) {
                Some(m) => Some(m.index()),
                None => {
                    d.unknown_motives.push(name.to_string());
                    None
                }
            }
        };
        for c in node.children() {
            match c.name.to_ascii_lowercase().as_str() {
                "current_motive" => d.current = sdl::str_at(c, 0).and_then(|s| Motive::from_name(&s)),
                "previous_motive" => d.previous = sdl::str_at(c, 0).and_then(|s| Motive::from_name(&s)),
                "max_tasks" => {
                    for m in c.children() {
                        if let Some(i) = motive(&m.name, &mut d) {
                            d.max_tasks[i] = sdl::i64_at(m, 0);
                        }
                    }
                }
                "task_counters" => {
                    for m in c.children() {
                        if let Some(i) = motive(&m.name, &mut d) {
                            d.task_counters[i] = sdl::i64_at(m, 0);
                        }
                    }
                }
                "source_motives" => {
                    for m in c.children() {
                        if let Some(i) = motive(&m.name, &mut d) {
                            d.source[i] = Some(ValueBoundsDef {
                                value: sdl::f32_of(m, "value"),
                                use_min: bool_of(m, "usemin"),
                                min: sdl::f32_of(m, "min"),
                                use_max: bool_of(m, "usemax"),
                                max: sdl::f32_of(m, "max"),
                            });
                        }
                    }
                }
                "update_motives" => {
                    let mut u = [false; 2];
                    for m in c.children() {
                        if let Some(i) = motive(&m.name, &mut d) {
                            u[i] = true;
                        }
                    }
                    d.update = Some(u);
                }
                "change_factors" => {
                    for m in c.children() {
                        if let Some(i) = motive(&m.name, &mut d) {
                            d.change_factors[i] = sdl::f32_at(m, 0);
                        }
                    }
                }
                _ => d.unknown.push(c.name.clone()),
            }
        }
        d.unknown_motives.retain(|m| !m.eq_ignore_ascii_case("safety"));
        d
    }
}

/// One motivation modifier, by its class name in `MotivationModifiers`
/// (factory map 0xac5074).
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq)]
pub enum ModifierDef {
    /// `HealthReflex {health_percent p}` (factory 0x4efcd0; +0x14). The ctor
    /// leaves the field unset, so a block without the key is undefined [U].
    HealthReflex {
        /// Enter safety at or below this health percent.
        health_percent: Option<f32>,
    },
    /// `SafetyReflex` (factory 0x4ee950): no keys.
    SafetyReflex,
    /// `SafetyMotivationModifier_Health` (factory 0x4ef660): coefficients default 1.0.
    SafetyHealth {
        /// `FallDownCoefficient` (+0x14).
        fall_down: f32,
        /// `RiseCoefficient` (+0x18).
        rise: f32,
    },
    /// `SafetyMotivationModifier_SafetyField` (factory 0x4eefa0).
    SafetyField {
        /// `FallDownCoefficient` (+0x14).
        fall_down: f32,
        /// `RiseCoefficient` (+0x18).
        rise: f32,
    },
}

impl ModifierDef {
    /// Factory class name.
    pub fn class_name(&self) -> &'static str {
        match self {
            ModifierDef::HealthReflex { .. } => "HealthReflex",
            ModifierDef::SafetyReflex => "SafetyReflex",
            ModifierDef::SafetyHealth { .. } => "SafetyMotivationModifier_Health",
            ModifierDef::SafetyField { .. } => "SafetyMotivationModifier_SafetyField",
        }
    }

    fn new(class: &str) -> Option<Self> {
        match class {
            "HealthReflex" => Some(ModifierDef::HealthReflex { health_percent: None }),
            "SafetyReflex" => Some(ModifierDef::SafetyReflex),
            "SafetyMotivationModifier_Health" => Some(ModifierDef::SafetyHealth { fall_down: 1.0, rise: 1.0 }),
            "SafetyMotivationModifier_SafetyField" => Some(ModifierDef::SafetyField { fall_down: 1.0, rise: 1.0 }),
            _ => None,
        }
    }

    fn load(&mut self, n: &Node) {
        match self {
            ModifierDef::HealthReflex { health_percent } => {
                if let Some(v) = sdl::f32_of(n, "health_percent") {
                    *health_percent = Some(v);
                }
            }
            ModifierDef::SafetyReflex => {}
            ModifierDef::SafetyHealth { fall_down, rise } | ModifierDef::SafetyField { fall_down, rise } => {
                if let Some(v) = sdl::f32_of(n, "falldowncoefficient") {
                    *fall_down = v;
                }
                if let Some(v) = sdl::f32_of(n, "risecoefficient") {
                    *rise = v;
                }
            }
        }
    }
}

/// A `MotivationModifier` component (MotivationModifierExtender, reader 0x4f02c0).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MotivationModifierDef {
    /// `isentitydie` (+0x18), a save key.
    pub is_entity_die: Option<bool>,
    /// Modifiers in creation order. A class named twice loads into the
    /// same object (the reader reuses a modifier of that name).
    pub modifiers: Vec<ModifierDef>,
    /// Class names the factory does not know: the exe throws
    /// `EClassNotFound` (0x4ee1b0) for these, e.g. `General_BehaviourInfluence`.
    pub unknown_classes: Vec<String>,
}

impl MotivationModifierDef {
    /// Parse a `MotivationModifier` node.
    pub fn parse(node: &Node) -> Self {
        let mut d = MotivationModifierDef { is_entity_die: bool_of(node, "isentitydie"), ..Default::default() };
        for list in sdl::children(node, "motivationmodifiers") {
            for m in list.children() {
                if let Some(existing) = d.modifiers.iter_mut().find(|x| x.class_name() == m.name) {
                    existing.load(m);
                } else if let Some(mut x) = ModifierDef::new(&m.name) {
                    x.load(m);
                    d.modifiers.push(x);
                } else {
                    d.unknown_classes.push(m.name.clone());
                }
            }
        }
        d
    }

    /// The `HealthReflex` threshold, if the component has one.
    pub fn health_reflex(&self) -> Option<Option<f32>> {
        self.modifiers.iter().find_map(|m| match m {
            ModifierDef::HealthReflex { health_percent } => Some(*health_percent),
            _ => None,
        })
    }

    /// True when a `SafetyReflex` is present.
    pub fn has_safety_reflex(&self) -> bool {
        self.modifiers.iter().any(|m| matches!(m, ModifierDef::SafetyReflex))
    }
}

/// `.sleep_in_guild {time t}` (Create 0x514c10, reader 0x513cb0; +8).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SleepInGuildDef {
    /// Seconds a hero rests in its guild (default 1.0 when the key is absent).
    pub time: f32,
}

impl SleepInGuildDef {
    /// Parse the property node.
    pub fn parse(node: &Node) -> Self {
        SleepInGuildDef { time: sdl::f32_of(node, "time").unwrap_or(super::settings::SLEEP_IN_GUILD_DEFAULT) }
    }
}

/// `.emotiocons` [sic] (EmotionsManager, reader 0x4ed9b0): `{emotion name}`
/// entries; cosmetic. Every shipped block is empty.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct EmotionsDef {
    /// Emotion tags in file order.
    pub emotions: Vec<String>,
}

impl EmotionsDef {
    /// Parse the property node.
    pub fn parse(node: &Node) -> Self {
        EmotionsDef { emotions: sdl::children(node, "emotion").filter_map(|c| sdl::str_at(c, 0)).collect() }
    }
}

/// One `citizen_info` of `.citizen_options` (reader 0x63fc10): the castle
/// and market panels' citizen buttons (UI data).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CitizenInfo {
    /// `icon`.
    pub icon: String,
    /// `localize`.
    pub localize: String,
    /// `hide_for_enemies`.
    pub hide_for_enemies: bool,
    /// `entityes` [sic]: entity type names, duplicates dropped.
    pub entities: Vec<String>,
}

/// `.citizen_options` (Create 0x641990, reader 0x63ff30): blocks other than
/// `citizen_info` are skipped.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CitizenOptionsDef {
    /// The entries in file order.
    pub infos: Vec<CitizenInfo>,
}

impl CitizenOptionsDef {
    /// Parse the property node.
    pub fn parse(node: &Node) -> Self {
        let infos = sdl::children(node, "citizen_info")
            .map(|c| {
                let mut entities: Vec<String> = Vec::new();
                for e in sdl::children(c, "entityes").flat_map(|l| l.children()) {
                    if !entities.contains(&e.name) {
                        entities.push(e.name.clone());
                    }
                }
                CitizenInfo {
                    icon: sdl::str_of(c, "icon").unwrap_or_default(),
                    localize: sdl::str_of(c, "localize").unwrap_or_default(),
                    hide_for_enemies: bool_of(c, "hide_for_enemies").unwrap_or(false),
                    entities,
                }
            })
            .collect();
        CitizenOptionsDef { infos }
    }
}

/// One row of `set/caravans.set` (reader 0x4e87e0, entries of 0xc bytes):
/// a caravan that arrives from less than `dist` gets `money`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CaravanIncome {
    /// Distance bound (+8, read first).
    pub dist: i32,
    /// Money (+4, read second).
    pub money: i32,
}

/// Parse `set/caravans.set`: integer pairs (dist, money) in file order.
pub fn parse_caravans(data: &[u8]) -> Result<Vec<CaravanIncome>, m2_sdl::ParseError> {
    let doc = m2_sdl::parse(data)?;
    let mut nums: Vec<i64> = Vec::new();
    fn walk(n: &Node, nums: &mut Vec<i64>) {
        if let Ok(v) = n.name.trim().parse::<i64>() {
            nums.push(v);
        }
        for v in n.values() {
            if let Some(i) = v.as_i64() {
                nums.push(i);
            }
        }
        for c in n.children() {
            walk(c, nums);
        }
    }
    for n in doc.nodes() {
        walk(n, &mut nums);
    }
    Ok(nums.chunks_exact(2).map(|p| CaravanIncome { dist: p[0] as i32, money: p[1] as i32 }).collect())
}

/// Caravan arrival income (0x4e8d70): the money of the first row whose
/// bound exceeds the distance, as f32; 0 beyond the last row or when no
/// market/castle was found. `dist` is the f32 planar distance from the
/// caravan to the chosen building.
pub fn caravan_income(table: &[CaravanIncome], dist: f32) -> f32 {
    table.iter().find(|r| (dist as f64) < r.dist as f64).map_or(0.0, |r| r.money as f32)
}

/// Everything behaviour-related one entity def carries.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct EntityBehaviour {
    /// Def type name (file stem).
    pub def: String,
    /// The `Behaviour.*` component.
    pub behaviour: Option<BehaviourDef>,
    /// `Motivator`.
    pub motivator: Option<MotivatorDef>,
    /// `MotivationModifier`.
    pub modifiers: Option<MotivationModifierDef>,
    /// `.sleep_in_guild`.
    pub sleep_in_guild: Option<SleepInGuildDef>,
    /// `.emotiocons`.
    pub emotions: Option<EmotionsDef>,
    /// `.citizen_options`.
    pub citizen_options: Option<CitizenOptionsDef>,
    /// How many `Behaviour.*` components the def has (the exe uses the first).
    pub behaviour_count: usize,
}

impl EntityBehaviour {
    /// Collect the components from a def; `None` when it has none of them.
    pub fn from_def(def: &EntityDef) -> Option<Self> {
        let mut e = EntityBehaviour { def: def.name.clone(), ..Default::default() };
        let mut any = false;
        for n in &def.nodes {
            if let Some(b) = BehaviourDef::parse(n) {
                e.behaviour_count += 1;
                if e.behaviour.is_none() {
                    e.behaviour = Some(b);
                }
                any = true;
                continue;
            }
            match n.name.to_ascii_lowercase().as_str() {
                "motivator" if e.motivator.is_none() => e.motivator = Some(MotivatorDef::parse(n)),
                "motivationmodifier" if e.modifiers.is_none() => e.modifiers = Some(MotivationModifierDef::parse(n)),
                ".sleep_in_guild" => e.sleep_in_guild = Some(SleepInGuildDef::parse(n)),
                ".emotiocons" => e.emotions = Some(EmotionsDef::parse(n)),
                ".citizen_options" => e.citizen_options = Some(CitizenOptionsDef::parse(n)),
                _ => continue,
            }
            any = true;
        }
        any.then_some(e)
    }
}

/// All behaviour data of an install.
#[derive(Debug, Clone, Default)]
pub struct BehaviourData {
    /// Defs with at least one behaviour component, in load order.
    pub entities: Vec<EntityBehaviour>,
    /// `set/caravans.set`.
    pub caravan_income: Vec<CaravanIncome>,
}

impl BehaviourData {
    /// From already loaded defs (no caravan table).
    pub fn from_defs(defs: &[EntityDef]) -> Self {
        BehaviourData { entities: defs.iter().filter_map(EntityBehaviour::from_def).collect(), caravan_income: Vec::new() }
    }
    /// By def type name.
    pub fn get(&self, def: &str) -> Option<&EntityBehaviour> {
        self.entities.iter().find(|e| e.def.eq_ignore_ascii_case(def))
    }
}

/// Load every def of the install and `set/caravans.set`.
pub fn load(vfs: &m2_vfs::Vfs) -> Result<BehaviourData, DataError> {
    let report = m2_def::load_all(vfs)?;
    let mut d = BehaviourData::from_defs(&report.defs);
    d.caravan_income = parse_caravans(&vfs.read("set/caravans.set")?)?;
    Ok(d)
}

/// The designer templates under `properties/units/behaviour/` that no
/// shipped def includes and the exe never names. Parsed here only to
/// document them: `hero_default.inc` uses `General_BehaviourInfluence`
/// (unknown to the exe) and a `MotivationInfluence` matrix the base reader
/// skips.
pub const TEMPLATES: [&str; 5] = [
    "properties/units/behaviour/hero_default.inc",
    "properties/units/behaviour/hero_monster_default.inc",
    "properties/units/behaviour/peasant_default.inc",
    "properties/units/behaviour/guard_default.inc",
    "properties/units/behaviour/guard_monster_default.inc",
];

/// A parsed template: its behaviour components plus the raw
/// `MotivationInfluence` matrix as (row, column, value).
#[derive(Debug, Clone, Default)]
pub struct Template {
    /// The components found.
    pub entity: EntityBehaviour,
    /// `MotivationInfluence` cells.
    pub influence: Vec<(String, String, f32)>,
}

/// Parse a template file's top-level component nodes.
pub fn parse_template(name: &str, data: &[u8]) -> Result<Template, m2_sdl::ParseError> {
    let doc = m2_sdl::parse(data)?;
    let nodes: Vec<Node> = doc.nodes().cloned().collect();
    let def = EntityDef {
        name: name.to_string(),
        path: name.to_string(),
        nodes: nodes.clone(),
        classes: Vec::new(),
        mover: None,
        rpg: None,
    };
    let entity = EntityBehaviour::from_def(&def).unwrap_or_default();
    let mut influence = Vec::new();
    for n in &nodes {
        for mi in n.children().filter(|c| c.name.eq_ignore_ascii_case("motivationinfluence")) {
            collect_matrix(mi, &mut influence);
        }
    }
    Ok(Template { entity, influence })
}

fn collect_matrix(mi: &Node, out: &mut Vec<(String, String, f32)>) {
    for row in mi.children() {
        // Row forms seen: {work {work 0.2} ...} and {work work 0.2 safety 0 ...}.
        for (col, v) in sdl::pairs(row) {
            out.push((row.name.clone(), col, v));
        }
        for cell in row.children() {
            if let Some(v) = sdl::f32_at(cell, 0) {
                out.push((row.name.clone(), cell.name.clone(), v));
            }
            for (col, v) in sdl::pairs(cell) {
                if !out.iter().any(|(r, c, _)| r == &cell.name && c == &col) && Motive::from_name(&cell.name).is_some() {
                    out.push((cell.name.clone(), col, v));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(src: &str) -> Node {
        m2_sdl::parse(src.as_bytes()).unwrap().nodes().next().unwrap().clone()
    }

    #[test]
    fn behaviour_nodes() {
        let h = BehaviourDef::parse(&node(r#"{"Behaviour.HeroBehaviour" {crazy_factor 0.2} {use_speed_elixir} {HeroTargetManager {AllureFactors {cl_dist 3}}} {PurchaseManager {TypeNecessity armour high}}}"#)).unwrap();
        assert_eq!(h.class, BehaviourClass::Hero);
        assert_eq!(h.crazy_factor, Some(0.2));
        assert!(h.use_speed_elixir && h.target_manager.is_some() && h.purchase_manager.is_some());
        assert!(h.unknown.is_empty());
        let p = BehaviourDef::parse(&node(r#"{"Behaviour.PeasantBehaviour" {smart}}"#)).unwrap();
        assert!(p.smart);
        let g = BehaviourDef::parse(&node(r#"{"Behaviour.GuardBehaviour" {secperiod 3} {bogus}}"#)).unwrap();
        assert_eq!(g.unknown, vec!["bogus".to_string()]);
    }

    #[test]
    fn motivator_node() {
        let m = MotivatorDef::parse(&node("{Motivator {max_tasks {work 12} {relaxation 3}} {change_factors {work 0.5}} {source_motives {safety {Value 3}}}}"));
        assert_eq!(m.max_tasks, [Some(12), Some(3)]);
        assert_eq!(m.change_factors, [Some(0.5), None]);
        assert!(m.unknown_motives.is_empty());
    }

    #[test]
    fn modifiers_node() {
        let m = MotivationModifierDef::parse(&node(
            "{MotivationModifier {MotivationModifiers {HealthReflex {health_percent 20}} {SafetyReflex} {General_BehaviourInfluence} {SafetyMotivationModifier_SafetyField {FallDownCoefficient 0.5} {RiseCoefficient 2.0}}}}",
        ));
        assert_eq!(m.health_reflex(), Some(Some(20.0)));
        assert!(m.has_safety_reflex());
        assert_eq!(m.unknown_classes, vec!["General_BehaviourInfluence".to_string()]);
        assert_eq!(m.modifiers[2], ModifierDef::SafetyField { fall_down: 0.5, rise: 2.0 });
    }

    #[test]
    fn caravan_table() {
        let t = parse_caravans(b"{\n 25 200\n 50 300\n 75 400\n}").unwrap();
        assert_eq!(t.len(), 3);
        assert_eq!(caravan_income(&t, 24.9), 200.0);
        assert_eq!(caravan_income(&t, 25.0), 300.0);
        assert_eq!(caravan_income(&t, 80.0), 0.0);
    }

    #[test]
    fn citizen_options() {
        let c = CitizenOptionsDef::parse(&node(r##"{".citizen_options" {citizen_info {icon "IMG_a"} {localize "#a"} {hide_for_enemies 1} {entityes {x} {y} {x}}} {other}}"##));
        assert_eq!(c.infos.len(), 1);
        assert_eq!(c.infos[0].entities, vec!["x".to_string(), "y".to_string()]);
        assert!(c.infos[0].hide_for_enemies);
    }

    fn install() -> Option<m2_vfs::Vfs> {
        let path = std::env::var("M2_GAME").unwrap_or_else(|_| "D:/SteamLibrary/steamapps/common/Majesty 2 Collection".into());
        match m2_vfs::Vfs::mount_install(std::path::Path::new(&path), m2_vfs::Edition::Expansion(3)) {
            Ok(v) => Some(v),
            Err(e) => {
                eprintln!("install not found ({e}); skipping");
                None
            }
        }
    }

    #[test]
    fn install_every_behaviour_component() {
        let Some(vfs) = install() else { return };
        let report = m2_def::load_all(&vfs).unwrap();
        let data = BehaviourData::from_defs(&report.defs);
        let count = |c: BehaviourClass| data.entities.iter().filter(|e| e.behaviour.as_ref().map(|b| b.class) == Some(c)).count();
        assert_eq!(count(BehaviourClass::Hero), 31);
        assert_eq!(count(BehaviourClass::HeroMonster), 79);
        assert_eq!(count(BehaviourClass::Peasant), 5);
        assert_eq!(count(BehaviourClass::Taxer), 2);
        assert_eq!(count(BehaviourClass::Guard), 3);
        assert_eq!(count(BehaviourClass::GuardTower), 12);
        assert_eq!(count(BehaviourClass::Caravan), 5);
        assert_eq!(count(BehaviourClass::SecurityGuardMonster), 0);
        assert!(data.entities.iter().all(|e| e.behaviour_count <= 1));
        let n = |f: fn(&EntityBehaviour) -> bool| data.entities.iter().filter(|e| f(e)).count();
        assert_eq!(n(|e| e.motivator.is_some()), 40);
        assert_eq!(n(|e| e.modifiers.is_some()), 38);
        assert_eq!(n(|e| e.emotions.is_some()), 33);
        assert_eq!(n(|e| e.sleep_in_guild.is_some()), 31);
        assert_eq!(n(|e| e.citizen_options.is_some()), 4);

        // Nothing the exe would reject or ignore.
        for e in &data.entities {
            if let Some(b) = &e.behaviour {
                assert!(b.unknown.is_empty(), "{}: {:?}", e.def, b.unknown);
                assert_eq!(b.target_manager.is_some(), matches!(b.class, BehaviourClass::Hero | BehaviourClass::HeroMonster) && b.target_manager.is_some());
            }
            if let Some(m) = &e.motivator {
                assert!(m.unknown_motives.is_empty() && m.unknown.is_empty(), "{}: {:?} {:?}", e.def, m.unknown_motives, m.unknown);
            }
            if let Some(m) = &e.modifiers {
                assert!(m.unknown_classes.is_empty(), "{}: {:?}", e.def, m.unknown_classes);
                assert!(m.modifiers.iter().all(|x| matches!(x, ModifierDef::HealthReflex { health_percent: Some(_) } | ModifierDef::SafetyReflex)), "{}", e.def);
            }
            if let Some(em) = &e.emotions {
                assert!(em.emotions.is_empty());
            }
        }

        // HealthReflex threshold / SafetyReflex histogram over the 38 components.
        let mut hist: std::collections::BTreeMap<(i64, bool), usize> = Default::default();
        for m in data.entities.iter().filter_map(|e| e.modifiers.as_ref()) {
            let hp = m.health_reflex().flatten().map_or(-1, |v| v as i64);
            *hist.entry((hp, m.has_safety_reflex())).or_default() += 1;
        }
        let want: Vec<((i64, bool), usize)> = vec![
            ((0, false), 3), ((5, true), 3), ((10, true), 4), ((15, true), 1), ((20, false), 3), ((20, true), 18),
            ((30, true), 1), ((35, true), 2), ((50, true), 2), ((70, false), 1),
        ];
        assert_eq!(hist.into_iter().collect::<Vec<_>>(), want);

        // Known values.
        let bm = data.get("hero_beastmaster").unwrap();
        assert_eq!(bm.motivator.as_ref().unwrap().max_tasks, [Some(12), Some(3)]);
        assert_eq!(bm.modifiers.as_ref().unwrap().health_reflex(), Some(Some(20.0)));
        assert_eq!(bm.sleep_in_guild.unwrap().time, 7.0);
        assert_eq!(data.get("hero_darkpriest").unwrap().behaviour.as_ref().unwrap().crazy_factor, Some(0.2));
        assert_eq!(data.get("taxer").unwrap().modifiers.as_ref().unwrap().health_reflex(), Some(Some(70.0)));
        let gn = data.get("gnomes").unwrap();
        assert!(gn.behaviour.as_ref().unwrap().smart);
        assert_eq!(gn.motivator.as_ref().unwrap().max_tasks, [Some(-1), Some(-1)]);
        assert_eq!(gn.modifiers.as_ref().unwrap().health_reflex(), Some(Some(0.0)));
        assert!(!data.get("peasant_female").unwrap().behaviour.as_ref().unwrap().smart);
        let speed: Vec<&str> = data.entities.iter().filter(|e| e.behaviour.as_ref().is_some_and(|b| b.use_speed_elixir)).map(|e| e.def.as_str()).collect();
        let crazy: Vec<(&str, f32)> = data.entities.iter().filter_map(|e| Some((e.def.as_str(), e.behaviour.as_ref()?.crazy_factor?))).collect();
        eprintln!("use_speed_elixir: {speed:?}\ncrazy_factor: {crazy:?}");
        assert_eq!(speed, ["hero_mage", "hero_rogue", "hero_warrior", "mks_hero_goblin_spear", "mks_hero_lich", "mks_hero_ratman", "mks_hero_ratman_paladin"]);
        assert_eq!(crazy.len(), 6);
        assert!(crazy.iter().all(|(_, f)| *f == 0.2));
        assert!(crazy.iter().any(|(d, _)| *d == "hero_paladin"));
        // Every hero, and only heroes, carry .sleep_in_guild.
        let heroes_with_sleep = data.entities.iter().filter(|e| e.sleep_in_guild.is_some()).filter(|e| e.behaviour.as_ref().map(|b| b.class) == Some(BehaviourClass::Hero)).count();
        assert_eq!(heroes_with_sleep, 31);

        // Market panels.
        let market = data.get("market").unwrap().citizen_options.as_ref().unwrap();
        assert_eq!(market.infos.len(), 1);
        assert!(market.infos[0].hide_for_enemies);
        assert_eq!(market.infos[0].entities, vec!["caravan".to_string(), "mks_caravan".to_string()]);
        assert_eq!(data.get("castle").unwrap().citizen_options.as_ref().unwrap().infos.len(), 3);

        // Caravan income table.
        let t = parse_caravans(&vfs.read("set/caravans.set").unwrap()).unwrap();
        assert_eq!(t.len(), 20);
        assert_eq!(t[0], CaravanIncome { dist: 25, money: 200 });
        assert_eq!(t[19], CaravanIncome { dist: 500, money: 2100 });
        assert_eq!(caravan_income(&t, 130.0), 700.0);
        assert_eq!(caravan_income(&t, 500.0), 0.0);
    }

    #[test]
    fn install_templates() {
        let Some(vfs) = install() else { return };
        let mut unknown = Vec::new();
        for t in TEMPLATES {
            let data = vfs.read(t).unwrap();
            let p = parse_template(t, &data).unwrap();
            if let Some(m) = &p.entity.modifiers {
                unknown.extend(m.unknown_classes.iter().cloned());
            }
            if t.ends_with("hero_default.inc") {
                assert_eq!(p.entity.behaviour.as_ref().unwrap().class, BehaviourClass::Hero);
                eprintln!("hero_default MotivationInfluence: {:?}", p.influence);
                assert!(p.influence.iter().any(|(r, c, v)| r == "work" && c == "relaxation" && *v == -1.0));
                let m = p.entity.modifiers.as_ref().unwrap();
                assert!(m.modifiers.contains(&ModifierDef::SafetyHealth { fall_down: 0.8, rise: 1.0 }));
                assert!(m.modifiers.contains(&ModifierDef::SafetyField { fall_down: 0.5, rise: 2.0 }));
            }
            if t.ends_with("guard_monster_default.inc") {
                assert_eq!(p.entity.behaviour.as_ref().unwrap().class, BehaviourClass::SecurityGuardMonster);
            }
        }
        assert_eq!(unknown, vec!["General_BehaviourInfluence".to_string()]);
        // No shipped def includes the templates.
        let report = m2_def::load_all(&vfs).unwrap();
        assert!(report.defs.iter().all(|d| d.nodes.iter().all(|n| !n.name.eq_ignore_ascii_case("General_BehaviourInfluence"))));
    }
}
