//! The in-game interface: the game's `GAME_WINDOW` layout with the
//! treasury, the day, the selection panel, the advisor's messages, and
//! the action panel: the game's dynamic button groups
//! (`interface/dynamic/menu/*.xml`, see `m2_ui::dynamic`) for the
//! selected building or flag, the flag buttons and the magic panel
//! (`LIST_magic`: the kingdom's spells, `BeginSpellCastAction`).

use anyhow::Result;
use m2_game::targets::flags::FlagKind;
use m2_ui::dynamic::{ControlDef, Menus};
use m2_ui::{DrawCmd, DrawList, Gui, Image, Input, ListItem, Rect, UiEvent, Value, Window};
use m2_vfs::Vfs;

use crate::panels::{Panels, Tab};
use crate::world::build::{Offer, OfferState};
use crate::world::{ai, Command, Id, Kind, World};

/// Panels the HUD keeps hidden: ones whose content the game fills from
/// systems this build does not run (the graveyard, parties, lords). The
/// entity card and the hint panel are shown by `panels` when wanted.
const HIDDEN: [&str; 6] = ["ENTITY_CARD", "PANEL_hint", "GRAVEYARD", "FLAG_LIST", "panel_party_manager", "Lord_selection"];

/// The painter key of the aftermath window's movie.
pub const AFTERMATH_MOVIE: &str = "aftermath_movie";

/// The result movie: the first entry of `video/winmission.playlist` or
/// `video/losemission.playlist`, looping (a SEQUENTIAL list of one entry
/// loops) and silent like the other movies here.
fn aftermath_movie(vfs: &Vfs, victory: bool) -> Option<m2_video::Player> {
    let list = vfs.read(if victory { "video/winmission.playlist" } else { "video/losemission.playlist" }).ok()?;
    let first = m2_video::playlist::parse(&list).into_iter().next()?;
    let path = m2_vfs::normalize(first.path().trim_start_matches('/'));
    let mut p = m2_video::Player::open(vfs.read(&path).ok()?, m2_video::PlayerOptions { looping: true, pacing: m2_video::Pacing::Game, mute: false }).ok()?;
    p.play();
    Some(p)
}

/// The lists of the building windows (`bpanels`) and the action a row
/// click stands for.
const PANEL_LISTS: [(&str, &str); 7] = [
    ("greveyard_LIST", "GraveyardSelectItem"),
    ("party_pool_LIST", "PartyPanel_ListItemClick"),
    ("party_selected_LIST2", "PartyPanel_ListItemClick"),
    ("comander_party_selected_LIST", "PartyPanel_ListItemClick"),
    ("select_lord_LIST", "LordsListSelectItem"),
    ("FLAG_LIST_heroes", "FlagListHero"),
    ("LIST_production", "ProductionListItemDbClickAction"),
];

/// A minimap ping (MinimapCircleSignal, 0x4d9040): a red disc over a
/// damaged entity of the player's (event 0x6ad00a, 0x5e2430), its radius
/// growing 2 px a step to 50 (0x882b6c via 0x85f3b5) then shrinking to 0
/// (0x4d90b0), alpha `(1 - r/50)·160 + 32` (0x4d9110), colour
/// alpha·0x1000000 | 0xff0000, a fan of 12 sectors (0x4d9230); one per
/// entity at a time (0x4d9820) [O].
#[derive(Debug, Clone, PartialEq)]
pub struct Ping {
    pub id: Id,
    pub at: (f32, f32),
    pub r: f32,
    pub shrinking: bool,
}

impl Ping {
    pub const MAX: f32 = 50.0;

    /// One step; false once it has gone.
    pub fn step(&mut self) -> bool {
        if !self.shrinking {
            self.r += 2.0;
            if self.r > Self::MAX {
                self.r = Self::MAX;
                self.shrinking = true;
            }
            true
        } else {
            self.r -= 2.0;
            self.r >= 0.0
        }
    }

    pub fn color(&self) -> u32 {
        let a = ((1.0 - self.r / Self::MAX).max(0.0) * 160.0 + 32.0).round() as u32;
        (a.min(255) << 24) | 0x00ff_0000
    }
}

/// Where the hint panel's text comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HintSrc {
    Control(usize),
    Entity(Id),
    /// A control with a hint tag (`name{..}about{..}`, `perk{..}`), by the
    /// hash of its path.
    Tag(u64),
    /// An entity row under the cursor (EntityListPanel_EntityMouseEnter,
    /// 0x5d01b0): the entity's hint with the interface times.
    ListEntity(Id),
}

impl HintSrc {
    fn pretime(self) -> f32 {
        match self {
            HintSrc::Control(_) | HintSrc::Tag(_) | HintSrc::ListEntity(_) => 0.0,
            HintSrc::Entity(_) => 0.1,
        }
    }

    fn holdtime(self) -> f32 {
        match self {
            HintSrc::Control(_) | HintSrc::Tag(_) | HintSrc::ListEntity(_) => 0.1,
            HintSrc::Entity(_) => 0.2,
        }
    }
}

pub struct Hud {
    /// GameSpeedSwitcher (MainGameWindow +0xb0): the player's pause (+4)
    /// and the pause of a zero speed (+5) [O 0x5cb440, 0x5cb920].
    pub user_paused: bool,
    pub speed_zero: bool,
    pub win: Window,
    /// The multiplayer chat panel.
    pub chat: crate::chat::Chat,
    /// The multiplayer "waiting for players" window.
    pub waiting: crate::waiting::Waiting,
    /// The world entity under the cursor (for the hint panel).
    pub hovered: Option<Id>,
    /// The building site under the cursor (the magnet cursor's zone).
    pub hovered_site: Option<Id>,
    /// The entity row under the cursor, read from the last frame's layout
    /// before the lists are refilled (`list_entity_at`).
    list_hover: Option<Id>,
    hint_pending: Option<(HintSrc, std::time::Instant)>,
    hint_shown: Option<(HintSrc, std::time::Instant)>,
    /// Minimap pings.
    pub pings: Vec<Ping>,
    size: (i32, i32),
    /// The advisor message and when it goes away (game ms).
    message: Option<(String, i64)>,
    /// The map's `minimap.dds` and the world rectangle it covers
    /// (x0, y0, x1, y1): the terrain, centred in the square image.
    pub minimap: Option<(Image, [f32; 4])>,
    /// The minimap with the fog laid over it ([`fog_minimap`]), drawn in
    /// place of the bare one; `None` without a fog of war.
    pub minimap_fog: Option<(Image, [f32; 4])>,
    /// The `AFTERMATH` window once the mission is over (victory or defeat),
    /// over everything and taking every click.
    pub aftermath: Option<Window>,
    /// The win or lose movie looping behind the aftermath window
    /// (0x62e0c0: `/video/winMission.playlist` or `loseMission`, SEQUENTIAL
    /// and NO_FOCUS) and its last picture, uploaded under
    /// [`AFTERMATH_MOVIE`].
    pub aftermath_movie: Option<(m2_video::Player, Option<Image>)>,
    /// The game's control groups and property blocks.
    pub menus: Menus,
    pub menu: ActionMenu,
    /// Building being placed: (seller, raw). The panel shows
    /// `castle_build_in_progress` meanwhile.
    pub placing: Option<(Id, String)>,
    /// A flag button was pressed: the next world click places it.
    pub flag_mode: Option<FlagKind>,
    /// The spells shown in `LIST_magic`, in row order.
    pub spells: Vec<String>,
    /// What the magic panel was last filled with (spells, costs, ready).
    magic_shown: Option<Vec<(String, i64, bool)>>,
    /// A spell was picked: the next world click casts it.
    pub spell_mode: Option<String>,
    /// The hero list, event log, entity card and tool tips.
    pub panels: Panels,
    /// The selection the last update showed (BUT_hero_info opens its card).
    sel: Option<Id>,
    /// The card was opened by a key or button: pick its default tab.
    card_default: bool,
    /// The graveyard, party, lords, flag-list and production windows.
    pub bp: crate::bpanels::BuildingPanels,
}

/// What a click on the HUD asks for.
#[derive(Debug, Clone, PartialEq)]
pub enum HudAction {
    TogglePause,
    /// The speed counter stepped (GameSpeedSwitcher slot 1, 0x5cb920):
    /// the new value's atof; below 1e-5 it pauses.
    Speed(f32),
    /// A click on the minimap (the cursor position says where).
    Minimap,
    FocusSelection,
    FocusCastle,
    Menu,
    /// The aftermath window's Proceed (`AftermathWindowDoneLevel`).
    Proceed,
    /// The aftermath window's Replay (`AftermathWindowReplyLevel`).
    Replay,
    /// CastleMenuItemClickAction: lay out building `raw` bought from `seller`.
    Build { seller: Id, raw: String },
    /// CastleMenuBuildCancelAction.
    CancelBuild,
    /// CreateFlagAction: place a flag of this kind with the next click.
    CreateFlag(FlagKind),
    /// A world command (upgrade, hire, flag reward, delete flag, research).
    Command(Command),
    /// A building button whose command depends on the world (the tavern's
    /// party, the graveyard, the Hall of Lords): its action and building.
    Building { action: String, owner: Id },
    /// BeginSpellCastAction: a spell of the magic panel was picked.
    BeginSpell(String),
    /// A hero list or log row: select the entity, and centre the camera on
    /// it when `focus`.
    Select { id: Id, focus: bool },
    /// An event log row without an entity: the camera to this spot.
    LookAt(f32, f32),
    /// An event log row with an entity: select it and focus the camera
    /// on it as the log does (`Game::log_focus`).
    LogFocus(Id),
    /// QuestlogOpenAction: the quest log window.
    QuestLog,
    /// A button or row of a building window (`bpanels`): its action, the
    /// component and the row.
    Panel { action: String, component: String, row: Option<usize> },
    None,
}

/// The top bar's game-speed counter (`0.2x,0.5x,1x,2x,5x`, not cycled).
pub const SPEED_COUNTER: &str = "COUNTER_game_speed";

/// atof of a counter caption such as `25$` (0x5d9430 parses it with atof).
fn atof_prefix(s: &str) -> f32 {
    let s = s.trim_start();
    let end = s.char_indices().take_while(|&(i, c)| c.is_ascii_digit() || c == '.' || (i == 0 && (c == '-' || c == '+'))).count();
    s[..end].parse().unwrap_or(0.0)
}

fn set_caption(win: &mut Window, name: &str, text: &str) {
    if let Some(c) = win.root.find_mut(name) {
        c.props.set("caption", Value::Str(text.to_owned()));
    }
}

/// Text without its `<...>` markup.
fn strip_tags(s: &str) -> String {
    let mut out = String::new();
    let mut inside = false;
    for ch in s.chars() {
        match ch {
            '<' => inside = true,
            '>' => inside = false,
            c if !inside => out.push(c),
            _ => {}
        }
    }
    out.trim().to_owned()
}

fn set_visible(win: &mut Window, name: &str, on: bool) {
    if let Some(c) = win.root.find_mut(name) {
        c.props.set("visible", Value::Bool(on));
    }
}

/// A top-level panel by name (names repeat deeper in the tree: the party
/// manager has its own `panel_hint`).
/// The selection panel shown or hidden, and the magic panel kept above
/// it. The game slides `panel_sel_obj` (its `bottom` +0x38 from 0 to minus
/// its height +0x40) and sets `PANEL_magic.bottom` to that bottom + 15 +
/// the height every step (0x5d49f0, 0x5d5000) [O, REA]; the port shows the
/// end states only: bottom 15 + height when shown, 15 when hidden (with
/// nothing selected PANEL_magic is at 2160 - 15 - 60 [R run r15-42292]).
fn set_selection_visible(win: &mut Window, on: bool) {
    set_panel_visible(win, "panel_sel_obj", on);
    let h = win.root.find("panel_sel_obj").map_or(0, |c| c.props.int("height"));
    if let Some(m) = win.root.find_mut("PANEL_magic") {
        m.props.set("bottom", Value::Int(if on { 15 + h } else { 15 }));
    }
}

fn set_panel_visible(win: &mut Window, name: &str, on: bool) {
    match win.root.children.iter_mut().find(|c| c.name.eq_ignore_ascii_case(name)) {
        Some(c) => c.props.set("visible", Value::Bool(on)),
        None => set_visible(win, name, on),
    }
}

/// `min_height` and `margin_bottom` of `/set/ui_hint_panel.set` [O].
const HINT_MIN_HEIGHT: i32 = 50;
const HINT_MARGIN_BOTTOM: i32 = 10;

/// The hint panel's sections stacked by their text (HintPanel 0x5c37b0 and
/// 0x5c32e0) [O]: each label's text height at the panel's width (header
/// the taller of name and hot key; the defence lists their skin height
/// when filled, which the port never does), the panel `max(min_height,
/// sum + margin_bottom)` tall. Shipped `active_resize_show 0` makes the
/// height jump to the target, so the `speed_up`/`speed_down` reveal of
/// 0x5c5a40 never runs. Each section is put at the running top; one that
/// does not fit gets height 0; the text sections stay visible when they
/// have text, the lists only with room left.
fn layout_hint_panel(win: &mut Window, gui: &Gui) {
    let top_hint = |c: &&m2_ui::Component| c.name.eq_ignore_ascii_case("PANEL_hint");
    let Some(panel) = win.root.children.iter().find(top_hint) else { return };
    if !panel.visible() {
        return;
    }
    let width = panel.client.w;
    let text_h = |name: &str| -> i32 {
        let Some(c) = panel.find(name) else { return 0 };
        let mut c = c.clone();
        c.client.w = width;
        gui.text_height(&c)
    };
    let header = text_h("panel_hint_header_name").max(text_h("panel_hint_header_hotkey_text"));
    let primary = text_h("panel_hint_primary_about_text");
    let secondary = text_h("panel_hint_secomdary_text");
    let footer = text_h("panel_hint_footer_text");
    // A filled list keeps its skin height (0x5c37b0) [O].
    let list_h = |name: &str| panel.find(name).filter(|c| !c.children.is_empty()).map_or(0, |c| c.props.int("height").max(c.client.h));
    let (defence, defence_ex) = (list_h("defence_LIST"), list_h("defenceEx_LIST"));
    let h = HINT_MIN_HEIGHT.max(header + primary + defence + defence_ex + secondary + footer + HINT_MARGIN_BOTTOM);
    let Some(panel) = win.root.children.iter_mut().find(|c| c.name.eq_ignore_ascii_case("PANEL_hint")) else { return };
    panel.props.set("height", Value::Int(h));
    // (name, section height, top, visible), in 0x5c32e0's order.
    let mut left = h;
    let mut rows = Vec::new();
    let mut top = 0;
    for (name, sh, list) in [
        ("panel_hint_header", header, false),
        ("panel_hint_primary", primary, false),
        ("defence_LIST", defence, true),
        ("defenceEx_LIST", defence_ex, true),
        ("panel_hint_secondary", secondary, false),
        ("panel_hint_footer", footer, false),
    ] {
        left -= sh;
        let vis = if list { left >= 1 && sh >= 1 } else { sh > 0 };
        rows.push((name, if left < 0 { 0 } else { sh }, top, vis));
        top += sh;
    }
    for (name, sh, top, vis) in rows {
        if let Some(c) = panel.find_mut(name) {
            c.props.set("height", Value::Int(sh));
            c.props.set("top", Value::Int(top));
            c.props.set("visible", Value::Bool(vis));
        }
    }
}

/// GUIPerkHint's test (0x5c5ed0): the name in a `perk{<name>}` tag.
fn perk_of_tag(tag: &str) -> Option<&str> {
    let t = tag.trim();
    let rest = t.strip_prefix("perk{")?;
    let name = rest.strip_suffix('}').unwrap_or(rest).trim();
    (!name.is_empty()).then_some(name)
}

/// 0x63d220: a whole modifier, `<green>+N</green>` above zero, `<red>N</red>`
/// below (the value is its own sign).
fn signed_text(v: i32) -> String {
    match v {
        v if v > 0 => format!("<green>+{v}</green>"),
        v if v < 0 => format!("<red>{v}</red>"),
        v => format!("{v}"),
    }
}

/// The perk hint's rows (0x5c5300): the four attributes (perks.xml has no
/// block for them, so never), the speed factor when not 1 (`<green>* f
/// </green>` above 1, else red), the three skills and the three
/// resistances, each when its whole part (ftol) is not 0 [O]. The perk's
/// modifiers are its blocks added up, the speed blocks multiplied [I: the
/// rpg modifier 0x66c1e0 builds is not traced further].
fn perk_rows(blocks: &[m2_game::combat::PerkBlock]) -> Vec<ListItem> {
    use m2_game::combat::PerkBlock;
    let (mut skill, mut res, mut speed) = ([0.0f32; 3], [0.0f32; 3], 1.0f32);
    for b in blocks {
        match b {
            PerkBlock::Skill(c, v) => skill[*c as usize] += v,
            PerkBlock::Resistance(c, v) => res[*c as usize] += v,
            PerkBlock::Speed(v) => speed *= v,
            _ => {}
        }
    }
    let row = |icon: &str, text: String| ListItem { captions: Vec::new(), textures: Vec::new(), vars: vec![("icon".into(), Value::Str(icon.into())), ("text".into(), Value::Str(text))] };
    let mut out = Vec::new();
    if speed != 1.0 {
        let (open, close) = if speed <= 1.0 { ("<red>* ", "</red>") } else { ("<green>* ", "</green>") };
        out.push(row("IMG_TTX_speed", format!("{open}{}{close}", trim_float(speed))));
    }
    for (vals, icons) in [(skill, ["IMG_TTX_attack_melee", "IMG_TTX_attack_ranged", "IMG_TTX_attack_magic"]), (res, ["IMG_TTX_deffence_melee", "IMG_TTX_deffence_ranged", "IMG_TTX_deffence_magic"])] {
        for (v, icon) in vals.iter().zip(icons) {
            let n = *v as i32;
            if n != 0 {
                out.push(row(icon, signed_text(n)));
            }
        }
    }
    out
}

/// A float as 0x752a10 prints it [I: shortest form, at most 2 decimals].
fn trim_float(v: f32) -> String {
    let s = format!("{v:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// `hero_hunter` → `Hero hunter`.
pub fn pretty(def: &str) -> String {
    let s = def.replace('_', " ");
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => s,
    }
}

impl Hud {
    pub fn new(gui: &Gui, vfs: &Vfs, w: i32, h: i32) -> Result<Hud> {
        let mut win = gui.window(vfs, "GAME_WINDOW")?;
        for n in HIDDEN {
            set_panel_visible(&mut win, n, false);
        }
        set_selection_visible(&mut win, false);
        set_caption(&mut win, "advisor_msg_header_txt", "");
        set_caption(&mut win, "LABEL_flags_counter", "0");
        // The switcher's set-up (0x5cb540 via 0x63dcf0) puts the speed
        // counter on 1x over the layout's 0.2x [O] [R run 44568].
        if let Some(c) = win.root.find_mut(SPEED_COUNTER) {
            c.props.set("value", Value::Str("1x".into()));
        }
        win.layout(w, h);
        let mut hud = Hud { user_paused: false, speed_zero: false, win, chat: Default::default(), waiting: Default::default(), hovered: None, hovered_site: None, list_hover: None, hint_pending: None, hint_shown: None, pings: Vec::new(), size: (w, h), message: None, minimap: None, minimap_fog: None, aftermath: None, aftermath_movie: None, menus: Menus::load(vfs), menu: ActionMenu::default(), placing: None, flag_mode: None, spells: Vec::new(), magic_shown: None, spell_mode: None, panels: Panels::new(), sel: None, card_default: false, bp: Default::default() };
        hud.panels.menus = std::sync::Arc::new(hud.menus.clone());
        hud.panels.modes = Some(crate::bpanels::UiModes::load(vfs));
        Ok(hud)
    }

    /// Load the map's minimap; `terrain` is the heightmap's world rectangle.
    pub fn load_minimap(&mut self, vfs: &Vfs, dir: &str, terrain: [f32; 4]) {
        let Ok(data) = vfs.read(&format!("{dir}/minimap.dds")) else { return };
        let Ok(img) = Image::decode(&data) else { return };
        // The image is square; the terrain keeps its aspect, centred.
        let (w, h) = (terrain[2] - terrain[0], terrain[3] - terrain[1]);
        let side = w.max(h);
        let (cx, cy) = ((terrain[0] + terrain[2]) * 0.5, (terrain[1] + terrain[3]) * 0.5);
        let rect = [cx - side * 0.5, cy - side * 0.5, cx + side * 0.5, cy + side * 0.5];
        self.minimap = Some((img, rect));
    }

    /// The minimap's screen rectangle: `PANEL_minimap` 10 px in on every
    /// side (0x5e11f0 passes 10 to 0x5e0880, which adds it to the panel's
    /// screen origin and takes twice it from its size; the draw 0x5e1db0
    /// and the click 0x5e1270 both use it) [O assembly].
    fn minimap_rect(&self) -> Option<Rect> {
        self.minimap.as_ref()?;
        self.win.root.find("PANEL_minimap").map(|c| Rect { x: c.frame.x + 10, y: c.frame.y + 10, w: c.frame.w - 20, h: c.frame.h - 20 })
    }

    /// World position under a minimap pixel.
    pub fn minimap_to_world(&self, x: i32, y: i32) -> Option<(f32, f32)> {
        let r = self.minimap_rect()?;
        let (_, m) = self.minimap.as_ref()?;
        let u = (x - r.x) as f32 / r.w.max(1) as f32;
        let v = (y - r.y) as f32 / r.h.max(1) as f32;
        ((0.0..=1.0).contains(&u) && (0.0..=1.0).contains(&v)).then(|| (m[0] + u * (m[2] - m[0]), m[1] + v * (m[3] - m[1])))
    }

    pub fn size(&self) -> (i32, i32) {
        self.size
    }

    pub fn resize(&mut self, w: i32, h: i32) {
        if self.size != (w, h) {
            self.size = (w, h);
            self.win.layout(w, h);
            if let Some(a) = &mut self.aftermath {
                a.layout(w, h);
            }
        }
    }

    /// Show the end of the mission: the `AFTERMATH` window as the game's
    /// 0x62e980 fills it (title `#uiPlayerVictoryTitle` /
    /// `#uiPlayerDefeatTitle`, banner `aftermath_win` / `aftermath_lose`).
    pub fn finish(&mut self, gui: &Gui, vfs: &Vfs, victory: bool, cols: &[(String, u32, crate::stats::KingdomStats)], multiplayer: bool) -> Result<()> {
        let mut win = gui.window(vfs, "AFTERMATH")?;
        let (title, banner) = if victory { ("#uiPlayerVictoryTitle", "aftermath_win") } else { ("#uiPlayerDefeatTitle", "aftermath_lose") };
        set_caption(&mut win, "win_title_text", gui.loc.resolve(title));
        if let Some(c) = win.root.find_mut("win_title_fr") {
            c.props.set("texture", Value::Str(banner.to_owned()));
        }
        // The statistics (0x62e980, 0x62d910): the row names in
        // `param_LIST`, a column per player, the others hidden.
        let rows: Vec<ListItem> = crate::stats::ROWS
            .iter()
            .map(|k| ListItem { vars: vec![("item_text".into(), Value::Str(gui.loc.resolve(k).to_owned()))], ..Default::default() })
            .collect();
        win.fill_list(gui, vfs, "param_LIST", &rows, None, None);
        for i in 1..=4 {
            let Some(c) = win.root.find_mut(&format!("TMP_LIST_STATISTIC{i}")) else { continue };
            let Some((name, color, s)) = cols.get(i - 1) else {
                c.props.set("visible", Value::Bool(false));
                continue;
            };
            c.props.set("visible", Value::Bool(true));
            c.set_var("statistic_text", Value::Str(name.clone()));
            c.set_var("player_color", Value::Str(format!("0x{color:08X}")));
            for (j, v) in s.row().iter().enumerate() {
                c.set_var(&format!("statistic_caption_pos{}", j + 1), Value::Str(v.clone()));
            }
        }
        // 0x62e980: no Replay in a multiplayer game.
        if multiplayer {
            set_visible(&mut win, "but_replay", false);
        }
        // 0x62e900 → 0x62e0c0: the result movie, and the window's own
        // background (root `texture`, MAP_M2_WORLD) changed to the empty
        // name so the movie shows through [I: DAT_0087fd07 read as ""].
        self.aftermath_movie = aftermath_movie(vfs, victory).map(|p| (p, None));
        if self.aftermath_movie.is_some() {
            win.root.props.set("texture", Value::Str(String::new()));
        }
        win.layout(self.size.0, self.size.1);
        self.message = None;
        self.aftermath = Some(win);
        Ok(())
    }

    /// Advance the result movie by `dt` seconds; the new picture to upload
    /// under [`AFTERMATH_MOVIE`] when it changed.
    pub fn advance_movie(&mut self, dt: f64) -> Option<&Image> {
        let (p, frame) = self.aftermath_movie.as_mut()?;
        let u = p.update(dt);
        if u.new_picture || frame.is_none() {
            let r = p.movie().picture_rect();
            let f = p.picture()?;
            *frame = Some(Image { width: r.width, height: r.height, rgba: f.to_rgba_region(r) });
            return frame.as_ref();
        }
        None
    }

    /// A multiplayer game (0x627f40: no big pause button; 0x623090: the
    /// flag counter `<colour>n</>` of the player's flags, green to orange
    /// as they near the limit [I: the colour blend]).
    pub fn multiplayer(&mut self, flags: Option<(u32, u32)>) {
        set_visible(&mut self.win, "BUT_pause_big", false);
        let Some((n, limit)) = flags else { return };
        let t = (n as f32 / limit.max(1) as f32).clamp(0.0, 1.0);
        let lerp = |a: u32, b: u32| (a as f32 + (b as f32 - a as f32) * t) as u32;
        let (g, o) = ((0x00u32, 0xFFu32, 0x00u32), (0xFFu32, 0x80u32, 0x00u32));
        let c = 0xFF00_0000 | lerp(g.0, o.0) << 16 | lerp(g.1, o.1) << 8 | lerp(g.2, o.2);
        self.win.set_var("LABEL_flags_counter_vis", Value::Bool(true));
        let text = format!("<font color=\"0x{c:08X}\">{n}</font>");
        if !self.win.set_var("LABEL_flags_counter_caption", Value::Str(text.clone())) {
            set_caption(&mut self.win, "LABEL_flags_counter", &text);
        }
    }

    /// An advisor message is on screen.
    pub fn showing_message(&self) -> bool {
        self.message.is_some()
    }

    /// Show an advisor message (a loc key such as `#sg01_D1_Hero_text1`).
    pub fn advise(&mut self, gui: &Gui, key: &str, now: i64) {
        let text = gui.loc.resolve(key).to_owned();
        self.message = Some((text, now + 20_000));
    }

    /// A ping over a damaged entity of the player's, unless it has one.
    pub fn ping(&mut self, w: &World, id: Id) {
        let Some(e) = w.ents.get(&id) else { return };
        if w.player.is_none() || e.kingdom != w.player || self.pings.iter().any(|p| p.id == id) {
            return;
        }
        self.pings.push(Ping { id, at: (e.pos.x, e.pos.y), r: 0.0, shrinking: false });
    }

    /// Refresh every label from the world.
    pub fn update(&mut self, w: &World, sel: Option<Id>) {
        self.sel = sel;
        let now = w.now();
        let win = &mut self.win;
        set_caption(win, "player_gold_text", &format!("{}", w.treasury(w.player) as i64));
        set_caption(win, "game_day_text", &format!("{}", w.days.day.max(1)));
        if self.message.as_ref().is_some_and(|m| now >= m.1) {
            self.message = None;
        }
        match &self.message {
            Some((text, _)) => {
                set_caption(win, "advisor_msg_txt", text);
                set_panel_visible(win, "PANEL_advisor_msg", true);
            }
            None => set_panel_visible(win, "PANEL_advisor_msg", false),
        }
        fill_selection(win, w, sel);
        self.update_menu(w, sel);
    }

    /// Fill `place_but_action` with the selection's control group and set
    /// every control's state (hidden, greyed or active, with its cost).
    pub fn update_menu(&mut self, w: &World, sel: Option<Id>) {
        let owner = sel.filter(|&s| main_group(w, s).is_some());
        if owner != self.menu.owner {
            self.menu.owner = owner;
            self.menu.group = owner.and_then(|o| main_group(w, o)).unwrap_or_default();
            if let Some(kind) = owner.and_then(|o| w.site_kind(o)) {
                let castle = w.player_castle().and_then(|c| w.ents.get(&c)).map(|c| c.def.name.to_ascii_lowercase());
                if let Some(g) = castle.map(|c| format!("{kind}_zone_{c}_main")).filter(|g| self.menus.group(g).is_some()) {
                    self.menu.group = g;
                }
            }
            if self.placing.as_ref().is_some_and(|p| Some(p.0) != owner) {
                self.placing = None;
            }
        }
        self.menu.site = self.menu.owner.and_then(|o| w.site(o)).map(|(_, z)| (z.center.x, z.center.y)).zip(w.player_castle());
        let group = self.menu.owner.and_then(|_| self.menus.group(&self.menu.group)).cloned();
        let mut children = Vec::new();
        self.menu.controls.clear();
        if let (Some(g), Some(o)) = (group, self.menu.owner) {
            for (mut c, def) in self.menus.build(&g).into_iter().zip(g.controls.iter()) {
                // A spell button's second appearance (no userdata) once its
                // invention is made (see CheckBuildSpellAction).
                let mut def = def.clone();
                if def.action.as_deref() == Some("BuildSpellAction") && !spell_research(w, o, &def.userdata) {
                    def.userdata.clear();
                }
                let def = &def;
                let st = control_state(w, o, def);
                c.props.set("visible", Value::Bool(st.offer != Offer::Hidden));
                c.props.set("active", Value::Bool(st.offer == Offer::Active));
                // 0x61fd90: the cost, truncated, when there is one.
                if let Some(cost) = st.cost.filter(|c| *c >= 0.0) {
                    c.props.set("text", Value::Str(format!("{}", cost.trunc() as i64)));
                }
                children.push(c);
                self.menu.controls.push(def.clone());
            }
        }
        if let Some(p) = self.win.root.find_mut("place_but_action") {
            p.children = children;
        }
        self.win.layout(self.size.0, self.size.1);
    }

    /// A click on a dynamic control: switch groups, or ask for its action.
    fn control_click(&mut self, name: &str) -> HudAction {
        let Some(p) = self.win.root.find("place_but_action") else { return HudAction::None };
        let Some(i) = p.children.iter().position(|c| c.name == name) else { return HudAction::None };
        let (Some(c), Some(owner)) = (self.menu.controls.get(i).cloned(), self.menu.owner) else { return HudAction::None };
        let act = match c.action.as_deref() {
            Some("CastleMenuItemClickAction") => {
                self.placing = Some((owner, c.userdata.clone()));
                HudAction::Build { seller: owner, raw: c.userdata.clone() }
            }
            Some("CastleMenuBuildCancelAction") => {
                self.placing = None;
                HudAction::CancelBuild
            }
            Some("BuildUpgradeAction") => HudAction::Command(Command::Upgrade { building: owner }),
            Some("RecruitHeroAction") => HudAction::Command(Command::Hire { guild: owner, raw: c.userdata.clone() }),
            Some("IncreaseFlagRewardAction") => HudAction::Command(Command::RaiseFlag { flag: owner, by: c.userdata.trim().parse().unwrap_or(0.0) }),
            Some("DeleteFlagAction") => HudAction::Command(Command::DeleteFlag { flag: owner }),
            Some("InventAction") => HudAction::Command(Command::Invent { building: owner, invention: c.userdata.trim().to_owned() }),
            Some("UpgradeUnitAction") => HudAction::Command(Command::UpgradeUnit { hero: owner, upgrade: c.userdata.trim().to_owned() }),
            // BuildSpellAction (vt 0x8a9b50, execute 0x627e30): with the
            // button's userdata an InventAction, without (appearance 2, once
            // invented) ActivateBuildSpellAction; ActivateMTowerAction runs
            // the latter.
            Some("BuildSpellAction") if !c.userdata.trim().is_empty() => HudAction::Command(Command::Invent { building: owner, invention: c.userdata.trim().to_owned() }),
            Some("BuildSpellAction" | "ActivateMTowerAction") => HudAction::Command(Command::TempAction { building: owner }),
            // BuildInZoneAction (0x622200 → 0x602120): the castle builds it
            // on the site, at the zone's centre [I: 0x43cd20 gives the
            // place].
            Some("BuildInZoneAction") => match self.menu.site {
                Some(((x, y), castle)) => HudAction::Command(Command::Build { seller: castle, raw: c.userdata.trim().to_owned(), x, y, fx: 0.0, fy: -1.0 }),
                None => HudAction::None,
            },
            Some(a @ ("GatherPartyAction" | "GraveyardResurrectAction" | "HallOfLordsOpenLordListAction")) => HudAction::Building { action: a.to_owned(), owner },
            _ => HudAction::None,
        };
        if let Some(t) = &c.transition {
            if self.menus.group(t).is_some() {
                self.menu.group = t.clone();
            }
        }
        act
    }

    /// Fill `LIST_magic` with the player's spells: `spell_icon` the
    /// spell's `icon` (+0x24) as it is (0x5beeb0 [O, REA kai-decomp];
    /// TMP_PANEL_SPELL links it to the icon's `texture`), where the port
    /// prefixed `BUT_`, which heal, resurrect, extortion, mass heal and
    /// Krolm's rage do not have; the price at the castle and greyed while
    /// cooling down. Only
    /// refilled when something shown changed.
    pub fn fill_magic(&mut self, gui: &Gui, vfs: &Vfs, w: &World) {
        let Some(k) = w.player else { return };
        let now = w.now_s();
        let at = w.caster_point(k);
        let shown: Vec<(String, i64, bool)> = w
            .spell_list(k)
            .iter()
            .map(|s| (s.name.clone(), w.spell_price(k, s, at) as i64, w.cooldowns(k).is_none_or(|c| c.ready(s, now))))
            .collect();
        if self.magic_shown.as_ref() == Some(&shown) {
            return;
        }
        let items: Vec<m2_ui::ListItem> = shown
            .iter()
            .map(|(n, cost, _)| {
                let icon = w.spells.get(n).map_or(n.as_str(), |s| if s.icon.is_empty() { n.as_str() } else { s.icon.as_str() });
                m2_ui::ListItem { captions: vec![("spell_cost".into(), format!("{cost}"))], textures: vec![("spell_icon".into(), icon.to_owned())], vars: Vec::new() }
            })
            .collect();
        self.win.fill_list(gui, vfs, "LIST_magic", &items, None, None);
        if let Some(l) = self.win.root.find_mut("LIST_magic") {
            for (c, (_, _, ready)) in l.children.iter_mut().filter(|c| c.name.starts_with("item")).zip(&shown) {
                c.props.set("active", Value::Bool(*ready));
            }
        }
        // MagicPanel fill 0x5beeb0 after the rows: `spellpanel.width` is
        // 0x5be220(n) and `spellpanel.visible` is n > 0 [O]. 0x5be220 takes
        // m = min(`size_columns`, n) of LIST_magic and gives
        // (m + 1) * `item_border` + 32 * m + 52 (strings 0x8a08d8, 0x8a08cc;
        // ev_7a149e17…, ev_5f7d738f…, ev_9dedf440…). Without a spell the
        // backdrop and its empty cells are hidden.
        let n = shown.len() as i32;
        if let Some(l) = self.win.root.find("LIST_magic") {
            let m = n.min(l.props.int("size_columns"));
            let width = if n > 0 { (m + 1) * l.props.int("item_border") + 32 * m + 52 } else { 0 };
            if let Some(p) = self.win.root.find_mut("spellpanel") {
                p.props.set("width", Value::Int(width));
                p.props.set("visible", Value::Bool(n > 0));
            }
        }
        self.spells = shown.iter().map(|s| s.0.clone()).collect();
        self.magic_shown = Some(shown);
        self.win.layout(self.size.0, self.size.1);
    }

    /// Placing ended (built, or cancelled with the right button): back to
    /// the seller's main group.
    pub fn end_placing(&mut self, w: &World) {
        self.placing = None;
        if let Some(o) = self.menu.owner {
            self.menu.group = main_group(w, o).unwrap_or_default();
        }
    }

    /// The draw list: the minimap under the interface, and the tool tip.
    ///
    /// MinimapPanel draw 0x5e1db0: the map's `minimap.dds` over the panel,
    /// then, with the fog on, the render fog map (VideoMemoryFogmap, the
    /// texture the ground samples, black where unexplored and blurred at
    /// the edge) over the same rectangle (0x5e1380); the signs of 0x5e1940
    /// (a building `SIGN_MINIMAP_BUILD`, a unit `SIGN_MINIMAP_HERO`, a flag
    /// `SIGN_MINIMAP_FLAG`, tinted with the entity's nation colour, default
    /// 0xff00ffff, 0x465ea0), each hidden while fogged; last the camera's
    /// ground footprint (the screen corners (-1, 1) ... picked by 0x434de0)
    /// as a 0x2affff00 quad with its four edges. `view` is that footprint
    /// in world coordinates.
    pub fn draw(&mut self, gui: &mut Gui, vfs: &Vfs, w: &World, view: Option<[(f32, f32); 4]>) -> DrawList {
        let mut list = gui.draw(vfs, &self.win, self.size);
        let after = self.aftermath.as_ref().map(|a| gui.draw(vfs, a, self.size));
        if let (Some(r), Some((_, m))) = (self.minimap_rect(), self.minimap.as_ref()) {
            let m = *m;
            let clip = r;
            let to = |x: f32, y: f32| (r.x as f32 + (x - m[0]) / (m[2] - m[0]) * r.w as f32, r.y as f32 + (y - m[1]) / (m[3] - m[1]) * r.h as f32);
            let mut under = DrawList { cmds: vec![DrawCmd::Image { key: "minimap".into(), dst: [r.x as f32, r.y as f32, (r.x + r.w) as f32, (r.y + r.h) as f32], clip }] };
            if self.minimap_fog.is_some() {
                under.cmds[0] = DrawCmd::Image { key: "minimap_fog".into(), dst: [r.x as f32, r.y as f32, (r.x + r.w) as f32, (r.y + r.h) as f32], clip };
            }
            // Sign sizes 0x9be4d8: 12 x 12, a unit's 5 x 5 (0x9be4e0).
            let mut sign = |gui: &mut Gui, tex: &str, x: f32, y: f32, color: u32, small: bool| {
                let (sw, sh) = if small { (5, 5) } else { (12, 12) };
                let (sx, sy) = to(x, y);
                let at = Rect { x: sx as i32 - sw / 2, y: sy as i32 - sh / 2, w: sw, h: sh };
                let mut one = DrawList::default();
                gui.draw_texture(vfs, tex, at, color, clip, &mut one);
                for c in one.cmds {
                    match c {
                        DrawCmd::Quad(mut q) => {
                            q.dst = [at.x as f32, at.y as f32, (at.x + sw) as f32, (at.y + sh) as f32];
                            under.cmds.push(DrawCmd::Quad(q));
                        }
                        c => under.cmds.push(c),
                    }
                }
            };
            // 0x5e17b0 from 0x5e1db0: a zone whose name has `@` gets a grey
            // (0xff808080) SIGN_MINIMAP_HERO sign at its centre, 12 x 12
            // (that texture's first instance takes 0x9be4d8) [O]. Drawn
            // first, under the entities.
            // Under fog they stay hidden: the real frame shows none in the
            // black of single_01's three `N@tradepost` sites [R].
            let fogged = |x: f32, y: f32| matches!((&w.fog, w.player), (Some(f), Some(p)) if f.fogged(p, x, y));
            let mut zs: Vec<(&String, &crate::world::Zone)> = w.zones.iter().filter(|(n, z)| n.contains('@') && !fogged(z.center.x, z.center.y)).collect();
            zs.sort_by(|a, b| a.0.cmp(b.0));
            for (_, z) in zs {
                sign(gui, "SIGN_MINIMAP_HERO", z.center.x, z.center.y, 0xff80_8080, false);
            }
            // 0x5e1940: buildings, units and flags in their kingdom's
            // colour (the colorizer 0x465de0 filled from the kingdom's +0xf4
            // by 0x5e2b60), 0xff00ffff without one [O]; the real frame's
            // blue houses and red lair and rats are the player's 0xff6cabff
            // and the monsters' 0xffff635e [R].
            let nation = |k: Option<usize>| k.and_then(|k| w.kingdoms.list.get(k)).map_or(0xff00_ffff, |k| k.color | 0xff00_0000);
            for e in w.ents.values().filter(|e| e.visible() && w.seen(e) && e.kingdom.is_some()) {
                if e.is_unit() && !e.alive {
                    continue;
                }
                let tex = if e.is_unit() { "SIGN_MINIMAP_HERO" } else { "SIGN_MINIMAP_BUILD" };
                sign(gui, tex, e.pos.x, e.pos.y, nation(e.kingdom), e.is_unit());
            }
            for f in &w.flags {
                sign(gui, "SIGN_MINIMAP_FLAG", f.pos.x, f.pos.y, nation(Some(f.kingdom)), false);
            }
            // The pings, a step each frame [I: the game steps them with
            // the minimap].
            self.pings.retain_mut(|p| p.step());
            for p in &self.pings {
                let (cx, cy) = to(p.at.0, p.at.1);
                let ring: Vec<(f32, f32)> = (0..24).map(|i| {
                    let a = i as f32 * std::f32::consts::TAU / 24.0;
                    (cx + a.cos() * p.r, cy + a.sin() * p.r)
                }).collect();
                under.cmds.extend(quad_fill(&ring, p.color(), clip));
            }
            if let Some(v) = view {
                let p: Vec<(f32, f32)> = v.iter().map(|&(x, y)| to(x, y)).collect();
                under.cmds.extend(quad_fill(&p, 0x2aff_ff00, clip));
                for i in 0..4 {
                    under.cmds.extend(line(p[i], p[(i + 1) % 4], 0x80ff_ff00, clip));
                }
            }
            list.cmds.splice(0..0, under.cmds);
        }
        if let Some((h, _)) = &self.panels.hint {
            list.cmds.extend(gui.draw(vfs, h, self.size).cmds);
        }
        if let Some(a) = after {
            // The movie is full screen, letterboxed, under the window.
            if let Some(f) = self.aftermath_movie.as_ref().and_then(|m| m.1.as_ref()) {
                let (w, h) = (self.size.0.max(1) as u32, self.size.1.max(1) as u32);
                let r = m2_video::letterbox(f.width, f.height, w, h);
                let dst = [r.x as f32, r.y as f32, (r.x + r.width) as f32, (r.y + r.height) as f32];
                list.cmds.push(DrawCmd::Image { key: AFTERMATH_MOVIE.into(), dst, clip: Rect { x: 0, y: 0, w: w as i32, h: h as i32 } });
            }
            list.cmds.extend(a.cmds);
        }
        list
    }

    /// Route a mouse event; returns the UI events and whether the HUD took
    /// the click (false: it falls through to the world).
    pub fn input(&mut self, input: Input) -> (Vec<UiEvent>, bool) {
        let (x, y) = match input {
            Input::Move { x, y } | Input::Down { x, y, .. } | Input::Up { x, y, .. } => (x, y),
        };
        if let Some(a) = &mut self.aftermath {
            return (a.handle(input), true);
        }
        self.panels.cursor = (x, y);
        // A panel drag keeps the mouse to itself until the release (the GUI
        // manager answers it handled, 0x7942d0) [O].
        let over = self.win.input.drag.is_some() || self.win.hit(x, y).is_some_and(|p| !p.is_empty());
        let mut ev = self.win.handle(input);
        // The entity card's tax counters (PANEL_taxing): a step sends the
        // counter's new caption to the listener 0x5d9430 [O].
        if let Some(name) = self.win.control_input(input) {
            if name.eq_ignore_ascii_case("COUNTER_taxer_cap") || name.eq_ignore_ascii_case("COUNTER_building_cap") {
                ev.push(UiEvent::Message { action: Some("TaxCapCounter".into()), message: "MT_MOUSELCLICK".into(), component: name });
            } else if name.eq_ignore_ascii_case(SPEED_COUNTER) {
                ev.push(UiEvent::Message { action: Some("GameSpeedCounter".into()), message: "MT_MOUSELCLICK".into(), component: name });
            }
        }
        // Hero list, event log and card lists: rows by position.
        if let Input::Down { x, y, button } = input {
            let right = button == m2_ui::MouseButton::Right;
            for (l, a) in PANEL_LISTS {
                if let Some(i) = self.win.list_item_at(l, x, y) {
                    ev.push(UiEvent::Message { action: Some(format!("PanelRow:{a}")), message: "MT_MOUSELCLICK".into(), component: format!("{l}#{i}") });
                }
            }
            for l in ["allheroes_LIST", "EVENT_LOG_LIST", "visitors_LIST", "tenants_LIST"] {
                if let Some(i) = self.win.list_item_at(l, x, y) {
                    let msg = if right { "MT_MOUSERCLICK" } else { "MT_MOUSELCLICK" };
                    ev.push(UiEvent::Message { action: Some("ListRow".into()), message: msg.into(), component: format!("{l}#{i}") });
                }
            }
            // A party member (`party_member_<n>` of a party_LIST row,
            // EntityListPanel_EntityItemSelect like a hero row).
            if let Some((i, n)) = self.party_member_at(x, y) {
                let msg = if right { "MT_MOUSERCLICK" } else { "MT_MOUSELCLICK" };
                ev.push(UiEvent::Message { action: Some("ListRow".into()), message: msg.into(), component: format!("party_LIST:{n}#{i}") });
            }
        }
        // The waiting window's kick (KickWaitPlayer, bound in code).
        if let Input::Down { x, y, .. } = input {
            if let Some(i) = self.waiting.kick_at(&self.win, x, y) {
                ev.push(UiEvent::Message { action: Some("KickWaitPlayer".into()), message: "MT_MOUSELCLICK".into(), component: format!("#{i}") });
            }
        }
        // LIST_magic rows: a press is MT_ITEM_SELECTED, BeginSpellCastAction.
        if let Input::Down { x, y, .. } = input {
            if let Some(i) = self.win.list_item_at("LIST_magic", x, y) {
                ev.push(UiEvent::Message { action: Some("BeginSpellCastAction".into()), message: "MT_MOUSELCLICK".into(), component: format!("LIST_magic#{i}") });
            }
        }
        (ev, over)
    }

    /// The command a tax counter step sends: its value, parsed as 0x5d9430
    /// does (atof), for `COUNTER_taxer_cap` (duty) or `COUNTER_building_cap`
    /// (collect).
    /// The speed counter's value as GameSpeedSwitcher reads it (atof of
    /// `2x`) [O 0x5cb920].
    pub fn speed_value(&self) -> Option<f32> {
        let c = self.win.root.find(SPEED_COUNTER)?;
        Some(atof_prefix(&c.props.str("value")))
    }

    /// The + and − keys: one step of the speed counter (0x626b30 runs the
    /// counter's 0x7b3f50 / 0x7b4270), which stays at its ends; returns the
    /// new value when it moved [O].
    pub fn step_speed(&mut self, part: i32) -> Option<f32> {
        let before = self.speed_value();
        self.win.step_control(SPEED_COUNTER, part)?;
        let v = self.speed_value();
        if v == before { None } else { v }
    }

    /// ToggleGamePauseAction (0x5cb440): nothing while a zero speed
    /// pauses, else the player's pause flips; the world command to send.
    pub fn toggle_pause(&mut self) -> Option<Command> {
        if self.speed_zero {
            return None;
        }
        self.user_paused = !self.user_paused;
        Some(Command::Pause(self.user_paused))
    }

    /// GameSpeedSwitcher slot 1 (0x5cb920) for speed `s`: below 1e-5 it
    /// pauses; else the zero pause ends, the pause ends unless the player
    /// paused, and the speed is set [O] [R run 44568: 2x doubles the game
    /// clock, 0 stops it, 1x resumes; a pause toggle stops it and the next
    /// resumes].
    pub fn set_speed(&mut self, s: f32) -> Vec<Command> {
        if s.abs() < 1e-5 {
            self.speed_zero = true;
            return vec![Command::Pause(true)];
        }
        self.speed_zero = false;
        let mut v = Vec::new();
        if !self.user_paused {
            v.push(Command::Pause(false));
        }
        v.push(Command::Speed(s));
        v
    }

    fn tax_cap(&self, component: &str) -> Option<Command> {
        let c = self.win.root.find(component)?;
        let value = atof_prefix(&c.props.str("value"));
        let collect = component.eq_ignore_ascii_case("COUNTER_building_cap");
        Some(Command::MinMoney { collect, value })
    }

    /// What the events ask for.
    pub fn action(&mut self, ev: &UiEvent) -> HudAction {
        let UiEvent::Message { action: Some(a), message, component } = ev else { return HudAction::None };
        if a == "ListRow" {
            return self.row_click(component, message.eq_ignore_ascii_case("MT_MOUSERCLICK"));
        }
        if a == "TaxCapCounter" {
            return self.tax_cap(component).map_or(HudAction::None, HudAction::Command);
        }
        if a == "GameSpeedCounter" {
            return self.speed_value().map_or(HudAction::None, HudAction::Speed);
        }
        if let Some(act) = a.strip_prefix("PanelRow:") {
            let (list, i) = component.split_once('#').unwrap_or((component.as_str(), ""));
            return HudAction::Panel { action: act.to_owned(), component: list.to_owned(), row: i.parse().ok() };
        }
        if !message.eq_ignore_ascii_case("MT_MOUSELCLICK") {
            return HudAction::None;
        }
        if component.ends_with("_dynamic") {
            return self.control_click(component);
        }
        match a.as_str() {
            "CreateFlagAction" => match flag_button(component) {
                Some(k) => {
                    self.flag_mode = Some(k);
                    HudAction::CreateFlag(k)
                }
                None => HudAction::None,
            },
            "ToggleGamePauseAction" => HudAction::TogglePause,
            "MinimapClickAction" => HudAction::Minimap,
            "FocusCameraOnSelectionAction" => HudAction::FocusSelection,
            "SelectMyCastleAction" => HudAction::FocusCastle,
            "OpenIngameMenuAction" => HudAction::Menu,
            "AftermathWindowDoneLevel" => HudAction::Proceed,
            "AftermathWindowReplyLevel" => HudAction::Replay,
            "BeginSpellCastAction" => {
                let i: Option<usize> = component.strip_prefix("LIST_magic#").and_then(|n| n.parse().ok());
                match i.and_then(|i| self.spells.get(i)).cloned() {
                    Some(s) => {
                        self.placing = None;
                        self.flag_mode = None;
                        self.spell_mode = Some(s.clone());
                        HudAction::BeginSpell(s)
                    }
                    None => HudAction::None,
                }
            }
            "AdvisorPanelClick" => {
                self.message = None;
                HudAction::None
            }
            "QuestlogOpenAction" => HudAction::QuestLog,
            "GraveyardClose" | "LordsPanelClose" | "FlagListPanel_Close" | "GraveyardSortByRawId" | "GraveyardSortByCost" | "GraveyardResurrectHero" | "SummonSelectedLord" | "PartyPanel_Ok" | "PartyPanel_Rnd" | "PartyPanel_Clear" | "PartyPanel_Cancel" => {
                HudAction::Panel { action: a.clone(), component: component.clone(), row: None }
            }
            // BUT_hero_info: the card of the selection, or closed again.
            "EntityCardPanel_Open" => {
                self.toggle_card();
                HudAction::None
            }
            "KickWaitPlayer" => {
                if let Some(i) = component.strip_prefix('#').and_then(|i| i.parse().ok()) {
                    self.waiting.kick(i);
                }
                HudAction::None
            }
            "IngameChat_SendMessage" => {
                self.chat.send();
                HudAction::None
            }
            "IngameChat_Close" => {
                self.chat.close();
                HudAction::None
            }
            // 0x5d1340 / 0x5d1370: the mode, and the list slides in.
            "EntityListPanel_ShowAllHero" | "EntityListPanel_ShowParty" => {
                self.panels.index_mode = u8::from(a == "EntityListPanel_ShowParty");
                self.slide_index(true);
                HudAction::None
            }
            // 0x5d1300: slide in, or out (0x5d0c10).
            "EntityListPanel_Show" => {
                let open = !self.panels.index_open;
                self.slide_index(open);
                HudAction::None
            }
            a if a.starts_with("EntityCardPanel_Show") => {
                let tab = match a {
                    "EntityCardPanel_ShowBackpack" => Some(Tab::Backpack),
                    "EntityCardPanel_ShowStatistics" => Some(Tab::Stats),
                    "EntityCardPanel_ShowDescription" => Some(Tab::Text),
                    "EntityCardPanel_ShowAction" => Some(Tab::Actions),
                    "EntityCardPanel_ShowVisitors" => Some(Tab::Visitors),
                    "EntityCardPanel_ShowTenants" => Some(Tab::Tenants),
                    "EntityCardPanel_ShowMerchandise" => Some(Tab::Merchandise),
                    _ => None,
                };
                if let (Some((_, t)), Some(n)) = (&mut self.panels.card, tab) {
                    *t = n;
                }
                HudAction::None
            }
            _ => HudAction::None,
        }
    }
}

impl Hud {
    /// BUT_hero_info and I: open the selection's card, or close it.
    pub fn toggle_card(&mut self) {
        match (self.panels.card, self.sel) {
            (Some((id, _)), Some(s)) if id == s => self.panels.card = None,
            (_, Some(s)) => self.panels.card = Some((s, Tab::Stats)),
            (Some(_), None) => self.panels.card = None,
            (None, None) => {}
        }
        // The default tab needs the world: `fill_panels` sets it.
        self.card_default = true;
    }

    /// Start the hero list's slide (EntityListPanel 0x5d1300 / 0x5d0c10):
    /// `ENTITY_INDEX`'s `right` heads for 0 (in) or minus its width (out);
    /// going out hides `entity_index_container` at once and clears +0x32;
    /// going in shows it only if +0x32 is set (0x5d0f80) [O] [R run 22972].
    fn slide_index(&mut self, open: bool) {
        self.panels.index_open = open;
        let Some(c) = self.win.root.find("ENTITY_INDEX") else { return };
        let width = c.props.int("width");
        let from = self.panels.index_slide.map_or(c.props.int("right") as f32, |(cur, _)| cur);
        self.panels.index_slide = Some((from, if open { 0 } else { -width }));
        if !open {
            self.panels.index_rows = false;
        }
        set_visible(&mut self.win, "entity_index_container", open && self.panels.index_rows);
        self.win.layout(self.size.0, self.size.1);
    }

    /// The hero list's slide (0x5d1be0): `right` moves `speed_up` px/s
    /// towards a larger target, `speed_down` towards a smaller one (both
    /// 800 in `/set/ui_entity_list_panel.set`), truncated to whole pixels.
    pub fn tick_index(&mut self, dt: f32) {
        let Some((cur, target)) = self.panels.index_slide else { return };
        let diff = target as f32 - cur;
        let speed = if diff <= 0.0 { crate::panels::INDEX_SPEED_DOWN } else { crate::panels::INDEX_SPEED_UP };
        let step = speed * dt;
        let (cur, done) = if step <= diff.abs() { (cur + step * diff.signum(), false) } else { (target as f32, true) };
        self.panels.index_slide = if done { None } else { Some((cur, target)) };
        if let Some(c) = self.win.root.find_mut("ENTITY_INDEX") {
            c.props.set("right", Value::Int(if done { target } else { cur as i32 }));
        }
        self.win.layout(self.size.0, self.size.1);
    }

    /// The party row and member slot under the cursor, on the parties page.
    fn party_member_at(&self, x: i32, y: i32) -> Option<(usize, usize)> {
        if self.panels.index_mode != 1 || !self.panels.index_open {
            return None;
        }
        let i = self.win.list_item_at("party_LIST", x, y)?;
        let list = self.win.root.find("party_LIST")?;
        let row = list.children.iter().filter(|c| c.name.starts_with("item") && c.name[4..].chars().all(|ch| ch.is_ascii_digit())).nth(i)?;
        let inside = |r: &m2_ui::Rect| x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h;
        (0..4).find(|n| row.find(&format!("party_member_{n}")).is_some_and(|c| c.visible() && inside(&c.frame))).map(|n| (i, n))
    }

    /// A click on a list row.
    fn row_click(&mut self, component: &str, right: bool) -> HudAction {
        let Some((list, i)) = component.split_once('#') else { return HudAction::None };
        let Ok(i) = i.parse::<usize>() else { return HudAction::None };
        if let Some(n) = list.strip_prefix("party_LIST:").and_then(|n| n.parse::<usize>().ok()) {
            return match self.panels.party_members.get(i).and_then(|m| m.get(n)).copied() {
                Some(id) if right => {
                    self.panels.card = Some((id, Tab::Stats));
                    HudAction::Select { id, focus: false }
                }
                Some(id) => HudAction::Select { id, focus: true },
                None => HudAction::None,
            };
        }
        match list {
            // EntityListPanel_EntityItemSelect: left selects and centres
            // (0x5d09a0), right opens the card (0x5dd930). 0x5d09a0 is
            // that class's handler: vtable 0x8a2260 slot 2, its RTTI COL
            // 0x8ed81c naming `.?AUEntityListPanel_EntityItemSelect@Ui@Game@@`
            // [O, REA]; the `EntityListPanel_ShowParty` string before it is
            // only a neighbour in .rdata.
            "allheroes_LIST" => match self.panels.heroes.get(i).copied() {
                Some(id) if right => {
                    self.panels.card = Some((id, Tab::Stats));
                    HudAction::Select { id, focus: false }
                }
                Some(id) => HudAction::Select { id, focus: true },
                None => HudAction::None,
            },
            // EventLogPanel_ItemSelect: the entity (EventFocusEntity
            // 0x5cfc40) or the spot.
            "EVENT_LOG_LIST" => match self.panels.log.get(i) {
                Some(e) => match (e.target, e.at) {
                    (Some(id), _) => HudAction::LogFocus(id),
                    (None, Some((x, y))) => HudAction::LookAt(x, y),
                    _ => HudAction::None,
                },
                None => HudAction::None,
            },
            "visitors_LIST" | "tenants_LIST" => {
                let tag = self.win.root.find(list).and_then(|l| l.children.iter().filter(|c| c.name.starts_with("item")).nth(i)).map(|c| c.props.str("tag"));
                match tag.and_then(|t| t.parse::<Id>().ok()) {
                    Some(id) => HudAction::Select { id, focus: true },
                    None => HudAction::None,
                }
            }
            _ => HudAction::None,
        }
    }

    /// Fill the hero list, event log, entity card, hint panel and tool tip
    /// (each frame; the lists only change when their rows do).
    pub fn fill_panels(&mut self, gui: &mut Gui, vfs: &Vfs, w: &World) {
        self.list_hover = self.list_entity_at();
        if std::mem::take(&mut self.card_default) {
            if let Some((id, _)) = self.panels.card {
                self.panels.open_card(w, id);
            }
        }
        self.panels.fill_heroes(&mut self.win, gui, vfs, w);
        self.panels.fill_log(&mut self.win, gui, vfs, w.now());
        self.panels.fill_card(&mut self.win, gui, vfs, w);
        // The selection's shown name: `#<RawId>_name` ("Royal Palace" for
        // the castle, as the real game's panel reads), not the raw id.
        if let Some(e) = self.sel.and_then(|id| w.ents.get(&id)) {
            // Without the string's own font markup: the real panel draws it
            // in the label's white `minion_paragraph_c`.
            // 0x5d3f30 / 0x5d7c30: the name is the Name extender's
            // (0x5d35c0: index 0x46ea80, +0x98), else the localized raw
            // name; a hero's gets " - " (0x88afb4) and its localized raw
            // name appended ("<name> - Ranger") [O, REA].
            let raw_name = strip_tags(&crate::panels::entity_name(gui, &e.def.name));
            let name = if e.is_unit() && e.has_class("hero") {
                format!("{} - {raw_name}", strip_tags(&crate::bpanels::hero_name(gui, w, e.id, &e.def.name)))
            } else {
                raw_name
            };
            self.win.set_var("select_obj_name", Value::Str(name));
            // A unit's task line (0x63e220): `#ai_Death_name` when dead,
            // else its current task's display name (the task's slot 6,
            // `#ai_<Type>Task`), empty without a task [O].
            // The table keys are `#ai_<Type>Task_<raw>_name` for some
            // units ("is out for trouble" for a mage) and
            // `#ai_<Type>Task_name` [O: locdata.md] [I: the per-raw key
            // first].
            if e.is_unit() {
                let text = if !e.alive {
                    strip_tags(gui.loc.resolve("#ai_Death_name"))
                } else {
                    e.unit
                        .as_ref()
                        .and_then(|u| u.task.as_ref())
                        .and_then(|t| m2_game::tasks::framework::TaskKind::from_name(&format!("{:?}", t.kind)))
                        .map(|k| {
                            let key = k.loc_key();
                            [format!("{key}_{}_name", e.def.name), format!("{key}_name"), key].into_iter().find_map(|c| gui.loc.get(&c).map(strip_tags)).unwrap_or_default()
                        })
                        .unwrap_or_default()
                };
                self.win.set_var("select_obj_task_text", Value::Str(text));
            }
            // 0x5d78b0 → 0x5d7350: a unit's inventory in the panel's three
            // lists, each container shown only with rows; nothing for a
            // monster or a citizen (tags 0xacb73c / 0xacb738) [O].
            let lists = if e.is_unit() && !e.has_class("monster") && !e.has_class("citizen") { crate::panels::Panels::inventory_lists(gui, w, e.id) } else { Default::default() };
            for ((list, cont), rows) in [("LIST_items", "inventory_items_container"), ("LIST_bottles", "inventory_bottle_container"), ("LIST_artefacts", "inventory_artefact_container")].into_iter().zip(lists) {
                set_visible(&mut self.win, cont, !rows.is_empty());
                self.win.fill_list(gui, vfs, list, &rows, None, None);
            }
            // ui_modes' `b_cash` (0x40c4e0 byte +3) also gates the gold box.
            if !self.bp.mode(vfs, &e.def.name).cash {
                self.win.set_var("select_obj_gold_panel_visible", Value::Bool(false));
            }
        }
        self.bp.update(&mut self.win, gui, vfs, w, self.sel);
        self.fill_hint_panel(gui, vfs, w);
        layout_hint_panel(&mut self.win, gui);
        self.chat.fill(&mut self.win, gui);
        self.waiting.fill(&mut self.win);
        self.win.layout(self.size.0, self.size.1);
        if self.chat.used && std::mem::take(&mut self.chat.scroll_end) {
            gui.scroll_text_to_end(vfs, &mut self.win, "chat_text");
        }
        if self.aftermath.is_none() {
            self.panels.fill_hint(&self.win, gui, vfs, self.size);
        } else {
            self.panels.hint = None;
        }
    }

    /// PANEL_hint (HintPanel 0x5c4260, ShowInterfaceHint 0x5c5010): over
    /// an action button, its name (`#<userdata>_name`), what it does (the
    /// button's `#<texture>_hint`, autoHint 0x45b930) and its price.
    /// What the hint panel would show for the control under the cursor:
    /// header, hot key, about, extra, footer.
    fn control_hint(&self, gui: &Gui, w: &World) -> Option<(usize, [String; 5])> {
        let (x, y) = self.panels.cursor;
        let hit = self.win.root.find("place_but_action").and_then(|p| p.children.iter().position(|c| c.visible() && c.client.contains(x, y)));
        let (i, d) = hit.and_then(|i| self.menu.controls.get(i).cloned().map(|d| (i, d)))?;
        let c = &self.win.root.find("place_but_action")?.children[i];
        let active = c.active();
        // The control's own texture: the icon of an auto-masked button.
        let tex = Some(c.props.str("icon_texture")).filter(|t| !t.trim().is_empty()).unwrap_or_else(|| c.props.str("texture"));
        let hint_key = if active { c.props.str("hint") } else { c.props.str("inactive_hint") };
        let hint_key = if hint_key.trim().is_empty() { format!("#{tex}_hint") } else { hint_key };
        let name_key = format!("#{}_name", d.userdata.trim());
        let name = gui.loc.get(&name_key).map(str::to_owned).unwrap_or_default();
        let about = gui.loc.get(&hint_key).map(str::to_owned).unwrap_or_default();
        let cost = c.props.str("text");
        if name.is_empty() && about.is_empty() {
            return None;
        }
        let fields = m2_ui::hint::parse_tag(&about);
        let field = |k: &str| m2_ui::hint::tag_field(&fields, k).map(|v| gui.loc.resolve(v).to_owned());
        let mut header = field("name").unwrap_or(name);
        // A kingdom spell's commodity (0x4dd920: in the spell table) adds
        // `#magic_info` ("Your Majesty's spell") to the header [O; R run
        // r85-34312].
        if !d.userdata.trim().is_empty() && w.spells.get(d.userdata.trim()).is_some() {
            header.push_str(gui.loc.get("#magic_info").unwrap_or(""));
        }
        // A commodity's button (a hero to hire, an invention, a spell: its
        // userdata names the commodity): 0x5c2350 fills what is still empty
        // with the commodity's name (0x46eae0) and its `#<id>_desc`
        // (GenerateEntityDescKey 0x5c6560), not the button's
        // `#<texture>_hint`, and appends its price to the secondary
        // section (0x5c1c80, gold: `$` then the sum, green when
        // affordable, red when not), the footer left empty [O, REA
        // kai-decomp; R run r84-6304, the Mage recruit button].
        let ud = d.userdata.trim();
        let desc = gui.loc.get(&format!("#{ud}_desc")).filter(|_| !ud.is_empty()).map(str::to_owned);
        let price = |extra: &mut String| {
            if let Ok(v) = cost.trim().parse::<f32>() {
                let colour = if w.treasury(w.player) >= v { "green" } else { "red" };
                extra.push_str(&format!(r#"<block><font face="minion_med_caption_c">$</font><font face="minion_med_caption_c" color="{colour}">{}</font></block>"#, v as i64));
            }
        };
        // The building's own upgrade button (0x5c2350's entity branch): the
        // header is the building's name; a damaged building shows
        // `#props_building_damaged`, one at its top level `#props_maxlevel`,
        // else the about is `#but_upgrade_hint_name` and the secondary its
        // requirements and price (0x53c370, 0x5c1c80) [O; R run r85-34312:
        // "is being repaired" on the mage guild's and the castle's].
        if d.state_action.as_deref() == Some("CheckBuildUpgradebleAction") {
            let e = self.sel.and_then(|id| w.ents.get(&id))?;
            let header = crate::panels::entity_name(gui, &e.def.name);
            let props = |k: &str| gui.loc.get(k).unwrap_or("").to_owned();
            // Under construction (0x544290) or upgrading (0x544400) comes
            // first: `#props_shop_build` [O].
            let (primary, extra) = if e.in_build {
                (String::new(), props("#props_shop_build"))
            } else if e.hp < e.max_hp {
                (String::new(), props("#props_building_damaged"))
            } else if w.upgrade_offer(e.id).offer == Offer::Hidden {
                (String::new(), props("#props_maxlevel"))
            } else {
                // 0x53c370: the price, then the next level's prerequisites
                // (UpgradePrerequsities, filled by event 0x6ad11a and
                // listed by its vt+0x18 through 0x4321f0): each building
                // not met as 0x5c1c80 type 2 [O for the order; the lister's
                // body is not traced, I].
                let mut x = String::new();
                price(&mut x);
                if let Some(k) = e.kingdom {
                    for b in w.upgrade_prerequisites(e.id).map(|p| p.buildings).unwrap_or_default() {
                        if !w.prerequisites_met(k, Some(e.id), &m2_game::economy::trading::Prerequisites { buildings: vec![b.clone()], ..Default::default() }) {
                            let (name, level) = crate::world::build::split_level(&b);
                            let key = match level { Some(l) if l > 1 => format!("#props_{name}_{l}"), _ => format!("#props_{name}") };
                            x.push_str(gui.loc.get(&key).unwrap_or(""));
                        }
                    }
                }
                (props("#but_upgrade_hint_name"), x)
            };
            return Some((i, [header, String::new(), primary, extra, String::new()]));
        }
        let (primary, extra, footer) = match desc {
            Some(desc) => {
                let primary = field("about").unwrap_or(desc);
                let mut extra = field("extra").unwrap_or_default();
                match self.sel {
                    Some(owner) => Hud::commodity_props(gui, w, owner, ud, active, &mut extra, &price),
                    None => price(&mut extra),
                }
                (primary, extra, String::new())
            }
            None => {
                let primary = field("about").unwrap_or_else(|| if fields.is_empty() { about.clone() } else { String::new() });
                // 0x5c1c80: the price, green when affordable, red when not.
                let footer = match cost.trim().parse::<f32>() {
                    Ok(v) if w.treasury(w.player) >= v => format!("<green>{}</green>", cost.trim()),
                    Ok(_) => format!("<red>{}</red>", cost.trim()),
                    Err(_) => String::new(),
                };
                (primary, field("extra").unwrap_or_default(), footer)
            }
        };
        Some((i, [header, field("hotkey").unwrap_or_default(), primary, extra, footer]))
    }

    /// The commodity `id` that `owner` sells, with its type (commodity
    /// vt+0x1c, the port's [`m2_game::economy::trading::CommodityType`]).
    fn hint_commodity<'a>(w: &'a World, owner: Id, id: &str) -> Option<(m2_game::economy::trading::CommodityType, &'a m2_game::economy::trading::Commodity)> {
        use m2_game::economy::trading::{CommodityKind as K, CommodityType as T};
        [T::Units, T::Inventions, T::Buildings, T::Actions, T::Potions, T::Weapon, T::Armour, T::Elixir, T::Artefact, T::Enchant].into_iter().find_map(|t| {
            w.seller_commodity(owner, t, |c| match &c.kind {
                K::Unit { entity, .. } => entity.eq_ignore_ascii_case(id),
                K::Invention { invention, .. } => invention.eq_ignore_ascii_case(id),
                _ => c.name.eq_ignore_ascii_case(id),
            })
            .map(|c| (t, c))
        })
    }

    /// 0x5c2350 for a unit upgrade on a hero's card (commodity type 2):
    /// the hero has no building (0x413200) and no queue (0x57e350), so
    /// those checks pass; then the hero's party extender (0x415590,
    /// extender 0x415170, the one the party panel reads) decides: with its
    /// flag +0x18 set `#props_hero_in_house` ("is in the building"), else
    /// with no current task or a CastingTask (the tavern's party casting)
    /// `#props_hero_to_party` ("joins a party"), either replacing the
    /// section; otherwise the commodity's list (vt+0x20) [O]. The extender
    /// is taken as present for a hero in a party or casting, its flag as
    /// the hero being inside a building [I]; the upgrade's own list is
    /// left at its price [I].
    fn unit_upgrade_props(gui: &Gui, w: &World, hero: Id, ud: &str, extra: &mut String, price: &dyn Fn(&mut String)) {
        let props = |k: &str| gui.loc.get(k).unwrap_or("").to_owned();
        let upgrade = w.shops.all(m2_game::economy::trading::CommodityType::UnitUpgrade).any(|(_, c)| c.name.eq_ignore_ascii_case(ud));
        let Some(e) = w.ents.get(&hero).filter(|_| upgrade) else { return price(extra) };
        let task = e.unit.as_ref().and_then(|u| u.task.as_ref()).and_then(|t| m2_game::tasks::framework::TaskKind::from_name(&format!("{:?}", t.kind))).map(|k| k.type_name());
        let casting = task == Some("CastingTask");
        let party = w.heroes.parties.iter().find(|p| p.members().any(|m| m == hero));
        if party.is_some() || casting {
            if party.is_some_and(|p| p.in_building) {
                *extra = props("#props_hero_in_house");
                return;
            }
            if task.is_none() || casting {
                *extra = props("#props_hero_to_party");
                return;
            }
        }
        price(extra);
    }

    /// The secondary section 0x5c2350 writes for the commodity `ud` sold
    /// by `owner`, in its order [O, REA kai-decomp 0x5c2350 / 0x5c1c80]:
    /// an invention the store hides `#props_mission_restricted` (vt+0x38);
    /// a seller under construction (0x544290), or upgrading (0x544400)
    /// for all but buildings, `#props_shop_build`; an invention already
    /// invented at the seller (0x644570) `#props_new_coined`; a full
    /// production queue (count >= the manager's limit, 0x57e350)
    /// `#props_queue_full`; an invention already queued there
    /// `#props_invent_take`; else the commodity's requirement list (vt+0x20)
    /// through 0x5c1c80. 0x5c2350's third argument skips the shop_build
    /// test: its caller 0x5c7fa0 passes the hovered control's `active`
    /// property [O], so an active button never says "building in
    /// progress" [R r87-28336: the Mage and Lightning Bolt buttons, both
    /// active while the guild upgraded, showed only their price; r86's
    /// Fireball, inactive then, showed it]. The unit-upgrade branch is
    /// `unit_upgrade_props`.
    fn commodity_props(gui: &Gui, w: &World, owner: Id, ud: &str, active: bool, extra: &mut String, price: &dyn Fn(&mut String)) {
        use m2_game::economy::trading::{CommodityKind as K, CommodityType as T, Prerequisites};
        let props = |k: &str| gui.loc.get(k).unwrap_or("").to_owned();
        let Some(s) = w.ents.get(&owner) else { return price(extra) };
        if s.is_unit() {
            return Hud::unit_upgrade_props(gui, w, owner, ud, extra, price);
        }
        let Some((t, c)) = Hud::hint_commodity(w, owner, ud) else { return price(extra) };
        if t == T::Inventions && !w.invention_commodity_shown(c) {
            *extra = props("#props_mission_restricted");
            return;
        }
        let Some(k) = s.kingdom else { return price(extra) };
        let constructing = s.in_build && s.upgrade.unwrap_or(0) == 0;
        let upgrading = s.in_build && s.upgrade.unwrap_or(0) > 0;
        if !active && (constructing || (t != T::Buildings && upgrading)) {
            extra.push_str(&props("#props_shop_build"));
            return;
        }
        if t == T::Inventions && w.invented_at(owner, ud) {
            extra.push_str(&props("#props_new_coined"));
            return;
        }
        let queue = w.production_list(owner);
        if queue.len() >= m2_game::buildings::hire::production::MAX_QUEUE {
            extra.push_str(&props("#props_queue_full"));
            return;
        }
        if t == T::Inventions && queue.iter().any(|(n, research, _)| *research && n.eq_ignore_ascii_case(ud)) {
            extra.push_str(&props("#props_invent_take"));
            return;
        }
        // 0x5c1c80 type 2: a building not met, `#props_<name>` with
        // `_<level>` above level 1 (`#props_guild_mage_3`, "wizards guild 3
        // lv." in red) [O; R run r85-34312].
        let building = |extra: &mut String, name: &str, level: Option<i64>, met: bool| {
            if !met {
                let key = match level { Some(l) if l > 1 => format!("#props_{name}_{l}"), _ => format!("#props_{name}") };
                extra.push_str(&props(&key));
            }
        };
        let kingdom_building = |b: &str| w.prerequisites_met(k, None, &Prerequisites { buildings: vec![b.to_owned()], ..Default::default() });
        match &c.kind {
            // CommodityInvention's list (0x4454b0): the invention's own
            // building and level (0x445210: info +0x20, byte +0x3c), met
            // when the seller could research it but for the money (0x644990,
            // [`World::invent_available`]); the price; the commodity's
            // `buildings` (kingdom-wide, 0x486dd0 / 0x5382c0); then its
            // `buildings count` (0x410a90, type 8, met when the kingdom owns
            // at least `count` of the building, 0x410c50 / 0x538110) [O].
            // A count entry without a building is left out [I].
            K::Invention { invention, buildings, buildings_count } => {
                if let Some(i) = w.invention_db.find(invention) {
                    let info = &w.invention_db.items[i];
                    building(extra, &info.building, Some(info.building_level as i64), w.invent_available(owner, invention));
                }
                price(extra);
                for b in buildings {
                    let (name, level) = crate::world::build::split_level(b);
                    building(extra, name, level, kingdom_building(b));
                }
                for bc in buildings_count {
                    let Some(b) = bc.building.as_deref().filter(|b| !b.trim().is_empty()) else { continue };
                    if (w.owned(k, b).count() as i64) < bc.count {
                        extra.push_str(&format!("<block>{}</block>", props(&format!("#props_{b}_count_{}", bc.count))));
                    }
                }
            }
            // The hero's list (0x4410b0): its buildings (0x486dd0), the
            // guild's limit (type 6, 0x4463b0: `#props_guild_full` for a
            // unit), then the price [O]. The limit is the commodity's own
            // `Max count` (+0xd4, read once by 0x446720 through 0x43ef70,
            // not per level), met while the guild's dwellers (0x444490:
            // its list through extender +0x20 vt+0xc, those whose extender
            // 0x415170 names something) stay under it; queued orders do
            // not count [O]. Which dwellers the list holds is taken as the
            // heroes whose home is the guild [I].
            K::Unit { buildings, max_count, need_population_points, .. } => {
                if let Some(b) = buildings {
                    let (name, level) = crate::world::build::split_level(b);
                    building(extra, name, level, kingdom_building(b));
                }
                // PopulationPrerequesity (0x40f770, type 7): a unit that
                // needs population points with none free (0x40f9c0: the
                // flag, then PopulationManager free 0x418860 != 0, so a
                // negative count passes) gets `#props_mks_temple_arch_hero`
                // ("Temple to Grum-Gog") [O].
                if !m2_game::buildings::hire::residents::population_prerequisite(*need_population_points, w.population_free(k)) {
                    extra.push_str(&props("#props_mks_temple_arch_hero"));
                }
                if let Some(m) = max_count {
                    let have = w.ents.values().filter(|e| e.alive && e.home == Some(owner) && e.is_unit() && e.has_class("hero")).count();
                    if have as i64 >= *m {
                        extra.push_str(&props("#props_guild_full"));
                    }
                }
                price(extra);
            }
            // The prerequisites (0x4ce800, +0x2f0): an invention (type 3,
            // `#props_` + its name with `_` as spaces when not invented,
            // 0x644840), `{gold}` of at least 1 (type 0, `#props_gold %d`
            // always), `{"heroes count"}` above 0 (type 4, `#props_heroes_%d`
            // always), the buildings (type 2), the quest (type 5,
            // `#props_quest` when not won), then the price [O]. How the
            // text resolves `#props_gold` followed by the sum is [I].
            K::Building { .. } | K::Action { .. } | K::Potion { .. } | K::Weapon { .. } | K::Armour { .. } | K::Elixir { .. } | K::Artefact { .. } | K::Enchant { .. } => {
                let p = match &c.kind {
                    K::Action { prerequisites, .. } | K::Potion { prerequisites, .. } | K::Weapon { prerequisites, .. } | K::Armour { prerequisites, .. } | K::Elixir { prerequisites, .. } | K::Artefact { prerequisites, .. } | K::Enchant { prerequisites, .. } => prerequisites.clone(),
                    _ => Prerequisites::default(),
                };
                for inv in &p.inventions {
                    if !inv.trim().is_empty() && !w.invented_at(owner, inv) {
                        extra.push_str(&props(&format!("#props_{}", inv.replace('_', " "))));
                    }
                }
                if let Some(g) = p.gold.filter(|g| *g >= 1.0) {
                    extra.push_str(&format!("{} {}", props("#props_gold"), g as i64));
                }
                if let Some(n) = p.heroes_count.filter(|n| *n > 0) {
                    extra.push_str(&props(&format!("#props_heroes_{n}")));
                }
                for b in &p.buildings {
                    let (name, level) = crate::world::build::split_level(b);
                    building(extra, name, level, kingdom_building(b));
                }
                if !w.quest_allows(&p) {
                    extra.push_str(&props("#props_quest"));
                }
                price(extra);
            }
            _ => price(extra),
        }
    }

    /// ShowInterfaceHint (0x5c5010) for the control under the cursor: its
    /// `tag` read as `name{} hotkey{} about{} extra{}` (0x5c4ad0), then the
    /// hint subscribers; GUIPerkHint (0x5c5e80) takes `perk{<name>}`
    /// (0x5c5ed0) and sets the name `#<perk>_name` (0x46eae0), the about
    /// `#<perk>_desc` (0x5c6560) and one `defence_LIST` row per modifier
    /// (0x5c8990 -> 0x5c5300) [O].
    fn tag_hint(&self, gui: &Gui, w: &World) -> Option<(u64, [String; 5], Vec<ListItem>)> {
        let (x, y) = self.panels.cursor;
        let path = self.win.hit(x, y)?;
        // The deepest component on the path with a tag.
        let mut c = &self.win.root;
        let mut tag = None;
        for (k, &i) in path.iter().enumerate() {
            c = c.children.get(i)?;
            let t = c.props.str("tag");
            if !t.trim().is_empty() && c.props.get("show_hint").map_or(true, |_| c.props.bool("show_hint")) {
                tag = Some((t, k));
            }
        }
        let (tag, depth) = tag?;
        let key = path[..=depth].iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &i| (h ^ i as u64).wrapping_mul(0x100_0000_01b3));
        let res = |k: &str| gui.loc.resolve(k).to_owned();
        if let Some(perk) = perk_of_tag(&tag) {
            let rows = perk_rows(w.defs.perks.get(perk).map(|p| p.blocks.as_slice()).unwrap_or(&[]));
            return Some((key, [res(&format!("#{perk}_name")), String::new(), res(&format!("#{perk}_desc")), String::new(), String::new()], rows));
        }
        let fields = m2_ui::hint::parse_tag(&tag);
        let field = |k: &str| m2_ui::hint::tag_field(&fields, k).map(res).unwrap_or_default();
        let name = field("name");
        if name.is_empty() {
            return None;
        }
        Some((key, [name, field("hotkey"), field("about"), field("extra"), String::new()], Vec::new()))
    }

    /// The zone hint (HintPanel 0x5c4ef0, ZoneName 0x5c6870): for a site the
    /// player sees, `place_<name after the first @>` and, with the
    /// player's castle (FindCastle 0x63e810), `place_<..>_<castle raw>`;
    /// the name `#<key>_name` and about `#<key>_desc` of the castle's key
    /// when both are in the string table, else of the plain key [O]. The
    /// panel's times are the entity's: the world hover (event 0x6ad018 in
    /// 0x625060, data +4 = 0x40) calls 0x5c4ef0 with (1, 1), and its second
    /// argument picks `pretime_entity`/`holdtime_entity` (+0x138/+0x13c)
    /// over the interface pair (+0x140/+0x144) [O, REA instructions].
    fn zone_hint(gui: &Gui, w: &World, site: Id) -> Option<[String; 5]> {
        let (name, z) = w.site(site)?;
        if w.fog.as_ref().zip(w.player).is_some_and(|(f, k)| f.fogged(k, z.center.x, z.center.y)) {
            return None;
        }
        let place = format!("place_{}", name.split_once('@').map_or("", |p| p.1));
        let keys = |k: &str| (format!("#{k}_name"), format!("#{k}_desc"));
        let castle = w.player_castle().and_then(|c| w.ents.get(&c)).map(|c| keys(&format!("{place}_{}", c.def.name)));
        let (n, d) = match castle {
            Some((n, d)) if gui.loc.get(&n).is_some() && gui.loc.get(&d).is_some() => (n, d),
            _ => keys(&place),
        };
        let res = |k: &str| gui.loc.resolve(k).to_owned();
        Some([res(&n), String::new(), res(&d), String::new(), String::new()])
    }

    /// The entity of the row under the cursor whose list fires
    /// `EntityListPanel_EntityMouseEnter` (MT_ITEM_MOUSEENTER on
    /// visitors_LIST, tenants_LIST, FLAG_LIST_heroes, greveyard_LIST, the
    /// party manager's lists, select_lord_LIST; MT_MOUSEENTER on a
    /// TMP_PARTY_INDEX `party_member_<n>` [O: skin]). The action
    /// (0x5d01b0; RTTI COL 0x8ed868 → `.?AUEntityListPanel_EntityMouseEnter
    /// @Ui@Game@@`, handler slot 0x8a22a0 [O, REA]) reads the row's `tag`
    /// (0x63f580), takes the entity of its number (0x63d810 → 0x750f50,
    /// xEntity::Find) and calls HintPanel 0x5c4dd0 with (entity, 0, 0),
    /// the interface times and no class flag [O]. A row naming no living
    /// entity (the graveyard's dead heroes, looked up by name in the
    /// kingdoms' records) shows nothing here [I], nor does the port
    /// light the entity's bar (0x5ad930) [I].
    fn list_entity_at(&self) -> Option<Id> {
        let (x, y) = self.panels.cursor;
        fn lists<'a>(c: &'a m2_ui::Component, out: &mut Vec<&'a str>) {
            if !c.visible() {
                return;
            }
            if c.events.iter().any(|(e, a)| e == "MT_ITEM_MOUSEENTER" && a == "EntityListPanel_EntityMouseEnter") {
                out.push(&c.name);
            }
            for k in &c.children {
                lists(k, out);
            }
        }
        let mut names = Vec::new();
        lists(&self.win.root, &mut names);
        // Rows found as a click finds them (list_item_at), the party
        // members as party_member_at.
        let tag = names
            .iter()
            .find_map(|l| {
                let i = self.win.list_item_at(l, x, y)?;
                let list = self.win.root.find(l)?;
                Some(list.children.iter().filter(|c| c.name.starts_with("item") && c.name[4..].chars().all(|ch| ch.is_ascii_digit())).nth(i)?.props.str("tag"))
            })
            .or_else(|| {
                let (i, n) = self.party_member_at(x, y)?;
                let list = self.win.root.find("party_LIST")?;
                let row = list.children.iter().filter(|c| c.name.starts_with("item") && c.name[4..].chars().all(|ch| ch.is_ascii_digit())).nth(i)?;
                Some(row.find(&format!("party_member_{n}"))?.props.str("tag"))
            })?;
        let digits: String = tag.trim().chars().take_while(|ch| ch.is_ascii_digit()).collect();
        digits.parse().ok()
    }

    /// The hint of an entity row: its name and `#<raw>_desc`, as the
    /// world's, for a living entity not under the fog (0x5c4dd0's test);
    /// one inside a building keeps it [I].
    fn list_entity_hint(gui: &Gui, w: &World, id: Id) -> Option<[String; 5]> {
        let e = w.ents.get(&id).filter(|e| e.alive)?;
        if !w.seen(e) {
            return None;
        }
        let name = strip_tags(&crate::panels::entity_name(gui, &e.def.name));
        let desc = gui.loc.get(&format!("#{}_desc", e.def.name)).map(str::to_owned).unwrap_or_default();
        (!name.is_empty()).then(|| [name, String::new(), desc, String::new(), String::new()])
    }

    /// What the hint panel would show for a world entity: its name and
    /// `#<raw>_desc` [I: the text is the port's reading of HintPanel
    /// 0x5c4dd0]. 0x5c4dd0 skips an entity under the fog (eFog +0x68) or of
    /// selection class 0x80 / 0x100 (0x43d120), and from the world hover
    /// (0x625060 pushes (1, 1) [O, REA instructions at 0x625630]) also one
    /// whose class result has its flag byte clear; the port's pick has
    /// neither class [I], so only the fog test is kept.
    fn entity_hint(gui: &Gui, w: &World, id: Id) -> Option<[String; 5]> {
        let e = w.ents.get(&id)?;
        if !e.visible() || !w.seen(e) {
            return None;
        }
        let name = strip_tags(&crate::panels::entity_name(gui, &e.def.name));
        let desc = gui.loc.get(&format!("#{}_desc", e.def.name)).map(str::to_owned).unwrap_or_default();
        (!name.is_empty()).then(|| [name, String::new(), desc, String::new(), String::new()])
    }

    /// The hint panel (`PANEL_hint`, HintPanel 0x5c4260/0x5c4dd0): a
    /// control's hint at once, held 0.1 s after the cursor leaves
    /// (`pretime_interface 0`, `holdtime_interface 0.1`); a world entity's
    /// after 0.1 s on it, held 0.2 s (`pretime_entity`, `holdtime_entity`,
    /// `/set/ui_hint_panel.set`) [O].
    fn fill_hint_panel(&mut self, gui: &Gui, vfs: &Vfs, w: &World) {
        let now = std::time::Instant::now();
        let mut rows = Vec::new();
        let (src, content) = match self.control_hint(gui, w) {
            Some((i, c)) => (Some(HintSrc::Control(i)), Some(c)),
            None => match self.tag_hint(gui, w) {
                Some((k, c, r)) => {
                    rows = r;
                    (Some(HintSrc::Tag(k)), Some(c))
                }
                None => match self.list_hover.and_then(|id| Hud::list_entity_hint(gui, w, id).map(|c| (id, c))) {
                    Some((id, c)) => (Some(HintSrc::ListEntity(id)), Some(c)),
                    None => match self.hovered.and_then(|id| Hud::entity_hint(gui, w, id).map(|c| (id, c))).or_else(|| self.hovered_site.and_then(|id| Hud::zone_hint(gui, w, id).map(|c| (id, c)))) {
                        Some((id, c)) => (Some(HintSrc::Entity(id)), Some(c)),
                        None => (None, None),
                    },
                },
            },
        };
        if self.hint_pending.as_ref().map(|p| p.0) != src {
            self.hint_pending = src.map(|s| (s, now));
        }
        let ready = match (&self.hint_pending, &content) {
            (Some((s, since)), Some(_)) => now.duration_since(*since).as_secs_f32() >= s.pretime(),
            _ => false,
        };
        if let (true, Some(c), Some(s)) = (ready, content, src) {
            let win = &mut self.win;
            let [header, hotkey, primary, extra, footer] = c;
            win.set_var("hint_header_name", Value::Str(header));
            win.set_var("hint_header_hotkey_text", Value::Str(hotkey));
            win.set_var("hint_primary_about_text", Value::Str(primary));
            win.set_var("hint_secondary_text", Value::Str(extra));
            win.set_var("hint_footer_text", Value::Str(footer));
            win.fill_list(gui, vfs, "defence_LIST", &rows, None, None);
            set_panel_visible(win, "PANEL_hint", true);
            self.hint_shown = Some((s, now));
            return;
        }
        // Nothing (yet): the last hint stays for its hold time.
        let held = self.hint_shown.as_ref().is_some_and(|(s, at)| now.duration_since(*at).as_secs_f32() < s.holdtime());
        if !held {
            self.hint_shown = None;
            set_panel_visible(&mut self.win, "PANEL_hint", false);
        }
    }
}

/// The selection panel through the layout's aliases (0x5d8690): name,
/// `IMG_<raw>` picture, health, mana, level with the experience bar, gold
/// and what it is doing; a flag shows its reward.
fn fill_selection(win: &mut Window, w: &World, sel: Option<Id>) {
    let flag = sel.and_then(|id| w.flags.iter().find(|f| f.id == id));
    let e = sel.and_then(|id| w.ents.get(&id));
    set_selection_visible(win, e.is_some() || flag.is_some());
    let v = |win: &mut Window, k: &str, x: Value| {
        win.set_var(k, x);
    };
    if let Some(f) = flag {
        // 0x43cb10 gives a flag (type 0x10) a blank KingdomDescriptor:
        // 0x63cb50 finds no kingdom and answers WHITE [I: the flag's
        // type code was read, not run].
        v(win, "PANEL_banner_color", Value::Str("WHITE".into()));
        v(win, "select_obj_name", Value::Str(flag_name(f.kind).into()));
        v(win, "select_obj_hp_text", Value::Str(String::new()));
        v(win, "select_obj_hp_pbar_value", Value::Int(100));
        v(win, "select_obj_gold_text", Value::Str(format!("{}", f.reward as i64)));
        v(win, "select_obj_gold_panel_visible", Value::Bool(true));
        v(win, "select_obj_task_text", Value::Str("Reward".into()));
        v(win, "select_obj_lvl_text", Value::Str(String::new()));
        v(win, "select_obj_lvl_pbar_value", Value::Int(0));
        v(win, "select_obj_mana_panel_visible", Value::Bool(false));
        v(win, "BUT_hero_info_vis", Value::Bool(false));
        for n in ["panel_target", "marker_lord_status", "marker_leader_status"] {
            set_visible(win, n, false);
        }
        return;
    }
    let Some(e) = e else { return };
    // 0x5d8690: `PANEL_banner_color` (the M2_INFOPANEL_STRIPE ribbon) is
    // the selection's kingdom colour written "0x%x" (0x63cb50 → 0x63cb00,
    // format at 0x8ac654, the kingdom's +0xf4), WHITE without a kingdom.
    // The player's 0xff6cabff turns the grey stripe (58, 58, 58) into the
    // real castle's (24, 39, 58) [R].
    let banner = e.kingdom.and_then(|k| w.kingdoms.list.get(k)).map_or_else(|| "WHITE".to_owned(), |k| format!("0x{:x}", k.color));
    v(win, "PANEL_banner_color", Value::Str(banner));
    v(win, "select_obj_name", Value::Str(pretty(&e.def.name)));
    v(win, "select_obj_img", Value::Str(format!("IMG_{}", e.def.name)));
    v(win, "select_obj_hp_panel_visible", Value::Bool(true));
    v(win, "select_obj_hp_pbar_value", Value::Int(crate::bars::percent(e.hp, e.max_hp)));
    v(win, "select_obj_hp_text", Value::Str(hp_text(e.hp, e.max_hp)));
    let f = &e.fighter;
    v(win, "select_obj_mana_panel_visible", Value::Bool(f.has_mana));
    if f.has_mana {
        v(win, "select_obj_mana_pbar_value", Value::Int(crate::bars::percent(f.mana, f.max_mana)));
        v(win, "select_obj_mana_text", Value::Str(format!("{}/{}", f.mana.max(0.0).round() as i64, f.max_mana.round() as i64)));
    }
    set_visible(win, "panel_target", false);
    // 0x5d8690: `infopanel_marker_leader_status` for a unit that leads a
    // party (0x43d050), `infopanel_marker_lord_status` for a lord (the
    // selection's +0xb flag).
    let leader = e.is_unit() && w.heroes.parties.iter().any(|p| p.leader() == Some(e.id));
    let lord = e.is_unit() && w.lord_id(e.id).is_some();
    v(win, "infopanel_marker_leader_status", Value::Bool(leader));
    v(win, "infopanel_marker_lord_status", Value::Bool(lord));
    set_visible(win, "marker_leader_status", leader);
    set_visible(win, "marker_lord_status", lord);
    v(win, "PANEL_RIP", Value::Bool(!e.alive));
    // The selection item's relation to the player (0x42a650: 3 own, 1 at
    // war) gates the info button and the gold box.
    let own = e.kingdom.is_some() && e.kingdom == w.player;
    let enemy = ai::at_war(w, w.player, e.kingdom);
    let hero = e.is_unit() && e.has_class("hero");
    // BUT_hero_info_vis [O, REA procedure_assembly 0x5d7c30 / 0x5d3f30]:
    // a building's when the item is own (`*item == 3`) and the building
    // carries the `building` class (0x572160, tag 0xacb730); a unit's when
    // it is a hero or a taxer (0x572060 / 0x572080, tags 0xacb734 /
    // 0xacb754) of the player's own kingdom (0x557550 relation 3).
    let info = if e.is_unit() { (hero || e.has_class("taxer")) && own } else { own && e.has_class("building") };
    v(win, "BUT_hero_info_vis", Value::Bool(info));
    // Buildings show their income in green (0x5d7c30).
    // The castle keeps the kingdom's treasury: its panel shows that sum
    // (the real game's castle reads the treasury, 6900 when the top bar
    // did).
    // A unit's box shows both cards, tax + personal (0x5d414c..0x5d4186
    // sums card +0x44 and card +0x48; 0x5d4641 prints it; REA
    // read_function_instructions
    // ev_9a5d1baa6f236cd898c3523f4e3c7a61de80c20f2868a30bb18f7f82dac92c9e).
    let held = if e.has_class("castle") && e.kingdom.is_some() {
        w.treasury(e.kingdom)
    } else if e.is_unit() {
        m2_sim::num::st(e.tax_gold as f64 + e.gold as f64)
    } else {
        e.gold
    };
    // 0x5d7c30: the money held, then `<green>+N</green>` with the
    // building's daily income (TreasuresGenerator 0x724bd0(0): per_day
    // with the kingdom's bonus, 0x724ab0) when above zero (the real
    // castle: "6900" and "+50").
    let income = match (e.generator, e.kingdom.and_then(|k| w.kingdoms.list.get(k))) {
        (Some(g), Some(k)) if e.alive && !e.in_build => m2_game::economy::income::income_with_bonus(g.per_day[0], k.clone().income_bonus(w.now())),
        _ => 0.0,
    };
    let mut gold = format!("{}", held as i64);
    if income > 0.0 {
        gold.push_str(&format!("<green>+{}</green>", income as i64));
    }
    v(win, "select_obj_gold_text", Value::Str(gold));
    // The gold box [O, 0x5d7c30 / 0x5d3f30]: a building's when it has a
    // cash machine (Building +0x7c) and is not at war with the player
    // (0x557550 relation 1); a unit's when it has a purse (0x415170). Both
    // also need ui_modes' `b_cash` (Hud::update applies it).
    v(win, "select_obj_gold_panel_visible", Value::Bool(e.is_unit() || !enemy));
    let task = if !e.alive {
        "Dead".to_owned()
    } else if let Some(u) = &e.unit {
        if e.inside.is_some() {
            "In a building".to_owned()
        } else {
            u.task.as_ref().map(|t| ai::label(t.kind).to_owned()).unwrap_or_default()
        }
    } else {
        // A finished building with nothing to train shows no task line
        // (the real castle's panel, compared in docs/visual-compare.md).
        let queued = e.hire.first().map(|o| format!("Training {} ({}%), {} queued", pretty(&o.name), (o.progress * 100.0) as i32, e.hire.len()));
        if e.in_build {
            format!("Under construction ({}%)", (e.hp / e.max_hp * 100.0) as i32)
        } else if let Some(q) = queued {
            q
        } else {
            String::new()
        }
    };
    // A building's task line is the empty string 0xa1274c and its task
    // marker panel is hidden (0x5d7c30: `panel_marker_task_vis` false) [O];
    // the production line below shows the training instead.
    v(win, "select_obj_task_text", Value::Str(if e.is_unit() { task } else { String::new() }));
    // The production line (bar and queue slots) only while something is
    // trained: the real castle's panel shows none of it when idle.
    set_visible(win, "panel_production", e.alive && !e.hire.is_empty());
    // The level bar and caption: never on a building (0x5d7c30 sets
    // `select_obj_lvl_panel_visible` / `select_obj_lvl_visible` false), on
    // a unit only for a hero (0x5d3f30: both from 0x572060) [O]. The task
    // marker panel: a hero, a monster or a citizen (0x572060, 0x5725a0,
    // tag 0xacb738) [O].
    let lvl_vis = hero;
    v(win, "select_obj_lvl_panel_visible", Value::Bool(lvl_vis));
    v(win, "select_obj_lvl_pbar_visible", Value::Bool(lvl_vis));
    v(win, "select_obj_lvl_visible", Value::Bool(lvl_vis));
    set_visible(win, "panel_obj_lvl", lvl_vis);
    let task_vis = e.is_unit() && (hero || e.has_class("monster") || e.has_class("citizen"));
    v(win, "panel_marker_task_vis", Value::Bool(task_vis));
    set_visible(win, "panel_task_fr2", task_vis);
    // The marker's image (0x5d3f30): the current task's icon, then
    // `img_state_homeless` over it for a hero whose purse has no home
    // (+0x58 == 0) [O].
    if e.is_unit() {
        let task_icon = task_icon(e);
        let marker = if hero && e.home.is_none() {
            "img_state_homeless".to_owned()
        } else {
            task_icon.unwrap_or_default()
        };
        v(win, "panel_marker_task", Value::Str(marker));
    }
    // 0x5d3f30: a unit's level is its Level extender's (index 0x46e960,
    // +0x1c), the same one the entity card reads (0x46ebc0 in 0x5da300),
    // written `#uiLevel ` + the number (0x63e170) [O exe decompile-all].
    let (lvl, pc) = if e.is_unit() { (f.level.level.max(1) as i64, crate::panels::exp_percent(f.level.level, f.level.exp)) } else { (e.upgrade.unwrap_or(0) + 1, 100) };
    v(win, "select_obj_lvl_text", Value::Str(format!("Level {lvl}")));
    v(win, "select_obj_lvl_pbar_value", Value::Int(pc));
}

/// A unit's current task's icon (the task's vfunc +0x1c). The tasks that
/// name an icon return `IMG_<Type>Task` (0x50af60, 0x50d100, 0x50e8e0,
/// 0x50f560, 0x510450, 0x529a70, 0x5131d0, 0x509a50, 0x516950, 0x519890,
/// 0x51bff0, 0x51ddc0 and the Theft and UndergoTreatment ones) [O]; the
/// others none [I]. The flag quests return `IMG_<Type>` too (0x5068d0
/// IMG_AttackQuest, 0x504de0 IMG_ExploreQuest, 0x5033f0 IMG_ProtectQuest)
/// [O; R run 44072: IMG_ExploreQuest, IMG_GoSafetyBuildingTask in the hero
/// list]. SearchAdventure with a sub-task (+0x5b4) passes on the
/// sub-task's icon; the port keeps its own [I].
pub fn task_icon(e: &crate::world::Ent) -> Option<String> {
    const TASK_ICONS: [&str; 17] = [
        "AttackEntityInZoneTask", "AttackEntityTask", "BuffEntityTask", "CastingTask", "CollectDutyTask", "CollectLootTask", "GoSafetyBuildingTask",
        "HealEntityTask", "PayDutyTask", "PurchaseTask", "RepairBuildingTask", "SearchAdventureTask", "TheftTask", "UndergoTreatmentTask",
        "AttackQuest", "ExploreQuest", "ProtectQuest",
    ];
    e.unit
        .as_ref()
        .and_then(|u| u.task.as_ref())
        .and_then(|t| m2_game::tasks::framework::TaskKind::from_name(&format!("{:?}", t.kind)))
        .map(|k| k.type_name())
        .filter(|n| TASK_ICONS.contains(n))
        .map(|n| format!("IMG_{n}"))
}

/// The action panel: the dynamic control group shown for the selection.
#[derive(Debug, Clone, Default)]
pub struct ActionMenu {
    /// The building or flag the group acts on.
    pub owner: Option<Id>,
    /// The group shown (`castle_main`, `castle_build_guild`...).
    pub group: String,
    /// Its controls, in the order of `place_but_action`'s children.
    pub controls: Vec<ControlDef>,
    /// A building site's centre and the castle that builds on it.
    pub site: Option<((f32, f32), Id)>,
}

/// The `<raw>_main` group of a selection (0x622a10), `flag_main` for a flag.
pub fn main_group(w: &World, id: Id) -> Option<String> {
    if w.flags.iter().any(|f| f.id == id && Some(f.kingdom) == w.player) {
        return Some("flag_main".into());
    }
    // A building site (0x622b10): `<kind>_zone_main` (the game first tries
    // `<kind>_zone_<castle>_main`, see `Hud::update_menu`).
    if let Some(kind) = w.site_kind(id) {
        return Some(format!("{kind}_zone_main"));
    }
    let e = w.ents.get(&id)?;
    // A hero of the player's: its class menu (`hero_warrior_main`, the
    // class upgrades) [I: the group name is the def's, as for buildings].
    let mine = e.alive && e.kingdom.is_some() && e.kingdom == w.player;
    (mine && (e.kind == Kind::Building || e.has_class("hero"))).then(|| format!("{}_main", e.def.name.to_ascii_lowercase()))
}

/// A control's state from its `stateAction` (the Check*Action classes,
/// see `world::build`). State actions of systems this build does not run
/// (research, spells, parties) leave the button greyed.
pub fn control_state(w: &World, owner: Id, c: &ControlDef) -> OfferState {
    match c.state_action.as_deref() {
        None => OfferState { offer: Offer::Active, cost: None },
        Some("CheckBuildAvailableAction") => w.build_offer(owner, &c.userdata),
        Some("CheckBuildUpgradebleAction") => w.upgrade_offer(owner),
        // The smithy's variant (vt 0x8a9a4c, execute 0x622300) runs the same
        // 0x6026c0; when that shows the button and the smithy's upgrade
        // (+0x208, 0x602670) is 2, it asks the store for plate_4,
        // leather_4, cloth_4, bows_4, staffs_4, swords_4 (0x484ae0(n, 1)) and,
        // none allowed, it passes 0 on (read as the cost [O, REA
        // instructions ev_73e2d527…]); in run 69 (single_01, no tier-4
        // item allowed, all six answers 0) the button was hidden at
        // upgrade 2 (`BUTTONWITHTEXT_4_smithy_main_dynamic` visible 0, its
        // caption still 2500), so the 0 is the shown flag [R r69a-42184].
        Some("CheckBuildUpgradebleActionSmithy") => {
            let mut st = w.upgrade_offer(owner);
            let last = w.ents.get(&owner).is_some_and(|e| e.upgrade.unwrap_or(0) == 2);
            if st.offer != Offer::Hidden && last && !["plate_4", "leather_4", "cloth_4", "bows_4", "staffs_4", "swords_4"].iter().any(|n| crate::world::build::micropayment_shown(n)) {
                st = OfferState::HIDDEN;
            }
            st
        }
        Some("CheckRecruitAction") => w.hire_offer(owner, &c.userdata),
        Some("CheckInventionAction") => w.invent_check(owner, c.userdata.trim()),
        Some("CheckBuildInZoneAction") => w.site_offer(owner, c.userdata.trim()),
        Some("CheckUpgradeUnitAction") => w.unit_upgrade_offer(owner, c.userdata.trim()),
        // CheckBuildSpellAction (vt 0x8a9b24, execute 0x627c70): with
        // userdata it is CheckInventionAction (0x62a130 at 0xacf894), without
        // CheckActivateBuildSpellAction (0x6296d0 at 0xacf860). The button's
        // second appearance (no userdata) shows once the invention is made
        // [I: the appearance switch was not traced].
        Some("CheckBuildSpellAction") if !c.userdata.trim().is_empty() => w.invent_check(owner, c.userdata.trim()),
        Some("CheckBuildSpellAction" | "CheckActivateMTowerAction") => w.temp_action_offer(owner),
        Some("CheckGatherPartyAction") => {
            // 0x4f6800 → 0x4f64e0: the tavern can start a casting (the
            // party window, `bpanels`, then takes over); while it casts the
            // button reopens the window [I].
            let mine = w.ents.get(&owner).is_some_and(|t| t.kingdom.is_some() && t.kingdom == w.player);
            let casting = w.builder(owner).is_some_and(|b| b.casting);
            OfferState { offer: if mine && (casting || w.can_gather(owner)) { Offer::Active } else { Offer::Inactive }, cost: None }
        }
        Some("CheckGraveyardResurrectAction") => {
            // 0x620380: active iff the player has a dead hero; the price
            // is the window's (`bpanels`).
            let any = w.player.is_some_and(|k| !w.dead_heroes(k).is_empty());
            OfferState { offer: if any { Offer::Active } else { Offer::Inactive }, cost: None }
        }
        Some("CheckHallOfLordsOpenLordListAction") => {
            let k = w.ents.get(&owner).and_then(|h| h.kingdom).filter(|k| Some(*k) == w.player);
            let ok = k.is_some_and(|k| !w.ents[&owner].in_build && w.lords_present(k) < m2_game::lords::MAX_PRESENT && !w.lord_offers(k).is_empty());
            OfferState { offer: if ok { Offer::Active } else { Offer::Inactive }, cost: None }
        }
        Some("CheckMoneyAction") => {
            let need: f32 = c.userdata.trim().parse().unwrap_or(0.0);
            OfferState { offer: if w.treasury(w.player) >= need { Offer::Active } else { Offer::Inactive }, cost: None }
        }
        Some(_) => OfferState { offer: Offer::Inactive, cost: None },
    }
}

/// A BuildSpellAction button still researching its spell: it has
/// userdata and the owner building's lab has not invented it (0x644570).
fn spell_research(w: &World, owner: Id, userdata: &str) -> bool {
    let u = userdata.trim();
    !u.is_empty() && !w.invented_at(owner, u)
}

/// The flag type a `CreateFlagAction` button makes, by its name.
pub fn flag_button(name: &str) -> Option<FlagKind> {
    match name.to_ascii_lowercase().as_str() {
        "but_create_flag" => Some(FlagKind::Attack),
        "but_create_flag_protect" => Some(FlagKind::Protect),
        "but_create_flag_fear" => Some(FlagKind::Fear),
        "but_create_flag_explore" => Some(FlagKind::Explore),
        _ => None,
    }
}

pub fn flag_name(k: FlagKind) -> &'static str {
    match k {
        FlagKind::Attack => "Attack flag",
        FlagKind::Protect => "Protect flag",
        FlagKind::Fear => "Fear flag",
        FlagKind::Explore => "Explore flag",
    }
}


/// The minimap under the render fog map (0x5e1380): the fog sprite is
/// drawn over the map with the blend `2 * src * dst`. The recording (real
/// single_01, explored ground bright yellow, unexplored black) fits a fog
/// texel of colour (f, f, 0) for fog f [I: the disc colour is not traced],
/// so red and green are doubled by f and blue drops. `m` is the world
/// rectangle of the minimap, `rect` the fog map's.
pub fn fog_minimap(img: &Image, m: [f32; 4], fog: &[u8], rect: m2_render::fog::Rect) -> Image {
    let n = m2_render::fog::MAP_SIZE;
    let (w, h) = (img.width as usize, img.height as usize);
    let mut rgba = vec![0u8; w * h * 4];
    let (sx, sy) = ((rect.max[0] - rect.min[0]) / n as f32, (rect.max[1] - rect.min[1]) / n as f32);
    for y in 0..h {
        let wy = m[1] + (y as f32 + 0.5) / h as f32 * (m[3] - m[1]);
        let fy = (wy - rect.min[1]) / sy - 0.5;
        for x in 0..w {
            let wx = m[0] + (x as f32 + 0.5) / w as f32 * (m[2] - m[0]);
            let fx = (wx - rect.min[0]) / sx - 0.5;
            // Bilinear, clamped to the edge (the sampler clamps).
            let at = |i: i32, j: i32| fog[(j.clamp(0, n as i32 - 1) as usize) * n + i.clamp(0, n as i32 - 1) as usize] as f32 / 255.0;
            let (i0, j0) = (fx.floor(), fy.floor());
            let (tx, ty) = (fx - i0, fy - j0);
            let (i0, j0) = (i0 as i32, j0 as i32);
            let f = (at(i0, j0) * (1.0 - tx) + at(i0 + 1, j0) * tx) * (1.0 - ty) + (at(i0, j0 + 1) * (1.0 - tx) + at(i0 + 1, j0 + 1) * tx) * ty;
            let o = (y * w + x) * 4;
            rgba[o] = (img.rgba[o] as f32 * 2.0 * f).min(255.0) as u8;
            rgba[o + 1] = (img.rgba[o + 1] as f32 * 2.0 * f).min(255.0) as u8;
            rgba[o + 2] = 0;
            rgba[o + 3] = img.rgba[o + 3];
        }
    }
    Image { width: img.width, height: img.height, rgba }
}

/// A convex quad filled row by row (the painter draws rectangles only).
fn quad_fill(p: &[(f32, f32)], color: u32, clip: Rect) -> Vec<DrawCmd> {
    let (y0, y1) = p.iter().fold((f32::MAX, f32::MIN), |a, q| (a.0.min(q.1), a.1.max(q.1)));
    let mut out = Vec::new();
    let mut y = y0.max(clip.y as f32).floor();
    while y < y1.min((clip.y + clip.h) as f32) {
        let yc = y + 0.5;
        let mut xs = Vec::new();
        for i in 0..p.len() {
            let (a, b) = (p[i], p[(i + 1) % p.len()]);
            if (a.1 <= yc && b.1 > yc) || (b.1 <= yc && a.1 > yc) {
                xs.push(a.0 + (yc - a.1) / (b.1 - a.1) * (b.0 - a.0));
            }
        }
        if xs.len() >= 2 {
            let (l, r) = xs.iter().fold((f32::MAX, f32::MIN), |a, &x| (a.0.min(x), a.1.max(x)));
            out.push(DrawCmd::Fill { dst: [l, y, r, y + 1.0], color, clip });
        }
        y += 1.0;
    }
    out
}

/// A one-pixel line as small rectangles.
fn line(a: (f32, f32), b: (f32, f32), color: u32, clip: Rect) -> Vec<DrawCmd> {
    let n = ((b.0 - a.0).abs().max((b.1 - a.1).abs()).ceil() as usize).clamp(1, 2048);
    (0..=n)
        .map(|i| {
            let t = i as f32 / n as f32;
            let (x, y) = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
            DrawCmd::Fill { dst: [x.floor(), y.floor(), x.floor() + 1.0, y.floor() + 1.0], color, clip }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn perk_hint_rows() {
        use m2_game::combat::PerkBlock;
        use m2_sim::combat::Channel;
        assert_eq!(perk_of_tag("perk{BerserkRage}"), Some("BerserkRage"));
        assert_eq!(perk_of_tag("name{x}"), None);
        let rows = perk_rows(&[PerkBlock::Skill(Channel::Melee, 5.7), PerkBlock::Resistance(Channel::Magic, -3.0), PerkBlock::Speed(1.5), PerkBlock::Resistance(Channel::Melee, 0.4)]);
        let text: Vec<String> = rows.iter().map(|r| format!("{:?}", r.vars[1].1)).collect();
        assert_eq!(rows.len(), 3);
        assert!(text[0].contains("<green>* 1.5</green>") && text[1].contains("<green>+5</green>") && text[2].contains("<red>-3</red>"), "{text:?}");
    }
    use m2_ui::MouseButton;

    /// ui_hint_panel.set: controls at once, held 0.1 s; entities after
    /// 0.1 s, held 0.2 s.
    #[test]
    fn hint_panel_times() {
        assert_eq!((HintSrc::Control(0).pretime(), HintSrc::Control(0).holdtime()), (0.0, 0.1));
        assert_eq!((HintSrc::Entity(1).pretime(), HintSrc::Entity(1).holdtime()), (0.1, 0.2));
    }

    #[test]
    fn minimap_ping_grows_and_fades() {
        let mut p = Ping { id: 1, at: (0.0, 0.0), r: 0.0, shrinking: false };
        assert_eq!(p.color() >> 24, 192);
        let mut steps = 0;
        while p.step() {
            steps += 1;
        }
        assert_eq!(steps, 51, "26 steps up (the 26th clamps to 50), 25 down to 0");
        p.r = 50.0;
        assert_eq!(p.color(), 0x20ff_0000);
    }

    /// The HUD's pause button and minimap answer clicks; the open map does
    /// not belong to the HUD, so a click there falls through to the world.
    #[test]
    fn install_hud_clicks() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let gui = Gui::load(&vfs).unwrap();
        let mut hud = Hud::new(&gui, &vfs, 1280, 720).unwrap();
        hud.load_minimap(&vfs, "map/single_missions/single_01", [-150.5, -200.5, 150.5, 200.5]);
        assert!(hud.minimap.is_some());
        let press = |hud: &mut Hud, x: i32, y: i32| {
            let mut acts = Vec::new();
            let mut over = false;
            for i in [Input::Move { x, y }, Input::Down { x, y, button: MouseButton::Left }, Input::Up { x, y, button: MouseButton::Left }] {
                let (evs, o) = hud.input(i);
                over |= o;
                acts.extend(evs.iter().map(|e| hud.action(e)).filter(|a| *a != HudAction::None));
            }
            (acts, over)
        };
        let r = hud.win.root.find("BUT_pause_big").unwrap().frame;
        let (acts, over) = press(&mut hud, r.x + r.w / 2, r.y + r.h / 2);
        assert!(over);
        assert_eq!(acts, [HudAction::TogglePause]);
        let r = hud.win.root.find("PANEL_minimap").unwrap().frame;
        let (x, y) = (r.x + r.w / 2, r.y + r.h / 3);
        let (acts, _) = press(&mut hud, x, y);
        assert_eq!(acts, [HudAction::Minimap]);
        let (wx, wy) = hud.minimap_to_world(x, y).unwrap();
        assert!(wx.abs() < 2.0 && (-80.0..-50.0).contains(&wy), "({wx}, {wy})");
        let (acts, over) = press(&mut hud, 640, 300);
        assert!(!over && acts.is_empty());
    }

    /// The entity card's tax counters start at the captions the kingdom
    /// takes at their first sync (`HUD_TAXER_CAP` / `HUD_BUILDING_CAP`), and a
    /// step sends the new caption as ChangeMin{Duty,Collect}MoneyUserAction.
    #[test]
    fn install_tax_cap_counters() {
        use m2_game::economy::kingdom::{HUD_BUILDING_CAP, HUD_TAXER_CAP};
        let Some(vfs) = m2_game::install::vfs() else { return };
        let gui = Gui::load(&vfs).unwrap();
        let mut hud = Hud::new(&gui, &vfs, 1280, 720).unwrap();
        let val = |hud: &Hud, n: &str| atof_prefix(&hud.win.root.find(n).unwrap().props.str("value"));
        assert_eq!((val(&hud, "COUNTER_taxer_cap"), val(&hud, "COUNTER_building_cap")), (HUD_TAXER_CAP, HUD_BUILDING_CAP));
        hud.win.root.find_mut("COUNTER_building_cap").unwrap().props.set("value", Value::Str("150$".into()));
        let ev = UiEvent::Message { action: Some("TaxCapCounter".into()), message: "MT_MOUSELCLICK".into(), component: "COUNTER_building_cap".into() };
        assert_eq!(hud.action(&ev), HudAction::Command(Command::MinMoney { collect: true, value: 150.0 }));
        assert_eq!(atof_prefix(" 7.5abc"), 7.5);
    }

    /// The selection's ribbon takes its kingdom's colour (0x5d8690).
    #[test]
    fn install_selection_banner_is_the_kingdom_colour() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let gui = Gui::load(&vfs).unwrap();
        let mut win = gui.window(&vfs, "GAME_WINDOW").unwrap();
        win.layout(1280, 720);
        let vfs = std::sync::Arc::new(vfs);
        let w = World::load(vfs.clone(), "map/single_missions/single_01", 0.0, 1).unwrap();
        let castle = w.ents.values().find(|e| e.has_class("castle") && e.kingdom == w.player).unwrap();
        let color = w.kingdoms.list[castle.kingdom.unwrap()].color;
        fill_selection(&mut win, &w, Some(castle.id));
        let c = win.root.find("PANEL_banner").unwrap();
        assert_eq!(c.props.str("color"), format!("0x{color:x}"));
        assert_eq!(gui.skin.color(&c.props.str("color")), Some(color));
    }

    /// 0x5d7c30 / 0x5d3f30 [O]: no level bar or task marker on a building,
    /// its info button only when own; a hero shows both and its info
    /// button, a monster's lair (at war) neither gold box nor info button.
    #[test]
    fn install_selection_rows_by_kind() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let gui = Gui::load(&vfs).unwrap();
        let mut win = gui.window(&vfs, "GAME_WINDOW").unwrap();
        win.layout(1280, 720);
        let vfs = std::sync::Arc::new(vfs);
        let mut w = World::load(vfs.clone(), "map/single_missions/single_01", 0.0, 1).unwrap();
        w.quant(crate::world::TICK_MS);
        let k = w.player.unwrap();
        let c = w.ents[&w.player_castle().unwrap()].pos;
        let guild = w.spawn_building_at("guild_warrior", m2_sim::loco::V2::new(c.x - 20.0, c.y), m2_sim::loco::V2::new(1.0, 0.0), Some(k)).unwrap();
        let hero = w.spawn_unit_at("hero_warrior", m2_sim::loco::V2::new(c.x + 12.0, c.y), Some(k), None).unwrap();
        let lair = w.ents.values().find(|e| e.alive && e.def.name.starts_with("logovo")).unwrap().id;
        let vis = |win: &Window, n: &str| win.root.find(n).unwrap().props.bool("visible");
        let txt = |win: &Window, n: &str, p: &str| win.root.find(n).unwrap().props.str(p);
        fill_selection(&mut win, &w, Some(guild));
        assert!(!vis(&win, "panel_obj_lvl") && !vis(&win, "panel_task_fr2"));
        assert!(vis(&win, "BUT_hero_info") && vis(&win, "panel_obj_gold"));
        assert_eq!(txt(&win, "obj_task_text", "caption"), "");
        fill_selection(&mut win, &w, Some(hero));
        assert!(vis(&win, "panel_obj_lvl") && vis(&win, "panel_task_fr2") && vis(&win, "BUT_hero_info"));
        fill_selection(&mut win, &w, Some(lair));
        assert!(!vis(&win, "BUT_hero_info") && !vis(&win, "panel_obj_gold") && !vis(&win, "panel_obj_lvl"));
    }

    /// The hero's panel through Hud::fill_panels: "<name> - <class>", the
    /// task line localized from `#ai_<Type>Task`, its worn items in
    /// `LIST_items` [O: 0x5d3f30, 0x63e220, 0x5d7350].
    #[test]
    fn install_hero_panel_name_task_items() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let mut gui = Gui::load(&vfs).unwrap();
        let vfs = std::sync::Arc::new(vfs);
        let mut w = World::load(vfs.clone(), "map/single_missions/single_01", 0.0, 1).unwrap();
        w.quant(crate::world::TICK_MS);
        let k = w.player.unwrap();
        let c = w.ents[&w.player_castle().unwrap()].pos;
        let hero = w.spawn_unit_at("hero_hunter", m2_sim::loco::V2::new(c.x + 12.0, c.y), Some(k), None).unwrap();
        for _ in 0..40 {
            w.quant(crate::world::TICK_MS);
        }
        let mut hud = Hud::new(&gui, &vfs, 1280, 720).unwrap();
        hud.sel = Some(hero);
        hud.update(&w, Some(hero));
        hud.fill_panels(&mut gui, &vfs, &w);
        let class = strip_tags(&crate::panels::entity_name(&gui, "hero_hunter"));
        let name = hud.win.root.find("sel_obj_name").unwrap().props.str("caption");
        assert!(name.ends_with(&format!(" - {class}")), "{name:?}");
        let task = hud.win.root.find("obj_task_text").unwrap().props.str("caption");
        assert!(!task.is_empty() && !task.starts_with('#'), "{task:?} {:?}", w.ents[&hero].unit.as_ref().and_then(|u| u.task.as_ref()).map(|t| t.kind));
        let rows = crate::panels::Panels::inventory_lists(&gui, &w, hero)[0].clone();
        let icons: Vec<String> = rows.iter().filter_map(|r| r.vars.iter().find(|v| v.0 == "obj_icon").map(|v| format!("{:?}", v.1))).collect();
        assert!(icons[0].contains("img_bow0") && icons[1].contains("img_leather0"), "the unit_decour gui_name icons: {icons:?}");
        let items = hud.win.root.find("LIST_items").unwrap();
        assert!(items.children.iter().any(|c| c.name.starts_with("item")), "no worn items: {:?}", w.ents[&hero].fighter.items);
        assert!(hud.win.root.find("inventory_items_container").unwrap().props.bool("visible"));
    }

    /// The result screen plays the win or lose movie full screen under the
    /// aftermath window (0x62e0c0).
    #[test]
    fn install_aftermath_plays_the_result_movie() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let mut gui = Gui::load(&vfs).unwrap();
        let vfs = std::sync::Arc::new(vfs);
        let w = World::load(vfs.clone(), "map/single_missions/single_01", 0.0, 1).unwrap();
        for victory in [true, false] {
            let mut hud = Hud::new(&gui, &vfs, 1280, 720).unwrap();
            hud.finish(&gui, &vfs, victory, &[], false).unwrap();
            assert!(hud.aftermath_movie.is_some(), "victory {victory}");
            let img = hud.advance_movie(0.04).expect("a first picture");
            assert_eq!((img.width, img.height), (1024, 576));
            let list = hud.draw(&mut gui, &vfs, &w, None);
            assert!(list.cmds.iter().any(|c| matches!(c, DrawCmd::Image { key, .. } if key == AFTERMATH_MOVIE)));
        }
    }

    /// The real victory screen at 1280x725 [R run lords13-6436, 24_dark_mage
    /// won by `win`, record_guitree.js "after"]: "Victory!", the seven row
    /// names in `param_LIST`, one column ("Majesty") with the numbers,
    /// Proceed and Replay.
    #[test]
    fn install_aftermath_matches_run_lords13() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let gui = Gui::load(&vfs).unwrap();
        let mut hud = Hud::new(&gui, &vfs, 1280, 725).unwrap();
        let s = crate::stats::KingdomStats { days: 10, money: 49072.0, own_heroes: 0, enemy_heroes: 0, monsters: 13, own_buildings: 2, enemy_buildings: 0 };
        hud.finish(&gui, &vfs, true, &[("Majesty".into(), 0xffffffff, s)], false).unwrap();
        let win = hud.aftermath.as_mut().unwrap();
        win.layout(1280, 725);
        let c = |n: &str| win.root.find(n).unwrap_or_else(|| panic!("{n}"));
        let rect = |c: &m2_ui::Component| (c.client.x, c.client.y, c.client.w, c.client.h);
        let text = |c: &m2_ui::Component| gui.loc.resolve(&c.props.str("caption")).to_string();
        assert_eq!(text(c("win_title_text")), "Victory!");
        assert!(c("win_title_fr").props.str("texture").eq_ignore_ascii_case("aftermath_win"));
        assert_eq!(rect(c("param_LIST")), (152, 243, 300, 205));
        let rows: Vec<(String, (i32, i32, i32, i32))> = c("param_LIST")
            .children
            .iter()
            .filter(|x| x.visible() && x.name.strip_prefix("item").is_some_and(|n| n.parse::<usize>().is_ok()))
            .map(|r| (text(r.find("list_text").unwrap()), rect(r)))
            .collect();
        let want = ["Days Passed:", "Accumulated Gold:", "Your Heroes Killed:", "Enemy Heroes Killed:", "Monsters Killed:", "Your Buildings Destroyed:", "Enemy Buildings Destroyed:"];
        assert_eq!(rows.len(), 7);
        for (i, (t, r)) in rows.iter().enumerate() {
            assert_eq!(t, &format!("<font face=\"minion_med_caption_c\">{}</font>", want[i]));
            assert_eq!(*r, (152, 243 + 30 * i as i32, 300, 25));
        }
        assert!(c("TMP_LIST_STATISTIC1").visible() && !c("TMP_LIST_STATISTIC2").visible());
        assert_eq!(text(c("statistic_text1")), "Majesty");
        let vals: Vec<String> = (1..=7).map(|j| text(c(&format!("statistic_caption_pos{j}")))).collect();
        assert_eq!(vals, ["10", "49072", "0", "0", "13", "2", "0"]);
        assert_eq!(rect(c("statistic_caption_pos1")), (467, 242, 150, 25));
        // The dump's frame is `left - left_border` (borders 5): the game's
        // (784, 507) is a left / top of (789, 512).
        assert_eq!(rect(c("but_proceed")), (789, 512, 150, 25));
        assert!(c("but_replay").visible());
    }

    /// The real defeat screen at 3840x2160 [R run r71-43096, single_01
    /// lost when the castle fell, record_guitree.js "magic-heal3" with
    /// AftermathWindow on top]: "Defeat" over `aftermath_lose`, the seven
    /// rows, one column ("Majesty": 14 days, 97050 gold, 0, 11, 1, 5, 0),
    /// Proceed and Replay, at the game's places.
    #[test]
    fn install_aftermath_defeat_matches_run_71() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let gui = Gui::load(&vfs).unwrap();
        let mut hud = Hud::new(&gui, &vfs, 3840, 2160).unwrap();
        let s = crate::stats::KingdomStats { days: 14, money: 97050.0, own_heroes: 0, enemy_heroes: 11, monsters: 1, own_buildings: 5, enemy_buildings: 0 };
        hud.finish(&gui, &vfs, false, &[("Majesty".into(), 0xffffffff, s)], false).unwrap();
        let win = hud.aftermath.as_mut().unwrap();
        win.layout(3840, 2160);
        let c = |n: &str| win.root.find(n).unwrap_or_else(|| panic!("{n}"));
        let rect = |c: &m2_ui::Component| (c.client.x, c.client.y, c.client.w, c.client.h);
        let text = |c: &m2_ui::Component| gui.loc.resolve(&c.props.str("caption")).to_string();
        assert_eq!(text(c("win_title_text")), "Defeat");
        assert!(c("win_title_fr").props.str("texture").eq_ignore_ascii_case("aftermath_lose"));
        assert_eq!(rect(c("param_LIST")), (1432, 961, 300, 205));
        let rows: Vec<(i32, i32)> = c("param_LIST")
            .children
            .iter()
            .filter(|x| x.visible() && x.name.strip_prefix("item").is_some_and(|n| n.parse::<usize>().is_ok()))
            .map(|r| (r.client.x, r.client.y))
            .collect();
        assert_eq!(rows, (0..7).map(|i| (1432, 961 + 30 * i)).collect::<Vec<_>>());
        assert_eq!(text(c("statistic_text1")), "Majesty");
        let vals: Vec<String> = (1..=7).map(|j| text(c(&format!("statistic_caption_pos{j}")))).collect();
        assert_eq!(vals, ["14", "97050", "0", "11", "1", "5", "0"]);
        assert_eq!(rect(c("statistic_caption_pos1")), (1747, 960, 150, 25));
        // Frames in the dump are `left - left_border` (5): (2064, 1225)
        // and (1614, 1225) are lefts / tops of (2069, 1230) and (1619, 1230).
        assert_eq!(rect(c("but_proceed")), (2069, 1230, 150, 25));
        assert_eq!(rect(c("but_replay")), (1619, 1230, 150, 25));
    }

    /// but_entity_index_open slides the hero list's `right` out by its
    /// width at 800 px/s and back, the rows hidden while out and still
    /// hidden once back (0x5d1300, 0x5d0c10, 0x5d1be0, 0x5d0f80; the real
    /// game after Show then ShowParty: container hidden [R run 22972]).
    #[test]
    fn install_hero_list_slides() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let gui = Gui::load(&vfs).unwrap();
        let mut hud = Hud::new(&gui, &vfs, 1024, 768).unwrap();
        let x0 = hud.win.root.find("ENTITY_INDEX").unwrap().frame.x;
        let width = hud.win.root.find("ENTITY_INDEX").unwrap().props.int("width");
        let show = UiEvent::Message { action: Some("EntityListPanel_Show".into()), message: "MT_MOUSELCLICK".into(), component: "but_entity_index_open".into() };
        hud.action(&show);
        assert!(!hud.panels.index_open);
        assert!(!hud.win.root.find("entity_index_container").unwrap().visible(), "the rows go at once");
        hud.tick_index(0.1);
        let x1 = hud.win.root.find("ENTITY_INDEX").unwrap().frame.x;
        // ENTITY_INDEX has can_be_outside false, so UpdateRect (0x7bd220)
        // keeps it inside the screen: only `right` moves.
        assert_eq!(x1, x0);
        assert!(hud.win.root.find("ENTITY_INDEX").unwrap().props.int("right") < -5);
        hud.tick_index(1.0);
        assert!(hud.panels.index_slide.is_none());
        assert_eq!(hud.win.root.find("ENTITY_INDEX").unwrap().props.int("right"), -width);
        // Out, its own rectangle stays but its children hang from the
        // screen's right edge: the toggle button 39 px inside it, the list
        // panel 45 [R run 44568 at 1280: 1241 and 1235].
        assert_eq!(hud.win.root.find("ENTITY_INDEX").unwrap().client.x, x0);
        assert_eq!(hud.win.root.find("but_entity_index_open").unwrap().client.x, 1024 - 39);
        assert_eq!(hud.win.root.find("PANEL_entity_index").unwrap().client.x, 1024 - 45);
        hud.action(&show);
        hud.tick_index(1.0);
        assert_eq!(hud.win.root.find("ENTITY_INDEX").unwrap().props.int("right"), 0);
        assert!(!hud.win.root.find("entity_index_container").unwrap().visible());
        assert!(!hud.panels.index_rows);
    }

    /// The speed counter starts on 1x; + and − step it to its ends without
    /// wrapping; 0 pauses until a speed again, and the pause toggle waits
    /// for that (0x5cb540, 0x5cb920, 0x5cb440) [O] [R run 44568].
    #[test]
    fn install_speed_counter() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let gui = Gui::load(&vfs).unwrap();
        let mut hud = Hud::new(&gui, &vfs, 1024, 768).unwrap();
        assert_eq!(hud.speed_value(), Some(1.0));
        assert_eq!(hud.step_speed(1), Some(2.0));
        assert_eq!(hud.step_speed(1), Some(5.0));
        assert_eq!(hud.step_speed(1), None, "not cycled");
        for _ in 0..4 {
            hud.step_speed(-1);
        }
        assert_eq!(hud.speed_value(), Some(0.2));
        assert_eq!(hud.step_speed(-1), None);
        assert_eq!(hud.set_speed(0.0), [Command::Pause(true)]);
        assert_eq!(hud.toggle_pause(), None, "skipped while a zero speed pauses");
        assert_eq!(hud.set_speed(1.0), [Command::Pause(false), Command::Speed(1.0)]);
        assert_eq!(hud.toggle_pause(), Some(Command::Pause(true)));
        assert_eq!(hud.set_speed(2.0), [Command::Speed(2.0)], "the player's pause stays");
        assert_eq!(hud.toggle_pause(), Some(Command::Pause(false)));
    }

    /// The hint panel stacks its sections by their text and sizes itself
    /// `max(min_height, sum + margin_bottom)` (0x5c37b0, 0x5c32e0).
    /// EntityListPanel_EntityMouseEnter (0x5d01b0 [O, REA]): a row of the
    /// castle card's visitors list under the cursor shows its peasant's
    /// hint with the interface times (0, 0.1), where the port showed none.
    #[test]
    fn install_visitor_row_shows_its_entity_hint() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let mut gui = Gui::load(&vfs).unwrap();
        let vfs = std::sync::Arc::new(vfs);
        let mut w = World::load(vfs.clone(), "map/single_missions/single_01", 0.0, 1).unwrap();
        w.quant(crate::world::TICK_MS);
        let k = w.player.unwrap();
        let castle = w.player_castle().unwrap();
        let at = w.ents[&castle].pos;
        let peasant = w.spawn_unit_at("peasant_female", at, Some(k), None).unwrap();
        w.ents.get_mut(&peasant).unwrap().inside = Some(castle);
        let mut hud = Hud::new(&gui, &vfs, 1280, 725).unwrap();
        hud.panels.card = Some((castle, crate::panels::Tab::Visitors));
        hud.fill_panels(&mut gui, &vfs, &w);
        hud.win.layout(1280, 725);
        let list = hud.win.root.find("visitors_LIST").unwrap();
        let item = list.children.iter().find(|c| c.name.starts_with("item") && c.props.str("tag") == peasant.to_string()).expect("the visitor's row");
        let r = item.client;
        hud.panels.cursor = (r.x + r.w / 2, r.y + r.h / 2);
        assert_eq!(hud.list_entity_at(), Some(peasant));
        hud.fill_panels(&mut gui, &vfs, &w);
        assert_eq!(hud.hint_shown.map(|h| h.0), Some(HintSrc::ListEntity(peasant)));
        assert_eq!((HintSrc::ListEntity(peasant).pretime(), HintSrc::ListEntity(peasant).holdtime()), (0.0, 0.1));
        let p = hud.win.root.children.iter().find(|c| c.name == "PANEL_hint").unwrap();
        assert!(p.visible());
        assert!(!p.find("panel_hint_header_name").unwrap().props.str("caption").is_empty());
    }

    #[test]
    fn install_hint_panel_sizes_to_its_text() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let mut gui = Gui::load(&vfs).unwrap();
        let mut hud = Hud::new(&gui, &vfs, 1024, 768).unwrap();
        hud.win.set_var("hint_header_name", Value::Str("Guard tower".into()));
        hud.win.set_var("hint_header_hotkey_text", Value::Str(String::new()));
        hud.win.set_var("hint_primary_about_text", Value::Str("A tower.".into()));
        hud.win.set_var("hint_secondary_text", Value::Str(String::new()));
        hud.win.set_var("hint_footer_text", Value::Str(String::new()));
        set_panel_visible(&mut hud.win, "PANEL_hint", true);
        hud.win.layout(1024, 768);
        let c = hud.win.root.children.iter().find(|c| c.name == "PANEL_hint").and_then(|p| p.find("panel_hint_header_name")).unwrap().clone();
        assert_eq!(c.props.str("caption"), "Guard tower");
        let line = gui.caption_height(&vfs, &c);
        assert!(line > 0);
        layout_hint_panel(&mut hud.win, &gui);
        hud.win.layout(1024, 768);
        let p = hud.win.root.children.iter().find(|c| c.name == "PANEL_hint").unwrap();
        let h = p.props.int("height");
        let head = p.find("panel_hint_header").unwrap();
        let prim = p.find("panel_hint_primary").unwrap();
        assert_eq!(head.props.int("height"), line);
        assert_eq!(prim.props.int("top"), line);
        assert_eq!(h, HINT_MIN_HEIGHT.max(line + prim.props.int("height") + HINT_MARGIN_BOTTOM));
        assert!(!p.find("panel_hint_footer").unwrap().visible());
        assert!(!p.find("defence_LIST").unwrap().visible());
        assert_eq!(p.client.y + p.client.h, 768 - 280, "anchored at the bottom");
    }

    /// [R run r70-18224, exec.js `hintpanel` on
    /// BUTTONWITHTEXT_2_castle_main_dynamic, dump "hint-btn"]: a header-only
    /// hint (`Guilds`, no hot key, no about) gives a 22-high header and the
    /// panel at its 50 minimum; every other section hidden, put at 22, 0 high.
    #[test]
    fn install_header_only_hint_matches_run_70() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let mut gui = Gui::load(&vfs).unwrap();
        // Fonts load on first draw; the measure needs them here.
        gui.font(&vfs, "minion_med_caption_c");
        let mut hud = Hud::new(&gui, &vfs, 1024, 768).unwrap();
        hud.win.set_var("hint_header_name", Value::Str(r#"<font face="minion_med_caption_c" color="white">Guilds</font>"#.into()));
        for v in ["hint_header_hotkey_text", "hint_primary_about_text", "hint_secondary_text", "hint_footer_text"] {
            hud.win.set_var(v, Value::Str(String::new()));
        }
        set_panel_visible(&mut hud.win, "PANEL_hint", true);
        hud.win.layout(1024, 768);
        for n in ["panel_hint_header_name", "panel_hint_header_hotkey_text"] {
            let f = hud.win.root.find(n).unwrap().props.str("font");
            gui.font(&vfs, &f);
        }
        layout_hint_panel(&mut hud.win, &gui);
        hud.win.layout(1024, 768);
        let p = hud.win.root.children.iter().find(|c| c.name == "PANEL_hint").unwrap();
        assert_eq!((p.props.int("width"), p.props.int("height")), (250, 50));
        let head = p.find("panel_hint_header").unwrap();
        assert_eq!((head.props.int("top"), head.props.int("height"), head.visible()), (0, 22, true));
        for s in ["panel_hint_primary", "panel_hint_secondary", "panel_hint_footer", "defence_LIST", "defenceEx_LIST"] {
            let c = p.find(s).unwrap();
            assert_eq!((c.props.int("top"), c.props.int("height"), c.visible()), (22, 0, false), "{s}");
        }
    }

    /// [R run r71-43096, single_01, record_guitree "hint-cleric"] The
    /// hint of the castle's Cleric recruit button (HintPanel::
    /// ShowInterfaceHint 0x5c5010 on it): header "Cleric" top 0 height 22,
    /// the two "- ..." lines of the about text top 22 height 54, the
    /// price top 76 height 22, the empty footer hidden at top 98 with
    /// height 0, and the panel 250 x 108.
    #[test]
    fn install_three_section_hint_matches_run_71() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let mut gui = Gui::load(&vfs).unwrap();
        gui.font(&vfs, "minion_med_caption_c");
        gui.font(&vfs, "minion_small_c");
        let mut hud = Hud::new(&gui, &vfs, 1024, 768).unwrap();
        hud.win.set_var("hint_header_name", Value::Str(r#"<font face="minion_med_caption_c" color = "style_header_colour">Cleric</font>"#.into()));
        hud.win.set_var("hint_primary_about_text", Value::Str(concat!(
            r#"<block align="TAL_LEFT"><font face="minion_small_c" color="M2_TEXT_DEFAULT">- can heal</font></block>"#,
            r#"<block align="TAL_LEFT"><font face="minion_small_c" color="M2_TEXT_DEFAULT">- best of all heroes in battles against the undead</font></block>"#).into()));
        hud.win.set_var("hint_secondary_text", Value::Str(r#"<block><font face="minion_med_caption_c">$</font><font face="minion_med_caption_c" color="green">350</font></block>"#.into()));
        for v in ["hint_header_hotkey_text", "hint_footer_text"] {
            hud.win.set_var(v, Value::Str(String::new()));
        }
        set_panel_visible(&mut hud.win, "PANEL_hint", true);
        hud.win.layout(1024, 768);
        for n in ["panel_hint_header_name", "panel_hint_header_hotkey_text", "panel_hint_primary_about_text", "panel_hint_secomdary_text", "panel_hint_footer_text"] {
            let f = hud.win.root.find(n).unwrap().props.str("font");
            gui.font(&vfs, &f);
        }
        layout_hint_panel(&mut hud.win, &gui);
        hud.win.layout(1024, 768);
        let p = hud.win.root.children.iter().find(|c| c.name == "PANEL_hint").unwrap();
        let sec = |n: &str| { let c = p.find(n).unwrap(); (c.props.int("top"), c.props.int("height"), c.visible()) };
        assert_eq!(sec("panel_hint_header"), (0, 22, true));
        assert_eq!(sec("panel_hint_primary"), (22, 54, true));
        assert_eq!(sec("panel_hint_secondary"), (76, 22, true));
        assert_eq!(sec("panel_hint_footer"), (98, 0, false));
        assert_eq!((p.props.int("width"), p.props.int("height")), (250, 108));
    }

    /// [R run r84-6304, single_01, record_guitree "hint"] The mage
    /// guild's Mage recruit button (BUTTONWITHTEXT_1_guild_mage_main_dynamic,
    /// HintPanel::ShowInterfaceHint 0x5c5010 on it): header "Mage" in
    /// `style_header_colour`, no hot key, the three "- ..." lines of the
    /// about text, the price "$500" (green) in the secondary section and
    /// the footer empty and hidden (the port gave "Hire a Mage" and the
    /// price in the footer before 0x5c2350 was traced).
    #[test]
    fn install_mage_recruit_hint_matches_run_84() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let gui = Gui::load(&vfs).unwrap();
        let vfs = std::sync::Arc::new(vfs);
        let mut w = World::load(vfs.clone(), "map/single_missions/single_01", 0.0, 1).unwrap();
        w.quant(crate::world::TICK_MS);
        let k = w.player.unwrap();
        use m2_game::economy::treasure::Keeper;
        w.kingdoms.list[k].add(m2_game::economy::treasure::Kind::Money, 90000.0).unwrap();
        let mage = w.ents.values().find(|e| e.alive && e.def.name.eq_ignore_ascii_case("guild_mage")).map(|e| e.id).unwrap();
        w.ents.get_mut(&mage).unwrap().kingdom = Some(k);
        let mut hud = Hud::new(&gui, &vfs, 3840, 2160).unwrap();
        hud.update(&w, Some(mage));
        hud.win.layout(3840, 2160);
        // The game's BUTTONWITHTEXT_1_..., the port's first control.
        let b = hud.win.root.find("place_but_action").unwrap().children[0].client;
        hud.panels.cursor = (b.x + b.w / 2, b.y + b.h / 2);
        hud.fill_hint_panel(&gui, &vfs, &w);
        hud.win.layout(3840, 2160);
        let cap = |n: &str| hud.win.root.find(n).unwrap().props.str("caption");
        for n in ["panel_hint_header_name", "panel_hint_header_hotkey_text", "panel_hint_primary_about_text", "panel_hint_secomdary_text", "panel_hint_footer_text"] {
            eprintln!("{n}: {:?}", cap(n));
        }
        assert!(hud.win.root.find("PANEL_hint").unwrap().visible());
        assert_eq!(cap("panel_hint_header_name"), r#"<font face="minion_med_caption_c" color = "style_header_colour">Mage</font>"#);
        assert_eq!(cap("panel_hint_header_hotkey_text"), "");
        assert_eq!(cap("panel_hint_primary_about_text"), concat!(
            r#"<block align="TAL_LEFT"><font face="minion_small_c" color="M2_TEXT_DEFAULT">- can learn many destructive spells</font></block>"#,
            r#"<block align="TAL_LEFT"><font face="minion_small_c" color="M2_TEXT_DEFAULT">- vulnerable to attack</font></block>"#,
            r#"<block align="TAL_LEFT"><font face="minion_small_c" color="M2_TEXT_DEFAULT">- can learn the Magic Shield spell on the 5th level</font></block>"#));
        assert_eq!(cap("panel_hint_secomdary_text"), r#"<block><font face="minion_med_caption_c">$</font><font face="minion_med_caption_c" color="green">500</font></block>"#);
        assert_eq!(cap("panel_hint_footer_text"), "");
        // The sections sized as the game does (0x5c37b0): the empty footer hidden.
        let mut gui = gui;
        for n in ["panel_hint_header_name", "panel_hint_header_hotkey_text", "panel_hint_primary_about_text", "panel_hint_secomdary_text", "panel_hint_footer_text"] {
            let f = hud.win.root.find(n).unwrap().props.str("font");
            gui.font(&vfs, &f);
        }
        gui.font(&vfs, "minion_med_caption_c");
        gui.font(&vfs, "minion_small_c");
        layout_hint_panel(&mut hud.win, &gui);
        assert!(!hud.win.root.find("panel_hint_footer").unwrap().visible());
    }

    /// [R run r85-34312, single_01, record_guitree "hint-N"/"hintB-N"]
    /// The mage guild's other buttons through HintPanel::ShowInterfaceHint
    /// 0x5c5010: a kingdom spell's header gains `#magic_info` ("Your
    /// Majesty's spell", Lightning Bolt), a hero spell's does not
    /// (Fireball); a requirement not met comes before the price
    /// (Thunderstorm: "wizards guild 3 lv." then $2000); poor, the price is
    /// red; the guild's upgrade button while damaged shows only its name
    /// and "is being repaired". Footers empty throughout.
    #[test]
    fn install_mage_guild_hints_match_run_85() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let gui = Gui::load(&vfs).unwrap();
        let vfs = std::sync::Arc::new(vfs);
        let mut w = World::load(vfs.clone(), "map/single_missions/single_01", 0.0, 1).unwrap();
        w.quant(crate::world::TICK_MS);
        let k = w.player.unwrap();
        use m2_game::economy::treasure::Keeper;
        w.kingdoms.list[k].add(m2_game::economy::treasure::Kind::Money, 90000.0).unwrap();
        let mage = w.ents.values().find(|e| e.alive && e.def.name.eq_ignore_ascii_case("guild_mage")).map(|e| e.id).unwrap();
        w.ents.get_mut(&mage).unwrap().kingdom = Some(k);
        let mut hud = Hud::new(&gui, &vfs, 3840, 2160).unwrap();
        hud.update(&w, Some(mage));
        hud.win.layout(3840, 2160);
        let hint = |hud: &mut Hud, w: &World, pick: &dyn Fn(&ControlDef) -> bool| -> Option<[String; 5]> {
            let i = hud.menu.controls.iter().position(|c| pick(c))?;
            let b = hud.win.root.find("place_but_action").unwrap().children[i].client;
            hud.panels.cursor = (b.x + b.w / 2, b.y + b.h / 2);
            hud.control_hint(&gui, w).map(|(_, c)| c)
        };
        let red = |t: &str| format!(r#"<block align="TAL_LEFT"><font face="minion_small_c" color="Red">{t}</font></block>"#);
        let money = |c: &str, v: i64| format!(r#"<block><font face="minion_med_caption_c">$</font><font face="minion_med_caption_c" color="{c}">{v}</font></block>"#);
        let info = r#"<block align="TAL_LEFT"><font face="minion_med_caption_c" color = "hname">Your Majesty's spell</font></block>"#;
        let lb = hint(&mut hud, &w, &|c| c.userdata.trim() == "magic_lightning").expect("lightning bolt");
        eprintln!("{lb:?}");
        assert_eq!(lb[0], format!(r#"<font face="minion_med_caption_c" color = "style_header_colour">Lightning Bolt</font>{info}"#));
        assert_eq!(lb[3], money("green", 200));
        assert_eq!(lb[4], "");
        let ts = hint(&mut hud, &w, &|c| c.userdata.trim() == "magic_tunderstorm").expect("thunderstorm");
        eprintln!("{ts:?}");
        assert_eq!(ts[3], format!("{}{}", red("wizards guild 3 lv."), money("green", 2000)));
        let fb = hint(&mut hud, &w, &|c| c.userdata.trim() == "mage_fireball_attack").expect("fireball");
        eprintln!("{fb:?}");
        assert_eq!(fb[0], r#"<font face="minion_med_caption_c" color = "style_header_colour">Fireball</font>"#);
        assert_eq!(fb[3], money("green", 200));
        // The guild damaged: its upgrade button.
        let e = w.ents.get_mut(&mage).unwrap();
        e.hp = e.max_hp - 1.0;
        let up = hint(&mut hud, &w, &|c| c.state_action.as_deref() == Some("CheckBuildUpgradebleAction")).expect("upgrade");
        eprintln!("{up:?}");
        assert_eq!(up[0], r#"<font face="minion_med_caption_c" color = "style_header_colour">Wizards Guild</font>"#);
        assert_eq!((up[2].as_str(), up[3].clone(), up[4].as_str()), ("", red("is being repaired"), ""));
        // Poor: the Mage's price in red.
        let t = w.treasury(Some(k));
        w.kingdoms.list[k].add(m2_game::economy::treasure::Kind::Money, 10.0 - t).unwrap();
        let mg = hint(&mut hud, &w, &|c| c.userdata.trim() == "hero_mage").expect("mage");
        assert_eq!(mg[3], money("red", 500));
    }

    /// 0x5c2350's other secondary lines on the mage guild: the guild
    /// under construction, a full queue, a research already queued, the
    /// guild limit and the healthy upgrade button (its about and price);
    /// all but the full queue and construction seen in run r86-34564.
    #[test]
    fn install_mage_guild_props_kinds() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let gui = Gui::load(&vfs).unwrap();
        let vfs = std::sync::Arc::new(vfs);
        let mut w = World::load(vfs.clone(), "map/single_missions/single_01", 0.0, 1).unwrap();
        w.quant(crate::world::TICK_MS);
        let k = w.player.unwrap();
        use m2_game::economy::treasure::Keeper;
        w.kingdoms.list[k].add(m2_game::economy::treasure::Kind::Money, 90000.0).unwrap();
        let mage = w.ents.values().find(|e| e.alive && e.def.name.eq_ignore_ascii_case("guild_mage")).map(|e| e.id).unwrap();
        w.ents.get_mut(&mage).unwrap().kingdom = Some(k);
        let mut hud = Hud::new(&gui, &vfs, 3840, 2160).unwrap();
        hud.update(&w, Some(mage));
        hud.win.layout(3840, 2160);
        let hint = |hud: &mut Hud, w: &World, pick: &dyn Fn(&ControlDef) -> bool| -> Option<[String; 5]> {
            let i = hud.menu.controls.iter().position(|c| pick(c))?;
            let b = hud.win.root.find("place_but_action").unwrap().children[i].client;
            hud.panels.cursor = (b.x + b.w / 2, b.y + b.h / 2);
            hud.control_hint(&gui, w).map(|(_, c)| c)
        };
        let red = |t: &str| format!(r#"<block align="TAL_LEFT"><font face="minion_small_c" color="Red">{t}</font></block>"#);
        let money = |c: &str, v: i64| format!(r#"<block><font face="minion_med_caption_c">$</font><font face="minion_med_caption_c" color="{c}">{v}</font></block>"#);
        let is = |u: &'static str| move |c: &ControlDef| c.userdata.trim() == u;
        // The healthy upgrade button: about and price [R run r86-34564:
        // "Upgrade the building", $400 green, footer hidden].
        let up = hint(&mut hud, &w, &|c| c.state_action.as_deref() == Some("CheckBuildUpgradebleAction")).expect("upgrade");
        eprintln!("{up:?}");
        let cost = w.upgrade_offer(mage).cost.unwrap() as i64;
        assert_eq!(up[2], gui.loc.get("#but_upgrade_hint_name").unwrap());
        assert!(up[3].starts_with(&money("green", cost)), "{}", up[3]);
        // Three Mages ordered (Max count 3): `guild is full`, then the
        // price [R run r86-34564].
        for _ in 0..3 {
            assert!(w.order_hero(mage, "hero_mage"));
        }
        // Ordered only: the limit counts the guild's dwellers, not the
        // queue (0x444490).
        hud.update(&w, Some(mage));
        let mg = hint(&mut hud, &w, &is("hero_mage")).expect("mage");
        assert_eq!(mg[3], money("green", 500));
        for _ in 0..20_000 {
            if w.ents[&mage].hire.is_empty() {
                break;
            }
            w.quant(crate::world::TICK_MS);
        }
        assert!(w.ents[&mage].hire.is_empty());
        hud.update(&w, Some(mage));
        let mg = hint(&mut hud, &w, &is("hero_mage")).expect("mage");
        assert_eq!(mg[3], format!("{}{}", red("guild is full"), money("green", 500)));
        // A research queued: `research in the queue` on its button [R run
        // r86-34564, Fireball].
        assert!(w.order_research(mage, "magic_lightning"));
        hud.update(&w, Some(mage));
        let lb = hint(&mut hud, &w, &is("magic_lightning")).expect("lightning");
        assert_eq!(lb[3], red("research in the queue"));
        // Three more orders fill the queue (4): `queue is full` everywhere.
        let mut n = 1;
        for inv in ["mage_fireball_attack", "magic_petrify", "magic_blizzard", "mage_freeze_attack"] {
            if n < 4 && w.order_research(mage, inv) {
                n += 1;
            }
        }
        while w.production_list(mage).len() < 4 {
            let o = m2_game::buildings::hire::production::TradeOrder { name: "hero_mage".into(), ctype: m2_game::buildings::hire::production::CTYPE_UNIT, progress: 0.0, time: 60.0 };
            w.ents.get_mut(&mage).unwrap().hire.push(o);
        }
        hud.update(&w, Some(mage));
        let mg = hint(&mut hud, &w, &is("hero_mage")).expect("mage");
        assert_eq!(mg[3], red("queue is full"));
        // Under construction: `building in progress` first.
        let e = w.ents.get_mut(&mage).unwrap();
        e.in_build = true;
        e.upgrade = Some(0);
        let mg = hint(&mut hud, &w, &is("hero_mage")).expect("mage");
        assert_eq!(mg[3], red("building in progress"));
        // Upgrading with the queue empty: 0x5c7fa0 passes the button's
        // `active`, which skips the shop_build test. Lightning Bolt is
        // active and shows its price only [R r87-28336]; the Mage button,
        // inactive with the guild full, says `building in progress` [R
        // r86-34564: the inactive Fireball did].
        w.ents.get_mut(&mage).unwrap().hire.clear();
        w.magic.labs.remove(&mage);
        w.ents.get_mut(&mage).unwrap().upgrade = Some(1);
        hud.update(&w, Some(mage));
        let lb = hint(&mut hud, &w, &is("magic_lightning")).expect("lightning");
        assert!(lb[3].starts_with(r#"<block><font face="minion_med_caption_c">$</font><font face="minion_med_caption_c" color="green">"#), "{}", lb[3]);
        let mg = hint(&mut hud, &w, &is("hero_mage")).expect("mage");
        assert_eq!(mg[3], red("building in progress"));
    }

    /// CheckRecruitAction 0x602860 on the mage guild: an upgrading guild
    /// still recruits, one under construction does not; the queue room
    /// counts research too (the building's whole production queue); a
    /// Mage that needs population points with none free shows "Temple to
    /// Grum-Gog" (0x40f770) before the price.
    #[test]
    fn install_mage_recruit_check_follows_0x602860() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let gui = Gui::load(&vfs).unwrap();
        let vfs = std::sync::Arc::new(vfs);
        let mut w = World::load(vfs.clone(), "map/single_missions/single_01", 0.0, 1).unwrap();
        w.quant(crate::world::TICK_MS);
        let k = w.player.unwrap();
        use m2_game::economy::treasure::Keeper;
        w.kingdoms.list[k].add(m2_game::economy::treasure::Kind::Money, 90000.0).unwrap();
        let mage = w.ents.values().find(|e| e.alive && e.def.name.eq_ignore_ascii_case("guild_mage")).map(|e| e.id).unwrap();
        w.ents.get_mut(&mage).unwrap().kingdom = Some(k);
        assert_eq!(w.hire_offer(mage, "hero_mage").offer, Offer::Active);
        let e = w.ents.get_mut(&mage).unwrap();
        e.in_build = true;
        e.upgrade = Some(1);
        assert_eq!(w.hire_offer(mage, "hero_mage").offer, Offer::Active, "upgrading: 0x544400 lets it recruit");
        w.ents.get_mut(&mage).unwrap().upgrade = Some(0);
        assert_eq!(w.hire_offer(mage, "hero_mage").offer, Offer::Inactive, "under construction");
        let e = w.ents.get_mut(&mage).unwrap();
        e.in_build = false;
        e.upgrade = None;
        // Two researches and two hires fill the queue of four.
        assert!(w.order_research(mage, "magic_lightning"));
        assert!(w.order_research(mage, "mage_fireball_attack"));
        assert_eq!(w.hire_offer(mage, "hero_mage").offer, Offer::Active);
        assert!(w.order_hero(mage, "hero_mage"));
        assert!(w.order_hero(mage, "hero_mage"));
        assert_eq!(w.production_list(mage).len(), 4);
        assert_eq!(w.hire_offer(mage, "hero_mage").offer, Offer::Inactive, "research counts toward the queue");
        // The population line.
        let mut w = World::load(vfs.clone(), "map/single_missions/single_01", 0.0, 1).unwrap();
        w.quant(crate::world::TICK_MS);
        w.kingdoms.list[k].add(m2_game::economy::treasure::Kind::Money, 90000.0).unwrap();
        w.ents.get_mut(&mage).unwrap().kingdom = Some(k);
        for sh in w.shops.shops.iter_mut() {
            for c in sh.lists.iter_mut().flatten() {
                if let m2_game::economy::trading::CommodityKind::Unit { entity, need_population_points, .. } = &mut c.kind {
                    if entity == "hero_mage" {
                        *need_population_points = true;
                    }
                }
            }
        }
        assert_eq!(w.population_free(k), 0);
        let mut hud = Hud::new(&gui, &vfs, 3840, 2160).unwrap();
        hud.update(&w, Some(mage));
        hud.win.layout(3840, 2160);
        let i = hud.menu.controls.iter().position(|c| c.userdata.trim() == "hero_mage").unwrap();
        let b = hud.win.root.find("place_but_action").unwrap().children[i].client;
        hud.panels.cursor = (b.x + b.w / 2, b.y + b.h / 2);
        let h = hud.control_hint(&gui, &w).map(|(_, c)| c).unwrap();
        let red = |t: &str| format!(r#"<block align="TAL_LEFT"><font face="minion_small_c" color="Red">{t}</font></block>"#);
        let money = |c: &str, v: i64| format!(r#"<block><font face="minion_med_caption_c">$</font><font face="minion_med_caption_c" color="{c}">{v}</font></block>"#);
        assert_eq!(h[3], format!("{}{}", red("Temple to Grum-Gog"), money("green", 500)));
        // The PopulationManager: a placed order reserves a point, a cancel
        // gives it back, a finished hire turns it into a member (0x5862a0).
        assert!(w.order_hero(mage, "hero_mage"));
        assert_eq!(w.population_free(k), -1);
        assert!(w.cancel_production(mage, 0));
        assert_eq!(w.population_free(k), 0);
        assert!(w.order_hero(mage, "hero_mage"));
        for _ in 0..4000 {
            if w.ents[&mage].hire.is_empty() {
                break;
            }
            w.quant(crate::world::TICK_MS);
        }
        let p = &w.population.kingdoms[&(k as u32)];
        assert_eq!((p.max, p.reserved, p.members.len()), (0, 0, 1));
        assert_eq!(w.population_free(k), -1);
    }

    /// A unit upgrade on a hero's card (0x5c2350 type 2): a party hero
    /// inside a building "is in the building", one casting "joins a party".
    #[test]
    fn install_unit_upgrade_party_hints() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let gui = Gui::load(&vfs).unwrap();
        let vfs = std::sync::Arc::new(vfs);
        let mut w = World::load(vfs.clone(), "map/single_missions/single_01", 0.0, 1).unwrap();
        w.quant(crate::world::TICK_MS);
        let k = w.player.unwrap();
        let castle = w.player_castle().unwrap();
        let c = w.ents[&castle].pos;
        let hero = w.spawn_unit_at("hero_warrior", m2_sim::loco::V2::new(c.x + 12.0, c.y), Some(k), None).unwrap();
        let props = |key: &str| gui.loc.get(key).unwrap().to_owned();
        let price = |x: &mut String| x.push_str("$");
        let upgrade = "warrior_to_blademaster";
        assert!(w.shops.all(m2_game::economy::trading::CommodityType::UnitUpgrade).any(|(_, c)| c.name.eq_ignore_ascii_case(upgrade)), "the upgrade commodity's name");
        // Not in a party: the list (here its price).
        let mut x = String::from("x");
        Hud::unit_upgrade_props(&gui, &w, hero, upgrade, &mut x, &price);
        assert_eq!(x, "x$");
        let mut slots: [crate::world::heroes::Slot; crate::world::heroes::SLOTS] = Default::default();
        slots[0] = crate::world::heroes::Slot { rank: 0, hero: Some(hero), leader: true, fast: false };
        w.heroes.parties.push(crate::world::heroes::Party { id: 1, kingdom: k, slots, in_building: false, need_destroy: false, building: None, timer: 0 });
        if let Some(u) = w.ents.get_mut(&hero).unwrap().unit.as_mut() {
            u.task = None;
        }
        let mut x = String::new();
        Hud::unit_upgrade_props(&gui, &w, hero, upgrade, &mut x, &price);
        assert_eq!(x, props("#props_hero_to_party"));
        w.heroes.parties.last_mut().unwrap().in_building = true;
        let mut x = String::new();
        Hud::unit_upgrade_props(&gui, &w, hero, upgrade, &mut x, &price);
        assert_eq!(x, props("#props_hero_in_house"));
        let _ = castle;
    }

    /// The castle's action panel: the build categories, a category's
    /// buildings with their prices, a building to place, and back.
    #[test]
    fn install_castle_build_menu() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let gui = Gui::load(&vfs).unwrap();
        let vfs = std::sync::Arc::new(vfs);
        let mut w = World::load(vfs.clone(), "map/single_missions/single_01", 0.0, 1).unwrap();
        w.quant(crate::world::TICK_MS);
        let castle = w.ents.values().find(|e| e.has_class("castle") && e.kingdom == w.player).unwrap().id;
        let mut hud = Hud::new(&gui, &vfs, 1280, 720).unwrap();
        hud.update(&w, Some(castle));
        assert_eq!(hud.menu.group, "castle_main");
        let click = |hud: &mut Hud, w: &World, i: usize| {
            let r = hud.win.root.find("place_but_action").unwrap().children[i].client;
            let (x, y) = (r.x + r.w / 2, r.y + r.h / 2);
            let mut acts = Vec::new();
            for inp in [Input::Move { x, y }, Input::Down { x, y, button: MouseButton::Left }, Input::Up { x, y, button: MouseButton::Left }] {
                let (evs, _) = hud.input(inp);
                acts.extend(evs.iter().map(|e| hud.action(e)).filter(|a| *a != HudAction::None));
            }
            hud.update(w, Some(castle));
            acts
        };
        // Row 2, Button_1: the guilds.
        let i = hud.menu.controls.iter().position(|c| c.transition.as_deref() == Some("castle_build_guild")).unwrap();
        assert!(click(&mut hud, &w, i).is_empty());
        assert_eq!(hud.menu.group, "castle_build_guild");
        let p = hud.win.root.find("place_but_action").unwrap();
        let rogue = hud.menu.controls.iter().position(|c| c.userdata == "guild_rogue").unwrap();
        let c = &p.children[rogue];
        assert!(c.visible() && c.active());
        assert_eq!(c.props.str("text"), format!("{}", w.build_offer(castle, "guild_rogue").cost.unwrap() as i64));
        // The buttons sit in the panel's 51-pixel grid.
        let panel = p.client;
        assert_eq!((c.client.x - panel.x, c.client.y - panel.y), (51, 0));
        let elf = hud.menu.controls.iter().position(|c| c.userdata == "guild_elf").unwrap();
        assert!(!p.children[elf].active(), "elves need castle level 2 and a market");
        assert_eq!(click(&mut hud, &w, rogue), [HudAction::Build { seller: castle, raw: "guild_rogue".into() }]);
        assert_eq!(hud.menu.group, "castle_build_in_progress");
        assert_eq!(hud.placing, Some((castle, "guild_rogue".into())));
        assert_eq!(click(&mut hud, &w, 0), [HudAction::CancelBuild]);
        assert_eq!(hud.placing, None);
    }
}

#[cfg(test)]
mod site_tests {
    use super::*;

    /// A mission's temple site (`N@temple`, single_05): selecting it shows
    /// `temple_zone_main` with the temples the castle sells; once the castle
    /// may build one, BuildInZoneAction builds it on the site.
    #[test]
    fn install_temple_site_menu() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let gui = Gui::load(&vfs).unwrap();
        let vfs = std::sync::Arc::new(vfs);
        let mut w = World::load(vfs.clone(), "map/single_missions/single_05", 0.0, 1).unwrap();
        w.quant(crate::world::TICK_MS);
        let (name, z) = w.sites().into_iter().find(|(n, _)| n.ends_with("@temple")).map(|(n, z)| (n.clone(), z.clone())).unwrap();
        let site = crate::world::build::ZONE_ID_BASE + w.sites().iter().position(|(n, _)| **n == name).unwrap() as Id;
        let k = w.player.unwrap();
        if let Some(f) = w.fog.as_mut() {
            f.explore(k, z.center.x, z.center.y, 20.0);
        }
        assert_eq!(w.site_at(z.center), Some(site));
        let mut hud = Hud::new(&gui, &vfs, 1280, 720).unwrap();
        hud.update(&w, Some(site));
        assert_eq!(hud.menu.group, "temple_zone_main");
        let priest = hud.menu.controls.iter().position(|c| c.userdata == "guild_priest").unwrap();
        let p = hud.win.root.find("place_but_action").unwrap();
        assert!(p.children[priest].visible() && !p.children[priest].active(), "needs castle level 3 and a cleric guild");
        assert_eq!(control_state(&w, site, &hud.menu.controls[priest]).cost, Some(3000.0));
        let tp = w.sites().into_iter().position(|(n, _)| n.ends_with("@tradepost")).unwrap() as Id + crate::world::build::ZONE_ID_BASE;
        hud.update(&w, Some(tp));
        assert_eq!(hud.menu.group, "tradepost_zone_main");
    }
}

#[cfg(test)]
mod unit_upgrade_tests {
    use super::*;
    use m2_game::economy::treasure::Keeper;

    /// A warrior of the player's shows `hero_warrior_main`; with a
    /// blademaster guild and the gold, UpgradeUnitAction swaps the warrior
    /// for a blademaster after the 0.5 s delay.
    #[test]
    fn install_warrior_to_blademaster() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let gui = Gui::load(&vfs).unwrap();
        let vfs = std::sync::Arc::new(vfs);
        let mut w = World::load(vfs.clone(), "map/single_missions/single_01", 0.0, 1).unwrap();
        w.quant(crate::world::TICK_MS);
        let k = w.player.unwrap();
        let castle = w.player_castle().unwrap();
        let c = w.ents[&castle].pos;
        let hero = w.spawn_unit_at("hero_warrior", m2_sim::loco::V2::new(c.x + 12.0, c.y), Some(k), None).unwrap();
        let mut hud = Hud::new(&gui, &vfs, 1280, 720).unwrap();
        hud.update(&w, Some(hero));
        assert_eq!(hud.menu.group, "hero_warrior_main");
        let bm = hud.menu.controls.iter().find(|c| c.userdata == "warrior_to_blademaster").unwrap().clone();
        assert_eq!(control_state(&w, hero, &bm).offer, Offer::Inactive, "no blademaster guild yet");
        w.spawn_building_at("guild_blademaster", m2_sim::loco::V2::new(c.x - 20.0, c.y), m2_sim::loco::V2::new(1.0, 0.0), Some(k)).unwrap();
        w.kingdoms.list[k].add(m2_game::economy::treasure::Kind::Money, 5000.0).unwrap();
        let st = control_state(&w, hero, &bm);
        assert_eq!(st.offer, Offer::Active);
        let cost = st.cost.unwrap();
        assert!(cost > 0.0);
        let gold = w.treasury(Some(k));
        w.command(&Command::UpgradeUnit { hero, upgrade: "warrior_to_blademaster".into() });
        assert_eq!(w.treasury(Some(k)), gold - cost);
        for _ in 0..30 {
            w.quant(crate::world::TICK_MS);
        }
        assert!(!w.ents.contains_key(&hero));
        assert!(w.ents.values().any(|e| e.alive && e.kingdom == Some(k) && e.def.name == "hero_blademaster"));
    }

    /// The warrior guild's call-to-arms button researches the spell
    /// first, then (second appearance) buys the temporary action; the
    /// magic tower's button buys its own; neither can be bought again
    /// while its timer runs.
    /// A row's `spell_icon` is the spell's `icon` as it is (0x5beeb0 [O]):
    /// `magic_heal` is in the skin, `BUT_magic_heal` is not.
    #[test]
    fn install_magic_rows_take_the_spell_icon() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let gui = Gui::load(&vfs).unwrap();
        let vfs = std::sync::Arc::new(vfs);
        let mut w = World::load(vfs.clone(), "map/campaign_01/13_giant_ogre", 0.0, 1).unwrap();
        w.quant(crate::world::TICK_MS);
        let k = w.player.unwrap();
        let heal = w.spells.get("magic_heal").unwrap().clone();
        w.invent(k, heal.invention.as_deref().unwrap());
        let mut hud = Hud::new(&gui, &vfs, 1280, 725).unwrap();
        hud.fill_magic(&gui, &vfs, &w);
        let row = hud.spells.iter().position(|n| n == "magic_heal").expect("magic_heal in the list");
        let list = hud.win.root.find("LIST_magic").unwrap();
        let item = list.children.iter().filter(|c| c.name.starts_with("item")).nth(row).unwrap();
        let tex = item.find("spell_icon").unwrap().props.str("texture").to_string();
        assert_eq!(tex, "magic_heal");
        assert!(crate::panels::has_texture(&gui, &tex));
        assert!(!crate::panels::has_texture(&gui, "BUT_magic_heal"));
    }

    /// [R run r70-18224, single_01, record_guitree.js "magic-spell-sel" and
    /// "magic-spell-castle", before the in-game menu came up]: with
    /// magic_call_to_arms researched at the map's warriors' guild (exec.js
    /// `invent`) LIST_magic stays empty and `spellpanel` hidden.
    #[test]
    fn install_call_to_arms_gives_no_magic_row_as_run_70() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let gui = Gui::load(&vfs).unwrap();
        let vfs = std::sync::Arc::new(vfs);
        let mut w = World::load(vfs.clone(), "map/single_missions/single_01", 0.0, 1).unwrap();
        w.quant(crate::world::TICK_MS);
        let k = w.player.unwrap();
        let guild = w.ents.values().find(|e| e.alive && e.def.name.eq_ignore_ascii_case("guild_warrior")).map(|e| e.id).unwrap();
        w.ents.get_mut(&guild).unwrap().kingdom = Some(k);
        w.invent_at(guild, "magic_call_to_arms");
        let mut hud = Hud::new(&gui, &vfs, 1280, 725).unwrap();
        hud.fill_magic(&gui, &vfs, &w);
        assert!(hud.spells.is_empty(), "{:?}", hud.spells);
    }

    /// The magic panel at the start of 13_giant_ogre with no spell [R run
    /// r15-42292, 3840x2160, record_guitree.js "start"]: PANEL_magic
    /// (1690,2085,460,60) and LIST_magic (1692,2094,460,48) shown, the
    /// `spellpanel` backdrop hidden and 0 wide (fill 0x5beeb0 [O]).
    #[test]
    fn install_magic_panel_matches_run_15() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let gui = Gui::load(&vfs).unwrap();
        let vfs = std::sync::Arc::new(vfs);
        let mut w = World::load(vfs.clone(), "map/campaign_01/13_giant_ogre", 0.0, 1).unwrap();
        w.quant(crate::world::TICK_MS);
        assert!(w.spell_list(w.player.unwrap()).is_empty());
        let mut hud = Hud::new(&gui, &vfs, 3840, 2160).unwrap();
        hud.fill_magic(&gui, &vfs, &w);
        let c = |n: &str| hud.win.root.find(n).unwrap_or_else(|| panic!("{n}"));
        let rect = |c: &m2_ui::Component| (c.client.x, c.client.y, c.client.w, c.client.h);
        assert!(c("PANEL_magic").visible() && c("LIST_magic").visible());
        assert_eq!((rect(c("PANEL_magic")), rect(c("LIST_magic"))), ((1690, 2085, 460, 60), (1692, 2094, 460, 48)));
        assert!(!c("spellpanel").visible());
        assert_eq!(c("spellpanel").props.int("width"), 0);
        // A selection shows panel_sel_obj and lifts PANEL_magic above it
        // (0x5d5000: its bottom + 15 + its height 174) [O]: bottom 189,
        // not the layout's 187, which the game overwrites.
        let castle = w.player_castle().unwrap();
        hud.update(&w, Some(castle));
        hud.win.layout(3840, 2160);
        let y = |hud: &Hud| hud.win.root.find("PANEL_magic").unwrap().client.y;
        assert_eq!(y(&hud), 2160 - 189 - 60);
        hud.update(&w, None);
        hud.win.layout(3840, 2160);
        assert_eq!(y(&hud), 2085);
    }

    /// The magic panel after research [R run r62-23120, single_01,
    /// 3840x2160, record_guitree.js "magic-3", before magic_ressurect was
    /// done]: with magic_heal researched at a guild_cleric, LIST_magic
    /// holds one row, `spell_icon` `magic_heal` with `spell_cost` `250`,
    /// and the `spellpanel` backdrop is shown 90 wide (0x5be220 for one
    /// spell).
    #[test]
    fn install_magic_panel_matches_run_62() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let gui = Gui::load(&vfs).unwrap();
        let vfs = std::sync::Arc::new(vfs);
        let mut w = World::load(vfs.clone(), "map/single_missions/single_01", 0.0, 1).unwrap();
        w.quant(crate::world::TICK_MS);
        let k = w.player.unwrap();
        w.invent(k, "magic_heal");
        let mut hud = Hud::new(&gui, &vfs, 3840, 2160).unwrap();
        hud.fill_magic(&gui, &vfs, &w);
        assert_eq!(hud.spells, ["magic_heal"]);
        let list = hud.win.root.find("LIST_magic").unwrap();
        let item = list.children.iter().find(|c| c.name == "item0").unwrap();
        assert_eq!(item.find("spell_icon").unwrap().props.str("texture"), "magic_heal");
        assert_eq!(item.find("spell_cost").unwrap().props.str("caption"), "250");
        let sp = hud.win.root.find("spellpanel").unwrap();
        assert!(sp.visible());
        assert_eq!(sp.props.int("width"), 90);
    }

    /// One spell, lightning [R run r84-6304, single_01, 3840x2160,
    /// record_guitree.js "magic", MainGameWindow on top]: magic_lightning
    /// researched at a guild_mage built with exec.js `buildat`: LIST_magic
    /// holds item0 `spell_icon` `magic_lightning` with `spell_cost` `250`
    /// at (1692, 2094), and `spellpanel` is shown 90 wide. (Run r83's
    /// empty panel had a message box on top, which keeps the game window
    /// update 0x623e90 from refreshing it.)
    #[test]
    fn install_magic_panel_lightning_matches_run_84() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let gui = Gui::load(&vfs).unwrap();
        let vfs = std::sync::Arc::new(vfs);
        let mut w = World::load(vfs.clone(), "map/single_missions/single_01", 0.0, 1).unwrap();
        w.quant(crate::world::TICK_MS);
        let k = w.player.unwrap();
        w.invent(k, "magic_lightning");
        let mut hud = Hud::new(&gui, &vfs, 3840, 2160).unwrap();
        hud.fill_magic(&gui, &vfs, &w);
        assert_eq!(hud.spells, ["magic_lightning"]);
        let list = hud.win.root.find("LIST_magic").unwrap();
        let item = list.children.iter().find(|c| c.name == "item0").unwrap();
        assert_eq!((item.client.x, item.client.y), (1692, 2094));
        assert_eq!(item.find("spell_icon").unwrap().props.str("texture"), "magic_lightning");
        assert_eq!(item.find("spell_cost").unwrap().props.str("caption"), "250");
        let sp = hud.win.root.find("spellpanel").unwrap();
        assert!(sp.visible());
        assert_eq!(sp.props.int("width"), 90);
        // With the treasury at 10 the row stays active and its cost keeps
        // its colour: only the cooldown sets `active` [R r87b-37784,
        // "magic-poor" and "magic-rich": item0 active 1, spell_cost 250 in
        // ffffffff both times].
        use m2_game::economy::treasure::Keeper;
        let mut w = w;
        let gold = w.treasury(Some(k));
        w.kingdoms.list[k].add(m2_game::economy::treasure::Kind::Money, 10.0 - gold).unwrap();
        hud.magic_shown = None;
        hud.fill_magic(&gui, &vfs, &w);
        let item = hud.win.root.find("LIST_magic").unwrap().children.iter().find(|c| c.name == "item0").unwrap().clone();
        assert!(item.active());
        assert_eq!(item.find("spell_cost").unwrap().props.str("caption"), "250");
    }

    /// Two spells [R run r72-8476, single_01, 3840x2160, record_guitree.js
    /// "magic-2"]: magic_heal at a guild_cleric and magic_lightning at the
    /// player's own guild_mage (exec.js `invent guild_mage@-70,110`):
    /// LIST_magic holds heal then lightning, both costing 250, the second
    /// cell 35 to the right, and `spellpanel` is 125 wide (0x5be220 for two).
    #[test]
    fn install_magic_panel_two_spells_match_run_72() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let gui = Gui::load(&vfs).unwrap();
        let vfs = std::sync::Arc::new(vfs);
        let mut w = World::load(vfs.clone(), "map/single_missions/single_01", 0.0, 1).unwrap();
        w.quant(crate::world::TICK_MS);
        let k = w.player.unwrap();
        w.invent(k, "magic_heal");
        w.invent(k, "magic_lightning");
        let mut hud = Hud::new(&gui, &vfs, 3840, 2160).unwrap();
        hud.fill_magic(&gui, &vfs, &w);
        assert_eq!(hud.spells, ["magic_heal", "magic_lightning"]);
        let list = hud.win.root.find("LIST_magic").unwrap();
        let cell = |n: &str| list.children.iter().find(|c| c.name == n).unwrap();
        for (n, tex) in [("item0", "magic_heal"), ("item1", "magic_lightning")] {
            assert_eq!(cell(n).find("spell_icon").unwrap().props.str("texture"), tex);
            assert_eq!(cell(n).find("spell_cost").unwrap().props.str("caption"), "250");
        }
        assert_eq!(cell("item1").client.x - cell("item0").client.x, 35);
        assert_eq!(hud.win.root.find("spellpanel").unwrap().props.int("width"), 125);
    }

    /// Run 69 (r69a-42184, single_01): the map's mage guild, handed to the
    /// player by the script, selected before any research, rich (90k
    /// gold): `M2_R69_GTREE` names the guitree recording (dump `mage`), and
    /// `M2NATIVE_MICROPAYMENT` should name the run's micropayment.txt so
    /// the store inventions have the run's states. Every
    /// `BUTTONWITHTEXT_N_guild_mage_main_dynamic` is shown or hidden as in
    /// the game, with the game's cost caption when shown (the recording:
    /// all 11 shown).
    #[test]
    fn install_mage_guild_buttons_match_run_69() {
        let Ok(gtree) = std::env::var("M2_R69_GTREE") else { return };
        let Some(vfs) = m2_game::install::vfs() else { return };
        let gui = Gui::load(&vfs).unwrap();
        let vfs = std::sync::Arc::new(vfs);
        let mut w = World::load(vfs.clone(), "map/single_missions/single_01", 0.0, 1).unwrap();
        w.quant(crate::world::TICK_MS);
        let k = w.player.unwrap();
        w.kingdoms.list[k].add(m2_game::economy::treasure::Kind::Money, 90000.0).unwrap();
        let mage = w.ents.values().find(|e| e.alive && e.def.name.eq_ignore_ascii_case("guild_mage")).map(|e| e.id).expect("single_01's mage guild");
        w.ents.get_mut(&mage).unwrap().kingdom = Some(k);
        let dump: serde_json::Value = std::fs::read_to_string(&gtree).unwrap().lines().filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok()).find(|v| v["label"] == "mage").expect("a `mage` dump");
        fn find<'a>(n: &'a serde_json::Value, name: &str) -> Option<&'a serde_json::Value> {
            if n["name"] == name {
                return Some(n);
            }
            n["kids"].as_array().into_iter().flatten().find_map(|k| find(k, name))
        }
        let place = dump["roots"].as_array().into_iter().flatten().find_map(|r| find(r, "place_but_action")).expect("place_but_action");
        let rec: Vec<(String, bool, String)> = place["kids"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|c| c["name"].as_str().is_some_and(|n| n.ends_with("_guild_mage_main_dynamic")))
            .map(|c| {
                let cap = c["kids"].as_array().into_iter().flatten().find_map(|t| t["p"]["caption"].as_str()).unwrap_or("").to_owned();
                (c["name"].as_str().unwrap().to_owned(), c["p"]["visible"].as_i64() == Some(1), cap)
            })
            .collect();
        assert!(!rec.is_empty());
        let mut hud = Hud::new(&gui, &vfs, 1280, 720).unwrap();
        hud.update(&w, Some(mage));
        let p = hud.win.root.find("place_but_action").unwrap();
        let port: Vec<(String, bool, String)> = p.children.iter().map(|c| (c.name.clone(), c.visible(), c.props.str("text"))).collect();
        // The game names a control `BUTTONWITHTEXT_<n>_<group>_dynamic`, n
        // from 1 in the group's order; the port's are `<group>_<n-1>_...`.
        assert_eq!(rec.len(), port.len(), "{rec:?} / {port:?}");
        for (i, (name, vis, cap)) in rec.iter().enumerate() {
            assert!(name.starts_with(&format!("BUTTONWITHTEXT_{}_", i + 1)), "{name}");
            let (_, pv, pc) = &port[i];
            assert_eq!(*pv, *vis, "{name}: shown");
            if *vis {
                assert_eq!(pc, cap, "{name}: cost");
            }
        }
    }

    /// [R run r71-43096, single_01, record_guitree "cleric-btns"]: a
    /// guild_cleric the player built (exec.js `buildat`, then `bldhp` to
    /// full) with magic_heal researched there (`invent`), selected while
    /// rich: buttons 1, 2, 4, 5 and 6 of `guild_cleric_main` shown with the
    /// costs 350, 200, 200, 1000 and 1000, button 3 hidden.
    #[test]
    fn install_cleric_guild_buttons_match_run_71() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let gui = Gui::load(&vfs).unwrap();
        let vfs = std::sync::Arc::new(vfs);
        let mut w = World::load(vfs.clone(), "map/single_missions/single_01", 0.0, 1).unwrap();
        w.quant(crate::world::TICK_MS);
        let k = w.player.unwrap();
        w.kingdoms.list[k].add(m2_game::economy::treasure::Kind::Money, 90000.0).unwrap();
        let cleric = w.spawn_building_at("guild_cleric", m2_sim::loco::V2::new(-10.0, 80.0), m2_sim::loco::V2::new(1.0, 0.0), Some(k)).unwrap();
        w.invent_at(cleric, "magic_heal");
        let mut hud = Hud::new(&gui, &vfs, 1280, 720).unwrap();
        hud.update(&w, Some(cleric));
        assert_eq!(hud.menu.group, "guild_cleric_main");
        let p = hud.win.root.find("place_but_action").unwrap();
        let port: Vec<(bool, String)> = p.children.iter().map(|c| (c.visible(), if c.visible() { c.props.str("text") } else { String::new() })).collect();
        let game: Vec<(bool, String)> = [(true, "350"), (true, "200"), (false, ""), (true, "200"), (true, "1000"), (true, "1000")].iter().map(|&(v, c)| (v, c.to_owned())).collect();
        assert_eq!(port, game);
    }

    #[test]
    fn install_smithy_upgrade_asks_the_store_for_tier_4() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let gui = Gui::load(&vfs).unwrap();
        let vfs = std::sync::Arc::new(vfs);
        let mut w = World::load(vfs.clone(), "map/single_missions/single_01", 0.0, 1).unwrap();
        w.quant(crate::world::TICK_MS);
        let k = w.player.unwrap();
        let c = w.ents[&w.player_castle().unwrap()].pos;
        let smithy = w.spawn_building_at("smithy", m2_sim::loco::V2::new(c.x - 20.0, c.y), m2_sim::loco::V2::new(1.0, 0.0), Some(k)).unwrap();
        let mut hud = Hud::new(&gui, &vfs, 1280, 720).unwrap();
        hud.update(&w, Some(smithy));
        let up = hud.menu.controls.iter().find(|c| c.state_action.as_deref() == Some("CheckBuildUpgradebleActionSmithy")).expect("smithy upgrade button").clone();
        let plain = ControlDef { state_action: Some("CheckBuildUpgradebleAction".into()), ..up.clone() };
        for level in 0..3 {
            w.ents.get_mut(&smithy).unwrap().upgrade = Some(level);
            let (st, base) = (control_state(&w, smithy, &up), control_state(&w, smithy, &plain));
            let bought = ["plate_4", "leather_4", "cloth_4", "bows_4", "staffs_4", "swords_4"].iter().any(|n| crate::world::build::micropayment_shown(n));
            if level == 2 && base.offer != Offer::Hidden && !bought {
                assert_eq!(st.offer, Offer::Hidden);
            } else {
                assert_eq!((st.offer, st.cost), (base.offer, base.cost), "level {level}");
            }
        }
    }

    /// The smithy's upgrades [R run r82-34392, single_01, record_upgrade.js,
    /// exec.js `upgrade` / `bldhp NAME 1` / `bldinfo`, 100000 gold]: refused
    /// at the castle's first level (r81: 0x53bc70 answered 4, the level's
    /// prerequisites); with the castle raised and every building at full
    /// health before each step, the smithy went 0 -> 1 -> 2 -> 3 (0x53bc70
    /// 0 each time, no store gate on the apply at 2), its health 550 of 550,
    /// then 550 of 700, 700 of 850, 850 of 950 (the value kept, the maximum
    /// raised); the castle 1500 -> 2500 -> 4000; at level 3 the card hid the
    /// upgrade button and kept the other six at 250.
    #[test]
    fn install_smithy_upgrades_match_run_82() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let gui = Gui::load(&vfs).unwrap();
        let vfs = std::sync::Arc::new(vfs);
        let mut w = World::load(vfs.clone(), "map/single_missions/single_01", 0.0, 1).unwrap();
        w.quant(crate::world::TICK_MS);
        let k = w.player.unwrap();
        w.kingdoms.list[k].add(m2_game::economy::treasure::Kind::Money, 100000.0).unwrap();
        let castle = w.player_castle().unwrap();
        let c = w.ents[&castle].pos;
        let smithy = w.spawn_building_at("smithy", m2_sim::loco::V2::new(c.x - 20.0, c.y), m2_sim::loco::V2::new(1.0, 0.0), Some(k)).unwrap();
        let heal = |w: &mut World, id| {
            let e = w.ents.get_mut(&id).unwrap();
            e.hp = e.max_hp;
            e.in_build = false;
            e.site = None;
        };
        heal(&mut w, smithy);
        let hp = |w: &World, id| (w.ents[&id].hp.round() as i64, w.ents[&id].max_hp.round() as i64);
        assert_eq!(hp(&w, smithy), (550, 550));
        assert_eq!(hp(&w, castle).1, 1500);
        assert!(!w.upgrade(smithy), "refused at the castle's first level");
        assert!(w.upgrade(castle));
        heal(&mut w, castle);
        assert_eq!(hp(&w, castle), (2500, 2500));
        assert!(w.upgrade(smithy));
        assert_eq!(hp(&w, smithy), (550, 700));
        heal(&mut w, smithy);
        assert!(w.upgrade(castle));
        heal(&mut w, castle);
        assert_eq!(hp(&w, castle), (4000, 4000));
        assert!(w.upgrade(smithy));
        assert_eq!(hp(&w, smithy), (700, 850));
        heal(&mut w, smithy);
        assert!(w.upgrade(smithy));
        assert_eq!(hp(&w, smithy), (850, 950));
        heal(&mut w, smithy);
        assert_eq!(w.ents[&smithy].upgrade, Some(3));
        let mut hud = Hud::new(&gui, &vfs, 1280, 720).unwrap();
        hud.update(&w, Some(smithy));
        let p = hud.win.root.find("place_but_action").unwrap();
        let port: Vec<(bool, String)> = p.children.iter().take(7).map(|c| (c.visible(), if c.visible() { c.props.str("text") } else { String::new() })).collect();
        let rec = [(true, "250"), (true, "250"), (true, "250"), (false, ""), (true, "250"), (true, "250"), (true, "250")];
        assert_eq!(port.iter().map(|(v, t)| (*v, t.as_str())).collect::<Vec<_>>(), rec, "{port:?}");
    }

    /// A new smithy's buttons [R run r81-35676, single_01, record_guitree.js
    /// "smithycard" after `wsinput` / `selbld`; the smithy placed with
    /// `buildat` and brought to full health, level 1, the castle at level 2,
    /// 100000 gold]: seven `BUTTONWITHTEXT_n_smithy_main_dynamic` shown, the
    /// fourth (the upgrade) costing 1000, the other six 250.
    #[test]
    fn install_smithy_buttons_match_run_81() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let gui = Gui::load(&vfs).unwrap();
        let vfs = std::sync::Arc::new(vfs);
        let mut w = World::load(vfs.clone(), "map/single_missions/single_01", 0.0, 1).unwrap();
        w.quant(crate::world::TICK_MS);
        let k = w.player.unwrap();
        w.kingdoms.list[k].add(m2_game::economy::treasure::Kind::Money, 100000.0).unwrap();
        let castle = w.player_castle().unwrap();
        w.ents.get_mut(&castle).unwrap().upgrade = Some(1);
        let c = w.ents[&castle].pos;
        let smithy = w.spawn_building_at("smithy", m2_sim::loco::V2::new(c.x - 20.0, c.y), m2_sim::loco::V2::new(1.0, 0.0), Some(k)).unwrap();
        let mut hud = Hud::new(&gui, &vfs, 1280, 720).unwrap();
        hud.update(&w, Some(smithy));
        let p = hud.win.root.find("place_but_action").unwrap();
        let port: Vec<(bool, String)> = p.children.iter().map(|c| (c.visible(), c.props.str("text"))).collect();
        let rec = ["250", "250", "250", "1000", "250", "250", "250"];
        assert!(port.len() >= rec.len(), "{port:?}");
        for (i, cost) in rec.iter().enumerate() {
            assert_eq!((port[i].0, port[i].1.as_str()), (true, *cost), "button {}: {port:?}", i + 1);
        }
        assert!(port[rec.len()..].iter().all(|b| !b.0), "{port:?}");
    }

    #[test]
    fn install_spell_and_tower_actions() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let gui = Gui::load(&vfs).unwrap();
        let vfs = std::sync::Arc::new(vfs);
        let mut w = World::load(vfs.clone(), "map/single_missions/single_01", 0.0, 1).unwrap();
        w.quant(crate::world::TICK_MS);
        let k = w.player.unwrap();
        let c = w.ents[&w.player_castle().unwrap()].pos;
        w.kingdoms.list[k].add(m2_game::economy::treasure::Kind::Money, 5000.0).unwrap();
        let guild = w.spawn_building_at("guild_warrior", m2_sim::loco::V2::new(c.x - 20.0, c.y), m2_sim::loco::V2::new(1.0, 0.0), Some(k)).unwrap();
        let mut hud = Hud::new(&gui, &vfs, 1280, 720).unwrap();
        hud.update(&w, Some(guild));
        let spell = |hud: &Hud| hud.menu.controls.iter().position(|c| c.action.as_deref() == Some("BuildSpellAction")).unwrap();
        assert_eq!(hud.menu.controls[spell(&hud)].userdata, "magic_call_to_arms");
        w.invent_at(guild, "magic_call_to_arms");
        hud.menu.owner = None;
        hud.update(&w, Some(guild));
        let i = spell(&hud);
        assert_eq!(hud.menu.controls[i].userdata, "");
        let st = control_state(&w, guild, &hud.menu.controls[i]);
        assert_eq!((st.offer, st.cost), (Offer::Active, Some(250.0)));
        w.command(&Command::TempAction { building: guild });
        assert_eq!(control_state(&w, guild, &hud.menu.controls[i]).offer, Offer::Inactive, "running");
        // Four casts of the self summon, capped at three students.
        let students = |w: &World| w.ents.values().filter(|e| e.alive && e.def.name == "warrior_student").count();
        assert_eq!(students(&w), 3);
        assert_eq!(w.ents[&guild].fighter.pets.len(), 3);
        let tower = w.spawn_building_at("tower_magic", m2_sim::loco::V2::new(c.x + 20.0, c.y), m2_sim::loco::V2::new(1.0, 0.0), Some(k)).unwrap();
        assert_eq!(w.temp_action_offer(tower).cost, Some(200.0));
        // Work time 30 s: then the guild's action may be bought again.
        for _ in 0..(31_000 / crate::world::TICK_MS) {
            w.quant(crate::world::TICK_MS);
        }
        assert_eq!(w.temp_action_offer(guild).offer, Offer::Active);
        // removePets: the students go with the action.
        assert_eq!(students(&w), 0);
        // The magic tower's action joins its ActionManager while it lasts
        // (0x5657f0 → 0x70d110; 0x5658b0 → 0x70c900), with its FXName.
        let on = |w: &crate::world::World| {
            let e = &w.ents[&tower];
            let i = e.def.actions.iter().position(|a| a.name == "magic_tower_guard_attack").expect("listed");
            e.fighter.active[i]
        };
        assert!(!on(&w));
        w.ents.get_mut(&tower).unwrap().in_build = false;
        let _ = w.kingdoms.list[k].add(m2_game::economy::treasure::Kind::Money, 1000.0);
        assert!(w.buy_temp_action(tower));
        assert!(on(&w));
        assert!(w.temp_action_fx(tower).is_some(), "the tower's FXName");
        for _ in 0..(226_000 / crate::world::TICK_MS) {
            w.quant(crate::world::TICK_MS);
        }
        assert!(!on(&w));
        assert!(w.temp_action_fx(tower).is_none());
    }
}

/// `"%i/%i"` of the health extender's current (+0x1c) and maximum (+0x24),
/// each rounded up (`ceil` then `_ftol`): 0x5d8a20 (`select_obj_hp_text`)
/// and 0x5bbae0 (`card_hp_text`) [O, exe-decomp]. A level-1 hunter with
/// max 50.4 shows 51/51.
pub fn hp_text(hp: f32, max: f32) -> String {
    format!("{}/{}", (hp.max(0.0) as f64).ceil() as i64, (max as f64).ceil() as i64)
}

#[cfg(test)]
mod hp_text_tests {
    /// 0x5d8a20 / 0x5bbae0 round both up: a level-1 hunter rolled stamina
    /// -2 has (10 - 2 + 6) x 3.6 = 50.4 and shows 51/51; +1 gives 61.2, 62/62.
    #[test]
    fn hp_text_rounds_up() {
        assert_eq!(super::hp_text(50.4, 50.4), "51/51");
        assert_eq!(super::hp_text(61.2, 61.2), "62/62");
        assert_eq!(super::hp_text(0.0, 80.0), "0/80");
        assert_eq!(super::hp_text(-1.0, 80.0), "0/80");
    }
}
