//! Kingdom spells (`Magic::Spell`, `gamedata/magic/spells.xml`): the data,
//! the cost multiplier, the cooldowns and the damage a spell does. The world
//! (`m2::world::magic`) casts them. Traced with REA in Majesty2.exe; see
//! docs/gameplay.md §6.19 for the evidence ids and the labels
//! ([O] observed in the exe, [I] inferred, [U] unconfirmed).

use m2_sim::combat::Channel;
use m2_sim::num::st;
use m2_txml::{Node, Value};
use m2_vfs::Vfs;

/// Who a spell may hit (`conditions target`, parser 0x4805e0:
/// `("caster" == s) + 3` after enemy/friend/grave) [R] (codes in the
/// recorded spell table). The variant order is the game's code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Target {
    /// "enemy" (0): relation 1 (at war).
    Enemy,
    /// "friend" (1): relation 2 or 3.
    Friend,
    /// "grave" (2): a dead unit with a grave.
    Grave,
    /// 3: no `target`, or any other string (the ctor default): every
    /// entity passes the filter 0x481ef0 and can-cast 0x480a00 is true.
    Any,
    /// "caster" (4): relation 3 (the caster's own kingdom).
    Caster,
}

impl Target {
    pub fn parse(s: &str) -> Target {
        match s {
            "enemy" => Target::Enemy,
            "friend" => Target::Friend,
            "grave" => Target::Grave,
            "caster" => Target::Caster,
            _ => Target::Any,
        }
    }

    /// The game's code (+0xbc).
    pub fn code(self) -> u32 {
        self as u32
    }
}

/// One spell (0x134 bytes, ctor 0x480850, loader 0x480b00) [O].
#[derive(Debug, Clone, PartialEq)]
pub struct Spell {
    /// +4 `name`.
    pub name: String,
    /// +8 `school`.
    pub school: String,
    pub icon: String,
    /// +0x40 `invention`: researched before the spell can be cast [I].
    pub invention: Option<String>,
    /// +0x48/+0x64 `BuildingCount` {building, count}.
    pub building_count: Option<(String, i32)>,
    pub player_spell_gfx: String,
    pub target_gfx: String,
    /// +0xbc.
    pub target: Target,
    /// +0xc0 `area` (0: one target under the cursor).
    pub area: f32,
    /// +0xc4 `culldownTime` (seconds).
    pub cooldown: f32,
    /// +0xc8 `cost_money` (an int).
    pub cost: i32,
    /// +0xcc: `DamageBlock strength` stored negative, `HealBlock strength`
    /// positive (one field) [O].
    pub strength: f32,
    /// +0xd0 damage channel (default 2, magic) [O].
    pub channel: Channel,
    /// +0xd4 `PerkBlock perkName`.
    pub perk: Option<String>,
    /// +0xd8 `CollectMoneyOffPercent percent`, clamped 0..100.
    pub percent: f32,
    /// +0xdc `UnitSpawn name`, +0xf8 `liveTime`.
    pub spawn: Option<String>,
    pub live_time: f32,
    /// +0xfc `BldMoneyPercentMulti percent`, clamped 0..100.
    pub bld_money_percent: f32,
    /// +0x100 `cost_dependees`: classes of the caster's buildings the price
    /// grows with the distance from.
    pub dependees: Vec<String>,
    /// +0x118 `fliter`: classes a target needs one of.
    pub filter: Vec<String>,
    /// +0x130 `special` (the regalia: one shared cooldown).
    pub special: bool,
    /// +0x131 `instant`: cast at once, no target point, multiplier 1.
    pub instant: bool,
    /// +0x132 `local` (absent: the `instant` value).
    pub local: bool,
}

/// A distance band of the cost multiplier (`ranges/range`) [O].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Range {
    pub min: f32,
    pub max: f32,
    pub multi: f32,
}

/// The spells, by name, and the cost ranges.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SpellDb {
    pub spells: Vec<Spell>,
    pub ranges: Vec<Range>,
}

fn val_f(n: &Node, k: &str) -> Option<f32> {
    n.value(k).and_then(Value::as_f32)
}

fn val_s<'a>(n: &'a Node, k: &str) -> Option<&'a str> {
    n.value(k).and_then(Value::as_str)
}

fn val_b(n: &Node, k: &str) -> bool {
    val_b_or(n, k, false)
}

/// A bool value, or `default` when it is absent.
fn val_b_or(n: &Node, k: &str, default: bool) -> bool {
    match n.value(k) {
        None => default,
        v => matches!(v, Some(Value::Bool(true)) | Some(Value::Int(1))),
    }
}

fn elems(n: Option<&Node>) -> Vec<String> {
    n.into_iter().flat_map(|c| c.values.iter().filter_map(|(_, v)| v.as_str().map(str::to_owned))).collect()
}

fn clamp_pct(v: f32) -> f32 {
    // 0x480b00 clamps to 0..100 and keeps NaN [O].
    if v < 0.0 {
        0.0
    } else if v > 100.0 {
        100.0
    } else {
        v
    }
}

impl Spell {
    /// One `<spell>` node (0x480b00).
    pub fn parse(n: &Node) -> Option<Spell> {
        let name = n.attribute("name")?.to_owned();
        let attr = |k: &str| n.attribute(k).unwrap_or("").to_owned();
        let cond = n.child("conditions");
        let cf = |k: &str| cond.and_then(|c| c.attribute(k)).and_then(|s| s.trim().parse::<f32>().ok()).unwrap_or(0.0);
        let mut s = Spell {
            name,
            school: attr("school"),
            icon: attr("icon"),
            invention: val_s(n, "invention").filter(|s| !s.is_empty()).map(str::to_owned),
            building_count: n.child("BuildingCount").and_then(|b| Some((val_s(b, "building")?.to_owned(), val_f(b, "count").unwrap_or(0.0) as i32))),
            player_spell_gfx: attr("player_spell_gfx"),
            target_gfx: attr("target_gfx"),
            target: cond.and_then(|c| c.attribute("target")).map_or(Target::Any, Target::parse),
            area: cf("area"),
            cooldown: cf("culldownTime"),
            cost: n.attribute("cost_money").and_then(|s| s.trim().parse::<i32>().ok()).unwrap_or(0),
            strength: 0.0,
            channel: Channel::Magic,
            perk: None,
            percent: 0.0,
            spawn: None,
            live_time: 0.0,
            bld_money_percent: 0.0,
            dependees: elems(n.child("cost_dependees")),
            filter: elems(n.child("fliter")),
            special: val_b(n, "special"),
            instant: val_b(n, "instant"),
            // 0x480d89: `local` defaults to the `instant` just read [R].
            local: val_b_or(n, "local", val_b(n, "instant")),
        };
        for b in n.child("Blocks").into_iter().flat_map(|b| b.children.iter()) {
            match b.name.as_str() {
                "DamageBlock" => {
                    s.strength = -val_f(b, "strength").unwrap_or(0.0);
                    if let Some(c) = val_s(b, "channel") {
                        // Key at 0x8836a0: "HANDTOHAND" 0, "DISTANCE" 1, else magic [O].
                        s.channel = match c {
                            "HANDTOHAND" => Channel::Melee,
                            "DISTANCE" => Channel::Missile,
                            _ => Channel::Magic,
                        };
                    }
                }
                "HealBlock" => s.strength = val_f(b, "strength").unwrap_or(0.0),
                "PerkBlock" => s.perk = val_s(b, "perkName").map(str::to_owned),
                "CollectMoneyOffPercent" => s.percent = clamp_pct(val_f(b, "percent").unwrap_or(0.0)),
                "UnitSpawn" => {
                    s.spawn = val_s(b, "name").map(str::to_owned);
                    s.live_time = val_f(b, "liveTime").unwrap_or(0.0);
                }
                "BldMoneyPercentMulti" => s.bld_money_percent = clamp_pct(val_f(b, "percent").unwrap_or(0.0)),
                _ => {}
            }
        }
        Some(s)
    }

    /// The spell is a damage spell (negative strength).
    pub fn harms(&self) -> bool {
        self.strength < 0.0
    }
}

impl SpellDb {
    pub const PATH: &'static str = "gamedata/magic/spells.xml";

    /// Every mounted copy in mount order (the XMLFileMerger for
    /// `/spells.xml`, 0x7304b0, appends the copies' spells), with
    /// `resource_patch.pak`'s copy replacing `resource.pak`'s
    /// ([`Vfs::read_merged`]): 25 spells in the base game, as the game's
    /// table holds [R s2-28620], and 26/30/46 with expansion 1/2/3 mounted.
    /// The copies then hold no name twice, so a later spell of the same name
    /// replacing an earlier one never applies to the shipped data; the
    /// loader 0x4dce60 keeps at most 50 (StackArray).
    pub fn load(vfs: &Vfs) -> SpellDb {
        let mut db = SpellDb::default();
        for d in vfs.read_merged(Self::PATH).unwrap_or_default() {
            let Ok(root) = m2_txml::parse_any(&d) else { continue };
            db.merge(&root);
        }
        db
    }

    /// Add one copy's `<magic>` root.
    pub fn merge(&mut self, root: &Node) {
        for s in root.child("spells").into_iter().flat_map(|s| s.children_named("spell")).filter_map(Spell::parse) {
            match self.spells.iter_mut().find(|o| o.name == s.name) {
                Some(o) => *o = s,
                None => self.spells.push(s),
            }
        }
        // 0x4de320: at most 10 ranges; min (default 0) and max (default
        // 10000) are stored SQUARED, as the squared distance is compared
        // (ev_8630c821...) [O]; the bands 25/50/100/150/200/250 m show in
        // record_research.js `mult` (d2 676 x3, 22322 x7, 39635 x9) [R].
        let ranges: Vec<Range> = root
            .child("ranges")
            .into_iter()
            .flat_map(|r| r.children_named("range"))
            .take(10)
            .map(|r| {
                let (min, max) = (val_f(r, "min").unwrap_or(0.0), val_f(r, "max").unwrap_or(10000.0));
                Range { min: min * min, max: max * max, multi: val_f(r, "multi").unwrap_or(1.0) }
            })
            .collect();
        if !ranges.is_empty() {
            self.ranges = ranges;
        }
    }

    pub fn get(&self, name: &str) -> Option<&Spell> {
        self.spells.iter().find(|s| s.name == name)
    }

    pub fn index(&self, name: &str) -> Option<usize> {
        self.spells.iter().position(|s| s.name == name)
    }

    /// 0x4de2e0: the multiplier of the first range with `min <= d2 <= max`
    /// (both ends inclusive, ev_908c96f3...), else 1. `d2` is the SQUARED 2-D
    /// distance (0x4de4e0 takes no root) [O]. A boundary belongs to the lower
    /// band: d2 625 costs x1, 2500 x3, 10000 x5 (record_research.js `mult`) [R].
    pub fn range_multiplier(&self, d2: f32) -> f32 {
        self.ranges.iter().find(|r| r.min <= d2 && d2 <= r.max).map_or(1.0, |r| r.multi)
    }

    /// 0x4de790: 1 without a dependee building, else the multiplier at the
    /// nearest one's squared distance (`nearest_d2`) [O].
    pub fn cost_multiplier(&self, nearest_d2: Option<f32>) -> f32 {
        nearest_d2.map_or(1.0, |d| self.range_multiplier(d))
    }
}

/// The price of a cast (SpellCastUserAction apply 0x5ad550): `instant`
/// spells pay 1×, others the multiplier the sender computed;
/// `f32(cost_money × multiplier)` [O].
pub fn cast_price(s: &Spell, multiplier: f32) -> f32 {
    let m = if s.instant { 1.0 } else { multiplier };
    st(s.cost as f64 * m as f64)
}

/// The f32 constant 0.1 the damage formula shares with ComputeHit.
const TENTH: f64 = 0.1f32 as f64;

/// 0x47ed40: the health change a spell of `strength` makes on a target with
/// `defence` in its channel. Damage (negative strength) on a target with an
/// RPG module is `-((55 / (defence + 50) - 0.1) * |strength|)`; a heal is
/// `+strength`; without an RPG module the change is `+|strength|` [O].
pub fn health_change(strength: f32, defence: Option<f32>) -> f32 {
    let a = strength.abs();
    match (strength < 0.0, defence) {
        (true, Some(d)) => st(-((55.0 / (d as f64 + 50.0) - TENTH) * a as f64)),
        _ => a,
    }
}

/// The game clock in seconds as the cooldowns read it
/// (`xUnits::ToSecond`): `f32(f32(ms) * 0.001f)` [R] (every `now` the
/// remaining-time check 0x65ba10 was given in the spells recording).
pub fn game_seconds(ms: i64) -> f32 {
    st(ms as f32 as f64 * 0.001f32 as f64)
}

/// `CulldownManager` (vt 0x8aec3c): per-spell cooldown records and one
/// shared record for the special spells; times are f32 seconds of
/// [`game_seconds`] [R].
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Cooldowns {
    /// (spell, start seconds, duration).
    pub spells: Vec<(String, f32, f32)>,
    /// The special spells' shared start and duration.
    pub special: (f32, f32),
}

impl Cooldowns {
    /// 0x65bba0: start now, only for a cooldown above 1.19e-7; a special
    /// spell's shared duration becomes the longer of the old one and its
    /// own [R].
    pub fn start(&mut self, s: &Spell, now: f32) {
        if s.cooldown <= f32::EPSILON {
            return;
        }
        if s.special {
            self.special = (now, self.special.1.max(s.cooldown));
            return;
        }
        match self.spells.iter_mut().find(|r| r.0 == s.name) {
            Some(r) => {
                r.1 = now;
                r.2 = s.cooldown;
            }
            None => self.spells.push((s.name.clone(), now, s.cooldown)),
        }
    }

    fn record(&self, s: &Spell) -> Option<(f32, f32)> {
        if s.special {
            Some(self.special)
        } else {
            self.spells.iter().find(|r| r.0 == s.name).map(|r| (r.1, r.2))
        }
    }

    /// 0x65ba10: seconds left, 0 once `now - start >= duration` (x87:
    /// the f32 inputs subtracted exactly, one rounding to f32) [R].
    pub fn remaining(&self, s: &Spell, now: f32) -> f32 {
        let Some((start, dur)) = self.record(s) else { return 0.0 };
        let el = now as f64 - start as f64;
        if el >= dur as f64 {
            0.0
        } else {
            st(dur as f64 - el).clamp(0.0, dur)
        }
    }

    /// 0x65bc90: remaining / duration (0 for a duration at or below
    /// 1.19e-7) [R]. The wand casts only below 1.19e-7.
    pub fn fraction(&self, s: &Spell, now: f32) -> f32 {
        let Some((_, dur)) = self.record(s) else { return 0.0 };
        if dur <= f32::EPSILON {
            return 0.0;
        }
        st(self.remaining(s, now) as f64 / dur as f64)
    }

    pub fn ready(&self, s: &Spell, now: f32) -> bool {
        self.fraction(s, now) < f32::EPSILON
    }
}

/// Game::Mana on a level-up (0x569630 notify 0x35): the fill ratio is kept,
/// `f32(f32(v / old_max) * new_max)`, clamped to the new maximum [R]. A
/// zero old maximum keeps the mana full ([U] the game divides by it).
pub fn level_up_mana(value: f32, old_max: f32, new_max: f32) -> f32 {
    let ratio = if old_max > 0.0 { st(value as f64 / old_max as f64) } else { 1.0 };
    st(ratio as f64 * new_max as f64).clamp(0.0, new_max)
}

/// Game::Mana regeneration (0x442fe0 from notify 9, only below the maximum):
/// `f32(v + delta)` clamped to the maximum [R].
pub fn regen_mana(value: f32, max: f32, delta: f32) -> f32 {
    if value < max {
        st(value as f64 + delta as f64).clamp(0.0, max)
    } else {
        value
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(name: &str, attrs: &[(&str, &str)], values: Vec<(&str, Value)>, children: Vec<Node>) -> Node {
        Node {
            name: name.into(),
            attributes: attrs.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect(),
            values: values.into_iter().map(|(a, b)| (a.to_string(), b)).collect(),
            children,
        }
    }

    fn lightning(cost: &str) -> Node {
        node(
            "spell",
            &[("name", "magic_lightning"), ("cost_money", cost)],
            vec![("invention", Value::Str("magic_lightning".into()))],
            vec![
                node("conditions", &[("target", "enemy"), ("area", "0"), ("culldownTime", "1")], vec![], vec![]),
                node("cost_dependees", &[], vec![("elem", Value::Str("magic_building".into()))], vec![]),
                node("Blocks", &[], vec![], vec![node("DamageBlock", &[], vec![("strength", Value::Int(100))], vec![])]),
            ],
        )
    }

    fn root(spells: Vec<Node>, ranges: &[(i32, i32, i32)]) -> Node {
        let r = ranges.iter().map(|&(a, b, m)| node("range", &[], vec![("min", Value::Int(a)), ("max", Value::Int(b)), ("multi", Value::Int(m))], vec![])).collect();
        node("magic", &[], vec![], vec![node("spells", &[], vec![], spells), node("ranges", &[], vec![], r)])
    }

    #[test]
    fn parse_and_merge() {
        let mut db = SpellDb::default();
        db.merge(&root(vec![lightning("250")], &[(0, 25, 1), (25, 50, 3)]));
        db.merge(&root(vec![lightning("300")], &[]));
        assert_eq!(db.spells.len(), 1);
        let s = &db.spells[0];
        assert_eq!(s.cost, 300);
        assert_eq!(s.target, Target::Enemy);
        assert_eq!(s.strength, -100.0);
        assert_eq!(s.channel, Channel::Magic);
        assert_eq!(s.dependees, vec!["magic_building".to_string()]);
        assert_eq!(s.invention.as_deref(), Some("magic_lightning"));
        assert_eq!(db.ranges.len(), 2);
        // The bounds are squared at load and both ends are inclusive, so a
        // boundary belongs to the lower band: d2 625 (25 m) -> 1, 626 -> 3,
        // 2500 (50 m) -> 3, past the last band -> 1.
        assert_eq!(db.ranges[1], Range { min: 625.0, max: 2500.0, multi: 3.0 });
        assert_eq!(db.range_multiplier(624.0), 1.0);
        assert_eq!(db.range_multiplier(625.0), 1.0);
        assert_eq!(db.range_multiplier(626.0), 3.0);
        assert_eq!(db.range_multiplier(2500.0), 3.0);
        assert_eq!(db.range_multiplier(2501.0), 1.0);
        assert_eq!(db.cost_multiplier(None), 1.0);
        assert_eq!(cast_price(s, 3.0), 900.0);
    }

    #[test]
    fn damage_and_heal() {
        // defence 0: (55/50 - 0.1) = 1.0 (in f32 steps: 1.1 - 0.1f).
        let d = health_change(-100.0, Some(0.0));
        assert!((d + 100.0).abs() < 1e-3, "{d}");
        let d = health_change(-100.0, Some(60.0));
        assert!((d + 40.0).abs() < 1e-3, "{d}");
        assert_eq!(health_change(300.0, Some(10.0)), 300.0);
        assert_eq!(health_change(-100.0, None), 100.0);
    }

    #[test]
    fn cooldowns() {
        let mut s = Spell::parse(&lightning("250")).unwrap();
        s.cooldown = 10.0;
        let mut c = Cooldowns::default();
        assert!(c.ready(&s, 0.0));
        c.start(&s, 5.0);
        assert!(!c.ready(&s, 5.0));
        assert_eq!(c.remaining(&s, 10.0), 5.0);
        assert_eq!(c.fraction(&s, 10.0), 0.5);
        assert!(c.ready(&s, 15.0));
        // Specials share one record, keeping the longer duration.
        let mut a = s.clone();
        a.special = true;
        a.cooldown = 120.0;
        let mut b = a.clone();
        b.name = "other".into();
        b.cooldown = 60.0;
        c.start(&a, 0.0);
        c.start(&b, 1.0);
        assert_eq!(c.special, (1.0, 120.0));
        assert!(!c.ready(&a, 100.0));
    }

    /// The base game's table is the 25 spells the game reads [R s2-28620],
    /// in its order; each expansion mounts its own extra copy.
    #[test]
    fn install_spell_table_per_edition() {
        let Some(v) = crate::install::vfs() else { return };
        let mount = |ed| m2_vfs::Vfs::mount_install(v.install(), ed).unwrap();
        let base = SpellDb::load(&mount(m2_vfs::Edition::Base));
        let names: Vec<&str> = base.spells.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names.len(), 25, "{names:?}");
        assert_eq!(names[18..], ["magic_black_wizard_spell", "magic_aoe_burn", "magic_mass_heal", "magic_summon_beast", "magic_blizzard", "magic_magic_rust", "magic_range_weakness"]);
        assert!(!names.contains(&"magic_kiss_of_helia_spell"));
        assert!(base.ranges.len() >= 7, "{:?}", base.ranges);
        for (n, count) in [(1, 26), (2, 30), (3, 46)] {
            let db = SpellDb::load(&mount(m2_vfs::Edition::Expansion(n)));
            assert_eq!(db.spells.len(), count, "expansion {n}");
        }
    }

    /// Every merged table follows the repository's FolderType rule
    /// (`Vfs::read_merged`): resource.pak's rows that the patch dropped
    /// (the cut goblin units) are gone in the base game and come back with
    /// expansion 1, whose pak merges.
    #[test]
    fn install_merged_tables_patch_replaces() {
        let Some(v) = crate::install::vfs() else { return };
        let base = m2_vfs::Vfs::mount_install(v.install(), m2_vfs::Edition::Base).unwrap();
        let rpg = m2_def::RpgTable::load(&base).unwrap();
        assert!(rpg.get("hero_warrior").is_some());
        assert!(rpg.get("goblin_spear").is_none());
        let acts = crate::combat::ActionsDb::load(&base).unwrap();
        assert!(acts.get("goblin_spear_basic_attack").is_none());
        let exp1 = m2_vfs::Vfs::mount_install(v.install(), m2_vfs::Edition::Expansion(1)).unwrap();
        assert!(m2_def::RpgTable::load(&exp1).unwrap().get("goblin_spear").is_some());
    }
}
