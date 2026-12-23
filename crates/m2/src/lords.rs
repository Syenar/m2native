//! The Hall of Lords between campaign levels: LORD_TRANSFER
//! (`Game::Ui::LordsTransferWindow`, registered at 0x619c90, Open 0x61c7a0,
//! window name at 0x61c660).
//!
//! After a won campaign level the player picks one of the level's heroes
//! to carry on as a lord (`but_transfer_hero` → LordsTransferWindowTransfer),
//! dismisses lords (`BUT_disband_lord` → LordsTransferWindowUnlord), renames
//! the selected one (`EDIT_obj_name` / `BUT_rename` →
//! LordsTransferWindowRename), and goes on (`but_proceed` →
//! LordsTransferWindowClose) or back to replay (`but_back` →
//! LordsTransferWindowBack: with no lord chosen, 0x61d5e0 first asks
//! `#uiLordError` / `#uiLordErrorHeader` through a message box
//! "LordsTransferWindowProcessBack") [O: names and actions; I: the flow].
//! Open logs the steps FillLists, FindPreviousLord, SetSelectedLord,
//! UpdateExistingLordsInfo and SwitchRenameMode and begins a game pause.
//!
//! The lord records live in the player's profile (a `Lords` block per
//! campaign, at most 28 entries keyed by the mission where the hero became
//! a lord). That data model is built elsewhere (the parties work); this
//! window talks to it only through [`LordStore`], and [`NoLords`] stands in
//! until it lands on main.

// Not opened by the campaign flow until the lord data model is on main.
#![allow(dead_code)]

use m2_ui::{Gui, Input, ListItem, UiEvent, Value, Window};
use m2_vfs::Vfs;

/// A hero of the finished level who may become a lord.
#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    /// The raw def (`hero_warrior`, …).
    pub unit_type: String,
    pub name: String,
    pub level: u32,
}

/// A lord of the campaign.
#[derive(Debug, Clone, PartialEq)]
pub struct Lord {
    /// The mission where the hero was made a lord (the record's key).
    pub mission: String,
    pub unit_type: String,
    pub name: String,
    pub level: u32,
}

/// The campaign's lords, as the window needs them. The parties work's
/// `LordRoster` (find_or_add / commit / rename, keyed by mission) is meant
/// to implement this.
pub trait LordStore {
    fn lords(&self) -> Vec<Lord>;
    /// Make `hero` the lord of `mission` (replaces that mission's lord).
    fn make_lord(&mut self, mission: &str, hero: &Candidate);
    /// Dismiss the lord of `mission`.
    fn disband(&mut self, mission: &str);
    fn rename(&mut self, mission: &str, name: &str) -> bool;
}

/// No lord data model yet: nothing is kept.
#[derive(Debug, Default)]
pub struct NoLords(pub Vec<Lord>);

impl LordStore for NoLords {
    fn lords(&self) -> Vec<Lord> {
        self.0.clone()
    }
    fn make_lord(&mut self, mission: &str, hero: &Candidate) {
        self.0.retain(|l| l.mission != mission);
        self.0.push(Lord { mission: mission.to_owned(), unit_type: hero.unit_type.clone(), name: hero.name.clone(), level: hero.level });
    }
    fn disband(&mut self, mission: &str) {
        self.0.retain(|l| l.mission != mission);
    }
    fn rename(&mut self, mission: &str, name: &str) -> bool {
        match self.0.iter_mut().find(|l| l.mission == mission) {
            Some(l) => {
                l.name = name.to_owned();
                true
            }
            None => false,
        }
    }
}

/// What the player chose.
#[derive(Debug, Clone, PartialEq)]
pub enum Act {
    None,
    /// `but_proceed`: on to the campaign map.
    Proceed,
    /// `but_back`: replay the level.
    Back,
    /// `but_back` with no lord chosen: the game asks first
    /// (`#uiLordErrorHeader` / `#uiLordError`).
    ConfirmBack,
}

pub struct LordsTransfer {
    pub win: Window,
    /// The mission just won (the key of a lord made now).
    pub mission: String,
    pub heroes: Vec<Candidate>,
    pub sel_hero: Option<usize>,
    pub lords: Vec<Lord>,
    pub sel_lord: Option<usize>,
}

impl LordsTransfer {
    pub fn open(gui: &Gui, vfs: &Vfs, mission: &str, heroes: Vec<Candidate>, store: &dyn LordStore, size: (i32, i32)) -> anyhow::Result<LordsTransfer> {
        let mut win = gui.window(vfs, "LORD_TRANSFER")?;
        win.layout(size.0, size.1);
        let mut t = LordsTransfer { win, mission: mission.to_owned(), heroes, sel_hero: None, lords: Vec::new(), sel_lord: None };
        t.refresh(gui, vfs, store);
        Ok(t)
    }

    /// This level's lord (FindPreviousLord), if one was chosen already.
    pub fn current(&self) -> Option<&Lord> {
        self.lords.iter().find(|l| l.mission == self.mission)
    }

    /// FillLists, SetSelectedLord, UpdateExistingLordsInfo.
    pub fn refresh(&mut self, gui: &Gui, vfs: &Vfs, store: &dyn LordStore) {
        self.lords = store.lords();
        if self.sel_lord.is_some_and(|i| i >= self.lords.len()) {
            self.sel_lord = None;
        }
        let row = |name: &str, level: u32| ListItem {
            captions: vec![("obj_name".into(), name.to_owned()), ("obj_text".into(), level.to_string())],
            textures: Vec::new(),
            vars: Vec::new(),
        };
        let heroes: Vec<ListItem> = self.heroes.iter().map(|h| row(&h.name, h.level)).collect();
        let lords: Vec<ListItem> = self.lords.iter().map(|l| row(&l.name, l.level)).collect();
        self.win.fill_list(gui, vfs, "heroes_LIST", &heroes, self.sel_hero, 0);
        self.win.fill_list(gui, vfs, "greveyard_LIST", &lords, self.sel_lord, 0);
        let cur = self.current().cloned();
        let set = |win: &mut Window, name: &str, prop: &str, v: Value| {
            if let Some(c) = win.root.find_mut(name) {
                c.props.set(prop, v);
            }
        };
        set(&mut self.win, "selected_lord", "visible", Value::Bool(cur.is_some()));
        set(&mut self.win, "BUT_disband_lord", "active", Value::Bool(cur.is_some() || self.sel_lord.is_some()));
        set(&mut self.win, "but_transfer_hero", "active", Value::Bool(self.sel_hero.is_some()));
        let shown = self.sel_lord.and_then(|i| self.lords.get(i)).cloned().or(cur);
        let name = shown.as_ref().map(|l| l.name.clone()).unwrap_or_default();
        set(&mut self.win, "sel_obj_name2", "caption", Value::Str(name.clone()));
        set(&mut self.win, "EDIT_obj_name", "text", Value::Str(name));
        set(&mut self.win, "ENTITY_CARD", "visible", Value::Bool(shown.is_some()));
    }

    /// A GUI action of the window.
    pub fn action(&mut self, gui: &Gui, vfs: &Vfs, store: &mut dyn LordStore, action: &str, item: Option<usize>, list: &str) -> Act {
        match action {
            "LordsTransferWindowListItemClick" => {
                if list.eq_ignore_ascii_case("heroes_LIST") {
                    self.sel_hero = item;
                } else if list.eq_ignore_ascii_case("greveyard_LIST") {
                    self.sel_lord = item;
                }
            }
            "LordsTransferWindowListItemDbClick" | "LordsTransferWindowTransfer" => {
                if list.eq_ignore_ascii_case("heroes_LIST") && item.is_some() {
                    self.sel_hero = item;
                }
                if let Some(h) = self.sel_hero.and_then(|i| self.heroes.get(i)).cloned() {
                    store.make_lord(&self.mission, &h);
                }
            }
            "LordsTransferWindowUnlord" => {
                let m = self.sel_lord.and_then(|i| self.lords.get(i)).or(self.current()).map(|l| l.mission.clone());
                if let Some(m) = m {
                    store.disband(&m);
                    self.sel_lord = None;
                }
            }
            "LordsTransferWindowRename" => {
                let text = self.win.root.find("EDIT_obj_name").map(|c| c.props.str("text").to_owned()).unwrap_or_default();
                let m = self.sel_lord.and_then(|i| self.lords.get(i)).or(self.current()).map(|l| l.mission.clone());
                if let (Some(m), false) = (m, text.trim().is_empty()) {
                    store.rename(&m, text.trim());
                }
            }
            "LordsTransferWindowClose" => return Act::Proceed,
            "LordsTransferWindowBack" => return if self.current().is_none() { Act::ConfirmBack } else { Act::Back },
            "LordsTransferWindowProcessBack" => return Act::Back,
            _ => return Act::None,
        }
        self.refresh(gui, vfs, store);
        Act::None
    }

    /// A mouse event: the actions it triggers (a press on a list row
    /// selects it; a second press on the selected hero makes it the lord).
    pub fn input(&mut self, gui: &Gui, vfs: &Vfs, store: &mut dyn LordStore, input: Input) -> Act {
        if let Input::Down { x, y, .. } = input {
            for list in ["heroes_LIST", "greveyard_LIST"] {
                if let Some(i) = self.win.list_item_at(list, x, y) {
                    let again = list == "heroes_LIST" && self.sel_hero == Some(i);
                    let a = if again { "LordsTransferWindowListItemDbClick" } else { "LordsTransferWindowListItemClick" };
                    return self.action(gui, vfs, store, a, Some(i), list);
                }
            }
        }
        let mut out = Act::None;
        for e in self.win.handle(input) {
            if let UiEvent::Message { action: Some(a), .. } = e {
                let r = self.action(gui, vfs, store, &a, None, "");
                if r != Act::None {
                    out = r;
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn install_lords_transfer_makes_and_dismisses_lords() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let gui = Gui::load(&vfs).unwrap();
        let heroes = vec![
            Candidate { unit_type: "hero_warrior".into(), name: "Ronald".into(), level: 4 },
            Candidate { unit_type: "hero_ranger".into(), name: "Elna".into(), level: 3 },
        ];
        let mut store = NoLords::default();
        let mut t = LordsTransfer::open(&gui, &vfs, "12_tradepost", heroes, &store, (1024, 768)).unwrap();
        assert!(t.current().is_none());
        assert_eq!(t.action(&gui, &vfs, &mut store, "LordsTransferWindowBack", None, ""), Act::ConfirmBack);
        t.action(&gui, &vfs, &mut store, "LordsTransferWindowListItemClick", Some(1), "heroes_LIST");
        t.action(&gui, &vfs, &mut store, "LordsTransferWindowTransfer", None, "");
        assert_eq!(t.current().map(|l| l.name.as_str()), Some("Elna"));
        // One lord per mission: a second transfer replaces it.
        t.action(&gui, &vfs, &mut store, "LordsTransferWindowListItemDbClick", Some(0), "heroes_LIST");
        assert_eq!(store.0.len(), 1);
        assert_eq!(t.current().map(|l| l.name.as_str()), Some("Ronald"));
        if let Some(c) = t.win.root.find_mut("EDIT_obj_name") {
            c.props.set("text", Value::Str("Sir Ronald".into()));
        }
        t.action(&gui, &vfs, &mut store, "LordsTransferWindowRename", None, "");
        assert_eq!(store.0[0].name, "Sir Ronald");
        assert_eq!(t.action(&gui, &vfs, &mut store, "LordsTransferWindowBack", None, ""), Act::Back);
        t.action(&gui, &vfs, &mut store, "LordsTransferWindowUnlord", None, "");
        assert!(store.0.is_empty());
        assert_eq!(t.action(&gui, &vfs, &mut store, "LordsTransferWindowClose", None, ""), Act::Proceed);
    }
}
