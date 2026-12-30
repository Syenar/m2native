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
    /// Has a `"Unit"` extender (Game::Unit 0x716590, index 0x415170; the item
    /// 0x43d120 reads it for a click's card flag).
    pub unit_ext: bool,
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
    /// Each AnimationsFSM subset's idle state like `idle`, by subset index
    /// (the `WorkSubset`'s is `idle`; `idle_fight`, `ag_idle` with no
    /// `{random}`, draws nothing).
    pub idle_sets: Vec<Option<m2_game::combat::IdleAnims>>,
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
    /// The def has an `m2sensor` extender (Game::AI::Vision::Sensor), which
    /// joins the infrequent quant manager's 0.5 s game-time sections on
    /// notify 7 (0x52a9b0) [O].
    pub sensor: bool,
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
    /// Obstacle outlines from the model's `zones` (model space), with the
    /// def's obstacle class.
    pub obstacles: Vec<Outline>,
    /// The obstacles' vertices as the model gives them, before the def's
    /// scale: the game transforms these by the entity matrix, which
    /// carries the scale (one rounding, not two).
    pub obstacles_raw: Vec<Vec<V2>>,
    /// The path network of the def's `pathprofile` (`nav::NETWORKS`
    /// index; DEFAULT's "medium" without one).
    pub path_net: usize,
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
    /// The `build_area` obb2's extents as the model gives them, without the
    /// def's scale: the place finder's probe box (BuildAreaStorage, filled
    /// by 0x545010 from a probe spawned at (100000, 0)) [R rnd-3120: with
    /// the scale AllowedZone rejects four of the game's places; why the
    /// probe's zone is unscaled is not traced [I]].
    pub build_ext_raw: Option<[f32; 2]>,
    /// The model's `{zones {area NAME {obb2 {center} {extent} {axis}}}}`
    /// zones: centre x, y and extents scaled by the def's scale, axis x, y
    /// (centre x, y, axis x, y, extent x, y). Each is a scene storage area
    /// of category 0 (an eObb2, geometry.dll vtable 0x10021ea0) [R
    /// anim13-13568 'st'; O].
    pub zone_obbs: Vec<[f32; 6]>,
    /// The model's `{"volumes" ...}` boxes the cursor picks by (`VA_SELECT`,
    /// 0x577cd0).
    pub sel_volumes: Vec<SelVolume>,
    /// Every model volume's boundary points (`xEntity::GetBoundaryPoints`
    /// with VA_NONE, scene.dll 0x10091ce0), model space in the bind pose,
    /// the def scale applied: see [`boundary_points`]. A polyhedron's
    /// points move once its type loads ([`DefData::recentre_polyhedra`]).
    pub boundary: std::cell::RefCell<Vec<[f32; 3]>>,
    /// Per `polyhedra` entry: where its vertices start in `boundary` and
    /// the volume's frame into model space (scale applied).
    pub poly_frames: Vec<(usize, m2_world::Matrix34)>,
    /// A unit's skeleton, clips and volumes for its posed boundary box
    /// ([`super::pose`]).
    pub pose: Option<Rc<super::pose::PoseModel>>,
    /// Its `zones` extender comes before its `FSM.AnimationsFSM` (the
    /// order the entity quants its extenders, [`Defs::quant_slots`]): its
    /// box is made before the FSM's requests of the quant.
    pub zones_first: bool,
    /// A `creatures_anim` extender's block and clips ([`super::creatures`]).
    pub creature: Option<Rc<super::creatures::CreatureDef>>,
    /// The def has a `zones` extender, so the entity has its own area in
    /// the scene storage (eZones; see m2_sim::storage).
    pub has_zones: bool,
    /// The model's bones in the bind pose (lower-case name, world matrix,
    /// unscaled), for pieces linked to them.
    pub bones: HashMap<String, m2_world::Matrix34>,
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
    /// `xEntity::Radius` (scene.dll 0x1005df10) [O]: the `zones`
    /// extender's +0xbc times the scale (+0x60), else 0.5 times the scale.
    /// +0xbc is `eZones::UpdateRadius` (0x10097c30): the model's VISIBLE
    /// volume boundary points (CONTACT ones when there are none) through
    /// the entity matrix, `xGeometry::CalculateRadius` (geometry.dll
    /// 0x10017c30: the largest |(x, y)|), 0.5 without points. The port takes
    /// the selecting volume boxes in the bind pose [I: the volumes' own
    /// visible/contact abilities and the pose at the first call are not
    /// modelled]. `eZone::Inside` (0x100dc450) tests this circle.
    pub zone_radius: f32,
    /// The def has an `EntityNationality` extender (the kingdom; Change
    /// fraction 0x697e20 sets only entities with one, index 0x40fcf0) [O].
    pub nationality: bool,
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
    /// The `IDeath.UnitDeath` phase timers: see [`UnitDeath`].
    pub death: UnitDeath,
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
    /// ePolyhedron::Load (traceable 0x10008410) [O]: after its 16 random
    /// points the shape's vertices move by the points' mean (`means`, one
    /// per `polyhedra` entry, in order), and with them its boundary points
    /// (GetBoundaryPoints 0x10008390 walks the moved vertices).
    pub fn recentre_polyhedra(&self, means: &[[f32; 3]]) {
        let mut b = self.boundary.borrow_mut();
        for ((p, (at, frame)), m) in self.polyhedra.iter().zip(&self.poly_frames).zip(means) {
            for (k, v) in p.verts.iter().enumerate() {
                if let Some(o) = at.checked_add(k).and_then(|i| b.get_mut(i)) {
                    *o = frame.transform([v[0] - m[0], v[1] - m[1], v[2] - m[2]]);
                }
            }
        }
    }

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
    /// The volume's name in the model (`selection_box1`).
    pub name: String,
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
        let name = v.name.clone();
        let mut local = m2_world::Matrix34::IDENTITY;
        if let Some(f) = v.child("matrix34").map(floats).filter(|f| f.len() >= 12) {
            local.rows = [[f[0], f[1], f[2]], [f[3], f[4], f[5]], [f[6], f[7], f[8]]];
            local.pos = [f[9], f[10], f[11]];
        } else if let Some(f) = v.children().find(|c| c.name.eq_ignore_ascii_case("position")).map(floats).filter(|f| f.len() >= 3) {
            local.pos = [f[0], f[1], f[2]];
        }
        let bw = sk.find(&bone).and_then(|i| world.get(i).copied()).unwrap_or(m2_world::Matrix34::IDENTITY);
        out.push(SelVolume { name, bone, local, rest: local.then(&bw).then(&k), half: [b[0] * 0.5, b[1] * 0.5, b[2] * 0.5] });
    }
    out
}

/// Every model volume's boundary points (scene.dll 0x10091ce0 with VA_NONE:
/// all volumes, each through its bone's and its own frame) [O], each shape
/// as traceable.dll gives them [O, REA]:
/// - `box X Y Z`: the 8 corners of the box of that size centred on the
///   frame (eBox 0x10009910 doubles the stored half sizes);
/// - `cylinder R H`: (R cos a, R sin a, -h) and (.., +h) for a = k 0.62831855,
///   k = 9 down to 0 (eCylinder 0x1000a990: +0x3c and +0x38) [I: R the
///   radius and h = H / 2, as the trees' `position` z is H / 2];
/// - `sphere R`: [I] the six points ±R on the axes (eSphere 0x10006b70 takes
///   the vertices of the geosphere `SelectGS(R)` picks, scaled by R; only 4
///   of the shipped models' 8,370 volumes are spheres);
/// - `{polyhedron "hex"}`: its vertices (ePolyhedron 0x10008390 walks the
///   vertex vector at +0x50) [O; I: that vector is the `VERT` chunk].
pub fn boundary_points(doc: &m2_sdl::Document, sk: &Skeleton, scale: f32) -> Vec<[f32; 3]> {
    boundary_points_posed(doc, sk, scale, &sk.world())
}

/// [`boundary_points`] with the skeleton's bones at `world` (model-space
/// bone matrices of a pose, [`Skeleton::world_with`]).
pub fn boundary_points_posed(doc: &m2_sdl::Document, sk: &Skeleton, scale: f32, world: &[m2_world::Matrix34]) -> Vec<[f32; 3]> {
    let k = m2_world::Matrix34 { rows: [[scale, 0.0, 0.0], [0.0, scale, 0.0], [0.0, 0.0, scale]], pos: [0.0; 3] };
    let mut out = Vec::new();
    for v in doc.nodes().filter(|n| n.name.eq_ignore_ascii_case("volumes")).flat_map(|z| z.children()) {
        let bone = v.children().find(|c| c.name.eq_ignore_ascii_case("bone")).and_then(|c| c.value(0)).and_then(Value::as_str).unwrap_or("");
        let bw = sk.find(bone).and_then(|i| world.get(i).copied()).unwrap_or(m2_world::Matrix34::IDENTITY);
        let frame = volume_frame(v).then(&bw).then(&k);
        out.extend(boundary_points_of(v).into_iter().map(|p| frame.transform(p)));
    }
    out
}

/// For each `{polyhedron}` volume (file order), where its points start in
/// [`boundary_points`]'s list and its frame into model space.
fn polyhedron_frames(doc: &m2_sdl::Document, sk: &Skeleton, scale: f32) -> Vec<(usize, m2_world::Matrix34)> {
    let world = sk.world();
    let k = m2_world::Matrix34 { rows: [[scale, 0.0, 0.0], [0.0, scale, 0.0], [0.0, 0.0, scale]], pos: [0.0; 3] };
    let (mut at, mut out) = (0, Vec::new());
    for v in doc.nodes().filter(|n| n.name.eq_ignore_ascii_case("volumes")).flat_map(|z| z.children()) {
        let n = boundary_points_of(v).len();
        // As `DefData::polyhedra` lists them; a volume whose points come
        // from another shape keeps them (start usize::MAX).
        if v.child("polyhedron").and_then(|c| c.value(0)).and_then(Value::as_str).and_then(m2_game::buildings::spawn::effects::Polyhedron::from_hex).is_some() {
            let own = ["box", "cylinder", "sphere"].iter().all(|s| !v.children().any(|c| c.name.eq_ignore_ascii_case(s)));
            let at = if own { at } else { usize::MAX };
            let bone = v.children().find(|c| c.name.eq_ignore_ascii_case("bone")).and_then(|c| c.value(0)).and_then(Value::as_str).unwrap_or("");
            let bw = sk.find(bone).and_then(|i| world.get(i).copied()).unwrap_or(m2_world::Matrix34::IDENTITY);
            out.push((at, volume_frame(v).then(&bw).then(&k)));
        }
        at += n;
    }
    out
}

/// A model volume's own frame (`matrix34`, or `position` alone).
pub fn volume_frame(v: &m2_sdl::Node) -> m2_world::Matrix34 {
    let child = |name: &str| v.children().find(|c| c.name.eq_ignore_ascii_case(name));
    let mut local = m2_world::Matrix34::IDENTITY;
    if let Some(f) = child("matrix34").map(floats).filter(|f| f.len() >= 12) {
        local.rows = [[f[0], f[1], f[2]], [f[3], f[4], f[5]], [f[6], f[7], f[8]]];
        local.pos = [f[9], f[10], f[11]];
    } else if let Some(f) = child("position").map(floats).filter(|f| f.len() >= 3) {
        local.pos = [f[0], f[1], f[2]];
    }
    local
}

/// A model volume's boundary points in its own frame (see
/// [`boundary_points`]).
pub fn boundary_points_of(v: &m2_sdl::Node) -> Vec<[f32; 3]> {
    let child = |name: &str| v.children().find(|c| c.name.eq_ignore_ascii_case(name));
    let mut pts: Vec<[f32; 3]> = Vec::new();
    if let Some(b) = child("box").map(floats).filter(|b| b.len() >= 3) {
        let h = [b[0] * 0.5, b[1] * 0.5, b[2] * 0.5];
        pts.extend((0..8).map(|i| [if i & 1 == 0 { -h[0] } else { h[0] }, if i & 2 == 0 { -h[1] } else { h[1] }, if i & 4 == 0 { -h[2] } else { h[2] }]));
    } else if let Some(c) = child("cylinder").map(floats).filter(|c| c.len() >= 2) {
        let (r, h) = (c[0], c[1] * 0.5);
        for i in (0..10).rev() {
            let a = (i as f32 * 0.62831855f32) as f64;
            let (sn, cs) = libm::sincos(a);
            let (x, y) = ((r as f64 * cs) as f32, (r as f64 * sn) as f32);
            pts.push([x, y, -h]);
            pts.push([x, y, h]);
        }
    } else if let Some(r) = child("sphere").map(floats).and_then(|f| f.first().copied()) {
        pts.extend([[r, 0.0, 0.0], [-r, 0.0, 0.0], [0.0, r, 0.0], [0.0, -r, 0.0], [0.0, 0.0, r], [0.0, 0.0, -r]]);
    } else if let Some(p) = child("polyhedron").and_then(|c| c.value(0)).and_then(Value::as_str).and_then(m2_game::buildings::spawn::effects::Polyhedron::from_hex) {
        pts.extend(p.verts);
    }
    pts
}

/// The `visible` and `contact` abilities the def's `volumes` extender
/// gives a model volume (`{"name" {able {visible 0}..{contact 1}}}`, `"*"`
/// for every volume; a later node wins). `None` where the def says nothing.
fn volume_ables(def: &EntityDef, name: &str) -> (Option<bool>, Option<bool>) {
    let (mut visible, mut contact) = (None, None);
    for v in def.nodes.iter().filter(|n| n.name.eq_ignore_ascii_case("volumes")).flat_map(|z| z.children()) {
        if !(v.name == "*" || v.name.eq_ignore_ascii_case(name)) {
            continue;
        }
        for a in v.children().filter(|c| c.name.eq_ignore_ascii_case("able")) {
            let flag = |k: &str| a.child(k).and_then(|c| c.value(0)).and_then(Value::as_f64).map(|x| x != 0.0);
            visible = flag("visible").or(visible);
            contact = flag("contact").or(contact);
        }
    }
    (visible, contact)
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
                    out.push(Outline { name, radius, verts, class: m2_sim::pather::obstacle::NONE });
                }
            } else if let Some(b) = o.child("obb2") {
                let get = |k: &str| b.child(k).map(floats).unwrap_or_default();
                let (c, e, a) = (get("center"), get("extent"), get("axis"));
                if c.len() >= 2 && e.len() >= 2 && a.len() >= 2 {
                    let l = (a[0] * a[0] + a[1] * a[1]).sqrt().max(1e-6);
                    let (ax, ay) = (a[0] / l, a[1] / l);
                    let (px, py) = (-ay, ax);
                    let corner = |sx: f32, sy: f32| V2::new(c[0] + sx * e[0] * ax + sy * e[1] * px, c[1] + sx * e[0] * ay + sy * e[1] * py);
                    out.push(Outline { name, radius: 0.0, verts: vec![corner(-1.0, -1.0), corner(1.0, -1.0), corner(1.0, 1.0), corner(-1.0, 1.0)], class: m2_sim::pather::obstacle::NONE });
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

/// Every `{area NAME {obb2 ...}}` zone of a model: centre and extents
/// times `scale`, the axis (default (1, 0)).
fn zone_obbs(doc: &m2_sdl::Document, scale: f32) -> Vec<[f32; 6]> {
    doc.nodes()
        .filter(|n| n.name.eq_ignore_ascii_case("zones"))
        .flat_map(|z| z.children())
        .filter(|a| a.name.eq_ignore_ascii_case("area"))
        .filter_map(|a| {
            let b = a.child("obb2")?;
            let get = |k: &str| b.child(k).map(floats).filter(|v| v.len() >= 2);
            let (c, e) = (get("center")?, get("extent")?);
            let ax = get("axis").unwrap_or(vec![1.0, 0.0]);
            Some([c[0] * scale, c[1] * scale, ax[0], ax[1], e[0] * scale, e[1] * scale])
        })
        .collect()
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
    /// A `zones` extender (xEntity::eZones) among the def's extenders.
    pub zones: bool,
    /// The entity is quanted: some extender asks for the quant event
    /// (`eEntity::UpdateQuantUsage` scene 0x10003db0 looks for an active
    /// event-9 subscriber, FUN_10059670 [O]). eZones subscribes passively
    /// (`Notify(9, 2)` in its OnNotify 0x10098cd0 [O]), so a `zones`
    /// alone does not quant an entity. Which extenders subscribe actively
    /// is read from the def's extender names: every one but those of
    /// [`PASSIVE_EXTENDERS`] [R flatplay13-45840: of 13_giant_ogre's 479
    /// def types with zones the 440 with another extender are the
    /// zone-quanted ones, the 39 without are not; I: elsewhere].
    pub quanted: bool,
}

/// Extenders that do not quant their entity (trees, props, decor)
/// [R flatplay13-45840, see `LoadDraws::quanted`].
/// An extender that draws at its entity's quant (`Defs::quant_slots`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuantSlot {
    Zones,
    Anims,
    Behaviour,
}

pub const PASSIVE_EXTENDERS: [&str; 9] = ["entityclasses", "flags", "script", "simulator.pillar", "skeleton", "tree_extender", "volumes", "xform", "zones"];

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
        let active = |name: &str| !PASSIVE_EXTENDERS.iter().any(|p| name.eq_ignore_ascii_case(p));
        let ext = |f: &dyn Fn(&str) -> bool| doc.nodes().any(|n| if n.name.eq_ignore_ascii_case("entity") { n.children().any(|c| f(&c.name)) } else { f(&n.name) });
        d.zones = ext(&|n| n.eq_ignore_ascii_case("zones"));
        d.quanted = ext(&active);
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

    /// The bones of a building's `"structure" {place BONE PIECE}` in the
    /// def's order (the placer's order of its linked pieces).
    pub fn structure_bones(&self, vfs: &Vfs, name: &str) -> Vec<String> {
        let Some(doc) = self.path(name).and_then(|p| vfs.read(p).ok()).and_then(|b| m2_sdl::parse(&b).ok()) else { return Vec::new() };
        let Some(root) = doc.nodes().find(|n| n.name.eq_ignore_ascii_case("entity")) else { return Vec::new() };
        root.children()
            .filter(|c| c.name.eq_ignore_ascii_case("structure"))
            .flat_map(|st| st.children().filter(|c| c.name.eq_ignore_ascii_case("place")))
            .filter_map(|c| c.value(0).and_then(Value::as_str).map(str::to_owned))
            .collect()
    }

    /// The quanted extenders that draw at an entity's quant, in the def's
    /// order (first of each): the order they run in at each quant [R run L].
    pub fn quant_slots(&self, vfs: &Vfs, name: &str) -> Vec<QuantSlot> {
        let Some(doc) = self.path(name).and_then(|p| vfs.read(p).ok()).and_then(|b| m2_sdl::parse(&b).ok()) else { return Vec::new() };
        let Some(root) = doc.nodes().find(|n| n.name.eq_ignore_ascii_case("entity")) else { return Vec::new() };
        let mut out = Vec::new();
        for c in root.children() {
            let n = c.name.to_ascii_lowercase();
            let slot = if n == "zones" {
                QuantSlot::Zones
            } else if n == "fsm.animationsfsm" {
                QuantSlot::Anims
            } else if n.starts_with("behaviour.") {
                QuantSlot::Behaviour
            } else {
                continue;
            };
            if !out.contains(&slot) {
                out.push(slot);
            }
        }
        out
    }

    /// A def already loaded.
    pub fn peek(&self, name: &str) -> Option<Rc<DefData>> {
        self.cache.get(&name.to_ascii_lowercase()).cloned().flatten()
    }

    /// The `.def` path of a def name.
    pub fn def_path(&self, name: &str) -> Option<String> {
        self.index.path(name).map(str::to_owned)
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
        let zones_first = {
            let slots = self.quant_slots(vfs, name);
            let at = |q: QuantSlot| slots.iter().position(|s| *s == q);
            matches!((at(QuantSlot::Zones), at(QuantSlot::Anims)), (Some(z), Some(a)) if z < a)
        };
        let dir = path.rsplit_once('/').map_or("", |p| p.0).to_owned();
        let stem = path.rsplit('/').next().unwrap_or("").trim_end_matches(".def").to_owned();
        let mdl = vfs.read(&format!("{dir}/{stem}.mdl")).ok().and_then(|d| m2_sdl::parse(&d).ok());
        let scale = def.nodes.iter().filter_map(m2_render::scene::def_scale_of).last().unwrap_or(1.0);
        let mut volumes = Vec::new();
        let mut boundary = Vec::new();
        let mut poly_frames = Vec::new();
        let mut bones = HashMap::new();
        let mut attack_points = Vec::new();
        let mut missile_point = None;
        let mut missile_points = Vec::new();
        let mut chest_point = None;
        let mut doors: Vec<(i64, [f32; 3])> = Vec::new();
        let mut obstacles_raw = Vec::new();
        let pose_model = mdl.as_ref().filter(|_| def.mover.is_some()).and_then(|doc| super::pose::PoseModel::load(vfs, &def, &dir, doc, scale)).map(Rc::new);
        let idle = m2_game::combat::IdleAnims::load(vfs, &def);
        let (obstacles, door) = match &mdl {
            Some(doc) => {
                let sk = Skeleton::parse(doc);
                volumes = sel_volumes(doc, &sk, scale);
                boundary = boundary_points(doc, &sk, scale);
                poly_frames = polyhedron_frames(doc, &sk, scale);
                bones = sk.bones.iter().zip(sk.world()).map(|(b, w)| (b.name.to_ascii_lowercase(), w)).collect();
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
                // `ObstacleSelect` (scene 0x10097300): the def's
                // `ObstacleID`, numbered as set/obstacles.set lists it;
                // none or an unknown name is 0xFF (`ObstacleId` 0x10101520)
                // [O].
                let class = match m2_game::defs::obstacle(&def).map(|c| c.to_ascii_lowercase()).as_deref() {
                    Some("nothing") => m2_sim::pather::obstacle::NOTHING,
                    Some("fly_over") => m2_sim::pather::obstacle::FLY_OVER,
                    Some("destructable") => m2_sim::pather::obstacle::DESTRUCTABLE,
                    Some("no_pass") => m2_sim::pather::obstacle::NO_PASS,
                    _ => m2_sim::pather::obstacle::NONE,
                };
                obstacles_raw = obstacles.iter().map(|o| o.verts.clone()).collect();
                for o in &mut obstacles {
                    o.class = class;
                    for v in &mut o.verts {
                        *v = V2::new(v.x * scale, v.y * scale);
                    }
                }
                (obstacles, door)
            }
            None => (Vec::new(), None),
        };
        let radius = obstacles.iter().flat_map(|o| o.verts.iter()).map(|v| (v.x * v.x + v.y * v.y).sqrt()).fold(0.0f32, f32::max);
        // eZones::UpdateRadius 0x10097c30 [O]: the VISIBLE volumes' points,
        // the CONTACT ones when there are none, else 0.5. A volume the def
        // gives no ability is counted [I]. The caravan's three selection
        // boxes are neither (caravan.def), so its radius is 0.5 x 1.4: run
        // 4184 [R] fired skeleton_attack with the caravan 10.2 m from
        // spawn_skeleton1 (r 10), where the boxes' 3.9 m had fired it 2.6 s
        // early.
        let ables: Vec<(Option<bool>, Option<bool>)> = volumes.iter().map(|v| volume_ables(&def, &v.name)).collect();
        let tier = |pick: fn(&(Option<bool>, Option<bool>)) -> Option<bool>| -> Option<f32> {
            let picked: Vec<&SelVolume> = volumes.iter().zip(&ables).filter(|(_, a)| pick(a).unwrap_or(true)).map(|(v, _)| v).collect();
            (!picked.is_empty()).then(|| picked.iter().flat_map(|v| v.corners(&v.rest)).map(|c| (c[0] * c[0] + c[1] * c[1]).sqrt()).fold(0.0f32, f32::max))
        };
        let bound = tier(|a| a.0).or_else(|| tier(|a| a.1)).unwrap_or(0.0);
        // A `"structure"` def (xEntity::eStructureRoot, entity_structure_root
        // .cpp) answers UpdateRadius's notify 0x27 itself, which takes the
        // answer over the volumes (0x10097c30, handled bit 31) [O]: its
        // notify handler 0x1006d5a0 hands 0x1006ede0 the entity's (x, y)
        // and keeps the largest horizontal distance of any bone of the
        // skeleton (recursing from the root bone) [O]; xEntity::Radius
        // multiplies it by the scale. The castle's attack_p_07, 14.64 out,
        // gives 8.78: run r62-23120's castle bar width 178 at its eye [R].
        let structure_root = def.components("structure").any(|s| s.children().any(|c| c.name.eq_ignore_ascii_case("place")));
        let bound = if structure_root && !bones.is_empty() {
            bones.values().map(|w| (w.pos[0] * w.pos[0] + w.pos[1] * w.pos[1]).sqrt()).fold(0.0f32, f32::max)
        } else {
            bound
        };
        let zone_radius = if bound > 0.0 { bound } else { 0.5 } * scale;
        let select_area = mdl.as_ref().and_then(|doc| zone_area(doc, "selection_area").or_else(|| zone_area(doc, "build_area"))).map(|a| a.map(|v| v * scale));
        let build_area = mdl.as_ref().and_then(|doc| zone_area(doc, "build_area")).map(|a| a.map(|v| v * scale));
        let build_axis = mdl.as_ref().and_then(|doc| zone_axis(doc, "build_area")).unwrap_or([1.0, 0.0]);
        let build_ext_raw = mdl.as_ref().and_then(|doc| zone_area(doc, "build_area")).map(|a| [a[2], a[3]]);
        let zone_obbs = mdl.as_ref().map_or_else(Vec::new, |doc| zone_obbs(doc, scale));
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
        // The store's pp_03 hero actions stay in the list (their places
        // are saved per index) but out of the ActionManager (0x70d3d0).
        let mut actions_on: Vec<bool> = actions.iter().map(|a| !m2_game::combat::store_gated(&a.name)).collect();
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
        let death = UnitDeath::of(vfs, &def, &anims);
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
            unit_ext: def.component("Unit").is_some(),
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
            idle: idle.clone(),
            idle_sets: match pose_model.as_ref().and_then(|m| m.fsm.clone()) {
                Some(g) => (0..g.subsets.len() as u8)
                    .map(|k| {
                        if Some(k) == g.work_subset {
                            return idle.clone();
                        }
                        let s = g.work_state("idle", Some(k))?;
                        let mv = g.work_state("move", Some(k));
                        let pose = mv.and_then(|m| g.entry(m, "idle", Some(k))).map_or(String::new(), |p| g.states[p as usize].name.clone());
                        m2_game::combat::IdleAnims::load_state(vfs, &def, &g.states[s as usize].name, &pose)
                    })
                    .collect(),
                None => Vec::new(),
            },
            level,
            actions,
            mana: def.component("Mana").is_some(),
            emotions: def.nodes.iter().any(|n| n.name.eq_ignore_ascii_case(".emotiocons")),
            knockback: def.component("Knockback").is_some(),
            sensor: def.component("m2sensor").is_some(),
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
            obstacles_raw,
            select_area,
            build_area,
            build_axis,
            build_ext_raw,
            zone_obbs,
            sel_volumes: volumes,
            boundary: std::cell::RefCell::new(boundary),
            poly_frames,
            pose: pose_model,
            zones_first,
            creature: super::creatures::CreatureDef::load(vfs, &def, self.rpg.as_ref()).map(Rc::new),
            has_zones: def.component("zones").is_some(),
            bones,
            door,
            doors,
            attack_points,
            missile_point,
            missile_points,
            chest_point,
            zone_radius,
            nationality: def.component("EntityNationality").is_some(),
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
            death,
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
            path_net: find_node(&def.nodes, "pathprofile").and_then(|n| n.value(0)).and_then(Value::as_str).map_or(super::nav::MEDIUM, super::nav::network_of_profile),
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

/// The phase names of UnitDeath's timer table (0x9b97a0, by phase): the
/// `long_phases` keys (0x554590 looks a key up; 0x5546d0 stores its
/// seconds at +0x20 + 4 * phase) [O].
pub const DEATH_PHASES: [&str; 8] = ["unit_die", "unit_alive", "unit_putrefaction", "unit_resurrection", "grave_alive", "grave_putrefaction", "grave_resurrection", "soul"];

/// A unit's `IDeath.UnitDeath` block (Game::UnitDeath, ctor 0x552af0,
/// loader 0x5546d0) [O]: the seconds of each phase (`long_phases`, by
/// [`DEATH_PHASES`]; the ctor's defaults are -1 for phases 0, 1 and 7 and
/// 1 for the others) and whether `grave_name` names a tombstone. The
/// phase setter 0x553090 arms the phase timer (+0x40) at `now +
/// round(seconds * 1000)` (0x420760) for phases 2 (+0x28), 3 (+0x2c),
/// 4 (+0x30), 5 (+0x34) and 6 (+0x38).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UnitDeath {
    /// The def has the block (a unit without one stays [`NO_DEATH_MS`]).
    pub has: bool,
    /// `grave_name` is not empty (+0x50): phase 2 ends in a tombstone.
    pub grave: bool,
    /// Phase 0's length for a unit without a death animation (one with
    /// waits for FINAL_DEATH, `World::final_death`) and for a save below
    /// STATE_VERSION 48: the `death` / `death_anim` clip's duration plus
    /// 0.2 s (the pose blend), 2.8 s without one [I].
    pub clip_ms: i64,
    /// Each phase's timer, `round(seconds * 1000)`.
    pub phase_ms: [i64; 8],
}

/// How long a dead unit without a UnitDeath block stays [I].
pub const NO_DEATH_MS: i64 = 8000;

impl UnitDeath {
    pub fn of(vfs: &Vfs, def: &EntityDef, anims: &AttackAnims) -> UnitDeath {
        let mut secs = [-1.0f32, -1.0, 1.0, 1.0, 1.0, 1.0, 1.0, -1.0];
        let Some(d) = def.component("IDeath.UnitDeath") else {
            return UnitDeath { has: false, grave: false, clip_ms: NO_DEATH_MS, phase_ms: [0; 8] };
        };
        let grave = d.child("grave_name").and_then(|c| c.value(0)).and_then(Value::as_str).is_some_and(|s| !s.is_empty());
        if let Some(lp) = d.child("long_phases") {
            let v: Vec<&Value> = lp.values().collect();
            for p in v.chunks(2) {
                if let [k, t] = p {
                    if let (Some(k), Some(t)) = (k.as_str(), t.as_f64()) {
                        if let Some(i) = DEATH_PHASES.iter().position(|n| n.eq_ignore_ascii_case(k)) {
                            secs[i] = t as f32;
                        }
                    }
                }
            }
        }
        let own;
        let anims = if anims.by_tag.is_empty() {
            own = AttackAnims::load(vfs, def);
            &own
        } else {
            anims
        };
        let clip = ["death", "death_anim"].iter().find_map(|t| anims.by_tag.get(*t).and_then(|c| c.first())).map_or(2.8, |c| c.duration);
        UnitDeath { has: true, grave, clip_ms: ((clip + 0.2) * 1000.0).round() as i64, phase_ms: secs.map(|s| (s as f64 * 1000.0).round_ties_even() as i64) }
    }

    /// The phase after `phase` when its timer runs out (0x553e90) [O]: 0
    /// (the death clip) → 2 (putrefaction) → 7 (gone), or with a grave
    /// 2 → 6 (the tombstone rises) → 4 (it stands) → 5 (it sinks) → 7; 3
    /// (resurrection) → 1 (alive).
    pub fn next(&self, phase: u8) -> u8 {
        match phase {
            0 if !self.has => 7,
            0 => 2,
            2 if self.grave => 6,
            6 => 4,
            4 => 5,
            3 => 1,
            _ => 7,
        }
    }

    /// The timer a phase starts with (0x553090), in ms; 0 for phases
    /// without one.
    pub fn timer(&self, phase: u8) -> i64 {
        match phase {
            0 => self.clip_ms,
            2..=6 => self.phase_ms[phase as usize],
            _ => 0,
        }
    }

    /// A dead unit's stay from its death to phase 7, without the quants'
    /// lateness: every timer from the death clip on ([R] single_03: guard
    /// 4.33 s, skeleton 30.6 s, serpent 29.1 s, zombie 30.4 s from death to
    /// gone).
    pub fn total_ms(&self) -> i64 {
        let mut t = 0;
        let mut p = 0;
        while p != 7 {
            t += self.timer(p);
            p = self.next(p);
        }
        t
    }
}

