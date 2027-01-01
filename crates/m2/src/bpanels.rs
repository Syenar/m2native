//! The building windows of `GAME_WINDOW` and the panels that list a
//! building's or a flag's entities (docs/hud.md "Building windows"):
//!
//! * the graveyard (`GRAVEYARD`, GraveyardPanel ctor 0x5c9320, refresh
//!   0x5c95c0, selection 0x5c8fb0, GraveyardResurrectHero 0x5c9400),
//! * the party manager (`panel_party_manager`, PartyControl: open
//!   0x5b5ad0, refresh 0x5b5180, chosen heroes 0x5b54f0, hint 0x5b3e40),
//! * the Hall of Lords list (`Lord_selection`, fill 0x5bfc10),
//! * the flag's hero list (`FLAG_LIST`, FlagListPanel ctor 0x728330, open
//!   0x728760, fill 0x728440),
//! * the production line (`LIST_production`, ProductionPanel: rows
//!   0x5af5a0, a click DeleteProductionRequestUserAction 0x636060),
//! * a building's citizens (`LIST_sitizens`, 0x5d6520 from the def's
//!   `.citizen_options`).
//!
//! The panels only read the world; what the player does goes out as
//! `Command`s (40–48, 60).

use std::collections::BTreeMap;

use m2_ui::{Gui, ListItem, Value, Window};
use m2_vfs::Vfs;

use crate::panels::{entity_name, image_of, Panels};
use crate::world::{Command, Id, Kind, World};
use m2_game::buildings::spawn::data::SpawnType;
use m2_game::buildings::spawn::exec::Executor;
use m2_game::economy::trading::{CommodityKind, CommodityType};

/// GraveyardPanel +0xc0: 0 by raw id (EntityListSortByRawId), 1 by price
/// (0x5cace0); the ctor sets 1 (`in_ECX[0x30] = 1`) [R].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GraveSort {
    RawId,
    Cost,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Graveyard {
    /// The graveyard building whose button opened it.
    pub at: Id,
    pub sort: GraveSort,
    /// +0x38: the selected row, −1 for none.
    pub sel: i32,
    /// +0x3c/+0x40: the dead heroes in row order.
    pub rows: Vec<Id>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PartyWin {
    pub tavern: Id,
    /// `party_pool_LIST`: candidates by raw id (0x5b5180).
    pub pool: Vec<Id>,
    /// The chosen heroes, the commander first (0x5b54f0).
    pub chosen: Vec<Id>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LordsWin {
    pub hall: Id,
    pub sel: Option<usize>,
    /// (lord id, price) in `select_lord_LIST` order (0x4da110).
    pub rows: Vec<(String, f32)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FlagList {
    pub flag: Id,
    /// FlagListPanel_Close: hidden until another flag is selected.
    pub closed: bool,
}

/// What a click in one of these windows asks for.
#[derive(Debug, Clone, PartialEq)]
pub enum PanelAction {
    Command(Command),
    Select(Id),
    None,
}

#[derive(Default)]
pub struct BuildingPanels {
    pub graveyard: Option<Graveyard>,
    pub party: Option<PartyWin>,
    pub lords: Option<LordsWin>,
    pub flag: Option<FlagList>,
    /// The building whose production line is shown, and its entries.
    pub production: Option<(Id, Vec<(String, bool, f32)>)>,
    /// What each list was last filled with.
    shown: BTreeMap<&'static str, Vec<ListItem>>,
    /// `/interface/dynamic/ui_modes.xml`, read on first use.
    modes: Option<UiModes>,
}

/// The two-state `%d` colour of the money column (0x46d330, 0x46cf60):
/// green when the treasury holds the price, else red.
pub fn money_text(price: f32, treasury: f32) -> String {
    let n = price as i64;
    if price <= treasury {
        format!("<green>{n}</green>")
    } else {
        format!("<red>{n}</red>")
    }
}

/// The dead heroes of kingdom `k` in the panel's order (0x5c95c0): by raw
/// id or by resurrection price, ties in death order [I: std::sort is not
/// stable; the port keeps death order].
pub fn grave_rows(w: &World, k: usize, sort: GraveSort) -> Vec<Id> {
    let mut v: Vec<(String, f32, Id)> = w.dead_heroes(k).iter().map(|e| (e.def.name.to_ascii_lowercase(), w.resurrect_price(e), e.id)).collect();
    match sort {
        GraveSort::RawId => v.sort_by(|a, b| a.0.cmp(&b.0)),
        GraveSort::Cost => v.sort_by(|a, b| a.1.total_cmp(&b.1)),
    }
    v.into_iter().map(|x| x.2).collect()
}

/// 0x5c95c0 keeps the selected row, clamped to the rows; none when the
/// list is empty (0x5c8fb0 with no entity sets −1).
pub fn clamp_sel(sel: i32, n: usize) -> i32 {
    if n == 0 {
        -1
    } else {
        sel.clamp(0, n as i32 - 1)
    }
}

/// The party manager's buttons (0x5b5180) and hint (0x5b3e40).
#[derive(Debug, Clone, PartialEq)]
pub struct PartyState {
    /// BUTTON_OK: the tavern is the player's, the treasury holds
    /// m2PartyGatherCost and more than one slot is filled (0x4f5f00).
    pub ok: bool,
    /// BUTTON_RND: a free slot (0x4f5f50) and someone in the pool.
    pub rnd: bool,
    /// BUTTON_clear: someone chosen.
    pub clear: bool,
    /// The `party_hint_text` key: `#uiPartyAddLeader`, `#uiPartyOpen`,
    /// `#uiPartyAddHero`, or None for the cost line.
    pub hint: Option<&'static str>,
}

pub fn party_state(w: &World, p: &PartyWin) -> PartyState {
    let b = w.builder(p.tavern);
    let casting = b.is_some_and(|b| b.casting);
    let filled = b.map_or(0, |b| b.slots.iter().filter(|s| s.hero.is_some()).count());
    let mine = w.ents.get(&p.tavern).is_some_and(|t| t.kingdom.is_some() && t.kingdom == w.player);
    let ok = mine && casting && w.treasury(w.player) >= w.heroes.c.party_cost && filled > 1;
    let free = b.is_some_and(|b| b.slots.iter().any(|s| s.hero.is_none()));
    let rnd = mine && casting && free && !p.pool.is_empty();
    let clear = casting && filled > 0;
    // 0x5b3e40 with +2 pool empty, +3 no commander, +4 no other member.
    let (pool_empty, no_leader, no_members) = (p.pool.is_empty(), p.chosen.is_empty(), p.chosen.len() < 2);
    let hint = if !pool_empty && no_leader {
        Some("#uiPartyAddLeader")
    } else if pool_empty && no_leader && no_members {
        Some("#uiPartyOpen")
    } else if !(pool_empty && no_leader) && no_members {
        Some("#uiPartyAddHero")
    } else {
        None
    };
    PartyState { ok, rnd, clear, hint }
}

/// A row of `TMP_LIST_UNIT48` for a dead hero (0x46d330 with the money
/// columns): `obj_name`, `obj_icon`, `obj_level`, `obj_money` (green/red
/// price), `obj_text` (`#uiGaveUserAction`, `…Gold` when the treasury is
/// short), `tag`.
fn unit48_row(gui: &Gui, name: String, raw: &str, level: u32, money: Option<(f32, f32)>, tag: String) -> ListItem {
    let mut vars = vec![
        ("obj_name".to_owned(), Value::Str(name)),
        ("obj_level".to_owned(), Value::Str(level.max(1).to_string())),
        ("tag".to_owned(), Value::Str(tag)),
        ("list_unit_lord_status_vis".to_owned(), Value::Bool(false)),
        ("list_unit_leader_status_vis".to_owned(), Value::Bool(false)),
    ];
    match money {
        Some((price, gold)) => {
            vars.push(("obj_money".into(), Value::Str(money_text(price, gold))));
            let key = if gold < price { "#uiGaveUserActionGold" } else { "#uiGaveUserAction" };
            vars.push(("obj_text".into(), Value::Str(gui.loc.resolve(key).to_owned())));
        }
        None => {
            vars.push(("obj_money".into(), Value::Str(String::new())));
            vars.push(("obj_text".into(), Value::Str(String::new())));
        }
    }
    if let Some(t) = image_of(gui, raw) {
        vars.push(("obj_icon".into(), Value::Str(t)));
    }
    ListItem { captions: Vec::new(), textures: Vec::new(), vars }
}

/// A hero's shown name: its NameExtender name (lords window or the
/// generator 0x568240, `world::names`), else its type.
pub fn hero_name(gui: &Gui, w: &World, id: Id, raw: &str) -> String {
    w.heroes.names.get(&id).cloned().unwrap_or_else(|| entity_name(gui, raw))
}

fn set_top_visible(win: &mut Window, name: &str, on: bool) {
    if let Some(c) = win.root.children.iter_mut().find(|c| c.name.eq_ignore_ascii_case(name)) {
        c.props.set("visible", Value::Bool(on));
    }
}

fn set_active(win: &mut Window, name: &str, on: bool) {
    if let Some(c) = win.root.find_mut(name) {
        c.props.set("active", Value::Bool(on));
    }
}

impl BuildingPanels {
    /// The `ui_modes.xml` flags of a raw (the file read on first use).
    pub fn mode(&mut self, vfs: &Vfs, raw: &str) -> UiMode {
        self.modes.get_or_insert_with(|| UiModes::load(vfs)).of(raw)
    }

    /// Fill a list only when its rows changed.
    fn fill(&mut self, win: &mut Window, gui: &Gui, vfs: &Vfs, list: &'static str, items: Vec<ListItem>, sel: Option<usize>) {
        let mut key = items.clone();
        if let Some(s) = sel {
            key.push(ListItem { captions: Vec::new(), textures: Vec::new(), vars: vec![("#sel".into(), Value::Int(s as i32))] });
        }
        if self.shown.get(list) == Some(&key) {
            return;
        }
        win.fill_list(gui, vfs, list, &items, sel, None);
        self.shown.insert(list, key);
    }

    /// GraveyardResurrectAction (the graveyard's button) and G: open it.
    pub fn open_graveyard(&mut self, at: Id) {
        let sort = self.graveyard.as_ref().map_or(GraveSort::Cost, |g| g.sort);
        self.graveyard = Some(Graveyard { at, sort, sel: 0, rows: Vec::new() });
    }

    /// The tavern's GatherPartyAction: open the party manager.
    pub fn open_party(&mut self, tavern: Id) {
        self.party = Some(PartyWin { tavern, pool: Vec::new(), chosen: Vec::new() });
    }

    /// HallOfLordsOpenLordListAction: open the lords' list.
    pub fn open_lords(&mut self, hall: Id) {
        self.lords = Some(LordsWin { hall, sel: None, rows: Vec::new() });
    }

    /// Whether any of these windows is up (Escape closes them first).
    pub fn any_open(&self) -> bool {
        self.graveyard.is_some() || self.party.is_some() || self.lords.is_some()
    }

    /// Escape: close the topmost window (the party manager cancels).
    pub fn close_top(&mut self) -> PanelAction {
        if let Some(p) = self.party.take() {
            return PanelAction::Command(Command::ApproveParty { tavern: p.tavern, ok: false });
        }
        if self.lords.take().is_some() || self.graveyard.take().is_some() {
            return PanelAction::None;
        }
        PanelAction::None
    }

    /// Refresh every window from the world (each frame; lists refill only
    /// when their rows change).
    pub fn update(&mut self, win: &mut Window, gui: &Gui, vfs: &Vfs, w: &World, sel: Option<Id>) {
        let k = w.player;
        let gold = w.treasury(k);
        // ---- graveyard
        if let (Some(g), Some(k)) = (self.graveyard.as_mut(), k) {
            if !w.ents.get(&g.at).is_some_and(|e| e.alive) {
                self.graveyard = None;
            } else {
                g.rows = grave_rows(w, k, g.sort);
                g.sel = clamp_sel(g.sel, g.rows.len());
            }
        }
        set_top_visible(win, "GRAVEYARD", self.graveyard.is_some());
        if let Some(g) = self.graveyard.clone() {
            let dead = w.dead_heroes(k.unwrap_or(0));
            let items: Vec<ListItem> = g
                .rows
                .iter()
                .filter_map(|id| dead.iter().find(|e| e.id == *id))
                .map(|e| unit48_row(gui, hero_name(gui, w, e.id, &e.def.name), &e.def.name, e.fighter.level.level, Some((w.resurrect_price(e), gold)), e.id.to_string()))
                .collect();
            let s = (g.sel >= 0).then_some(g.sel as usize);
            self.fill(win, gui, vfs, "greveyard_LIST", items, s);
            // 0x5c8fb0: BUT_holy_res is active when the treasury holds the
            // selected hero's price.
            let price = s.and_then(|i| g.rows.get(i)).and_then(|id| dead.iter().find(|e| e.id == *id)).map(|e| w.resurrect_price(e));
            set_active(win, "BUT_holy_res", price.is_some_and(|p| p <= gold));
        }
        // ---- party manager: shown while the tavern casts.
        if let Some(p) = self.party.as_mut() {
            if !w.builder(p.tavern).is_some_and(|b| b.casting) && !w.can_gather(p.tavern) {
                self.party = None;
            } else {
                let mut pool: Vec<(String, Id)> = w.party_candidates(p.tavern).into_iter().filter_map(|h| w.ents.get(&h).map(|e| (e.def.name.to_ascii_lowercase(), h))).collect();
                pool.sort();
                p.pool = pool.into_iter().map(|x| x.1).collect();
                p.chosen = w.builder(p.tavern).map(|b| b.slots.iter().filter_map(|s| s.hero).collect()).unwrap_or_default();
            }
        }
        win.set_var("panel_party_manager_vis", Value::Bool(self.party.is_some()));
        set_top_visible(win, "panel_party_manager", self.party.is_some());
        if let Some(p) = self.party.clone() {
            let row = |id: &Id| w.ents.get(id).map(|_| Panels::hero_row(gui, w, *id));
            self.fill(win, gui, vfs, "party_pool_LIST", p.pool.iter().filter_map(row).collect(), None);
            self.fill(win, gui, vfs, "comander_party_selected_LIST", p.chosen.iter().take(1).filter_map(row).collect(), None);
            self.fill(win, gui, vfs, "party_selected_LIST2", p.chosen.iter().skip(1).filter_map(row).collect(), None);
            let st = party_state(w, &p);
            set_active(win, "BUTTON_OK", st.ok);
            set_active(win, "BUTTON_RND", st.rnd);
            set_active(win, "BUTTON_clear", st.clear);
            // "%1% $%2%" with #uiGatherPartyCost and the cost.
            let text = match st.hint {
                Some(key) => gui.loc.resolve(key).to_owned(),
                None => format!("{} ${}", gui.loc.resolve("#uiGatherPartyCost"), w.heroes.c.party_cost as i64),
            };
            if !win.set_var("party_hint_text_caption", Value::Str(text.clone())) {
                if let Some(c) = win.root.find_mut("party_hint_text") {
                    c.props.set("caption", Value::Str(text));
                }
            }
        }
        // ---- Hall of Lords
        if let (Some(l), Some(k)) = (self.lords.as_mut(), k) {
            if !w.ents.get(&l.hall).is_some_and(|e| e.alive) {
                self.lords = None;
            } else {
                l.rows = w.lord_offers(k);
                if l.sel.is_some_and(|s| s >= l.rows.len()) {
                    l.sel = None;
                }
            }
        }
        set_top_visible(win, "Lord_selection", self.lords.is_some());
        if let Some(l) = self.lords.clone() {
            let items = l
                .rows
                .iter()
                .map(|(m, price)| {
                    let rec = w.heroes.roster.lords.iter().find(|r| r.mission.eq_ignore_ascii_case(m));
                    let (name, raw, level) = rec.map(|r| (r.name.clone(), r.unit_type.clone(), r.level)).unwrap_or_default();
                    let mut row = unit48_row(gui, if name.is_empty() { entity_name(gui, &raw) } else { name }, &raw, level, Some((*price, gold)), m.clone());
                    // 0x46cf60: no action text, the laurel shown [R run
                    // lords13-6436: `obj_transfer_txt` empty,
                    // `panel_lord_status` IMG_LAUREL visible].
                    for (k, v) in row.vars.iter_mut() {
                        match k.as_str() {
                            "obj_text" => *v = Value::Str(String::new()),
                            "list_unit_lord_status_vis" => *v = Value::Bool(true),
                            _ => {}
                        }
                    }
                    row
                })
                .collect();
            self.fill(win, gui, vfs, "select_lord_LIST", items, l.sel);
            let ok = l.sel.and_then(|s| l.rows.get(s)).is_some_and(|(_, p)| *p <= gold) && w.can_summon(l.hall);
            set_active(win, "BUT_select_lord", ok);
        }
        // ---- flag list: a selected flag of the player's, not a fear flag
        // (0x728760: kinds 2 and 4 show none).
        let flag = sel.and_then(|id| w.flags.iter().find(|f| f.id == id)).filter(|f| Some(f.kingdom) == k && f.kind != m2_game::targets::flags::FlagKind::Fear);
        match (flag, self.flag.as_mut()) {
            (Some(f), Some(fl)) if fl.flag == f.id => {}
            (Some(f), _) => self.flag = Some(FlagList { flag: f.id, closed: false }),
            (None, _) => self.flag = None,
        }
        let show = flag.is_some() && self.flag.as_ref().is_some_and(|f| !f.closed);
        set_top_visible(win, "FLAG_LIST", show);
        if let (true, Some(f)) = (show, flag) {
            use m2_game::targets::flags::FlagKind as F;
            // The tables at 0xa0ba7c / 0xa0ba8c by kind [O].
            let (title, icon) = match f.kind {
                F::Attack => ("#uiFlagAttack_hint", "m2_but_flag_attack_h"),
                F::Protect => ("#uiFlagProtect_hint", "m2_but_flag_defend_h"),
                F::Fear => ("#uiFlagFear_hint", "m2_but_flag_fear_h"),
                F::Explore => ("#uiFlagExplore_hint", "m2_but_flag_explore_h"),
            };
            let title = m2_ui::hint::tag_field(&m2_ui::hint::parse_tag(gui.loc.resolve(title)), "name").map(|s| gui.loc.resolve(s).to_owned()).unwrap_or_else(|| gui.loc.resolve(title).to_owned());
            if !win.set_var("win_title_text_flag_caption", Value::Str(title.clone())) {
                if let Some(c) = win.root.find_mut("win_title_text_flag") {
                    c.props.set("caption", Value::Str(title));
                }
            }
            if let Some(c) = win.root.find_mut("PANEl_flag_type_ico") {
                c.props.set("texture", Value::Str(icon.to_ascii_uppercase()));
            }
            // 0x728440: the flag's heroes, rows of 0x46da40 without money.
            let items = f.heroes.iter().filter_map(|h| w.ents.get(h)).map(|e| unit48_row(gui, hero_name(gui, w, e.id, &e.def.name), &e.def.name, e.fighter.level.level, None, e.id.to_string())).collect();
            self.fill(win, gui, vfs, "FLAG_LIST_heroes", items, None);
        }
        // ---- production line of the selected building (0x5af5a0): the
        // front is `img_product` with the bar, the rest the list.
        let building = sel.filter(|id| w.ents.get(id).is_some_and(|e| e.kind == Kind::Building && e.alive && e.kingdom.is_some() && e.kingdom == k));
        let list = building.map(|b| w.production_list(b)).unwrap_or_default();
        win.set_var("bar_production_value", Value::Int(list.first().map_or(0, |e| (e.2.clamp(0.0, 1.0) * 100.0) as i32)));
        if let Some((name, research, _)) = list.first() {
            let tex = production_icon(gui, name, *research);
            win.set_var("img_product", Value::Str(tex));
        }
        let items = production_rows(gui, &list);
        self.fill(win, gui, vfs, "LIST_production", items, None);
        self.production = building.filter(|_| !list.is_empty()).map(|b| (b, list));
        if let Some(c) = win.root.find_mut("panel_production") {
            c.props.set("visible", Value::Bool(self.production.is_some()));
        }
        // ---- citizens (0x5d6520)
        self.fill_citizens(win, gui, vfs, w, sel);
    }

    /// `LIST_sitizens` and its container (0x5d6520): one row per
    /// `citizen_info` of the building's `.citizen_options` (then the
    /// visitors row, see `citizen_rows`), its icon, the
    /// hint `name{<localize>}` and the count of the kingdom's living units
    /// of its types (0x711330 over the kingdom statistic); an enemy
    /// building shows no counts, and skips the `hide_for_enemies` rows.
    fn fill_citizens(&mut self, win: &mut Window, gui: &Gui, vfs: &Vfs, w: &World, sel: Option<Id>) {
        // 0x5d7c30 runs it for every building: the container shows, the
        // rows are what `citizen_rows` finds.
        let e = sel.and_then(|id| w.ents.get(&id)).filter(|e| e.alive && e.kind == Kind::Building);
        if let Some(c) = win.root.find_mut("inventory_sitizens_container") {
            c.props.set("visible", Value::Bool(e.is_some()));
        }
        let Some(e) = e else { return };
        let enemy = match (e.kingdom, w.player) {
            (Some(a), Some(b)) => a != b,
            _ => true,
        };
        let modes = self.modes.get_or_insert_with(|| UiModes::load(vfs));
        let items = citizen_rows(w, e.id, enemy, modes.of(&e.def.name))
            .into_iter()
            .map(|r| {
                let hint = gui.loc.resolve(&r.hint).to_owned();
                let vars = vec![("obj_icon".to_owned(), Value::Str(r.icon)), ("tag".to_owned(), Value::Str(r.tag)), ("obj_text".into(), Value::Str(r.text)), ("hint".into(), Value::Str(hint))];
                ListItem { captions: Vec::new(), textures: Vec::new(), vars }
            })
            .collect();
        self.fill(win, gui, vfs, "LIST_sitizens", items, None);
    }

    /// A click on a row or button of these windows.
    pub fn click(&mut self, w: &World, action: &str, component: &str, row: Option<usize>, double: bool) -> PanelAction {
        let k = w.player;
        match action {
            "GraveyardClose" => self.graveyard = None,
            "LordsPanelClose" => self.lords = None,
            "FlagListPanel_Close" => {
                if let Some(f) = &mut self.flag {
                    f.closed = true;
                }
            }
            // The lords' header shares the graveyard's sort actions.
            "GraveyardSortByRawId" | "GraveyardSortByCost" if component.contains("lord") => {
                if let Some(l) = &mut self.lords {
                    let by_cost = action == "GraveyardSortByCost";
                    let mut rows = l.rows.clone();
                    if by_cost {
                        rows.sort_by(|a, b| a.1.total_cmp(&b.1));
                    }
                    l.sel = None;
                    l.rows = rows;
                }
            }
            "GraveyardSortByRawId" | "GraveyardSortByCost" => {
                if let Some(g) = &mut self.graveyard {
                    g.sort = if action == "GraveyardSortByCost" { GraveSort::Cost } else { GraveSort::RawId };
                }
            }
            "GraveyardSelectItem" => {
                if let (Some(g), Some(i)) = (&mut self.graveyard, row) {
                    g.sel = clamp_sel(i as i32, g.rows.len());
                }
                if double {
                    return self.resurrect(w);
                }
            }
            "GraveyardResurrectHero" => {
                if let (Some(g), Some(i)) = (&mut self.graveyard, row) {
                    g.sel = clamp_sel(i as i32, g.rows.len());
                }
                return self.resurrect(w);
            }
            "PartyPanel_ListItemClick" => {
                let (Some(p), Some(i)) = (&self.party, row) else { return PanelAction::None };
                let hero = match component {
                    "party_pool_LIST" => p.pool.get(i).map(|h| (true, *h)),
                    "comander_party_selected_LIST" => p.chosen.first().map(|h| (false, *h)),
                    _ => p.chosen.get(i + 1).map(|h| (false, *h)),
                };
                return match hero {
                    Some((true, hero)) => PanelAction::Command(Command::AddPartyMember { tavern: p.tavern, hero }),
                    Some((false, hero)) => PanelAction::Command(Command::RemovePartyMember { tavern: p.tavern, hero }),
                    None => PanelAction::None,
                };
            }
            "PartyPanel_Ok" | "PartyPanel_Rnd" | "PartyPanel_Clear" | "PartyPanel_Cancel" => {
                let Some(p) = self.party.clone() else { return PanelAction::None };
                let st = party_state(w, &p);
                let t = p.tavern;
                return match action {
                    "PartyPanel_Ok" if st.ok => {
                        self.party = None;
                        PanelAction::Command(Command::ApproveParty { tavern: t, ok: true })
                    }
                    "PartyPanel_Rnd" if st.rnd => PanelAction::Command(Command::RandomFillParty { tavern: t }),
                    "PartyPanel_Clear" if st.clear => PanelAction::Command(Command::ClearParty { tavern: t }),
                    "PartyPanel_Cancel" => {
                        self.party = None;
                        PanelAction::Command(Command::ApproveParty { tavern: t, ok: false })
                    }
                    _ => PanelAction::None,
                };
            }
            "LordsListSelectItem" => {
                if let (Some(l), Some(i)) = (&mut self.lords, row) {
                    l.sel = (i < l.rows.len()).then_some(i);
                }
                if double {
                    return self.summon(w);
                }
            }
            "SummonSelectedLord" => {
                if let (Some(l), Some(i)) = (&mut self.lords, row) {
                    l.sel = (i < l.rows.len()).then_some(i);
                }
                return self.summon(w);
            }
            // ProductionListItemDbClickAction → DeleteProductionRequest.
            "ProductionListItemDbClickAction" => {
                if let (Some((b, list)), Some(i)) = (&self.production, row) {
                    let index = i + 1;
                    if index < list.len() && k.is_some() {
                        return PanelAction::Command(Command::CancelProduction { building: *b, index: index as u8 });
                    }
                }
            }
            "FlagListHero" => {
                let f = self.flag.as_ref().and_then(|f| w.flags.iter().find(|x| x.id == f.flag));
                if let Some(h) = row.and_then(|i| f.and_then(|f| f.heroes.get(i))) {
                    return PanelAction::Select(*h);
                }
            }
            _ => {}
        }
        PanelAction::None
    }

    fn resurrect(&mut self, w: &World) -> PanelAction {
        let (Some(g), Some(k)) = (&self.graveyard, w.player) else { return PanelAction::None };
        let Some(hero) = (g.sel >= 0).then(|| g.rows.get(g.sel as usize)).flatten().copied() else { return PanelAction::None };
        PanelAction::Command(Command::Resurrect { graveyard: g.at, hero, kingdom: k as u8 })
    }

    fn summon(&mut self, w: &World) -> PanelAction {
        let Some(l) = &self.lords else { return PanelAction::None };
        let Some((m, price)) = l.sel.and_then(|s| l.rows.get(s)).cloned() else { return PanelAction::None };
        if price > w.treasury(w.player) {
            return PanelAction::None;
        }
        let hall = l.hall;
        self.lords = None;
        PanelAction::Command(Command::SummonLord { hall, mission: m })
    }
}

/// The per-raw interface flags of `/interface/dynamic/ui_modes.xml`
/// (reader 0x40d4a0, record 0x40c410: `seller` +0, `ttxhint` +1, `level`
/// +2, `merchandise` +5, `tenants` +6, `visitors` +7; defaults at
/// 0x9afabc: seller 0, the others 1) [O]. Only the two 0x5d6520 reads are
/// kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UiMode {
    /// +0: `b_seller` (0x5d6520's seller rows).
    pub seller: bool,
    /// +1: `b_ttxhint`.
    pub ttxhint: bool,
    /// +2: `b_level`.
    pub level: bool,
    /// +3: `b_cash` (0x5d7c30's gold box, read through 0x40c4e0).
    pub cash: bool,
    /// +4: `b_log`.
    pub log: bool,
    /// +5: `b_merchandise`.
    pub merchandise: bool,
    /// +6: `b_tenants`.
    pub tenants: bool,
    /// +7: `b_visitors` (0x5d6520's visitors row).
    pub visitors: bool,
}

impl Default for UiMode {
    fn default() -> Self {
        UiMode { seller: false, ttxhint: true, level: true, cash: true, log: true, merchandise: true, tenants: true, visitors: true }
    }
}

#[derive(Debug, Clone, Default)]
pub struct UiModes(BTreeMap<String, UiMode>);

impl UiModes {
    /// `/ui_modes.xml` is in XMLFileMerger's table with the generic merge
    /// (0x730330, entry at 0x8c1b58), so the copies the repository merges
    /// ([`Vfs::read_merged`]: resource_patch.pak, then the DLC paks and the
    /// expansion's) are read in order; a later row of a raw replaces an
    /// earlier one [I].
    pub fn load(vfs: &Vfs) -> UiModes {
        let mut out = BTreeMap::new();
        let roots: Vec<m2_txml::Node> = vfs.read_merged("interface/dynamic/ui_modes.xml").unwrap_or_default().iter().filter_map(|d| m2_txml::parse_any(d).ok()).collect();
        for n in roots.iter().flat_map(|r| &r.children) {
            let flag = |k: &str, d: bool| match n.value(k) {
                Some(m2_txml::Value::Bool(b)) => *b,
                Some(m2_txml::Value::Int(i)) => *i != 0,
                _ => d,
            };
            let d = UiMode::default();
            out.insert(
                n.name.to_ascii_lowercase(),
                UiMode {
                    seller: flag("seller", d.seller),
                    ttxhint: flag("ttxhint", d.ttxhint),
                    level: flag("level", d.level),
                    cash: flag("cash", d.cash),
                    log: flag("log", d.log),
                    merchandise: flag("merchandise", d.merchandise),
                    tenants: flag("tenants", d.tenants),
                    visitors: flag("visitors", d.visitors),
                },
            );
        }
        UiModes(out)
    }

    pub fn entries(&self) -> impl Iterator<Item = (&String, &UiMode)> {
        self.0.iter()
    }

    pub fn of(&self, raw: &str) -> UiMode {
        self.0.get(&raw.to_ascii_lowercase()).copied().unwrap_or_default()
    }
}

/// One `LIST_sitizens` row (0x46bcb0: icon, tag, text).
#[derive(Debug, Clone, PartialEq)]
pub struct CitizenRow {
    pub icon: String,
    pub tag: String,
    pub text: String,
    /// The localization key the port's hint shows.
    pub hint: String,
}

impl CitizenRow {
    /// A row of a raw type: `IMG_<raw>` (0x4f9b00) and
    /// `name{#<raw>_name}about{#<raw>_desc}` (0x63ca90).
    fn of_raw(raw: &str, text: String) -> CitizenRow {
        CitizenRow { icon: format!("IMG_{raw}"), tag: format!("name{{#{raw}_name}}about{{#{raw}_desc}}"), text, hint: format!("#{raw}_name") }
    }
}

/// The `LIST_sitizens` rows of building `id` (0x5d6520), in its order:
/// 1. one per `citizen_info` of `.citizen_options`: the icon,
///    `name{<localize>}`, the count of the kingdom's living units of its
///    types (0x711330); an enemy building shows no counts and skips the
///    `hide_for_enemies` rows;
/// 2. a seller (`ui_modes.xml` `b_seller`: the expansion's guilds, its
///    hall of lords, the father frost temple): one
///    row per unit its shop sells, with the number of the building's own
///    units of that raw (0x710cf0 over its units list), then `/<Max
///    count>` when the commodity has one (the parameter of type 6
///    [I: read as Max count]); no text for an enemy;
/// 3. a hall of lords (0x5724c0, class `hall_lords`): its first three
///    lords (no text), then `img_tenants`, `name{#uiCardTenants}` and
///    `n/3`, n counted to at most 4 (the loop breaks past 3); no text for
///    an enemy [I: the lords are the kingdom's, the hall's list was not
///    identified; the lords' row indices are read as following on];
/// 4. only when none of the above gave a row: a spawner's local
///    executors (0x68a0c0 over the list at +0x54): `IMG_<raw>`,
///    `name{#<raw>_name} about{#<raw>_desc}` and `spawned/max count`
///    (0x46eae0, 0x5c6560, "%d/%d") [I: unit programs only, live units
///    counted];
/// 5. for a building of the player's with a Home extender (index
///    0x429310) and `b_visitors`: `IMG_VISITORS`, `name{#uiCardVisitors}`
///    and the number of units inside. The real castle's fourth slot [R].
pub fn citizen_rows(w: &World, id: Id, enemy: bool, mode: UiMode) -> Vec<CitizenRow> {
    let Some(e) = w.ents.get(&id) else { return Vec::new() };
    let k = e.kingdom;
    let mut rows: Vec<CitizenRow> = e
        .def
        .citizens
        .iter()
        .filter(|c| !(enemy && c.hide_for_enemies))
        .map(|c| {
            let n = (!enemy).then(|| w.ents.values().filter(|u| u.alive && u.kind == Kind::Unit && u.kingdom == k && c.entities.iter().any(|r| r.eq_ignore_ascii_case(&u.def.name))).count());
            CitizenRow { icon: c.icon.clone(), tag: format!("name{{{}}}", c.localize), text: n.map(|n| n.to_string()).unwrap_or_default(), hint: c.localize.split_whitespace().next().unwrap_or("").to_owned() }
        })
        .collect();
    if mode.seller {
        if let Some(shop) = w.shops.by_entity(&e.def.name).filter(|sh| w.version_ok(sh.version)) {
            for c in shop.list(CommodityType::Units).iter().filter(|c| w.version_ok(c.version)) {
                let CommodityKind::Unit { entity, max_count, .. } = &c.kind else { continue };
                let text = if enemy {
                    String::new()
                } else {
                    let n = w.ents.values().filter(|u| u.alive && u.home == Some(id) && u.def.name.eq_ignore_ascii_case(entity)).count();
                    match max_count {
                        Some(m) if *m > 0 => format!("{n}/{m}"),
                        _ => n.to_string(),
                    }
                };
                rows.push(CitizenRow::of_raw(entity, text));
            }
        }
    }
    if e.has_class("hall_lords") {
        let mut lords: Vec<&crate::world::Ent> = w.ents.values().filter(|u| u.alive && u.kingdom.is_some() && u.kingdom == k && w.lord_id(u.id).is_some()).collect();
        lords.sort_by_key(|u| u.id);
        for u in lords.iter().take(3) {
            rows.push(CitizenRow::of_raw(&u.def.name, String::new()));
        }
        let text = if enemy { String::new() } else { format!("{}/3", lords.len().min(4)) };
        rows.push(CitizenRow { icon: "img_tenants".into(), tag: "name{#uiCardTenants}".into(), text, hint: "#uiCardTenants".into() });
    }
    if rows.is_empty() {
        if let Some(sp) = &e.spawner {
            for ex in sp.locals.iter().flatten() {
                let Executor::Lair(l) = ex else { continue };
                let Some(p) = w.locals.find(&l.program) else { continue };
                let SpawnType::Unit(u) = &p.ty else { continue };
                let n = l.spawned.iter().filter(|s| w.ents.get(s).is_some_and(|x| x.alive)).count();
                let raw = &u.raw;
                rows.push(CitizenRow { icon: format!("IMG_{raw}"), tag: format!("name{{#{raw}_name}} about{{#{raw}_desc}}"), text: format!("{n}/{}", p.max_count), hint: format!("#{raw}_name") });
            }
        }
    }
    if !enemy && mode.visitors && e.def.home {
        let n = w.ents.values().filter(|u| u.alive && u.inside == Some(id)).count();
        rows.push(CitizenRow { icon: "IMG_VISITORS".into(), tag: "name{#uiCardVisitors}".into(), text: n.to_string(), hint: "#uiCardVisitors".into() });
    }
    rows
}

/// A production entry's icon (the request's texture, +0x1c): the hero's
/// `IMG_<raw>`, an invention's `BUT_<name>` [I].
pub fn production_icon(gui: &Gui, name: &str, research: bool) -> String {
    let cands = if research { [format!("BUT_{name}"), format!("IMG_{name}"), format!("ICON_{name}")] } else { [format!("IMG_{name}"), format!("BUT_{name}"), format!("ICON_{name}")] };
    cands.iter().find(|t| crate::panels::has_texture(gui, t)).cloned().unwrap_or_else(|| cands[0].clone())
}

/// The `LIST_production` rows (0x5af5a0) [O, REA kai-decomp]. 0x5b0320
/// passes the UI records from the second one on (`begin + 0x5c`); the
/// front is `img_product` and the bar (0x5b0110). Each record (0x5c bytes,
/// built by 0x5b0e10 from a ProductionOrderRequest) has +0 the request's
/// string +0x14, +0x1c the icon (0x5af7a0), +0x38 a text, +0x54 the price,
/// +0x58 the request kind (+0xc). A record of kind 2 makes no row; every
/// other one makes exactly two vars, `tag` (from +0) then `obj_icon`
/// (from +0x1c). The kinds are set by the request ctor 0x57cdf0: 0 a hero
/// hire (RecruitHeroOrderCallback, 0x586110 / 0x57d390), 1 an invention
/// (InventionOrderCallback, 0x580290 / 0x57d620), 2 a temporary action
/// (BuyTemporaryActionOrderCallback, 0x581d20 / 0x57d8b0) [O, REA rest-a];
/// the port keeps temporary actions in their holder (unitup.rs), never in
/// the production list, so none needs skipping. The tag: DeleteProductionRequest
/// finds its record by comparing +0 strings from the front (0x5af970); +0
/// is the game-queue entry's GUID string [R run 44612, gaps row 175]. The
/// port has no GUIDs: its tag is the request's queue index, unique in the
/// same way, which the click maps back.
pub fn production_rows(gui: &Gui, list: &[(String, bool, f32)]) -> Vec<ListItem> {
    list.iter()
        .enumerate()
        .skip(1)
        .map(|(i, (name, research, _))| ListItem { captions: Vec::new(), textures: Vec::new(), vars: vec![("tag".into(), Value::Str(i.to_string())), ("obj_icon".into(), Value::Str(production_icon(gui, name, *research)))] })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use m2_ui::Component;
    use m2_sim::loco::V2;

    /// 0x5af5a0's row layout: the front is not a row, then one row per
    /// record with `tag` then `obj_icon`, tags distinct [O].
    #[test]
    fn install_production_rows_match_0x5af5a0() {
        let Some((gui, _vfs, _w)) = world() else { return };
        assert!(production_rows(&gui, &[]).is_empty());
        let list = vec![("hero_mage".to_owned(), false, 0.5), ("hero_mage".to_owned(), false, 0.0), ("fireball".to_owned(), true, 0.0)];
        let rows = production_rows(&gui, &list);
        assert_eq!(rows.len(), 2);
        let names: Vec<Vec<&str>> = rows.iter().map(|r| r.vars.iter().map(|v| v.0.as_str()).collect()).collect();
        assert_eq!(names, vec![vec!["tag", "obj_icon"]; 2]);
        assert_eq!(rows[0].vars[1].1, Value::Str(production_icon(&gui, "hero_mage", false)));
        assert_eq!(rows[1].vars[1].1, Value::Str(production_icon(&gui, "fireball", true)));
        assert_ne!(rows[0].vars[0].1, rows[1].vars[0].1);
    }

    #[test]
    fn money_colour_and_selection_clamp() {
        assert_eq!(money_text(100.0, 100.0), "<green>100</green>");
        assert_eq!(money_text(100.5, 100.0), "<red>100</red>");
        assert_eq!(clamp_sel(5, 3), 2);
        assert_eq!(clamp_sel(-1, 3), 0);
        assert_eq!(clamp_sel(2, 0), -1);
    }

    fn world() -> Option<(Gui, std::sync::Arc<Vfs>, World)> {
        let vfs = m2_game::install::vfs()?;
        let gui = Gui::load(&vfs).unwrap();
        let vfs = std::sync::Arc::new(vfs);
        let mut w = World::load(vfs.clone(), "map/single_missions/single_01", 0.0, 1).unwrap();
        w.quant(crate::world::TICK_MS);
        Some((gui, vfs, w))
    }

    #[test]
    fn install_castle_lists_its_citizens() {
        let Some((gui, vfs, w)) = world() else { return };
        let castle = w.ents.values().find(|e| e.has_class("castle") && e.kingdom == w.player).unwrap().id;
        let rows = citizen_rows(&w, castle, false, UiModes::load(&vfs).of("castle"));
        assert_eq!(rows.len(), 4, "{rows:?}");
        assert_eq!(rows[0].icon, "IMG_peasant_male");
        assert_eq!(rows[3].icon, "IMG_VISITORS");
        assert!(crate::panels::has_texture(&gui, "IMG_VISITORS"));
        assert!(rows.iter().all(|r| !r.text.is_empty()));
        // Filled into the layout's list.
        let mut win = gui.window(&vfs, "GAME_WINDOW").unwrap();
        win.layout(1024, 768);
        let mut p = BuildingPanels::default();
        p.update(&mut win, &gui, &vfs, &w, Some(castle));
        let list = win.root.find("LIST_sitizens").unwrap();
        assert_eq!(list.children.iter().filter(|c| c.name.strip_prefix("item").is_some_and(|n| n.parse::<usize>().is_ok())).count(), 4);
    }

    #[test]
    fn install_graveyard_panel_raises_the_selected_hero() {
        let Some((gui, vfs, mut w)) = world() else { return };
        let k = w.player.unwrap();
        // Two dead heroes of the player.
        let castle = w.ents.values().find(|e| e.has_class("castle") && e.kingdom == w.player).unwrap();
        let at = castle.pos;
        let a = w.spawn_unit_at("hero_warrior", at, Some(k), None).unwrap();
        let b = w.spawn_unit_at("hero_hunter", at, Some(k), None).unwrap();
        for id in [a, b] {
            assert!(w.bury_for_test(id));
        }
        let gy = w.ents.values().find(|e| e.def.grave && e.kingdom == Some(k)).map(|e| e.id).unwrap_or(castle_id(&w));
        let mut p = BuildingPanels::default();
        p.open_graveyard(gy);
        let mut win = gui.window(&vfs, "GAME_WINDOW").unwrap();
        win.layout(1024, 768);
        p.update(&mut win, &gui, &vfs, &w, None);
        let g = p.graveyard.clone().unwrap();
        assert_eq!(g.rows.len(), 2);
        assert_eq!(g.sel, 0);
        // By cost (the ctor's sort): the cheaper first.
        let prices: Vec<f32> = g.rows.iter().map(|id| w.resurrect_price(w.dead_heroes(k).iter().find(|e| e.id == *id).unwrap())).collect();
        assert!(prices[0] <= prices[1]);
        let list = win.root.find("greveyard_LIST").unwrap();
        assert_eq!(list.children.iter().filter(|c| c.name.strip_prefix("item").is_some_and(|n| n.parse::<usize>().is_ok())).count(), 2);
        // Sorting by raw id: hunter before warrior.
        p.click(&w, "GraveyardSortByRawId", "but_s_title_hero", None, false);
        p.update(&mut win, &gui, &vfs, &w, None);
        assert_eq!(p.graveyard.as_ref().unwrap().rows, vec![b, a]);
        // The second row, then the button.
        p.click(&w, "GraveyardSelectItem", "greveyard_LIST", Some(1), false);
        assert_eq!(p.click(&w, "GraveyardResurrectHero", "BUT_holy_res", None, false), PanelAction::Command(Command::Resurrect { graveyard: gy, hero: a, kingdom: k as u8 }));
        p.click(&w, "GraveyardClose", "graveyard_close", None, false);
        assert!(p.graveyard.is_none());
    }

    /// The real graveyard and flag list in single_01 at 1280x725 [R run 11,
    /// pid 41476, record_guitree.js "graveyard-gw", "flaglist-heroes"]:
    /// four dead level-1 warriors at 200 each (green), the first row
    /// picked; an explore flag with one warrior.
    #[test]
    fn install_graveyard_and_flag_list_match_run_11() {
        let Some((gui, vfs, mut w)) = world() else { return };
        let k = w.player.unwrap();
        let at = w.ents.values().find(|e| e.has_class("castle") && e.kingdom == w.player).unwrap().pos;
        for _ in 0..4 {
            let id = w.spawn_unit_at("hero_warrior", at, Some(k), None).unwrap();
            assert!(w.bury_for_test(id));
        }
        let gy = w.ents.values().find(|e| e.def.grave && e.kingdom == Some(k)).map(|e| e.id).unwrap_or(castle_id(&w));
        let mut p = BuildingPanels::default();
        p.open_graveyard(gy);
        let mut win = gui.window(&vfs, "GAME_WINDOW").unwrap();
        win.layout(1280, 725);
        p.update(&mut win, &gui, &vfs, &w, None);
        win.layout(1280, 725);
        let rect = |win: &Window, n: &str| {
            let c = win.root.find(n).unwrap().client;
            (c.x, c.y, c.w, c.h)
        };
        let cap = |c: &Component| c.props.str("caption").to_string();
        let rows = |win: &Window, l: &str| win.root.find(l).unwrap().children.iter().filter(|c| c.visible() && c.name.strip_prefix("item").is_some_and(|n| n.parse::<usize>().is_ok())).cloned().collect::<Vec<_>>();
        assert_eq!(rect(&win, "GRAVEYARD"), (181, 93, 385, 420));
        assert_eq!(gui.loc.resolve(&cap(win.root.find("win_title_text").unwrap())), "Graveyard");
        assert_eq!(gui.loc.resolve(&cap(win.root.find("user_action_LABEL").unwrap())), "Resurrect Hero");
        assert_eq!(rect(&win, "BUT_holy_res"), (475, 453, 48, 48));
        // The list shrinks to its rows (0x7a27a0) [R run 11].
        assert_eq!(rect(&win, "greveyard_LIST"), (186, 143, 340, 235));
        let gr = rows(&win, "greveyard_LIST");
        assert_eq!(gr.len(), 4);
        for (i, r) in gr.iter().enumerate() {
            let y = 143 + 60 * i as i32;
            assert_eq!((r.client.x, r.client.y, r.client.w, r.client.h), (186, y, 340, 55), "{}", r.name);
            let f = |n: &str| r.find(n).map(|c| (cap(c), (c.client.x, c.client.y, c.client.w, c.client.h))).unwrap();
            assert_eq!(f("obj_text"), ("1".into(), (195, y + 33, 46, 18)));
            assert_eq!(f("obj_transfer_txt"), ("Resurrect".into(), (246, y + 32, 180, 20)));
            assert_eq!(f("obj_transfer_capt"), ("<green>200</green>".into(), (416, y + 30, 100, 25)));
            // "Sir <name> <epithet>", each in the hero-name font.
            let (name, nr) = f("obj_name");
            assert!(name.starts_with("<font face=\"minion_med_caption_c\" color = \"hname\">Sir</font> "), "{name}");
            assert_eq!(nr, (246, y + 2, 280, 25));
        }
        // The picked first row: the game's item0s, the port's item_selected.
        assert_eq!(rect(&win, "item_selected"), (191, 143, 330, 55));
        // Flag list.
        p.click(&w, "GraveyardClose", "graveyard_close", None, false);
        let hero = w.spawn_unit_at("hero_warrior", at, Some(k), None).unwrap();
        let f = w.place_flag(m2_game::targets::flags::FlagKind::Explore, V2::new(at.x + 20.0, at.y), None, 200.0).unwrap();
        if let Some(fl) = w.flags.iter_mut().find(|x| x.id == f) {
            fl.heroes.push(hero);
        }
        p.update(&mut win, &gui, &vfs, &w, Some(f));
        win.layout(1280, 725);
        assert_eq!(rect(&win, "FLAG_LIST"), (135, 96, 385, 420));
        assert_eq!(cap(win.root.find("win_title_text_flag").unwrap()), "Explore Flag");
        assert!(win.root.find("PANEl_flag_type_ico").unwrap().props.str("texture").eq_ignore_ascii_case("m2_but_flag_explore_h"));
        assert_eq!(rect(&win, "FLAG_LIST_heroes"), (140, 131, 340, 55));
        let fr = rows(&win, "FLAG_LIST_heroes");
        assert_eq!(fr.len(), 1);
        let r = &fr[0];
        assert_eq!((r.client.x, r.client.y, r.client.w, r.client.h), (140, 131, 340, 55));
        let g = |n: &str| r.find(n).map(|c| (cap(c), (c.client.x, c.client.y, c.client.w, c.client.h))).unwrap();
        assert_eq!(g("obj_text"), ("1".into(), (149, 164, 46, 18)));
        assert_eq!(g("obj_transfer_txt"), (String::new(), (200, 163, 180, 20)));
        assert_eq!(g("obj_transfer_capt"), (String::new(), (370, 161, 100, 25)));
    }

    /// ui_modes.xml (0x40d4a0): the merged copies (the patch's 68 rows,
    /// the DLC paks' and the expansion's: its guilds sell, some buildings
    /// show no visitors). The port read only the last copy, so the patch's
    /// rows (the castle without merchandise) were lost.
    #[test]
    fn install_ui_modes() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let m = UiModes::load(&vfs);
        assert!(m.of("mks_guild_lich").seller && m.of("mks_hall_of_lords").seller, "{m:?}");
        assert!(!m.of("mks_mill").visitors && !m.of("mks_tradepost").visitors);
        assert_eq!(m.of("castle"), UiMode { merchandise: false, ..UiMode::default() });
        let base = m2_vfs::Vfs::mount_install(vfs.install(), m2_vfs::Edition::Base).unwrap();
        let b = UiModes::load(&base);
        assert_eq!(b.entries().count(), 79, "{b:?}");
        assert!(!b.of("castle").merchandise);
    }

    /// The seller, hall of lords and lair rows of 0x5d6520.
    #[test]
    fn install_seller_hall_and_lair_rows() {
        let Some((_gui, vfs, mut w)) = world() else { return };
        let modes = UiModes::load(&vfs);
        let k = w.player.unwrap();
        let c = w.ents[&castle_id(&w)].pos;
        let dk = w.spawn_building_at("mks_guild_lich", m2_sim::loco::V2::new(c.x - 25.0, c.y), m2_sim::loco::V2::new(1.0, 0.0), Some(k)).unwrap();
        let rows = citizen_rows(&w, dk, false, modes.of("mks_guild_lich"));
        let sold: Vec<&CitizenRow> = rows.iter().filter(|r| r.icon != "IMG_VISITORS").collect();
        assert!(!sold.is_empty(), "{rows:?}");
        assert!(sold.iter().all(|r| r.icon.starts_with("IMG_") && r.tag.starts_with("name{#") && r.tag.contains("_name}about{#") && r.text.starts_with('0')), "{rows:?}");
        let enemy = citizen_rows(&w, dk, true, modes.of("mks_guild_lich"));
        assert!(enemy.iter().all(|r| r.text.is_empty()) && !enemy.iter().any(|r| r.icon == "IMG_VISITORS"), "{enemy:?}");
        let hall = w.spawn_building_at("hall_of_lords", m2_sim::loco::V2::new(c.x + 25.0, c.y), m2_sim::loco::V2::new(1.0, 0.0), Some(k)).expect("hall of lords");
        {
            let rows = citizen_rows(&w, hall, false, modes.of("hall_of_lords"));
            let t = rows.iter().find(|r| r.icon == "img_tenants").expect("tenants row");
            assert_eq!((t.tag.as_str(), t.text.as_str()), ("name{#uiCardTenants}", "0/3"));
        }
        // A lair with a map program (single_01's lairs have none: one is
        // given the database's ogre program as a local one).
        let lair = w.ents.values().find(|e| e.def.name == "logovo_ogre").unwrap().id;
        assert!(citizen_rows(&w, lair, true, modes.of("logovo_ogre")).is_empty());
        let prog = w.globals.programs.iter().find(|p| matches!(&p.ty, SpawnType::Unit(_))).unwrap().clone();
        let (name, max) = (prog.name.clone(), prog.max_count);
        let SpawnType::Unit(u) = &prog.ty else { unreachable!() };
        let raw = u.raw.clone();
        w.locals.programs.push(prog);
        w.ents.get_mut(&lair).unwrap().spawner.as_mut().unwrap().locals.push(Some(Executor::Lair(m2_game::buildings::spawn::exec::LairExecutor::new(&name))));
        let rows = citizen_rows(&w, lair, true, modes.of("logovo_ogre"));
        assert_eq!(rows, [CitizenRow { icon: format!("IMG_{raw}"), tag: format!("name{{#{raw}_name}} about{{#{raw}_desc}}"), text: format!("0/{max}"), hint: format!("#{raw}_name") }]);
    }

    fn castle_id(w: &World) -> Id {
        w.ents.values().find(|e| e.has_class("castle") && e.kingdom == w.player).unwrap().id
    }

    #[test]
    fn install_production_line_cancels_a_queued_hire() {
        let Some((gui, vfs, mut w)) = world() else { return };
        let k = w.player.unwrap();
        let guild = w.ents.values().find(|e| e.kingdom == Some(k) && e.kind == Kind::Building && w.guild_hero(e.id).is_some() && !e.in_build).map(|e| e.id);
        let Some(guild) = guild else { return };
        let (raw, price) = w.guild_hero(guild).unwrap();
        use m2_game::economy::treasure::Keeper;
        let _ = w.kingdoms.list[k].add(m2_game::economy::treasure::Kind::Money, 10_000.0);
        assert!(w.order_hero(guild, &raw));
        assert!(w.order_hero(guild, &raw));
        let before = w.treasury(Some(k));
        let mut p = BuildingPanels::default();
        let mut win = gui.window(&vfs, "GAME_WINDOW").unwrap();
        win.layout(1024, 768);
        p.update(&mut win, &gui, &vfs, &w, Some(guild));
        assert_eq!(p.production.as_ref().unwrap().1.len(), 2);
        let list = win.root.find("LIST_production").unwrap();
        assert_eq!(list.children.iter().filter(|c| c.name.strip_prefix("item").is_some_and(|n| n.parse::<usize>().is_ok())).count(), 1);
        let a = p.click(&w, "ProductionListItemDbClickAction", "LIST_production", Some(0), false);
        let PanelAction::Command(c) = a else { panic!("{a:?}") };
        assert_eq!(c, Command::CancelProduction { building: guild, index: 1 });
        assert_eq!(Command::decode(&c.encode()), Some(c.clone()));
        w.command(&c);
        assert_eq!(w.ents[&guild].hire.len(), 1);
        assert_eq!(w.treasury(Some(k)), before + price);
    }

    /// The party manager in 12_tradepost [R run 12, hudrun12-35160,
    /// 1280x725; exec.js `gather tavern`, then `gui PartyPanel_Rnd`]: the
    /// window (294,77,440,310) "Gather a Party"; while no hero has come
    /// "Please wait while your heroes are gathering near the inn." with
    /// every button off; one warrior in the pool (332,127,54,60), level 1,
    /// IMG_hero_warrior at (335,127,48,48), "Choose the party leader ...",
    /// only Rnd on; after Rnd the warrior leads (394,277,54,60), "Sire, you
    /// can add up to three heroes.", only Clear on, the pool list keeping
    /// its one-row height of 60. Checked here in single_01 with the same
    /// steps.
    #[test]
    fn install_party_manager_matches_run_12() {
        let Some((gui, vfs, mut w)) = world() else { return };
        let k = w.player;
        let at = w.ents.values().find(|e| e.has_class("castle") && e.kingdom == k).unwrap().pos;
        let tavern = w.spawn_building_at("tavern", V2::new(at.x, at.y - 18.0), V2::new(1.0, 0.0), k).unwrap();
        w.ents.get_mut(&tavern).unwrap().in_build = false;
        assert!(w.gather_party(tavern));
        let mut p = BuildingPanels::default();
        p.open_party(tavern);
        let mut win = gui.window(&vfs, "GAME_WINDOW").unwrap();
        win.layout(1280, 725);
        let look = |p: &mut BuildingPanels, w: &World, win: &mut Window| {
            p.update(win, &gui, &vfs, w, None);
            win.layout(1280, 725);
            let c = |n: &str| win.root.find(n).unwrap();
            let rect = |n: &str| {
                let r = c(n).client;
                (r.x, r.y, r.w, r.h)
            };
            let on = |n: &str| c(n).props.bool("active");
            let hint = gui.loc.resolve(&c("party_hint_text").props.str("caption")).to_string();
            let rows = |l: &str| c(l).children.iter().filter(|x| x.visible() && x.name.strip_prefix("item").is_some_and(|n| n.parse::<usize>().is_ok())).map(|x| (x.client.x, x.client.y, x.client.w, x.client.h)).collect::<Vec<_>>();
            assert_eq!(rect("panel_party_manager"), (294, 77, 440, 310));
            assert_eq!(gui.loc.resolve(&c("win_title_text12").props.str("caption")), "Gather a Party");
            (hint, (on("BUTTON_OK"), on("BUTTON_RND"), on("BUTTON_clear")), rows("party_pool_LIST"), rows("comander_party_selected_LIST"), rect("party_pool_LIST"))
        };
        let (hint, buttons, pool, lead, _) = look(&mut p, &w, &mut win);
        assert_eq!(hint, "Please wait while your heroes are gathering near the inn.");
        assert_eq!(buttons, (false, false, false));
        assert!(pool.is_empty() && lead.is_empty());
        let t = w.ents[&tavern].pos;
        let hero = w.spawn_unit_at("hero_warrior", V2::new(t.x + 4.0, t.y - 6.0), k, None).unwrap();
        w.heroes.builders.get_mut(&tavern).unwrap().heroes.push(Some(hero));
        let (hint, buttons, pool, _, list) = look(&mut p, &w, &mut win);
        assert_eq!(hint, "Choose the party leader from the upper list (click on the hero icon).");
        assert_eq!(buttons, (false, true, false));
        assert_eq!(pool, [(332, 127, 54, 60)]);
        assert_eq!(list, (332, 127, 364, 60));
        let img = win.root.find("party_pool_LIST").unwrap().find("unit_type_image").unwrap();
        assert_eq!((img.props.str("texture").to_string(), (img.client.x, img.client.y, img.client.w, img.client.h)), ("IMG_hero_warrior".to_string(), (335, 127, 48, 48)));
        assert_eq!(win.root.find("party_pool_LIST").unwrap().find("unit_lv_text").unwrap().props.str("caption"), "1");
        assert_eq!(w.random_fill_party(tavern), 1);
        let (hint, buttons, pool, lead, list) = look(&mut p, &w, &mut win);
        assert_eq!(hint, "Sire, you can add up to three heroes.");
        assert_eq!(buttons, (false, false, true));
        assert!(pool.is_empty());
        assert_eq!(lead, [(394, 277, 54, 60)]);
        assert_eq!(list.3, 60, "an emptied list keeps its size");
        // Three heroes [R run r14-47288, 23_nervous_dragon, "party4" /
        // "party5"]: three pool rows 62 apart; Rnd makes the first the
        // leader and the other two fill party_selected_LIST2 (456 and 518,
        // the list 116 wide), "Sire, it will cost $500", Ok and Clear on.
        let tavern2 = w.spawn_building_at("tavern", V2::new(at.x + 18.0, at.y - 18.0), V2::new(1.0, 0.0), k).unwrap();
        w.ents.get_mut(&tavern2).unwrap().in_build = false;
        assert!(w.gather_party(tavern2));
        p.open_party(tavern2);
        let t2 = w.ents[&tavern2].pos;
        for i in 0..3 {
            let h = w.spawn_unit_at("hero_warrior", V2::new(t2.x + 4.0 + i as f32, t2.y - 6.0), k, None).unwrap();
            w.heroes.builders.get_mut(&tavern2).unwrap().heroes.push(Some(h));
        }
        let (hint, buttons, pool, _, _) = look(&mut p, &w, &mut win);
        assert_eq!(hint, "Choose the party leader from the upper list (click on the hero icon).");
        assert_eq!(buttons, (false, true, false));
        assert_eq!(pool, [(332, 127, 54, 60), (394, 127, 54, 60), (456, 127, 54, 60)]);
        assert_eq!(w.random_fill_party(tavern2), 3);
        let (hint, buttons, pool, lead, _) = look(&mut p, &w, &mut win);
        assert_eq!(hint, "Sire, it will cost $500");
        assert_eq!(buttons, (true, false, true));
        assert!(pool.is_empty());
        assert_eq!(lead, [(394, 277, 54, 60)]);
        let l2 = win.root.find("party_selected_LIST2").unwrap();
        let rows2: Vec<_> = l2.children.iter().filter(|x| x.visible() && x.name.strip_prefix("item").is_some_and(|n| n.parse::<usize>().is_ok())).map(|x| (x.client.x, x.client.y, x.client.w, x.client.h)).collect();
        assert_eq!(rows2, [(456, 277, 54, 60), (518, 277, 54, 60)]);
        assert_eq!((l2.client.x, l2.client.y, l2.client.w, l2.client.h), (456, 277, 116, 60));
    }

    /// The real Hall of Lords list at 1280x725 [R run lords13-6436,
    /// 24_dark_mage from the campaign map, record_guitree.js "lords1" /
    /// "lords2" / "lords3"]: the profile's one lord (12_tradepost, a level
    /// 15 warrior) at 1600 (green), no action text, the laurel shown; Hire
    /// inactive until the row is picked, active after; summoned, the list
    /// empties and keeps its size.
    #[test]
    fn install_lord_list_matches_run_lords13() {
        let Some((gui, vfs, mut w)) = world() else { return };
        let k = w.player;
        let at = w.ents.values().find(|e| e.has_class("castle") && e.kingdom == k).unwrap().pos;
        let hall = w.spawn_building_at("hall_of_lords", V2::new(at.x + 20.0, at.y), V2::new(1.0, 0.0), k).unwrap();
        w.ents.get_mut(&hall).unwrap().in_build = false;
        { use m2_game::economy::treasure::Keeper; w.kingdoms.list[k.unwrap()].add(m2_game::economy::treasure::Kind::Money, 50_000.0).unwrap(); }
        let name = "<font face=\"minion_med_caption_c\" color = \"hname\">Sir</font> <font face=\"minion_med_caption_c\" color = \"hname\">Bhyll</font> <font face=\"minion_med_caption_c\" color = \"hname\">the Not-So-Brave</font>";
        w.heroes.roster.commit(m2_game::lords::LordRecord { mission: "12_tradepost".into(), unit_type: "hero_warrior".into(), name: name.into(), level: 15, ..Default::default() });
        let mut p = BuildingPanels::default();
        p.open_lords(hall);
        let mut win = gui.window(&vfs, "GAME_WINDOW").unwrap();
        win.layout(1280, 725);
        let look = |p: &mut BuildingPanels, w: &World, win: &mut Window| {
            p.update(win, &gui, &vfs, w, None);
            win.layout(1280, 725);
            let c = |n: &str| win.root.find(n).unwrap();
            let rect = |c: &Component| (c.client.x, c.client.y, c.client.w, c.client.h);
            assert_eq!(rect(c("Lord_selection")), (500, 100, 350, 400));
            assert_eq!(gui.loc.resolve(&c("win_title_text15").props.str("caption")), "List of Lords");
            assert_eq!(rect(c("BUT_select_lord")), (794, 462, 48, 48));
            let list = c("select_lord_LIST");
            let rows: Vec<Vec<(String, String, (i32, i32, i32, i32))>> = list
                .children
                .iter()
                .filter(|x| x.visible() && x.name.strip_prefix("item").is_some_and(|n| n.parse::<usize>().is_ok()))
                .map(|r| {
                    ["obj_icon", "obj_text", "panel_lord_status", "obj_name", "obj_transfer_txt", "obj_transfer_capt"]
                        .iter()
                        .map(|n| {
                            let x = r.find(n).unwrap();
                            let shown = if x.visible() { x.props.str("caption").to_string() } else { "hidden".into() };
                            (shown, x.props.str("texture").to_string(), rect(x))
                        })
                        .collect()
                })
                .collect();
            (rows, rect(list), c("BUT_select_lord").props.bool("active"))
        };
        let (rows, list, hire) = look(&mut p, &w, &mut win);
        // The dump's frame (+0x1784) is `left - left_border`: the list's
        // `i_left_border` is -5, so the game's 510 is a left of 505.
        assert_eq!(list, (505, 150, 340, 55));
        assert!(!hire, "nothing picked yet");
        assert_eq!(rows.len(), 1);
        let r = &rows[0];
        assert!(r[0].1.eq_ignore_ascii_case("IMG_hero_warrior"));
        assert_eq!(r[0].2, (514, 153, 48, 48));
        assert_eq!((r[1].0.as_str(), r[1].2), ("15", (514, 183, 46, 18)));
        assert!(r[2].1.eq_ignore_ascii_case("IMG_LAUREL") && r[2].0 != "hidden", "{:?}", r[2]);
        assert_eq!(r[2].2, (504, 175, 32, 32));
        assert_eq!((r[3].0.as_str(), r[3].2), (name, (565, 152, 280, 25)));
        assert_eq!((r[4].0.as_str(), r[4].2), ("", (565, 182, 180, 20)));
        assert_eq!((r[5].0.as_str(), r[5].2), ("<green>1600</green>", (735, 180, 100, 25)));
        p.lords.as_mut().unwrap().sel = Some(0);
        let (_, _, hire) = look(&mut p, &w, &mut win);
        assert!(hire);
        w.heroes.roster.lords.clear();
        p.lords.as_mut().unwrap().sel = None;
        let (rows, list, hire) = look(&mut p, &w, &mut win);
        assert!(rows.is_empty() && !hire);
        assert_eq!(list, (505, 150, 340, 55), "an emptied list keeps its size");
    }

    #[test]
    fn party_hint_follows_the_game_order() {
        let Some((_, _, w)) = world() else { return };
        let p = PartyWin { tavern: 0, pool: vec![1], chosen: vec![] };
        assert_eq!(party_state(&w, &p).hint, Some("#uiPartyAddLeader"));
        let p = PartyWin { tavern: 0, pool: vec![], chosen: vec![] };
        assert_eq!(party_state(&w, &p).hint, Some("#uiPartyOpen"));
        let p = PartyWin { tavern: 0, pool: vec![1], chosen: vec![2] };
        assert_eq!(party_state(&w, &p).hint, Some("#uiPartyAddHero"));
        let p = PartyWin { tavern: 0, pool: vec![], chosen: vec![2, 3] };
        assert_eq!(party_state(&w, &p).hint, None);
        assert!(!party_state(&w, &p).ok);
    }
}
