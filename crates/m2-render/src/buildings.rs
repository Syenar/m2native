//! Building pieces on a map: the def and map data [`m2_world::pieces`]
//! needs, and which piece entities that leaves undrawn
//! (docs/render/buildings.md).

use std::collections::{HashMap, HashSet};

use m2_sdl::{Document, Node, Value};
use m2_world::pieces::{self, BuildingState, Part, PieceFlags, PieceKeys};
use m2_world::{Entity, Instances, Link, Matrix34, Piece};

/// How building pieces are chosen.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum PieceView {
    /// As the game sets them up when the map loads (first building quant
    /// 0x546400) and keeps them at a steady health.
    #[default]
    AtLoad,
    /// Every building's health moved from its map value to this percent:
    /// pieces break off (0x5485c0) or are built (0x547a30), falling below
    /// 95 % leaves static mode, reaching 100 % completes a construction.
    Health(f32),
    /// Every building placed fresh, as when bought (all def places with def
    /// flags, level 0, health 10 % from `{rpg_building}`, loader 0x56d2e0,
    /// so its first quant picks pieces mode), then built up to this percent.
    Construct(f32),
}

/// One `desc` of a `visialstatemanager` (loader 0x42e090).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct VisualDesc {
    /// `enable` state names.
    pub enable: Vec<String>,
    /// `ref`: a bone for `{effect}` descs (host lookup 0x535650), else an entity name (0x5356b0).
    pub reference: Option<String>,
    /// `{effect}` (+0x58 = 1).
    pub effect: bool,
}

/// What the renderer reads from a building def.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BuildingDef {
    /// `{"building" {has_static}}`.
    pub has_static: bool,
    /// An `Upgrades` extender.
    pub upgrades: bool,
    /// Its `currentupgrade` (0 when absent, ctor 0x53b620).
    pub upgrade: i32,
    /// A `Health` extender.
    pub health: bool,
    /// `{"Health" {value_new {max M}}}`.
    pub max_health: Option<f32>,
    /// `{"Health" {value_new {rpg_building}}}`: max from the RPG row, value 10 % of it.
    pub rpg_building: bool,
    /// `structure` places in order: (bone, piece def).
    pub places: Vec<(String, String)>,
    /// `visialstatemanager` descs.
    pub descs: Vec<VisualDesc>,
}

/// What the renderer reads from a piece def.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PieceDef {
    /// The def's `BuildingPiece` keys.
    pub keys: PieceKeys,
    /// A skeleton animation starts by itself (`{autostart}`, scene.dll
    /// 0x100203c3): the piece has a running animator (0x53fbd0).
    pub autostart: bool,
}

/// The extender nodes of a def: the children of `{entity ...}`, and any
/// other top-level node (some defs close `entity` early).
fn components(doc: &Document) -> Vec<&Node> {
    let mut out = Vec::new();
    for n in doc.nodes() {
        if n.name.eq_ignore_ascii_case("entity") {
            out.extend(n.children());
        } else {
            out.push(n);
        }
    }
    out
}

fn is(n: &Node, name: &str) -> bool {
    n.name.eq_ignore_ascii_case(name)
}

/// A flag node: `{key}` or `{key 1}` (m2-game `flag_value`).
fn flag(n: &Node) -> bool {
    n.value(0).and_then(Value::as_f64).is_none_or(|v| v != 0.0)
}

fn find<'a>(n: &'a Node, name: &str) -> Option<&'a Node> {
    if is(n, name) {
        return Some(n);
    }
    n.children().find_map(|c| find(c, name))
}

impl BuildingDef {
    /// `None` when the def has no `building` extender.
    pub fn parse(doc: &Document) -> Option<BuildingDef> {
        let comps = components(doc);
        if !comps.iter().any(|c| is(c, "building")) {
            return None;
        }
        let mut b = BuildingDef::default();
        for c in comps {
            if is(c, "building") {
                b.has_static |= c.children().any(|k| is(k, "has_static") && flag(k));
            } else if is(c, "upgrades") {
                b.upgrades = true;
                if let Some(u) = c.child("currentupgrade").and_then(|u| u.value(0)).and_then(Value::as_i64) {
                    b.upgrade = u as i32;
                }
            } else if is(c, "health") {
                b.health = true;
                if let Some(v) = c.child("value_new") {
                    b.max_health = v.child("max").and_then(|m| m.value(0)).and_then(Value::as_f64).map(|m| m as f32).or(b.max_health);
                    b.rpg_building |= v.child("rpg_building").is_some();
                }
            } else if is(c, "structure") {
                for p in c.children().filter(|p| is(p, "place")) {
                    let mut v = p.values().filter_map(Value::as_str);
                    if let (Some(bone), Some(def)) = (v.next(), v.next()) {
                        b.places.push((bone.to_owned(), def.to_owned()));
                    }
                }
            } else if is(c, "visialstatemanager") {
                for d in c.children().filter(|d| is(d, "desc")) {
                    b.descs.push(VisualDesc {
                        enable: d.children().filter(|e| is(e, "enable")).flat_map(|e| e.values().filter_map(Value::as_str).map(str::to_owned)).collect(),
                        reference: d.child("ref").and_then(|r| r.value(0)).and_then(Value::as_str).map(str::to_owned),
                        effect: d.child("effect").is_some(),
                    });
                }
            }
        }
        Some(b)
    }
}

impl PieceDef {
    /// `None` when the def has no `BuildingPiece` extender.
    pub fn parse(doc: &Document) -> Option<PieceDef> {
        let comps = components(doc);
        let bp = comps.iter().find(|c| is(c, "buildingpiece"))?;
        let autostart = comps.iter().filter(|c| is(c, "skeleton")).any(|s| find(s, "autostart").is_some());
        Some(PieceDef { keys: PieceKeys::parse(bp), autostart })
    }
}

/// The visual states a manager starts in (ctor 0x536ea0: IDLE and
/// NO_PEOPLE_INSIDE); its effect descs for them have hosts once it ran.
const START_STATES: [&str; 2] = ["IDLE", "NO_PEOPLE_INSIDE"];

/// What [`hidden_pieces`] needs to know about the entities of a map.
pub struct Lookup<'a> {
    pub all: &'a Instances,
    pub by_id: &'a HashMap<i64, usize>,
    pub world: &'a [Option<Matrix34>],
    /// Building def of an entity def name (lower case).
    pub building: &'a dyn Fn(&str) -> Option<&'a BuildingDef>,
    /// Piece def of an entity def name (lower case).
    pub piece: &'a dyn Fn(&str) -> Option<&'a PieceDef>,
    /// Whether the model of an entity def name has a bone.
    pub has_bone: &'a dyn Fn(&str, &str) -> bool,
    /// RPG `maxHealth` of an entity def name, for `{rpg_building}`.
    pub rpg_max_health: &'a dyn Fn(&str) -> Option<f32>,
    /// Broken piece id -> its copy from [`add_rebuild_copies`].
    pub copies: &'a HashMap<i64, i64>,
}

/// Health percent of a building entity at load: `current / max * 100`.
/// `current` is stored only below the maximum (store 0x56ced0), so without
/// it the building is full; the maximum is the map's, else the def's, else
/// the RPG row's. With a stored value and no known maximum (base-game
/// buildings have no RPG row here) the percent stored with the building
/// (`lastupdatedhealthpercent`) stands in, else 10 %, the start health of a
/// placed building.
pub fn health_percent(e: &Entity, def: Option<&BuildingDef>, rpg_max: Option<f32>, last_percent: Option<f32>) -> f64 {
    let Some(current) = e.health_current else { return 100.0 };
    let max = e.health_max.or(def.and_then(|d| d.max_health)).or(if def.is_some_and(|d| d.rpg_building) { rpg_max } else { None });
    match max {
        Some(m) if m > 0.0 => current as f64 / m as f64 * 100.0,
        _ => last_percent.map_or(10.0, f64::from),
    }
}

fn new_piece_entity(def: &str, id: i64) -> Entity {
    Entity {
        def: def.to_owned(),
        id: Some(id),
        xy: None,
        z: None,
        angles: [0.0; 3],
        scale: 1.0,
        scale_given: false,
        constrain: None,
        player: None,
        upgrade: None,
        max_upgrade: None,
        health_current: None,
        health_max: None,
        build_ground: None,
    }
}

/// Construct view: add a piece for every def place of a building that has
/// no piece on it in the map (deleted scaffolds, `{state "dummyN"
/// {unlinked}}` in the placer, broken pieces lying off their bones), linked
/// to its bone, so a fresh building has them all.
pub fn add_missing_places(all: &mut Instances, building: &dyn Fn(&str) -> Option<BuildingDef>) {
    let linked: HashSet<i64> = all.links.iter().map(|k| k.child).collect();
    let mut next = all.entities.iter().filter_map(|e| e.id).max().unwrap_or(0) + 1;
    let mut owners: Vec<i64> = all.pieces.iter().filter_map(|p| p.owner).collect();
    owners.sort_unstable();
    owners.dedup();
    let by_id: HashMap<i64, usize> = all.entities.iter().enumerate().filter_map(|(i, e)| e.id.map(|id| (id, i))).collect();
    for owner in owners {
        let Some(&oi) = by_id.get(&owner) else { continue };
        let Some(def) = building(&all.entities[oi].def.to_ascii_lowercase()) else { continue };
        let taken: HashSet<String> = all.pieces.iter().filter(|p| p.owner == Some(owner) && linked.contains(&p.id)).map(|p| p.place.to_ascii_lowercase()).collect();
        for (bone, piece) in &def.places {
            if taken.contains(&bone.to_ascii_lowercase()) {
                continue;
            }
            all.entities.push(new_piece_entity(piece, next));
            all.links.push(Link { child: next, parent: owner, bone: bone.clone() });
            all.pieces.push(Piece { id: next, owner: Some(owner), place: bone.clone(), keys: PieceKeys::default() });
            next += 1;
        }
    }
}

/// Health view: a copy of every broken piece, linked to its place. A broken
/// piece lies where it fell, off its bone; building it again (0x53ffe0)
/// makes it vanish while 0x549f80 spawns a fresh one on the bone, which the
/// copy stands for. Returns broken piece id -> copy id.
pub fn add_rebuild_copies(all: &mut Instances) -> HashMap<i64, i64> {
    let mut next = all.entities.iter().filter_map(|e| e.id).max().unwrap_or(0) + 1;
    let by_id: HashMap<i64, usize> = all.entities.iter().enumerate().filter_map(|(i, e)| e.id.map(|id| (id, i))).collect();
    let broken: Vec<Piece> = all.pieces.iter().filter(|p| p.keys.broken == Some(true) && p.owner.is_some()).cloned().collect();
    let mut copies = HashMap::new();
    for p in broken {
        let Some(&i) = by_id.get(&p.id) else { continue };
        let def = all.entities[i].def.clone();
        all.entities.push(new_piece_entity(&def, next));
        all.links.push(Link { child: next, parent: p.owner.unwrap_or(0), bone: p.place.clone() });
        all.pieces.push(Piece { id: next, owner: p.owner, place: p.place.clone(), keys: PieceKeys { broken: Some(false), ..p.keys } });
        copies.insert(p.id, next);
        next += 1;
    }
    copies
}

/// Ids of the piece entities that are not drawn in `view`.
pub fn hidden_pieces(l: &Lookup, view: PieceView) -> HashSet<i64> {
    let all = l.all;
    let mut hidden = HashSet::new();
    let mut downlinks: HashMap<i64, Vec<i64>> = HashMap::new();
    for k in &all.links {
        downlinks.entry(k.parent).or_default().push(k.child);
    }
    let mut by_owner: HashMap<i64, Vec<&Piece>> = HashMap::new();
    for p in &all.pieces {
        match p.owner.filter(|o| l.by_id.contains_key(o)) {
            Some(o) => by_owner.entry(o).or_default().push(p),
            // Without its building the piece quant deletes it (0x540f60).
            None => {
                hidden.insert(p.id);
            }
        }
    }
    let def_name = |id: i64| l.by_id.get(&id).map(|&i| all.entities[i].def.to_ascii_lowercase());
    let linked: HashSet<i64> = all.links.iter().map(|k| k.child).collect();
    let copy_ids: HashSet<i64> = l.copies.values().copied().collect();
    for (owner, list) in by_owner {
        let oi = l.by_id[&owner];
        let oe = &all.entities[oi];
        let okey = oe.def.to_ascii_lowercase();
        let bdef = (l.building)(&okey);
        let has_upgrades = bdef.is_some_and(|d| d.upgrades) || oe.upgrade.is_some();
        let has_health = bdef.is_some_and(|d| d.health) || oe.health_max.is_some() || oe.health_current.is_some();
        // 0x543a40: 0 without an Upgrades extender.
        let mut upgrade = if has_upgrades { oe.upgrade.map(|u| u as i32).or(bdef.map(|d| d.upgrade)).unwrap_or(0) } else { 0 };
        let record = all.buildings.get(&owner).copied();
        let percent = health_percent(oe, bdef, (l.rpg_max_health)(&okey), record.and_then(|r| r.last_percent));
        let mut price = record.map_or(-1.0, |r| r.price);
        let mut parts: Vec<Part> = Vec::new();
        let mut names: Vec<String> = Vec::new();
        let construct = matches!(view, PieceView::Construct(_));
        for p in &list {
            // Copies only show for pieces built again (below); in a fresh
            // building nothing lies off its bone.
            if copy_ids.contains(&p.id) || (construct && !linked.contains(&p.id)) {
                hidden.insert(p.id);
                continue;
            }
            let Some(&pi) = l.by_id.get(&p.id) else { continue };
            let name = all.entities[pi].def.to_ascii_lowercase();
            let def_keys = (l.piece)(&name).map(|d| d.keys).unwrap_or_default();
            let keys = if construct { def_keys } else { p.keys.over(def_keys) };
            let pos = l.world.get(pi).copied().flatten().map_or([0.0; 3], |w| w.pos);
            parts.push(Part { flags: PieceFlags::new(&name, keys), id: p.id as u32, pos });
            names.push(name);
        }
        let opos = l.world.get(oi).copied().flatten().map_or([0.0; 3], |w| w.pos);
        let broken_at_load: Vec<bool> = parts.iter().map(|p| p.flags.broken).collect();
        let has_static = bdef.is_some_and(|d| d.has_static);
        let mut state = BuildingState::first_quant(has_upgrades, has_health, has_static, upgrade, percent);
        match view {
            PieceView::AtLoad => {}
            PieceView::Health(to) => {
                let from = percent as f32;
                if to < from {
                    pieces::fall(&mut parts, upgrade, from, to, [opos[0], opos[1], opos[2] + 1000.0], &mut price);
                } else if to > from {
                    pieces::rise(&mut parts, upgrade, from, to, &mut price);
                    // The first quant clears in_build only at 100 % (0x546400).
                    if record.is_some_and(|r| r.in_build) && to >= 100.0 {
                        pieces::complete(&mut parts, upgrade);
                    }
                }
                state.set_health(to as f64);
            }
            PieceView::Construct(to) => {
                upgrade = 0;
                state = BuildingState::first_quant(has_upgrades, has_health, has_static, 0, 10.0);
                if to > 10.0 {
                    pieces::rise(&mut parts, 0, 10.0, to, &mut -1.0);
                }
                if to >= 100.0 {
                    pieces::complete(&mut parts, 0);
                }
                state.set_health(to as f64);
            }
        }
        // 0x53fbd0: animators, downlinks, or used by the visual state manager.
        let descs: &[VisualDesc] = bdef.map_or(&[], |d| &d.descs);
        let mut hosts: HashSet<i64> = HashSet::new();
        let children = downlinks.get(&owner).map_or(&[][..], Vec::as_slice);
        for d in descs.iter().filter(|d| d.effect && d.enable.iter().any(|s| START_STATES.iter().any(|t| s.eq_ignore_ascii_case(t)))) {
            let Some(bone) = &d.reference else { continue };
            // 0x535650: the first downlink with the bone; it hosts the effect if it is a built piece.
            let first = children.iter().find(|&&c| def_name(c).is_some_and(|n| (l.has_bone)(&n, bone)));
            if let Some(&c) = first {
                if parts.iter().any(|p| p.id as i64 == c && p.flags.built) {
                    hosts.insert(c);
                }
            }
        }
        for (part, name) in parts.iter_mut().zip(&names) {
            let id = part.id as i64;
            part.flags.keep = (l.piece)(name).is_some_and(|d| d.autostart)
                || downlinks.get(&id).is_some_and(|v| !v.is_empty())
                || hosts.contains(&id)
                || descs.iter().any(|d| d.reference.as_deref().is_some_and(|r| r.eq_ignore_ascii_case(name)));
        }
        // M2VIEW_PIECES=<building id in hex>: print what decided its pieces.
        let dbg = std::env::var("M2VIEW_PIECES").ok().and_then(|v| i64::from_str_radix(v.trim_start_matches("0x"), 16).ok()) == Some(owner);
        if dbg {
            eprintln!("building {owner:#x} {okey}: {state:?} mode {:?}", state.mode());
        }
        for ((part, name), was_broken) in parts.iter().zip(&names).zip(broken_at_load) {
            let d = pieces::drawn(&state, &part.flags);
            if dbg {
                eprintln!("  {:#x} {name} {:?} pos={:?} drawn={d}", part.id, part.flags, part.pos);
            }
            // Built again: the fallen piece is gone, its copy on the bone stands in.
            let rebuilt = was_broken && part.flags.built && !part.flags.broken;
            match l.copies.get(&(part.id as i64)) {
                Some(&copy) if rebuilt => {
                    hidden.insert(part.id as i64);
                    if d {
                        hidden.remove(&copy);
                    }
                }
                _ if !d => {
                    hidden.insert(part.id as i64);
                }
                _ => {}
            }
        }
    }
    hidden
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_building_and_piece_defs() {
        let doc = m2_sdl::parse(
            br#"{entity
                {"Health" {value_new {rpg_building}}}
                {"building" {has_static} {building_value 1}}
                {"visialstatemanager" {desc {enable "IDLE" "BUILDING"} {ref "fx_torch_fire"} {effect}}}
                {"Upgrades" {available} {currentupgrade 1}}
            }
            {"structure" {place "dummy_static_1" "castle_l0"} {place "dummy132" "torch_base_castle"}}"#,
        )
        .unwrap();
        let b = BuildingDef::parse(&doc).unwrap();
        assert!(b.has_static && b.upgrades && b.health && b.rpg_building);
        assert_eq!(b.upgrade, 1);
        assert_eq!(b.places[1], ("dummy132".to_owned(), "torch_base_castle".to_owned()));
        assert_eq!(b.descs[0], VisualDesc { enable: vec!["IDLE".into(), "BUILDING".into()], reference: Some("fx_torch_fire".into()), effect: true });
        let doc = m2_sdl::parse(br#"{entity {skeleton {animation {binary "idle" {speed 0.5} {autostart}}}} {"BuildingPiece" {built 1} {breakable 0}}}"#).unwrap();
        let p = PieceDef::parse(&doc).unwrap();
        assert!(p.autostart && p.keys.built == Some(true) && p.keys.breakable == Some(false));
        assert!(BuildingDef::parse(&doc).is_none());
    }

    #[test]
    fn health_from_map_def_or_rpg() {
        let mut e = Entity { def: "x".into(), id: Some(1), xy: None, z: None, angles: [0.0; 3], scale: 1.0, scale_given: false, constrain: None, player: None, upgrade: None, max_upgrade: None, health_current: None, health_max: Some(2500.0), build_ground: None };
        let d = BuildingDef { rpg_building: true, ..Default::default() };
        assert_eq!(health_percent(&e, Some(&d), None, None), 100.0);
        e.health_current = Some(50.0);
        e.health_max = None;
        assert_eq!(health_percent(&e, Some(&d), Some(800.0), Some(42.5)), 6.25);
        assert_eq!(health_percent(&e, Some(&d), None, Some(42.5)), 42.5);
        assert_eq!(health_percent(&e, Some(&d), None, None), 10.0);
    }
}
