//! The Hall of Lords between campaign levels: LORD_TRANSFER
//! (`Game::Ui::LordsTransferWindow`, registered at 0x619c90, Open 0x61c7a0,
//! window name at 0x61c660).
//!
//! After a won campaign level the player picks one of the level's heroes
//! to carry on as this mission's lord (`but_transfer_hero` →
//! LordsTransferWindowTransfer, or a double click), dismisses lords
//! (`BUT_disband_lord` → LordsTransferWindowUnlord), renames the selected
//! one (`EDIT_obj_name` / `BUT_rename` → LordsTransferWindowRename), and goes
//! on (`but_proceed` → LordsTransferWindowClose, the commit 0x62e1c0) or back
//! to replay (`but_back` → LordsTransferWindowBack: with no lord chosen,
//! 0x61d5e0 first asks `#uiLordError` / `#uiLordErrorHeader` in a message
//! box whose answer is "LordsTransferWindowProcessBack") [O: names and
//! actions; I: the flow]. Open logs the steps FillLists, FindPreviousLord,
//! SetSelectedLord, UpdateExistingLordsInfo and SwitchRenameMode and begins a
//! game pause.
//!
//! The data: the campaign's `LordRoster` (m2_game::lords, kept in the
//! profile by `SaveStore::lords`), the world's `lord_candidates`,
//! `capture_lord`, `rename_unit` and `commit_lords`.

use m2_game::lords::LordRoster;
use m2_ui::{Gui, Input, ListItem, UiEvent, Value, Window};
use m2_vfs::Vfs;

use crate::world::{Id, World};

/// A hero of the finished level who may become a lord.
#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    pub id: Id,
    /// The raw def (`hero_warrior`, …).
    pub unit_type: String,
    pub name: String,
    pub level: u32,
}

/// What the player chose.
#[derive(Debug, Clone, PartialEq)]
pub enum Act {
    None,
    /// `but_proceed`: commit the lords, then the campaign map.
    Proceed,
    /// `but_back`: replay the level.
    Back,
    /// `but_back` with no lord chosen: the game asks first
    /// (`#uiLordErrorHeader` / `#uiLordError`); a second Back replays.
    ConfirmBack,
}

pub struct LordsTransfer {
    pub win: Window,
    /// The local player's kingdom.
    pub kingdom: usize,
    /// The mission just won (the key of a lord made now).
    pub mission: String,
    pub heroes: Vec<Candidate>,
    pub sel_hero: Option<usize>,
    /// The hero chosen as this mission's lord.
    pub chosen: Option<usize>,
    /// The campaign's lords (a working copy, stored on Proceed).
    pub roster: LordRoster,
    pub sel_lord: Option<usize>,
    /// The no-lord warning was shown.
    warned: bool,
}

fn set(win: &mut Window, name: &str, prop: &str, v: Value) {
    if let Some(c) = win.root.find_mut(name) {
        c.props.set(prop, v);
    }
}

impl LordsTransfer {
    pub fn open(gui: &Gui, vfs: &Vfs, world: &World, roster: LordRoster, size: (i32, i32)) -> anyhow::Result<LordsTransfer> {
        let kingdom = world.player.unwrap_or(0);
        let mission = world.mission_name();
        let mut ids = world.lord_candidates(kingdom);
        ids.sort_unstable();
        let heroes = ids
            .into_iter()
            .filter_map(|id| world.capture_lord(id, &mission).map(|r| Candidate { id, unit_type: r.unit_type, name: r.name, level: r.level }))
            .collect();
        let mut win = gui.window(vfs, "LORD_TRANSFER")?;
        win.layout(size.0, size.1);
        let mut t = LordsTransfer { win, kingdom, mission, heroes, sel_hero: None, chosen: None, roster, sel_lord: None, warned: false };
        t.refresh(gui, vfs);
        Ok(t)
    }

    /// The name and level shown as this mission's lord (SetSelectedLord):
    /// the chosen hero, else the lord already made here (FindPreviousLord).
    pub fn current(&self) -> Option<(String, u32)> {
        match self.chosen.and_then(|i| self.heroes.get(i)) {
            Some(h) => Some((h.name.clone(), h.level)),
            None => self.roster.get(&self.mission).map(|l| (l.name.clone(), l.level)),
        }
    }

    /// FillLists, UpdateExistingLordsInfo.
    pub fn refresh(&mut self, gui: &Gui, vfs: &Vfs) {
        if self.sel_lord.is_some_and(|i| i >= self.roster.lords.len()) {
            self.sel_lord = None;
        }
        let row = |name: &str, level: u32| ListItem {
            captions: vec![("obj_name".into(), name.to_owned()), ("obj_text".into(), level.to_string())],
            textures: Vec::new(),
            vars: Vec::new(),
        };
        let heroes: Vec<ListItem> = self.heroes.iter().map(|h| row(&h.name, h.level)).collect();
        let lords: Vec<ListItem> = self.roster.lords.iter().map(|l| row(&l.name, l.level)).collect();
        self.win.fill_list(gui, vfs, "heroes_LIST", &heroes, self.sel_hero, None);
        self.win.fill_list(gui, vfs, "greveyard_LIST", &lords, self.sel_lord, None);
        let cur = self.current();
        set(&mut self.win, "selected_lord", "visible", Value::Bool(cur.is_some()));
        set(&mut self.win, "BUT_disband_lord", "active", Value::Bool(cur.is_some() || self.sel_lord.is_some()));
        set(&mut self.win, "but_transfer_hero", "active", Value::Bool(self.sel_hero.is_some()));
        let shown = self.sel_lord.and_then(|i| self.roster.lords.get(i)).map(|l| (l.name.clone(), l.level)).or(cur);
        let name = shown.as_ref().map(|s| s.0.clone()).unwrap_or_default();
        set(&mut self.win, "sel_obj_name2", "caption", Value::Str(name.clone()));
        set(&mut self.win, "EDIT_obj_name", "text", Value::Str(name));
        set(&mut self.win, "ENTITY_CARD", "visible", Value::Bool(shown.is_some()));
    }

    /// A GUI action of the window.
    pub fn action(&mut self, gui: &Gui, vfs: &Vfs, world: &mut World, action: &str, item: Option<usize>, list: &str) -> Act {
        match action {
            "LordsTransferWindowListItemClick" => {
                if list == "heroes_LIST" {
                    self.sel_hero = item;
                    self.sel_lord = None;
                } else if list == "greveyard_LIST" {
                    self.sel_lord = item;
                }
            }
            "LordsTransferWindowListItemDbClick" | "LordsTransferWindowTransfer" => {
                if list == "heroes_LIST" && item.is_some() {
                    self.sel_hero = item;
                }
                if self.sel_hero.is_some_and(|i| i < self.heroes.len()) {
                    self.chosen = self.sel_hero;
                    self.sel_lord = None;
                }
            }
            "LordsTransferWindowUnlord" => match self.sel_lord {
                Some(i) if i < self.roster.lords.len() => {
                    self.roster.lords.remove(i);
                    self.sel_lord = None;
                }
                _ if self.chosen.is_some() => self.chosen = None,
                _ => {
                    let m = self.mission.clone();
                    self.roster.lords.retain(|l| !l.mission.eq_ignore_ascii_case(&m));
                }
            },
            "LordsTransferWindowRename" => {
                let text = self.win.root.find("EDIT_obj_name").map(|c| c.props.str("text").trim().to_owned()).unwrap_or_default();
                if !text.is_empty() {
                    if let Some(m) = self.sel_lord.and_then(|i| self.roster.lords.get(i)).map(|l| l.mission.clone()) {
                        self.roster.rename(&m, &text);
                    } else if let Some(h) = self.chosen.and_then(|i| self.heroes.get_mut(i)) {
                        h.name = text.clone();
                        world.rename_unit(h.id, &text);
                    } else {
                        let m = self.mission.clone();
                        self.roster.rename(&m, &text);
                    }
                }
            }
            "LordsTransferWindowClose" => return Act::Proceed,
            "LordsTransferWindowBack" => {
                if self.current().is_none() && !self.warned {
                    self.warned = true;
                    return Act::ConfirmBack;
                }
                return Act::Back;
            }
            "LordsTransferWindowProcessBack" => return Act::Back,
            _ => return Act::None,
        }
        self.refresh(gui, vfs);
        Act::None
    }

    /// The commit 0x62e1c0 (Proceed): the living lords are captured again
    /// and the chosen hero becomes this mission's lord. Returns the roster
    /// to store in the profile.
    pub fn commit(mut self, world: &World) -> LordRoster {
        let chosen = self.chosen.and_then(|i| self.heroes.get(i)).map(|h| h.id);
        world.commit_lords(self.kingdom, chosen, &mut self.roster);
        self.roster
    }

    /// A mouse event: the actions it triggers (a press on a list row
    /// selects it; a second press on the selected hero makes it the lord).
    pub fn input(&mut self, gui: &Gui, vfs: &Vfs, world: &mut World, input: Input) -> Act {
        if let Input::Down { x, y, .. } = input {
            for list in ["heroes_LIST", "greveyard_LIST"] {
                if let Some(i) = self.win.list_item_at(list, x, y) {
                    let again = list == "heroes_LIST" && self.sel_hero == Some(i);
                    let a = if again { "LordsTransferWindowListItemDbClick" } else { "LordsTransferWindowListItemClick" };
                    return self.action(gui, vfs, world, a, Some(i), list);
                }
            }
        }
        let mut out = Act::None;
        for e in self.win.handle(input) {
            if let UiEvent::Message { action: Some(a), .. } = e {
                let r = self.action(gui, vfs, world, &a, None, "");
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

    /// 12_tradepost with three heroes: one becomes the mission's lord and is
    /// renamed; Proceed commits it into the roster.
    #[test]
    fn install_lords_transfer_makes_a_lord() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let vfs = std::sync::Arc::new(vfs);
        let gui = Gui::load(&vfs).unwrap();
        let mut world = World::load(vfs.clone(), "map/campaign_01/12_trade_posts", 0.0, 1).unwrap();
        let k = world.player.unwrap();
        let castle = world.ents.values().filter(|e| e.kingdom == Some(k) && e.def.is_building()).map(|e| e.pos).next().unwrap();
        for i in 0..3 {
            let p = m2_sim::loco::V2::new(castle.x + 8.0 + i as f32, castle.y + 8.0);
            world.spawn_unit_at("hero_warrior", p, Some(k), None).expect("a hero");
        }
        let mut t = LordsTransfer::open(&gui, &vfs, &world, LordRoster::default(), (1024, 768)).unwrap();
        assert_eq!(t.heroes.len(), 3, "{:?}", t.heroes);
        assert!(t.current().is_none());
        assert_eq!(t.action(&gui, &vfs, &mut world, "LordsTransferWindowBack", None, ""), Act::ConfirmBack);
        t.action(&gui, &vfs, &mut world, "LordsTransferWindowListItemClick", Some(1), "heroes_LIST");
        t.action(&gui, &vfs, &mut world, "LordsTransferWindowTransfer", None, "");
        assert_eq!(t.current().map(|c| c.0), Some(t.heroes[1].name.clone()));
        set(&mut t.win, "EDIT_obj_name", "text", Value::Str("Sir Ronald".into()));
        t.action(&gui, &vfs, &mut world, "LordsTransferWindowRename", None, "");
        assert_eq!(t.action(&gui, &vfs, &mut world, "LordsTransferWindowClose", None, ""), Act::Proceed);
        let mission = t.mission.clone();
        let roster = t.commit(&world);
        let lord = roster.get(&mission).expect("the mission's lord");
        assert_eq!(lord.name, "Sir Ronald");
        assert_eq!(lord.unit_type, "hero_warrior");
        assert_eq!(roster.lords.len(), 1);
    }
}
