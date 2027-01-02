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
/// `min_catle_money`, `treasure_day` (kept by the world, which makes the
/// treasury row's draw), `attack_day` of the same file: the castle under
/// attack once a day (0x5cc910).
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
    /// Advisor lines of rows just added, for the voice (a row's +0x3c
    /// played by its vfunc +8, 0x5cf8b0 -> 0x49cfa0, when 0x5cc3c0 adds
    /// it) [O, REA]; the game loop drains it.
    pub voices: Vec<String>,
    /// The hero list's entities, in row order, and when it was rebuilt.
    pub heroes: Vec<Id>,
    heroes_at: Option<i64>,
    heroes_shown: Vec<ListItem>,
    /// The hero list is slid in (but_entity_index_open toggles it).
    pub index_open: bool,
    /// ui_modes.xml's per-raw card flags (`b_merchandise` +5 gates
    /// BUT_merchandise in 0x5da300), loaded on the first card.
    pub modes: Option<crate::bpanels::UiModes>,
    /// `entity_index_container` shown when the list is in (EntityListPanel
    /// +0x32): sliding out clears it (0x5d0c10), a new hero of the
    /// player's on the all-heroes page sets it (0x5d07b0, event 0x6ad12b);
    /// opening again leaves it as it is (0x5d1300 → 0x5d0f80) [O], so the
    /// list comes back empty until a hero is added [R run 22972].
    pub index_rows: bool,
    /// Its slide under way: `ENTITY_INDEX` `right` now and the target.
    pub index_slide: Option<(f32, i32)>,
    /// The list shown: 0 every hero (`allheroes_LIST`), 1 the parties
    /// (`party_LIST`); EntityListPanel_ShowAllHero / _ShowParty, 0x5d0f80.
    pub index_mode: u8,
    parties_shown: Vec<(u32, Vec<ListItem>)>,
    /// The parties page's members by row, as shown.
    pub party_members: Vec<Vec<Id>>,
    pub log: Vec<LogEntry>,
    /// The building menus (`interface/dynamic/menu`), for the research
    /// row's icon (0x63d430); the HUD's copy.
    pub menus: std::sync::Arc<m2_ui::dynamic::Menus>,
    /// The day of the last castle-attacked row (EventLogPanel +0x54; the
    /// treasury row's +0x4c is the world's `treasury_row_day`).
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

/// The icon of an entry of a building's menu (0x63d430 [O, REA
/// instructions]): the control of `<raw>_main` (0x8a94fc) found by the
/// entry (0x458d20; by its userdata [I]); its texture (+0x24) `BUT_x`
/// becomes `IMG_x`, with +0xcc set (read as its autoTexture [I]) it gets
/// `_N` (0x887fc0) after it, any other is used as it
/// is; without such a control `IMG_<entry>`. The research row's image
/// [R run lords13-6436: swords_1 at the smithy `IMG_SELL_SWORDS_1`,
/// magic_call_to_arms at the warriors' guild `IMG_ORDER_CALL_TO_ARMS`].
/// Only a button's first appearance is kept here (`GroupDef::parse`), so
/// an entry in a later appearance (smithy `Swords_2`) falls back [I].
pub fn menu_icon(menus: &m2_ui::dynamic::Menus, raw: &str, entry: &str) -> String {
    let c = menus.group(&format!("{raw}_main")).and_then(|g| g.controls.iter().find(|c| c.userdata.eq_ignore_ascii_case(entry)));
    let Some(c) = c else { return format!("IMG_{entry}") };
    // The texture name as the game keeps it, upper case (`BUT_sell_swords_1`
    // in smithy_menu.xml came out `IMG_SELL_SWORDS_1` [R]).
    let t = c.texture.to_ascii_uppercase();
    match t.split_once('_') {
        Some(("BUT", rest)) => format!("IMG_{rest}"),
        _ if c.auto_texture != m2_ui::dynamic::AutoTexture::Single => format!("{t}_N"),
        _ => t,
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
        Panels { index_open: true, index_rows: false, cursor: (-1, -1), ..Default::default() }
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
                    // A hero's row names it, then its type (the type name
                    // carries the header colour): "Hero is dead:" then "Sir
                    // Robin Knightly Warrior" [R run 11, record_guitree.js "graveyard"
                    // on `event_text`; the builder in 0x5ccca0 is not
                    // traced, I]. Only heroes get one (0x6ad137, the hero
                    // death): in run r60-40840 (single_01) some 40 deaths of
                    // the player's guards, peasants and taxers added no row,
                    // the two heroes' deaths one each [R, record_bldrows.js
                    // on 0x5cf930 and record_death.js].
                    if !x.fighter.rpg.as_ref().is_some_and(|r| r.hero) {
                        return;
                    }
                    let name = format!("{} {name}", crate::bpanels::hero_name(gui, w, *id, &x.def.name));
                    entry(format!("death{id}"), block("#ui_Log_death", &name), image_of(gui, &x.def.name), None, Some((x.pos.x, x.pos.y)))
                } else {
                    // EventLogDestroyEntity: the advisor's line by class.
                    // A guild's and a temple's name the building after a
                    // space: `#GuildDestroyed_Adviser_text1 <block>` +
                    // `#<raw>_name` + `</block>` (0x5ccca0 at 0x5cea38 and
                    // 0x5ce6eb, row add 0x5cfb10) [O, REA decompile]; run
                    // r60-40840 gave `#GuildDestroyed_Adviser_text1
                    // <block>#guild_rogue_name</block>` and, for the market,
                    // the bare `#BuildingDestroyed_Adviser_text1`, no advisor
                    // line [R, record_bldrows.js `logrow` on 0x5cbd00].
                    let named = |key: &str| format!("{} <block>{}</block>", gui.loc.resolve(key), gui.loc.get(&format!("#{}_name", x.def.name)).unwrap_or(""));
                    let text = if x.has_class("temple") {
                        named("#TempleDestroyed_Adviser_text1")
                    } else if x.has_class("guild") {
                        named("#GuildDestroyed_Adviser_text1")
                    } else {
                        gui.loc.resolve("#BuildingDestroyed_Adviser_text1").to_owned()
                    };
                    entry(format!("destroyed{id}"), text, image_of(gui, &x.def.name), None, Some((x.pos.x, x.pos.y)))
                }
            }
            Event::Built(id) => {
                let Some(x) = w.ents.get(id) else { return };
                if !mine(x.kingdom) {
                    return;
                }
                // The build row's name (0x5cbe30): the NameExtender name
                // (empty for most buildings), a space, then `#<raw>_name`,
                // which renders empty when the text has no such key [O];
                // run 12 [R]: `<block> #guild_warrior_name</block>` and a
                // tavern's `<block><font …>The Keghouse Pub</font> </block>`.
                let personal = w.heroes.names.get(id).cloned().unwrap_or_default();
                let ty = gui.loc.get(&format!("#{}_name", x.def.name)).unwrap_or("");
                // The upgrade row names the building the same way, then
                // ` #uiLevel ` and the new level counted from 1 [R run
                // r14-47288, record_bldrows.js on 0x5cf930]: `<block>
                // #castle_name #uiLevel <font …>2</font></block>` for the
                // castle's first upgrade, and two spaces after a tavern's
                // personal name.
                let text = match x.upgrade {
                    Some(u) if u > 0 => format!("{}<block>{personal} {ty} {} <font face=\"minion_med_caption_c\">{}</font></block>", gui.loc.resolve("#ui_Log_upgrade"), gui.loc.resolve("#uiLevel"), u + 1),
                    _ => block("#ui_Log_build", &format!("{personal} {ty}")),
                };
                entry(format!("build{id}"), text, image_of(gui, &x.def.name), Some(*id), None)
            }
            // A hero hired or spawned gets no row: EventLogPanel (ctor
            // 0x5cf630) handles 0x6ad110, 0x6ad168, 0x6ad114, 0x6ad0c3,
            // 0x6ad19e, 0x6ad1a0, 0x6ad137, 0x6ad12d, 0x6ad10c, 0x6ad00a,
            // 0x6ad085 and 0x6ad130, none a hire [O]; three recruits in
            // single_01 came out at 150.9, 160.9 and 171.0 s with no row
            // added (0x5cf930 / 0x5cfb10) [R run 35128]. `#ui_Log_herojoin`
            // is the change-fraction row below.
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
                    // [R r69a-42184, record_bldrows.js on 0x5cf930]: the mage
                    // guild single_01's script hands over came out
                    // `#ui_Log_buildingjoin<block> #guild_mage_name</block>`,
                    // the build row's name form (a space, then the type's
                    // name; the personal name before it is [I]), with no
                    // image and no advisor line.
                    let personal = w.heroes.names.get(id).cloned().unwrap_or_default();
                    let ty = gui.loc.get(&format!("#{}_name", x.def.name)).unwrap_or("");
                    entry(format!("join{id}"), block("#ui_Log_buildingjoin", &format!("{personal} {ty}")), None, Some(*id), None)
                } else {
                    return;
                }
            }
            // 0x5ccca0 on 0x6ad13f (raised by 0x61a3f0, the lord unit
            // maker; see `Event::LordCame`): the lord's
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
                // The quest's name without its markup: 13_giant_ogre's
                // `#13_Quest1_name` is `<font …>Eliminate the Threat</font>`
                // and the row carries `Eliminate the Threat` [R run
                // r15-42292, 0x5cbd00]; where the game drops the tags is
                // not located [U].
                entry(format!("quest{name}"), block(key, &crate::missions::plain(gui.loc.resolve(title))), Some(icon.into()), None, None)
            }
            Event::Invented { name, building } => {
                let Some(x) = w.ents.get(building) else { return };
                if !mine(x.kingdom) {
                    return;
                }
                // 0x5ccca0 on 0x6ad168 (research end): the invention's
                // `#<name>_name` with no space before it and the menu
                // entry's icon [R run lords13-6436].
                entry(format!("research{name}"), block("#ui_Log_research", &entity_name(gui, name)), Some(menu_icon(&self.menus, &x.def.name, name)), Some(*building), None)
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
            // 0x5cc510's row, decided and drawn by the world
            // (`World::treasury_row`); shown here with its advisor line.
            Event::TreasuryLow { castle, .. } => {
                let Some(x) = w.ents.get(castle) else { return };
                entry("treasure".into(), gui.loc.resolve("#ui_Log_treasure").to_owned(), image_of(gui, &x.def.name), Some(*castle), None)
            }
            _ => return,
        };
        // The advisor line 0x5ccca0 gives the row [R run r14-47288 and
        // r15-42292, record_bldrows.js on 0x5cbd00; O for the rest]:
        // builds `#NewBuilding_Adviser_ask`, upgrades `#UpPalace_Adviser_ask`
        // (castle) or `#UpBuilding_Adviser_ask`, a new quest
        // `#NewQuest_Adviser_text1`, a finished one `#QuestComp_Adviser_text1`
        // (0x8a1c8c), a failed one none (an empty string, 0x751e50), the
        // castle under attack `#PalaceSiege_Adviser_ask` [R run 35128], a
        // lord `#LordCame_Adviser_ask`, a hero's death `#Death_iorSound_ask`,
        // the treasury its drawn line, a finished research
        // `#ResearchComp_Adviser_ask` [R run r62-23120: magic_heal,
        // magic_ressurect, sell_artefact_of_regeneration], a destroyed
        // building none [R r62]. Gold is left out [I].
        let advisor = match ev {
            Event::Built(id) => w.ents.get(id).map(|x| match x.upgrade {
                Some(u) if u > 0 && x.has_class("castle") => "#UpPalace_Adviser_ask",
                Some(u) if u > 0 => "#UpBuilding_Adviser_ask",
                _ => "#NewBuilding_Adviser_ask",
            }),
            Event::Quest { state: None, .. } => Some("#NewQuest_Adviser_text1"),
            Event::Quest { state: Some(true), .. } => Some("#QuestComp_Adviser_text1"),
            Event::Hit { .. } => Some("#PalaceSiege_Adviser_ask"),
            Event::LordCame(_) => Some("#LordCame_Adviser_ask"),
            Event::Invented { .. } => Some("#ResearchComp_Adviser_ask"),
            Event::TreasuryLow { advisor, .. } => Some(*advisor),
            // A hero's death row [R run 35128 and r60-40840].
            Event::Died(id) if w.ents.get(id).is_some_and(|x| x.kind == Kind::Unit) => Some("#Death_iorSound_ask"),
            _ => None,
        };
        if let Some(a) = advisor {
            self.voices.push(a.to_owned());
        }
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
            // 0x46c300: the leader mark for a party's leader [O names; R
            // run r14-47288 on the parties page].
            ("panel_leader_status_vis".to_owned(), Value::Bool(w.heroes.parties.iter().any(|p| p.slots.iter().any(|s| s.leader && s.hero == Some(id))))),
            ("panel_party_selection".to_owned(), Value::Bool(false)),
            ("tag".to_owned(), Value::Str(id.to_string())),
            ("hint".to_owned(), Value::Str(entity_name(gui, &e.def.name))),
        ];
        if let Some(t) = image_of(gui, &e.def.name) {
            vars.push(("unit_image".into(), Value::Str(t)));
        }
        // The task marker (0x46c910 for the list, 0x5d19b0): the current
        // task's icon, `IMG_InBuilding` over it inside a building, then
        // `img_state_homeless` for a hero without a home [O] [R run 44568:
        // IMG_SearchAdventureTask, then IMG_AttackEntityTask in a fight].
        let marker = if e.home.is_none() {
            Some("img_state_homeless".to_owned())
        } else if e.inside.is_some() {
            Some("IMG_InBuilding".to_owned())
        } else {
            crate::hud::task_icon(e)
        };
        vars.push(("unit_marker_task".into(), Value::Str(marker.unwrap_or_default())));
        ListItem { captions: Vec::new(), textures: Vec::new(), vars }
    }

    /// Rebuild the hero list when due.
    pub fn fill_heroes(&mut self, win: &mut Window, gui: &Gui, vfs: &Vfs, w: &World) {
        // While in or sliding, events and the once-a-second refresh set the
        // rows' container to +0x32 (0x5d1d60, 0x5d1be0 → 0x5d0f80).
        let listening = self.index_open || self.index_slide.is_some();
        if listening {
            if let Some(c) = win.root.find_mut("entity_index_container") {
                c.props.set("visible", Value::Bool(self.index_rows));
            }
        }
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
        let ids = Panels::hero_ids(w);
        // 0x5d07b0: a hero added while the list listens brings its rows
        // back (+0x32 = 1) [I: the port sees the new hero at the next
        // rebuild rather than on the event]. +0x32 starts at 0 (0x5d0d70):
        // with no hero of the player's the container is hidden [R run
        // 44568: single_01's start], the first heroes show it.
        if listening && ids.iter().any(|i| !self.heroes.contains(i)) {
            self.index_rows = true;
            if let Some(c) = win.root.find_mut("entity_index_container") {
                c.props.set("visible", Value::Bool(true));
            }
        }
        self.heroes_at = Some(now);
        self.heroes = ids;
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
        // Every party of the kingdom's list gets a row, an empty one too
        // (0x5d0640 → 0x46dc80 per entry of 0x4f21c0's list) [O]; run
        // r14-47288 showed an empty row above the gathered party's [R].
        let parties: Vec<_> = w.heroes.parties.iter().filter(|p| Some(p.kingdom) == w.player).collect();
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
                            // The leader's slot shows the leader mark and its
                            // task; the followers' task markers are empty [R
                            // run r14-47288: IMG_LEADER_MARK and
                            // IMG_SearchAdventureTask on party_member_0, ''
                            // on 1 and 2; 0x46c300 takes the marker from the
                            // hero's task object, I: followers have none].
                            if !m.vars.iter().any(|(k, v)| k == "panel_leader_status_vis" && *v == Value::Bool(true)) {
                                slot.set_var("unit_marker_task", Value::Str(String::new()));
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

    /// Open the card of `id` on its default tab (0x5dd790 [O, REA]): a
    /// taxer (0x572080) the taxman page; a `building` (0x572160) the first
    /// page it has of visitors, merchandise, tenants, else the description
    /// when it has one; a hero (0x572060) the stats. Any other unit gets
    /// no page from the game (0x5d96f0 is not called, the last page stays
    /// shown); the port shows the stats page [I]. A building's pages are
    /// the flags 0x5da300 sets before (0x5dd790 calls it first): visitors
    /// +0x45 (an extender, the `building` class, ui_modes `b_visitors`
    /// byte +7), merchandise +0x46 (Building extender, class,
    /// `b_merchandise` +5), tenants +0x47 (Building extender, class,
    /// `b_tenants` +6), whatever the lists hold [O, REA; R r59: a new
    /// market, nobody inside, opened on visitors, flags 10010110]. The
    /// port takes the `building` class as having both extenders [I].
    /// An open card (+0x38) keeps the page it shows when the new entity
    /// has it: a hero's text, actions, stats or backpack (0..3), a
    /// building's text or one of its own pages (0, 5..7) [O, REA
    /// 0x5dd790]. A hero's card has pages 0..3, a taxer's only 4 [R run
    /// 45180: +0x40..+0x47 11110000 and 00001000].
    pub fn open_card(&mut self, w: &World, id: Id) {
        let Some(e) = w.ents.get(&id) else { return };
        let shown = self.card.map(|(_, t)| t);
        let tab = if e.kind == Kind::Unit && e.has_class("taxer") {
            Tab::Taxman
        } else if e.kind != Kind::Unit {
            let mode = self.modes.as_ref().map(|m| m.of(&e.def.name)).unwrap_or_default();
            let b = e.has_class("building");
            let has = |t: Tab| match t {
                Tab::Visitors => b && mode.visitors,
                Tab::Merchandise => b && mode.merchandise,
                Tab::Tenants => b && mode.tenants,
                Tab::Text => true,
                _ => false,
            };
            match shown {
                Some(t) if has(t) => t,
                _ => [Tab::Visitors, Tab::Merchandise, Tab::Tenants].into_iter().find(|&t| has(t)).unwrap_or(Tab::Text),
            }
        } else {
            match shown {
                Some(t @ (Tab::Text | Tab::Actions | Tab::Stats | Tab::Backpack)) if e.has_class("hero") => t,
                _ => Tab::Stats,
            }
        };
        self.card = Some((id, tab));
    }

    /// Whether a left click on `id` puts it in the card list, the item flag
    /// of 0x43d120 [O, REA]: a unit (0x572040) only with a `Unit` extender
    /// (0x415590) whose +0x20 is 0, of any kingdom (the item type is 2
    /// either way); a `building` (0x572160) always; anything else (type
    /// 0x100) never reaches the card (0x625060). Chests (0x10) and flags
    /// (1) also set it; the port's card shows neither [I]. Unit +0x20 is
    /// the inside-a-building byte: 0 from the constructor 0x716590, set
    /// by EnterBuilding 0x716a60 ("try to enter building twice" when
    /// already 1) [O, REA]; the port's `inside`.
    pub fn click_opens_card(w: &World, id: Id) -> bool {
        let Some(e) = w.ents.get(&id).filter(|e| e.alive) else { return false };
        match e.kind {
            Kind::Unit => e.def.unit_ext && e.inside.is_none(),
            Kind::Building => e.has_class("building"),
        }
    }

    /// A left click picked `id`. A click fills the selection panel
    /// (0x6ad0e2 -> 0x623b10 -> 0x5d8690), not the card: the card only
    /// follows the click when it is already open (EntityCard +0x38) and
    /// the pick is a hero or a taxer (0x5d78b0) or a `building`
    /// (0x5d7c30), then 0x5dd790 puts it on that entity's default page
    /// [O, REA]. Both also need the item kind 3 [O]; the port takes that
    /// as the player's own [I]. A closed card stays closed (the run 22972
    /// dumps: ENTITY_CARD hidden after every click [R]).
    pub fn click_card(&mut self, w: &World, id: Id) {
        if self.card.is_none() || !Panels::click_opens_card(w, id) {
            return;
        }
        let e = &w.ents[&id];
        let follows = match e.kind {
            Kind::Unit => e.has_class("hero") || e.has_class("taxer"),
            Kind::Building => e.has_class("building"),
        };
        if follows && e.kingdom.is_some() && e.kingdom == w.player {
            self.open_card(w, id);
        }
    }

    /// The card's description `#<raw>_text` (0x5da300 [O, REA]): empty when
    /// the key is missing (peasants, guards) or for a taxer (0x572080); the
    /// game clears it then, where the port showed the key itself.
    pub fn card_desc(gui: &Gui, e: &crate::world::Ent) -> String {
        if e.has_class("taxer") {
            return String::new();
        }
        gui.loc.get(&format!("#{}_text", e.def.name)).map(str::to_owned).unwrap_or_default()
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
        // The raw's ui_modes `b_level` (byte +2 of 0x40c4e0's record) gates
        // the level row: without it the level is 0 and `card_type` empty
        // (0x5da300 [O, REA kai-decomp]; R r61: peasant_house1's card has
        // neither, the castle's and the guild's `1` and `Level`).
        let level_row = self.modes.get_or_insert_with(|| crate::bpanels::UiModes::load(vfs)).of(&raw).level;
        // 0x5da300: a NameExtender name is the card's name and the type
        // name moves to `card_type`; with no name `card_type` is a static
        // string [O exe decompile-all 0x5da300], `#uiLevel` [R r61: the
        // castle's `<font face="minion_med_caption_c">Level</font>`; which
        // literal 0x4538e0 is handed is I], where the port showed the
        // kingdom's name.
        let named = w.heroes.names.get(&id).filter(|n| !n.is_empty());
        set(card, "card_name", Value::Str(named.cloned().unwrap_or_else(|| entity_name(gui, &raw))));
        let card_type = match (level_row, named) {
            (false, _) => String::new(),
            (true, Some(_)) => entity_name(gui, &raw),
            (true, None) => gui.loc.resolve("#uiLevel").to_owned(),
        };
        set(card, "card_type", Value::Str(card_type));
        let card = win.root.children.iter_mut().find(|c| c.name.eq_ignore_ascii_case("ENTITY_CARD")).unwrap();
        // 0x5da300: health rounded up to whole percent.
        let hp = if e.max_hp > 0.0 { ((e.hp / e.max_hp).clamp(0.0, 1.0) * 100.0).ceil() as i32 } else { 0 };
        set(card, "card_hp_prog", Value::Int(hp));
        set(card, "card_hp_text", Value::Str(crate::hud::hp_text(e.hp, e.max_hp)));
        let f = &e.fighter;
        set(card, "panel_stats_mana_visible", Value::Bool(f.has_mana));
        if f.has_mana {
            set(card, "card_mana_prog", Value::Int(crate::bars::percent(f.mana, f.max_mana)));
            // 0x5bbc50: `"%i/%i"` of the current and maximum mana, each
            // rounded up, as the health text [O, REA; R r87e: 554.4 → `555/555`].
            set(card, "card_mana_text", Value::Str(crate::hud::hp_text(f.mana, f.max_mana)));
        }
        let (lvl, lvl_pc) = if !level_row {
            (0, 0)
        } else if building {
            let l = e.upgrade.unwrap_or(0) + 1;
            (l, 100)
        } else {
            (f.level.level.max(1) as i64, exp_percent(f.level.level, f.level.exp))
        };
        // `card_lvl_text` the bare number, empty below 1 (0x5da300 →
        // 0x751910 [O]; R r61: `1`), where the port prefixed `#uiLevel`.
        set(card, "card_lvl_text", Value::Str(if lvl < 1 { String::new() } else { lvl.to_string() }));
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
        set(card, "card_desc", Value::Str(Panels::card_desc(gui, e)));
        set(card, "card_lord_status_vis", Value::Bool(false));
        set(card, "card_leader_status_vis", Value::Bool(false));
        // The skin links neither alias, so the laurel and the leader mark
        // are hidden by hand [R r61: both `visible` 0 on the castle's
        // card], where the port showed them on every card.
        for n in ["panel_lord_status1", "panel_leader_status2"] {
            if let Some(c) = card.find_mut(n) {
                c.props.set("visible", Value::Bool(false));
            }
        }
        // The hero's and the building's tab buttons (0x5da300 [O, REA]):
        // PANEL_inventory8 and PANEL_bottles for a `hero` (0x572060),
        // PANEL_building for a `building` (0x572160); a peasant, guard or
        // taxer gets neither, where the port showed the hero's for every
        // unit.
        let hero = !building && e.has_class("hero");
        for (n, on) in [("PANEL_inventory8", hero), ("PANEL_bottles", hero), ("PANEL_building", building && e.has_class("building"))] {
            if let Some(c) = card.find_mut(n) {
                c.props.set("visible", Value::Bool(on));
            }
        }
        for t in Tab::ALL {
            set(card, t.page(), Value::Bool(t == tab));
        }
        set(card, "card_tab_title", Value::Str(gui.loc.resolve(tab.title()).to_owned()));
        let _ = card;
        // BUT_merchandise (0x5da300 [O, REA]): a Building extender (index
        // 0x4131a0), the `building` class (0x572160) and the raw's
        // ui_modes `b_merchandise` (byte +5 of 0x40c4e0's record), whatever
        // the list holds [R r59: a new market's goods page with no rows;
        // r56: the castle, `b_merchandise` 0, has no button].
        let merch = Panels::merchandise(&self.menus, w, id);
        let merch_page = building && e.has_class("building") && self.modes.get_or_insert_with(|| crate::bpanels::UiModes::load(vfs)).of(&raw).merchandise;
        if let Some(card) = win.root.children.iter_mut().find(|c| c.name.eq_ignore_ascii_case("ENTITY_CARD")) {
            if let Some(c) = card.find_mut("BUT_merchandise") {
                c.props.set("visible", Value::Bool(merch_page));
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
        // PANEL_inventory8's `inventory_LIST`: a hero's worn weapon and
        // armour on every page [R r58: `img_sword0`, `img_armor0` for a fresh
        // hero_warrior, pages 0..2].
        let [worn, bottles, _] = if hero { Panels::inventory_lists(gui, w, id) } else { Default::default() };
        win.fill_list(gui, vfs, "inventory_LIST", &worn, None, None);
        // PANEL_bottles' `bottles_LIST`: one row per bottle kind with its
        // count [R r59: a health potion as `img_sell_potion_health`, `1`].
        win.fill_list(gui, vfs, "bottles_LIST", &bottles, None, None);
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
                        // 0x46dab0's `obj_text`: a hero's Level extender
                        // level (0x572060, index 0x46e960, 0x751910), else
                        // empty [O, REA 0x5da300 / 0x46dab0; R r87d: `3`
                        // for a level-3 mage].
                        let lvl = if x.has_class("hero") { x.fighter.level.level } else { 0 };
                        vars.push(("obj_text".into(), Value::Str(if lvl < 1 { String::new() } else { lvl.to_string() })));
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
        // 0x5da300 sets the card's +0x42 to `RPG module (0x47f810) && hero
        // (0x572060)` and fills rpg_ttx_LIST, rpg_atack_LIST and
        // rpg_defence_LIST only under it [O, REA]: other units get no rows.
        let rpg = e.fighter.rpg.as_ref().filter(|_| e.has_class("hero"));
        if let Some(r) = rpg {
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
            // The movement: the RPG module's base speed (+0x170) times the
            // multiplier its vfunc +0x18 gives, `<green>` above 1 and
            // `<red>` below (0x5da300 at the `IMG_TTX_speed` row, through
            // 0x752a10) [O, REA kai-decomp], two decimals: a fresh
            // hero_warrior's `3.00` [R run r61-14980, record_guitree.js on
            // the card's stats page], its walking speed (FootMover speed[0]
            // 3.0; that +0x170 is that copy is [I]).
            let m = r.base.movement * r.cache.movement;
            let walk = e.unit.as_ref().map_or(1.0, |u| u.motion.foot.speed[0]);
            let v = format!("{:.2}", walk * m);
            atk.push(row("IMG_TTX_speed", if m > 1.0 { format!("<green>{v}</green>") } else if m < 1.0 { format!("<red>{v}</red>") } else { v }, "Movement"));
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
        // taxer carries) [O: ev_4d35ba66]: the personal card and the tax
        // card.
        // Both sit under +0x42 too (0x5da300 up to 0x5dc615), the rows when
        // the unit has a Unit extender; the taxer's page is PANEL_taxing
        // (COUNTER_taxer_cap / COUNTER_building_cap, hud.rs) [O, REA; skin].
        let (own, tax) = if rpg.is_some() && e.def.unit_ext { (vec![row("ICON_COUNTER_GOLD", format!("{}", e.gold as i64), "PersonalMoney")], vec![row("ICON_COUNTER_GOLD", format!("{}", e.tax_gold as i64), "TaxMoney")]) } else { (Vec::new(), Vec::new()) };
        win.fill_list(gui, vfs, "owngold_LIST", &own, None, None);
        win.fill_list(gui, vfs, "taxgold_LIST", &tax, None, None);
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
    /// inventory item): neither the worn weapon and armour (they are in
    /// `inventory_LIST`) nor the bottles (`bottles_LIST`) [R r59: a warrior
    /// with sword, armour and a health potion has an empty backpack];
    /// what is left is artefacts, elixirs and enchants [I: none recorded].
    pub fn backpack_rows(gui: &Gui, w: &World, id: Id) -> Vec<ListItem> {
        let [_, _, arts] = Panels::inventory_lists(gui, w, id);
        arts
    }

    /// The selection panel's three inventory lists (0x5d7350 → 0x46e260,
    /// 0x46f2b0): `LIST_items` (the worn weapon and armour), `LIST_bottles`
    /// (bottles, one row per kind with its count) and `LIST_artefacts`
    /// (artefacts, elixirs, enchants). A weapon's or armour set's icon is
    /// its unit_decour `gui_name` (`img_bow0`, `img_leather0` for the
    /// hunter's starting kit) [O: data; R r58: `img_sword0`, `img_armor0`],
    /// else the shop's `IMG_SELL_*` by group and level; a bottle's is
    /// `img_sell_potion_health` [R r59] or `img_sell_potion_mana` [I].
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
                // An artefact's row is `sell_` (+ `mks_` when the owner's
                // kingdom's castle is `mks_castle`: 0x63f410 takes the first
                // building of that kingdom with the Building extender and
                // the `castle` class, 0x5721c0) + its name, an elixir's
                // `sell_elixir_` + its type name (vfunc +0x3c, taken as the
                // type [I]); the icon is `IMG_` + that (0x4f9b00), always
                // set [O, REA 0x64d280 / 0x64dae0; R r87d:
                // `IMG_sell_artefact_of_regeneration`].
                Item::Artefact { name, .. } => {
                    let mks = e.kingdom.is_some_and(|k| w.ents.values().filter(|b| b.kind == Kind::Building && b.kingdom == Some(k) && b.has_class("castle")).min_by_key(|b| b.id).is_some_and(|b| b.def.name.eq_ignore_ascii_case("mks_castle")));
                    let mks = if mks { "mks_" } else { "" };
                    arts.push(Panels::icon_row(format!("IMG_sell_{mks}{name}"), String::new(), format!("name{{#{name}_name}}")));
                }
                Item::Elixir { name, kind, .. } => {
                    let t = m2_game::items::ELIXIR_TYPES.get(*kind as usize).copied().unwrap_or_default();
                    arts.push(Panels::icon_row(format!("IMG_sell_elixir_{t}"), String::new(), format!("name{{#{name}_name}}")));
                }
                // An enchant's: `sell_` + its name (0x4f9150; the added
                // string is taken as the name +0x114 [I]), no `mks_`.
                Item::Enchant { name, .. } => {
                    arts.push(Panels::icon_row(format!("IMG_sell_{name}"), String::new(), format!("name{{#{name}_name}}")));
                }
                Item::Bottle { kind, .. } => {
                    let icon = if *kind == BottleKind::HealthPotion { "img_sell_potion_health" } else { "img_sell_potion_mana" };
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
    /// ActionManager that are not hidden (static data +0x5c, the action's
    /// `system` flag, 0x4a6590 [O]), each
    /// with the tag `action{<name>}` (0x5da300), its icon `IMG_<action>`
    /// [R r58: a fresh hero_warrior's `IMG_warrior_basic_attack`,
    /// `IMG_warrior_taunt`], else `BUT_<action>`. The port lists the actions
    /// that have such a texture [I].
    pub fn action_rows(gui: &Gui, w: &World, id: Id) -> Vec<ListItem> {
        let Some(e) = w.ents.get(&id) else { return Vec::new() };
        e.def
            .actions
            .iter()
            .enumerate()
            .filter(|(i, _)| e.fighter.active.get(*i).copied().unwrap_or(true))
            .filter_map(|(_, a)| Panels::first_texture(gui, &[format!("IMG_{}", a.name), format!("BUT_{}", a.name)]).map(|t| Panels::icon_row(t, String::new(), format!("action{{{}}}", a.name))))
            .collect()
    }

    /// The perks beside the portrait (`perk_LIST`, `perk{<name>}` tags,
    /// 0x5da300): `IMG_PERK_<name>` when the skin has it.
    pub fn perk_rows(gui: &Gui, w: &World, id: Id) -> Vec<ListItem> {
        let Some(e) = w.ents.get(&id) else { return Vec::new() };
        e.fighter.perks.list.iter().filter_map(|p| Panels::first_texture(gui, &[format!("IMG_PERK_{}", p.name)]).map(|t| Panels::icon_row(t, String::new(), format!("perk{{{}}}", p.name)))).collect()
    }

    /// The merchandise page (`merchandise_LIST`, 0x5da300 → 0x645a40 →
    /// 0x46dab0) [O, REA]: the inventions of the building's raw (0x479970:
    /// the invention table's entries whose `building` +0x20 is the raw)
    /// that IsInvented 0x644570 passes there, each with its icon
    /// ([`menu_icon`], 0x63d430 with the building), the tag `name{..}
    /// about{..}` and no text [R r59: a new market lists nothing].
    pub fn merchandise(menus: &m2_ui::dynamic::Menus, w: &World, id: Id) -> Vec<ListItem> {
        let Some(e) = w.ents.get(&id).filter(|e| e.kind == Kind::Building) else { return Vec::new() };
        let mut rows = Vec::new();
        for inv in w.invention_db.items.iter().filter(|i| i.building.eq_ignore_ascii_case(&e.def.name)) {
            if !w.invented_at(id, &inv.name) {
                continue;
            }
            let n = &inv.name;
            let icon = menu_icon(menus, &e.def.name, n);
            rows.push(Panels::icon_row(icon, String::new(), format!("name{{#{n}_name}} about{{#{n}_desc}}")));
        }
        rows
    }

    /// The tool tip under the cursor (HintWindow::OnMouseEnter 0x7ecfd0):
    /// the `HINT` window with the hovered component's hint, sized to the
    /// text (0x7ede10) and beside it (0x7edbe0).
    pub fn fill_hint(&mut self, win: &Window, gui: &mut Gui, vfs: &Vfs, size: (i32, i32)) {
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
        if let Some(label) = h.root.find("hint_text").cloned() {
            gui.font(vfs, &label.props.str("font"));
            let (w, ht) = m2_ui::hint::hint_size(gui, &label, &text, size.0);
            if w > 0 && ht > 0 {
                h.root.props.set("width", Value::Int(w));
                h.root.props.set("height", Value::Int(ht));
            }
        }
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

    /// The tool tip's size and place for the real game's hovers and hint
    /// computations (HintWindow 0x7ecfd0 → 0x7ee6a0) [R run 44072, 1280x725].
    #[test]
    fn install_hint_sizes_and_places_like_the_game() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let mut gui = Gui::load(&vfs).unwrap();
        let h = gui.window(&vfs, "HINT").unwrap();
        let label = h.root.find("hint_text").unwrap().clone();
        gui.font(&vfs, "minion_paragraph_c");
        gui.font(&vfs, "minion_med_caption_c");
        let size = |t: &str| m2_ui::hint::hint_size(&gui, &label, t, 1280);
        let got: Vec<(i32, i32)> = [
            "Change the game speed",
            "Pause the game",
            "Toggle hero index",
            "Quest Log",
            "<font face=\"minion_med_caption_c\" color=\"white\">Open a Window with Additional Information</font>",
            "A much longer tool tip text that has to wrap over more than one line because it is wider than a third of the screen width",
        ]
        .iter()
        .map(|t| size(t))
        .collect();
        assert_eq!(got, [(195, 23), (132, 23), (155, 23), (90, 23), (372, 23), (416, 61)]);
        // Placed beside the control: the speed counter (its rect starts
        // at 830) and the hero list's toggle, both left of it and below.
        let place = |x, y, w, h, s| m2_ui::hint::place_hint(Rect { x, y, w, h }, s, (1280, 725));
        assert_eq!(place(830, 6, 100, 30, (195, 23)), (635, 35));
        assert_eq!(place(1016, 6, 32, 32, (155, 23)), (861, 37));
    }

    /// What each card page shows: its title (win_title_text11), its
    /// information panel and the page buttons, for a hero and the castle
    /// [R run 44072: the real card driven page by page with 0x5d96f0].
    #[test]
    fn install_card_page_panels_match_the_game() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let gui = Gui::load(&vfs).unwrap();
        let vfs = std::sync::Arc::new(vfs);
        let mut w = World::load(vfs.clone(), "map/single_missions/single_01", 0.0, 1).unwrap();
        w.quant(crate::world::TICK_MS);
        let mut win = gui.window(&vfs, "GAME_WINDOW").unwrap();
        win.layout(1280, 725);
        let k = w.player.unwrap();
        let castle = w.ents.values().find(|e| e.has_class("castle") && e.kingdom == w.player).unwrap().id;
        let at = w.ents[&castle].pos;
        let hero = w.spawn_unit_at("hero_warrior", at, Some(k), None).unwrap();
        fn shown(c: &m2_ui::Component, name: &str) -> Option<bool> {
            if c.name == name {
                return Some(c.visible());
            }
            c.children.iter().find_map(|k| shown(k, name)).map(|v| v && c.visible())
        }
        let mut p = Panels::new();
        let mut seen = Vec::new();
        for (id, tab) in [(hero, Tab::Stats), (hero, Tab::Backpack), (hero, Tab::Actions), (hero, Tab::Text), (castle, Tab::Visitors), (castle, Tab::Tenants), (castle, Tab::Text)] {
            p.card = Some((id, tab));
            p.fill_card(&mut win, &gui, &vfs, &w);
            win.layout(1280, 725);
            let card = win.root.children.iter().find(|c| c.name == "ENTITY_CARD").unwrap();
            let title = gui.loc.resolve(&card.find("win_title_text11").unwrap().props.str("caption")).to_owned();
            let info: Vec<String> = card.find("PANEL_information").unwrap().children.iter().filter(|c| c.name.starts_with("PANEL_") && c.visible()).map(|c| c.name.clone()).collect();
            let buts: Vec<String> = ["BUT_bag", "BUT_stats", "BUT_text", "BUT_actions", "BUT_visitors", "BUT_tenants", "BUT_merchandise", "BUT_text7"]
                .iter()
                .filter(|n| shown(card, n) == Some(true))
                .map(|n| n.to_string())
                .collect();
            seen.push(format!("{tab:?} {title} {info:?} {buts:?}"));
        }
        let hero_buts = r#"["BUT_bag", "BUT_stats", "BUT_text", "BUT_actions"]"#;
        let castle_buts = r#"["BUT_visitors", "BUT_tenants", "BUT_text7"]"#;
        assert_eq!(
            seen,
            [
                format!("Stats Statistics [\"PANEL_stats\"] {hero_buts}"),
                format!("Backpack Inventory [\"PANEL_backpack\"] {hero_buts}"),
                format!("Actions Actions [\"PANEL_actions\"] {hero_buts}"),
                format!("Text Description [\"PANEL_about_text\"] {hero_buts}"),
                format!("Visitors <font face=\"minion_med_caption_c\" color=\"white\">Visitors</font> [\"PANEL_visitors\"] {castle_buts}"),
                format!("Tenants <font face=\"minion_med_caption_c\" color=\"white\">Residents</font> [\"PANEL_tenants\"] {castle_buts}"),
                format!("Text Description [\"PANEL_about_text\"] {castle_buts}"),
            ]
        );
    }

    /// A fresh warrior's card as run r58 recorded it (single_01, the
    /// warriors guild's recruit, record_guitree.js): `inventory_LIST` the
    /// worn sword and armour (`img_sword0`, `img_armor0`), `action_LIST`
    /// `IMG_warrior_basic_attack` and `IMG_warrior_taunt`, no perks; the
    /// guild sells nothing (its Goods page empty). The def's third,
    /// `warrior_antiknockback_buff`, is a micropayment store item the def
    /// reader drops (0x70d3d0, `combat::STORE_ACTIONS` [O]), so the list
    /// has the two only.
    #[test]
    fn install_hero_card_lists_match_run_58() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let gui = Gui::load(&vfs).unwrap();
        let vfs = std::sync::Arc::new(vfs);
        let mut w = World::load(vfs.clone(), "map/single_missions/single_01", 0.0, 1).unwrap();
        w.quant(crate::world::TICK_MS);
        let k = w.player.unwrap();
        let guild = w.ents.values().find(|e| e.def.name == "guild_warrior" && e.kingdom == Some(k)).unwrap().id;
        let at = w.ents[&guild].pos;
        let hero = w.spawn_unit_at("hero_warrior", at, Some(k), None).unwrap();
        let icons = |v: &[ListItem]| v.iter().map(|r| r.vars.iter().find(|(n, _)| n == "obj_icon").map(|(_, v)| format!("{v:?}")).unwrap_or_default()).collect::<Vec<_>>();
        assert_eq!(icons(&Panels::action_rows(&gui, &w, hero)), [r#"Str("IMG_warrior_basic_attack")"#, r#"Str("IMG_warrior_taunt")"#]);
        assert!(Panels::perk_rows(&gui, &w, hero).is_empty());
        assert!(Panels::merchandise(&m2_ui::dynamic::Menus::default(), &w, guild).is_empty());
        let mut win = gui.window(&vfs, "GAME_WINDOW").unwrap();
        win.layout(1280, 725);
        let mut p = Panels::new();
        p.card = Some((hero, Tab::Stats));
        p.fill_card(&mut win, &gui, &vfs, &w);
        let list = win.root.find("inventory_LIST").unwrap();
        let tex: Vec<String> = list.children.iter().filter(|c| c.name.starts_with("item")).filter_map(|c| c.find("obj_icon").map(|i| i.props.str("texture").to_string())).collect();
        assert_eq!(tex, ["img_sword0", "img_armor0"]);
    }

    /// Run r61-14980 (single_01, record_guitree.js on the card's stats
    /// page of a hero_warrior recruited at the start) [R]: `rpg_ttx_LIST`
    /// the four attributes (11, 3, 1, 18: its random block, which the port
    /// does not roll [U]); `rpg_atack_LIST`
    /// melee 6 and the movement `3.00`; `rpg_defence_LIST` `<green>20</green>`,
    /// `<green>10</green>` (its armour) and 0; the two gold rows 0.
    #[test]
    fn install_hero_stats_page_matches_run_61() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let gui = Gui::load(&vfs).unwrap();
        let vfs = std::sync::Arc::new(vfs);
        let mut w = World::load(vfs.clone(), "map/single_missions/single_01", 0.0, 1).unwrap();
        w.quant(crate::world::TICK_MS);
        let k = w.player.unwrap();
        let guild = w.ents.values().find(|e| e.def.name == "guild_warrior" && e.kingdom == Some(k)).unwrap().id;
        let at = w.ents[&guild].pos;
        let hero = w.spawn_unit_at("hero_warrior", at, Some(k), None).unwrap();
        let mut win = gui.window(&vfs, "GAME_WINDOW").unwrap();
        win.layout(1280, 725);
        Panels::fill_stats(&mut win, &gui, &vfs, &w, hero);
        let rows = |list: &str| -> Vec<(String, String)> {
            let l = win.root.find(list).unwrap();
            l.children.iter().filter(|c| c.name.starts_with("item") && c.visible()).map(|c| (c.find("ttx_stat_icon").map(|i| i.props.str("texture").to_string()).unwrap_or_default(), c.find("ttx_stat_text").map(|t| t.props.str("caption").to_string()).unwrap_or_default())).collect()
        };
        let (ttx, atk, def) = (rows("rpg_ttx_LIST"), rows("rpg_atack_LIST"), rows("rpg_defence_LIST"));
        let icons = |v: &[(String, String)]| v.iter().map(|r| r.0.clone()).collect::<Vec<_>>();
        assert_eq!(icons(&ttx), ["IMG_TTX_str", "IMG_TTX_agi", "IMG_TTX_int", "IMG_TTX_sta"]);
        assert_eq!(atk, [("IMG_TTX_attack_melee".to_owned(), "6".to_owned()), ("IMG_TTX_speed".to_owned(), "3.00".to_owned())]);
        assert_eq!(def, [("IMG_TTX_deffence_melee".to_owned(), "<green>20</green>".to_owned()), ("IMG_TTX_deffence_ranged".to_owned(), "<green>10</green>".to_owned()), ("IMG_TTX_deffence_magic".to_owned(), "0".to_owned())]);
    }

    /// The visible (parent/name, caption or `img:`texture) pairs under
    /// ENTITY_CARD, as tools' card.py prints them from a guitree dump.
    fn card_pairs(win: &Window) -> Vec<(String, String)> {
        fn walk(c: &m2_ui::Component, parent: &str, out: &mut Vec<(String, String)>) {
            if !c.visible() {
                return;
            }
            let cap = c.props.str("caption").to_string();
            let tex = c.props.str("texture").to_string();
            if !cap.is_empty() {
                out.push((format!("{parent}/{}", c.name), cap));
            } else if !tex.is_empty() {
                out.push((format!("{parent}/{}", c.name), format!("img:{tex}")));
            }
            for k in &c.children {
                walk(k, &c.name, out);
            }
        }
        let mut out = Vec::new();
        if let Some(card) = win.root.children.iter().find(|c| c.name == "ENTITY_CARD") {
            walk(card, "", &mut out);
        }
        out
    }

    /// The cards run r61-14980 recorded (single_01 at the start,
    /// record_guitree.js, compared as tools' card.py prints them) [R]: the
    /// castle, peasant_house1 and guild_warrior open on the visitors page
    /// with name, portrait, health, the level row (`1` and `Level`; none
    /// for the peasant house, its ui_modes `b_level` 0) and their page
    /// buttons, the guild's with BUT_merchandise; a recruited hero_warrior
    /// on the stats page with `Warrior` under the level. Neither the laurel
    /// nor the leader mark shows. Left out: the visitors (who is inside
    /// then), the hero's name and health (rolled).
    #[test]
    fn install_card_contents_match_run_61() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let gui = Gui::load(&vfs).unwrap();
        let vfs = std::sync::Arc::new(vfs);
        let mut w = World::load(vfs.clone(), "map/single_missions/single_01", 0.0, 1).unwrap();
        w.quant(crate::world::TICK_MS);
        let k = w.player.unwrap();
        let mut win = gui.window(&vfs, "GAME_WINDOW").unwrap();
        win.layout(1280, 725);
        let mut p = Panels::new();
        let find = |w: &World, raw: &str| w.ents.values().find(|e| e.def.name == raw && e.kingdom == Some(k)).map(|e| e.id).unwrap();
        let guild = find(&w, "guild_warrior");
        let at = w.ents[&guild].pos;
        let hero = w.spawn_unit_at("hero_warrior", at, Some(k), None).unwrap();
        let skip = ["M2_SLOT40", "M2_PROGBAR", "BG_GRAD", "M2_FR_", "M2_BG1", "M2_CAPTION", "M2_DIVIDER", "CLOSEBUTTON", "FRAME_TARGET"];
        let mut dump = |id: Id| -> Vec<String> {
            p.open_card(&w, id);
            p.fill_card(&mut win, &gui, &vfs, &w);
            win.layout(1280, 725);
            card_pairs(&win).into_iter().filter(|x| !skip.iter().any(|t| x.1.contains(t)) && x.0 != "panel_icon/obj_icon" && !x.0.starts_with("PANEL_ttx_container")).map(|(a, b)| format!("{a}={b}")).collect()
        };
        let name = |t: &str| format!(r#"PANEL_name/sel_obj_name2=<font face="minion_med_caption_c" color = "style_header_colour">{t}</font>"#);
        let level = [r#"obj_lvl_prog5/obj_lvl_text6=1"#.to_owned(), r#"PANEL_level/sel_obj_type7=<font face="minion_med_caption_c">Level</font>"#.to_owned()];
        let buts = |merch: bool| {
            let mut v = vec!["PANEL_building/BUT_visitors=img:BUT_CARD_VISITORS_N".to_owned(), "PANEL_building/BUT_tenants=img:BUT_CARD_TENANTS_N".to_owned()];
            if merch {
                v.push("PANEL_building/BUT_merchandise=img:BUT_CARD_MERCHANDIZE_N".to_owned());
            }
            v.push("PANEL_building/BUT_text7=img:BUT_CARD_TEXTINFO_N".to_owned());
            v.push(r#"win_title_bg9/win_title_text11=<font face="minion_med_caption_c" color="white">Visitors</font>"#.to_owned());
            v
        };
        for (raw, title, hp, lvl, merch) in [("castle", "Royal Palace", "1500/1500", true, false), ("peasant_house1", "Peasant House", "350/350", false, false), ("guild_warrior", "Warriors Guild", "800/800", true, true)] {
            let mut want = vec![name(title), format!("PANEL_img/building_portrait_img=img:IMG_{raw}"), format!("obj_hp_prog1/obj_hp_text2={hp}")];
            if lvl {
                want.extend(level.iter().cloned());
            }
            want.extend(buts(merch));
            assert_eq!(dump(find(&w, raw)), want, "{raw}");
        }
        let got = dump(hero);
        assert_eq!(p.card, Some((hero, Tab::Stats)));
        assert_eq!(got[1], "PANEL1/portrait_img=img:CARD_hero_warrior");
        let want = [
            "obj_lvl_prog5/obj_lvl_text6=1",
            r#"PANEL_level/sel_obj_type7=<font face="minion_med_caption_c" color = "style_header_colour">Warrior</font>"#,
            "PANEL_inventory8/BUT_bag=img:BUT_CARD_BACKPACK_N",
            "PANEL_inventory8/BUT_stats=img:BUT_CARD_STATS_N",
            "PANEL_hpbottle/PANEL_hpbottle_pic=img:PHR_POTION",
            "PANEL_hpbottle/hpbottle_img_dark=img:M2_RADIALGRAD",
            "PANEL_mpbottle/PANEL_mpbottle_pic=img:PHR_POTION",
            "PANEL_mpbottle/mpbottle_img_dark=img:M2_RADIALGRAD",
            "PANEL_bottles/BUT_text=img:BUT_CARD_TEXTINFO_N",
            "PANEL_bottles/BUT_actions=img:BUT_CARD_ACTIONS_N",
            "row_bgs/row_bg1=img:M2_ROWBG",
            "row_bgs/row_bg2=img:M2_ROWBG",
            "row_bgs/row_bg3=img:M2_ROWBG",
            "row_bgs/row_bg4=img:M2_ROWBG",
            "win_title_bg9/win_title_text11=Statistics",
        ];
        assert_eq!(got[3..], want[..], "hero");
        assert!(got[0].starts_with(r#"PANEL_name/sel_obj_name2=<font face="minion_med_caption_c" color = "hname">"#));
    }

    /// The Wizards Guild's card as run r87c-28856 recorded it (single_01,
    /// a guild_mage built with exec.js `buildat`, three mages recruited,
    /// `selbld` + `cardopen`, then `cardpage` 0, 3, 5, 6, 7 under
    /// record_guitree.js) [R]: it opens on Visitors with the name, the
    /// portrait, `500/500`, level `1` and the buttons visitors, tenants,
    /// merchandise and text; its pages are 0, 3, 5, 6, 7 (no Actions page,
    /// where the warriors' guild of r58 has one: its ActionManager is
    /// empty); the Inventory, Visitors and Goods lists hold no visible row.
    #[test]
    fn install_mage_guild_card_matches_run_87c() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let gui = Gui::load(&vfs).unwrap();
        let vfs = std::sync::Arc::new(vfs);
        let mut w = World::load(vfs.clone(), "map/single_missions/single_01", 0.0, 1).unwrap();
        w.quant(crate::world::TICK_MS);
        let k = w.player.unwrap();
        let guild = w.ents.values().find(|e| e.alive && e.def.name.eq_ignore_ascii_case("guild_mage")).map(|e| e.id).unwrap();
        w.ents.get_mut(&guild).unwrap().kingdom = Some(k);
        for e in w.ents.values_mut() {
            if e.inside == Some(guild) {
                e.inside = None;
            }
        }
        let mut win = gui.window(&vfs, "GAME_WINDOW").unwrap();
        win.layout(1280, 725);
        let mut p = Panels::new();
        p.open_card(&w, guild);
        assert_eq!(p.card, Some((guild, Tab::Visitors)));
        p.fill_card(&mut win, &gui, &vfs, &w);
        win.layout(1280, 725);
        let skip = ["M2_SLOT40", "M2_PROGBAR", "BG_GRAD", "M2_FR_", "M2_BG1", "M2_CAPTION", "M2_DIVIDER", "CLOSEBUTTON", "FRAME_TARGET"];
        let got: Vec<String> = card_pairs(&win).into_iter().filter(|x| !skip.iter().any(|t| x.1.contains(t)) && x.0 != "panel_icon/obj_icon").map(|(a, b)| format!("{a}={b}")).collect();
        let want = [
            r#"PANEL_name/sel_obj_name2=<font face="minion_med_caption_c" color = "style_header_colour">Wizards Guild</font>"#,
            "PANEL_img/building_portrait_img=img:IMG_guild_mage",
            "obj_hp_prog1/obj_hp_text2=500/500",
            "obj_lvl_prog5/obj_lvl_text6=1",
            r#"PANEL_level/sel_obj_type7=<font face="minion_med_caption_c">Level</font>"#,
            "PANEL_building/BUT_visitors=img:BUT_CARD_VISITORS_N",
            "PANEL_building/BUT_tenants=img:BUT_CARD_TENANTS_N",
            "PANEL_building/BUT_merchandise=img:BUT_CARD_MERCHANDIZE_N",
            "PANEL_building/BUT_text7=img:BUT_CARD_TEXTINFO_N",
            r#"win_title_bg9/win_title_text11=<font face="minion_med_caption_c" color="white">Visitors</font>"#,
        ];
        assert_eq!(got, want);
        let rows = |win: &Window, list: &str| win.root.find(list).map(|l| l.children.iter().filter(|c| c.name.starts_with("item") && c.visible()).count()).unwrap_or(0);
        for (tab, list) in [(Tab::Backpack, "backpack_LIST"), (Tab::Visitors, "visitors_LIST"), (Tab::Merchandise, "merchandise_LIST")] {
            p.card = Some((guild, tab));
            p.fill_card(&mut win, &gui, &vfs, &w);
            win.layout(1280, 725);
            assert_eq!(rows(&win, list), 0, "{list}");
        }
        assert!(Panels::action_rows(&gui, &w, guild).is_empty());
    }

    /// The two mages' cards r87d and r87e recorded [R]: a level-3 hero_mage
    /// with 13/6/18/8 (str/agi/int/sta) showed `84/84` and mana `180/180`,
    /// the level-19 super_mage with 7/7/10/6 `303/303` and `555/555`. With
    /// the port's base block and the random block set to the recorded
    /// totals (each within the roll's -5..5, 0x66c840), Health 0x66ca40 and
    /// Mana 0x66cac0 give those maxima, written rounded up (0x5bbae0,
    /// 0x5bbc50). The rolls themselves sit at draw positions the runs did
    /// not record.
    #[test]
    fn install_mage_cards_health_and_mana_match_r87d_r87e() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let gui = Gui::load(&vfs).unwrap();
        let vfs = std::sync::Arc::new(vfs);
        let mut w = World::load(vfs.clone(), "map/single_missions/single_01", 0.0, 1).unwrap();
        w.quant(crate::world::TICK_MS);
        let k = w.player.unwrap();
        let at = w.ents[&w.player_castle().unwrap()].pos;
        let mut win = gui.window(&vfs, "GAME_WINDOW").unwrap();
        win.layout(1280, 725);
        for (lvl, stats, hp, mana) in [(3u32, [13.0f32, 6.0, 18.0, 8.0], "84/84", "180/180"), (19, [7.0, 7.0, 10.0, 6.0], "303/303", "555/555")] {
            let hero = w.spawn_unit_at("hero_mage", at, Some(k), None).unwrap();
            w.set_level(hero, lvl as i64);
            {
                let e = w.ents.get_mut(&hero).unwrap();
                let r = e.fighter.rpg.as_mut().unwrap();
                for i in 0..4 {
                    let d = stats[i] - r.base.stat[i];
                    assert!((-5.0..=5.0).contains(&d), "level {lvl} stat {i}: base {} vs {}", r.base.stat[i], stats[i]);
                    r.rnd.stat[i] = d;
                }
                let (mh, mm) = (r.max_health(), r.max_mana());
                e.hp = mh;
                e.max_hp = mh;
                e.fighter.mana = mm;
                e.fighter.max_mana = mm;
            }
            let mut p = Panels::new();
            p.card = Some((hero, Tab::Stats));
            p.fill_card(&mut win, &gui, &vfs, &w);
            let cap = |n: &str| win.root.find(n).map(|c| c.props.str("caption").to_string()).unwrap_or_default();
            assert_eq!((cap("obj_lvl_text6"), cap("obj_hp_text2"), cap("obj_mana_text4")), (lvl.to_string(), hp.to_owned(), mana.to_owned()), "level {lvl}");
        }
    }

    /// A guild's Residents and Visitors rows (0x5da300 → 0x46dab0: icon,
    /// tag, `obj_text`): `obj_text` is a hero's Level extender level
    /// (0x572060, index 0x46e960, written by 0x751910), else empty [O, REA];
    /// [R r87d-27788] the Wizards Guild's Residents page showed
    /// `IMG_hero_mage` with `3` while a level-3 hero_mage lived.
    #[test]
    fn install_guild_resident_rows_show_the_level() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let gui = Gui::load(&vfs).unwrap();
        let vfs = std::sync::Arc::new(vfs);
        let mut w = World::load(vfs.clone(), "map/single_missions/single_01", 0.0, 1).unwrap();
        w.quant(crate::world::TICK_MS);
        let k = w.player.unwrap();
        let guild = w.ents.values().find(|e| e.alive && e.def.name.eq_ignore_ascii_case("guild_mage")).map(|e| e.id).unwrap();
        w.ents.get_mut(&guild).unwrap().kingdom = Some(k);
        let at = w.ents[&guild].pos;
        let hero = w.spawn_unit_at("hero_mage", at, Some(k), None).unwrap();
        w.set_level(hero, 3);
        assert_eq!(w.ents[&hero].fighter.level.level, 3);
        for e in w.ents.values_mut() {
            if e.home == Some(guild) {
                e.home = None;
            }
        }
        w.ents.get_mut(&hero).unwrap().home = Some(guild);
        let mut win = gui.window(&vfs, "GAME_WINDOW").unwrap();
        win.layout(1280, 725);
        let mut p = Panels::new();
        p.card = Some((guild, Tab::Tenants));
        p.fill_card(&mut win, &gui, &vfs, &w);
        let l = win.root.find("tenants_LIST").unwrap();
        let rows: Vec<(String, String)> = l.children.iter().filter(|c| c.name.starts_with("item") && c.visible()).map(|c| (c.find("obj_icon").map(|i| i.props.str("texture").to_string()).unwrap_or_default(), c.find("obj_text").map(|i| i.props.str("caption").to_string()).unwrap_or_default())).collect();
        assert_eq!(rows, [("IMG_hero_mage".to_owned(), "3".to_owned())]);
    }

    /// Run r59 (single_01, record_guitree.js, record_actmgr.js): with a
    /// health potion the warrior's card shows it in `bottles_LIST` as
    /// `img_sell_potion_health` with the count `1`, and the backpack page
    /// stays empty; a new market's goods page (BUT_merchandise shown) has
    /// no rows, as nothing is invented there.
    #[test]
    fn install_hero_bottles_and_market_goods_match_run_59() {
        use m2_game::items::{BottleKind, Item};
        let Some(vfs) = m2_game::install::vfs() else { return };
        let gui = Gui::load(&vfs).unwrap();
        let vfs = std::sync::Arc::new(vfs);
        let mut w = World::load(vfs.clone(), "map/single_missions/single_01", 0.0, 1).unwrap();
        w.quant(crate::world::TICK_MS);
        let k = w.player.unwrap();
        let castle = w.player_castle().unwrap();
        let at = w.ents[&castle].pos;
        let hero = w.spawn_unit_at("hero_warrior", at, Some(k), None).unwrap();
        let b = w.defs.bottles.list.iter().find(|b| b.kind == BottleKind::HealthPotion).unwrap().clone();
        w.give_item(hero, Item::Bottle { kind: b.kind, name: b.name.clone(), effect: b.effect, cost: b.cost });
        assert!(Panels::backpack_rows(&gui, &w, hero).is_empty());
        let mut win = gui.window(&vfs, "GAME_WINDOW").unwrap();
        win.layout(1280, 725);
        let mut p = Panels::new();
        let rows = |win: &m2_ui::Window, list: &str| -> Vec<(String, String)> {
            let l = win.root.find(list).unwrap();
            l.children.iter().filter(|c| c.name.starts_with("item")).map(|c| (c.find("obj_icon").map(|i| i.props.str("texture").to_string()).unwrap_or_default(), c.find("obj_text").map(|i| i.props.str("caption").to_string()).unwrap_or_default())).collect()
        };
        p.card = Some((hero, Tab::Backpack));
        p.fill_card(&mut win, &gui, &vfs, &w);
        assert_eq!(rows(&win, "bottles_LIST"), [("img_sell_potion_health".to_owned(), "1".to_owned())]);
        assert!(rows(&win, "backpack_LIST").is_empty());
        let market = w.spawn_building_at("market", m2_sim::loco::V2::new(at.x + 20.0, at.y + 10.0), m2_sim::loco::V2::new(0.0, 1.0), Some(k)).unwrap();
        assert!(Panels::merchandise(&m2_ui::dynamic::Menus::default(), &w, market).is_empty());
        p.card = Some((market, Tab::Merchandise));
        p.fill_card(&mut win, &gui, &vfs, &w);
        assert!(win.root.find("BUT_merchandise").unwrap().visible());
        assert!(rows(&win, "merchandise_LIST").is_empty());
        // The default page is the first flagged one of 5..7 (0x5dd790):
        // the market, nobody inside, on visitors [R r59]; the castle,
        // `b_merchandise` 0, on visitors too [R run 44072].
        p.modes = Some(crate::bpanels::UiModes::load(&vfs));
        assert!(!w.ents.values().any(|u| u.inside == Some(market)));
        for b in [market, castle] {
            p.card = None;
            p.open_card(&w, b);
            assert_eq!(p.card, Some((b, Tab::Visitors)), "{}", w.ents[&b].def.name);
        }
        assert!(!p.modes.as_ref().unwrap().of(&w.ents[&castle].def.name).merchandise);
        // An invention done there gives a row with the menu's icon
        // (0x63d430), no text.
        let menus = m2_ui::dynamic::Menus::load(&vfs);
        let inv = w.invention_db.items.iter().find(|i| i.building.eq_ignore_ascii_case("market")).expect("a market invention").name.clone();
        w.invent_at(market, &inv);
        let m = Panels::merchandise(&menus, &w, market);
        assert_eq!(m.len(), 1);
        let var = |r: &ListItem, k: &str| r.vars.iter().find(|v| v.0 == k).map(|v| v.1.clone());
        assert_eq!(var(&m[0], "obj_icon"), Some(Value::Str(menu_icon(&menus, "market", &inv))));
        assert_eq!(var(&m[0], "obj_text"), Some(Value::Str(String::new())));
        // [R run r62-23120, record_guitree.js "card-market4"]: a market
        // that researched sell_artefact_of_regeneration shows one goods row
        // `IMG_SELL_ARTEFACT_OF_REGENERATION` on its Goods page.
        let market2 = w.spawn_building_at("market", m2_sim::loco::V2::new(at.x - 20.0, at.y + 10.0), m2_sim::loco::V2::new(0.0, 1.0), Some(k)).unwrap();
        w.invent_at(market2, "sell_artefact_of_regeneration");
        p.menus = std::sync::Arc::new(menus);
        p.card = Some((market2, Tab::Merchandise));
        p.fill_card(&mut win, &gui, &vfs, &w);
        assert_eq!(rows(&win, "merchandise_LIST"), [("IMG_SELL_ARTEFACT_OF_REGENERATION".to_owned(), String::new())]);
        // [R run r64-25732, record_guitree.js "card6"]: a market that
        // invented "mana potion" shows one Goods row `IMG_SELL_POTION_MANA`
        // with no text (pages 0, 3, 5, 6).
        let market3 = w.spawn_building_at("market", m2_sim::loco::V2::new(at.x + 20.0, at.y - 10.0), m2_sim::loco::V2::new(0.0, 1.0), Some(k)).unwrap();
        w.invent_at(market3, "mana potion");
        p.card = Some((market3, Tab::Merchandise));
        p.fill_card(&mut win, &gui, &vfs, &w);
        assert_eq!(rows(&win, "merchandise_LIST"), [("IMG_SELL_POTION_MANA".to_owned(), String::new())]);
        // [R run r70-18224, record_guitree.js "card-merch"]: single_01's
        // own warriors' guild after magic_call_to_arms, page 6 (Goods,
        // pages 11010111): one row `IMG_ORDER_CALL_TO_ARMS` over the eight
        // empty slots.
        let guild = w.ents.values().find(|e| e.alive && e.def.name.eq_ignore_ascii_case("guild_warrior")).map(|e| e.id).expect("single_01's warriors' guild");
        w.ents.get_mut(&guild).unwrap().kingdom = Some(k);
        w.invent_at(guild, "magic_call_to_arms");
        p.card = Some((guild, Tab::Merchandise));
        p.fill_card(&mut win, &gui, &vfs, &w);
        assert_eq!(rows(&win, "merchandise_LIST"), [("IMG_ORDER_CALL_TO_ARMS".to_owned(), String::new())]);
        assert_eq!(win.root.find("merchandise_bg_LIST").unwrap().children.iter().filter(|c| c.name.starts_with("item")).count(), 8);
    }

    /// The planned run's hero card (single_01's super_mage, given gold to
    /// buy at a market with "mana potion" and sell_artefact_of_regeneration
    /// done): a mana potion in PANEL_bottles' `bottles_LIST` and the
    /// artefact in PANEL_backpack's `backpack_LIST`, the port's rows.
    /// [R run r68a-44432] (record_guitree.js, card open on page 3): the
    /// super_mage, who bought five mana potions, showed one `bottles_LIST`
    /// row `img_sell_potion_mana` with the count `5`, the port's form; the
    /// backpack row stays [I]: the artefacts went to a hunter and another
    /// mage, whose cards the run did not open.
    #[test]
    fn install_hero_card_mana_bottle_and_artefact_rows() {
        use m2_game::items::{BottleKind, Item};
        let Some(vfs) = m2_game::install::vfs() else { return };
        let gui = Gui::load(&vfs).unwrap();
        let vfs = std::sync::Arc::new(vfs);
        let mut w = World::load(vfs.clone(), "map/single_missions/single_01", 0.0, 1).unwrap();
        w.quant(crate::world::TICK_MS);
        let k = w.player.unwrap();
        let at = w.ents[&w.player_castle().unwrap()].pos;
        let hero = w.spawn_unit_at("hero_mage", at, Some(k), None).unwrap();
        let b = w.defs.bottles.list.iter().find(|b| b.kind == BottleKind::ManaPotion).unwrap().clone();
        for _ in 0..5 {
            w.give_item(hero, Item::Bottle { kind: b.kind, name: b.name.clone(), effect: b.effect, cost: b.cost });
        }
        let perk = w.defs.perk_items.artefacts.iter().find(|(n, _)| n == "artefact_of_regeneration").map(|(_, p)| p.clone()).expect("the artefact's perk");
        w.give_item(hero, Item::Artefact { name: "artefact_of_regeneration".into(), perk });
        let mut win = gui.window(&vfs, "GAME_WINDOW").unwrap();
        win.layout(1280, 725);
        let mut p = Panels::new();
        let rows = |win: &m2_ui::Window, list: &str| -> Vec<(String, String)> {
            let l = win.root.find(list).unwrap();
            l.children.iter().filter(|c| c.name.starts_with("item")).map(|c| (c.find("obj_icon").map(|i| i.props.str("texture").to_string()).unwrap_or_default(), c.find("obj_text").map(|i| i.props.str("caption").to_string()).unwrap_or_default())).collect()
        };
        p.card = Some((hero, Tab::Backpack));
        p.fill_card(&mut win, &gui, &vfs, &w);
        let (bottles, backpack) = (rows(&win, "bottles_LIST"), rows(&win, "backpack_LIST"));
        eprintln!("bottles {bottles:?} backpack {backpack:?}");
        assert_eq!(bottles, [("img_sell_potion_mana".to_owned(), "5".to_owned())]);
        assert_eq!(backpack, [("IMG_sell_artefact_of_regeneration".to_owned(), String::new())]);
        // An elixir: `IMG_sell_elixir_<type>` (0x64dae0 → 0x4f9b00) [O].
        let el = w.defs.perk_items.elixirs.iter().find(|e| m2_game::items::ELIXIR_TYPES[e.1 as usize] == "strength").cloned().expect("a strength elixir");
        w.give_item(hero, Item::Elixir { name: el.0, kind: el.1, perk: el.2 });
        p.fill_card(&mut win, &gui, &vfs, &w);
        assert_eq!(rows(&win, "backpack_LIST")[1].0, "IMG_sell_elixir_strength");
        // An enchant: `IMG_sell_<name>` (0x4f9150 → 0x4f9b00) [O].
        let en = w.defs.perk_items.enchants.first().cloned().expect("an enchant");
        w.give_item(hero, Item::Enchant { name: en.0.clone(), kind: en.1, perk: en.2 });
        p.fill_card(&mut win, &gui, &vfs, &w);
        assert!(rows(&win, "backpack_LIST").iter().any(|r| r.0 == format!("IMG_sell_{}", en.0)), "{:?}", rows(&win, "backpack_LIST"));
        // With `mks_castle` as the kingdom's castle, an artefact's icon
        // takes `mks_` (0x63f410) [O]; elixirs and enchants do not.
        let castle = w.player_castle().unwrap();
        let v = w.vfs.clone();
        let d = w.defs.get(&v, "mks_castle").expect("the exp3 castle def");
        w.ents.get_mut(&castle).unwrap().def = d;
        p.fill_card(&mut win, &gui, &vfs, &w);
        let r = rows(&win, "backpack_LIST");
        assert_eq!(r[0].0, "IMG_sell_mks_artefact_of_regeneration");
        assert_eq!(r[1].0, "IMG_sell_elixir_strength");
        assert!(r.iter().any(|x| x.0 == format!("IMG_sell_{}", en.0)));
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

    /// The new-quest row of 13_giant_ogre [R run r15-42292, campaign map,
    /// record_bldrows.js on the row base ctor 0x5cbd00]: text
    /// `#ui_Log_newquest<block>Eliminate the Threat</block>` (the quest's
    /// title), image `icon_quest_status_active` (units are looked up
    /// without case), advisor `#NewQuest_Adviser_text1`; the event is
    /// 0x6ad19e from the quest step 0x669310 [O, REA].
    #[test]
    fn install_quest_row_matches_run_15() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let gui = Gui::load(&vfs).unwrap();
        let vfs = std::sync::Arc::new(vfs);
        let mut w = World::load(vfs.clone(), "map/campaign_01/13_giant_ogre", 0.0, 1).unwrap();
        let mut p = Panels::new();
        for _ in 0..40 {
            w.quant(crate::world::TICK_MS);
            for ev in std::mem::take(&mut w.events) {
                if matches!(ev, Event::Quest { .. }) {
                    p.log_event(&gui, &w, &ev);
                }
            }
        }
        let rows: Vec<(String, Option<String>)> = p.log.iter().map(|e| (e.text.clone(), e.image.clone())).collect();
        let want = format!("{}<block>Eliminate the Threat</block>", gui.loc.resolve("#ui_Log_newquest"));
        assert_eq!(rows, [(want, Some("ICON_QUEST_STATUS_ACTIVE".to_string()))]);
        // Its advisor line is spoken (0x5cf8b0 -> 0x49cfa0) [O], a voice
        // file of the install.
        assert_eq!(p.voices, ["#NewQuest_Adviser_text1"]);
        assert!(vfs.exists("music/voice/#NewQuest_Adviser_text1.mp3"));
    }

    /// A quest finished by the script [R run r16-27144, 23_nervous_dragon
    /// from the campaign map, record_bldrows.js `logrow` on 0x5cbd00]:
    /// find_witch ("Consult with the Witch") launches when the dragon
    /// reaches the castle (34.5 s there); one warrior put in zone
    /// around_witch wins it and launches minotaur_village in the same
    /// tick, the new row (`Destroy the Minotaurs' Lairs`) before the
    /// complete row (`#ui_Log_questcomp<block>Consult with the
    /// Witch</block>`, `icon_quest_status_complete`,
    /// `#QuestComp_Adviser_text1`).
    #[test]
    fn install_quest_complete_row_matches_run_16() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let gui = Gui::load(&vfs).unwrap();
        let vfs = std::sync::Arc::new(vfs);
        let mut w = World::load(vfs.clone(), "map/campaign_01/23_nervous_dragon", 0.0, 1).unwrap();
        let k = w.player;
        let mut p = Panels::new();
        let mut spawned = false;
        for _ in 0..30_000 {
            w.quant(crate::world::TICK_MS);
            for ev in std::mem::take(&mut w.events) {
                if let Event::Quest { name, state: None, .. } = &ev {
                    if name == "find_witch" && !spawned {
                        let z = w.zones["around_witch"].center;
                        w.spawn_unit_at("hero_warrior", m2_sim::loco::V2::new(z.x, z.y), k, None).unwrap();
                        spawned = true;
                    }
                }
                if matches!(ev, Event::Quest { .. }) {
                    p.log_event(&gui, &w, &ev);
                }
            }
            if p.log.iter().any(|e| e.text.contains(gui.loc.resolve("#ui_Log_questcomp"))) {
                break;
            }
        }
        assert!(spawned, "find_witch never launched");
        let rows: Vec<(String, Option<String>)> = p.log.iter().map(|e| (e.text.clone(), e.image.clone())).collect();
        let n = rows.len();
        assert!(n >= 2, "{rows:?}");
        assert_eq!(
            rows[n - 2..],
            [
                (format!("{}<block>Destroy the Minotaurs' Lairs</block>", gui.loc.resolve("#ui_Log_newquest")), Some("ICON_QUEST_STATUS_ACTIVE".to_string())),
                (format!("{}<block>Consult with the Witch</block>", gui.loc.resolve("#ui_Log_questcomp")), Some("ICON_QUEST_STATUS_COMPLETE".to_string())),
            ]
        );
        assert_eq!(p.voices[p.voices.len() - 2..], ["#NewQuest_Adviser_text1", "#QuestComp_Adviser_text1"]);
    }

    /// The castle's upgrade row as the open event log shows it [R run
    /// r81-35676, single_01, record_guitree.js on GAME_WINDOW at 3840x2160
    /// within the row's 15 s]: one row, item0 (0,1505,54,54), the
    /// `event_image` IMG_castle (2,1507,54,54), `event_text` (60,1509,500,46)
    /// with the caption below.
    #[test]
    fn install_event_log_row_matches_run_81() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let gui = Gui::load(&vfs).unwrap();
        let vfs = std::sync::Arc::new(vfs);
        let mut w = World::load(vfs.clone(), "map/single_missions/single_01", 0.0, 1).unwrap();
        w.quant(crate::world::TICK_MS);
        let castle = w.ents.values().find(|e| e.has_class("castle") && e.kingdom == w.player).unwrap().id;
        w.ents.get_mut(&castle).unwrap().upgrade = Some(1);
        let mut p = Panels::new();
        p.log_event(&gui, &w, &Event::Built(castle));
        let mut win = gui.window(&vfs, "GAME_WINDOW").unwrap();
        win.layout(3840, 2160);
        p.fill_log(&mut win, &gui, &vfs, w.now());
        win.layout(3840, 2160);
        let list = win.root.find("EVENT_LOG_LIST").unwrap();
        let items: Vec<&m2_ui::Component> = list.children.iter().filter(|c| c.name.starts_with("item") && c.visible()).collect();
        assert_eq!(items.len(), 1);
        let caption = "<font face=\"minion_med_caption_c\">Building upgraded:</font><block> <font face=\"minion_med_caption_c\" color = \"style_header_colour\">Royal Palace</font> <font face=\"minion_med_caption_c\">Level</font> <font face=\"minion_med_caption_c\">2</font></block>";
        let text = items[0].find("event_text").unwrap();
        assert_eq!(text.props.str("caption"), caption);
        assert_eq!(items[0].find("event_image").unwrap().props.str("texture").to_ascii_uppercase(), "IMG_CASTLE");
        let r = |c: &m2_ui::Component| (c.client.x, c.client.y, c.client.w, c.client.h);
        assert_eq!(r(items[0]), (0, 1505, 54, 54));
        assert_eq!(r(text), (60, 1509, 500, 46));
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
        // The real row's text [R run 17976, record_guitree.js on `event_text`].
        assert_eq!(p.log.iter().find(|e| e.key == "castle").unwrap().text, "<font face=\"minion_med_caption_c\">Your palace is under attack!</font>");
        assert!(p.log.len() > n || p.log.len() == LOG_MAX);
        p.log_event(&gui, &w, &Event::TreasuryLow { castle, advisor: "#MoreTaxes_Adviser_ask" });
        assert!(p.log.iter().any(|e| e.key == "treasure" && e.target == Some(castle)));
        assert_eq!(p.voices.last().map(String::as_str), Some("#MoreTaxes_Adviser_ask"));
        // A hero's backpack and actions pages have the shop's icons.
        let k = w.player.unwrap();
        let at = w.ents[&castle].pos;
        let hero = w.spawn_unit_at("hero_warrior", at, Some(k), None).unwrap();
        // Change fraction (0x6ad0c3): a hero joins, a building joins; the
        // lord's row (0x6ad13f) replaces the hero's.
        for key in ["#ui_Log_herojoin", "#ui_Log_buildingjoin", "#ui_Log_lord"] {
            assert!(gui.loc.get(key).is_some(), "{key}");
        }
        // Build rows [R run 12]: a guild's name after a space, a tavern's
        // personal name before one.
        let guild = w.spawn_building_at("guild_warrior", m2_sim::loco::V2::new(at.x + 20.0, at.y), m2_sim::loco::V2::new(1.0, 0.0), Some(k)).unwrap();
        p.log_event(&gui, &w, &Event::Built(guild));
        assert_eq!(p.log.last().unwrap().text, format!("{}<block> {}</block>", gui.loc.resolve("#ui_Log_build"), gui.loc.resolve("#guild_warrior_name")));
        let tavern = w.spawn_building_at("tavern", m2_sim::loco::V2::new(at.x - 20.0, at.y), m2_sim::loco::V2::new(1.0, 0.0), Some(k)).unwrap();
        p.log_event(&gui, &w, &Event::Built(tavern));
        let pub_name = w.heroes.names.get(&tavern).cloned().expect("a tavern has a personal name");
        assert!(pub_name.starts_with("<font face=\"minion_med_caption_c\" color = \"hname\">"), "{pub_name}");
        let ty = gui.loc.get("#tavern_name").unwrap_or("");
        assert_eq!(p.log.last().unwrap().text, format!("{}<block>{pub_name} {ty}</block>", gui.loc.resolve("#ui_Log_build")));
        // Upgrade rows [R run r14-47288]: `#ui_Log_upgrade<block> #smithy_name
        // #uiLevel <font …>2</font></block>`, a tavern's with its personal
        // name and two spaces.
        let (up, lv) = (gui.loc.resolve("#ui_Log_upgrade").to_owned(), gui.loc.resolve("#uiLevel").to_owned());
        w.ents.get_mut(&guild).unwrap().upgrade = Some(1);
        p.log_event(&gui, &w, &Event::Built(guild));
        assert_eq!(p.log.last().unwrap().text, format!("{up}<block> {} {lv} <font face=\"minion_med_caption_c\">2</font></block>", gui.loc.resolve("#guild_warrior_name")));
        w.ents.get_mut(&tavern).unwrap().upgrade = Some(1);
        p.log_event(&gui, &w, &Event::Built(tavern));
        assert_eq!(p.log.last().unwrap().text, format!("{up}<block>{pub_name} {ty} {lv} <font face=\"minion_med_caption_c\">2</font></block>"));
        // Research rows [R run lords13-6436, record_bldrows.js on 0x5cf9e0
        // and record_guitree.js on `event_text`]: no space before the
        // invention's name, the menu entry's icon, the building in focus.
        p.menus = std::sync::Arc::new(m2_ui::dynamic::Menus::load(&vfs));
        let smithy = w.spawn_building_at("smithy", m2_sim::loco::V2::new(at.x, at.y + 20.0), m2_sim::loco::V2::new(1.0, 0.0), Some(k)).unwrap();
        p.log_event(&gui, &w, &Event::Invented { name: "swords_1".into(), building: smithy });
        let row = p.log.last().unwrap();
        assert_eq!(row.text, "<font face=\"minion_med_caption_c\">Research completed:</font><block><font face=\"minion_med_caption_c\" color = \"style_header_colour\">Improved Blade</font></block>");
        assert_eq!((row.image.as_deref(), row.target), (Some("IMG_SELL_SWORDS_1"), Some(smithy)));
        p.log_event(&gui, &w, &Event::Invented { name: "magic_call_to_arms".into(), building: guild });
        assert_eq!(p.log.last().unwrap().image.as_deref(), Some("IMG_ORDER_CALL_TO_ARMS"));
        // [R run r62-23120, record_bldrows.js on 0x5ccca0]: the cleric's
        // heal and resurrection and the market's artefact, each with
        // `#ResearchComp_Adviser_ask`; magic_ressurect has no menu entry,
        // so `IMG_<invention>` as written.
        let cleric = w.spawn_building_at("guild_cleric", m2_sim::loco::V2::new(at.x + 20.0, at.y + 20.0), m2_sim::loco::V2::new(1.0, 0.0), Some(k)).unwrap();
        let market = w.spawn_building_at("market", m2_sim::loco::V2::new(at.x - 20.0, at.y + 20.0), m2_sim::loco::V2::new(1.0, 0.0), Some(k)).unwrap();
        // [R r69a-42184]: magic_lightning at the mage guild,
        // `#ui_Log_research<block>#magic_lightning_name</block>` with
        // IMG_MAGIC_LIGHTNING.
        let mage_guild = w.spawn_building_at("guild_mage", m2_sim::loco::V2::new(at.x + 60.0, at.y - 60.0), m2_sim::loco::V2::new(1.0, 0.0), Some(k)).unwrap();
        for (b, inv, img) in [(mage_guild, "magic_lightning", "IMG_MAGIC_LIGHTNING"), (cleric, "magic_heal", "IMG_MAGIC_HOLY_HEAL"), (cleric, "magic_ressurect", "IMG_magic_ressurect"), (market, "sell_artefact_of_regeneration", "IMG_SELL_ARTEFACT_OF_REGENERATION")] {
            p.log_event(&gui, &w, &Event::Invented { name: inv.into(), building: b });
            let row = p.log.last().unwrap();
            assert_eq!((row.text.as_str(), row.image.as_deref()), (format!("{}<block>{}</block>", gui.loc.resolve("#ui_Log_research"), entity_name(&gui, inv)).as_str(), Some(img)));
            assert_eq!(p.voices.last().map(String::as_str), Some("#ResearchComp_Adviser_ask"));
        }
        // The smithy's build and upgrade rows show the building's image,
        // IMG_smithy, with it in focus [R run r15-42292, record_guitree.js
        // on EVENT_LOG_LIST item0 `event_image`].
        p.log_event(&gui, &w, &Event::Built(smithy));
        assert_eq!((p.log.last().unwrap().image.as_deref(), p.log.last().unwrap().target), (Some("IMG_smithy"), Some(smithy)));
        w.ents.get_mut(&smithy).unwrap().upgrade = Some(1);
        p.log_event(&gui, &w, &Event::Built(smithy));
        let row = p.log.last().unwrap();
        assert_eq!(row.text, format!("{up}<block> {} {lv} <font face=\"minion_med_caption_c\">2</font></block>", gui.loc.resolve("#smithy_name")));
        assert_eq!((row.image.as_deref(), row.target), (Some("IMG_smithy"), Some(smithy)));
        // Advisor lines [R runs r14-47288 / r15-42292]: the build, then the
        // upgrade of a building that is not the castle.
        assert_eq!(p.voices[p.voices.len() - 2..], ["#NewBuilding_Adviser_ask", "#UpBuilding_Adviser_ask"]);
        let n = p.log.len();
        p.log_event(&gui, &w, &Event::Spawned(hero));
        assert_eq!(p.log.len(), n, "a hired hero gets no row [R run 35128]");
        p.log_event(&gui, &w, &Event::KingdomChanged { id: hero, kingdom: k });
        assert!(p.log.last().unwrap().text.starts_with(gui.loc.resolve("#ui_Log_herojoin")));
        // A dead hero's row [R run 11]: its name, then its type in the
        // header colour, after "Hero is dead:".
        p.log_event(&gui, &w, &Event::Died(hero));
        let want = format!(
            "<font face=\"minion_med_caption_c\">Hero is dead:</font><block>{} <font face=\"minion_med_caption_c\" color = \"style_header_colour\">Warrior</font></block>",
            crate::bpanels::hero_name(&gui, &w, hero, "hero_warrior")
        );
        assert_eq!(p.log.last().unwrap().text, want);
        assert_eq!(p.log.last().unwrap().image.as_deref(), Some("IMG_hero_warrior"));
        assert_eq!(p.voices.last().map(String::as_str), Some("#Death_iorSound_ask"));
        // Run r60-40840 [R]: a guard's death adds no row; a guild's
        // destruction names it, the smithy's does not, neither speaks.
        let (n, nv) = (p.log.len(), p.voices.len());
        let guard = w.spawn_unit_at("guard", at, Some(k), None).unwrap();
        p.log_event(&gui, &w, &Event::Died(guard));
        assert_eq!(p.log.len(), n, "{:?}", p.log.last());
        p.log_event(&gui, &w, &Event::Died(guild));
        assert_eq!(p.log.last().unwrap().text, format!("{} <block>{}</block>", gui.loc.resolve("#GuildDestroyed_Adviser_text1"), gui.loc.resolve("#guild_warrior_name")));
        p.log_event(&gui, &w, &Event::Died(smithy));
        assert_eq!(p.log.last().unwrap().text, gui.loc.resolve("#BuildingDestroyed_Adviser_text1"));
        assert_eq!(p.voices.len(), nv);
        p.log_event(&gui, &w, &Event::KingdomChanged { id: castle, kingdom: k });
        assert!(p.log.last().unwrap().text.starts_with(gui.loc.resolve("#ui_Log_buildingjoin")), "{:?}", p.log.last());
        // [R r69a-42184]: a guild that joins, `<block> #guild_mage_name</block>`,
        // no image, no advisor line.
        let mage = w.spawn_building_at("guild_mage", m2_sim::loco::V2::new(at.x - 60.0, at.y - 60.0), m2_sim::loco::V2::new(1.0, 0.0), Some(k)).unwrap();
        let nv = p.voices.len();
        p.log_event(&gui, &w, &Event::KingdomChanged { id: mage, kingdom: k });
        let row = p.log.last().unwrap();
        assert_eq!((row.text.clone(), row.image.clone()), (format!("{}<block> {}</block>", gui.loc.resolve("#ui_Log_buildingjoin"), gui.loc.resolve("#guild_mage_name")), None));
        assert_eq!(p.voices.len(), nv);
        p.log_event(&gui, &w, &Event::LordCame(hero));
        assert!(p.log.last().unwrap().text.starts_with(gui.loc.resolve("#ui_Log_lord")));
        assert_eq!(p.log.iter().filter(|e| e.key == format!("hero{hero}")).count(), 1);
        let pack: Vec<ListItem> = Panels::inventory_lists(&gui, &w, hero).into_iter().flatten().collect();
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
        // Slid out and in again the rows stay hidden (+0x32 clear) until a
        // new hero of the player's is listed (0x5d07b0).
        p.index_rows = false;
        p.heroes.clear();
        p.heroes_at = Some(w.now() - HEROES_EVERY_MS);
        win.root.find_mut("entity_index_container").unwrap().props.set("visible", Value::Bool(false));
        p.index_open = false;
        p.fill_heroes(&mut win, &gui, &vfs, &w);
        assert!(!p.index_rows, "not listening while out");
        p.index_open = true;
        p.heroes.clear();
        p.heroes_at = Some(w.now() - HEROES_EVERY_MS);
        p.fill_heroes(&mut win, &gui, &vfs, &w);
        assert!(p.index_rows);
        assert!(win.root.find("entity_index_container").unwrap().props.bool("visible"));
        p.index_mode = 1;
        p.fill_heroes(&mut win, &gui, &vfs, &w);
        assert!(!win.root.find("allheroes_LIST").unwrap().props.bool("visible"));
        let pl = win.root.find("party_LIST").unwrap();
        let rows: Vec<_> = pl.children.iter().filter(|c| c.name == "item0" || c.name == "item1").collect();
        assert_eq!(rows.len(), 1);
        assert!(rows[0].find("party_member_0").unwrap().visible());
        assert!(!rows[0].find("party_member_1").unwrap().visible());
        assert_eq!(p.party_members, vec![vec![hero]], "the members behind the party_member_<n> clicks");
        // The leader's slot shows the leader mark [R run r14-47288]; an
        // empty party still gets a row (0x5d0640) [O, R run r14-47288].
        let lead = rows[0].find("party_member_0").unwrap().find("panel_leader_status").unwrap();
        assert!(lead.visible(), "leader mark");
        w.heroes.parties.push(crate::world::heroes::Party { id: 8, kingdom: k, slots: Default::default(), in_building: false, need_destroy: false, building: None, timer: 0 });
        p.fill_heroes(&mut win, &gui, &vfs, &w);
        let pl = win.root.find("party_LIST").unwrap();
        assert_eq!(pl.children.iter().filter(|c| c.name == "item0" || c.name == "item1").count(), 2);
        assert!(!pl.find("item1").unwrap().find("party_member_0").unwrap().visible());
        w.heroes.parties.pop();
        p.index_mode = 0;
        p.card = Some((hero, Tab::Backpack));
        p.fill_card(&mut win, &gui, &vfs, &w);
        let list = win.root.find("backpack_LIST").unwrap();
        assert_eq!(list.children.iter().filter(|c| c.name.starts_with("item")).count(), Panels::backpack_rows(&gui, &w, hero).len());
        // The stats page's gold rows are a hero's (+0x42, 0x5da300); a
        // taxer gets none there (its page is PANEL_taxing).
        {
            let rows = |win: &Window, list: &str| win.root.find(list).unwrap().children.iter().filter(|c| c.name.starts_with("item")).count();
            Panels::fill_stats(&mut win, &gui, &vfs, &w, hero);
            assert_eq!((rows(&win, "owngold_LIST"), rows(&win, "taxgold_LIST")), (1, 1));
            let tx = w.spawn_unit_at("taxer", at, Some(k), None).unwrap();
            w.ents.get_mut(&tx).unwrap().tax_gold = 140.0;
            Panels::fill_stats(&mut win, &gui, &vfs, &w, tx);
            assert_eq!((rows(&win, "owngold_LIST"), rows(&win, "taxgold_LIST")), (0, 0));
            assert!(w.ents[&tx].has_class("taxer"));
        }
        for t in ["IMG_TTX_STR", "ICON_QUEST_STATUS_ACTIVE", "ICON_COUNTER_GOLD"] {
            assert!(has_texture(&gui, t), "{t}");
        }
    }

    /// The card's tab buttons, description and default page by kind
    /// (0x5da300, 0x5dd790 [O, REA]): a hero gets the inventory and bottle
    /// tabs and the stats page; a peasant neither tab and no description
    /// (`#peasant_male_text` does not exist); a taxer the taxman page.
    #[test]
    fn install_card_pages_by_kind() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let gui = Gui::load(&vfs).unwrap();
        let vfs = std::sync::Arc::new(vfs);
        let mut w = World::load(vfs.clone(), "map/single_missions/single_01", 0.0, 1).unwrap();
        w.quant(crate::world::TICK_MS);
        let mut win = gui.window(&vfs, "GAME_WINDOW").unwrap();
        win.layout(1024, 768);
        let k = w.player.unwrap();
        let castle = w.ents.values().find(|e| e.has_class("castle") && e.kingdom == w.player).unwrap().id;
        let at = w.ents[&castle].pos;
        let mut p = Panels::new();
        for (raw, tab, hero, desc) in [("hero_warrior", Tab::Stats, true, true), ("peasant_male", Tab::Stats, false, false), ("taxer", Tab::Taxman, false, false)] {
            let id = w.spawn_unit_at(raw, at, Some(k), None).unwrap();
            p.open_card(&w, id);
            assert_eq!(p.card, Some((id, tab)), "{raw}");
            p.fill_card(&mut win, &gui, &vfs, &w);
            let card = win.root.children.iter().find(|c| c.name == "ENTITY_CARD").unwrap();
            for n in ["PANEL_inventory8", "PANEL_bottles"] {
                assert_eq!(card.find(n).unwrap().visible(), hero, "{raw} {n}");
            }
            assert!(!card.find("PANEL_building").unwrap().visible(), "{raw}");
            assert_eq!(!Panels::card_desc(&gui, &w.ents[&id]).is_empty(), desc, "{raw}");
            // The stats lists only for a hero (+0x42).
            Panels::fill_stats(&mut win, &gui, &vfs, &w, id);
            for l in ["rpg_ttx_LIST", "rpg_atack_LIST", "rpg_defence_LIST"] {
                let n = win.root.find(l).unwrap().children.iter().filter(|c| c.name.starts_with("item")).count();
                assert_eq!(n > 0, hero, "{raw} {l}");
            }
            // A click never opens a closed card (0x623b10 fills the
            // selection panel); an open card follows a hero or a taxer
            // (0x5d78b0), not a peasant. A hero keeps the text page the
            // card shows (0x5dd790: pages 0..3 stay), a taxer gets its own.
            p.card = None;
            p.click_card(&w, id);
            assert_eq!(p.card, None, "{raw} closed");
            p.card = Some((castle, Tab::Text));
            p.click_card(&w, id);
            let follows = raw != "peasant_male";
            let kept = if hero { Tab::Text } else { tab };
            assert_eq!(p.card, Some(if follows { (id, kept) } else { (castle, Tab::Text) }), "{raw} click");
            // Inside a building (Unit +0x20 = 1, 0x716a60) the flag is 0.
            w.ents.get_mut(&id).unwrap().inside = Some(castle);
            p.card = Some((castle, Tab::Text));
            p.click_card(&w, id);
            assert_eq!(p.card, Some((castle, Tab::Text)), "{raw} inside");
            w.ents.get_mut(&id).unwrap().inside = None;
        }
        // An open card follows the castle (a `building`, 0x5d7c30);
        // something neither unit nor building (a tree, a chest) leaves the
        // card as it was.
        let hero = w.ents.values().find(|e| e.has_class("hero") && e.kingdom == w.player).unwrap().id;
        p.card = Some((hero, Tab::Backpack));
        let other_hero = w.spawn_unit_at("hero_warrior", at, Some(k), None).unwrap();
        p.click_card(&w, other_hero);
        assert_eq!(p.card, Some((other_hero, Tab::Backpack)), "a hero keeps the backpack page");
        p.click_card(&w, castle);
        assert_eq!(p.card.map(|c| c.0), Some(castle));
        assert_ne!(p.card.map(|c| c.1), Some(Tab::Backpack), "a building has no backpack page");
        p.card = Some((castle, Tab::Text));
        p.open_card(&w, castle);
        assert_eq!(p.card, Some((castle, Tab::Text)), "a building keeps the text page");
        let other = w.ents.values().find(|e| e.kind == Kind::Building && !e.has_class("building")).map(|e| e.id);
        if let Some(o) = other {
            p.click_card(&w, o);
            assert_eq!(p.card.map(|c| c.0), Some(castle));
        }
    }
}
