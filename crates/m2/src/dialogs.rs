//! The game's list windows and the in-game menu, driven by their own
//! layouts through m2-ui: MISSION_SINGLE, SAVE_GAME, LOAD_GAME,
//! MENU_INGAME, CAMPAIGN_SELECT and CAMPAIGN_MAP, with SYSTEM_MSG for the
//! overwrite and delete confirmations (docs/saves.md §4, §6).

use m2_game::campaign::{Campaign, LevelState, Progress};
use m2_ui::{DrawCmd, DrawList, Gui, Input, ListItem, Rect, UiEvent, Value, Window};
use m2_vfs::Vfs;

use crate::missions::MissionEntry;
use crate::saves::{SaveEntry, SaveStore};

#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    /// MENU_MAIN, MENU_SINGLE, MENU_CAMPAIGN: buttons only.
    Plain,
    Missions,
    Save,
    Load { campaign: bool },
    InGame,
    Campaigns,
    CampaignMap { campaign: usize },
    /// BRIEFING (BriefingWindow 0x62c6c0) of a campaign level.
    Briefing { campaign: usize, level: usize },
    /// QUEST_LOG over the game (`questlog`).
    QuestLog,
    /// OPTIONS (`optionswin`).
    Options,
}

/// What a dialog asks the program to do.
#[derive(Debug, Clone, PartialEq)]
pub enum Act {
    None,
    /// CloseWindow / MissionLoadBackAction: back to what was under it.
    Close,
    /// Open another window by name.
    Open(String),
    StartMission(MissionEntry),
    LoadSave(SaveEntry),
    SaveAs(String),
    StartCampaign(usize),
    PlayLevel { campaign: usize, level: usize },
    /// A level picked on the campaign map: its briefing first.
    Briefing { campaign: usize, level: usize },
    /// Back to campaign `campaign`'s map.
    ShowMap(usize),
    OpenSave,
    OpenLoad,
    Restart,
    MainMenu,
    Exit,
    /// Leaving confirmed in the save reminder: to Windows (true) or the
    /// main menu.
    Leave(bool),
    /// The options window's answer.
    Options(crate::optionswin::OptionsAct),
}

#[derive(Debug, Clone, PartialEq)]
enum Confirm {
    Overwrite(String),
    Delete(usize),
    /// The save reminder before leaving (to Windows when true).
    Leave(bool),
}

pub struct Dialog {
    pub win: Window,
    pub kind: Kind,
    size: (i32, i32),
    pub missions: Vec<MissionEntry>,
    pub saves: Vec<SaveEntry>,
    pub campaigns: Vec<Campaign>,
    pub progress: Option<Progress>,
    pub sel: Option<usize>,
    scroll: usize,
    /// The save name being typed (SAVE_GAME's `new_save_name`).
    pub edit: m2_ui::edit::EditLine,
    msg: Option<(Window, Confirm)>,
    /// A picture over a component: (component, vfs path).
    image: Option<(String, String)>,
    last_click: Option<(usize, std::time::Instant)>,
    /// Levels on the campaign map: (battle panel, level index, playable).
    battles: Vec<(String, usize, bool)>,
    /// Scroll the list to keep the selection in view (off after the wheel).
    follow: bool,
    /// The quest log's rows (Kind::QuestLog).
    pub quests: Option<crate::questlog::QuestLog>,
    /// The options being edited (Kind::Options).
    pub options: Option<crate::optionswin::OptionsWin>,
}

fn set(win: &mut Window, name: &str, prop: &str, v: Value) {
    if let Some(c) = win.root.find_mut(name) {
        c.props.set(prop, v);
    }
}

fn caption(win: &mut Window, name: &str, text: &str) {
    set(win, name, "caption", Value::Str(text.to_owned()));
}

/// The list component of a dialog kind.
fn list_name(kind: &Kind) -> Option<&'static str> {
    match kind {
        Kind::Missions => Some("LIST_mission"),
        Kind::Save => Some("list_save"),
        Kind::Load { .. } => Some("list_load"),
        Kind::Campaigns => Some("list_campaign"),
        _ => None,
    }
}

impl Dialog {
    pub fn kind_of(name: &str) -> Kind {
        match name.to_ascii_uppercase().as_str() {
            "MISSION_SINGLE" => Kind::Missions,
            "SAVE_GAME" => Kind::Save,
            "LOAD_GAME" => Kind::Load { campaign: false },
            "MENU_INGAME" => Kind::InGame,
            "CAMPAIGN_SELECT" => Kind::Campaigns,
            "CAMPAIGN_MAP" => Kind::CampaignMap { campaign: 0 },
            "QUEST_LOG" => Kind::QuestLog,
            "OPTIONS" => Kind::Options,
            _ => Kind::Plain,
        }
    }

    /// Open window `name` (a registry name) as `kind`.
    pub fn open(gui: &Gui, vfs: &Vfs, name: &str, kind: Kind, size: (i32, i32)) -> anyhow::Result<Dialog> {
        let mut win = gui.window(vfs, name)?;
        win.layout(size.0, size.1);
        // The in-game menu opens with its first button focused [R].
        if kind == Kind::InGame {
            win.focus_first();
        }
        Ok(Dialog {
            win,
            kind,
            size,
            missions: Vec::new(),
            saves: Vec::new(),
            campaigns: Vec::new(),
            progress: None,
            sel: None,
            scroll: 0,
            edit: Default::default(),
            msg: None,
            image: None,
            last_click: None,
            battles: Vec::new(),
            follow: true,
            quests: None,
            options: None,
        })
    }

    pub fn name(&self) -> &str {
        &self.win.name
    }

    /// The profile box of the window's `but_random` (hidden in the layout):
    /// MISSION_SINGLE's (0x608c50 shows it), CAMPAIGN_MAP's (0x604390) [O].
    fn random_box(&self) -> Option<usize> {
        match self.kind {
            Kind::Missions => Some(crate::saves::RND_SINGLE),
            Kind::CampaignMap { .. } => Some(crate::saves::RND_CAMPAIGN),
            _ => None,
        }
    }

    /// Show `but_random` ticked as the profile has it (0x608c50, 0x604390:
    /// FUN_0077a490 visible, FUN_0077a760 checked from +0xaaccd/+0xaaccc) [O].
    pub fn show_random(&mut self, store: &SaveStore) {
        if let Some(b) = self.random_box() {
            set(&mut self.win, "but_random", "visible", Value::Bool(true));
            set(&mut self.win, "but_random", "checked", Value::Bool(store.random(b)));
        }
    }

    /// Keep the box in the profile as it is now (the game stores it as the
    /// window is left, 0x607b60 / 0x6035e0; the port as it changes, so a
    /// mission started from the window sees it) [O].
    pub fn store_random(&self, store: &SaveStore) {
        if let (Some(b), Some(c)) = (self.random_box(), self.win.root.find("but_random")) {
            if let Err(e) = store.set_random(b, c.props.bool("checked")) {
                eprintln!("profile: {e:#}");
            }
        }
    }

    pub fn resize(&mut self, w: i32, h: i32) {
        if self.size != (w, h) {
            self.size = (w, h);
            self.win.layout(w, h);
            if let Some((m, _)) = &mut self.msg {
                m.layout(w, h);
            }
        }
    }

    fn rows(&self, gui: &Gui, vfs: &Vfs) -> usize {
        list_name(&self.kind).and_then(|l| self.win.list_geometry(gui, vfs, l)).map_or(1, |g| g.shown())
    }

    fn len(&self) -> usize {
        match self.kind {
            Kind::Missions => self.missions.len(),
            Kind::Save | Kind::Load { .. } => self.saves.len(),
            Kind::Campaigns => self.campaigns.len(),
            _ => 0,
        }
    }

    /// Rebuild the list rows and the selection's panel.
    pub fn refresh(&mut self, gui: &mut Gui, vfs: &Vfs) {
        let loc = &gui.loc;
        let items: Vec<ListItem> = match &self.kind {
            Kind::Missions => self.missions.iter().map(|m| ListItem::caption("mission_name", loc.resolve(&m.title))).collect(),
            Kind::Save | Kind::Load { .. } => self
                .saves
                .iter()
                .map(|s| {
                    let title = mission_title(&self.missions, &s.info.map).map(|t| loc.resolve(t).to_owned()).unwrap_or_else(|| crate::missions::title(vfs, loc, &s.info.map));
                    ListItem::caption("mission_name", s.info.label(loc, &title))
                })
                .collect(),
            Kind::Campaigns => self.campaigns.iter().map(|c| ListItem::caption("mission_name", loc.resolve(&c.loc_name))).collect(),
            _ => Vec::new(),
        };
        if let Some(l) = list_name(&self.kind) {
            let n = self.len();
            if let Some(s) = self.sel {
                if s >= n {
                    self.sel = n.checked_sub(1);
                }
            }
            let rows = self.rows(gui, vfs);
            if let (Some(s), true) = (self.sel, self.follow) {
                if s < self.scroll {
                    self.scroll = s;
                } else if s >= self.scroll + rows {
                    self.scroll = s + 1 - rows;
                }
            }
            self.scroll = self.scroll.min(n.saturating_sub(rows));
            self.win.fill_list(gui, vfs, l, &items, self.sel, Some(self.scroll));
        }
        self.image = None;
        match self.kind.clone() {
            Kind::Missions => {
                let m = self.sel.and_then(|i| self.missions.get(i)).cloned();
                let (t, d) = m.as_ref().map(|m| (gui.loc.resolve(&m.title).to_owned(), gui.loc.resolve(&m.description).to_owned())).unwrap_or_default();
                caption(&mut self.win, "select_mission_name", &t);
                caption(&mut self.win, "select_mission_description", &d);
                set(&mut self.win, "select_mission_description", "word_wrap", Value::Bool(true));
                set(&mut self.win, "select_mission_description", "clip", Value::Bool(true));
                set(&mut self.win, "but_start", "active", Value::Bool(m.is_some()));
                self.image = m.and_then(|m| m.image).map(|p| ("select_mission_img".to_owned(), p));
            }
            Kind::Save | Kind::Load { .. } => {
                let s = self.sel.and_then(|i| self.saves.get(i)).cloned();
                let shot = if matches!(self.kind, Kind::Save) { "pss_bg" } else { "pss_bg9" };
                self.image = s.as_ref().and_then(|s| self.missions.iter().find(|m| m.dir.eq_ignore_ascii_case(&s.info.map)).and_then(|m| m.image.clone()).or_else(|| {
                    let p = format!("{}/mission_image.dds", s.info.map);
                    vfs.exists(&p).then_some(p)
                })).map(|p| (shot.to_owned(), p));
                set(&mut self.win, "but_delete", "active", Value::Bool(s.is_some()));
                set(&mut self.win, "but_load", "active", Value::Bool(s.is_some()));
                if matches!(self.kind, Kind::Save) {
                    // The port types into the box without a click [I].
                    if let Some(e) = self.win.root.find_mut("new_save_name") {
                        gui.fit_edit(e, &mut self.edit);
                        self.edit.show(e, true);
                    }
                }
            }
            Kind::Campaigns => {
                let c = self.sel.and_then(|i| self.campaigns.get(i)).cloned();
                caption(&mut self.win, "select_campaign_description", &c.as_ref().map(|c| gui.loc.resolve(&c.loc_description).to_owned()).unwrap_or_default());
                set(&mut self.win, "select_campaign_description", "word_wrap", Value::Bool(true));
                set(&mut self.win, "select_campaign_description", "clip", Value::Bool(true));
                if let Some(c) = &c {
                    if !c.select_picture.is_empty() {
                        set(&mut self.win, "select_campaign_img", "texture", Value::Str(c.select_picture.clone()));
                    }
                }
                set(&mut self.win, "but_start", "active", Value::Bool(c.is_some()));
            }
            Kind::CampaignMap { campaign } => self.place_battles(gui, campaign),
            // The level's `#<name>_name` and `#<name>_desc` texts (0x62c6c0) [O].
            Kind::Briefing { campaign, level } => {
                if let Some(l) = self.campaigns.get(campaign).and_then(|c| c.levels.get(level)) {
                    let title = gui.loc.resolve(&format!("#{}_name", l.name)).to_owned();
                    let desc = gui.loc.resolve(&format!("#{}_desc", l.name)).to_owned();
                    caption(&mut self.win, "win_title_text", &title);
                    caption(&mut self.win, "mission_description", &desc);
                    set(&mut self.win, "mission_description", "word_wrap", Value::Bool(true));
                }
            }
            Kind::QuestLog => {
                if let Some(q) = &self.quests {
                    self.win.layout(self.size.0, self.size.1);
                    q.fill(&mut self.win, gui, vfs);
                }
            }
            Kind::Options => {
                if let Some(o) = &self.options {
                    self.win.layout(self.size.0, self.size.1);
                    o.fill(&mut self.win, gui, vfs);
                }
            }
            _ => {}
        }
        self.win.layout(self.size.0, self.size.1);
        if let Some((_, p)) = &self.image {
            if !gui.store.images.contains_key(p) {
                if let Some(img) = vfs.read(p).ok().and_then(|d| m2_ui::Image::decode(&d).ok()) {
                    gui.store.images.insert(p.clone(), img);
                }
            }
        }
    }

    /// The campaign map's level buttons (`battle_N` panels, filled by
    /// 0x6037a0) at the levels' `p2_location` share of the map picture,
    /// with `s_buttonActive` (open) or `s_buttonPassed` (complete) plus the
    /// state suffix `_n`/`_f`/`_h`/`_p`/`_d`; hidden and closed levels stay
    /// off. The install registers no such textures, so the map falls back
    /// to `but_cmap_temp`.
    fn place_battles(&mut self, gui: &Gui, ci: usize) {
        let (Some(c), Some(p)) = (self.campaigns.get(ci).cloned(), self.progress.clone()) else { return };
        // p2_location is a share of the world map picture (`win_bg`); the
        // buttons sit in `panel_mission_buttons`.
        let full = Rect { x: 0, y: 0, w: self.size.0, h: self.size.1 };
        let map = self.win.rect_of("win_bg").unwrap_or(full);
        let parent = self.win.rect_of("panel_mission_buttons").unwrap_or(full);
        let available = c.available(&p);
        self.battles.clear();
        let mut slot = 1;
        for (i, l) in c.levels.iter().enumerate() {
            if !l.show_on_map || p.hidden[i] || l.movie_only {
                continue;
            }
            let done = p.state[i] == LevelState::Complete;
            let open = available.contains(&i);
            if !done && !open {
                continue;
            }
            let name = format!("battle_{slot}");
            slot += 1;
            let x = map.x + (l.location.0 * map.w as f32).round() as i32 - parent.x;
            let y = map.y + (l.location.1 * map.h as f32).round() as i32 - parent.y;
            set(&mut self.win, &name, "left", Value::Int(x));
            set(&mut self.win, &name, "top", Value::Int(y));
            let base = if done { &l.button_passed } else { &l.button_active };
            let want = format!("{base}_n").to_ascii_uppercase();
            let known = gui.skin.units.contains_key(&want) || gui.skin.textures.contains_key(&want) || gui.skin.sets.contains_key(&want);
            let tex = if known { want } else { "BUT_CMAP_TEMP".to_owned() };
            set(&mut self.win, &name, "texture", Value::Str(tex));
            set(&mut self.win, &name, "visible", Value::Bool(true));
            set(&mut self.win, &name, "color", Value::Str(if open { "WHITE".into() } else { "GREY".into() }));
            self.battles.push((name, i, open));
        }
        for k in slot..=30 {
            set(&mut self.win, &format!("battle_{k}"), "visible", Value::Bool(false));
        }
        caption(&mut self.win, "win_title_text", &c.loc_name);
    }

    /// Show SYSTEM_MSG with a question.
    fn ask(&mut self, gui: &Gui, vfs: &Vfs, title: &str, text: &str, c: Confirm) {
        let Ok(mut m) = gui.window(vfs, "SYSTEM_MSG") else { return };
        caption(&mut m, "win_title_text", gui.loc.resolve(title));
        caption(&mut m, "win_text", text);
        set(&mut m, "win_text", "word_wrap", Value::Bool(true));
        m.layout(self.size.0, self.size.1);
        self.msg = Some((m, c));
    }

    /// The save reminder (SaveReminderDialog, ctor 0x6305d0; shown from
    /// OpenMainMenuAction / ExitGameAction through 0x634a80 → 0x630930 in a
    /// single-player game): `#uiIngameExitConfirmHead` over
    /// `#uiIngameExitConfirmWithSave`, buttons `#uiSave` (but_yes),
    /// `#uiDonSave` (but_ok) and `#uiDonExit` (but_not) (0x630650) [O].
    pub fn ask_leave(&mut self, gui: &Gui, vfs: &Vfs, exit: bool) {
        let t = gui.loc.resolve("#uiIngameExitConfirmWithSave").to_owned();
        self.ask(gui, vfs, "#uiIngameExitConfirmHead", &t, Confirm::Leave(exit));
        if let Some((m, _)) = &mut self.msg {
            for (b, text) in [("but_yes", "#uiSave"), ("but_ok", "#uiDonSave"), ("but_not", "#uiDonExit")] {
                set(m, b, "visible", Value::Bool(true));
                set(m, b, "text", Value::Str(gui.loc.resolve(text).to_owned()));
            }
            m.layout(self.size.0, self.size.1);
        }
    }

    /// The interface of the dialog (and its question box), with its picture.
    pub fn draw(&self, gui: &mut Gui, vfs: &Vfs) -> DrawList {
        let mut list = gui.draw(vfs, &self.win, self.size);
        if let Some((comp, path)) = &self.image {
            if let (Some(r), true) = (self.win.rect_of(comp), gui.store.images.contains_key(path)) {
                let at = list.cmds.len();
                let full = Rect { x: 0, y: 0, w: self.size.0, h: self.size.1 };
                let cmd = DrawCmd::Image { key: path.clone(), dst: [r.x as f32, r.y as f32, (r.x + r.w) as f32, (r.y + r.h) as f32], clip: full };
                // Over the frame's background, under nothing else of note.
                list.cmds.insert(at.min(list.cmds.len()), cmd);
            }
        }
        if let Some((m, _)) = &self.msg {
            let l = gui.draw(vfs, m, self.size);
            list.cmds.extend(l.cmds);
        }
        list
    }

    /// Typed text (SAVE_GAME's name box). Enter saves.
    pub fn key_text(&mut self, gui: &mut Gui, vfs: &Vfs, text: &str) -> Act {
        if self.kind != Kind::Save || self.msg.is_some() {
            return Act::None;
        }
        if let Some(p) = text.strip_prefix(m2_ui::edit::KEY_PASTE) {
            // The paste keeps out the file-name characters too [I].
            let p: String = p.chars().filter(|c| *c != '"' && !"\\/:*?<>|".contains(*c)).collect();
            let max = self.win.root.find("new_save_name").map_or(64, m2_ui::edit::max_text_length);
            self.edit.paste(&p, max);
            self.refresh(gui, vfs);
            return Act::None;
        }
        for ch in text.chars() {
            match ch {
                '\r' | '\n' => return self.save_clicked(gui, vfs),
                // `max_text_length` of the name box (64 in SAVE_GAME,
                // 0x7cf0f0) [O]; the file-name characters are kept out [I].
                c if c != '"' && !"\\/:*?<>|".contains(c) => {
                    let max = self.win.root.find("new_save_name").map_or(64, m2_ui::edit::max_text_length);
                    self.edit.key(m2_ui::edit::EditKey::from_char(c), max);
                }
                _ => {}
            }
        }
        self.refresh(gui, vfs);
        Act::None
    }

    /// The mouse wheel scrolls the list a row per notch.
    pub fn wheel(&mut self, gui: &mut Gui, vfs: &Vfs, notches: i32) {
        // A ScrollText, or a list's bar, under the mouse takes the wheel
        // (0x7e0330).
        if gui.wheel_scroll_hovered(vfs, &mut self.win, notches) {
            self.follow_bar();
            return;
        }
        if let Some(o) = &mut self.options {
            o.wheel(&mut self.win, gui, vfs, notches);
            self.win.layout(self.size.0, self.size.1);
            return;
        }
        if list_name(&self.kind).is_none() {
            return;
        }
        let max = self.len().saturating_sub(self.rows(gui, vfs));
        self.scroll = (self.scroll as i64 - notches as i64).clamp(0, max as i64) as usize;
        self.follow = false;
        self.refresh(gui, vfs);
    }

    /// A list's bar moved its rows: follow it.
    fn follow_bar(&mut self) {
        if let Some(l) = list_name(&self.kind) {
            self.scroll = self.win.list_scroll(l);
            self.follow = false;
        }
        if let Some(o) = &mut self.options {
            o.scroll = self.win.list_scroll("LIST_Resolution");
        }
    }

    fn select(&mut self, gui: &mut Gui, vfs: &Vfs, i: usize) {
        self.sel = Some(i);
        self.follow = true;
        if self.kind == Kind::Save {
            // LoadDlgItemSelectedAction: the row's name goes into the name box [I].
            if let Some(s) = self.saves.get(i) {
                self.edit = m2_ui::edit::EditLine::new(s.info.name.clone());
            }
        }
        self.refresh(gui, vfs);
    }

    fn save_clicked(&mut self, gui: &mut Gui, vfs: &Vfs) -> Act {
        let name = self.edit.text.trim().to_owned();
        if name.is_empty() {
            return Act::None;
        }
        if self.saves.iter().any(|s| s.info.name == name) {
            // 0x6141c0: replacing a save asks first.
            let t = gui.loc.resolve("#uiRenConfirmPart2Save").to_owned();
            self.ask(gui, vfs, "#uiSaveRenHeader", &t, Confirm::Overwrite(name));
            return Act::None;
        }
        Act::SaveAs(name)
    }

    /// Route a mouse event; the dialog's own answer.
    pub fn input(&mut self, gui: &mut Gui, vfs: &Vfs, store: &SaveStore, input: Input) -> (Vec<UiEvent>, Act) {
        if let Some((m, c)) = &mut self.msg {
            let evs = m.handle(input);
            let c = c.clone();
            for e in &evs {
                if let UiEvent::Message { action: Some(a), message, .. } = e {
                    if !message.eq_ignore_ascii_case("MT_MOUSELCLICK") {
                        continue;
                    }
                    match a.as_str() {
                        // The reminder's Save opens SAVE_GAME [I: whether
                        // the game leaves after the save was not traced].
                        "_SysMsg_Yes" if matches!(c, Confirm::Leave(_)) => {
                            self.msg = None;
                            return (evs, Act::OpenSave);
                        }
                        "_SysMsg_OK" if matches!(c, Confirm::Leave(_)) => {
                            self.msg = None;
                            let Confirm::Leave(exit) = c else { unreachable!() };
                            return (evs, Act::Leave(exit));
                        }
                        "_SysMsg_Yes" | "_SysMsg_OK" => {
                            self.msg = None;
                            match c {
                                Confirm::Leave(_) => {}
                                Confirm::Overwrite(name) => return (evs, Act::SaveAs(name)),
                                Confirm::Delete(i) => {
                                    if let Some(s) = self.saves.get(i).cloned() {
                                        if let Err(e) = store.delete(&s) {
                                            eprintln!("delete: {e:#}");
                                        }
                                        self.saves.remove(i);
                                    }
                                    self.refresh(gui, vfs);
                                }
                            }
                            return (evs, Act::None);
                        }
                        "_SysMsg_No" => {
                            self.msg = None;
                            return (evs, Act::None);
                        }
                        _ => {}
                    }
                }
            }
            return (evs, Act::None);
        }
        let evs = self.win.handle(input);
        if gui.scroll_bar_input(vfs, &mut self.win, input) {
            self.follow_bar();
            return (evs, Act::None);
        }
        if let Some(o) = &mut self.options {
            let a = o.input(&mut self.win, gui, vfs, input, &evs);
            self.win.layout(self.size.0, self.size.1);
            if a != crate::optionswin::OptionsAct::None {
                return (evs, Act::Options(a));
            }
        }
        if let Some(q) = &mut self.quests {
            if q.input(&self.win, input) {
                self.refresh(gui, vfs);
            }
        }
        // List rows: a press selects; a second press on the same row soon
        // after is the double click (MT_ITEM_DBL_CLICK).
        if let (Input::Down { x, y, .. }, Some(l)) = (input, list_name(&self.kind)) {
            if let Some(i) = self.win.list_item_at(l, x, y) {
                let now = std::time::Instant::now();
                let double = self.last_click.is_some_and(|(j, t)| j == i && now.duration_since(t).as_millis() < 400);
                self.last_click = Some((i, now));
                self.select(gui, vfs, i);
                if double {
                    let a = match self.kind {
                        Kind::Load { .. } => self.saves.get(i).cloned().map(Act::LoadSave),
                        Kind::Save => Some(self.save_clicked(gui, vfs)),
                        Kind::Campaigns => Some(Act::StartCampaign(i)),
                        _ => None,
                    };
                    return (evs, a.unwrap_or(Act::None));
                }
                return (evs, Act::None);
            }
        }
        if let (Input::Down { x, y, .. }, Kind::CampaignMap { campaign }) = (input, &self.kind) {
            let campaign = *campaign;
            let hit = self.battles.iter().find(|(n, _, open)| *open && self.win.rect_of(n).is_some_and(|r| r.contains(x, y))).map(|b| b.1);
            if let Some(level) = hit {
                return (evs, Act::Briefing { campaign, level });
            }
        }
        let mut act = Act::None;
        for e in &evs {
            let UiEvent::Message { action: Some(a), message, .. } = e else { continue };
            if !message.eq_ignore_ascii_case("MT_MOUSELCLICK") {
                continue;
            }
            let disabled = |w: &Window, n: &str| w.root.find(n).is_some_and(|c| !c.active());
            act = match (a.as_str(), &self.kind) {
                ("StartSingleGameAction", _) => self.sel.and_then(|i| self.missions.get(i)).cloned().map_or(Act::None, Act::StartMission),
                ("SelectSingleBackAction", _) => Act::Open("MENU_SINGLE".into()),
                ("SaveDlgSaveGameAction", _) => self.save_clicked(gui, vfs),
                ("LoadDlgLoadSelectedGameAction", _) if !disabled(&self.win, "but_load") => self.sel.and_then(|i| self.saves.get(i)).cloned().map_or(Act::None, Act::LoadSave),
                ("LoadDlgDeleteSelectedGameAction", _) => match self.sel {
                    Some(i) if i < self.saves.len() => {
                        let t = format!("{} {}", gui.loc.resolve("#uiDeleteConfirmPart1"), gui.loc.resolve("#uiDeleteConfirmPart2Save"));
                        self.ask(gui, vfs, "#uiSaveDelHeader", &t, Confirm::Delete(i));
                        Act::None
                    }
                    _ => Act::None,
                },
                ("CloseWindow" | "MissionLoadBackAction", _) => Act::Close,
                ("IngameSaveMissionAction", _) => Act::OpenSave,
                // but_options of MENU_INGAME and MENU_MAIN.
                ("IngameOpenOptionsAction" | "OpenOptionsWindowAction", _) => Act::Open("OPTIONS".into()),
                ("IngameLoadMissionAction", _) => Act::OpenLoad,
                ("MissionRestartAction", _) => Act::Restart,
                ("OpenMainMenuAction", _) => Act::MainMenu,
                ("ExitGameAction", _) => Act::Exit,
                ("SelectCampaignStartAction", _) => self.sel.map_or(Act::None, Act::StartCampaign),
                ("SelectCampaignBackAction", _) => Act::Open("MENU_CAMPAIGN".into()),
                ("OpenIngameMenuAction", Kind::CampaignMap { .. }) => Act::Open("MENU_CAMPAIGN".into()),
                ("StartSelectedCampaignMissionAction", Kind::Briefing { campaign, level }) => Act::PlayLevel { campaign: *campaign, level: *level },
                ("BackAction" | "OpenCampaignStrategicMapAction", Kind::Briefing { campaign, .. }) => Act::ShowMap(*campaign),
                _ => Act::None,
            };
            if act != Act::None {
                break;
            }
        }
        (evs, act)
    }
}

fn mission_title<'a>(missions: &'a [MissionEntry], map: &str) -> Option<&'a str> {
    missions.iter().find(|m| m.dir.eq_ignore_ascii_case(map)).map(|m| m.title.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;
    use m2_ui::gui::{Input, MouseButton};

    /// The save reminder: Don't save leaves, Don't exit stays, Save opens
    /// SAVE_GAME.
    #[test]
    fn install_save_reminder() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let gui = Gui::load(&vfs).unwrap();
        let mut gui = gui;
        let store = SaveStore::at(std::env::temp_dir().join("m2-reminder-test"));
        let mut d = Dialog::open(&gui, &vfs, "MENU_INGAME", Kind::InGame, (1024, 768)).unwrap();
        let click = |d: &mut Dialog, gui: &mut Gui, b: &str| {
            let r = d.msg.as_ref().unwrap().0.rect_of(b).unwrap();
            let (x, y) = (r.x + r.w / 2, r.y + r.h / 2);
            d.input(gui, &vfs, &store, Input::Down { x, y, button: MouseButton::Left });
            d.input(gui, &vfs, &store, Input::Up { x, y, button: MouseButton::Left }).1
        };
        d.ask_leave(&gui, &vfs, false);
        let m = &d.msg.as_ref().unwrap().0;
        assert!(["but_yes", "but_ok", "but_not"].iter().all(|b| m.root.find(b).unwrap().visible()));
        assert_eq!(click(&mut d, &mut gui, "but_not"), Act::None);
        assert!(d.msg.is_none());
        d.ask_leave(&gui, &vfs, true);
        assert_eq!(click(&mut d, &mut gui, "but_ok"), Act::Leave(true));
        d.ask_leave(&gui, &vfs, false);
        assert_eq!(click(&mut d, &mut gui, "but_yes"), Act::OpenSave);
    }
}
