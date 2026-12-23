//! Campaigns: the level graph of `map/<campaign>/campaign.xml` and which
//! levels a player can play next (docs/saves.md §5).
//!
//! Traced with REA in Majesty2.exe (decompile-all evidence of the exe):
//!
//! * `CampaignsManager::LoadFromNode` 0x436190 finds every `campaign.xml`
//!   under `/map/` (at most 5 campaigns).
//! * The level reader 0x75b330 reads `trueFolder`, `hasAftermath`,
//!   `hasStartingShop`, `showOnStrategicMap`, `isMovieOnly`, `hidden`
//!   (+0x582, kept at +0x583), `repeatable` (+0x581, default true), the
//!   medal `condition` (+0x554, 0x75aae0: `goldVictory` 3, `silverVictory` 2,
//!   `bronzeVictory` 1, none -3) and `ExtraConditions` (`LevelsToComplete`,
//!   `QuestsToComplete`, `s_operator`).
//! * Level state +0x540: 0 open, 1 complete, 2 closed. A new campaign
//!   (0x75f120) opens every level, clears its result (+0x52c = -3) and
//!   restores `hidden`.
//! * `Level::HasAvailableLevels` 0x759fb0: an open level without a medal
//!   condition is available; a complete level passes the question on to the
//!   levels of its `NextLevelSet`; a closed one has none.
//!   `Campaign::HasAvalibleLevels` 0x75e790 asks each root level.
//! * `Level::MakeComplete` 0x759d70 (result r, a medal; -2 and -3 do
//!   nothing): the level is complete with result r. If it has no medal
//!   condition, every other level without one that shares a parent with it
//!   (a level whose `NextLevelSet` names both) and is repeatable or not
//!   complete is closed. Then each level of its own `NextLevelSet` that is
//!   repeatable or not complete is opened (result -3, shown) when r reaches
//!   its medal condition and its extra conditions hold (0x759950), and
//!   closed otherwise.
//! * Extra conditions 0x759950: true without a checker; otherwise every
//!   `LevelsToComplete` level must be complete (checker
//!   `LevelConditionsChecker::IsLevelComplete`) and every
//!   `QuestsToComplete` quest done as listed, joined by `s_operator`
//!   ([I]: AND unless the operator is `OR`; the operator table was not read
//!   entry by entry).

use std::collections::BTreeMap;

use m2_txml::{Node, Value};

/// Level state (+0x540).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum LevelState {
    Open,
    Complete,
    Closed,
}

/// No medal condition / no result (-3).
pub const NO_MEDAL: i32 = -3;

#[derive(Debug, Clone, PartialEq)]
pub struct Level {
    pub name: String,
    /// Map folder under the campaign folder.
    pub folder: String,
    pub root: bool,
    pub hidden: bool,
    pub movie_only: bool,
    pub repeatable: bool,
    pub show_on_map: bool,
    /// Medal the previous level must reach (3 gold, 2 silver, 1 bronze, -3 none).
    pub condition: i32,
    /// Position on the strategic map, 0..1.
    pub location: (f32, f32),
    pub button_active: String,
    pub button_passed: String,
    pub levels_to_complete: Vec<String>,
    /// Quest name and whether it must be done.
    pub quests_to_complete: Vec<(String, bool)>,
    pub or: bool,
    pub next: Vec<String>,
    pub show_levels: Vec<String>,
    pub open_crown: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Campaign {
    pub name: String,
    /// Folder of `campaign.xml` (`map/campaign_01`).
    pub dir: String,
    pub loc_name: String,
    pub loc_description: String,
    pub main: bool,
    pub select_picture: String,
    pub video: String,
    pub video_intro: String,
    pub video_outro: String,
    /// `CampaignCompleteInfo/Movies` (reader 0x765200, at most 4): the
    /// movies shown when the campaign is complete, each with the quests it
    /// needs done (`CompletedQuests`, empty: always) [O: the fields; I: the
    /// use].
    pub outros: Vec<Outro>,
    pub levels: Vec<Level>,
}

/// One `CampaignCompleteInfo` movie.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Outro {
    /// `s_movie` of `video/` (`s_effect` entries, the other kind, are
    /// skipped).
    pub movie: String,
    pub quests: Vec<String>,
}

/// A player's progress in one campaign.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Progress {
    pub state: Vec<LevelState>,
    pub result: Vec<i32>,
    pub hidden: Vec<bool>,
}

fn s(n: &Node, k: &str) -> String {
    match n.value(k) {
        Some(Value::Str(v)) => v.clone(),
        _ => String::new(),
    }
}

fn b(n: &Node, k: &str, d: bool) -> bool {
    match n.value(k) {
        Some(Value::Bool(v)) => *v,
        Some(Value::Int(v)) => *v != 0,
        _ => d,
    }
}

fn strs(n: Option<&Node>, k: &str) -> Vec<String> {
    n.map(|n| n.values.iter().filter(|(kk, _)| kk == k).filter_map(|(_, v)| v.as_str()).filter(|v| !v.is_empty()).map(str::to_owned).collect()).unwrap_or_default()
}

/// The medal condition (0x75aae0).
pub fn medal(s: &str) -> i32 {
    match s {
        "goldVictory" => 3,
        "silverVictory" => 2,
        "bronzeVictory" => 1,
        _ => NO_MEDAL,
    }
}

impl Campaign {
    /// Parse `campaign.xml` (plain or binary TXML) found in folder `dir`.
    pub fn parse(dir: &str, data: &[u8]) -> Result<Campaign, String> {
        let root = m2_txml::parse_any(data).map_err(|e| e.to_string())?;
        let mut levels = Vec::new();
        for l in root.child("Levels").into_iter().flat_map(|n| n.children_named("Level")) {
            let ex = l.child("ExtraConditions");
            let quests = ex
                .and_then(|e| e.child("QuestsToComplete"))
                .map(|q| {
                    q.children
                        .iter()
                        .filter_map(|c| {
                            let name = s(c, "name");
                            (!name.is_empty()).then(|| (name, b(c, "done", true)))
                        })
                        .collect()
                })
                .unwrap_or_default();
            let loc = l.child("p2_location");
            let f = |k: &str| loc.and_then(|n| n.attribute(k)).and_then(|v| v.parse().ok()).unwrap_or(0.0);
            levels.push(Level {
                name: s(l, "name"),
                folder: s(l, "trueFolder"),
                root: b(l, "root", false),
                hidden: b(l, "hidden", false),
                movie_only: b(l, "isMovieOnly", false),
                repeatable: b(l, "repeatable", true),
                show_on_map: b(l, "showOnStrategicMap", true),
                condition: medal(&s(l, "condition")),
                location: (f("x"), f("y")),
                button_active: s(l, "buttonActive"),
                button_passed: s(l, "buttonPassed"),
                levels_to_complete: strs(ex.and_then(|e| e.child("LevelsToComplete")), "level"),
                quests_to_complete: quests,
                or: ex.map(|e| s(e, "operator")).is_some_and(|o| o.eq_ignore_ascii_case("OR")),
                next: strs(l.child("NextLevelSet"), "nextLevel"),
                show_levels: strs(l.child("OnLevelComplete").and_then(|o| o.child("ShowLevels")), "name"),
                open_crown: l.child("OnLevelComplete").map(|o| s(o, "openCrown")).unwrap_or_default(),
            });
        }
        if levels.is_empty() {
            return Err(format!("{dir}: no levels"));
        }
        Ok(Campaign {
            name: s(&root, "name"),
            dir: dir.to_owned(),
            loc_name: s(&root, "locName"),
            loc_description: s(&root, "locDescription"),
            main: b(&root, "main", false),
            select_picture: s(&root, "selectPicture"),
            video: s(&root, "video"),
            video_intro: s(&root, "videoINTRO"),
            video_outro: s(&root, "videoOUTRO"),
            outros: root
                .child("CampaignCompleteInfo")
                .and_then(|c| c.child("Movies"))
                .into_iter()
                .flat_map(|m| m.children_named("Movie"))
                .filter_map(|m| {
                    let movie = s(m, "movie");
                    (!movie.is_empty()).then(|| Outro { movie, quests: strs(m.child("CompletedQuests"), "quest") })
                })
                .take(4)
                .collect(),
            levels,
        })
    }

    /// The campaign is over: no level is left to play.
    pub fn finished(&self, p: &Progress) -> bool {
        self.available(p).is_empty()
    }

    /// The outro movies to show at the campaign's end: those whose
    /// completed quests are all done.
    pub fn outro_movies(&self, quest_done: &dyn Fn(&str) -> bool) -> Vec<String> {
        self.outros.iter().filter(|o| o.quests.iter().all(|q| quest_done(q))).map(|o| o.movie.clone()).collect()
    }

    /// Every campaign of a mounted install (`map/*/campaign.xml`), the main
    /// campaign first, then by folder.
    pub fn all(vfs: &m2_vfs::Vfs) -> Vec<Campaign> {
        let mut out: Vec<Campaign> = vfs
            .names()
            .into_iter()
            .filter(|n| n.starts_with("map/") && n.ends_with("/campaign.xml") && n.matches('/').count() == 2)
            .filter_map(|n| {
                let dir = n.trim_end_matches("/campaign.xml");
                let data = vfs.read(n).ok()?;
                Campaign::parse(dir, &data).map_err(|e| eprintln!("campaign {n}: {e}")).ok()
            })
            .collect();
        out.sort_by(|a, b| b.main.cmp(&a.main).then(a.dir.cmp(&b.dir)));
        out.truncate(5);
        out
    }

    pub fn level(&self, name: &str) -> Option<usize> {
        self.levels.iter().position(|l| l.name.eq_ignore_ascii_case(name))
    }

    /// Map folder of a level (`map/campaign_01/11_tutorial`).
    pub fn level_dir(&self, i: usize) -> String {
        format!("{}/{}", self.dir, self.levels[i].folder)
    }

    /// A new campaign (0x75f120): every level open, no results.
    pub fn start(&self) -> Progress {
        Progress {
            state: vec![LevelState::Open; self.levels.len()],
            result: vec![NO_MEDAL; self.levels.len()],
            hidden: self.levels.iter().map(|l| l.hidden).collect(),
        }
    }

    fn next_of(&self, i: usize) -> Vec<usize> {
        self.levels[i].next.iter().filter_map(|n| self.level(n)).collect()
    }

    /// The levels a player can play now (HasAvailableLevels 0x759fb0 from
    /// every root), in level order.
    pub fn available(&self, p: &Progress) -> Vec<usize> {
        let mut found = vec![false; self.levels.len()];
        let mut seen = vec![false; self.levels.len()];
        let mut stack: Vec<usize> = (0..self.levels.len()).filter(|&i| self.levels[i].root).collect();
        while let Some(i) = stack.pop() {
            if seen[i] {
                continue;
            }
            seen[i] = true;
            match p.state[i] {
                LevelState::Open if self.levels[i].condition == NO_MEDAL => found[i] = true,
                LevelState::Complete => stack.extend(self.next_of(i)),
                _ => {}
            }
        }
        (0..self.levels.len()).filter(|&i| found[i]).collect()
    }

    /// Extra conditions (0x759950).
    fn conditions(&self, i: usize, p: &Progress, quest_done: &dyn Fn(&str) -> bool) -> bool {
        let l = &self.levels[i];
        let mut checks = l.levels_to_complete.iter().map(|n| self.level(n).is_some_and(|j| p.state[j] == LevelState::Complete)).collect::<Vec<_>>();
        checks.extend(l.quests_to_complete.iter().map(|(q, done)| quest_done(q) == *done));
        if checks.is_empty() {
            return true;
        }
        if l.or {
            checks.iter().any(|c| *c)
        } else {
            checks.iter().all(|c| *c)
        }
    }

    /// `Level::MakeComplete` 0x759d70 with medal `result`, then the level's
    /// `ShowLevels` are shown.
    pub fn complete(&self, p: &mut Progress, i: usize, result: i32, quest_done: &dyn Fn(&str) -> bool) {
        if result == -2 || result == NO_MEDAL {
            return;
        }
        p.result[i] = result;
        p.state[i] = LevelState::Complete;
        if self.levels[i].condition == NO_MEDAL {
            for parent in (0..self.levels.len()).filter(|&j| self.next_of(j).contains(&i)) {
                for sib in self.next_of(parent) {
                    if sib != i && self.levels[sib].condition == NO_MEDAL && (self.levels[sib].repeatable || p.state[sib] != LevelState::Complete) {
                        p.state[sib] = LevelState::Closed;
                    }
                }
            }
        }
        for c in self.next_of(i) {
            if p.state[c] != LevelState::Complete || self.levels[c].repeatable {
                if result < self.levels[c].condition || !self.conditions(c, p, quest_done) {
                    p.state[c] = LevelState::Closed;
                } else {
                    p.state[c] = LevelState::Open;
                    p.result[c] = NO_MEDAL;
                    p.hidden[c] = false;
                }
            }
        }
        for n in &self.levels[i].show_levels {
            if let Some(j) = self.level(n) {
                p.hidden[j] = false;
            }
        }
    }
}

/// Progress of every campaign a profile has played, by campaign name.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Book {
    pub campaigns: BTreeMap<String, Progress>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lvl(name: &str, root: bool, next: &[&str], needs: &[&str]) -> Level {
        Level {
            name: name.into(),
            folder: name.into(),
            root,
            hidden: false,
            movie_only: false,
            repeatable: false,
            show_on_map: true,
            condition: NO_MEDAL,
            location: (0.0, 0.0),
            button_active: String::new(),
            button_passed: String::new(),
            levels_to_complete: needs.iter().map(|s| s.to_string()).collect(),
            quests_to_complete: Vec::new(),
            or: false,
            next: next.iter().map(|s| s.to_string()).collect(),
            show_levels: Vec::new(),
            open_crown: String::new(),
        }
    }

    /// The shape of Campaign_01's opening: intro opens the tutorial and the
    /// trade posts; the tutorial lists every level but only the ones whose
    /// conditions hold open; two levels both needed unlock the next.
    #[test]
    fn unlocks_follow_conditions() {
        let c = Campaign {
            name: "c".into(),
            dir: "map/c".into(),
            loc_name: String::new(),
            loc_description: String::new(),
            main: true,
            select_picture: String::new(),
            video: String::new(),
            video_intro: String::new(),
            video_outro: String::new(),
            outros: Vec::new(),
            levels: vec![
                lvl("intro", true, &["b", "a"], &[]),
                lvl("a", false, &["b", "c", "d", "e"], &[]),
                lvl("b", false, &["c", "d"], &[]),
                lvl("c", false, &["e"], &["b"]),
                lvl("d", false, &["e"], &["b"]),
                lvl("e", false, &[], &["c", "d"]),
            ],
        };
        let none = |_: &str| false;
        let mut p = c.start();
        assert_eq!(c.available(&p), [0]);
        c.complete(&mut p, 0, 1, &none);
        assert_eq!(c.available(&p), [1, 2]);
        c.complete(&mut p, 1, 1, &none);
        // a's children: b (no conditions) opens, c d e wait for b.
        assert_eq!(c.available(&p), [2]);
        c.complete(&mut p, 2, 1, &none);
        assert_eq!(c.available(&p), [3, 4]);
        c.complete(&mut p, 3, 1, &none);
        // Finishing c closes its sibling d (both children of a and b) ...
        assert_eq!(p.state[4], LevelState::Closed);
        assert_eq!(c.available(&p), Vec::<usize>::new());
        // ... so e (needs c and d) is out of reach, as in the game.
        c.complete(&mut p, 0, -3, &none);
        assert_eq!(p.state[0], LevelState::Complete);
    }

    /// Every shipped campaign parses and its first levels are reachable;
    /// walking each campaign by always finishing the first available level
    /// ends with every level that has a map folder complete or closed.
    #[test]
    fn install_campaigns() {
        let Some(vfs) = crate::install::vfs() else { return };
        let all = Campaign::all(&vfs);
        assert!(all.iter().any(|c| c.name == "Campaign_01"), "{:?}", all.iter().map(|c| &c.name).collect::<Vec<_>>());
        for c in &all {
            let mut p = c.start();
            let first = c.available(&p);
            assert!(!first.is_empty(), "{}", c.name);
            let mut played = 0;
            while let Some(&i) = c.available(&p).first() {
                if !c.levels[i].movie_only {
                    assert!(vfs.exists(&format!("{}/{}.mi", c.level_dir(i), c.levels[i].folder)) || vfs.names().iter().any(|n| n.starts_with(&format!("{}/", c.level_dir(i)))), "{}: {}", c.name, c.level_dir(i));
                }
                c.complete(&mut p, i, 1, &|_| true);
                played += 1;
                assert!(played < 100);
            }
            eprintln!("{}: {} levels, {played} played in order", c.name, c.levels.len());
            assert_eq!(played, c.levels.len(), "{}: every level is played on the way", c.name);
            assert!(c.finished(&p));
            // Every outro movie named is shipped.
            for m in c.outro_movies(&|_| true) {
                assert!(vfs.exists(&format!("video/{}", m.to_ascii_lowercase())), "{}: outro {m}", c.name);
            }
            if c.name == "Campaign_01" {
                assert_eq!(c.outro_movies(&|_| false), ["M2_Campaign01_OUTRO_1024_theora.ogg"]);
            }
        }
    }
}
