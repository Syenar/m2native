//! The HUD's information panels, filled through the layout's link
//! aliases the way the exe fills them (docs/hud.md):
//!
//! * the selection panel (`panel_sel_obj`, dispatch 0x5d8690: unit
//!   0x5d78b0, building 0x5d7c30, flag 0x5d5330),
//! * the hero list (`ENTITY_INDEX` / `allheroes_LIST`, EntityListPanel,
//!   rebuild 0x5d19b0 once a second),
//! * the event log (`EVENT_LOG_LIST`, EventLogPanel 0x5cf630: add
//!   0x5cc3c0, at most 5 rows, each gone after 15 s),
//! * the entity card (`ENTITY_CARD`, EntityCardPanel 0x5d9d70: tabs
//!   0x5d96f0, fill 0x5da300),
//! * the tool tips (GUI::HintWindow 0x7ed780, the `HINT` window) and the
//!   hint panel (`PANEL_hint`, HintPanel 0x5c4260).
//!
//! Nothing here changes the world: a click asks for a selection, a camera
//! move or a window, as `HudAction`s.

use m2_ui::{Gui, ListItem, Rect, Value, Window};
use m2_vfs::Vfs;

use crate::world::{Event, Id, Kind, World};

/// EventLogPanel settings (`/set/ui_event_log_panel.set`).
pub const LOG_FADE_MS: i64 = 15_000;
pub const LOG_MAX: usize = 5;
/// `min_catle_money`, `treasure_day`, `attack_day` of the same file: a
/// treasury at or under 400 gets a row at most every 5 days, the castle
/// under attack once a day (0x5cc910).
pub const LOG_MIN_CASTLE_MONEY: f32 = 400.0;
pub const LOG_TREASURE_DAYS: i32 = 5;
pub const LOG_ATTACK_DAYS: i32 = 1;
/// EntityListPanel `speed_up` / `speed_down` in px/s
/// (`/set/ui_entity_list_panel.set`; ctor default 500.0, 0x5d15c0) [O].
pub const INDEX_SPEED_UP: f32 = 800.0;
pub const INDEX_SPEED_DOWN: f32 = 800.0;

/// EntityListPanel `update_time` (`/set/ui_entity_list_panel.set`).
pub const HEROES_EVERY_MS: i64 = 1_000;

/// Entity card tabs (title table 0x9be050).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Text = 0,
    Actions = 1,
    Stats = 2,
    Backpack = 3,
    Taxman = 4,
    Visitors = 5,
    Merchandise = 6,
    Tenants = 7,
}

impl Tab {
    pub fn title(self) -> &'static str {
        match self {
            Tab::Text => "#uiCardText",
            Tab::Actions => "#uiCardActions",
            Tab::Stats | Tab::Taxman => "#uiCardSats",
            Tab::Backpack => "#uiCardInventory",
            Tab::Visitors => "#uiCardVisitors",
            Tab::Merchandise => "#uiCardMerchendize",
            Tab::Tenants => "#uiCardTenants",
        }
    }

    /// The `card_*_visible` alias of the tab's page.
    fn page(self) -> &'static str {
        match self {
            Tab::Text => "card_about_visible",
            Tab::Actions => "card_actions_visible",
            Tab::Stats => "card_stats_visible",
            Tab::Backpack => "card_backpack_visible",
            Tab::Taxman => "card_taxman_visible",
            Tab::Visitors => "card_visitors_visible",
            Tab::Merchandise => "card_merchandise_visible",
            Tab::Tenants => "card_tenants_visible",
        }
    }

    const ALL: [Tab; 8] = [Tab::Text, Tab::Actions, Tab::Stats, Tab::Backpack, Tab::Taxman, Tab::Visitors, Tab::Merchandise, Tab::Tenants];
}

/// One row of the event log.
#[derive(Debug, Clone, PartialEq)]
pub struct LogEntry {
    /// Same-key entries replace each other (0x5cc3c0).
    pub key: String,
    pub text: String,
    pub image: Option<String>,
    /// What a click focuses: an entity, else a spot.
    pub target: Option<Id>,
    pub at: Option<(f32, f32)>,
    /// Game ms it was added.
    pub time: i64,
}

#[derive(Default)]
pub struct Panels {
    /// The hero list's entities, in row order, and when it was rebuilt.
    pub heroes: Vec<Id>,
    heroes_at: Option<i64>,
    heroes_shown: Vec<ListItem>,
    /// The hero list is slid in (but_entity_index_open toggles it).
    pub index_open: bool,
    /// Its slide under way: `ENTITY_INDEX` `right` now and the target.
    pub index_slide: Option<(f32, i32)>,
    /// The list shown: 0 every hero (`allheroes_LIST`), 1 the parties
    /// (`party_LIST`); EntityListPanel_ShowAllHero / _ShowParty, 0x5d0f80.
    pub index_mode: u8,
    parties_shown: Vec<(u32, Vec<ListItem>)>,
    /// The parties page's members by row, as shown.
    pub party_members: Vec<Vec<Id>>,
    pub log: Vec<LogEntry>,
    /// The day of the last low-treasury row and of the last castle-attacked
    /// row (EventLogPanel +0x4c / +0x54).
    pub log_treasure_day: i32,
    pub log_attack_day: i32,
    log_shown: Vec<(String, Option<String>)>,
    /// The entity card: whose, and its tab.
    pub card: Option<(Id, Tab)>,
    /// The card and tab filled last: another puts `SCROLLTEXT_about` back
    /// at its top (0x5d96f0 → 0x7959b0(0)).
    card_filled: Option<(Id, Tab)>,
    /// The cursor, for the tool tips.
    pub cursor: (i32, i32),
    /// The tool tip window and the component it is for.
    pub hint: Option<(Window, Rect)>,
    hint_text: String,
}

/// Whether the skin knows a texture name.
pub fn has_texture(gui: &Gui, name: &str) -> bool {
    let k = name.to_ascii_uppercase();
    gui.skin.units.contains_key(&k) || gui.skin.textures.contains_key(&k) || gui.skin.sets.contains_key(&k)
}

/// An entity's shown name: `#<raw>_name`, else the raw id made readable.
pub fn entity_name(gui: &Gui, raw: &str) -> String {
    let key = format!("#{raw}_name");
    match gui.loc.get(&key) {
        Some(t) => t.to_owned(),
        None => crate::hud::pretty(raw),
    }
}

/// `IMG_<raw>` (0x888b94), when the skin has it.
pub fn image_of(gui: &Gui, raw: &str) -> Option<String> {
    let t = format!("IMG_{raw}");
    has_texture(gui, &t).then_some(t)
}

/// Experience into the next level, in percent (0x56a140 [I]): the exp
/// carried over divided by the next threshold.
pub fn exp_percent(level: u32, exp: f32) -> i32 {
    let t = m2_sim::combat::level_threshold(level + 1);
    if t <= 0.0 {
        return 0;
    }
    ((exp / t).clamp(0.0, 1.0) * 100.0) as i32
}

impl Panels {
    pub fn new() -> Panels {
        Panels { index_open: true, cursor: (-1, -1), ..Default::default() }
    }

    /// Add a row (0x5cc3c0): replace the same key, drop the oldest past
    /// the maximum, the newest last.
    pub fn log_add(&mut self, e: LogEntry) {
        self.log.retain(|x| x.key != e.key);
        self.log.push(e);
        while self.log.len() > LOG_MAX {
            self.log.remove(0);
        }
    }

    /// Drop rows older than the fade time (0x5cc880).
    pub fn log_tick(&mut self, now: i64) {
        self.log.retain(|e| now - e.time < LOG_FADE_MS);
    }

    /// The event log's row for a world event, if the game logs it.
    pub fn log_event(&mut self, gui: &Gui, w: &World, ev: &Event) {
        let now = w.now();
        let mine = |k: Option<usize>| k.is_some() && k == w.player;
        let block = |key: &str, arg: &str| format!("{}<block>{arg}</block>", gui.loc.resolve(key));
        let entry = |key: String, text: String, image: Option<String>, target: Option<Id>, at: Option<(f32, f32)>| LogEntry { key, text, image, target, at, time: now };
        let e = match ev {
            Event::Died(id) => {
                let Some(x) = w.ents.get(id) else { return };
                if !mine(x.kingdom) {
                    return;
                }
                let name = entity_name(gui, &x.def.name);
                if x.kind == Kind::Unit {
                    entry(format!("death{id}"), block("#ui_Log_death", &name), image_of(gui, &x.def.name), None, Some((x.pos.x, x.pos.y)))
                } else {
                    // EventLogDestroyEntity: the advisor's line by class.
                    let key = if x.has_class("temple") {
                        "#TempleDestroyed_Adviser_text1"
                    } else if x.has_class("guild") {
                        "#GuildDestroyed_Adviser_text1"
                    } else {
                        "#BuildingDestroyed_Adviser_text1"
                    };
                    entry(format!("destroyed{id}"), gui.loc.resolve(key).to_owned(), image_of(gui, &x.def.name), None, Some((x.pos.x, x.pos.y)))
                }
            }
            Event::Built(id) => {
                let Some(x) = w.ents.get(id) else { return };
                if !mine(x.kingdom) {
                    return;
                }
                let name = entity_name(gui, &x.def.name);
                let text = match x.upgrade {
                    Some(u) if u > 0 => format!("{}<block>{name} {} <font face=\"minion_med_caption_c\">{}</font></block>", gui.loc.resolve("#ui_Log_upgrade"), gui.loc.resolve("#uiLevel"), u + 1),
                    _ => block("#ui_Log_build", &name),
                };
                entry(format!("build{id}"), text, image_of(gui, &x.def.name), Some(*id), None)
            }
            Event::Spawned(id) => {
                let Some(x) = w.ents.get(id) else { return };
                let hero = x.fighter.rpg.as_ref().is_some_and(|r| r.hero);
                if !mine(x.kingdom) || x.kind != Kind::Unit || !hero {
                    return;
                }
                entry(format!("hero{id}"), block("#ui_Log_herojoin", &entity_name(gui, &x.def.name)), image_of(gui, &x.def.name), Some(*id), None)
            }
            // 0x5ccca0 on 0x6ad0c3 (the script's change fraction): an
            // entity that came over to the player, a hero as
            // `#ui_Log_herojoin` and else one tagged "building" as
            // `#ui_Log_buildingjoin` (0x572060 / 0x572160) [O].
            Event::KingdomChanged { id, kingdom } => {
                let Some(x) = w.ents.get(id) else { return };
                if !mine(Some(*kingdom)) {
                    return;
                }
                let name = entity_name(gui, &x.def.name);
                if x.def.hero || x.fighter.rpg.as_ref().is_some_and(|r| r.hero) {
                    entry(format!("hero{id}"), block("#ui_Log_herojoin", &name), image_of(gui, &x.def.name), Some(*id), None)
                } else if x.has_class("building") || x.kind == Kind::Building {
                    entry(format!("join{id}"), block("#ui_Log_buildingjoin", &name), image_of(gui, &x.def.name), Some(*id), None)
                } else {
                    return;
                }
            }
            // 0x5ccca0 on 0x6ad13f (0x61a3f0 spawned a lord): the lord's
            // row `#ui_Log_lord<block>%s</block>` for any kingdom, as the
            // game does not check it; it replaces the hero's join row. The
            // game's advisor line #LordCame_Adviser_ask is left out [I].
            Event::LordCame(id) => {
                let Some(x) = w.ents.get(id) else { return };
                entry(format!("hero{id}"), block("#ui_Log_lord", &entity_name(gui, &x.def.name)), image_of(gui, &x.def.name), Some(*id), None)
            }
            Event::Quest { name, title, state } => {
                let (key, icon) = match state {
                    None => ("#ui_Log_newquest", "ICON_QUEST_STATUS_ACTIVE"),
                    Some(true) => ("#ui_Log_questcomp", "ICON_QUEST_STATUS_COMPLETE"),
                    Some(false) => ("#ui_Log_QuestFailed", "ICON_QUEST_STATUS_FAILED"),
                };
                entry(format!("quest{name}"), block(key, gui.loc.resolve(title)), Some(icon.into()), None, None)
            }
            Event::Invented { name, building } => {
                let Some(x) = w.ents.get(building) else { return };
                if !mine(x.kingdom) {
                    return;
                }
                entry(format!("research{name}"), block("#ui_Log_research", &entity_name(gui, name)), image_of(gui, &x.def.name), Some(*building), None)
            }
            // 0x5ccca0 on 0x6ad082: gold the script gave the player.
            Event::Gold { kingdom, amount } => {
                if !mine(Some(*kingdom)) {
                    return;
                }
                entry(format!("gold{now}"), format!("{} {}", gui.loc.resolve("#ui_Log_gold"), *amount as i64), Some("ICON_COUNTER_GOLD".into()), None, None)
            }
            // 0x5ccca0 on 0x6ad00a: the player's castle hurt, at most once
            // every `attack_day` days.
            Event::Hit { target, .. } => {
                let Some(x) = w.ents.get(target) else { return };
                let day = w.days.day;
                if !mine(x.kingdom) || !x.has_class("castle") || day < self.log_attack_day + LOG_ATTACK_DAYS {
                    return;
                }
                self.log_attack_day = day;
                entry("castle".into(), gui.loc.resolve("#ui_Log_castle").to_owned(), image_of(gui, &x.def.name), Some(*target), None)
            }
            // 0x5cc510 on a new day past `treasure_day` since the last: a
            // treasury at or under `min_catle_money` gets the row. The game
            // also attaches an advisor line (#MoreTaxes_Adviser_ask or
            // #TreasuryEmplty_Adviser_ask drawn from xRnd::std); the port
            // leaves it out so the world's draws stay untouched [I].
            Event::NewDay(day) => {
                if *day <= self.log_treasure_day + LOG_TREASURE_DAYS || w.treasury(w.player) > LOG_MIN_CASTLE_MONEY {
                    return;
                }
                let Some(castle) = w.ents.values().find(|e| e.alive && mine(e.kingdom) && e.has_class("castle")) else { return };
                self.log_treasure_day = *day;
                entry("treasure".into(), gui.loc.resolve("#ui_Log_treasure").to_owned(), image_of(gui, &castle.def.name), Some(castle.id), None)
            }
            _ => return,
        };
        self.log_add(e);
    }

    /// The player's heroes for the list (0x5d19b0): living heroes of the
    /// player, by raw id.
    pub fn hero_ids(w: &World) -> Vec<Id> {
        let mut v: Vec<(&str, Id)> = w
            .ents
            .values()
            .filter(|e| e.kind == Kind::Unit && e.alive && e.kingdom.is_some() && e.kingdom == w.player && e.fighter.rpg.as_ref().is_some_and(|r| r.hero))
            .map(|e| (e.def.name.as_str(), e.id))
            .collect();
        v.sort();
        v.into_iter().map(|(_, id)| id).collect()
    }

    /// A hero list row (TMP_LIST_INDEX).
    pub fn hero_row(gui: &Gui, w: &World, id: Id) -> ListItem {
        let e = &w.ents[&id];
        let mut vars = vec![
            ("unit_hp_pbar".to_owned(), Value::Int(crate::bars::percent(e.hp, e.max_hp))),
            ("unit_lvl".to_owned(), Value::Str(format!("{}", e.fighter.level.level.max(1)))),
            ("unit_state_RIP_vis".to_owned(), Value::Bool(!e.alive)),
            ("panel_obj_hp_vis".to_owned(), Value::Bool(true)),
            ("panel_lord_status_vis".to_owned(), Value::Bool(false)),
            ("panel_leader_status_vis".to_owned(), Value::Bool(false)),
            ("panel_party_selection".to_owned(), Value::Bool(false)),
            ("tag".to_owned(), Value::Str(id.to_string())),
            ("hint".to_owned(), Value::Str(entity_name(gui, &e.def.name))),
        ];
        if let Some(t) = image_of(gui, &e.def.name) {
            vars.push(("unit_image".into(), Value::Str(t)));
        }
        // The task marker: in a building, else homeless (0x5d19b0).
        let marker = if e.inside.is_some() {
            Some("IMG_InBuilding")
        } else if e.home.is_none() {
            Some("img_state_homeless")
        } else {
            None
        };
        vars.push(("unit_marker_task".into(), Value::Str(marker.unwrap_or("").into())));
        ListItem { captions: Vec::new(), textures: Vec::new(), vars }
    }

    /// Rebuild the hero list when due.
    pub fn fill_heroes(&mut self, win: &mut Window, gui: &Gui, vfs: &Vfs, w: &World) {
        // 0x5d0f80: one list visible by the mode.
        for (i, l) in ["allheroes_LIST", "party_LIST"].iter().enumerate() {
            if let Some(c) = win.root.find_mut(l) {
                c.props.set("visible", Value::Bool(i == self.index_mode as usize));
            }
        }
        if self.index_mode == 1 {
            self.fill_parties(win, gui, vfs, w);
            return;
        }
        let now = w.now();
        if self.heroes_at.is_some_and(|t| now >= t && now - t < HEROES_EVERY_MS) {
            return;
        }
        self.heroes_at = Some(now);
        self.heroes = Panels::hero_ids(w);
        let items: Vec<ListItem> = self.heroes.iter().map(|&id| Panels::hero_row(gui, w, id)).collect();
        if items != self.heroes_shown {
            win.fill_list(gui, vfs, "allheroes_LIST", &items, None, None);
            self.heroes_shown = items;
        }
    }

    /// The parties page (0x5d0640): a TMP_PARTY_INDEX row per party of
    /// the player's, tagged `"<id> name{}"` (0x46dc80), its
    /// `party_member_<n>` panels filled like hero rows and the unused ones
    /// hidden [O].
    pub fn fill_parties(&mut self, win: &mut Window, gui: &Gui, vfs: &Vfs, w: &World) {
        let parties: Vec<_> = w.heroes.parties.iter().filter(|p| Some(p.kingdom) == w.player && p.members().next().is_some()).collect();
        self.party_members = parties.iter().map(|p| p.members().filter(|m| w.ents.contains_key(m)).collect()).collect();
        let rows: Vec<(u32, Vec<ListItem>)> = parties.iter().map(|p| (p.id, p.members().filter(|m| w.ents.contains_key(m)).map(|m| Panels::hero_row(gui, w, m)).collect())).collect();
        if rows == self.parties_shown {
            return;
        }
        let items: Vec<ListItem> = rows.iter().map(|(id, _)| ListItem { captions: Vec::new(), textures: Vec::new(), vars: vec![("tag".into(), Value::Str(format!("{id} name{{}}")))] }).collect();
        win.fill_list(gui, vfs, "party_LIST", &items, None, None);
        if let Some(list) = win.root.find_mut("party_LIST") {
            let rows_c = list.children.iter_mut().filter(|c| c.name.starts_with("item") && c.name[4..].chars().all(|ch| ch.is_ascii_digit()));
            for (row, (_, members)) in rows_c.zip(&rows) {
                for n in 0..4 {
                    let Some(slot) = row.find_mut(&format!("party_member_{n}")) else { continue };
                    match members.get(n) {
                        Some(m) => {
                            slot.props.set("visible", Value::Bool(true));
                            for (k, v) in &m.vars {
                                slot.set_var(k, v.clone());
                            }
                        }
                        None => slot.props.set("visible", Value::Bool(false)),
                    }
                }
            }
        }
        self.parties_shown = rows;
    }

    /// Fill `EVENT_LOG_LIST` (TMP_EVENT_LOG rows: `event_text`,
    /// `event_image_texture`, `event_image_visible`).
    pub fn fill_log(&mut self, win: &mut Window, gui: &Gui, vfs: &Vfs, now: i64) {
        self.log_tick(now);
        let shown: Vec<(String, Option<String>)> = self.log.iter().map(|e| (e.text.clone(), e.image.clone())).collect();
        if shown == self.log_shown {
            return;
        }
        let items: Vec<ListItem> = shown
            .iter()
            .map(|(t, img)| {
                let mut vars = vec![("event_text".to_owned(), Value::Str(t.clone())), ("event_image_visible".to_owned(), Value::Bool(img.is_some()))];
                if let Some(i) = img {
                    vars.push(("event_image_texture".into(), Value::Str(i.clone())));
                }
                ListItem { captions: Vec::new(), textures: Vec::new(), vars }
            })
            .collect();
        win.fill_list(gui, vfs, "EVENT_LOG_LIST", &items, None, None);
        self.log_shown = shown;
    }

    /// Open the card of `id` on its default tab (0x5dd790): stats for a
    /// unit, for a building the visitors or tenants when it has any, else
    /// the description [I: the game asks the building's extenders].
    pub fn open_card(&mut self, w: &World, id: Id) {
        let Some(e) = w.ents.get(&id) else { return };
        let tab = if e.kind == Kind::Unit {
            Tab::Stats
        } else if w.ents.values().any(|u| u.inside == Some(id)) {
            Tab::Visitors
        } else if w.ents.values().any(|u| u.home == Some(id) && u.alive) {
            Tab::Tenants
        } else {
            Tab::Text
        };
        self.card = Some((id, tab));
    }

    /// Fill `ENTITY_CARD` (0x5da300); hide it when closed or its entity is
    /// gone.
    pub fn fill_card(&mut self, win: &mut Window, gui: &Gui, vfs: &Vfs, w: &World) {
        let open = self.card.filter(|(id, _)| w.ents.get(id).is_some_and(|e| e.alive));
        if open.is_none() {
            self.card = None;
        }
        win.set_var("ENTITY_CARD_vis", Value::Bool(open.is_some()));
        if let Some(c) = win.root.children.iter_mut().find(|c| c.name.eq_ignore_ascii_case("ENTITY_CARD")) {
            c.props.set("visible", Value::Bool(open.is_some()));
        }
        let Some((id, tab)) = open else { return };
        let e = &w.ents[&id];
        let raw = e.def.name.clone();
        let Some(card) = win.root.children.iter_mut().find(|c| c.name.eq_ignore_ascii_case("ENTITY_CARD")) else { return };
        if self.card_filled.replace((id, tab)) != Some((id, tab)) {
            if let Some(t) = card.find_mut("SCROLLTEXT_about") {
                t.props.set("current_slider_pos", Value::Int(0));
            }
        }
        let set = |card: &mut m2_ui::Component, k: &str, v: Value| {
            card.set_var(k, v);
        };
        let building = e.kind == Kind::Building;
        // 0x5da300: a NameExtender name is the card's name and the type
        // name moves to `card_type` [O exe decompile-all 0x5da300].
        if let Some(n) = w.heroes.names.get(&id).filter(|n| !n.is_empty()) {
            set(card, "card_name", Value::Str(n.clone()));
            set(card, "card_type", Value::Str(entity_name(gui, &raw)));
        } else {
            set(card, "card_name", Value::Str(entity_name(gui, &raw)));
            let kingdom = e.kingdom.and_then(|k| w.kingdoms.list.get(k)).map(|k| k.name.clone()).unwrap_or_default();
            set(card, "card_type", Value::Str(kingdom));
        }
        // 0x5da300: health rounded up to whole percent.
        let hp = if e.max_hp > 0.0 { ((e.hp / e.max_hp).clamp(0.0, 1.0) * 100.0).ceil() as i32 } else { 0 };
        set(card, "card_hp_prog", Value::Int(hp));
        set(card, "card_hp_text", Value::Str(format!("{}/{}", e.hp.max(0.0).round() as i64, e.max_hp.round() as i64)));
        let f = &e.fighter;
        set(card, "panel_stats_mana_visible", Value::Bool(f.has_mana));
        if f.has_mana {
            set(card, "card_mana_prog", Value::Int(crate::bars::percent(f.mana, f.max_mana)));
            set(card, "card_mana_text", Value::Str(format!("{}/{}", f.mana.max(0.0).round() as i64, f.max_mana.round() as i64)));
        }
        let (lvl, lvl_pc) = if building {
            let l = e.upgrade.unwrap_or(0) + 1;
            (l, 100)
        } else {
            (f.level.level.max(1) as i64, exp_percent(f.level.level, f.level.exp))
        };
        set(card, "card_lvl_text", Value::Str(format!("{} {lvl}", gui.loc.resolve("#uiLevel"))));
        set(card, "card_lvl_prog", Value::Int(lvl_pc));
        // Portraits: CARD_<raw> for units, IMG_<raw> for buildings.
        let portrait = format!("CARD_{raw}");
        let unit_portrait = !building && has_texture(gui, &portrait);
        set(card, "hero_img_vis", Value::Bool(unit_portrait));
        if unit_portrait {
            set(card, "entity_portrait", Value::Str(portrait));
        }
        let img = image_of(gui, &raw);
        let show_building_img = img.is_some() && (building || !unit_portrait);
        if let Some(c) = card.find_mut("building_portrait_img") {
            c.props.set("visible", Value::Bool(show_building_img));
            if let Some(t) = &img {
                c.props.set("texture", Value::Str(t.clone()));
            }
        }
        set(card, "card_desc", Value::Str(gui.loc.resolve(&format!("#{raw}_text")).to_owned()));
        set(card, "card_lord_status_vis", Value::Bool(false));
        set(card, "card_leader_status_vis", Value::Bool(false));
        // The hero's and the building's tab buttons.
        for (n, on) in [("PANEL_inventory8", !building), ("PANEL_bottles", !building), ("PANEL_building", building)] {
            if let Some(c) = card.find_mut(n) {
                c.props.set("visible", Value::Bool(on));
            }
        }
        for t in Tab::ALL {
            set(card, t.page(), Value::Bool(t == tab));
        }
        set(card, "card_tab_title", Value::Str(gui.loc.resolve(tab.title()).to_owned()));
        let _ = card;
        // The merchandise button only for a building that sells goods.
        let merch = Panels::merchandise(gui, w, id);
        if let Some(card) = win.root.children.iter_mut().find(|c| c.name.eq_ignore_ascii_case("ENTITY_CARD")) {
            if let Some(c) = card.find_mut("BUT_merchandise") {
                c.props.set("visible", Value::Bool(!merch.is_empty()));
            }
        }
        // perk_LIST beside the portrait (0x5da300: a unit's perks, those
        // not hidden).
        let perks = if building { Vec::new() } else { Panels::perk_rows(gui, w, id) };
        if let Some(card) = win.root.children.iter_mut().find(|c| c.name.eq_ignore_ascii_case("ENTITY_CARD")) {
            if let Some(c) = card.find_mut("PANEL_perks") {
                c.props.set("visible", Value::Bool(!perks.is_empty()));
            }
        }
        win.fill_list(gui, vfs, "perk_LIST", &perks, None, None);
        match tab {
            Tab::Stats => Panels::fill_stats(win, gui, vfs, w, id),
            Tab::Backpack => {
                let items = Panels::backpack_rows(gui, w, id);
                win.fill_list(gui, vfs, "backpack_bg_LIST", &vec![ListItem::default(); 8], None, None);
                win.fill_list(gui, vfs, "backpack_LIST", &items, None, None);
            }
            Tab::Actions => {
                let items = Panels::action_rows(gui, w, id);
                win.fill_list(gui, vfs, "action_bg_LIST", &vec![ListItem::default(); 8], None, None);
                win.fill_list(gui, vfs, "action_LIST", &items, None, None);
            }
            Tab::Merchandise => {
                win.fill_list(gui, vfs, "merchandise_bg_LIST", &vec![ListItem::default(); 8], None, None);
                win.fill_list(gui, vfs, "merchandise_LIST", &merch, None, None);
            }
            Tab::Visitors | Tab::Tenants => {
                let list = if tab == Tab::Visitors { "visitors_LIST" } else { "tenants_LIST" };
                let ids: Vec<Id> = w.ents.values().filter(|u| u.alive && if tab == Tab::Visitors { u.inside == Some(id) } else { u.home == Some(id) }).map(|u| u.id).collect();
                let items: Vec<ListItem> = ids
                    .iter()
                    .map(|u| {
                        let x = &w.ents[u];
                        let mut vars = vec![("tag".to_owned(), Value::Str(u.to_string())), ("hint".to_owned(), Value::Str(entity_name(gui, &x.def.name)))];
                        if let Some(t) = image_of(gui, &x.def.name) {
                            vars.push(("obj_icon".into(), Value::Str(t)));
                        }
                        ListItem { captions: Vec::new(), textures: Vec::new(), vars }
                    })
                    .collect();
                win.fill_list(gui, vfs, list, &items, None, None);
            }
            _ => {}
        }
    }

    /// The stats page (0x5da300): `rpg_ttx_LIST` the four attributes,
    /// `rpg_atack_LIST` the damage per channel (the ones above zero) and
    /// the movement, `rpg_defence_LIST` the three defences, `owngold_LIST`
    /// and `taxgold_LIST` the gold carried. A value differing from the base shows green
    /// (higher) or red (lower).
    pub fn fill_stats(win: &mut Window, gui: &Gui, vfs: &Vfs, w: &World, id: Id) {
        let e = &w.ents[&id];
        let row = |icon: &str, text: String, name: &str| ListItem {
            captions: Vec::new(),
            textures: Vec::new(),
            vars: vec![("icon".into(), Value::Str(icon.into())), ("text".into(), Value::Str(text)), ("tag".into(), Value::Str(format!("name{{#{name}_name}}about{{#{name}_desc}}")))],
        };
        let colored = |v: f32, base: f32| {
            let n = v.round() as i64;
            if (v - base).abs() < 0.5 {
                format!("{n}")
            } else if v > base {
                format!("<green>{n}</green>")
            } else {
                format!("<red>{n}</red>")
            }
        };
        let (mut ttx, mut atk, mut def) = (Vec::new(), Vec::new(), Vec::new());
        if let Some(r) = &e.fighter.rpg {
            for (i, (icon, name)) in [("IMG_TTX_str", "Strength"), ("IMG_TTX_agi", "Agility"), ("IMG_TTX_int", "Intellect"), ("IMG_TTX_sta", "Stamina")].iter().enumerate() {
                let base = r.base.stat[i] + r.rnd.stat[i];
                ttx.push(row(icon, colored(base + r.cache.stat[i], base), name));
            }
            use m2_sim::combat::Channel;
            for (ch, icon, name) in [(Channel::Melee, "IMG_TTX_attack_melee", "MeleeAttack"), (Channel::Missile, "IMG_TTX_attack_ranged", "RangedAttack"), (Channel::Magic, "IMG_TTX_attack_magic", "MagicAttack")] {
                if r.base.dps[ch as usize] > 0.0 {
                    let v = r.dps(ch);
                    atk.push(row(icon, colored(v, v - r.cache.dps[ch as usize]), name));
                }
            }
            atk.push(row("IMG_TTX_speed", format!("{:.1}", r.base.movement * r.cache.movement), "Movement"));
            for (ch, icon, name) in [(Channel::Melee, "IMG_TTX_deffence_melee", "DefenceH2H"), (Channel::Missile, "IMG_TTX_deffence_ranged", "DefenceDistance"), (Channel::Magic, "IMG_TTX_deffence_magic", "DefenceMagic")] {
                let v = r.defence(ch);
                def.push(row(icon, colored(v, r.base.defence[ch as usize]), name));
            }
        }
        win.fill_list(gui, vfs, "rpg_ttx_LIST", &ttx, None, None);
        win.fill_list(gui, vfs, "rpg_atack_LIST", &atk, None, None);
        win.fill_list(gui, vfs, "rpg_defence_LIST", &def, None, None);
        // 0x5da300: a unit with a purse gets two ICON_COUNTER_GOLD rows,
        // PersonalMoney (the purse's +0x40) and TaxMoney (+0x3c, the duty a
        // taxer carries) [O: ev_4d35ba66]. The port keeps one purse, so a
        // taxer's gold is its tax and its own money 0 [I].
        let (own, tax) = if e.has_class("taxer") { (0, e.gold as i64) } else { (e.gold as i64, 0) };
        win.fill_list(gui, vfs, "owngold_LIST", &[row("ICON_COUNTER_GOLD", format!("{own}"), "PersonalMoney")], None, None);
        win.fill_list(gui, vfs, "taxgold_LIST", &[row("ICON_COUNTER_GOLD", format!("{tax}"), "TaxMoney")], None, None);
    }

    /// A TMP_LIST_ICON48 / ICON32 row: `obj_icon`, `obj_text`, `tag`.
    fn icon_row(icon: String, text: String, tag: String) -> ListItem {
        ListItem { captions: Vec::new(), textures: Vec::new(), vars: vec![("obj_icon".into(), Value::Str(icon)), ("obj_text".into(), Value::Str(text)), ("tag".into(), Value::Str(tag))] }
    }

    /// The first of `cands` the skin has.
    fn first_texture(gui: &Gui, cands: &[String]) -> Option<String> {
        cands.iter().find(|t| has_texture(gui, t)).cloned()
    }

    /// The backpack page (`backpack_LIST`, 0x5da300 → 0x46e260 per
    /// inventory item): the worn weapon and armour and the bottles. A
    /// weapon's or armour set's icon is its unit_decour `gui_name`
    /// (`img_bow0`, `img_leather0` for the hunter's starting kit) [O: data;
    /// I: that the row uses it], else the shop's `IMG_SELL_*` by group and
    /// level, `IMG_SELL_POTION_*` for bottles. Bottles of a kind are one row with a count.
    pub fn backpack_rows(gui: &Gui, w: &World, id: Id) -> Vec<ListItem> {
        let [items, bottles, arts] = Panels::inventory_lists(gui, w, id);
        items.into_iter().chain(arts).chain(bottles).collect()
    }

    /// The selection panel's three inventory lists (0x5d7350 → 0x46e260,
    /// 0x46f2b0): `LIST_items` (the worn weapon and armour), `LIST_bottles`
    /// (bottles, one row per kind with its count) and `LIST_artefacts`
    /// (artefacts, elixirs, enchants), rows as on the backpack page.
    pub fn inventory_lists(gui: &Gui, w: &World, id: Id) -> [Vec<ListItem>; 3] {
        use m2_game::items::{BottleKind, Item};
        let Some(e) = w.ents.get(&id) else { return Default::default() };
        let mut rows = Vec::new();
        let mut arts = Vec::new();
        let mut bottles: Vec<(String, usize)> = Vec::new();
        for it in &e.fighter.items {
            match it {
                Item::Weapon(n) => {
                    let group = w.defs.decour.weapon(n).map(|d| d.group.to_ascii_uppercase()).unwrap_or_default();
                    let lvl: String = n.chars().rev().take_while(|c| c.is_ascii_digit()).collect::<Vec<_>>().into_iter().rev().collect();
                    let lvl = lvl.parse::<u32>().unwrap_or(1).clamp(1, 4);
                    let one = group.trim_end_matches('S');
                    let gn = w.defs.decour.weapon(n).map(|d| d.gui_name.clone()).unwrap_or_default();
                    let icon = Panels::first_texture(gui, &[gn, format!("IMG_SELL_{one}S_{lvl}"), format!("IMG_SELL_{one}_{lvl}"), format!("BUT_{one}0")]).unwrap_or_else(|| "BUT_SWORD0".into());
                    rows.push(Panels::icon_row(icon, String::new(), format!("name{{#{n}_name}}")));
                }
                Item::Armour { class, grade } => {
                    let g = (*grade).clamp(1, 4);
                    let c = class.to_ascii_uppercase();
                    let gn = w.defs.decour.armour(class, *grade).map(|d| d.gui_name.clone()).unwrap_or_default();
                    let icon = Panels::first_texture(gui, &[gn, format!("IMG_SELL_{c}_{g}"), format!("BUT_{c}0"), "BUT_ARMOR0".into()]).unwrap_or_default();
                    rows.push(Panels::icon_row(icon, String::new(), format!("name{{#{class}_name}}")));
                }
                // Artefacts, elixirs and enchants: the shop's icon by
                // name (`IMG_SELL_<NAME>`) [I].
                Item::Artefact { name, .. } | Item::Elixir { name, .. } | Item::Enchant { name, .. } => {
                    let up = name.to_ascii_uppercase();
                    if let Some(icon) = Panels::first_texture(gui, &[format!("IMG_SELL_{up}"), format!("IMG_PERK_{up}")]) {
                        arts.push(Panels::icon_row(icon, String::new(), format!("name{{#{name}_name}}")));
                    }
                }
                Item::Bottle { kind, .. } => {
                    let icon = if *kind == BottleKind::HealthPotion { "IMG_SELL_POTION_HEALTH" } else { "IMG_SELL_POTION_MANA" };
                    match bottles.iter_mut().find(|b| b.0 == icon) {
                        Some(b) => b.1 += 1,
                        None => bottles.push((icon.to_owned(), 1)),
                    }
                }
            }
        }
        let bottles = bottles.into_iter().map(|(icon, n)| Panels::icon_row(icon, n.to_string(), String::new())).collect();
        [rows, bottles, arts]
    }

    /// The actions page (`action_LIST`): the unit's actions in its
    /// ActionManager that are not hidden (static data +0x5c), each
    /// `BUT_<action>` with the tag `action{<name>}` (0x5da300). The port
    /// lists the actions that have a button texture [I].
    pub fn action_rows(gui: &Gui, w: &World, id: Id) -> Vec<ListItem> {
        let Some(e) = w.ents.get(&id) else { return Vec::new() };
        e.def
            .actions
            .iter()
            .enumerate()
            .filter(|(i, _)| e.fighter.active.get(*i).copied().unwrap_or(true))
            .filter_map(|(_, a)| Panels::first_texture(gui, &[format!("BUT_{}", a.name)]).map(|t| Panels::icon_row(t, String::new(), format!("action{{{}}}", a.name))))
            .collect()
    }

    /// The perks beside the portrait (`perk_LIST`, `perk{<name>}` tags,
    /// 0x5da300): `IMG_PERK_<name>` when the skin has it.
    pub fn perk_rows(gui: &Gui, w: &World, id: Id) -> Vec<ListItem> {
        let Some(e) = w.ents.get(&id) else { return Vec::new() };
        e.fighter.perks.list.iter().filter_map(|p| Panels::first_texture(gui, &[format!("IMG_PERK_{}", p.name)]).map(|t| Panels::icon_row(t, String::new(), format!("perk{{{}}}", p.name)))).collect()
    }

    /// The merchandise page (`merchandise_LIST`, 0x645a40 → 0x46dab0):
    /// the goods the building's shop sells (potions, weapons, armour,
    /// elixirs, artefacts, enchants), the icon, `name{..} about{..}` and the
    /// price.
    pub fn merchandise(gui: &Gui, w: &World, id: Id) -> Vec<ListItem> {
        use m2_game::economy::trading::CommodityType as T;
        let Some(e) = w.ents.get(&id).filter(|e| e.kind == Kind::Building) else { return Vec::new() };
        let Some(shop) = w.shops.by_entity(&e.def.name) else { return Vec::new() };
        let mut rows = Vec::new();
        for t in [T::Potions, T::Weapon, T::Armour, T::Elixir, T::Artefact, T::Enchant] {
            for c in shop.list(t) {
                let n = c.marked_name.as_deref().unwrap_or(&c.name);
                let up = n.to_ascii_uppercase();
                let Some(icon) = Panels::first_texture(gui, &[format!("IMG_SELL_{up}"), format!("BUT_{up}"), format!("IMG_{up}")]) else { continue };
                rows.push(Panels::icon_row(icon, format!("{}", c.money() as i64), format!("name{{#{n}_name}} about{{#{n}_desc}}")));
            }
        }
        rows
    }

    /// The tool tip under the cursor (HintWindow): the `HINT` window with
    /// the hovered component's hint, beside it (0x7edbe0).
    pub fn fill_hint(&mut self, win: &Window, gui: &Gui, vfs: &Vfs, size: (i32, i32)) {
        let Some((text, r)) = win.hint_at(self.cursor.0, self.cursor.1) else {
            self.hint = None;
            self.hint_text.clear();
            return;
        };
        let text = gui.loc.resolve(&text).to_owned();
        if text.trim().is_empty() {
            self.hint = None;
            return;
        }
        if self.hint.as_ref().is_some_and(|(_, at)| *at == r) && self.hint_text == text {
            return;
        }
        let Ok(mut h) = gui.window(vfs, "HINT") else { return };
        h.set_var("hint_text", Value::Str(text.clone()));
        h.layout(size.0, size.1);
        let hs = (h.root.props.int("width").max(1), h.root.props.int("height").max(1));
        let (x, y) = m2_ui::hint::place_hint(r, hs, size);
        h.root.props.set("left", Value::Int(x));
        h.root.props.set("top", Value::Int(y));
        h.root.props.set("align", Value::Str("AL_NONE".into()));
        h.layout(size.0, size.1);
        self.hint = Some((h, r));
        self.hint_text = text;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(key: &str, t: i64) -> LogEntry {
        LogEntry { key: key.into(), text: key.into(), image: None, target: None, at: None, time: t }
    }

    #[test]
    fn event_log_keeps_five_fresh_rows() {
        let mut p = Panels::new();
        for i in 0..7 {
            p.log_add(entry(&format!("e{i}"), i * 1000));
        }
        assert_eq!(p.log.iter().map(|e| e.key.as_str()).collect::<Vec<_>>(), ["e2", "e3", "e4", "e5", "e6"]);
        // The same key replaces its row and goes last.
        p.log_add(entry("e3", 7000));
        assert_eq!(p.log.iter().map(|e| e.key.as_str()).collect::<Vec<_>>(), ["e2", "e4", "e5", "e6", "e3"]);
        p.log_tick(19_500);
        assert_eq!(p.log.iter().map(|e| e.key.as_str()).collect::<Vec<_>>(), ["e5", "e6", "e3"]);
    }

    #[test]
    fn experience_share_of_the_next_level() {
        // Level 1 to 2 needs 2·(2+4)²+50 = 122.
        assert_eq!(exp_percent(1, 61.0), 50);
        assert_eq!(exp_percent(1, 500.0), 100);
        assert_eq!(Tab::Stats.title(), "#uiCardSats");
    }

    #[test]
    fn install_panels_fill_from_a_mission() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let gui = Gui::load(&vfs).unwrap();
        let vfs = std::sync::Arc::new(vfs);
        let mut w = World::load(vfs.clone(), "map/single_missions/single_01", 0.0, 1).unwrap();
        w.quant(crate::world::TICK_MS);
        let mut win = gui.window(&vfs, "GAME_WINDOW").unwrap();
        win.layout(1024, 768);
        let castle = w.ents.values().find(|e| e.has_class("castle") && e.kingdom == w.player).unwrap().id;
        let mut p = Panels::new();
        p.open_card(&w, castle);
        p.fill_card(&mut win, &gui, &vfs, &w);
        win.layout(1024, 768);
        let card = win.root.children.iter().find(|c| c.name == "ENTITY_CARD").unwrap();
        assert!(card.visible());
        assert!(card.find("PANEL_building").unwrap().visible());
        assert!(!card.find("PANEL_inventory8").unwrap().visible());
        assert_eq!(card.find("obj_hp_prog1").unwrap().props.int("value"), 100);
        assert!(!card.find("sel_obj_name2").unwrap().props.str("caption").is_empty());
        // A world event becomes a log row with the game's text.
        p.log_event(&gui, &w, &Event::Quest { name: "q".into(), title: "#uiQuestStatusActive".into(), state: None });
        p.fill_log(&mut win, &gui, &vfs, w.now());
        let list = win.root.find("EVENT_LOG_LIST").unwrap();
        assert_eq!(list.children.iter().filter(|c| c.name.starts_with("item")).count(), 1);
        // Script gold, the castle under attack (once a day) and a low
        // treasury (at most every 5 days) get their rows (0x5ccca0, 0x5cc510).
        let k0 = w.player.unwrap();
        for key in ["#ui_Log_gold", "#ui_Log_castle", "#ui_Log_treasure"] {
            assert!(gui.loc.get(key).is_some(), "{key}");
        }
        p.log_event(&gui, &w, &Event::Gold { kingdom: k0, amount: 250.0 });
        assert!(p.log.last().unwrap().text.ends_with(" 250"), "{:?}", p.log.last());
        let n = p.log.len();
        p.log_event(&gui, &w, &Event::Hit { target: castle, attacker: castle });
        p.log_event(&gui, &w, &Event::Hit { target: castle, attacker: castle });
        assert_eq!(p.log.iter().filter(|e| e.key == "castle").count(), 1);
        assert!(p.log.len() > n || p.log.len() == LOG_MAX);
        let low = w.treasury(w.player) <= LOG_MIN_CASTLE_MONEY;
        p.log_event(&gui, &w, &Event::NewDay(6));
        assert_eq!(p.log.iter().any(|e| e.key == "treasure"), low);
        // A hero's backpack and actions pages have the shop's icons.
        let k = w.player.unwrap();
        let at = w.ents[&castle].pos;
        let hero = w.spawn_unit_at("hero_warrior", at, Some(k), None).unwrap();
        // Change fraction (0x6ad0c3): a hero joins, a building joins; the
        // lord's row (0x6ad13f) replaces the hero's.
        for key in ["#ui_Log_herojoin", "#ui_Log_buildingjoin", "#ui_Log_lord"] {
            assert!(gui.loc.get(key).is_some(), "{key}");
        }
        p.log_event(&gui, &w, &Event::KingdomChanged { id: hero, kingdom: k });
        assert!(p.log.last().unwrap().text.starts_with(gui.loc.resolve("#ui_Log_herojoin")));
        p.log_event(&gui, &w, &Event::KingdomChanged { id: castle, kingdom: k });
        assert!(p.log.last().unwrap().text.starts_with(gui.loc.resolve("#ui_Log_buildingjoin")), "{:?}", p.log.last());
        p.log_event(&gui, &w, &Event::LordCame(hero));
        assert!(p.log.last().unwrap().text.starts_with(gui.loc.resolve("#ui_Log_lord")));
        assert_eq!(p.log.iter().filter(|e| e.key == format!("hero{hero}")).count(), 1);
        let pack = Panels::backpack_rows(&gui, &w, hero);
        assert!(!pack.is_empty());
        for r in &pack {
            let Some((_, Value::Str(icon))) = r.vars.iter().find(|v| v.0 == "obj_icon") else { panic!("{r:?}") };
            assert!(has_texture(&gui, icon), "{icon} {:?}", w.ents[&hero].fighter.items);
        }
        // The parties page: one row, the hero in its first member slot,
        // the other three hidden (0x5d0640, 0x46dc80).
        let mut slots: [crate::world::heroes::Slot; crate::world::heroes::SLOTS] = Default::default();
        slots[0].hero = Some(hero);
        slots[0].leader = true;
        w.heroes.parties.push(crate::world::heroes::Party { id: 7, kingdom: k, slots, in_building: false, need_destroy: false, building: None, timer: 0 });
        p.index_mode = 1;
        p.fill_heroes(&mut win, &gui, &vfs, &w);
        assert!(!win.root.find("allheroes_LIST").unwrap().props.bool("visible"));
        let pl = win.root.find("party_LIST").unwrap();
        let rows: Vec<_> = pl.children.iter().filter(|c| c.name == "item0" || c.name == "item1").collect();
        assert_eq!(rows.len(), 1);
        assert!(rows[0].find("party_member_0").unwrap().visible());
        assert!(!rows[0].find("party_member_1").unwrap().visible());
        assert_eq!(p.party_members, vec![vec![hero]], "the members behind the party_member_<n> clicks");
        p.index_mode = 0;
        p.card = Some((hero, Tab::Backpack));
        p.fill_card(&mut win, &gui, &vfs, &w);
        let list = win.root.find("backpack_LIST").unwrap();
        assert_eq!(list.children.len(), pack.len());
        // The stats page: a taxer's gold is its TaxMoney row (0x5da300).
        {
            let tx = w.spawn_unit_at("taxer", at, Some(k), None).unwrap();
            w.ents.get_mut(&tx).unwrap().gold = 140.0;
            Panels::fill_stats(&mut win, &gui, &vfs, &w, tx);
            let rows = |list: &str| win.root.find(list).unwrap().children.iter().filter(|c| c.name.starts_with("item")).count();
            assert_eq!((rows("owngold_LIST"), rows("taxgold_LIST")), (1, 1));
            assert!(w.ents[&tx].has_class("taxer"));
        }
        for t in ["IMG_TTX_STR", "ICON_QUEST_STATUS_ACTIVE", "ICON_COUNTER_GOLD"] {
            assert!(has_texture(&gui, t), "{t}");
        }
    }
}
