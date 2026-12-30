//! Combat data and the per-unit fighting state: RPG blocks from
//! `rpg_params.xml`, the `Level` block of a def, unit actions
//! (`unit_actions.xml` + `action_effects.xml`), the `ActionManager` list of a
//! def, attack clip timing from the def's `AnimationsFSM`, and perks
//! (`perks.xml`). The formulas themselves are in `m2_sim::combat`; see
//! docs/simulation.md §4 and docs/gameplay.md §9.

use std::collections::HashMap;

use m2_def::{EntityDef, RpgParams};
use m2_sdl::{Node, Value};
use m2_sim::anim::clip_fps;
use m2_sim::combat::{clip_duration, Channel, Level, Rpg, Stats};
use m2_sim::num::st;
use m2_txml::Value as TValue;
use m2_vfs::Vfs;

/// The RPG blocks of a unit at a level (`RPGParams` loader 0x451700): base
/// from the merged `rpg_params.xml` row, random block zero (the game rolls
/// one per unit at spawn; [U] which draws), cache zero (no perks or items).
pub fn rpg_of(r: &RpgParams, hero: bool, level: u32) -> Rpg {
    let ff = r.raw.iter().find(|(k, _)| k.eq_ignore_ascii_case("frequencyFactor")).map_or(1.0, |v| v.1);
    let mv = r.raw.iter().find(|(k, _)| k.eq_ignore_ascii_case("movement")).map_or(1.0, |v| v.1);
    let base = Stats {
        stat: [r.strength, r.agility, r.intellect, r.stamina],
        max_health: r.max_health,
        max_mana: r.max_mana,
        movement: mv,
        dps: [r.dps_hth, r.dps_range, r.dps_magic],
        defence: [r.defence_hth, r.defence_range, r.defence_magic],
        frequency_factor: ff,
    };
    Rpg::new(base, hero, level)
}

/// Reach in metres of the row's `Distance` block; the loader's default is
/// `{1, 2, 10, 15}` when the block is absent.
pub fn reach_of(r: &RpgParams) -> m2_def::Reach {
    let d = r.distance;
    if d.h2h_da == 0.0 && d.h2h_de == 0.0 && d.dst_da == 0.0 && d.dst_de == 0.0 {
        m2_def::Reach { h2h_da: 1.0, h2h_de: 2.0, dst_da: 10.0, dst_de: 15.0 }
    } else {
        d
    }
}

fn sdl_f(n: &Node, k: &str) -> Option<f64> {
    n.child(k).and_then(|c| c.value(0)).and_then(Value::as_f64)
}

/// The def's `Level` block (`MaxLevel`, `CurrentLevel`, `CurrentExperiens`;
/// DDA 0x56aba0). Without one a unit is level 1 of 1.
pub fn level_of(def: &EntityDef) -> Level {
    match def.component("Level") {
        Some(n) => {
            let max = sdl_f(n, "MaxLevel").unwrap_or(1.0).clamp(1.0, 100.0) as u32;
            let cur = sdl_f(n, "CurrentLevel").unwrap_or(1.0).max(1.0) as u32;
            Level::new(cur.min(max), max, sdl_f(n, "CurrentExperiens").unwrap_or(0.0) as f32)
        }
        None => Level::new(1, 1, 0.0),
    }
}

/// The micropayment shop's "hero_actions_pp03" items: the SellingItemsDB
/// defaults (0x484c60, group 5) list these nine pp_03 actions, and the
/// ActionManager's def reader (0x70d3d0) drops a def action named in that
/// group unless the store reports it bought (0x484b80, then 0x484ae0:
/// product 0x9b7a or 0x1013 and 0x485320) [O]. The 1C store is a dead
/// service, so none is ever bought: a fresh hero_warrior has no
/// warrior_antiknockback_buff [R r58, r60] and the super_mage no
/// mage_summon_serpent [R r68a], though resource_patch.pak's defs list them.
/// ActionManager::Add (0x70d110, an upgrade or a purchase) does not ask.
pub const STORE_ACTIONS: [&str; 9] = [
    "beastmaster_honeyarrow_attack",
    "cleric_wizdom_buff",
    "darkpriest_summon_vampire",
    "hunter_aoe_attack",
    "mage_summon_serpent",
    "marksman_fireshield_buff",
    "priest_hot_heal",
    "rogue_wound_attack",
    "warrior_antiknockback_buff",
];

/// The def reader leaves this action out (see [`STORE_ACTIONS`]).
pub fn store_gated(action: &str) -> bool {
    STORE_ACTIONS.iter().any(|a| a.eq_ignore_ascii_case(action))
}

/// The action names of the def's `ActionManager` (`{actions {action {name
/// "x"}}...}`), in def order.
pub fn actions_of(def: &EntityDef) -> Vec<String> {
    let mut out = Vec::new();
    for am in def.components("ActionManager") {
        for list in am.children().filter(|c| c.name.eq_ignore_ascii_case("actions")) {
            for a in list.children().filter(|c| c.name.eq_ignore_ascii_case("action")) {
                if let Some(n) = a.child("name").and_then(|c| c.value(0)).and_then(Value::as_str) {
                    out.push(n.to_owned());
                }
            }
        }
    }
    out
}

/// `alignment` of an action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Alignment {
    Harm,
    Heal,
    Buff,
}

/// One effect of an action (parse order: damage, taunt, theft, healSelf,
/// knockback, addPerk, removePerk, addPerkSelf, summon; at most 8).
#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    Taunt,
    Theft,
    HealSelf(f32),
    Knockback,
    AddPerk(String),
    RemovePerk(String),
    AddPerkSelf(String),
    /// `Summon {name; cap; removePets}` (0x4a6590 effect type 2): the
    /// def to spawn and the live-pet cap (0x4a1cc0; 0 = none).
    Summon { name: String, cap: u32, remove_pets: bool },
}

/// One `Action` of unit_actions.xml.
#[derive(Debug, Clone, PartialEq)]
pub struct ActionDef {
    pub name: String,
    pub alignment: Alignment,
    /// `type`: attack, buff, heal, summon...
    pub kind: String,
    pub channel: Channel,
    pub skill_mod: f32,
    pub ranged: bool,
    pub missile_velocity: f32,
    pub aoe_radius: f32,
    /// `location "self"` (0x4a6590: UnitAction static +0x30 = 0, anything
    /// else 1): the AoE is centred on the user, else on the target
    /// (0x4a3440).
    pub location_self: bool,
    pub cool_down: f32,
    pub mana_cost: f32,
    pub min_unit_level: u32,
    /// Target group types (`enemy_unit`, `enemy_building`, `ally_unit`, `self`...).
    pub targets: Vec<String>,
    /// `Target/Filter` class tags: when any is given the target needs one
    /// of them (0x4a2290 over the def's class list).
    pub filter: Vec<String>,
    pub effects: Vec<Effect>,
    /// The FSM tag the action plays (action_effects.xml `animation`).
    pub animation: String,
    /// `Units/name`: the unit defs whose ActionManager may take the action
    /// (0x70c7b0 looks the owner's name up in the action's list before a
    /// hero buys it).
    pub units: Vec<String>,
}

impl ActionDef {
    /// Effects counted by the score: the implicit damage of attack and heal
    /// actions plus the listed ones.
    pub fn effect_count(&self) -> u32 {
        let implicit = matches!(self.alignment, Alignment::Harm | Alignment::Heal) && self.kind != "buff" && self.kind != "summon";
        implicit as u32 + self.effects.len() as u32
    }
    pub fn hits_enemies(&self) -> bool {
        self.targets.iter().any(|t| t.starts_with("enemy"))
    }
}

fn tv_f(n: &m2_txml::Node, k: &str) -> Option<f32> {
    n.value(k).and_then(TValue::as_f32)
}
fn tv_s<'a>(n: &'a m2_txml::Node, k: &str) -> Option<&'a str> {
    n.value(k).and_then(TValue::as_str)
}
fn tv_b(n: &m2_txml::Node, k: &str) -> bool {
    matches!(n.value(k), Some(TValue::Bool(true)) | Some(TValue::Int(1)))
}

/// The unit actions by name. Every mounted copy is read in mount order and
/// a later action of the same name replaces an earlier one ([U] the game
/// appends all copies and sorts them, 0x4a7a40/0x4a8c90; which duplicate
/// a lookup finds is not traced).
#[derive(Debug, Clone, Default)]
pub struct ActionsDb {
    pub actions: HashMap<String, ActionDef>,
}

impl ActionsDb {
    pub const PATH: &'static str = "gamedata/units/unit_actions.xml";
    pub const EFFECTS: &'static str = "gamedata/units/action_effects.xml";

    pub fn load(vfs: &Vfs) -> Result<ActionsDb, m2_txml::TxmlError> {
        let mut anim = HashMap::new();
        for d in vfs.read_merged(Self::EFFECTS).unwrap_or_default() {
            for a in m2_txml::parse_any(&d)?.children_named("Action") {
                if let (Some(n), Some(an)) = (tv_s(a, "name"), tv_s(a, "animation")) {
                    anim.insert(n.to_ascii_lowercase(), an.to_owned());
                }
            }
        }
        let mut actions = HashMap::new();
        for d in vfs.read_merged(Self::PATH).unwrap_or_default() {
            for a in m2_txml::parse_any(&d)?.children_named("Action") {
                let Some(name) = tv_s(a, "name") else { continue };
                let mut effects = Vec::new();
                if let Some(e) = a.child("Effects") {
                    for (k, v) in &e.values {
                        let s = v.as_str().unwrap_or("").to_owned();
                        effects.push(match k.as_str() {
                            "taunt" => Effect::Taunt,
                            "theft" => Effect::Theft,
                            "healSelf" => Effect::HealSelf(v.as_f32().or_else(|| s.parse().ok()).unwrap_or(0.0)),
                            "knockback" => Effect::Knockback,
                            "addPerk" => Effect::AddPerk(s),
                            "removePerk" => Effect::RemovePerk(s),
                            "addPerkSelf" => Effect::AddPerkSelf(s),
                            _ => continue,
                        });
                    }
                    for s in e.children_named("Summon") {
                        if let Some(n) = tv_s(s, "name") {
                            effects.push(Effect::Summon { name: n.to_owned(), cap: tv_f(s, "cap").unwrap_or(0.0).max(0.0) as u32, remove_pets: tv_b(s, "removePets") });
                            break;
                        }
                    }
                }
                effects.truncate(8);
                let targets = a
                    .child("Target")
                    .into_iter()
                    .flat_map(|t| t.children_named("Group"))
                    .flat_map(|g| g.values.iter().filter(|(k, _)| k == "type").filter_map(|(_, v)| v.as_str().map(str::to_owned)))
                    .collect();
                let filter = a
                    .child("Target")
                    .into_iter()
                    .flat_map(|t| t.children_named("Filter"))
                    .flat_map(|g| g.values.iter().filter(|(k, _)| k == "type").filter_map(|(_, v)| v.as_str().map(str::to_owned)))
                    .collect();
                let units = a
                    .children_named("Units")
                    .flat_map(|g| g.values.iter().filter(|(k, _)| k == "name").filter_map(|(_, v)| v.as_str().map(str::to_owned)))
                    .collect();
                let def = ActionDef {
                    units,
                    name: name.to_owned(),
                    // 0x4a6590: "harm" 0, "help" 1, "buff" 2, anything else 0.
                    alignment: match tv_s(a, "alignment") {
                        Some("help") => Alignment::Heal,
                        Some("buff") => Alignment::Buff,
                        _ => Alignment::Harm,
                    },
                    kind: tv_s(a, "type").unwrap_or("attack").to_owned(),
                    channel: Channel::from_skill(tv_s(a, "used_skill").unwrap_or("melee")),
                    skill_mod: tv_f(a, "skill_mod").unwrap_or(1.0),
                    ranged: tv_b(a, "ranged"),
                    missile_velocity: tv_f(a, "missile_velocity").unwrap_or(m2_sim::combat::MISSILE_VELOCITY),
                    aoe_radius: tv_f(a, "aoe_radius").unwrap_or(0.0),
                    location_self: tv_s(a, "location") == Some("self"),
                    cool_down: tv_f(a, "cool_down").unwrap_or(0.0),
                    mana_cost: tv_f(a, "mana_cost").unwrap_or(0.0),
                    min_unit_level: tv_f(a, "minUnitLevel").unwrap_or(0.0) as u32,
                    targets,
                    filter,
                    effects,
                    animation: anim.get(&name.to_ascii_lowercase()).cloned().unwrap_or_else(|| "attack".into()),
                };
                actions.insert(name.to_ascii_lowercase(), def);
            }
        }
        Ok(ActionsDb { actions })
    }

    pub fn get(&self, name: &str) -> Option<&ActionDef> {
        self.actions.get(&name.to_ascii_lowercase())
    }
}

/// Action score (0x4a2670): `st(dps(skill) * skill_mod * effectCount)`,
/// then `st(score * 1.5)` when `aoe_radius > 1e-6`.
pub fn score(a: &ActionDef, att: &Rpg) -> f32 {
    let s = st(att.dps(a.channel) as f64 * a.skill_mod as f64 * a.effect_count() as f64);
    if 1e-6 < a.aoe_radius {
        st(s as f64 * 1.5)
    } else {
        s
    }
}

/// Choice (0x52bbc0): the usable action with the strictly highest score,
/// starting from -0.5; ties keep the earlier action.
pub fn choose<'a>(list: impl IntoIterator<Item = (usize, f32)>) -> Option<usize> {
    let mut best = -0.5f32;
    let mut pick = None;
    for (i, s) in list {
        if best < s {
            best = s;
            pick = Some(i);
        }
    }
    pick
}

/// One clip of an attack work state, with its timing.
#[derive(Debug, Clone, PartialEq)]
pub struct AttackClip {
    pub clip: String,
    /// Seconds from the start to the first `ATTACK` frame event (the hit).
    pub hit: f32,
    /// `Duration(entry.speed)` of the clip: what ComputeHit's experience
    /// term reads (0x530c80 -> 0x4c8250).
    pub duration: f64,
    /// Frame count of the .anm, clip fps (`50 * binary speed`) and the work
    /// state entry's speed.
    pub frames: u32,
    pub fps: f32,
    pub speed: f32,
    /// The entry's `count`, its weight in a random pick (1 when absent).
    pub count: f32,
}

/// The work-state clips a def plays for an action's animation tag.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AttackAnims {
    pub by_tag: HashMap<String, Vec<AttackClip>>,
    /// The tags whose work state is `{random}` (+0x11): StartAnim 0x4c8930
    /// picks the clip with one synced draw (0x4c87b0) [O].
    pub random: std::collections::HashSet<String>,
    /// Per tag: the length (s) of the `{pose}` blend state the tagged state
    /// is entered from (its `from` state whose StateWork is `{pose}`, the
    /// AnimName's speed being the blend time), e.g. the boss ogre's
    /// `pose_to_attack_fight` (pose_to_blow 0.1) into `attack_fight` [O:
    /// FSM data; R fight13-38644: the ogre's blow requested at 29465 ms
    /// blends 0.1 s and starts at 29525].
    pub pose: HashMap<String, f32>,
}

impl AttackAnims {
    /// The clip StartAnim plays for `tag` (0x4c8930): a `{random}` state
    /// picks by weight with one synced draw (0x4c87b0: `((s >> 8) % 100) *
    /// 0.01` against the cumulative weights, the first not below wins),
    /// any other the first entry, no draw [O]. `None` without clips.
    pub fn start_clip(&self, tag: &str, rng: &mut m2_sim::num::Lcg) -> Option<&AttackClip> {
        let clips = self.by_tag.get(tag)?;
        if !self.random.contains(tag) {
            return clips.first();
        }
        let r = ((rng.next_raw() >> 8) % 100) as f64 * 0.01;
        let total: f64 = clips.iter().map(|c| c.count as f64).sum();
        let mut cum = 0.0;
        for c in clips {
            cum += c.count as f64 / if total > 0.0 { total } else { 1.0 };
            if r <= cum {
                return Some(c);
            }
        }
        // Past the last weight 0x4c87b0 returns none and nothing starts;
        // the port keeps the last clip [I].
        clips.last()
    }
}

impl AttackAnims {
    /// From the def's `Skeleton {animation {binary "x" {speed s}}}` and
    /// `FSM.AnimationsFSM` (`State "s" {tag "t"}`, `StateWork "s" {AnimName
    /// "x" {speed e} {frame n "ATTACK"}}`), with frame counts from the
    /// clips' .anm files in the def's folder.
    pub fn load(vfs: &Vfs, def: &EntityDef) -> AttackAnims {
        let dir = def.path.rsplit_once('/').map_or("", |p| p.0);
        let mut binary = HashMap::new();
        for sk in def.components("Skeleton") {
            for an in sk.children().filter(|c| c.name.eq_ignore_ascii_case("animation")) {
                for b in an.children().filter(|c| c.name.eq_ignore_ascii_case("binary")) {
                    if let Some(n) = b.value(0).and_then(Value::as_str) {
                        let sp = sdl_f(b, "speed").unwrap_or(1.0) as f32;
                        binary.insert(n.to_ascii_lowercase(), sp);
                    }
                }
            }
        }
        let mut out = AttackAnims::default();
        let Some(fsm) = def.component("FSM.AnimationsFSM") else { return out };
        let mut tags: HashMap<String, Vec<String>> = HashMap::new();
        for s in fsm.children().filter(|c| c.name.eq_ignore_ascii_case("State")) {
            let Some(n) = s.value(0).and_then(Value::as_str) else { continue };
            for t in s.children().filter(|c| c.name.eq_ignore_ascii_case("tag")) {
                if let Some(t) = t.value(0).and_then(Value::as_str) {
                    tags.entry(t.to_ascii_lowercase()).or_default().push(n.to_ascii_lowercase());
                }
            }
        }
        let mut frames = HashMap::new();
        for (tag, states) in &tags {
            // The fight variant of a tag when there is one.
            let state = states.iter().find(|s| s.ends_with("_fight")).or(states.first()).unwrap();
            let Some(work) = fsm.children().find(|c| c.name.eq_ignore_ascii_case("StateWork") && c.value(0).and_then(Value::as_str).is_some_and(|n| n.eq_ignore_ascii_case(state))) else { continue };
            let mut clips = Vec::new();
            for e in work.children().filter(|c| c.name.eq_ignore_ascii_case("AnimName")) {
                let Some(clip) = e.value(0).and_then(Value::as_str) else { continue };
                let key = clip.to_ascii_lowercase();
                let Some(&cs) = binary.get(&key) else { continue };
                let es = sdl_f(e, "speed").unwrap_or(1.0) as f32;
                let fc = *frames.entry(key.clone()).or_insert_with(|| {
                    vfs.read(&format!("{dir}/{key}.anm")).ok().and_then(|d| m2_anim::parse(&d).ok()).map_or(0, |a| a.frame_count)
                });
                if fc == 0 {
                    continue;
                }
                let fps = clip_fps(cs);
                let hit_frame = e
                    .children()
                    .filter(|c| c.name.eq_ignore_ascii_case("frame"))
                    .filter(|c| c.value(1).and_then(Value::as_str).is_some_and(|t| t.eq_ignore_ascii_case("ATTACK")))
                    .filter_map(|c| c.value(0).and_then(Value::as_f64))
                    .find(|&f| f >= 0.0);
                let dur = clip_duration(fc - 1, fps, es);
                let hit = hit_frame.map_or(dur as f32, |f| st(f / (fps as f64 * es as f64)));
                clips.push(AttackClip { clip: clip.to_owned(), hit, duration: dur, frames: fc, fps, speed: es, count: sdl_f(e, "count").unwrap_or(1.0) as f32 });
            }
            if !clips.is_empty() {
                let named = |kind: &str, n: &str| fsm.children().find(move |c| c.name.eq_ignore_ascii_case(kind) && c.value(0).and_then(Value::as_str).is_some_and(|v| v.eq_ignore_ascii_case(n)));
                let blend = named("State", state).into_iter().flat_map(|s| s.children().filter(|c| c.name.eq_ignore_ascii_case("from")).filter_map(|c| c.value(0).and_then(Value::as_str))).find_map(|from| {
                    let w = named("StateWork", from)?;
                    if !w.children().any(|c| c.name.eq_ignore_ascii_case("pose")) {
                        return None;
                    }
                    let a = w.children().find(|c| c.name.eq_ignore_ascii_case("AnimName"))?;
                    Some(sdl_f(a, "speed").unwrap_or(1.0) as f32)
                });
                if let Some(b) = blend {
                    out.pose.insert(tag.clone(), b);
                }
                if work.children().any(|c| c.name.eq_ignore_ascii_case("random")) {
                    out.random.insert(tag.clone());
                }
                out.by_tag.insert(tag.clone(), clips);
            }
        }
        out
    }
}

/// One clip of a looped `{random}` idle work state.
#[derive(Debug, Clone, PartialEq)]
pub struct IdleClip {
    /// Last frame index (`L`).
    pub last: u32,
    /// Clip fps (`50 * binary speed`).
    pub fps: f32,
    /// The entry's speed multiplier.
    pub speed: f32,
    /// The entry's `count` weight (1 when absent).
    pub count: f32,
    /// The clip's name (its `.anm` stem, lower case).
    pub name: String,
}

/// The `idle_default` work state when it is `{looped}` and `{random}` (62
/// of the shipped fsm.inc files): AnimationsFSM restarts it at every clip
/// end and StartAnim 0x4c8930 picks each clip with one synced draw
/// (0x4c87b0) [O]. `pose` is the blend into it: `pose_to_idle_default`'s
/// first entry speed, seconds (§5.6).
#[derive(Debug, Clone, PartialEq)]
pub struct IdleAnims {
    pub pose: f32,
    /// `idle_default` is `random`: each start draws its clip; otherwise
    /// it plays its first clip again at each end, with no draw [R
    /// anim13-13568: the peasant women's `idle` starts and the run's
    /// draws].
    pub random: bool,
    pub clips: Vec<IdleClip>,
}

impl IdleAnims {
    pub fn load(vfs: &Vfs, def: &EntityDef) -> Option<IdleAnims> {
        Self::load_state(vfs, def, "idle_default", "pose_to_idle_default")
    }

    /// The idle work state `state` and the `{pose}` state `pose` into it
    /// (another subset's: `idle_fight`, `pose_to_idle_fight`).
    pub fn load_state(vfs: &Vfs, def: &EntityDef, state: &str, pose: &str) -> Option<IdleAnims> {
        let fsm = def.component("FSM.AnimationsFSM")?;
        let work = |name: &str| fsm.children().find(|c| c.name.eq_ignore_ascii_case("StateWork") && c.value(0).and_then(Value::as_str).is_some_and(|n| n.eq_ignore_ascii_case(name)));
        let idle = work(state)?;
        let has = |k: &str| idle.children().any(|c| c.name.eq_ignore_ascii_case(k));
        if !has("looped") {
            return None;
        }
        let random = has("random");
        let dir = def.path.rsplit_once('/').map_or("", |p| p.0);
        let mut binary = HashMap::new();
        for sk in def.components("Skeleton") {
            for an in sk.children().filter(|c| c.name.eq_ignore_ascii_case("animation")) {
                for b in an.children().filter(|c| c.name.eq_ignore_ascii_case("binary")) {
                    if let Some(n) = b.value(0).and_then(Value::as_str) {
                        binary.insert(n.to_ascii_lowercase(), sdl_f(b, "speed").unwrap_or(1.0) as f32);
                    }
                }
            }
        }
        let mut clips = Vec::new();
        for e in idle.children().filter(|c| c.name.eq_ignore_ascii_case("AnimName")) {
            let Some(clip) = e.value(0).and_then(Value::as_str) else { continue };
            let key = clip.to_ascii_lowercase();
            // A clip the skeleton does not list cannot start [I, as AttackAnims].
            let Some(&cs) = binary.get(&key) else { continue };
            let fc = vfs.read(&format!("{dir}/{key}.anm")).ok().and_then(|d| m2_anim::parse(&d).ok()).map_or(0, |a| a.frame_count);
            if fc == 0 {
                continue;
            }
            clips.push(IdleClip { last: fc - 1, fps: clip_fps(cs), speed: sdl_f(e, "speed").unwrap_or(1.0) as f32, count: sdl_f(e, "count").unwrap_or(1.0) as f32, name: key.clone() });
        }
        if clips.is_empty() {
            return None;
        }
        let pose = work(pose).and_then(|w| w.children().find(|c| c.name.eq_ignore_ascii_case("AnimName"))).and_then(|e| sdl_f(e, "speed")).unwrap_or(0.0) as f32;
        Some(IdleAnims { pose, random, clips })
    }

    /// StartAnim's pick (0x4c87b0): one synced draw, `((s >> 8) % 100) *
    /// 0.01` against the cumulative weights; `None` past the last [O].
    pub fn pick(&self, rng: &mut m2_sim::num::Lcg) -> Option<usize> {
        if !self.random {
            return (!self.clips.is_empty()).then_some(0);
        }
        let r = ((rng.next_raw() >> 8) % 100) as f64 * 0.01;
        let total: f64 = self.clips.iter().map(|c| c.count as f64).sum();
        let mut cum = 0.0;
        for (i, c) in self.clips.iter().enumerate() {
            cum += c.count as f64 / if total > 0.0 { total } else { 1.0 };
            if r <= cum {
                return Some(i);
            }
        }
        None
    }
}

/// One block of a perk.
#[derive(Debug, Clone, PartialEq)]
pub enum PerkBlock {
    HealthChange(f32),
    ManaChange(f32),
    /// Skill (dps) change per channel.
    Skill(Channel, f32),
    /// Resistance (defence) change per channel.
    Resistance(Channel, f32),
    Speed(f32),
    /// `stun` modifier (DAT_00a131c0): locks the behaviour (0x48a660).
    Stun,
    /// `petrify` modifier (DAT_00a131bc): the same lock as `Stun`.
    Petrify,
    /// `imunity2perks` modifier (DAT_00a13198) and its `typeName`, the
    /// modifier type it keeps out of perks added later (parser 0x48b770
    /// looks the name up among the 23 types other than `dummy` and `fx`;
    /// an empty or unknown name is `None`, which keeps every block out).
    Imunity2Perks(Option<String>),
    /// `tagname` modifier (DAT_00a131c8) and its `tag` (DAT_00887fa8):
    /// no apply of its own; `imunity2tags` blocks find it by the tag.
    TagName(Option<String>),
    /// `imunity2tags` modifier (DAT_00a131cc) and its `tag`.
    Imunity2Tags(Option<String>),
    /// `visor` modifier (DAT_00a131c4): scales the FogVisor's `multi`.
    Visor(f32),
    Other(String),
}

/// The modifier types `typeName` may name (list 0x48b140: every type but
/// `dummy` and `fx`).
const MODIFIER_TYPES: [&str; 23] = [
    "MeleeResistance", "MeleeSkill", "MissileResistance", "MissileSkill", "MagicResistance", "MagicSkill",
    "HealthChange", "ManaChange", "Imunity2Perks", "Imunity2Specials", "Imunity2Knockback", "Resurrect",
    "Speed", "Roots", "Kicked", "Taunted", "Knockback", "Petrify", "Stun", "Visor", "TagName", "Imunity2Tags",
    "Fearless",
];

impl PerkBlock {
    /// The block's modifier type, as perks.xml names it.
    pub fn type_name(&self) -> &str {
        match self {
            PerkBlock::HealthChange(_) => "HealthChange",
            PerkBlock::ManaChange(_) => "ManaChange",
            PerkBlock::Skill(Channel::Melee, _) => "MeleeSkill",
            PerkBlock::Skill(Channel::Missile, _) => "MissileSkill",
            PerkBlock::Skill(Channel::Magic, _) => "MagicSkill",
            PerkBlock::Resistance(Channel::Melee, _) => "MeleeResistance",
            PerkBlock::Resistance(Channel::Missile, _) => "MissileResistance",
            PerkBlock::Resistance(Channel::Magic, _) => "MagicResistance",
            PerkBlock::Speed(_) => "Speed",
            PerkBlock::Stun => "Stun",
            PerkBlock::Petrify => "Petrify",
            PerkBlock::Imunity2Perks(_) => "Imunity2Perks",
            PerkBlock::Visor(_) => "Visor",
            PerkBlock::TagName(_) => "TagName",
            PerkBlock::Imunity2Tags(_) => "Imunity2Tags",
            PerkBlock::Other(t) => t,
        }
    }

    /// Whether this block of a perk the unit has switches `b` of a perk
    /// being added off (0x48a220, run by PerkExt::Add 0x66dfc0 for every
    /// active block of every perk on the unit through 0x48a3f0) [O]:
    /// `imunity2perks` takes the blocks of its type, or all of them when
    /// it has none (0x48ce30); `imunity2specials` takes `taunted`;
    /// `imunity2knockback` takes `knockback`; `imunity2tags` takes the
    /// `tagname` blocks of an equal tag (strcmp) — a `tagname` block never
    /// decides a refusal, so that only takes the tag off the new perk.
    pub fn disables(&self, b: &PerkBlock) -> bool {
        let is = |t: &str| b.type_name().eq_ignore_ascii_case(t);
        match self {
            PerkBlock::Imunity2Perks(None) => true,
            PerkBlock::Imunity2Perks(Some(t)) => is(t),
            PerkBlock::Imunity2Tags(Some(t)) => matches!(b, PerkBlock::TagName(Some(u)) if u == t),
            PerkBlock::Other(o) if o.eq_ignore_ascii_case("Imunity2Specials") => is("Taunted"),
            PerkBlock::Other(o) if o.eq_ignore_ascii_case("Imunity2Knockback") => is("Knockback"),
            _ => false,
        }
    }
}

/// One perk of perks.xml: `liveTime` and `period` are -1 when absent
/// (parser 0x48bd60) [O]. A negative `liveTime` is permanent; one below
/// 1e-5 in magnitude is a one-shot ([`PerkDef::one_shot`]).
#[derive(Debug, Clone, PartialEq)]
pub struct PerkDef {
    pub name: String,
    pub live_time: f32,
    pub period: f32,
    pub blocks: Vec<PerkBlock>,
}

/// Perks by name, from every mounted copy (later replaces earlier).
#[derive(Debug, Clone, Default)]
pub struct PerkDb {
    pub perks: HashMap<String, PerkDef>,
}

impl PerkDef {
    /// PerkExt::Add (0x66dfc0) applies a perk whose `|liveTime| < 1e-5`
    /// and takes it back at once (0x48ac10, then 0x48ade0 and delete)
    /// instead of timing it [O]: the `health_*` perks and
    /// `resurrect_if_can`.
    pub fn one_shot(&self) -> bool {
        self.live_time.abs() < 1e-5
    }
}

impl PerkDb {
    pub const PATH: &'static str = "gamedata/units/perks.xml";

    pub fn load(vfs: &Vfs) -> Result<PerkDb, m2_txml::TxmlError> {
        let mut perks = HashMap::new();
        for d in vfs.read_merged(Self::PATH).unwrap_or_default() {
            for p in m2_txml::parse_any(&d)?.children_named("Perk") {
                let Some(name) = tv_s(p, "name") else { continue };
                let blocks = p
                    .children_named("Blocks")
                    .map(|b| {
                        let v = tv_f(b, "value").unwrap_or(0.0);
                        match tv_s(b, "type").unwrap_or("") {
                            "HealthChange" => PerkBlock::HealthChange(v),
                            "ManaChange" => PerkBlock::ManaChange(v),
                            "MeleeSkill" => PerkBlock::Skill(Channel::Melee, v),
                            "MissileSkill" => PerkBlock::Skill(Channel::Missile, v),
                            "MagicSkill" => PerkBlock::Skill(Channel::Magic, v),
                            "MeleeResistance" => PerkBlock::Resistance(Channel::Melee, v),
                            "MissileResistance" => PerkBlock::Resistance(Channel::Missile, v),
                            "MagicResistance" => PerkBlock::Resistance(Channel::Magic, v),
                            // 0x48b8c0: `value` 1 by default, clamped to [0.01, 5].
                            "Speed" => PerkBlock::Speed(tv_f(b, "value").unwrap_or(1.0).clamp(0.01, 5.0)),
                            "Stun" => PerkBlock::Stun,
                            "Petrify" => PerkBlock::Petrify,
                            // 0x48b8c0: `value` 1 by default, clamped to [0.01, 50].
                            "Visor" => PerkBlock::Visor(tv_f(b, "value").unwrap_or(1.0).clamp(0.01, 50.0)),
                            "TagName" => PerkBlock::TagName(tv_s(b, "tag").map(str::to_owned)),
                            "Imunity2Tags" => PerkBlock::Imunity2Tags(tv_s(b, "tag").map(str::to_owned)),
                            "Imunity2Perks" => PerkBlock::Imunity2Perks(
                                tv_s(b, "typeName").and_then(|n| MODIFIER_TYPES.iter().find(|t| t.eq_ignore_ascii_case(n))).map(|t| (*t).to_owned()),
                            ),
                            t => PerkBlock::Other(t.to_owned()),
                        }
                    })
                    .collect();
                perks.insert(
                    name.to_ascii_lowercase(),
                    PerkDef { name: name.to_owned(), live_time: tv_f(p, "liveTime").unwrap_or(-1.0), period: tv_f(p, "period").unwrap_or(-1.0), blocks },
                );
            }
        }
        Ok(PerkDb { perks })
    }

    pub fn get(&self, name: &str) -> Option<&PerkDef> {
        self.perks.get(&name.to_ascii_lowercase())
    }
}

/// A perk on a unit: its end and next periodic tick, in game ms.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub struct ActivePerk {
    pub name: String,
    /// 0 = permanent.
    pub until: i64,
    pub next_tick: i64,
}

/// The perks of a unit and what they add to its cache block.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Default, PartialEq)]
pub struct Perks {
    pub list: Vec<ActivePerk>,
    /// What the periodic ticks left in the cache: skill and resistance per
    /// channel ([`Perks::tick_residue`]); saved apart (STATE_VERSION 48).
    #[serde(skip)]
    pub residue: ([f32; 3], [f32; 3]),
}

impl Perks {
    /// Add (or refresh) a perk at `now`; `base` are the unit's default
    /// perks (the def's), which keep perks out as the list's do. Returns
    /// whether the perk is on the unit afterwards. PerkExt::Add 0x66dfc0
    /// [O]: a perk the unit has is only refreshed (0x48ce50); a new one is
    /// refused when [`Perks::refuses`]. [I] the first periodic tick is one
    /// period after the start.
    pub fn add(&mut self, db: &PerkDb, base: &[String], name: &str, now: i64) -> bool {
        let Some(p) = db.get(name) else { return false };
        let until = if p.live_time > 0.0 { now + period_ms(p.live_time) } else { 0 };
        let next_tick = now + period_ms(p.period.max(0.0));
        if let Some(a) = self.list.iter_mut().find(|a| a.name.eq_ignore_ascii_case(name)) {
            a.until = until;
        } else if self.refuses(db, base, p) {
            return false;
        } else {
            self.list.push(ActivePerk { name: p.name.clone(), until, next_tick });
        }
        true
    }

    /// Whether the unit has the perk (PerkExt::Has 0x66c6e0).
    pub fn has(&self, name: &str) -> bool {
        self.list.iter().any(|a| a.name.eq_ignore_ascii_case(name))
    }

    /// Take a perk off; returns the names of the perks taken.
    pub fn remove(&mut self, name: &str) -> Vec<String> {
        let mut gone = Vec::new();
        self.list.retain(|a| {
            let keep = !a.name.eq_ignore_ascii_case(name);
            if !keep {
                gone.push(a.name.clone());
            }
            keep
        });
        gone
    }

    /// Take off the perks whose time ran out at `now`; returns their names.
    pub fn take_expired(&mut self, now: i64) -> Vec<String> {
        let mut gone = Vec::new();
        self.list.retain(|a| {
            let keep = a.until == 0 || now < a.until;
            if !keep {
                gone.push(a.name.clone());
            }
            keep
        });
        gone
    }

    /// The immunity test of a perk being added (0x48cdd0) [O]: each of its
    /// first 10 blocks stays active unless a block of a perk on the unit
    /// switches it off ([`PerkBlock::disables`]); the perk is refused
    /// (0x48ade0, then deleted) when no active block is other than `fx` or
    /// `tagname`. [I] the game keeps the per-perk mask of active blocks
    /// (perk +0xc) and leaves the switched-off blocks out of the apply
    /// (0x48ac10); in the shipped perks.xml every block an immunity can
    /// switch off sits beside `fx` blocks only, or is a `tagname`, so the
    /// refusal is the whole effect and no mask is kept.
    pub fn refuses(&self, db: &PerkDb, base: &[String], p: &PerkDef) -> bool {
        let have: Vec<&PerkDef> = base.iter().map(String::as_str).chain(self.list.iter().map(|a| a.name.as_str())).filter_map(|n| db.get(n)).collect();
        !p.blocks.iter().take(10).any(|b| {
            !matches!(b.type_name(), "FX" | "TagName") && !have.iter().any(|h| h.blocks.iter().take(10).any(|i| i.disables(b)))
        })
    }

    /// The perks whose period timer fires at `now`, in list (add) order.
    /// PerkInstance (ctor 0x48d010) starts a period timer when `period > 0`
    /// and a `liveTime` timer when `liveTime > 0`, in that order, so on a
    /// quant where both are due the tick comes first. The timer list
    /// (0x7214b0) fires a timer once its deadline `<=` now and re-arms it
    /// at `now + round(period * 1000)` (0x720e60); the period timer calls
    /// Perks 0x66c060 (PerkInstance 0x48d110 slot 1 → listener slot 1),
    /// which runs the whole apply 0x48ac10 again [O].
    pub fn due(&mut self, db: &PerkDb, now: i64) -> Vec<String> {
        let mut out = Vec::new();
        for a in &mut self.list {
            let Some(p) = db.get(&a.name) else { continue };
            if p.period > 0.0 && now >= a.next_tick {
                a.next_tick = now + period_ms(p.period);
                out.push(a.name.clone());
            }
        }
        out
    }

    /// A period tick of `name` (0x66c060 runs the whole apply 0x48ac10
    /// again) [O]: its skill and resistance blocks add to the cache once
    /// more (0x48a440, get + value, set), while the perk's removal takes
    /// them back once (0x48ade0), so each tick's value stays on the unit
    /// (`hand_a_p5_d_m1`, 30 s with a 2 s period, leaves MeleeSkill +75 and
    /// MeleeResistance -15).
    pub fn tick_residue(&mut self, db: &PerkDb, name: &str) {
        for b in db.get(name).map(|p| p.blocks.as_slice()).unwrap_or(&[]).iter().take(10) {
            match b {
                PerkBlock::Skill(c, v) => self.residue.0[*c as usize] += v,
                PerkBlock::Resistance(c, v) => self.residue.1[*c as usize] += v,
                _ => {}
            }
        }
    }

    /// The `stun` and `petrify` blocks of the active perks: the modifier
    /// counter (0x48a660, Perks +0x19c) that a perk adds to when it is
    /// applied (0x48ac10) and takes from when it goes (0x48ade0).
    pub fn locks(&self, db: &PerkDb) -> usize {
        self.list
            .iter()
            .filter_map(|a| db.get(&a.name))
            .map(|p| p.blocks.iter().filter(|b| matches!(b, PerkBlock::Stun | PerkBlock::Petrify)).count())
            .sum()
    }

    /// The cache additions of the active perks and the ticks' residue:
    /// skill (dps) and resistance (defence) per channel (cache aggregation
    /// 0x647e60 adds them).
    pub fn cache(&self, db: &PerkDb) -> ([f32; 3], [f32; 3], bool) {
        let (mut dps, mut def, mut stun) = (self.residue.0, self.residue.1, false);
        for a in &self.list {
            for b in db.get(&a.name).map(|p| p.blocks.as_slice()).unwrap_or(&[]) {
                match b {
                    PerkBlock::Skill(c, v) => dps[*c as usize] += v,
                    PerkBlock::Resistance(c, v) => def[*c as usize] += v,
                    PerkBlock::Stun => stun = true,
                    _ => {}
                }
            }
        }
        (dps, def, stun)
    }
}

/// A timer's duration in ms: `round(seconds * 1000)` (0x720e60, x87
/// rounding to nearest even).
fn period_ms(seconds: f32) -> i64 {
    (seconds as f64 * 1000.0).round_ties_even() as i64
}

/// Seconds of a rest in a building to heal fully: CommodityRest's healing
/// rate (0x442bd0) is `max / healing_time` per second while inside; the
/// heal per quant is `st((max / time) * delta)` (the ratio stays in the
/// register).
pub fn rest_heal(max: f32, healing_time: f32, delta: f32) -> f32 {
    if healing_time <= 1e-5 {
        return 0.0;
    }
    st(max as f64 / healing_time as f64 * delta as f64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn def(name: &str) -> Option<(Vfs, EntityDef)> {
        let vfs = crate::install::vfs()?;
        let table = m2_def::RpgTable::load(&vfs).ok()?;
        let path = vfs.names().into_iter().find(|n| n.ends_with(&format!("/{name}.def")) && n.starts_with("entity/units/"))?.to_owned();
        let d = EntityDef::load(&vfs, &path, Some(&table)).ok()?;
        Some((vfs, d))
    }

    #[test]
    fn choose_strictly_highest() {
        assert_eq!(choose([(0, 3.0), (1, 3.0), (2, 2.0)]), Some(0));
        assert_eq!(choose([(0, -1.0)]), None);
        assert_eq!(choose([(0, 1.0), (1, 4.0)]), Some(1));
    }

    #[test]
    fn rest_rate() {
        assert_eq!(rest_heal(100.0, 5.0, 0.05), 1.0);
        assert_eq!(rest_heal(100.0, 0.0, 0.05), 0.0);
    }

    #[test]
    fn install_warrior() {
        let Some((vfs, d)) = def("hero_warrior") else { return };
        assert_eq!(actions_of(&d), ["warrior_basic_attack", "warrior_taunt", "warrior_antiknockback_buff"]);
        assert_eq!(actions_of(&d).iter().filter(|a| !store_gated(a)).collect::<Vec<_>>(), ["warrior_basic_attack", "warrior_taunt"]);
        assert_eq!(level_of(&d), Level::new(1, 100, 0.0));
        let db = ActionsDb::load(&vfs).unwrap();
        let a = db.get("warrior_basic_attack").unwrap();
        assert_eq!((a.channel, a.skill_mod, a.animation.as_str(), a.effect_count()), (Channel::Melee, 1.0, "attack", 1));
        let t = db.get("warrior_taunt").unwrap();
        assert_eq!((t.min_unit_level, t.aoe_radius, t.cool_down, t.animation.as_str()), (5, 5.0, 15.0, "imp_attack02"));
        let rpg = rpg_of(d.rpg.as_ref().unwrap(), true, 1);
        // (5 + 14) * st(6 * 0.07f)
        assert_eq!(score(a, &rpg), st(19.0 * st(6.0 * 0.07f32 as f64) as f64));
        let anims = AttackAnims::load(&vfs, &d);
        let clips = &anims.by_tag["attack"];
        assert_eq!(clips.iter().map(|c| c.clip.as_str()).collect::<Vec<_>>(), ["blow_1", "blow_2"]);
        // blow_1: frame 20 at 30 fps * 1.5.
        assert_eq!(clips[0].hit, st(20.0 / (clip_fps(0.6) as f64 * 1.5)));
        let perks = PerkDb::load(&vfs).unwrap();
        assert!(perks.get("state_poison").is_some_and(|p| p.period == 1.0 && p.blocks[0] == PerkBlock::HealthChange(-3.0)));
        assert!(perks.perks.len() > 100, "{}", perks.perks.len());
    }

    /// The immunity test of PerkExt::Add (0x48cdd0 over 0x48a220).
    #[test]
    fn install_perk_immunities_refuse() {
        let Some(vfs) = crate::install::vfs() else { return };
        let db = PerkDb::load(&vfs).unwrap();
        let imm = |p: &str| db.get(p).unwrap().blocks.clone();
        assert_eq!(imm("perk_imunity2stun"), [PerkBlock::Imunity2Perks(Some("Stun".into()))]);
        assert!(imm("state_dwarf_magic_immunity").contains(&PerkBlock::Imunity2Perks(None)), "no typeName: every block");
        let add = |base: &[&str], have: &[&str], p: &str| {
            let base: Vec<String> = base.iter().map(|s| s.to_string()).collect();
            let mut k = Perks::default();
            for h in have {
                assert!(k.add(&db, &[], h, 0), "{h}");
            }
            k.add(&db, &base, p, 10)
        };
        // A default (def) perk and an active one keep a stun out alike.
        assert!(!add(&["perk_imunity2stun"], &[], "state_stun"));
        assert!(!add(&[], &["state_imunity2stun"], "state_dk_stun"));
        assert!(add(&[], &["state_imunity2stun"], "state_petrify"), "another type");
        assert!(!add(&[], &["perk_boss"], "state_petrify") && !add(&[], &["perk_boss"], "state_roots"));
        // Imunity2Specials and Imunity2Knockback take taunted and knockback.
        assert!(!add(&[], &["perk_imunity2specials"], "test_taunt") && !add(&[], &["perk_imunity2specials"], "test_knockback"));
        // No typeName refuses every perk, a buff too.
        assert!(!add(&[], &["state_dwarf_magic_immunity"], "state_poison"));
        assert!(add(&[], &[], "state_poison"));
        // A perk the unit has is refreshed, never refused.
        let mut k = Perks::default();
        assert!(k.add(&db, &[], "state_stun", 0) && k.add(&db, &[], "state_imunity2stun", 0));
        assert!(k.add(&db, &[], "state_stun", 100));
        assert_eq!(k.list.iter().find(|a| a.name == "state_stun").unwrap().until, 100 + 3000);
    }

    /// liveTime/period default to -1 (0x48bd60); liveTime 0 is a one-shot;
    /// `tag` and `visor` values (0x48b8c0).
    #[test]
    fn install_perk_one_shots_tags_and_visor() {
        let Some(vfs) = crate::install::vfs() else { return };
        let db = PerkDb::load(&vfs).unwrap();
        let p = |n: &str| db.get(n).unwrap();
        assert!(p("health_m50").one_shot() && p("resurrect_if_can").one_shot());
        assert_eq!((p("perk_imunity2stun").live_time, p("perk_imunity2stun").period), (-1.0, -1.0));
        assert!(!p("perk_imunity2stun").one_shot() && !p("state_poison").one_shot());
        assert!(p("state_goblin_poison").blocks.contains(&PerkBlock::TagName(Some("goblin_poison".into()))));
        assert_eq!(p("state_elixir_antipoison").blocks, [PerkBlock::Imunity2Tags(Some("goblin_poison".into()))]);
        assert_eq!(p("state_recon").blocks[0], PerkBlock::Visor(2.0));
        // An antipoison takes the tag off a later poison, but its health change stays: not refused.
        let mut k = Perks::default();
        assert!(k.add(&db, &[], "state_elixir_antipoison", 0));
        assert!(k.add(&db, &[], "state_goblin_poison", 0));
    }

    /// The period timer (0x48d010, 0x7214b0, 0x720e60): due once its
    /// deadline is reached, re-armed from the firing time.
    #[test]
    fn install_perk_period_timer() {
        let Some(vfs) = crate::install::vfs() else { return };
        let db = PerkDb::load(&vfs).unwrap();
        let mut k = Perks::default();
        assert!(k.add(&db, &[], "state_poison", 0));
        assert_eq!((k.list[0].until, k.list[0].next_tick), (20_000, 1_000));
        assert!(k.due(&db, 950).is_empty());
        assert_eq!(k.due(&db, 1_000), ["state_poison"]);
        assert!(k.due(&db, 1_000).is_empty(), "once per deadline");
        // A late firing re-arms from the firing time, not the deadline.
        assert_eq!(k.due(&db, 2_030), ["state_poison"]);
        assert_eq!(k.list[0].next_tick, 3_030);
        assert!(k.due(&db, 9_000).len() == 1 && k.list[0].next_tick == 10_000, "no catching up");
    }

    /// `alignment` "help" is the heal alignment (0x4a6590); the help and
    /// buff actions keep their target groups and filters.
    #[test]
    fn install_help_and_buff_actions() {
        let Some(vfs) = crate::install::vfs() else { return };
        let db = ActionsDb::load(&vfs).unwrap();
        let mut help: Vec<_> = db.actions.values().filter(|a| a.alignment != Alignment::Harm).map(|a| (a.name.clone(), a.alignment, a.kind.clone(), a.targets.clone(), a.filter.clone())).collect();
        help.sort_by(|a, b| a.0.cmp(&b.0));
        assert!(help.len() > 40, "{}", help.len());
        let p = db.get("priest_hot_heal").unwrap();
        assert_eq!((p.alignment, p.kind.as_str()), (Alignment::Heal, "heal"));
        assert_eq!(p.filter, ["hero", "citizen", "beast"]);
        assert_eq!(db.get("cleric_wizdom_buff").unwrap().alignment, Alignment::Buff);
        assert!(help.iter().any(|h| h.1 == Alignment::Heal));
    }

    #[test]
    fn install_rat() {
        let Some((vfs, d)) = def("beast_rat") else { return };
        assert_eq!(actions_of(&d), ["rat_basic_attack"]);
        let anims = AttackAnims::load(&vfs, &d);
        assert!(anims.by_tag.contains_key("attack"), "{:?}", anims.by_tag.keys().collect::<Vec<_>>());
    }
}
