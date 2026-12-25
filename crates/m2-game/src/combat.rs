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
}

/// The `idle_default` work state when it is `{looped}` and `{random}` (62
/// of the shipped fsm.inc files): AnimationsFSM restarts it at every clip
/// end and StartAnim 0x4c8930 picks each clip with one synced draw
/// (0x4c87b0) [O]. `pose` is the blend into it: `pose_to_idle_default`'s
/// first entry speed, seconds (§5.6).
#[derive(Debug, Clone, PartialEq)]
pub struct IdleAnims {
    pub pose: f32,
    pub clips: Vec<IdleClip>,
}

impl IdleAnims {
    pub fn load(vfs: &Vfs, def: &EntityDef) -> Option<IdleAnims> {
        let fsm = def.component("FSM.AnimationsFSM")?;
        let work = |name: &str| fsm.children().find(|c| c.name.eq_ignore_ascii_case("StateWork") && c.value(0).and_then(Value::as_str).is_some_and(|n| n.eq_ignore_ascii_case(name)));
        let idle = work("idle_default")?;
        let has = |k: &str| idle.children().any(|c| c.name.eq_ignore_ascii_case(k));
        if !has("random") || !has("looped") {
            return None;
        }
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
            clips.push(IdleClip { last: fc - 1, fps: clip_fps(cs), speed: sdl_f(e, "speed").unwrap_or(1.0) as f32, count: sdl_f(e, "count").unwrap_or(1.0) as f32 });
        }
        if clips.is_empty() {
            return None;
        }
        let pose = work("pose_to_idle_default").and_then(|w| w.children().find(|c| c.name.eq_ignore_ascii_case("AnimName"))).and_then(|e| sdl_f(e, "speed")).unwrap_or(0.0) as f32;
        Some(IdleAnims { pose, clips })
    }

    /// StartAnim's pick (0x4c87b0): one synced draw, `((s >> 8) % 100) *
    /// 0.01` against the cumulative weights; `None` past the last [O].
    pub fn pick(&self, rng: &mut m2_sim::num::Lcg) -> Option<usize> {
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
    Stun,
    Other(String),
}

/// One perk of perks.xml (`liveTime` 0 = permanent, `period` of the
/// periodic blocks).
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
                            "Speed" => PerkBlock::Speed(v),
                            "Stun" => PerkBlock::Stun,
                            t => PerkBlock::Other(t.to_owned()),
                        }
                    })
                    .collect();
                perks.insert(
                    name.to_ascii_lowercase(),
                    PerkDef { name: name.to_owned(), live_time: tv_f(p, "liveTime").unwrap_or(0.0), period: tv_f(p, "period").unwrap_or(0.0), blocks },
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
}

impl Perks {
    /// Add (or refresh) a perk at `now`. [I] the first periodic tick is one
    /// period after the start.
    pub fn add(&mut self, db: &PerkDb, name: &str, now: i64) {
        let Some(p) = db.get(name) else { return };
        let until = if p.live_time > 0.0 { now + (p.live_time as f64 * 1000.0) as i64 } else { 0 };
        let next_tick = now + (p.period.max(0.0) as f64 * 1000.0) as i64;
        match self.list.iter_mut().find(|a| a.name.eq_ignore_ascii_case(name)) {
            Some(a) => {
                a.until = until;
            }
            None => self.list.push(ActivePerk { name: p.name.clone(), until, next_tick }),
        }
    }

    /// One quant: drop expired perks and return the health and mana changes
    /// of the periodic blocks that came due.
    pub fn quant(&mut self, db: &PerkDb, now: i64) -> (f32, f32) {
        self.list.retain(|a| a.until == 0 || now < a.until);
        let (mut hp, mut mana) = (0.0f32, 0.0f32);
        for a in &mut self.list {
            let Some(p) = db.get(&a.name) else { continue };
            if p.period <= 0.0 {
                continue;
            }
            while now >= a.next_tick {
                a.next_tick += (p.period as f64 * 1000.0).max(1.0) as i64;
                for b in &p.blocks {
                    match b {
                        PerkBlock::HealthChange(v) => hp += v,
                        PerkBlock::ManaChange(v) => mana += v,
                        _ => {}
                    }
                }
            }
        }
        (hp, mana)
    }

    /// The cache additions of the active perks: skill (dps) and resistance
    /// (defence) per channel (cache aggregation 0x647e60 adds them).
    pub fn cache(&self, db: &PerkDb) -> ([f32; 3], [f32; 3], bool) {
        let (mut dps, mut def, mut stun) = ([0.0f32; 3], [0.0f32; 3], false);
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
