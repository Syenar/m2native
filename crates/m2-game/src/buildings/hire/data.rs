//! Loaders: Home / KeepPopulation / Laboratory / GuildExtender def nodes, shop items with their
//! "Production time" (set/trading/shops.set), the inventions graphml and invention_actions.set.

use m2_sdl::Node;
use m2_vfs::Vfs;

use super::super::sdl;
use super::research::{InventionDb, InventionInfo, MAX_INVENTIONS};

/// Loader errors.
#[derive(Debug, thiserror::Error)]
pub enum DataError {
    /// File system.
    #[error(transparent)]
    Vfs(#[from] m2_vfs::VfsError),
    /// SDL syntax.
    #[error(transparent)]
    Sdl(#[from] m2_sdl::ParseError),
    /// Entity defs.
    #[error(transparent)]
    Def(#[from] m2_def::DefError),
    /// File content the loader does not accept.
    #[error("{0}")]
    Format(String),
}

/// A component node with the def it came from.
#[derive(Clone, Debug, PartialEq)]
pub struct DefNode {
    /// Def name.
    pub def: String,
    /// The component node.
    pub node: Node,
}

/// The def components this module reads (names matched without case, as the factory lookup [I]).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HireComponents {
    /// Home (98) and home (2: castle, mks_castle).
    pub homes: Vec<DefNode>,
    /// KeepPopulation.
    pub keep_populations: Vec<DefNode>,
    /// Laboratory (reader takes no keys from defs).
    pub laboratories: Vec<DefNode>,
    /// GuildExtender.
    pub guild_extenders: Vec<DefNode>,
}

/// Collect the components from every def of `m2_def::load_all`.
pub fn load_components(vfs: &Vfs) -> Result<HireComponents, DataError> {
    let report = m2_def::load_all(vfs)?;
    let mut out = HireComponents::default();
    for d in report.defs.iter() {
        for n in d.nodes.iter() {
            let list = match n.name.to_ascii_lowercase().as_str() {
                "home" => &mut out.homes,
                "keeppopulation" => &mut out.keep_populations,
                "laboratory" => &mut out.laboratories,
                "guildextender" => &mut out.guild_extenders,
                _ => continue,
            };
            list.push(DefNode { def: d.name.clone(), node: n.clone() });
        }
    }
    Ok(out)
}

/// One shop commodity with a "Production time" (Commodity DDA: Cost +0x38, "Production time" +0xa4,
/// "Max count" +0xb0) [O].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShopItem {
    /// Shop entity_id.
    pub shop: String,
    /// Section (parent node name, e.g. units / inventions).
    pub section: String,
    /// Item node name.
    pub item: String,
    /// {Entity X}.
    pub entity: Option<String>,
    /// {Action X}.
    pub action: Option<String>,
    /// {invention X}.
    pub invention: Option<String>,
    /// "Production time" seconds.
    pub production_time: f32,
    /// "Max count".
    pub max_count: Option<i64>,
    /// Cost "count money".
    pub cost_money: Option<f32>,
    /// "Work time" (temporary action life).
    pub work_time: Option<f32>,
    /// "Pets cast count".
    pub pets_cast_count: Option<i64>,
    /// FXName.
    pub fx_name: Option<String>,
    /// {"Need population points"} flag.
    pub need_population: bool,
}

impl ShopItem {
    /// Commodity id: Entity, else Action, else invention, else the item name.
    pub fn id(&self) -> &str {
        self.entity.as_deref().or(self.action.as_deref()).or(self.invention.as_deref()).unwrap_or(&self.item)
    }
}

fn walk_shop(n: &Node, shop: &str, out: &mut Vec<ShopItem>) {
    for c in n.children() {
        let Some(t) = sdl::f32_of(c, "Production time") else {
            walk_shop(c, shop, out);
            continue;
        };
        out.push(ShopItem {
            shop: shop.into(),
            section: n.name.clone(),
            item: c.name.clone(),
            entity: sdl::str_of(c, "Entity"),
            action: sdl::str_of(c, "Action"),
            invention: sdl::str_of(c, "invention"),
            production_time: t,
            max_count: sdl::i64_of(c, "Max count"),
            cost_money: sdl::child(c, "Cost").and_then(|k| sdl::f32_of(k, "count money")),
            work_time: sdl::f32_of(c, "Work time"),
            pets_cast_count: sdl::i64_of(c, "Pets cast count"),
            fx_name: sdl::str_of(c, "FXName"),
            need_population: sdl::flag(c, "Need population points"),
        });
    }
}

/// Parse shops.set text: every node holding a "Production time" child is one item.
pub fn parse_shops(data: &[u8]) -> Result<Vec<ShopItem>, DataError> {
    let mut out = Vec::new();
    for top in sdl::parse(data)? {
        let shop = sdl::str_of(&top, "entity_id").unwrap_or_default();
        walk_shop(&top, &shop, &mut out);
    }
    Ok(out)
}

/// Load set/trading/shops.set.
pub fn load_shops(vfs: &Vfs) -> Result<Vec<ShopItem>, DataError> {
    parse_shops(&vfs.read("set/trading/shops.set")?)
}

fn attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let key = format!("{name}=\"");
    let s = tag.find(&key)? + key.len();
    Some(&tag[s..s + tag[s..].find('"')?])
}

fn element<'a>(block: &'a str, tag: &str) -> Option<&'a str> {
    let open = block.find(&format!("<{tag}"))?;
    let rest = &block[open..];
    let gt = rest.find('>')?;
    if rest[..gt].ends_with('/') {
        return Some("");
    }
    let body = &rest[gt + 1..];
    Some(&body[..body.find(&format!("</{tag}>"))?])
}

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

/// Label parse 0x479bc0 + setter 0x479490 [O]: split on ';', key/value at the first '=', both
/// lower-cased and trimmed ([I] all whitespace). Unknown keys are logged by the exe and skipped here.
fn apply_attributes(info: &mut InventionInfo, label: &str) {
    for part in label.split(';') {
        let Some((k, v)) = part.split_once('=') else { continue };
        let (k, v) = (k.trim().to_ascii_lowercase(), v.trim().to_ascii_lowercase());
        match k.as_str() {
            "cost money" => info.price = v.parse().unwrap_or(0.0),
            "building" => info.building = v,
            "building level" => info.building_level = v.parse().unwrap_or(0),
            "tag" => info.tag = v,
            "time" => info.time = v.parse().unwrap_or(0.0),
            _ => {}
        }
    }
}

/// Parse the yEd graphml (init 0x479e80) [O]: UMLClassNode label = name, AttributeLabel = keys, Fill
/// #FF0000 global / #008000 local (any other colour clears the DB in the exe: error here), edges
/// source → target = parent → child, at most 296 entries.
pub fn parse_inventions_graphml(text: &str) -> Result<InventionDb, DataError> {
    let mut ids = Vec::new();
    let mut db = InventionDb::default();
    for chunk in text.split("<node ").skip(1) {
        let block = &chunk[..chunk.find("</node>").unwrap_or(chunk.len())];
        let id = attr(block, "id").ok_or_else(|| DataError::Format("node without id".into()))?;
        let mut info = InventionInfo { name: unescape(element(block, "y:NodeLabel").unwrap_or("").trim()), ..Default::default() };
        let fill = element(block, "y:Fill").map(|_| ()).and_then(|_| {
            let f = block.find("<y:Fill")?;
            attr(&block[f..], "color")
        });
        info.global = match fill.map(str::to_ascii_uppercase).as_deref() {
            Some("#FF0000") => true,
            Some("#008000") => false,
            other => return Err(DataError::Format(format!("node {id}: fill {other:?}"))),
        };
        apply_attributes(&mut info, &unescape(element(block, "y:AttributeLabel").unwrap_or("")));
        ids.push(id.to_string());
        db.items.push(info);
    }
    if db.items.len() > MAX_INVENTIONS {
        return Err(DataError::Format(format!("{} inventions > {MAX_INVENTIONS}", db.items.len())));
    }
    db.parents = vec![Vec::new(); db.items.len()];
    for chunk in text.split("<edge ").skip(1) {
        let head = &chunk[..chunk.find('>').unwrap_or(chunk.len())];
        let pos = |k: &str| attr(head, k).and_then(|v| ids.iter().position(|i| i == v));
        if let (Some(s), Some(t)) = (pos("source"), pos("target")) {
            db.parents[t].push(s);
        }
    }
    Ok(db)
}

/// Load gamedata/inventions/inventions.graphml.
pub fn load_inventions(vfs: &Vfs) -> Result<InventionDb, DataError> {
    parse_inventions_graphml(&String::from_utf8_lossy(&vfs.read("gamedata/inventions/inventions.graphml")?))
}

/// Load gamedata/inventions/invention_actions.set: the `{invention "name"}` values ([I] unused by the exe:
/// no string references the file).
pub fn load_invention_actions(vfs: &Vfs) -> Result<Vec<String>, DataError> {
    let nodes = sdl::parse(&vfs.read("gamedata/inventions/invention_actions.set")?)?;
    fn collect(n: &Node, out: &mut Vec<String>) {
        if n.name.eq_ignore_ascii_case("invention") {
            out.extend(sdl::str_at(n, 0));
        }
        n.children().for_each(|c| collect(c, out));
    }
    let mut out = Vec::new();
    nodes.iter().for_each(|n| collect(n, &mut out));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::super::residents::{Home, KeepPopulation, PopulationTarget};
    use super::*;

    #[test]
    fn graphml_sample() {
        let g = r##"<graph><node id="a"><y:Fill color="#008000" transparent="false"/><y:NodeLabel x="1">Alpha</y:NodeLabel>
<y:AttributeLabel>Cost money=250;
Building=Smithy;
Time = 15;
Building Level=2;</y:AttributeLabel></node><node id="b"><y:Fill color="#FF0000"/><y:NodeLabel>Beta</y:NodeLabel><y:AttributeLabel/></node>
<edge id="e0" source="a" target="b"></edge></graph>"##;
        let db = parse_inventions_graphml(g).unwrap();
        let a = &db.items[0];
        assert_eq!((a.name.as_str(), a.price, a.building.as_str(), a.time, a.building_level, a.global), ("Alpha", 250.0, "smithy", 15.0, 2, false));
        assert!(db.items[1].global);
        assert_eq!(db.parents, [vec![], vec![0]]);
        assert_eq!(db.invalid(), ["Beta"]);
        assert!(parse_inventions_graphml(r##"<node id="x"><y:Fill color="#123456"/></node>"##).is_err());
    }

    #[test]
    fn shops_sample() {
        let s = b"{shop {entity_id guild_x} {units {hero_a {Cost {money} {\"count money\" 150}} {Entity hero_a} {\"Max count\" 3} {\"Production time\" 10}}}}";
        let items = parse_shops(s).unwrap();
        assert_eq!(items.len(), 1);
        let i = &items[0];
        assert_eq!((i.shop.as_str(), i.section.as_str(), i.id(), i.production_time, i.max_count, i.cost_money), ("guild_x", "units", "hero_a", 10.0, Some(3), Some(150.0)));
    }

    fn install() -> Option<Vfs> {
        let path = std::env::var("M2_GAME").unwrap_or_else(|_| "D:/SteamLibrary/steamapps/common/Majesty 2 Collection".into());
        let p = std::path::Path::new(&path);
        if !p.exists() {
            eprintln!("skipping install test: no game at {path}");
            return None;
        }
        Some(Vfs::mount_install(p, m2_vfs::Edition::Expansion(3)).expect("mount install"))
    }

    #[test]
    fn install_components() {
        let Some(vfs) = install() else { return };
        let c = load_components(&vfs).unwrap();
        assert_eq!(c.homes.len(), 111);
        assert_eq!(c.homes.iter().filter(|d| d.node.name == "Home").count(), 106);
        assert_eq!(c.keep_populations.len(), 2);
        assert_eq!(c.laboratories.len(), 40);
        assert_eq!(c.guild_extenders.len(), 1);
        assert!(c.guild_extenders[0].def.eq_ignore_ascii_case("null_spawner"));
        let home = |name: &str| Home::from_node(&c.homes.iter().find(|d| d.def.eq_ignore_ascii_case(name)).unwrap().node);
        assert_eq!(home("tavern").enter_perks, ["state_food_regeneration"]);
        assert_eq!(home("logovo_boss_dragon").enter_perks, ["health_m25000"]);
        let kp = |name: &str| KeepPopulation::from_node(&c.keep_populations.iter().find(|d| d.def.eq_ignore_ascii_case(name)).unwrap().node);
        assert_eq!(kp("sewers_king_l1").targets, [PopulationTarget { unit: "beast_rat".into(), target: 1 }]);
        assert!(kp("mks_hall_of_lords").targets.is_empty());
    }

    #[test]
    fn install_shops() {
        let Some(vfs) = install() else { return };
        let items = load_shops(&vfs).unwrap();
        assert_eq!(items.len(), 298);
        let find = |shop: &str, id: &str| items.iter().find(|i| i.shop == shop && i.id() == id).unwrap();
        assert_eq!(find("guild_hunter", "hero_hunter").production_time, 10.0);
        assert_eq!(find("guild_hunter", "hero_hunter").max_count, Some(3));
        assert_eq!(find("guild_hunter", "hero_hunter").cost_money, Some(150.0));
        assert_eq!(find("guild_warrior", "hero_warrior").production_time, 10.0);
        let cta = items.iter().find(|i| i.id() == "magic_call_to_arms").unwrap();
        assert_eq!((cta.production_time, cta.work_time, cta.pets_cast_count), (0.0, Some(30.0), Some(4)));
        let tg = items.iter().find(|i| i.id() == "magic_tower_guard_attack").unwrap();
        assert_eq!((tg.work_time, tg.pets_cast_count, tg.fx_name.as_deref()), (Some(225.0), Some(0), Some("magic_towerpower")));
        // 6 flag lines: each of 3 items has it twice.
        assert_eq!(items.iter().filter(|i| i.need_population).count(), 3);
        assert!(items.iter().any(|i| i.id() == "mks_hero_goblin_champion" && i.need_population && i.max_count == Some(2)));
    }

    #[test]
    fn install_inventions() {
        let Some(vfs) = install() else { return };
        let db = load_inventions(&vfs).unwrap();
        assert_eq!(db.items.len(), 156);
        assert_eq!(db.parents.iter().map(Vec::len).sum::<usize>(), 30);
        assert!(db.items.iter().all(|i| !i.global));
        assert_eq!(db.items.iter().filter(|i| i.time == 15.0).count(), 154);
        assert_eq!(db.items.iter().filter(|i| i.time == 10.0).count(), 2);
        let lv = |l: u8| db.items.iter().filter(|i| i.building_level == l).count();
        assert_eq!((lv(1), lv(2), lv(3), lv(4)), (71, 39, 40, 6));
        assert_eq!(db.items.iter().filter(|i| i.building == "smithy").count(), 24);
        let s1 = &db.items[0];
        assert_eq!((s1.name.as_str(), s1.price, s1.building.as_str(), s1.time, s1.building_level), ("Swords_1", 250.0, "smithy", 15.0, 1));
        let b3 = &db.items[155];
        assert_eq!((b3.name.as_str(), b3.price, b3.building.as_str(), b3.building_level), ("mks_Bows_3", 3000.0, "mks_smithy", 3));
        assert_eq!(db.parents[74], [68]);
        assert!(db.find("mana potion").is_some());
        assert!(db.invalid().is_empty());
        let acts = load_invention_actions(&vfs).unwrap();
        assert_eq!(acts.len(), 27);
        assert_eq!((acts[0].as_str(), acts[26].as_str()), ("bow 1", "swords 3"));
    }
}
