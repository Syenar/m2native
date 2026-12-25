//! What the game shows on top of the simulation: missiles in flight, hit
//! splashes, action and spell effects, level-up effects, burning buildings,
//! and how heroes look with their level and items (texture modifiers and
//! attached equipment). Everything here reads the world after a quant and
//! never writes it, so it has no part in the lockstep state or its hash.
//!
//! Traced in docs/render/game-fx.md ([O] read in the binary or data, [I]
//! inferred).

use std::collections::{HashMap, HashSet};

use glam::{Mat3, Vec3};
use m2_render::effects::{Effects, FxKey};
use m2_vfs::Vfs;

use crate::models::Models;
use crate::world::{Event, Id, World};

/// When an action effect starts (ActionEffect event loader exe 0x4a5db0).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum When {
    #[default]
    None,
    /// `onStart`: the action starts (the swing).
    Start,
    /// `onApply`: the hit lands.
    Apply,
    /// `onSpawnMissile`: the missile leaves.
    SpawnMissile,
}

/// One `Self`, `Weapon`, `Target` or `Arrow` block of an action.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Slot {
    pub when: When,
    pub effect: String,
    pub bone: String,
}

/// One `Action` of `gamedata/units/action_effects.xml` (loader 0x4a6020).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ActionFx {
    /// The missile model (`missile`, default `human_arrow`; `empty` has no mesh).
    pub missile: String,
    pub caster: Slot,
    pub weapon: Slot,
    pub target: Slot,
    pub arrow: Slot,
}

/// The missile model of an action without an `ActionEffects` entry (0x4a6020).
pub const DEFAULT_MISSILE: &str = "human_arrow";
/// SplashHitProperty defaults (0x566530): the fx and the bone it plays on.
pub const SPLASH: &str = "blood_splash";
pub const SPLASH_BONE: &str = "chest_fx_point";
/// Level extender notify 0x35 (0x56af00 → 0x56ab20) spawns this fx.
pub const LEVEL_UP: &str = "hero_levelup";
/// Weapon models hang on this bone (string 0x881e40, read by 0x647c70).
pub const WEAPON_BONE: &str = "p_weapon";
/// The bone a shooter releases its missile from (0x44f3b0).
pub const MISSILE_BONE: &str = "p_missile";

/// One `Units/Unit` of `unit_decour.xml`, the parts that show.
#[derive(Debug, Clone, Default)]
pub struct UnitLooks {
    /// `Upgrades/Item` (loader 0x711f20: `level`, `name`, `attachpoint`).
    pub upgrades: Vec<(u32, String, String)>,
    /// `Armour/Set` by grade: (`texture`, `fx`, `fx_bone`) (loader 0x64b130).
    pub armour: HashMap<i32, (String, String, String)>,
}

/// The static data the visuals read.
#[derive(Debug, Clone, Default)]
pub struct Looks {
    pub actions: HashMap<String, ActionFx>,
    pub units: HashMap<String, UnitLooks>,
    /// Weapon name → its glow fx (`fx1`).
    pub weapon_fx: HashMap<String, String>,
}

fn s(n: &m2_txml::Node, k: &str) -> String {
    n.value(k).and_then(m2_txml::Value::as_str).unwrap_or("").trim().to_owned()
}

impl Looks {
    pub fn load(vfs: &Vfs) -> Looks {
        let mut l = Looks::default();
        for d in vfs.read_merged(m2_game::combat::ActionsDb::EFFECTS).unwrap_or_default() {
            if let Ok(root) = m2_txml::parse_any(&d) {
                l.merge_actions(&root);
            }
        }
        for d in vfs.read_merged(m2_game::items::Decour::PATH).unwrap_or_default() {
            if let Ok(root) = m2_txml::parse_any(&d) {
                l.merge_decour(&root);
            }
        }
        l
    }

    /// One copy of action_effects.xml; a later action of the same name
    /// replaces an earlier one.
    pub fn merge_actions(&mut self, root: &m2_txml::Node) {
        for a in root.children_named("Action") {
            let name = s(a, "name").to_ascii_lowercase();
            if name.is_empty() {
                continue;
            }
            let slot = |k: &str| {
                let Some(n) = a.child(k) else { return Slot::default() };
                let when = match s(n, "event").as_str() {
                    "onStart" => When::Start,
                    "onApply" => When::Apply,
                    "onSpawnMissile" => When::SpawnMissile,
                    _ => When::None,
                };
                Slot { when, effect: s(n, "effect"), bone: s(n, "bone") }
            };
            let missile = Some(s(a, "missile")).filter(|m| !m.is_empty()).unwrap_or_else(|| DEFAULT_MISSILE.into());
            self.actions.insert(name, ActionFx { missile, caster: slot("Self"), weapon: slot("Weapon"), target: slot("Target"), arrow: slot("Arrow") });
        }
    }

    /// One copy of unit_decour.xml.
    pub fn merge_decour(&mut self, root: &m2_txml::Node) {
        for ws in root.children_named("Weapons") {
            for g in ws.children_named("WeaponGroup") {
                for w in g.children_named("Weapon") {
                    let (name, fx) = (s(w, "name"), s(w, "fx1"));
                    if !name.is_empty() && !fx.is_empty() {
                        self.weapon_fx.insert(name.to_ascii_lowercase(), fx);
                    }
                }
            }
        }
        for us in root.children_named("Units") {
            for u in us.children_named("Unit") {
                let class = s(u, "class").to_ascii_lowercase();
                if class.is_empty() {
                    continue;
                }
                let rec = self.units.entry(class).or_default();
                for ups in u.children_named("Upgrades") {
                    let items: Vec<_> = ups
                        .children_named("Item")
                        .map(|i| (i.value("level").and_then(m2_txml::Value::as_f32).unwrap_or(0.0) as u32, s(i, "name"), s(i, "attachpoint")))
                        .filter(|i| !i.1.is_empty())
                        .collect();
                    if !items.is_empty() {
                        rec.upgrades = items;
                    }
                }
                for a in u.children_named("Armour") {
                    for set in a.children_named("Set") {
                        let grade = set.value("grade").and_then(m2_txml::Value::as_f32).unwrap_or(0.0) as i32;
                        rec.armour.insert(grade, (s(set, "texture"), s(set, "fx"), s(set, "fx_bone")));
                    }
                }
            }
        }
    }

    pub fn action(&self, name: &str) -> Option<&ActionFx> {
        self.actions.get(&name.to_ascii_lowercase())
    }

    /// The models hanging on a hero (model name, bone): its weapon on
    /// `p_weapon`, and the `Upgrades` items its level has reached; a later
    /// item on the same point replaces an earlier one [I].
    pub fn attachments(&self, class: &str, level: u32, items: &[m2_game::items::Item]) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = Vec::new();
        if let Some(u) = self.units.get(&class.to_ascii_lowercase()) {
            for (lvl, name, point) in &u.upgrades {
                if *lvl <= level {
                    match out.iter_mut().find(|o| o.1.eq_ignore_ascii_case(point)) {
                        Some(o) => o.0 = name.clone(),
                        None => out.push((name.clone(), point.clone())),
                    }
                }
            }
        }
        for i in items {
            if let m2_game::items::Item::Weapon(w) = i {
                out.retain(|o| !o.1.eq_ignore_ascii_case(WEAPON_BONE));
                out.push((w.clone(), WEAPON_BONE.into()));
            }
        }
        out
    }

    /// The armour texture value (`armour0`..) the hero's armour grade sets.
    pub fn armour_texture(&self, items: &[m2_game::items::Item]) -> Option<&str> {
        items.iter().find_map(|i| match i {
            m2_game::items::Item::Armour { class, grade } => self.units.get(&class.to_ascii_lowercase())?.armour.get(grade).map(|a| a.0.as_str()).filter(|t| !t.is_empty()),
            _ => None,
        })
    }

    /// Lasting fx of a hero's items: the armour grade's `fx` on `fx_bone`
    /// and the weapon's glow `fx1` (on the weapon bone [I]).
    pub fn item_fx(&self, items: &[m2_game::items::Item]) -> Vec<(String, String)> {
        let mut out = Vec::new();
        for i in items {
            match i {
                m2_game::items::Item::Armour { class, grade } => {
                    if let Some((_, fx, bone)) = self.units.get(&class.to_ascii_lowercase()).and_then(|u| u.armour.get(grade)) {
                        if !fx.is_empty() {
                            out.push((fx.clone(), if bone.is_empty() { SPLASH_BONE.into() } else { bone.clone() }));
                        }
                    }
                }
                m2_game::items::Item::Weapon(w) => {
                    if let Some(fx) = self.weapon_fx.get(&w.to_ascii_lowercase()) {
                        out.push((fx.clone(), WEAPON_BONE.into()));
                    }
                }
                _ => {}
            }
        }
        out
    }
}

/// A missile drawn in flight.
#[derive(Debug, Clone)]
pub struct Flight {
    pub attacker: Id,
    pub target: Id,
    pub action: usize,
    /// The world missile's send time (with attacker and target its key).
    pub born: i64,
    pub model: String,
    pub from: Vec3,
    pub fx: Vec<FxKey>,
    /// Where it is now and the way it points.
    pub pos: Vec3,
    pub dir: Vec3,
    /// Its ground track is shorter than one step: the original's first
    /// quant deletes it (`last_step`), so neither the model nor its fx show.
    pub hidden: bool,
    /// Ground length of its track at the last placement.
    pub track: f32,
}

/// An fx riding on an entity's bone.
struct Rider {
    key: FxKey,
    ent: Id,
    bone: String,
}

/// The fire bones of a building model: (threshold percent, fx name, bone
/// matrix in the building's model space).
pub type FireBones = Vec<(f32, &'static str, m2_world::Matrix34)>;

/// The fire fx of a building bone named `fire_<t>_<kind>...` (exe
/// 0x547320 → 0x547100: the character after `fire_<t>_` picks
/// damage_heavy/medium/light/smoke, strings 0x8978a4..0x8978d4).
pub fn fire_of(bone: &str) -> Option<(f32, &'static str)> {
    let b = bone.to_ascii_lowercase();
    let t = ["fire_25_", "fire_50_", "fire_75_"].iter().find(|p| b.starts_with(*p))?;
    let fx = match b.as_bytes().get(8)? {
        b'h' => "damage_heavy",
        b'm' => "damage_medium",
        b'l' => "damage_light",
        b's' => "damage_smoke",
        _ => return None,
    };
    Some((t[5..7].parse().ok()?, fx))
}

/// Which fires burn at `pct` percent health: a fire of threshold t from
/// when the health drops below t until it rises above it again; none while
/// the building is (re)built or once it is destroyed (0x547320).
pub fn fires_burning(pct: f32, in_build: bool, threshold: f32) -> bool {
    !in_build && pct >= 0.001 && pct < threshold
}

/// Everything shown on top of the world, carried between frames.
#[derive(Default)]
pub struct Visuals {
    pub looks: Looks,
    swings: HashMap<Id, u32>,
    pub flights: Vec<Flight>,
    /// Flights that landed this quant (their hits carry their action).
    landed: Vec<Flight>,
    riders: Vec<Rider>,
    /// Burning fires per building: (bone index, fx).
    fires: HashMap<Id, Vec<(usize, FxKey)>>,
    /// Running visual state effects per building: (desc index, fx).
    state_fx: HashMap<Id, Vec<(usize, FxKey)>>,
    /// Effects deleted at a game time (the spells' 10 s cap).
    timed: Vec<(FxKey, i64)>,
    /// Lasting item fx per unit: (fx name, bone, key).
    item_fx: HashMap<Id, Vec<(String, String, FxKey)>>,
    /// The temporary-action fx per building (World::temp_action_fx).
    temp_fx: HashMap<Id, FxKey>,
    seed: u32,
    /// Effects started on units since the sound last took them: (fx name,
    /// position), for snd_effect.xml (sound::WorldSound::effect_sounds).
    pub started: Vec<(String, [f32; 3])>,
}

impl Visuals {
    pub fn new(vfs: &Vfs) -> Visuals {
        Visuals { looks: Looks::load(vfs), seed: 0x1234_5678, ..Default::default() }
    }

    fn seed(&mut self) -> u32 {
        self.seed = self.seed.wrapping_mul(0x7ff8_a3ed).wrapping_add(0x2aa0_1d31);
        self.seed
    }

    fn spawn_at(&mut self, fx: &mut Effects, vfs: &Vfs, name: &str, m: [[f32; 3]; 4]) -> Option<FxKey> {
        let seed = self.seed();
        fx.spawn(vfs, name, m, seed)
    }

    /// Start `name` on entity `id`'s bone, following it while the fx runs.
    fn ride(&mut self, fx: &mut Effects, vfs: &Vfs, models: &Models, w: &World, name: &str, id: Id, bone: &str) -> Option<FxKey> {
        if name.is_empty() || name.eq_ignore_ascii_case("empty") {
            return None;
        }
        let m = bone_of(models, w, id, bone)?;
        if self.started.len() < 256 {
            self.started.push((name.to_owned(), m[3]));
        }
        let key = self.spawn_at(fx, vfs, name, m)?;
        self.riders.push(Rider { key, ent: id, bone: bone.to_owned() });
        Some(key)
    }

    /// Bring the visuals up to the world after a quant (`events` are the
    /// quant's events).
    pub fn update(&mut self, w: &World, events: &[Event], models: &mut Models, fx: &mut Effects, vfs: &Vfs) {
        // Broken pieces at rest raise dust (0x540f60).
        for p in std::mem::take(&mut models.debris) {
            let m = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], p];
            self.spawn_at(fx, vfs, "building_broken_parts", m);
        }
        for ev in events {
            match ev {
                Event::LevelUp(id, _) => {
                    self.ride(fx, vfs, models, w, LEVEL_UP, *id, "");
                }
                Event::SpellFx { spell, at, targets } => self.spell(w, models, fx, vfs, spell, *at, targets),
                Event::LootFx { name, at } => {
                    self.spawn_at(fx, vfs, name, matrix(Vec3::from_array(*at)));
                }
                _ => {}
            }
        }
        // A bought temporary action's `FXName` stands at the building while
        // the action lasts (0x5657f0 / 0x5658b0).
        self.temp_fx.retain(|b, k| {
            let keep = w.temp_action_fx(*b).is_some();
            if !keep {
                fx.stop(*k);
            }
            keep
        });
        let ids: Vec<Id> = w.heroes.temp_actions.keys().copied().filter(|b| !self.temp_fx.contains_key(b)).collect();
        for b in ids {
            let (Some(name), Some(e)) = (w.temp_action_fx(b), w.ents.get(&b)) else { continue };
            if let Some(k) = self.spawn_at(fx, vfs, &name, matrix(Vec3::new(e.pos.x, e.pos.y, e.z))) {
                self.temp_fx.insert(b, k);
            }
        }
        let now = w.now();
        self.timed.retain(|&(k, at)| {
            let keep = at > now && fx.running(k);
            if !keep {
                fx.stop(k);
            }
            keep
        });
        self.actions(w, models, fx, vfs);
        self.missiles(w, models, fx, vfs);
        self.hits(w, models, fx, vfs);
        self.buildings(w, &mut *models, fx, vfs);
        self.building_states(w, &mut *models, fx, vfs);
        self.items(w, models, fx, vfs);
        // Riders follow their bone; their owner gone, they end.
        let mut keep = Vec::new();
        for r in std::mem::take(&mut self.riders) {
            if !fx.running(r.key) {
                continue;
            }
            match w.ents.get(&r.ent).filter(|e| e.alive && e.visible()).and_then(|_| bone_of(models, w, r.ent, &r.bone)) {
                Some(m) => {
                    fx.set_emitter(r.key, m);
                    keep.push(r);
                }
                None => fx.stop(r.key),
            }
        }
        self.riders = keep;
    }

    /// `player_spell_gfx` where the spell is cast and `target_gfx` on each
    /// entity it touches.
    fn spell(&mut self, w: &World, models: &Models, fx: &mut Effects, vfs: &Vfs, name: &str, at: m2_sim::loco::V2, targets: &[Id]) {
        let Some(s) = w.spells.get(name).cloned() else { return };
        // 0x5ad350 (from the SpellCastUserAction ctor 0x5ad4a0, and from
        // apply 0x5ad550 for a peer's cast): `player_spell_gfx` spawned at
        // the wand's point and pushed with now + 10000 onto a deque
        // (0x5ae9c0) [O], taken to delete it then [I]. `instant` spells would use a screen point, but
        // no shipped spell sets `b_instant` [O data].
        if !s.player_spell_gfx.is_empty() {
            let m = matrix(Vec3::new(at.x, at.y, w.ground(at)));
            if let Some(k) = self.spawn_at(fx, vfs, &s.player_spell_gfx, m) {
                self.timed.push((k, w.now() + SPELL_GFX_MS));
            }
        }
        // 0x47f400: `target_gfx` on every target, linked at its root bone
        // (0x744b80 -> 0x7453b0, eBone::Find of the root's name, linking 4)
        // [O].
        if !s.target_gfx.is_empty() {
            for t in targets {
                self.ride(fx, vfs, models, w, &s.target_gfx, *t, "");
            }
        }
    }

    /// A unit starting an action: its `onStart` effects.
    fn actions(&mut self, w: &World, models: &Models, fx: &mut Effects, vfs: &Vfs) {
        let mut seen = HashSet::new();
        for e in w.ents.values() {
            if !e.is_unit() {
                continue;
            }
            seen.insert(e.id);
            let n = e.fighter.swings;
            let old = self.swings.insert(e.id, n);
            if old.is_none_or(|o| o == n) {
                continue;
            }
            let Some(sw) = &e.fighter.swing else { continue };
            let Some(a) = e.def.actions.get(sw.action).and_then(|a| self.looks.action(&a.name)).cloned() else { continue };
            for (slot, who) in [(&a.caster, e.id), (&a.weapon, e.id), (&a.target, sw.target)] {
                if slot.when == When::Start {
                    self.ride(fx, vfs, models, w, &slot.effect, who, &slot.bone);
                }
            }
        }
        self.swings.retain(|id, _| seen.contains(id));
    }

    /// Missiles: a model from the shooter's `p_missile` to the target, with
    /// its own fx and the action's `Arrow` fx riding on it.
    fn missiles(&mut self, w: &World, models: &Models, fx: &mut Effects, vfs: &Vfs) {
        let now = w.now();
        let key = |a: Id, t: Id, l: i64| (a, t, l);
        let live: HashSet<_> = w.missiles.iter().map(|m| key(m.attacker, m.target, m.born)).collect();
        // Landed (or gone): the riding fx end.
        let mut landed = Vec::new();
        self.flights.retain(|f| {
            let keep = live.contains(&key(f.attacker, f.target, f.born));
            if !keep {
                landed.push(f.clone());
            }
            keep
        });
        for f in &landed {
            for k in &f.fx {
                fx.stop(*k);
            }
        }
        self.landed = landed;
        for m in &w.missiles {
            if self.flights.iter().any(|f| key(f.attacker, f.target, f.born) == key(m.attacker, m.target, m.born)) {
                continue;
            }
            let Some(a) = w.ents.get(&m.attacker) else { continue };
            let afx = a.def.actions.get(m.action).and_then(|x| self.looks.action(&x.name)).cloned().unwrap_or_else(|| ActionFx { missile: DEFAULT_MISSILE.into(), ..Default::default() });
            let from = bone_of(models, w, m.attacker, MISSILE_BONE).map(|b| Vec3::from(b[3])).unwrap_or(Vec3::new(a.pos.x, a.pos.y, a.z + 1.5));
            let mut f = Flight { attacker: m.attacker, target: m.target, action: m.action, born: m.born, model: afx.missile.to_ascii_lowercase(), from, fx: Vec::new(), pos: from, dir: Vec3::X, hidden: false, track: 0.0 };
            place_flight(&mut f, w, models, now);
            f.hidden = f.track < MISSILE_STEP;
            let mat = flight_matrix(&f);
            let mut names: Vec<String> = if f.hidden { Vec::new() } else { models.missile_fx(vfs, &f.model) };
            if !f.hidden && !afx.arrow.effect.is_empty() && matches!(afx.arrow.when, When::SpawnMissile | When::Start) {
                names.push(afx.arrow.effect.clone());
            }
            for n in names {
                if let Some(k) = self.spawn_at(fx, vfs, &n, mat) {
                    f.fx.push(k);
                }
            }
            self.flights.push(f);
        }
        for i in 0..self.flights.len() {
            let mut f = self.flights[i].clone();
            place_flight(&mut f, w, models, now);
            let mat = flight_matrix(&f);
            for k in &f.fx {
                fx.set_emitter(*k, mat);
            }
            self.flights[i] = f;
        }
    }

    /// The quant's hits: the splash on the target's chest and the action's
    /// `onApply` effects.
    fn hits(&mut self, w: &World, models: &Models, fx: &mut Effects, vfs: &Vfs) {
        for &(target, attacker, dmg) in &w.hits {
            let Some(t) = w.ents.get(&target) else { continue };
            if dmg > 0.0 && t.is_unit() {
                let (name, bone) = (t.def.splash.0.clone(), t.def.splash.1.clone());
                self.ride(fx, vfs, models, w, &name, target, &bone);
            }
            let Some(a) = w.ents.get(&attacker) else { continue };
            // A missile's hit carries the missile's action, a blow the swing's.
            let action = match self.landed.iter().find(|f| f.attacker == attacker && f.target == target) {
                Some(f) => Some(f.action),
                None => a.fighter.swing.as_ref().filter(|s| s.target == target).map(|s| s.action),
            };
            let Some(afx) = action.and_then(|i| a.def.actions.get(i)).and_then(|x| self.looks.action(&x.name)).cloned() else { continue };
            for (slot, who) in [(&afx.caster, attacker), (&afx.weapon, attacker), (&afx.target, target)] {
                if slot.when == When::Apply {
                    self.ride(fx, vfs, models, w, &slot.effect, who, &slot.bone);
                }
            }
        }
    }

    /// Fires on the model's `fire_25_/50_/75_` bones as health drops.
    fn buildings(&mut self, w: &World, models: &mut Models, fx: &mut Effects, vfs: &Vfs) {
        let mut seen = HashSet::new();
        for e in w.ents.values() {
            if e.is_unit() || !w.seen(e) {
                continue;
            }
            let Some((bones, rot, at)) = models.fire_bones(vfs, e) else { continue };
            seen.insert(e.id);
            let pct = if e.max_hp > 0.0 { e.hp / e.max_hp * 100.0 } else { 100.0 };
            let alive = e.alive && e.ruined.is_none();
            let lit = self.fires.entry(e.id).or_default();
            for (i, (t, name, m)) in bones.iter().enumerate() {
                let want = alive && fires_burning(pct, e.in_build, *t);
                let has = lit.iter().position(|l| l.0 == i);
                match (want, has) {
                    (true, None) => {
                        let wm = building_bone(m, rot, at);
                        self.seed = self.seed.wrapping_mul(0x7ff8_a3ed).wrapping_add(0x2aa0_1d31);
                        if let Some(k) = fx.spawn(vfs, name, wm, self.seed) {
                            lit.push((i, k));
                        }
                    }
                    (false, Some(p)) => {
                        fx.stop(lit[p].1);
                        lit.remove(p);
                    }
                    _ => {}
                }
            }
        }
        self.fires.retain(|id, lit| {
            let keep = seen.contains(id);
            if !keep {
                for (_, k) in lit.iter() {
                    fx.stop(*k);
                }
            }
            keep
        });
    }

    /// The VisialStateManager's lasting effects (torch fires, the tavern's
    /// lantern light, the market's lights, chimney smoke while people are
    /// inside): each `{effect}` desc runs at its bone while one of its
    /// `enable` states holds. Its door descs (ENTERING_HERO, EXITING_HERO)
    /// are one-shot sounds (sound.rs). The states [I: the manager's state
    /// switching, +0x50 and 0x535a30, was not traced]: IDLE once built,
    /// BUILDING while under construction, PEOPLE_INSIDE while a unit is in
    /// it, else NO_PEOPLE_INSIDE; BROKING is not raised (every shipped desc
    /// naming it names IDLE too). A desc's fx that ends is started again
    /// (`{looped}`).
    fn building_states(&mut self, w: &World, models: &mut Models, fx: &mut Effects, vfs: &Vfs) {
        let mut people: HashMap<Id, u32> = HashMap::new();
        for u in w.ents.values() {
            if let Some(b) = u.inside {
                *people.entry(b).or_default() += 1;
            }
        }
        let mut seen = HashSet::new();
        for e in w.ents.values() {
            if e.is_unit() || !w.seen(e) || !e.alive || e.ruined.is_some() {
                continue;
            }
            let Some((descs, rot, at)) = models.state_fx(vfs, e) else { continue };
            seen.insert(e.id);
            let states = [if e.in_build { "BUILDING" } else { "IDLE" }, if people.get(&e.id).copied().unwrap_or(0) > 0 { "PEOPLE_INSIDE" } else { "NO_PEOPLE_INSIDE" }];
            let mut have = self.state_fx.remove(&e.id).unwrap_or_default();
            for (i, d) in descs.iter().enumerate() {
                let want = d.enable.iter().any(|s| states.contains(&s.as_str()));
                let pos = have.iter().position(|h| h.0 == i);
                match (want, pos) {
                    (true, Some(p)) if !fx.running(have[p].1) => {
                        have.remove(p);
                        if let Some(k) = self.spawn_at(fx, vfs, &d.fx, building_bone(&d.bone, rot, at)) {
                            have.push((i, k));
                        }
                    }
                    (true, None) => {
                        if let Some(k) = self.spawn_at(fx, vfs, &d.fx, building_bone(&d.bone, rot, at)) {
                            have.push((i, k));
                        }
                    }
                    (false, Some(p)) => {
                        fx.stop(have.remove(p).1);
                    }
                    _ => {}
                }
            }
            self.state_fx.insert(e.id, have);
        }
        self.state_fx.retain(|id, have| {
            let keep = seen.contains(id);
            if !keep {
                for (_, k) in have.iter() {
                    fx.stop(*k);
                }
            }
            keep
        });
    }

    /// Lasting fx of heroes' items (armour glow, weapon glow).
    fn items(&mut self, w: &World, models: &Models, fx: &mut Effects, vfs: &Vfs) {
        let mut seen = HashSet::new();
        for e in w.ents.values() {
            if !e.is_unit() || !e.alive || !e.visible() || !w.seen(e) {
                continue;
            }
            let want = self.looks.item_fx(&e.fighter.items);
            if want.is_empty() && !self.item_fx.contains_key(&e.id) {
                continue;
            }
            seen.insert(e.id);
            let mut have = self.item_fx.remove(&e.id).unwrap_or_default();
            have.retain(|(n, b, k)| {
                let keep = want.iter().any(|(wn, wb)| wn == n && wb == b) && fx.running(*k);
                if !keep {
                    fx.stop(*k);
                }
                keep
            });
            for (n, b) in want {
                if have.iter().any(|h| h.0 == n && h.1 == b) {
                    continue;
                }
                if let Some(m) = bone_of(models, w, e.id, &b) {
                    if let Some(k) = self.spawn_at(fx, vfs, &n, m) {
                        have.push((n, b, k));
                    }
                }
            }
            for (_, b, k) in &have {
                if let Some(m) = bone_of(models, w, e.id, b) {
                    fx.set_emitter(*k, m);
                }
            }
            self.item_fx.insert(e.id, have);
        }
        self.item_fx.retain(|id, have| {
            let keep = seen.contains(id);
            if !keep {
                for (_, _, k) in have.iter() {
                    fx.stop(*k);
                }
            }
            keep
        });
    }
}

/// A world matrix (rows x, y, z, translation) at `p`, axis-aligned.
pub fn matrix(p: Vec3) -> [[f32; 3]; 4] {
    [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], p.into()]
}

/// The world matrix of entity `id`'s bone (`""`: the entity itself), from
/// the pose of the last drawn frame.
pub fn bone_of(models: &Models, w: &World, id: Id, bone: &str) -> Option<[[f32; 3]; 4]> {
    let e = w.ents.get(&id)?;
    if !bone.is_empty() && !bone.eq_ignore_ascii_case("root") {
        if let Some(m) = models.bone_world(id, bone) {
            return Some(m);
        }
    }
    let f = Vec3::new(e.fwd.x, e.fwd.y, 0.0).normalize_or(Vec3::X);
    let lift = if bone.is_empty() || bone.eq_ignore_ascii_case("root") {
        0.0
    } else if e.is_unit() {
        models.height(&e.def.name) * 0.6
    } else {
        3.0
    };
    Some([f.into(), [-f.y, f.x, 0.0], [0.0, 0.0, 1.0], [e.pos.x, e.pos.y, e.z + lift]])
}

/// The matrix of an fx linked to a building model bone: the bone's world
/// matrix (map models are drawn as bone world then entity matrix, scene
/// add_model) with row 1 negated, as eLinker::UpdatePosition (scene.dll
/// 0x1008b9f0) places a linked entity; `rot`/`at` stand for the entity
/// matrix.
pub fn building_bone(b: &m2_world::Matrix34, rot: Mat3, at: Vec3) -> [[f32; 3]; 4] {
    let r = |v: [f32; 3]| (rot * Vec3::from(v)).into();
    let y: Vec3 = -(rot * Vec3::from(b.rows[1]));
    [r(b.rows[0]), y.into(), r(b.rows[2]), (rot * Vec3::from(b.pos) + at).into()]
}

/// Move a flight to `now`. Across the ground it goes straight from where
/// it left to the target's chest, as far along as the world's missile; its height follows the Missile extender's ballistic arc
/// (0x7234d0 in mode 1, the constructor's default 0x723de0; the reader
/// 0x723fd0 never changes it): with `d2` the squared ground distance from
/// the start to the aim (re-taken every quant from the target's
/// `chest_fx_point`, 0x723420 via 0x52b9d0), `k = 0.01 · d2^0.04`,
/// `slope = (k · d2 + Δz) / √d2` and `z(s) = z0 + slope · s − k · s²` at
/// ground distance `s` from the start [O]. Recorded flights
/// (tools/oracle/record_missiles.js) follow it [R]. The model points along
/// the arc's tangent (0x7244a0 turns the entity onto its step).
fn place_flight(f: &mut Flight, w: &World, models: &Models, now: i64) {
    // It moves at constant speed and holds at its last step (`last_step`)
    // until the world lands the hit.
    let to = bone_of(models, w, f.target, SPLASH_BONE).map(|m| Vec3::from(m[3])).unwrap_or(f.pos);
    // As far along as the world's missile (0x7234d0 steps); a landed one
    // stays at its end.
    let _ = now;
    let t = w.missiles.iter().find(|m| (m.attacker, m.target, m.born) == (f.attacker, f.target, f.born)).map_or(1.0, |m| m.progress());
    let len = glam::Vec2::new(to.x - f.from.x, to.y - f.from.y).length();
    f.track = len;
    let t = t.min(last_step(len, MISSILE_STEP) / len.max(1e-6));
    let (pos, dir) = arc_point(f.from, to, t);
    f.pos = pos;
    if dir.length_squared() > 1e-12 {
        f.dir = dir;
    }
}

/// How long a spell's `player_spell_gfx` lives at most (0x5ad350 queues
/// its deletion at now + 10000 ms) [O].
pub const SPELL_GFX_MS: i64 = 10_000;

/// Ground distance a missile covers in one quant: the Missile extender's
/// velocity (+0x1740, 13 in every recorded flight [R]) times the port's
/// quant.
pub const MISSILE_STEP: f32 = 13.0 * crate::world::TICK_MS as f32 / 1000.0;

/// How far along a ground track of `len` a missile is last seen. The quant
/// 0x7234d0 deletes the missile, instead of moving it, once a step is longer
/// than the ground distance left [O]; so it stops on the last whole step,
/// 0 to one step short of the aim (0.1 to 0.8 m recorded [R]). A track
/// shorter than a step keeps its length here; the original's first quant
/// deletes such a missile where it starts, so the port hides it
/// (`Flight::hidden`).
pub fn last_step(len: f32, step: f32) -> f32 {
    if step <= 0.0 || len < step {
        return len;
    }
    (len / step).floor() * step
}

/// The point at fraction `t` of the ground track from `from` to `to` on the
/// missile arc, and the arc's unit tangent there (zero when the track has
/// no length).
pub fn arc_point(from: Vec3, to: Vec3, t: f32) -> (Vec3, Vec3) {
    let g = glam::Vec2::new(to.x - from.x, to.y - from.y);
    let d2 = g.length_squared();
    if d2 <= 1e-5 {
        // 0x723420 divides by √d2; with no ground track the flight is a drop.
        let d = to - from;
        return (from + d * t, d.normalize_or_zero());
    }
    let len = d2.sqrt();
    let k = 0.01 * (d2 as f64).powf(0.04);
    let slope = (k * d2 as f64 + (to.z - from.z) as f64) / len as f64;
    let s = (t * len) as f64;
    let z = from.z as f64 + slope * s - k * s * s;
    let u = g / len;
    let rise = (slope - 2.0 * k * s) as f32;
    (Vec3::new(from.x + g.x * t, from.y + g.y * t, z as f32), Vec3::new(u.x, u.y, rise).normalize())
}

/// The missile's matrix: its model x axis along the flight.
pub fn flight_matrix(f: &Flight) -> [[f32; 3]; 4] {
    let x = f.dir.normalize_or(Vec3::X);
    let y = Vec3::Z.cross(x).normalize_or(Vec3::Y);
    let z = x.cross(y);
    [x.into(), y.into(), z.into(), f.pos.into()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missile_stops_on_its_last_whole_step() {
        assert_eq!(last_step(0.5, 0.65), 0.5);
        assert!((last_step(2.0, 0.65) - 1.95).abs() < 1e-5);
        assert!((last_step(1.3, 0.65) - 1.3).abs() < 1e-5);
        let short = 3.9 - last_step(3.9 - 1e-4, 0.65);
        assert!(short > 0.6 && short <= 0.66, "{short}");
    }
    use m2_txml::{Node, Value};

    fn node(name: &str, vals: &[(&str, &str)], children: Vec<Node>) -> Node {
        Node { name: name.into(), attributes: vec![], values: vals.iter().map(|(k, v)| (k.to_string(), Value::Str(v.to_string()))).collect(), children }
    }

    /// A recorded hunter arrow (record_missiles.js, single_01): start
    /// (-51.0052, -0.9358, 7.3996), aim (-53.9341, -3.5634, 5.5482); after
    /// one quant the game had it at (-51.5617, -1.4355, 7.0659), 0.748 m
    /// along the ground. The game steps along the chord to the arc point, so
    /// it runs about a centimetre under the arc.
    #[test]
    fn missile_arc_matches_recording() {
        let from = Vec3::new(-51.0052, -0.9358, 7.3996);
        let to = Vec3::new(-53.9341, -3.5634, 5.5482);
        let len = ((to.x - from.x).powi(2) + (to.y - from.y).powi(2)).sqrt();
        let (p, d) = arc_point(from, to, 0.748 / len);
        assert!((p.z - 7.0659).abs() < 0.02, "{p:?}");
        assert!(d.z < 0.0);
        let (end, _) = arc_point(from, to, 1.0);
        assert!((end - to).length() < 1e-3);
    }

    #[test]
    fn fire_bones_pick_their_fx() {
        assert_eq!(fire_of("fire_25_light_01"), Some((25.0, "damage_light")));
        assert_eq!(fire_of("fire_50_heavy_01"), Some((50.0, "damage_heavy")));
        assert_eq!(fire_of("Fire_75_medium_02"), Some((75.0, "damage_medium")));
        assert_eq!(fire_of("fire_50_smoke_01"), Some((50.0, "damage_smoke")));
        assert_eq!(fire_of("fire_10_light"), None);
        assert_eq!(fire_of("banner_fx_point_01"), None);
        assert!(fires_burning(40.0, false, 50.0));
        assert!(!fires_burning(60.0, false, 50.0));
        assert!(!fires_burning(40.0, true, 50.0));
        assert!(!fires_burning(0.0, false, 50.0));
    }

    #[test]
    fn action_effects_and_missile_default() {
        let mut l = Looks::default();
        fn slot<'a>(ev: &'a str, fx: &'a str, bone: &'a str) -> Vec<(&'static str, &'a str)> {
            vec![("event", ev), ("effect", fx), ("bone", bone)]
        }
        let a = node(
            "Action",
            &[("name", "Stun_Attack")],
            vec![
                node("Self", &slot("none", "", "root"), vec![]),
                node("Weapon", &slot("onStart", "trail", "root"), vec![]),
                node("Target", &slot("onApply", "stun_hit", "head_fx_point"), vec![]),
                node("Arrow", &slot("onSpawnMissile", "glow", "root"), vec![]),
            ],
        );
        let b = node("Action", &[("name", "heal"), ("missile", "empty")], vec![]);
        l.merge_actions(&node("ActionEffects", &[], vec![a, b]));
        let s = l.action("stun_attack").unwrap();
        assert_eq!(s.missile, DEFAULT_MISSILE);
        assert_eq!(s.weapon.when, When::Start);
        assert_eq!(s.target, Slot { when: When::Apply, effect: "stun_hit".into(), bone: "head_fx_point".into() });
        assert_eq!(s.arrow.when, When::SpawnMissile);
        assert_eq!(s.caster.when, When::None);
        assert_eq!(l.action("HEAL").unwrap().missile, "empty");
    }

    #[test]
    fn upgrades_follow_level_and_weapon_goes_on_p_weapon() {
        use m2_game::items::Item;
        let mut l = Looks::default();
        let item = |lvl: &str, n: &str, p: &str| node("Item", &[("name", n), ("attachpoint", p)], vec![]).with_level(lvl);
        let ups = node("Upgrades", &[], vec![item("1", "knife", "p_weapon_ext"), item("5", "strap01", "p_shoulder_l"), item("10", "strap02", "p_shoulder_l")]);
        let set = node("Set", &[("texture", "armour2"), ("fx", "glow"), ("fx_bone", "chest_fx_point")], vec![]).with_grade(2);
        let unit = node("Unit", &[("class", "hero_x")], vec![ups, node("Armour", &[], vec![set])]);
        l.merge_decour(&node("UnitDecour", &[], vec![node("Units", &[], vec![unit])]));
        let items = vec![Item::Weapon("sword_1".into()), Item::Armour { class: "hero_x".into(), grade: 2 }];
        let at = |lvl| l.attachments("hero_x", lvl, &items);
        assert_eq!(at(1), vec![("knife".to_string(), "p_weapon_ext".to_string()), ("sword_1".into(), "p_weapon".into())]);
        assert_eq!(at(7)[1], ("strap01".to_string(), "p_shoulder_l".to_string()));
        assert_eq!(at(12)[1], ("strap02".to_string(), "p_shoulder_l".to_string()));
        assert_eq!(l.armour_texture(&items), Some("armour2"));
        assert_eq!(l.item_fx(&items), vec![("glow".to_string(), "chest_fx_point".to_string())]);
    }

    trait With {
        fn with_level(self, v: &str) -> Self;
        fn with_grade(self, v: i32) -> Self;
    }
    impl With for Node {
        fn with_level(mut self, v: &str) -> Self {
            self.values.push(("level".into(), Value::Int(v.parse().unwrap())));
            self
        }
        fn with_grade(mut self, v: i32) -> Self {
            self.values.push(("grade".into(), Value::Int(v)));
            self
        }
    }

    #[test]
    fn flight_points_along_its_way() {
        let f = Flight { attacker: 1, target: 2, action: 0, born: 10, model: String::new(), from: Vec3::ZERO, fx: vec![], pos: Vec3::new(1.0, 1.0, 0.0), dir: Vec3::new(0.0, 1.0, 0.0), hidden: false, track: 0.0 };
        let m = flight_matrix(&f);
        assert_eq!(m[0], [0.0, 1.0, 0.0]);
        assert_eq!(m[2], [0.0, 0.0, 1.0]);
        assert_eq!(m[3], [1.0, 1.0, 0.0]);
    }
}
