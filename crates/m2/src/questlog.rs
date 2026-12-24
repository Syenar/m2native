//! The quest log (`QUEST_LOG`, Game::Ui::QuestlogWindow, ctor 0x609ac0;
//! opened by QuestlogOpenAction 0x60a3f0 from `but_qlog` or J, filled by
//! 0x60a5e0, a row picked by QuestSelectAction 0x60a410 → 0x609b60).
//!
//! The player's launched, visible quests: main quests in `LIST_mainquest`,
//! the others in `LIST_quest`, active ones first. A row shows the title in
//! the status colour (`GUI_QUEST_STATUS_ACTIVE/COMPLETE/FAILED`) and the
//! status icon (`ICON_QUEST_STATUS_*`); the picked quest's title, status
//! (`#uiQuestStatusActive/Complete/Failed`), counter text and description
//! fill the right side. Enter, Escape and J close it (0x60a280).

use m2_game::mission::QuestState;
use m2_ui::{Gui, Input, ListItem, Value, Window};
use m2_vfs::Vfs;

use crate::world::World;

#[derive(Debug, Clone, PartialEq)]
pub struct QuestRow {
    /// Index into the mission's quests.
    pub index: usize,
    pub main: bool,
    pub title: String,
    pub description: String,
    pub counter_text: String,
    pub state: QuestState,
    /// The counter's remaining value (`quest_counter_remain`), `None`
    /// when the quest has no counter the port runs.
    pub remain: Option<f32>,
}

/// The quest's ScriptCounter (quest +0xf0, made from `Counter_type` by
/// 0x6694f0): the remaining value 0x706270 is `count - current` kept
/// within `[0, count]`; TagsScriptCounter's current (0x705e00) counts the
/// entities with the tag, units only while alive [O].
pub fn remain(w: &World, d: &m2_game::mission::QuestData, launched: Option<i64>) -> Option<f32> {
    match d.counter_type.as_str() {
        "tags" | "tag" => {
            let n = w.ents.values().filter(|e| crate::world::script::has_tag(e, &d.tag) && (!e.is_unit() || e.alive)).count() as f32;
            let c = d.count as f32;
            Some((c - n).clamp(0.0, c.max(0.0)))
        }
        // RawScriptCounter (0x706a00; current as the raw counter term,
        // 0x7071f0 / 0x706bf0): the kingdom's living entities of the raws
        // plus those ordered at its buildings [O].
        "raw" => {
            let k = match d.kingdom.trim() {
                "" => None,
                n if n.eq_ignore_ascii_case("player") || n.eq_ignore_ascii_case("player_kingdom") => w.script_player().or(w.player),
                n => w.kingdoms.find(n),
            };
            let is = |r: &str| d.raws.iter().any(|x| x.eq_ignore_ascii_case(r));
            let n = w.ents.values().filter(|e| e.alive && (k.is_none() || e.kingdom == k) && is(&e.def.name)).count();
            let queued = w.ents.values().filter(|b| b.alive && (k.is_none() || b.kingdom == k)).flat_map(|b| b.hire.iter()).filter(|o| is(&o.name)).count();
            let c = d.count as f32;
            Some((c - (n + queued) as f32).clamp(0.0, c.max(0.0)))
        }
        // DaysScriptCounter (ctor 0x707570): reset to 0 when made, +1 on
        // every new day (event 0x6ad085, 0x707460) while active; current
        // 0x707730 [O]. The port counts the days begun since the quest
        // launched [I].
        "days" => {
            let day = |ms: i64| ms.div_euclid((crate::world::LONG_DAY as f64 * 1000.0) as i64);
            let n = launched.map_or(0, |t| day(w.now()) - day(t)) as f32;
            let c = d.count as f32;
            Some((c - n).clamp(0.0, c.max(0.0)))
        }
        _ => None,
    }
}

pub fn status(s: QuestState) -> (&'static str, &'static str, &'static str) {
    match s {
        QuestState::Active => ("#uiQuestStatusActive", "GUI_QUEST_STATUS_ACTIVE", "ICON_QUEST_STATUS_ACTIVE"),
        QuestState::Victory => ("#uiQuestStatusComplete", "GUI_QUEST_STATUS_COMPLETE", "ICON_QUEST_STATUS_COMPLETE"),
        QuestState::Defeat => ("#uiQuestStatusFailed", "GUI_QUEST_STATUS_FAILED", "ICON_QUEST_STATUS_FAILED"),
    }
}

/// The quests the log lists (0x60a5e0): launched, not hidden, the
/// player's (no kingdom named, or the player's), active first, then in
/// script order.
pub fn rows(w: &World) -> Vec<QuestRow> {
    let player = w.player.and_then(|k| w.kingdoms.list.get(k)).map(|k| k.name.to_ascii_lowercase());
    let mut v: Vec<QuestRow> = w
        .mission
        .script
        .quests
        .iter()
        .zip(&w.mission.quests)
        .enumerate()
        .filter(|(_, (q, r))| r.launched && !r.disabled && (q.data.kingdom.trim().is_empty() || player.as_deref() == Some(&q.data.kingdom.trim().to_ascii_lowercase())))
        .map(|(i, (q, r))| QuestRow { index: i, main: q.data.main, title: q.data.title.clone(), description: q.data.description.clone(), counter_text: q.data.counter_text.clone(), state: r.state, remain: remain(w, &q.data, r.launched_ms) })
        .collect();
    v.sort_by_key(|r| (r.state != QuestState::Active, r.index));
    v
}

pub struct QuestLog {
    pub rows: Vec<QuestRow>,
    /// The picked row (index into `rows`).
    pub sel: Option<usize>,
}

impl QuestLog {
    pub fn new(w: &World) -> QuestLog {
        let rows = rows(w);
        // The first main quest is picked when the window opens [I].
        let sel = rows.iter().position(|r| r.main).or((!rows.is_empty()).then_some(0));
        QuestLog { rows, sel }
    }

    fn list(&self, main: bool) -> Vec<usize> {
        (0..self.rows.len()).filter(|&i| self.rows[i].main == main).collect()
    }

    pub fn fill(&self, win: &mut Window, gui: &Gui, vfs: &Vfs) {
        for (list, main) in [("LIST_mainquest", true), ("LIST_quest", false)] {
            let idx = self.list(main);
            let items: Vec<ListItem> = idx
                .iter()
                .map(|&i| {
                    let r = &self.rows[i];
                    let (hint, color, icon) = status(r.state);
                    ListItem {
                        captions: Vec::new(),
                        textures: Vec::new(),
                        vars: vec![
                            ("quest_name".into(), Value::Str(gui.loc.resolve(&r.title).to_owned())),
                            ("quest_name_color".into(), Value::Str(color.into())),
                            ("quest_status_icon".into(), Value::Str(icon.into())),
                            ("panel_counter_visible".into(), Value::Bool(false)),
                            ("hint".into(), Value::Str(hint.into())),
                            ("tag".into(), Value::Str(r.index.to_string())),
                        ],
                    }
                })
                .collect();
            let sel = self.sel.and_then(|s| idx.iter().position(|&i| i == s));
            win.fill_list(gui, vfs, list, &items, sel, None);
        }
        let r = self.sel.and_then(|s| self.rows.get(s));
        let left = r.and_then(|r| r.remain);
        let (name, st, color, text, counter) = match r {
            Some(r) => {
                let (s, c, _) = status(r.state);
                (gui.loc.resolve(&r.title).to_owned(), gui.loc.resolve(s).to_owned(), c, gui.loc.resolve(&r.description).to_owned(), gui.loc.resolve(&r.counter_text).to_owned())
            }
            None => Default::default(),
        };
        win.set_var("quest_name", Value::Str(name));
        win.set_var("quest_status_text", Value::Str(st));
        if !color.is_empty() {
            win.set_var("quest_status_color", Value::Str(color.into()));
        }
        win.set_var("quest_text", Value::Str(text));
        // 0x609b60: the counter shows while the quest has a counter;
        // `quest_counter_remain` is its remaining value (%d), empty when
        // it has none.
        win.set_var("quest_counter_visible", Value::Bool(left.is_some() || !counter.trim().is_empty()));
        win.set_var("quest_counter_text", Value::Str(counter));
        win.set_var("quest_counter_remain", Value::Str(left.map(|v| format!("{}", v as i64)).unwrap_or_default()));
        // The icon and the hint are set to an empty static string
        // (DAT_00a1274c) whatever the counter [O]; the layout's ICON_TIME /
        // "uiTimeCount" are editor samples.
        win.set_var("quest_counter_icon", Value::Str(String::new()));
        win.set_var("quest_counter_hint", Value::Str(String::new()));
        for (n, on) in [("LIST_event_log_vis", false), ("BUT_event_log_vis", false), ("BUT_chat_log_vis", false), ("LIST_chat_log_vis", false)] {
            win.set_var(n, Value::Bool(on));
        }
        if let Some(c) = win.root.find_mut("select_quest_description") {
            c.props.set("word_wrap", Value::Bool(true));
        }
    }

    /// A press on a row picks it. True when the window must be refilled.
    pub fn input(&mut self, win: &Window, input: Input) -> bool {
        let Input::Down { x, y, .. } = input else { return false };
        for (list, main) in [("LIST_mainquest", true), ("LIST_quest", false)] {
            if let Some(i) = win.list_item_at(list, x, y) {
                if let Some(&r) = self.list(main).get(i) {
                    self.sel = Some(r);
                    return true;
                }
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn install_quest_log_lists_the_launched_quests() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let gui = Gui::load(&vfs).unwrap();
        let vfs = std::sync::Arc::new(vfs);
        let mut w = World::load(vfs.clone(), "map/single_missions/single_01", 0.0, 1).unwrap();
        for _ in 0..40 {
            w.quant(crate::world::TICK_MS);
        }
        let q = QuestLog::new(&w);
        assert!(!q.rows.is_empty(), "single_01 launches its quests at the start");
        assert!(q.rows.iter().all(|r| w.mission.quests[r.index].launched));
        let mut win = gui.window(&vfs, "QUEST_LOG").unwrap();
        win.layout(1024, 768);
        q.fill(&mut win, &gui, &vfs);
        win.layout(1024, 768);
        // Three rows show in each list (`i_size_rows` 3).
        for (l, main) in [("LIST_mainquest", true), ("LIST_quest", false)] {
            let shown = win.root.find(l).unwrap().children.iter().filter(|c| c.name.starts_with("item") && c.name != "item_selected").count();
            assert_eq!(shown, q.rows.iter().filter(|r| r.main == main).count().min(3), "{l}");
        }
        assert!(!win.root.find("select_quest_name").unwrap().props.str("caption").is_empty());
        assert_eq!(status(QuestState::Victory).2, "ICON_QUEST_STATUS_COMPLETE");
    }

    #[test]
    fn install_quest_counters_count_down() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let vfs = std::sync::Arc::new(vfs);
        let w = World::load(vfs, "map/single_missions/single_01", 0.0, 1).unwrap();
        let mut d = m2_game::mission::QuestData { counter_type: "raw".into(), raws: vec!["castle".into()], kingdom: "player".into(), count: 3.0, ..Default::default() };
        // The player owns one castle: two to go.
        let castles = w.ents.values().filter(|e| e.alive && e.kingdom == w.player && e.def.name.eq_ignore_ascii_case("castle")).count() as f32;
        assert_eq!(remain(&w, &d, None), Some((3.0 - castles).max(0.0)));
        d.counter_type = "days".into();
        // Launched now: no day has begun since.
        assert_eq!(remain(&w, &d, Some(w.now())), Some(3.0));
        d.counter_type = "none".into();
        assert_eq!(remain(&w, &d, None), None);
    }
}
