//! What the world needs from an entity definition, read once per def.

use std::collections::HashMap;
use std::rc::Rc;

use m2_def::{EntityDef, RpgTable};
use m2_game::combat::{actions_of, level_of, rpg_of, ActionDef, ActionsDb, AttackAnims, PerkDb};
use m2_game::items::{cache_of, initial_items, Bottles, Decour, Item};
use m2_game::targets::purchase::Purchaser;
use m2_sim::combat::{Level, Rpg, Stats};
use m2_game::behaviour::data::EntityBehaviour;
use m2_game::economy::income::TreasuresGenerator;
use m2_sdl::{Node, Value};
use m2_sim::loco::V2;
use m2_vfs::Vfs;
use m2_world::Skeleton;

use super::nav::Outline;

/// One `FXAttachment` block's start delay `(min, max)` when 0x71b9b0 would
/// start it late (an effect and a delay above 1.1920929e-7), read in order
/// as 0x71c4c0 does [O].
fn fx_delay(n: &m2_sdl::Node) -> Option<(f32, f32)> {
    let (mut max, mut min, mut effect) = (0.0f32, 0.0f32, false);
    for c in n.children() {
        let v = || c.value(0).and_then(Value::as_f64).map_or(0.0, |v| v as f32).max(0.0);
        match c.name.to_ascii_lowercase().as_str() {
            "defaults" | "attachment" => effect = true,
            "delay" => {
                max = v();
                min = max;
            }
            "delay_min" => min = v(),
            _ => {}
        }
    }
    (effect && max > 1.1920929e-7).then_some((min, max))
}

/// One definition, as the world uses it.
pub struct DefData {
    pub name: String,
    /// Folder of the def (the model folder).
    pub dir: String,
    pub classes: Vec<String>,
    /// The entity's `Flags` (e.g. `need_special_zone`, the eTag 0xabf2e0
    /// the Kingdom Bot's build branch 0x673e00 tests in entity +0x28).
    pub flags: Vec<String>,
    pub mover: Option<m2_def::FootMover>,
    pub max_health: f32,
    /// The `rpg_params.xml` row (None: no RPG module, e.g. most buildings).
    pub rpg: Option<m2_def::RpgParams>,
    /// Class `hero` (health and dps grow with the level).
    pub hero: bool,
    /// Has a `"Name"` extender (NameExtender: personal names, `names`).
    pub name_ext: bool,
    /// The `defaults` effects of its `FXAttachment` extender. Each takes one
    /// synced draw (its variant, 0x71bcc0 -> 0x71be88) when the extender
    /// starts on the entity's creation (0x71c000 notify 7) [O, R copyspawn
    /// run 18252: logovo_serpent's two make two, logovo_wolf none].
    pub fx_defaults: u32,
    /// Each `FXAttachment` extender's start delay `(delay_min, delay)`,
    /// for those that hold an effect (`defaults` or `attachment`, +0x2c /
    /// +0x20) and whose delay (+0x34) is above 1.1920929e-7 (0x71b9b0).
    /// The loader 0x71c4c0 reads `delay` into both +0x34 and +0x38 and
    /// `delay_min` into +0x38, each clamped at 0 [O]. On the entity's
    /// creation (notify 7, 0x71c000) each makes one synced draw: the start
    /// time `current + round(1000 * ((s >> 8) * (delay - delay_min) *
    /// 2^-24 + delay_min))` [O]. The effect itself is drawn by the
    /// renderer only.
    pub fx_delays: Vec<(f32, f32)>,
    /// The looped `{random}` idle work state, when the def has one: each
    /// clip start draws (`World::idle_anims`).
    pub idle: Option<m2_game::combat::IdleAnims>,
    /// The model's first `{"volumes"}` `{cylinder R H}` (a tree's trunk):
    /// radius and height as written. A felled tree's physics start samples
    /// random points in it (xTraceable::eObject::CalculateRandomPoints,
    /// traceable.dll 0x1000b710) [O].
    pub fall_cylinder: Option<[f32; 2]>,
    /// The model's `{"volumes"}` `{polyhedron "hex"}` shapes in file order:
    /// loading each samples 16 random inside points (traceable.dll
    /// ePolyhedron::Load 0x10008410 -> CalculateRandomPoints) [O].
    pub polyhedra: Vec<m2_game::buildings::spawn::effects::Polyhedron>,
    /// The def's `Level` block.
    pub level: Level,
    /// The `ActionManager` actions, resolved in unit_actions.xml, then the
    /// actions an upgrade level adds (`add_action`, ActionManager 0x70d110).
    pub actions: Vec<ActionDef>,
    /// The def has a `Mana` extender (Game::Mana vt 0x89af5c): actions
    /// with a mana cost need one (0x4a2190).
    pub mana: bool,
    /// The def has the `.emotiocons` property (EmotionsManager 0x4ed860).
    pub emotions: bool,
    /// The def has a `Knockback` extender (start 0x70a9c0, end 0x70b100):
    /// knockback effects can throw it.
    pub knockback: bool,
    /// The def has a `Sewers` extender (sewers, sewers_collector, laystalls,
    /// graveyards): it joins the Sewers scene list 0xacae30.
    pub sewers: bool,
    /// The def has an `ActionManager` extender (index 0x4f8ba0).
    pub action_manager: bool,
    /// The def's permanent perks (`{perks {perkinstance NAME}}` in the
    /// RPGModule, e.g. bearman and ogre `perk_imunity2specials`); only the
    /// immunity blocks are read (`fight::immune`).
    pub default_perks: Vec<String>,
    /// Per action: in the ActionManager from the start (the upgrade-only
    /// ones are off until their level is built).
    pub actions_on: Vec<bool>,
    /// Attack clips by FSM tag (hit frame and duration).
    pub anims: AttackAnims,
    /// `m2sensor` view radius (metres).
    pub view_radius: f32,
    pub behaviour: Option<EntityBehaviour>,
    /// `spawner_extender`: (`spawn_progs`, `global_spawn_progs`).
    pub spawner: Option<(String, String)>,
    pub generator: Option<TreasuresGenerator>,
    /// Obstacle outlines from the model's `zones` (model space).
    pub obstacles: Vec<Outline>,
    /// The selection marker's box (0x476800): the model's `selection_area`
    /// zone, else its `build_area` (`{obb2 {center x y} {extent w h}}`):
    /// centre and half extents, model space scaled by the def's scale.
    pub select_area: Option<[f32; 4]>,
    /// The model's `build_area` zone alone (centre, half extents, scaled),
    /// the magnet cursor's building box (0x577000).
    pub build_area: Option<[f32; 4]>,
    /// The `build_area` obb2's `axis` in the entity's frame (the game's
    /// grass box is the world box of the rotated obb, 0x54e8b0 [O]).
    pub build_axis: [f32; 2],
    /// The model's `{"volumes" ...}` boxes the cursor picks by (`VA_SELECT`,
    /// 0x577cd0).
    pub sel_volumes: Vec<SelVolume>,
    /// The def has an `actor` node (`eEntity::LoadLocal` -> `SetupActor`
    /// scene 0x10003580: entity +0xb4 bit 24, `IsActor`). Obstacles an
    /// actor raises during play carry the network's unit bit.
    pub actor: bool,
    /// The level-0 door (model space): `doors`' entry for level 0.
    pub door: Option<[f32; 3]>,
    /// The door bone of each building level (model space), as 0x5441b0 ->
    /// 0x544140 finds it: the first bone in skeleton order whose name
    /// contains `door_p` (case-sensitive `find`) and whose level (0x53ad00,
    /// the digit after the first `_l`, else 0) is the building's upgrade
    /// (Upgrades +0x208, 0 without Upgrades) [O]. So `door_p_l0_01` is a
    /// level-0 door and `door_p_l1_` the first upgrade's.
    pub doors: Vec<(i64, [f32; 3])>,
    /// The building's force points (BuildingForcePoints, Building +0x104):
    /// the skeleton's bones named `attack_p…`, in skeleton order, with the
    /// level 0x53ad00 reads from the name (the digit after the first `_l`,
    /// else 0), model space times the def scale [O].
    pub attack_points: Vec<(u8, [f32; 3])>,
    /// The `p_missile` bone a unit's missiles start at (0x4a3030: eBone::Find
    /// from the root, the first match), bind pose, model space times the
    /// def scale [O; the game reads the animated pose].
    pub missile_point: Option<[f32; 3]>,
    /// A building's missile bones (0x4a2330: every bone of the root's tree
    /// whose name contains `p_missile`, with the level 0x53ad00 reads),
    /// model space times the def scale [O].
    pub missile_points: Vec<(u8, [f32; 3])>,
    /// The `chest_fx_point` bone missiles aim at (0x52b9d0), bind pose,
    /// model space times the def scale [O].
    pub chest_point: Option<[f32; 3]>,
    /// Bounding radius of the obstacles (selection and spacing).
    pub radius: f32,
    /// `{xform scale S}` of the def (1 without one). The entity's world
    /// matrix carries it (eEntity::LoadIt, scene.dll 0x10002730, entity+0x60),
    /// so `obstacles` and `door` above are already multiplied by it.
    pub scale: f32,
    /// What the def (and its model) says about the fog of war: its FogVisor.
    pub fog: m2_render::fog::FogDef,
    /// The `Upgrades` extender (levels, their cost and health).
    pub upgrades: Option<m2_game::buildings::upgrades::UpgradesDef>,
    /// The `m2inventory` start items (weapon, armour).
    pub items: Vec<Item>,
    /// Their EffectorParams summed into a cache block (M2Inventory).
    pub item_cache: Stats,
    /// The hero's `PurchaseManager` (desired shares per purchase type).
    pub purchaser: Option<Purchaser>,
    /// `HeroTargetManager` of the behaviour (allure class factors).
    pub target_manager: Option<m2_game::targets::allure::HeroTargetManager>,
    /// `HeroMonsterTargetManager` of a monster behaviour (vt 0x88e448).
    pub monster_tm: Option<m2_game::targets::allure::HeroMonsterTargetManager>,
    /// `EntityPrimeCost` (`{Cost ..}`, 0 without one).
    pub prime_cost: f32,
    /// `safety_emitter` extender.
    pub safety_emitter: Option<m2_game::targets::safety::SafetyEmitter>,
    /// A `LootPickup` extender (chests, 0x7263a0).
    pub loot_pickup: bool,
    /// A `PartsBuilder` extender (the tavern).
    pub parts_builder: bool,
    /// A `GraveExtender` (the graveyard).
    pub grave: bool,
    /// How long a dead unit stays in the world (ms): see [`corpse_ms`].
    pub corpse_ms: i64,
    /// `IDeath.UnitDeath` names a `grave_name` (+0x50): such a unit keeps
    /// `m2Economics_PercentTreasuresForDie` of its purse when it dies
    /// (0x4e30b0) [O].
    pub grave_name: bool,
    /// `PersonalCashCard {Classes ...}`: the card's classes (cards +0x10).
    pub card_classes: Vec<String>,
    /// `CashMachine` / `CastleCashMachine {Base {AcceptableCards {Personal
    /// ...}}}`: the personal-card classes the building's machine takes
    /// (0x431990 matches them against a card's classes).
    pub accepts_personal: Vec<String>,
    /// `TaxCashCard {Classes ...}` (cards +0x10).
    pub tax_card_classes: Vec<String>,
    /// Which cash cards the unit has (`TaxCashCard` Unit+0x44,
    /// `PersonalCashCard` Unit+0x48) and whether the tax card has
    /// `CanGetFromCard` (+8, PutCard 0x4319f0 refuses a card without it).
    pub has_tax_card: bool,
    pub has_personal_card: bool,
    pub tax_card_get: bool,
    /// `AcceptableCards {Tax ...}`: the tax-card classes the machine takes.
    pub accepts_tax: Vec<String>,
    /// The building's cash machine (+0x7c): 0 none, 1 `CashMachine`
    /// (DefaultCashMachine, its own accounts), 2 `CastleCashMachine` (the
    /// kingdom treasury).
    pub machine: u8,
    /// `{".black_out" {time T}}` (Game::BlackOut, reader 0x50ba30, getter
    /// 0x50d420), in ms: how long AttackEntity waits after its pursuit ran
    /// out of time before it ends (0x50c790 → 0x420760) [O].
    pub black_out_ms: Option<i64>,
    /// The `building` extender's `building_value` (Building+0x24, 0
    /// without one) and the Upgrades slots' values (+0x1c), for the city
    /// value (0x543a90).
    pub building_value: f32,
    /// The `guard_point` extender of a guard post (`GuardPoint::load`).
    pub guard_point: Option<m2_game::tasks::misc::GuardPoint>,
    pub slot_values: Vec<f32>,
    /// A `zones` node with `body {permit body}`: buildings may stand on
    /// it (place_tradepost, place_temple).
    pub permit_body: bool,
    /// `.citizen_options` (reader 0x63ff30): the castle and market panels'
    /// citizen rows (`LIST_sitizens`, 0x5d6520).
    pub citizens: Vec<m2_game::behaviour::data::CitizenInfo>,
    /// A `Home` component (extender index 0x429310): the units inside
    /// show as the panel's visitors row (0x5d6520).
    pub home: bool,
    /// The hit splash: fx name (empty = none) and bone.
    pub splash: (String, String),
    /// `entityspawner` (the trading post's caravans).
    pub crowd: Option<super::caravan::Crowd>,
}

impl DefData {
    /// The door bone of upgrade level `level` (model space), see `doors`.
    pub fn door_at(&self, level: i64) -> Option<[f32; 3]> {
        self.doors.iter().find(|(l, _)| *l == level).map(|(_, p)| *p)
    }
    pub fn has_class(&self, c: &str) -> bool {
        self.classes.iter().any(|x| x.eq_ignore_ascii_case(c))
    }
    pub fn has_flag(&self, f: &str) -> bool {
        self.flags.iter().any(|x| x.eq_ignore_ascii_case(f))
    }
    pub fn is_building(&self) -> bool {
        self.has_class("building")
    }
    pub fn is_unit(&self) -> bool {
        self.mover.is_some()
    }
    /// The unit's RPG blocks at `level`.
    pub fn rpg_at(&self, level: u32) -> Option<Rpg> {
        self.rpg.as_ref().map(|r| rpg_of(r, self.hero, level))
    }
}

pub struct Defs {
    index: m2_render::scene::DefIndex,
    rpg: Option<RpgTable>,
    cache: HashMap<String, Option<Rc<DefData>>>,
    load_draws: HashMap<String, LoadDraws>,
    pub actions: ActionsDb,
    pub perks: Rc<PerkDb>,
    /// `unit_decour.xml`: weapons, armour grades, usable weapon groups.
    pub decour: Rc<Decour>,
    /// `set/inventory/bottles.set`.
    pub bottles: Rc<Bottles>,
    /// `unit_artefacts.xml`, `unit_elixirs.xml`, `unit_enchants.xml`.
    pub perk_items: Rc<m2_game::items::PerkItems>,
    /// `Healing time` of the shops' `rest` commodity (seconds to heal fully
    /// inside a building; CommodityRest 0x442bd0).
    pub rest_healing_time: f32,
    /// Per shop entity (lower case): the actions of its `temporary_action`
    /// commodities, which the holder adds to the ActionManager when bought
    /// (0x5657f0 → 0x70d110) [O].
    temp_actions: HashMap<String, Vec<String>>,
}

fn floats(n: &Node) -> Vec<f32> {
    n.values().filter_map(Value::as_f64).map(|v| v as f32).collect()
}

/// One box of a model's `{"volumes"}`: `{"name" {box X Y Z} {bone "b"}
/// {Position ..} | {matrix34 ..}}`. The box is X x Y x Z centred on the
/// volume's frame [I: xTraceable::eBox lives in traceable.dll, not traced;
/// full sizes fit the guard's 0.5 x 0.4 x 1.9 and the castle's towers].
#[derive(Debug, Clone)]
pub struct SelVolume {
    pub bone: String,
    /// The volume's frame in its bone's frame.
    pub local: m2_world::Matrix34,
    /// The volume's frame in model space in the bind pose, the def's scale
    /// applied.
    pub rest: m2_world::Matrix34,
    pub half: [f32; 3],
}

impl SelVolume {
    /// The box's eight corners through `frame` (the volume's frame).
    pub fn corners(&self, frame: &m2_world::Matrix34) -> [[f32; 3]; 8] {
        let h = self.half;
        std::array::from_fn(|k| frame.transform([if k & 1 == 0 { -h[0] } else { h[0] }, if k & 2 == 0 { -h[1] } else { h[1] }, if k & 4 == 0 { -h[2] } else { h[2] }]))
    }
}

/// The `volumes` of a model that select: a volume without an ability list
/// has all of them (0x10093b10 sets VISIBLE, BULLET, SELECT, ...) [O, scene];
/// one naming its abilities selects only when it names `select` [I].
fn sel_volumes(doc: &m2_sdl::Document, sk: &Skeleton, scale: f32) -> Vec<SelVolume> {
    let world = sk.world();
    let k = m2_world::Matrix34 { rows: [[scale, 0.0, 0.0], [0.0, scale, 0.0], [0.0, 0.0, scale]], pos: [0.0; 3] };
    let mut out = Vec::new();
    for v in doc.nodes().filter(|n| n.name.eq_ignore_ascii_case("volumes")).flat_map(|z| z.children()) {
        let Some(b) = v.child("box").map(floats).filter(|b| b.len() >= 3) else { continue };
        let ables: Vec<&Node> = v.children().filter(|c| ["able", "ables", "mask"].iter().any(|a| c.name.eq_ignore_ascii_case(a))).collect();
        if !ables.is_empty() && !ables.iter().any(|a| a.values().any(|x| x.as_str().is_some_and(|s| s.eq_ignore_ascii_case("select")))) {
            continue;
        }
        let bone = v.child("bone").and_then(|c| c.value(0)).and_then(Value::as_str).unwrap_or("").to_owned();
        let mut local = m2_world::Matrix34::IDENTITY;
        if let Some(f) = v.child("matrix34").map(floats).filter(|f| f.len() >= 12) {
            local.rows = [[f[0], f[1], f[2]], [f[3], f[4], f[5]], [f[6], f[7], f[8]]];
            local.pos = [f[9], f[10], f[11]];
        } else if let Some(f) = v.children().find(|c| c.name.eq_ignore_ascii_case("position")).map(floats).filter(|f| f.len() >= 3) {
            local.pos = [f[0], f[1], f[2]];
        }
        let bw = sk.find(&bone).and_then(|i| world.get(i).copied()).unwrap_or(m2_world::Matrix34::IDENTITY);
        out.push(SelVolume { bone, local, rest: local.then(&bw).then(&k), half: [b[0] * 0.5, b[1] * 0.5, b[2] * 0.5] });
    }
    out
}

/// `{"zones" ... {obstacle "name" {polygon2 {radius r} {vertex x y}...} | {obb2 {center}{extent}{axis}}}}`.
fn zone_obstacles(doc: &m2_sdl::Document) -> Vec<Outline> {
    let mut out = Vec::new();
    for z in doc.nodes().filter(|n| n.name.eq_ignore_ascii_case("zones")) {
        for o in z.children().filter(|c| c.name.eq_ignore_ascii_case("obstacle")) {
            let name = o.value(0).and_then(Value::as_str).unwrap_or("").to_owned();
            if let Some(p) = o.child("polygon2") {
                let radius = p.child("radius").and_then(|r| r.value(0)).and_then(Value::as_f64).unwrap_or(0.0) as f32;
                let verts: Vec<V2> = p
                    .children()
                    .filter(|c| c.name.eq_ignore_ascii_case("vertex"))
                    .filter_map(|c| {
                        let f = floats(c);
                        (f.len() >= 2).then(|| V2::new(f[0], f[1]))
                    })
                    .collect();
                if verts.len() >= 3 {
                    out.push(Outline { name, radius, verts });
                }
            } else if let Some(b) = o.child("obb2") {
                let get = |k: &str| b.child(k).map(floats).unwrap_or_default();
                let (c, e, a) = (get("center"), get("extent"), get("axis"));
                if c.len() >= 2 && e.len() >= 2 && a.len() >= 2 {
                    let l = (a[0] * a[0] + a[1] * a[1]).sqrt().max(1e-6);
                    let (ax, ay) = (a[0] / l, a[1] / l);
                    let (px, py) = (-ay, ax);
                    let corner = |sx: f32, sy: f32| V2::new(c[0] + sx * e[0] * ax + sy * e[1] * px, c[1] + sx * e[0] * ay + sy * e[1] * py);
                    out.push(Outline { name, radius: 0.0, verts: vec![corner(-1.0, -1.0), corner(1.0, -1.0), corner(1.0, 1.0), corner(-1.0, 1.0)] });
                }
            }
        }
    }
    out
}

/// An `{area "name" {obb2 {center x y} {extent w h} ...}}` zone of a model.
fn zone_area(doc: &m2_sdl::Document, name: &str) -> Option<[f32; 4]> {
    doc.nodes().filter(|n| n.name.eq_ignore_ascii_case("zones")).flat_map(|z| z.children()).find_map(|a| {
        if !a.name.eq_ignore_ascii_case("area") || !a.value(0).and_then(Value::as_str).is_some_and(|s| s.eq_ignore_ascii_case(name)) {
            return None;
        }
        let b = a.child("obb2")?;
        let (c, e) = (b.child("center").map(floats)?, b.child("extent").map(floats)?);
        (c.len() >= 2 && e.len() >= 2).then(|| [c[0], c[1], e[0], e[1]])
    })
}

/// The `axis` of zone area `name`'s obb2.
fn zone_axis(doc: &m2_sdl::Document, name: &str) -> Option<[f32; 2]> {
    doc.nodes().filter(|n| n.name.eq_ignore_ascii_case("zones")).flat_map(|z| z.children()).find_map(|a| {
        if !a.name.eq_ignore_ascii_case("area") || !a.value(0).and_then(Value::as_str).is_some_and(|s| s.eq_ignore_ascii_case(name)) {
            return None;
        }
        let x = a.child("obb2")?.child("axis").map(floats)?;
        (x.len() >= 2).then(|| [x[0], x[1]])
    })
}

/// What an entity type's raw `.def` makes draw as its entities load (read
/// from the file itself, as fx defs have no `entity` root).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LoadDraws {
    /// Sprite views (`{view decal|sprite|halo|m2halo {Sprite ...}}` and
    /// `{fx {sprite {sprite ...}}}`) whose inner `Sprite` has a child other
    /// than `material`: render `xSprite::Load` 0x10012c50 gives it an FX
    /// animator and draws its phase once per resource (0x10012e64), and
    /// `eSpriteView::MakeInstanceLocal` (scene 0x10034070) draws it again
    /// per instance in `eSprite::MakeInstanceLocal` (0x10012953) and in
    /// `ApplyAnimation(0x40)` (0x10013502) [O].
    pub sprite_views: u32,
    /// Of those, `fx` sprites: one more `ApplyAnimation(0x40)` as the fx
    /// starts (`eSpriteView::Animation` with flag 4, 0x100344a0) [I: its
    /// caller not found; 10 on single_03 fit].
    pub fx_sprites: u32,
    /// A `creatures_anim` extender (Game::Animation::CreaturesAnim): it
    /// starts in state 4 and draws its idle time at its first quant
    /// (0x52e0b0 -> 0x52de70, site 0x52de71) [O].
    pub creatures_anim: bool,
    /// A `script` of class `start_2_rnd_anim_frame`: `{Rand
    /// skip_frame_max}` at `@spawn` (std/rand.es -> scene `rand`
    /// 0x1008d990, site 0x1008d99c) [O].
    pub script_rand: bool,
}

impl LoadDraws {
    pub fn parse(doc: &m2_sdl::Document) -> LoadDraws {
        let mut d = LoadDraws::default();
        let animated = |sp: &Node| sp.children().any(|c| !c.name.eq_ignore_ascii_case("material"));
        fn walk(n: &Node, d: &mut LoadDraws, animated: &dyn Fn(&Node) -> bool) {
            if n.name.eq_ignore_ascii_case("view")
                && n.value(0).and_then(Value::as_str).is_some_and(|v| ["decal", "sprite", "halo", "m2halo"].iter().any(|k| v.eq_ignore_ascii_case(k)))
            {
                if n.child("sprite").is_some_and(animated) {
                    d.sprite_views += 1;
                }
            } else if n.name.eq_ignore_ascii_case("fx") {
                for c in n.children().filter(|c| c.name.eq_ignore_ascii_case("sprite")) {
                    if c.child("sprite").is_some_and(animated) {
                        d.sprite_views += 1;
                        d.fx_sprites += 1;
                    }
                }
            } else if n.name.eq_ignore_ascii_case("creatures_anim") {
                d.creatures_anim = true;
            } else if n.name.eq_ignore_ascii_case("script") {
                if n.child("class").and_then(|c| c.value(0)).and_then(Value::as_str).is_some_and(|c| c.eq_ignore_ascii_case("start_2_rnd_anim_frame")) {
                    d.script_rand = true;
                }
            }
            for c in n.children() {
                walk(c, d, animated);
            }
        }
        for n in doc.nodes() {
            walk(n, &mut d, &animated);
        }
        d
    }
}

/// The first node named `name` at any depth, in file order.
fn find_node<'a>(nodes: &'a [Node], name: &str) -> Option<&'a Node> {
    for n in nodes {
        if n.name.eq_ignore_ascii_case(name) {
            return Some(n);
        }
        if let Some(f) = n.children().find_map(|c| find_node(std::slice::from_ref(c), name)) {
            return Some(f);
        }
    }
    None
}

impl Defs {
    pub fn new(vfs: &Vfs) -> Defs {
        let shops = m2_game::economy::trading::Shops::load(vfs).ok();
        let mut temp_actions: HashMap<String, Vec<String>> = HashMap::new();
        for sh in shops.iter().flat_map(|s| s.shops.iter()) {
            for c in sh.list(m2_game::economy::trading::CommodityType::TemporaryAction) {
                if let m2_game::economy::trading::CommodityKind::TemporaryAction { action, .. } = &c.kind {
                    temp_actions.entry(sh.entity_id.to_ascii_lowercase()).or_default().push(action.to_ascii_lowercase());
                }
            }
        }
        let rest_healing_time = shops
            .as_ref()
            .and_then(|s| {
                s.shops.iter().flat_map(|sh| sh.list(m2_game::economy::trading::CommodityType::Rest)).find_map(|c| match c.kind {
                    m2_game::economy::trading::CommodityKind::Rest { healing_time, .. } => healing_time,
                    _ => None,
                })
            })
            .unwrap_or(5.0);
        Defs {
            index: m2_render::scene::DefIndex::new(vfs),
            rpg: RpgTable::load(vfs).ok(),
            cache: HashMap::new(),
            load_draws: HashMap::new(),
            actions: ActionsDb::load(vfs).unwrap_or_default(),
            perks: Rc::new(PerkDb::load(vfs).unwrap_or_default()),
            decour: Rc::new(Decour::load(vfs).unwrap_or_default()),
            bottles: Rc::new(Bottles::load(vfs)),
            perk_items: Rc::new(m2_game::items::PerkItems::load(vfs)),
            rest_healing_time,
            temp_actions,
        }
    }

    /// The `.def` file of an entity type.
    pub fn path(&self, name: &str) -> Option<&str> {
        self.index.path(&name.to_ascii_lowercase())
    }

    /// [`LoadDraws`] of an entity type's `.def` (none for a type without one).
    pub fn load_draws(&mut self, vfs: &Vfs, name: &str) -> LoadDraws {
        let key = name.to_ascii_lowercase();
        if let Some(d) = self.load_draws.get(&key) {
            return *d;
        }
        let d = self
            .index
            .path(&key)
            .and_then(|p| vfs.read(p).ok())
            .and_then(|b| m2_sdl::parse(&m2_def::expand_includes(vfs, self.index.path(&key).unwrap_or(""), &b)).ok())
            .map(|doc| LoadDraws::parse(&doc))
            .unwrap_or_default();
        self.load_draws.insert(key, d);
        d
    }

    /// A def already loaded.
    pub fn peek(&self, name: &str) -> Option<Rc<DefData>> {
        self.cache.get(&name.to_ascii_lowercase()).cloned().flatten()
    }

    pub fn get(&mut self, vfs: &Vfs, name: &str) -> Option<Rc<DefData>> {
        let key = name.to_ascii_lowercase();
        if let Some(d) = self.cache.get(&key) {
            return d.clone();
        }
        let d = self.load(vfs, &key).map(Rc::new);
        self.cache.insert(key, d.clone());
        d
    }

    fn load(&self, vfs: &Vfs, name: &str) -> Option<DefData> {
        let path = self.index.path(name)?.to_owned();
        let def = EntityDef::load(vfs, &path, self.rpg.as_ref()).ok()?;
        let dir = path.rsplit_once('/').map_or("", |p| p.0).to_owned();
        let stem = path.rsplit('/').next().unwrap_or("").trim_end_matches(".def").to_owned();
        let mdl = vfs.read(&format!("{dir}/{stem}.mdl")).ok().and_then(|d| m2_sdl::parse(&d).ok());
        let scale = def.nodes.iter().filter_map(m2_render::scene::def_scale_of).last().unwrap_or(1.0);
        let mut volumes = Vec::new();
        let mut attack_points = Vec::new();
        let mut missile_point = None;
        let mut missile_points = Vec::new();
        let mut chest_point = None;
        let mut doors: Vec<(i64, [f32; 3])> = Vec::new();
        let (obstacles, door) = match &mdl {
            Some(doc) => {
                let sk = Skeleton::parse(doc);
                volumes = sel_volumes(doc, &sk, scale);
                let world = sk.world();
                for (b, w) in sk.bones.iter().zip(&world) {
                    if b.name.contains("door_p") {
                        let level = m2_world::pieces::level_from_name(&b.name) as i64;
                        if !doors.iter().any(|(l, _)| *l == level) {
                            doors.push((level, w.pos.map(|v| v * scale)));
                        }
                    }
                }
                let door = doors.iter().find(|(l, _)| *l == 0).map(|(_, p)| *p);
                for (b, w) in sk.bones.iter().zip(&world) {
                    let n = b.name.to_ascii_lowercase();
                    if missile_point.is_none() && n == "p_missile" {
                        missile_point = Some(w.pos.map(|v| v * scale));
                    }
                    if chest_point.is_none() && n == "chest_fx_point" {
                        chest_point = Some(w.pos.map(|v| v * scale));
                    }
                    if n.contains("p_missile") {
                        let level = n.find("_l").and_then(|i| n.as_bytes().get(i + 2)).filter(|c| c.is_ascii_digit()).map_or(0, |c| c - b'0');
                        missile_points.push((level, w.pos.map(|v| v * scale)));
                    }
                    if n.contains("attack_p") {
                        let level = n.find("_l").and_then(|i| n.as_bytes().get(i + 2)).filter(|c| c.is_ascii_digit()).map_or(0, |c| c - b'0');
                        attack_points.push((level, w.pos.map(|v| v * scale)));
                    }
                }
                let mut obstacles = zone_obstacles(doc);
                for o in &mut obstacles {
                    for v in &mut o.verts {
                        *v = V2::new(v.x * scale, v.y * scale);
                    }
                }
                (obstacles, door)
            }
            None => (Vec::new(), None),
        };
        let radius = obstacles.iter().flat_map(|o| o.verts.iter()).map(|v| (v.x * v.x + v.y * v.y).sqrt()).fold(0.0f32, f32::max);
        let select_area = mdl.as_ref().and_then(|doc| zone_area(doc, "selection_area").or_else(|| zone_area(doc, "build_area"))).map(|a| a.map(|v| v * scale));
        let build_area = mdl.as_ref().and_then(|doc| zone_area(doc, "build_area")).map(|a| a.map(|v| v * scale));
        let build_axis = mdl.as_ref().and_then(|doc| zone_axis(doc, "build_area")).unwrap_or([1.0, 0.0]);
        let spawner = def.component("spawner_extender").map(|n| {
            let s = |k: &str| n.child(k).and_then(|c| c.value(0)).and_then(Value::as_str).unwrap_or("").to_owned();
            (s("spawn_progs"), s("global_spawn_progs"))
        });
        let generator = def.component("TreasuresGenerator").map(|n| {
            let mut g = TreasuresGenerator::default();
            g.load(n);
            g
        });
        let hero = def.classes.iter().any(|c| c.eq_ignore_ascii_case("hero"));
        let level = level_of(&def);
        let upgrades = def.component("Upgrades").map(m2_game::buildings::upgrades::UpgradesDef::from_node);
        let slot_values: Vec<f32> = upgrades.as_ref().map(|u| u.slots.iter().map(|s| s.building_value).collect()).unwrap_or_default();
        let mut actions: Vec<ActionDef> = actions_of(&def).iter().filter_map(|a| self.actions.get(a).cloned()).collect();
        let mut actions_on = vec![true; actions.len()];
        for name in upgrades.iter().flat_map(|u| u.slots.iter()).flat_map(|s| s.add_action.iter()) {
            if !actions.iter().any(|a| a.name.eq_ignore_ascii_case(name)) {
                if let Some(a) = self.actions.get(name) {
                    actions.push(a.clone());
                    actions_on.push(false);
                }
            }
        }
        // Temporary actions the building can buy (0x70d110 when bought),
        // switched off until then.
        for name in self.temp_actions.get(&def.name.to_ascii_lowercase()).into_iter().flatten() {
            if !actions.iter().any(|a| a.name.eq_ignore_ascii_case(name)) {
                if let Some(a) = self.actions.get(name) {
                    actions.push(a.clone());
                    actions_on.push(false);
                }
            }
        }
        // Actions a hero can buy (CommodityAction, BuyActionOrderCallback
        // 0x585ac0 -> ActionManager::Add 0x70d110): every action whose
        // `Units` list names this def (0x70c7b0), switched off until bought.
        let mut buyable: Vec<&ActionDef> = self.actions.actions.values().filter(|a| a.units.iter().any(|u| u.eq_ignore_ascii_case(&def.name))).collect();
        buyable.sort_by(|a, b| a.name.cmp(&b.name));
        for a in buyable {
            if !actions.iter().any(|x| x.name.eq_ignore_ascii_case(&a.name)) {
                actions.push(a.clone());
                actions_on.push(false);
            }
        }
        let items = initial_items(&def);
        let item_cache = cache_of(&items, &self.decour);
        let anims = if actions.is_empty() { AttackAnims::default() } else { AttackAnims::load(vfs, &def) };
        let corpse_ms = corpse_ms(vfs, &def, &anims);
        let view_radius = m2_game::targets::data::sensor(&def).map_or(0.0, |s| s.view_radius);
        let max_health = def.rpg.as_ref().map_or(100.0, |r| rpg_of(r, hero, level.level).max_health()).max(1.0);
        Some(DefData {
            actor: def.nodes.iter().any(|n| n.name.eq_ignore_ascii_case("actor")),
            name: def.name.clone(),
            dir,
            classes: def.classes.clone(),
            flags: def
                .nodes
                .iter()
                .filter(|n| n.name.eq_ignore_ascii_case("flags"))
                .flat_map(|n| n.values().filter_map(|v| v.as_str().map(str::to_string)))
                .collect(),
            mover: def.mover,
            max_health,
            rpg: def.rpg.clone(),
            hero,
            name_ext: def.component("Name").is_some(),
            fall_cylinder: mdl.as_ref().and_then(|doc| {
                doc.nodes().filter(|n| n.name.eq_ignore_ascii_case("volumes")).flat_map(|z| z.children()).find_map(|v| v.child("cylinder").map(floats).filter(|c| c.len() >= 2).map(|c| [c[0], c[1]]))
            }),
            polyhedra: mdl.as_ref().map_or_else(Vec::new, |doc| {
                doc.nodes()
                    .filter(|n| n.name.eq_ignore_ascii_case("volumes"))
                    .flat_map(|z| z.children())
                    .filter_map(|v| v.child("polyhedron").and_then(|c| c.value(0)).and_then(Value::as_str).and_then(m2_game::buildings::spawn::effects::Polyhedron::from_hex))
                    .collect()
            }),
            // Late-starting ones draw their delay instead (0x71c000).
            fx_defaults: def.components("FXAttachment").filter(|n| fx_delay(n).is_none()).flat_map(|n| n.children()).filter(|c| c.name.eq_ignore_ascii_case("defaults")).count() as u32,
            fx_delays: def.components("FXAttachment").filter_map(fx_delay).collect(),
            idle: m2_game::combat::IdleAnims::load(vfs, &def),
            level,
            actions,
            mana: def.component("Mana").is_some(),
            emotions: def.nodes.iter().any(|n| n.name.eq_ignore_ascii_case(".emotiocons")),
            knockback: def.component("Knockback").is_some(),
            sewers: def.component("Sewers").is_some(),
            action_manager: def.component("ActionManager").is_some(),
            default_perks: {
                fn walk(n: &m2_sdl::Node, out: &mut Vec<String>) {
                    for c in n.children() {
                        if c.name.eq_ignore_ascii_case("perkinstance") {
                            if let Some(v) = c.value(0).and_then(|v| v.as_str()) {
                                out.push(v.to_owned());
                            }
                        } else {
                            walk(c, out);
                        }
                    }
                }
                let mut out = Vec::new();
                for n in &def.nodes {
                    walk(n, &mut out);
                }
                out
            },
            anims,
            view_radius,
            behaviour: EntityBehaviour::from_def(&def),
            spawner,
            generator,
            obstacles,
            select_area,
            build_area,
            build_axis,
            sel_volumes: volumes,
            door,
            doors,
            attack_points,
            missile_point,
            missile_points,
            chest_point,
            radius,
            scale,
            fog: m2_render::fog::FogDef::load(vfs, Some(&path)),
            upgrades,
            items,
            item_cache,
            purchaser: m2_game::targets::data::purchaser(&def),
            actions_on,
            target_manager: m2_game::targets::data::hero_target_manager(&def),
            monster_tm: m2_game::targets::data::hero_monster_target_manager(&def),
            prime_cost: find_node(&def.nodes, "entityprimecost")
                .map_or(0.0, |n| {
                    let mut p = m2_game::economy::rewards::EntityPrimeCost::default();
                    p.load(n);
                    p.cost
                }),
            safety_emitter: m2_game::targets::data::safety_emitter(&def),
            loot_pickup: def.component("LootPickup").is_some(),
            parts_builder: def.component("parts_builder").is_some(),
            grave: def.component("grave_extender").is_some(),
            corpse_ms,
            // Both blocks sit inside a component (`Building`, the unit's).
            card_classes: def.nodes.iter().find_map(|n| n.child("PersonalCashCard")).and_then(|n| n.child("Classes")).map(|c| c.values().filter_map(Value::as_str).map(|s| s.to_ascii_lowercase()).collect()).unwrap_or_default(),
            tax_card_classes: def.nodes.iter().find_map(|n| n.child("TaxCashCard")).and_then(|n| n.child("Classes")).map(|c| c.values().filter_map(Value::as_str).map(|s| s.to_ascii_lowercase()).collect()).unwrap_or_default(),
            has_tax_card: def.nodes.iter().any(|n| n.child("TaxCashCard").is_some()),
            has_personal_card: def.nodes.iter().any(|n| n.child("PersonalCashCard").is_some()),
            tax_card_get: def.nodes.iter().find_map(|n| n.child("TaxCashCard")).is_some_and(|n| n.child("CanGetFromCard").is_some()),
            accepts_tax: def
                .nodes
                .iter()
                .find_map(|n| n.child("CashMachine").or_else(|| n.child("CastleCashMachine")))
                .and_then(|n| n.child("Base"))
                .and_then(|n| n.child("AcceptableCards"))
                .and_then(|n| n.child("Tax"))
                .map(|c| c.values().filter_map(Value::as_str).map(|s| s.to_ascii_lowercase()).collect())
                .unwrap_or_default(),
            machine: if def.nodes.iter().any(|n| n.child("CastleCashMachine").is_some()) {
                2
            } else if def.nodes.iter().any(|n| n.child("CashMachine").is_some()) {
                1
            } else {
                0
            },
            accepts_personal: def
                .nodes
                .iter()
                .find_map(|n| n.child("CashMachine").or_else(|| n.child("CastleCashMachine")))
                .and_then(|n| n.child("Base"))
                .and_then(|n| n.child("AcceptableCards"))
                .and_then(|n| n.child("Personal"))
                .map(|c| c.values().filter_map(Value::as_str).map(|s| s.to_ascii_lowercase()).collect())
                .unwrap_or_default(),
            grave_name: def.component("IDeath.UnitDeath").and_then(|d| d.child("grave_name")).and_then(|c| c.value(0)).and_then(Value::as_str).is_some_and(|s| !s.is_empty()),
            black_out_ms: def.component(".black_out").and_then(|n| m2_game::sdl::f32_of(n, "time")).map(|t| (t * 1000.0) as i64),
            guard_point: def.component("guard_point").map(|n| {
                let f = |k: &str| n.child(k).and_then(|c| c.value(0)).and_then(Value::as_f64).map(|v| v as f32);
                let mut gp = m2_game::tasks::misc::GuardPoint::default();
                gp.load(f("deltaangle"), f("startangle"), f("zoneradius"), f("guardradius"));
                gp
            }),
            building_value: def.component("building").and_then(|n| n.child("building_value")).and_then(|c| c.value(0)).and_then(Value::as_f64).unwrap_or(0.0) as f32,
            slot_values,
            permit_body: m2_game::defs::zones(&def).iter().any(|z| z.permit.iter().any(|p| p.eq_ignore_ascii_case("body"))),
            citizens: find_node(&def.nodes, ".citizen_options").map(|n| m2_game::behaviour::data::CitizenOptionsDef::parse(n).infos).unwrap_or_default(),
            home: def.component("home").is_some(),
            crowd: def.component("entityspawner").and_then(super::caravan::Crowd::from_node),
            splash: {
                // SplashHitProperty (`splash_hit`, ctor 0x566530, reader
                // 0x566770): fx `name` on bone `place`, by default
                // `blood_splash` on `chest_fx_point`; 14 unit defs and three
                // property incs set it (`.splash_hit`), `name ""` = none.
                let n = find_node(&def.nodes, ".splash_hit");
                let get = |k: &str| n.and_then(|n| n.child(k)).and_then(|c| c.value(0)).and_then(Value::as_str).map(str::to_owned);
                (get("name").unwrap_or_else(|| "blood_splash".into()), get("place").unwrap_or_else(|| "chest_fx_point".into()))
            },
        })
    }
}

/// A dead unit's stay in ms, from its `IDeath.UnitDeath` block. UnitDeath
/// (phases 0x553090, tick 0x553e90 [O]) plays the death clip (phase 1, until
/// the FSM's FINAL_DEATH notify), then phase 2 for `unit_putrefaction`
/// seconds (+0x28); without a `grave_name` it goes to phase 7 (gone),
/// otherwise through phases 6, 4 and 5 (`grave_alive`,
/// `grave_putrefaction`, `grave_resurrection`: +0x38, +0x30, +0x34) to 7.
/// A lair or a spawner counts the unit until phase 7 (0x68bbf0). The death
/// clip is the `death` / `death_anim` tagged clip's duration plus 0.2 s
/// (the pose blend; [R] single_03: guard 4.33 s, skeleton 30.6 s, serpent
/// 29.1 s, zombie 30.4 s from death to gone); 3 s without one [R].
pub fn corpse_ms(vfs: &Vfs, def: &EntityDef, anims: &AttackAnims) -> i64 {
    const DEFAULT: i64 = 8000;
    let Some(d) = def.component("IDeath.UnitDeath") else { return DEFAULT };
    let grave = d.child("grave_name").and_then(|c| c.value(0)).and_then(Value::as_str).is_some_and(|s| !s.is_empty());
    let mut phase = HashMap::new();
    if let Some(lp) = d.child("long_phases") {
        let v: Vec<&Value> = lp.values().collect();
        for p in v.chunks(2) {
            if let [k, t] = p {
                if let (Some(k), Some(t)) = (k.as_str(), t.as_f64()) {
                    phase.insert(k.to_ascii_lowercase(), t);
                }
            }
        }
    }
    let at = |k: &str| phase.get(k).copied().unwrap_or(0.0);
    let own;
    let anims = if anims.by_tag.is_empty() {
        own = AttackAnims::load(vfs, def);
        &own
    } else {
        anims
    };
    let clip = ["death", "death_anim"].iter().find_map(|t| anims.by_tag.get(*t).and_then(|c| c.first())).map_or(2.8, |c| c.duration);
    let mut s = clip + 0.2 + at("unit_putrefaction");
    if grave {
        s += at("grave_alive") + at("grave_putrefaction") + at("grave_resurrection");
    }
    (s * 1000.0).round() as i64
}
