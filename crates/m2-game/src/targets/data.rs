//! Loaders for everything that configures targets, purchases, sensors and
//! the safety field, read from the player's install.
//!
//! - `/set/ai_hero_allure_factors.set` (0x4c12f0 -> 0x4c0fc0) and
//!   `/set/ai_hero_monster_allure_factors.set` (0x4c3a90 -> 0x4c38f0);
//! - per entity def: `HeroTargetManager` and `PurchaseManager` inside the
//!   hero behaviour block (HeroBehaviour ProcessLoad 0x4e6780),
//!   `HeroMonsterTargetManager` inside monster behaviours, `m2sensor`,
//!   `safety_emitter`;
//! - per map (.mi): `safety_field` and each kingdom's `defflagcosts`;
//! - `interface/cs/m2gameconst.con` for [`super::consts::Settings`].
//!
//! The engine compares some keys case-sensitively (`std::operator==`, e.g.
//! the monster `cl_dist`/`cl_danger`) and others without case; the
//! shipped files use the lowercase spellings, which both accept. These
//! loaders ignore case throughout.

use m2_def::EntityDef;
use m2_sdl::Node;
use m2_vfs::Vfs;

use super::allure::{HeroAllureFactors, HeroMonsterAllureFactors, HeroMonsterTargetManager, HeroTargetManager};
use super::consts::Settings;
use super::purchase::Purchaser;
use super::safety::{SafetyEmitter, SafetyFieldDef};
use super::sdl::{self, Token};
use super::sensor::{Sensor, Visor, VisorKind};

#[derive(Debug, thiserror::Error)]
pub enum DataError {
    #[error(transparent)]
    Vfs(#[from] m2_vfs::VfsError),
    #[error(transparent)]
    Sdl(#[from] m2_sdl::ParseError),
    #[error("{0}: no `{1}` block")]
    Missing(String, &'static str),
}

pub type Result<T> = std::result::Result<T, DataError>;

/// Path of the hero allure factors (`/set/ai_hero_allure_factors.set`).
pub const HERO_FACTORS: &str = "set/ai_hero_allure_factors.set";
/// Path of the monster allure factors.
pub const MONSTER_FACTORS: &str = "set/ai_hero_monster_allure_factors.set";
/// The console file with the shipped settings.
pub const GAME_CONST: &str = "interface/cs/m2gameconst.con";

fn set_f32(n: &Node, key: &str, out: &mut f32) {
    if let Some(v) = sdl::f32_of(n, key) {
        *out = v;
    }
}

fn read_nodes(vfs: &Vfs, path: &str) -> Result<Vec<Node>> {
    Ok(sdl::parse(&vfs.read(path)?)?)
}

/// The first block with this head at any depth (the .set files wrap their
/// blocks in an anonymous outer `{ ... }`).
fn top<'a>(nodes: &'a [Node], name: &str) -> Option<&'a Node> {
    let mut v = Vec::new();
    find_all(nodes.iter(), name, &mut v);
    v.first().copied()
}

/// Apply an `allure_factors` block to the hero globals (0x4c0fc0).
pub fn apply_hero_factors(n: &Node, g: &mut HeroAllureFactors) {
    set_f32(n, "dist", &mut g.dist);
    set_f32(n, "loot", &mut g.loot);
    set_f32(n, "danger_1", &mut g.danger_1);
    set_f32(n, "danger_2", &mut g.danger_2);
    set_f32(n, "flag_attack", &mut g.flag_attack);
    set_f32(n, "flag_protect", &mut g.flag_protect);
    set_f32(n, "flag_explore", &mut g.flag_explore);
    set_f32(n, "theft", &mut g.theft);
    set_f32(n, "building", &mut g.building);
    set_f32(n, "research", &mut g.research);
}

/// Load the hero globals.
pub fn load_hero_factors(vfs: &Vfs) -> Result<HeroAllureFactors> {
    let nodes = read_nodes(vfs, HERO_FACTORS)?;
    let n = top(&nodes, "allure_factors").ok_or(DataError::Missing(HERO_FACTORS.into(), "allure_factors"))?;
    let mut g = HeroAllureFactors::default();
    apply_hero_factors(n, &mut g);
    Ok(g)
}

/// Load the monster globals (0x4c38f0: dist, loot, danger_1, danger_2).
pub fn load_monster_factors(vfs: &Vfs) -> Result<HeroMonsterAllureFactors> {
    let nodes = read_nodes(vfs, MONSTER_FACTORS)?;
    let n = top(&nodes, "allure_factors").ok_or(DataError::Missing(MONSTER_FACTORS.into(), "allure_factors"))?;
    let mut g = HeroMonsterAllureFactors::default();
    set_f32(n, "dist", &mut g.dist);
    set_f32(n, "loot", &mut g.loot);
    set_f32(n, "danger_1", &mut g.danger_1);
    set_f32(n, "danger_2", &mut g.danger_2);
    Ok(g)
}

/// The settings with the install's `m2gameconst.con` applied over the exe
/// defaults.
pub fn load_settings(vfs: &Vfs) -> Result<Settings> {
    let mut s = Settings::DEFAULTS;
    let text = vfs.read(GAME_CONST)?;
    s.apply_con(&String::from_utf8_lossy(&text));
    Ok(s)
}

/// Every child block named `name` of the def's behaviour components
/// (`Behaviour.*`), in file order.
fn behaviour_blocks<'a>(def: &'a EntityDef, name: &'a str) -> impl Iterator<Item = &'a Node> + 'a {
    def.nodes
        .iter()
        .filter(|n| n.name.len() > 10 && n.name[..10].eq_ignore_ascii_case("behaviour."))
        .flat_map(move |b| sdl::children(b, name))
}

/// Apply one `HeroTargetManager` block (0x4c13d0).
pub fn apply_hero_tm(n: &Node, tm: &mut HeroTargetManager) {
    for af in sdl::children(n, "AllureFactors") {
        set_f32(af, "cl_dist", &mut tm.cl_dist);
        set_f32(af, "cl_danger", &mut tm.cl_danger);
        set_f32(af, "cl_flag_attack", &mut tm.cl_flag_attack);
        set_f32(af, "cl_flag_protect", &mut tm.cl_flag_protect);
        set_f32(af, "cl_flag_explore", &mut tm.cl_flag_explore);
        set_f32(af, "cl_loot", &mut tm.cl_loot);
        set_f32(af, "cl_theft", &mut tm.cl_theft);
        set_f32(af, "cl_building", &mut tm.cl_building);
        set_f32(af, "cl_research", &mut tm.cl_research);
    }
    for r in sdl::children(n, "loot_relations") {
        for (k, v) in sdl::pairs(r) {
            tm.loot_relations.insert(&k, v);
        }
    }
    for r in sdl::children(n, "theft_relations") {
        for (k, v) in sdl::pairs(r) {
            tm.theft_relations.insert(&k, v);
        }
    }
}

/// The hero target manager a def configures, if any.
pub fn hero_target_manager(def: &EntityDef) -> Option<HeroTargetManager> {
    let mut tm = None;
    for n in behaviour_blocks(def, "HeroTargetManager") {
        apply_hero_tm(n, tm.get_or_insert_with(HeroTargetManager::default));
    }
    tm
}

/// The monster target manager a def configures (0x4c3b70: `allurefactors`
/// with `cl_dist`, `cl_danger`; `relations` pairs).
pub fn hero_monster_target_manager(def: &EntityDef) -> Option<HeroMonsterTargetManager> {
    let mut tm: Option<HeroMonsterTargetManager> = None;
    for n in behaviour_blocks(def, "HeroMonsterTargetManager") {
        let tm = tm.get_or_insert_with(HeroMonsterTargetManager::default);
        for af in sdl::children(n, "AllureFactors") {
            set_f32(af, "cl_dist", &mut tm.cl_dist);
            set_f32(af, "cl_danger", &mut tm.cl_danger);
        }
        for r in sdl::children(n, "relations") {
            for (k, v) in sdl::pairs(r) {
                tm.relations.insert(&k, v);
            }
        }
    }
    tm
}

/// `TypeNecessity` rows: `type level [count]`.
pub fn necessity_rows(n: &Node) -> Vec<(String, String, Option<i64>)> {
    let t = sdl::tokens(n);
    let mut rows = Vec::new();
    let mut i = 0;
    while i < t.len() {
        let (Some(ty), Some(Token::Word(lv))) = (t[i].word(), t.get(i + 1)) else {
            i += 1;
            continue;
        };
        let count = match t.get(i + 2) {
            Some(Token::Num(v)) => Some(v.trunc() as i64),
            _ => None,
        };
        rows.push((ty.to_string(), lv.clone(), count));
        i += if count.is_some() { 3 } else { 2 };
    }
    rows
}

/// The purchaser a def configures (`PurchaseManager` / `TypeNecessity`).
pub fn purchaser(def: &EntityDef) -> Option<Purchaser> {
    let mut p: Option<Purchaser> = None;
    for pm in behaviour_blocks(def, "PurchaseManager") {
        let p = p.get_or_insert_with(Purchaser::default);
        for tn in sdl::children(pm, "TypeNecessity") {
            p.set_rows(&necessity_rows(tn));
        }
    }
    p
}

/// The `m2sensor` component (0x52aba0: `viewradius`, `updateperiod`,
/// `visors`).
pub fn sensor(def: &EntityDef) -> Option<Sensor> {
    let mut s: Option<Sensor> = None;
    for n in def.components("m2sensor") {
        let s = s.get_or_insert_with(Sensor::default);
        set_f32(n, "ViewRadius", &mut s.view_radius);
        set_f32(n, "updateperiod", &mut s.update_period);
        for vs in sdl::children(n, "Visors") {
            for v in vs.children() {
                if let Some(kind) = VisorKind::from_name(&v.name) {
                    if !s.visors.iter().any(|x| x.kind == kind) {
                        s.visors.push(Visor { kind, radius: sdl::f32_of(v, "radius").unwrap_or(0.0) });
                    }
                }
            }
        }
    }
    s
}

/// The `safety_emitter` component (0x502140).
pub fn safety_emitter(def: &EntityDef) -> Option<SafetyEmitter> {
    let mut e: Option<SafetyEmitter> = None;
    for n in def.components("safety_emitter") {
        let e = e.get_or_insert_with(SafetyEmitter::default);
        for k in ["is_active", "isactive"] {
            if let Some(v) = sdl::f32_of(n, k) {
                e.is_active = v != 0.0;
            }
        }
        for k in ["power", "emissionpower"] {
            set_f32(n, k, &mut e.power);
        }
        for k in ["radius", "emissionradius"] {
            set_f32(n, k, &mut e.radius);
        }
    }
    e
}

fn find_all<'a>(nodes: impl Iterator<Item = &'a Node>, name: &str, out: &mut Vec<&'a Node>) {
    for n in nodes {
        if n.name.eq_ignore_ascii_case(name) {
            out.push(n);
        }
        find_all(n.children(), name, out);
    }
}

/// A map's settings: its `safety_field` block and every kingdom's
/// `defflagcosts` (attack, protect, fear, explore), in file order.
#[derive(Debug, Clone, PartialEq)]
pub struct MapTargets {
    pub safety_field: Option<SafetyFieldDef>,
    pub def_flag_costs: Vec<[f32; 4]>,
}

/// Parse a .mi map file.
pub fn map_targets(nodes: &[Node]) -> MapTargets {
    let mut sf = Vec::new();
    find_all(nodes.iter(), "safety_field", &mut sf);
    let safety_field = sf.first().map(|n| {
        let mut d = SafetyFieldDef::default();
        set_f32(n, "widthresolution", &mut d.nx);
        set_f32(n, "heightresolution", &mut d.ny);
        set_f32(n, "widthcellspacing", &mut d.cw);
        set_f32(n, "heightcellspacing", &mut d.ch);
        d
    });
    let mut dc = Vec::new();
    find_all(nodes.iter(), "defflagcosts", &mut dc);
    let def_flag_costs = dc
        .iter()
        .map(|n| [0, 1, 2, 3].map(|i| sdl::f32_at(n, i).unwrap_or(0.0)))
        .collect();
    MapTargets { safety_field, def_flag_costs }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn install() -> Option<Vfs> {
        let path = std::env::var("M2_GAME").unwrap_or_else(|_| "D:/SteamLibrary/steamapps/common/Majesty 2 Collection".into());
        match Vfs::mount_install(std::path::Path::new(&path), m2_vfs::Edition::Expansion(3)) {
            Ok(v) => Some(v),
            Err(e) => {
                println!("install not found at {path} ({e}); skipping");
                None
            }
        }
    }

    #[test]
    fn necessity_tokens() {
        let n = sdl::parse_root(b"{TypeNecessity armour high weapon max potion_mana min 0 potion_health max 5 elixir_speed lower 3}").unwrap();
        let tn = n.children().next().unwrap();
        let rows = necessity_rows(tn);
        assert_eq!(rows.len(), 5);
        assert_eq!(rows[0], ("armour".into(), "high".into(), None));
        assert_eq!(rows[2], ("potion_mana".into(), "min".into(), Some(0)));
        assert_eq!(rows[3], ("potion_health".into(), "max".into(), Some(5)));
    }

    #[test]
    fn install_data() {
        let Some(vfs) = install() else { return };

        // Global factors.
        let g = load_hero_factors(&vfs).unwrap();
        assert_eq!((g.dist, g.loot, g.danger_1, g.danger_2), (0.1, 1.0, 30.0, 20.0));
        assert_eq!((g.flag_attack, g.flag_protect, g.flag_explore), (2.0, 1.5, 1.0));
        assert_eq!((g.theft, g.building, g.research), (1.0, 0.0, 0.0));
        let m = load_monster_factors(&vfs).unwrap();
        assert_eq!((m.dist, m.loot, m.danger_1, m.danger_2), (0.1, 2.0, 0.0, 0.0));

        // Console settings: the .con turns the defaults into SHIPPED.
        assert_eq!(load_settings(&vfs).unwrap(), Settings::SHIPPED);

        // Entity defs.
        let rep = m2_def::load_all(&vfs).unwrap();
        let (mut htm, mut mtm, mut pm, mut sen, mut emi) = (0, 0, 0, 0, 0);
        let mut radii = std::collections::BTreeMap::new();
        let mut odd_emitters = Vec::new();
        for d in &rep.defs {
            htm += hero_target_manager(d).is_some() as usize;
            mtm += hero_monster_target_manager(d).is_some() as usize;
            pm += purchaser(d).is_some() as usize;
            if let Some(s) = sensor(d) {
                sen += 1;
                *radii.entry(s.view_radius as i64).or_insert(0) += 1;
                assert!(s.visors.iter().all(|v| v.radius == 0.0), "{}", d.name);
            }
            if let Some(e) = safety_emitter(d) {
                emi += 1;
                // DDA 0x5023e0 only warns about these.
                if !(e.power >= 0.0 && e.radius >= 1.0) {
                    odd_emitters.push(format!("{} p{} r{} a{}", d.name, e.power, e.radius, e.is_active));
                }
            }
        }
        println!(
            "defs {} (failed {}): HeroTargetManager {htm}, HeroMonsterTargetManager {mtm}, PurchaseManager {pm}, m2sensor {sen}, safety_emitter {emi}",
            rep.defs.len(),
            rep.failed.len()
        );
        println!("ViewRadius histogram: {radii:?}");
        println!("emitters the DDA would warn about: {odd_emitters:?}");
        assert!(htm >= 10 && pm >= 10 && mtm >= 10 && sen >= 50 && emi >= 50);

        let def = |n: &str| rep.defs.iter().find(|d| d.name.eq_ignore_ascii_case(n)).unwrap_or_else(|| panic!("{n}"));
        let bm = def("hero_beastmaster");
        let tm = hero_target_manager(bm).unwrap();
        assert_eq!((tm.cl_dist, tm.cl_danger, tm.cl_flag_attack, tm.cl_flag_protect, tm.cl_flag_explore), (3.0, 1.0, 1.3, 1.0, 1.3));
        assert_eq!((tm.cl_theft, tm.cl_building, tm.cl_research, tm.cl_loot), (0.0, 1.0, 1.0, 1.0));
        let p = purchaser(bm).unwrap();
        let ti = |n| super::super::purchase::type_index(n).unwrap();
        assert_eq!((p.level[ti("armour")], p.level[ti("weapon")], p.level[ti("action")]), (1, 1, 0));
        assert_eq!((p.limit[ti("potion_health")], p.limit[ti("potion_mana")], p.limit[ti("armour")]), (5, 0, -1));
        let s = sensor(bm).unwrap();
        assert_eq!(s.view_radius, 25.0);
        assert_eq!(s.visors.len(), 4);
        let e = safety_emitter(bm).unwrap();
        assert_eq!((e.power, e.radius, e.is_active), (15.0, 10.0, true));

        let rogue = def("hero_rogue");
        let tm = hero_target_manager(rogue).unwrap();
        assert_eq!((tm.cl_danger, tm.cl_flag_protect, tm.cl_flag_explore), (0.6, 0.8, 1.4));
        assert_eq!(tm.loot_relations.0, vec![("building".to_string(), 2.0)]);
        assert_eq!(tm.theft_relations.0, vec![("unit".to_string(), 7.0)]);
        let p = purchaser(rogue).unwrap();
        assert_eq!((p.level[ti("weapon")], p.level[ti("elixir_speed")], p.limit[ti("elixir_speed")]), (0, 1, 3));

        // Maps.
        let (mut maps, mut fields, mut costs, mut nonzero) = (0, 0, 0, 0);
        for name in vfs.names().into_iter().filter(|n| n.ends_with(".mi")) {
            let Ok(data) = vfs.read(name) else { continue };
            let Ok(nodes) = sdl::parse(&data) else { continue };
            maps += 1;
            let mt = map_targets(&nodes);
            if let Some(sf) = mt.safety_field {
                fields += 1;
                assert_eq!((sf.nx, sf.ny), (32.0, 32.0), "{name}");
            }
            costs += mt.def_flag_costs.len();
            nonzero += mt.def_flag_costs.iter().filter(|c| c.iter().any(|&v| v != 0.0)).count();
        }
        println!("maps {maps}: safety_field {fields}, defflagcosts {costs} ({nonzero} non-zero)");
        assert!(fields >= 50);
    }
}
