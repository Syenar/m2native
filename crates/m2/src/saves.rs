//! Save games on disk, laid out as the shipped game lays them out
//! (docs/saves.md).
//!
//! The game (Majesty2.exe, REA decompile-all evidence of the exe) keeps a
//! profile folder `profiles\<id>\` (0x4ad9d0) with `saves\` (0x4ae9a0);
//! `SaveLoadManager` 0x4e1150 splits it into `saves\singles\` and
//! `saves\campaigns\` (0x4def20 picks campaigns while a campaign runs). A
//! save is a folder: a new one is `Save<N>` with the first N whose
//! `info.sav` does not exist (0x4df3d0); saving under a name that exists
//! reuses that save's folder (0x4e02c0). It holds `info.sav` (the header,
//! SDL; writer 0x48e0e0, reader 0x48e4c0), the world (`map.sav`,
//! `mission.sav`, `state.sav`), `kingdoms.fogmap.tga` and `sshot.dds`.
//!
//! The port writes the same folders under its own profile (never the
//! game's): `info.sav` with the game's blocks (`name`, `campaing_id`,
//! `origin`, `savemethod`, `systime`, `day`) plus an `m2native` block, and
//! the whole world state in `state.sav` (`World::state`, deflated). The
//! explored fog maps and everything else the shipped `map.sav` /
//! `mission.sav` / `kingdoms.fogmap.tga` hold are inside `state.sav`.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use m2_sdl::Value;

/// `savemethod` (0x4e02c0's second argument): autosave 0, quick save 1
/// (0x4abb70), a named save 2 (0x613f40, the console 0x55d490).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveMethod {
    Auto,
    Quick,
    Named,
}

impl SaveMethod {
    fn code(self) -> i64 {
        match self {
            SaveMethod::Auto => 0,
            SaveMethod::Quick => 1,
            SaveMethod::Named => 2,
        }
    }
    fn from_code(c: i64) -> SaveMethod {
        match c {
            0 => SaveMethod::Auto,
            1 => SaveMethod::Quick,
            _ => SaveMethod::Named,
        }
    }
}

/// `info.sav`: what the load list shows without reading the world.
#[derive(Debug, Clone, PartialEq)]
pub struct SaveInfo {
    pub name: String,
    /// The campaign (`Campaign_01`), empty for a single mission.
    pub campaign: String,
    /// The campaign level, empty for a single mission (port extension).
    pub level: String,
    /// The mission's eLocation, `single_missions/single_01:single_01`.
    pub origin: String,
    pub method: SaveMethod,
    /// Local time of the save: year, month, day, hour, minute, second.
    pub systime: [u32; 6],
    /// The game day (0x48e070 reads the days counter).
    pub day: i32,
    /// Map folder, `map/single_missions/single_01` (port extension).
    pub map: String,
    /// Camera target x, y and distance (port extension).
    pub camera: [f32; 3],
}

/// One save folder.
#[derive(Debug, Clone, PartialEq)]
pub struct SaveEntry {
    pub dir: PathBuf,
    pub info: SaveInfo,
    /// A save of the original game (in its own profile, read only; loaded
    /// with `Game::load_orig`, docs/saves.md §7).
    pub orig: bool,
}

const STATE_MAGIC: &[u8; 4] = b"M2NS";

/// The local time now, as `systime` holds it (GetLocalTime in 0x48e070).
pub fn now() -> [u32; 6] {
    use chrono::{Datelike, Timelike};
    let t = chrono::Local::now();
    [t.year() as u32, t.month(), t.day(), t.hour(), t.minute(), t.second()]
}

/// `QuickSave-` + 0x4ac390's stamp `%02d%02d%02d_%02d-%02d-%02d` (day,
/// month, year - 2000, hour, minute, second).
pub fn quick_name(t: [u32; 6]) -> String {
    format!("QuickSave-{:02}{:02}{:02}_{:02}-{:02}-{:02}", t[2], t[1], t[0].saturating_sub(2000), t[3], t[4], t[5])
}

/// The name SAVE_GAME offers (0x613850): `"%1% (%2%/%3% %4%:%5%)"`, the
/// mission's name with the month, day, hour and minute.
pub fn default_name(mission: &str, t: [u32; 6]) -> String {
    format!("{mission} ({:02}/{:02} {:02}:{:02})", t[1], t[2], t[3], t[4])
}

fn quote(s: &str) -> String {
    format!("\"{}\"", s.replace(['"', '\r', '\n'], " "))
}

impl SaveInfo {
    pub fn to_sdl(&self) -> String {
        let t = self.systime;
        format!(
            "{{name {}}}\n{{campaing_id {}}}\n{{origin {}}}\n{{savemethod {}}}\n{{systime {} {} {} {} {} {}}}\n{{day {}}}\n{{m2native {{map {}}} {{level {}}} {{camera {} {} {}}}}}\n",
            quote(&self.name),
            quote(&self.campaign),
            quote(&self.origin),
            self.method.code(),
            t[0],
            t[1],
            t[2],
            t[3],
            t[4],
            t[5],
            self.day,
            quote(&self.map),
            quote(&self.level),
            self.camera[0],
            self.camera[1],
            self.camera[2]
        )
    }

    pub fn parse(data: &[u8]) -> Result<SaveInfo> {
        let doc = m2_sdl::parse(data).map_err(|e| anyhow::anyhow!("info.sav: {e:?}"))?;
        let mut i = SaveInfo {
            name: String::new(),
            campaign: String::new(),
            level: String::new(),
            origin: String::new(),
            method: SaveMethod::Named,
            systime: [0; 6],
            day: 0,
            map: String::new(),
            camera: [0.0; 3],
        };
        let s = |n: &m2_sdl::Node| n.value(0).and_then(Value::as_str).unwrap_or("").to_owned();
        for n in doc.nodes() {
            match n.name.as_str() {
                "name" => i.name = s(n),
                "campaing_id" => i.campaign = s(n),
                "origin" => i.origin = s(n),
                "savemethod" => i.method = SaveMethod::from_code(n.value(0).and_then(Value::as_i64).unwrap_or(2)),
                "systime" => {
                    for (k, v) in n.values().filter_map(Value::as_i64).take(6).enumerate() {
                        i.systime[k] = v.max(0) as u32;
                    }
                }
                "day" => i.day = n.value(0).and_then(Value::as_i64).unwrap_or(0) as i32,
                "m2native" => {
                    if let Some(c) = n.child("map") {
                        i.map = s(c);
                    }
                    if let Some(c) = n.child("level") {
                        i.level = s(c);
                    }
                    if let Some(c) = n.child("camera") {
                        for (k, v) in c.values().filter_map(Value::as_f64).take(3).enumerate() {
                            i.camera[k] = v as f32;
                        }
                    }
                }
                _ => {}
            }
        }
        if i.systime[1] == 0 {
            // 0x48e800: "bad game save time - probably game save format is obsolete".
            bail!("bad game save time");
        }
        Ok(i)
    }

    /// The header of an original save, for the load list.
    pub fn from_orig(i: &m2_origsave::OrigInfo) -> SaveInfo {
        SaveInfo {
            name: i.name.clone(),
            campaign: if i.is_campaign() { i.campaign_id.clone() } else { String::new() },
            level: String::new(),
            origin: i.origin.clone(),
            method: SaveMethod::from_code(i.savemethod),
            systime: i.systime,
            day: i.day as i32,
            map: i.map_dir().unwrap_or_default(),
            camera: [0.0; 3],
        }
    }

    /// The load list's line (0x48e800): the name, or "Quick save" /
    /// "Autosave" (`#uiQuicksave` / `#uiAutosave`) by method, the mission,
    /// the day and `%1%/%2% %3%:%4%` (month/day hour:minute).
    pub fn label(&self, loc: &m2_ui::Localization, mission: &str) -> String {
        let name = match self.method {
            SaveMethod::Quick => loc.resolve("#uiQuicksave").to_owned(),
            SaveMethod::Auto => loc.resolve("#uiAutosave").to_owned(),
            SaveMethod::Named => self.name.clone(),
        };
        let t = self.systime;
        format!("{name}\n{mission}, day {} - {:02}/{:02} {:02}:{:02}", self.day.max(1), t[1], t[2], t[3], t[4])
    }
}

/// The save folders of one profile.
#[derive(Debug, Clone)]
pub struct SaveStore {
    /// `.../profiles/<id>/`
    pub profile: PathBuf,
}

impl SaveStore {
    /// The port's profile: `M2NATIVE_PROFILE` if set, else `profiles/0`
    /// beside the settings file (`%APPDATA%\m2native\` on Windows). Never
    /// the game's own `Documents\majesty2\profiles`.
    pub fn default_profile() -> SaveStore {
        if let Some(p) = std::env::var_os("M2NATIVE_PROFILE") {
            return SaveStore::at(p);
        }
        let env = m2_launch::locate::SearchEnv::from_process();
        let base = m2_launch::config::Config::default_path(&env).and_then(|p| p.parent().map(Path::to_path_buf)).unwrap_or_else(|| PathBuf::from("."));
        SaveStore::at(base.join("profiles").join("0"))
    }

    pub fn at(profile: impl Into<PathBuf>) -> SaveStore {
        SaveStore { profile: profile.into() }
    }

    /// `saves\singles\` or `saves\campaigns\` (0x4e1150).
    pub fn root(&self, campaign: bool) -> PathBuf {
        self.profile.join("saves").join(if campaign { "campaigns" } else { "singles" })
    }

    /// Every readable save, newest first.
    pub fn list(&self, campaign: bool) -> Vec<SaveEntry> {
        let mut out = Vec::new();
        let Ok(rd) = std::fs::read_dir(self.root(campaign)) else { return out };
        for d in rd.flatten() {
            let dir = d.path();
            match std::fs::read(dir.join("info.sav")).map_err(anyhow::Error::from).and_then(|b| SaveInfo::parse(&b)) {
                Ok(info) if dir.join("state.sav").is_file() && !m2_origsave::is_orig_save(&dir) => out.push(SaveEntry { dir, info, orig: false }),
                _ => {}
            }
        }
        out.sort_by(|a, b| b.info.systime.cmp(&a.info.systime).then(a.info.name.cmp(&b.info.name)));
        out
    }

    /// Write a save: the folder of the save of the same name, else the
    /// first free `Save<N>` (0x4df3d0, 0x4e02c0). Updates the last save.
    pub fn write(&self, campaign: bool, info: &SaveInfo, state: &[u8]) -> Result<SaveEntry> {
        let root = self.root(campaign);
        std::fs::create_dir_all(&root).with_context(|| format!("creating {}", root.display()))?;
        let dir = match self.list(campaign).into_iter().find(|e| e.info.name == info.name) {
            Some(e) => e.dir,
            None => (0..)
                .map(|n| root.join(format!("Save{n}")))
                .find(|d| !d.join("info.sav").exists())
                .expect("a free folder"),
        };
        std::fs::create_dir_all(&dir)?;
        let mut z = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
        z.write_all(state)?;
        let mut data = STATE_MAGIC.to_vec();
        data.extend_from_slice(&1u32.to_le_bytes());
        data.extend_from_slice(&z.finish()?);
        std::fs::write(dir.join("state.sav"), data)?;
        std::fs::write(dir.join("info.sav"), info.to_sdl())?;
        self.set_last(campaign, &info.name)?;
        Ok(SaveEntry { dir, info: info.clone(), orig: false })
    }

    /// The world state of a save.
    pub fn read_state(&self, e: &SaveEntry) -> Result<Vec<u8>> {
        let data = std::fs::read(e.dir.join("state.sav"))?;
        if data.len() < 8 || &data[..4] != STATE_MAGIC {
            bail!("{}: not an m2native save", e.dir.display());
        }
        let mut out = Vec::new();
        flate2::read::DeflateDecoder::new(&data[8..]).read_to_end(&mut out)?;
        Ok(out)
    }

    /// The port's saves, then the original game's from its own profiles
    /// (`Documents\majesty2\profiles\<id>\saves\...`, read only), newest
    /// first: what LOAD_GAME lists.
    pub fn list_all(&self, campaign: bool) -> Vec<SaveEntry> {
        self.list_with(campaign, &m2_origsave::game_save_roots(campaign))
    }

    /// The port's saves and the original saves under `roots`.
    pub fn list_with(&self, campaign: bool, roots: &[PathBuf]) -> Vec<SaveEntry> {
        let mut out = self.list(campaign);
        for root in roots {
            for (dir, i) in m2_origsave::list(&root) {
                out.push(SaveEntry { dir, info: SaveInfo::from_orig(&i), orig: true });
            }
        }
        out.sort_by(|a, b| b.info.systime.cmp(&a.info.systime).then(a.info.name.cmp(&b.info.name)));
        out
    }

    /// Delete a save folder (the delete button after its confirm). The
    /// original game's saves are never deleted.
    pub fn delete(&self, e: &SaveEntry) -> Result<()> {
        if e.orig {
            bail!("{}: a save of the original game; delete it in the game", e.dir.display());
        }
        for f in ["info.sav", "state.sav"] {
            let p = e.dir.join(f);
            if p.exists() {
                std::fs::remove_file(p)?;
            }
        }
        let _ = std::fs::remove_dir(&e.dir);
        Ok(())
    }

    /// The newest quick save (quick load 0x4abfb0 takes the last save with
    /// savemethod 1 of the current mode).
    pub fn quick(&self, campaign: bool) -> Option<SaveEntry> {
        self.list(campaign).into_iter().find(|e| e.info.method == SaveMethod::Quick)
    }

    fn profile_file(&self) -> PathBuf {
        self.profile.join("m2native.profile")
    }

    /// `{last_saves {single ""} {campaign ""}}` of the profile (read
    /// 0x4ded80, written 0x4decd0): the save Continue loads.
    pub fn last(&self, campaign: bool) -> Option<SaveEntry> {
        let data = std::fs::read(self.profile_file()).ok()?;
        let doc = m2_sdl::parse(&data).ok()?;
        let ls = doc.nodes().find(|n| n.name == "last_saves")?;
        let name = ls.child(if campaign { "campaign" } else { "single" })?.value(0)?.as_str()?.to_owned();
        self.list(campaign).into_iter().find(|e| e.info.name == name)
    }

    fn set_last(&self, campaign: bool, name: &str) -> Result<()> {
        let (single, camp) = if campaign { (self.last_name(false), name.to_owned()) } else { (name.to_owned(), self.last_name(true)) };
        self.write_profile(&single, &camp, [0, 1, 2].map(|i| self.random(i)))
    }

    fn last_name(&self, campaign: bool) -> String {
        std::fs::read(self.profile_file())
            .ok()
            .and_then(|d| m2_sdl::parse(&d).ok())
            .and_then(|doc| doc.nodes().find(|n| n.name == "last_saves").and_then(|ls| ls.child(if campaign { "campaign" } else { "single" })).and_then(|n| n.value(0)).and_then(Value::as_str).map(str::to_owned))
            .unwrap_or_default()
    }

    fn write_profile(&self, single: &str, camp: &str, rnd: [bool; 3]) -> Result<()> {
        std::fs::create_dir_all(&self.profile)?;
        let text = format!(
            "{{last_saves {{single {}}} {{campaign {}}}}}\n{{randomizer {{rnd_camp {}}} {{rnd_single {}}} {{rnd_mplayer {}}}}}\n",
            quote(single),
            quote(camp),
            rnd[0] as u8,
            rnd[1] as u8,
            rnd[2] as u8
        );
        std::fs::write(self.profile_file(), text)?;
        Ok(())
    }

    /// The profile's `but_random` boxes, `{randomizer {rnd_camp}
    /// {rnd_single} {rnd_mplayer}}` (Profile +0xaaccc/+0xaaccd/+0xaacce,
    /// written 0x4ae060, read 0x4ae230) [O]: [`RND_CAMPAIGN`] for the
    /// campaign map, [`RND_SINGLE`] for the single mission window,
    /// [`RND_SERVER`] for the create-server popup. Each window shows its box
    /// as last left (0x604390, 0x608c50, 0x5f3100) and stores it when left
    /// (0x6035e0, 0x607b60, 0x5f3380).
    pub fn random(&self, which: usize) -> bool {
        const KEYS: [&str; 3] = ["rnd_camp", "rnd_single", "rnd_mplayer"];
        std::fs::read(self.profile_file())
            .ok()
            .and_then(|d| m2_sdl::parse(&d).ok())
            .and_then(|doc| doc.nodes().find(|n| n.name == "randomizer").and_then(|r| r.child(KEYS[which])).and_then(|n| n.value(0)).and_then(Value::as_i64))
            .is_some_and(|v| v != 0)
    }

    pub fn set_random(&self, which: usize, on: bool) -> Result<()> {
        if self.random(which) == on {
            return Ok(());
        }
        let mut rnd = [0, 1, 2].map(|i| self.random(i));
        rnd[which] = on;
        self.write_profile(&self.last_name(false), &self.last_name(true), rnd)
    }
}

/// [`SaveStore::random`]'s boxes.
pub const RND_CAMPAIGN: usize = 0;
pub const RND_SINGLE: usize = 1;
pub const RND_SERVER: usize = 2;

/// Campaign progress of the profile (`campaigns.sav`, SDL): per campaign
/// the state, medal and hidden flag of each level by name, and the
/// campaign played last (MENU_CAMPAIGN's Continue). The game keeps level
/// completion in its campaign saves (`Campaign::LoadState` 0x761260) and
/// statistics in the profile (`Profile::Store` 0x4ae350, `campaigns`).
impl SaveStore {
    fn campaigns_file(&self) -> PathBuf {
        self.profile.join("campaigns.sav")
    }

    fn campaigns_doc(&self) -> Option<m2_sdl::Document> {
        m2_sdl::parse(&std::fs::read(self.campaigns_file()).ok()?).ok()
    }

    /// The progress in campaign `c`, if it was started.
    pub fn campaign(&self, c: &m2_game::campaign::Campaign) -> Option<m2_game::campaign::Progress> {
        use m2_game::campaign::LevelState;
        let doc = self.campaigns_doc()?;
        let n = doc.nodes().find(|n| n.name == "campaign" && n.value(0).and_then(Value::as_str) == Some(c.name.as_str()))?;
        let mut p = c.start();
        for l in n.children().filter(|l| l.name == "level") {
            let Some(i) = l.value(0).and_then(Value::as_str).and_then(|name| c.level(name)) else { continue };
            let v: Vec<i64> = l.values().skip(1).filter_map(Value::as_i64).collect();
            if v.len() >= 3 {
                p.state[i] = match v[0] {
                    1 => LevelState::Complete,
                    2 => LevelState::Closed,
                    _ => LevelState::Open,
                };
                p.result[i] = v[1] as i32;
                p.hidden[i] = v[2] != 0;
            }
        }
        Some(p)
    }

    /// The campaign played last.
    pub fn last_campaign(&self) -> Option<String> {
        let doc = self.campaigns_doc()?;
        let last = doc.nodes().find(|n| n.name == "last").and_then(|n| n.value(0)).and_then(Value::as_str).map(str::to_owned);
        last
    }

    /// Store the progress in campaign `c` and make it the last one played.
    pub fn set_campaign(&self, c: &m2_game::campaign::Campaign, p: &m2_game::campaign::Progress) -> Result<()> {
        use m2_game::campaign::LevelState;
        let mut text = format!("{{last {}}}\n", quote(&c.name));
        if let Some(doc) = self.campaigns_doc() {
            for n in doc.nodes().filter(|n| n.name == "campaign" && n.value(0).and_then(Value::as_str) != Some(c.name.as_str())) {
                let name = n.value(0).and_then(Value::as_str).unwrap_or("");
                text += &format!("{{campaign {}", quote(name));
                for l in n.children().filter(|l| l.name == "level") {
                    let v: Vec<String> = l.values().map(|v| match v {
                        Value::Str(s) | Value::Word(s) => quote(s),
                        Value::Int(i) => i.to_string(),
                        Value::Float(f) => f.to_string(),
                    }).collect();
                    text += &format!("\n  {{level {}}}", v.join(" "));
                }
                text += "}\n";
            }
        }
        text += &format!("{{campaign {}", quote(&c.name));
        for (i, l) in c.levels.iter().enumerate() {
            let st = match p.state[i] {
                LevelState::Open => 0,
                LevelState::Complete => 1,
                LevelState::Closed => 2,
            };
            text += &format!("\n  {{level {} {st} {} {}}}", quote(&l.name), p.result[i], p.hidden[i] as u8);
        }
        text += "}\n";
        std::fs::create_dir_all(&self.profile)?;
        std::fs::write(self.campaigns_file(), text)?;
        Ok(())
    }
}

/// The lords of each campaign (the game keeps a `Lords` block per campaign
/// record of the profile, printed by 0x4ad180): `lords/<campaign>.json`.
impl SaveStore {
    fn lords_file(&self, campaign: &str) -> PathBuf {
        let safe: String = campaign.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' }).collect();
        self.profile.join("lords").join(format!("{safe}.json"))
    }

    pub fn lords(&self, campaign: &str) -> m2_game::lords::LordRoster {
        std::fs::read(self.lords_file(campaign)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    pub fn set_lords(&self, campaign: &str, roster: &m2_game::lords::LordRoster) -> Result<()> {
        let f = self.lords_file(campaign);
        std::fs::create_dir_all(f.parent().unwrap())?;
        std::fs::write(f, serde_json::to_vec_pretty(roster)?)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The `but_random` boxes live beside `last_saves` in the profile, each
    /// on its own, and neither write loses the other's.
    #[test]
    fn random_boxes_kept_in_profile() {
        let dir = std::env::temp_dir().join(format!("m2-rnd-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let store = SaveStore::at(dir.clone());
        assert!(!(0..3).any(|i| store.random(i)));
        store.set_random(RND_SINGLE, true).unwrap();
        store.set_last(true, "camp save").unwrap();
        assert_eq!([store.random(RND_CAMPAIGN), store.random(RND_SINGLE), store.random(RND_SERVER)], [false, true, false]);
        store.set_random(RND_SERVER, true).unwrap();
        store.set_random(RND_SINGLE, false).unwrap();
        assert_eq!([store.random(RND_CAMPAIGN), store.random(RND_SINGLE), store.random(RND_SERVER)], [false, false, true]);
        assert_eq!(store.last_name(true), "camp save");
        let text = std::fs::read_to_string(store.profile_file()).unwrap();
        assert!(text.contains("{randomizer {rnd_camp 0} {rnd_single 0} {rnd_mplayer 1}}"), "{text}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn lords_are_kept_per_campaign() {
        let dir = std::env::temp_dir().join(format!("m2-lords-{}", std::process::id()));
        let store = SaveStore::at(dir.clone());
        let mut r = m2_game::lords::LordRoster::default();
        r.commit(m2_game::lords::LordRecord { mission: "12_trade_posts".into(), name: "Ronald".into(), level: 3, ..Default::default() });
        store.set_lords("Campaign_01", &r).unwrap();
        assert_eq!(store.lords("Campaign_01"), r);
        assert!(store.lords("Campaign_Exp_01").lords.is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    fn info(name: &str, method: SaveMethod, t: [u32; 6]) -> SaveInfo {
        SaveInfo {
            name: name.into(),
            campaign: String::new(),
            level: String::new(),
            origin: "single_missions/single_01:single_01".into(),
            method,
            systime: t,
            day: 3,
            map: "map/single_missions/single_01".into(),
            camera: [1.5, -2.0, 40.0],
        }
    }

    #[test]
    fn names_follow_the_game() {
        let t = [2026, 12, 23, 9, 5, 7];
        assert_eq!(quick_name(t), "QuickSave-231226_09-05-07");
        assert_eq!(default_name("Romantics of the Road", t), "Romantics of the Road (12/23 09:05)");
    }

    #[test]
    fn info_round_trips() {
        let i = info("My save", SaveMethod::Named, [2026, 12, 23, 9, 5, 7]);
        assert_eq!(SaveInfo::parse(i.to_sdl().as_bytes()).unwrap(), i);
        let mut bad = i.clone();
        bad.systime[1] = 0;
        assert!(SaveInfo::parse(bad.to_sdl().as_bytes()).is_err());
    }

    /// Folders `Save0`, `Save1`...; a name saved again reuses its folder;
    /// the newest quick save and the last save are found; delete removes.
    #[test]
    fn store_folders() {
        let tmp = std::env::temp_dir().join(format!("m2native-saves-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let s = SaveStore::at(&tmp);
        let a = s.write(false, &info("a", SaveMethod::Named, [2026, 1, 1, 0, 0, 0]), b"state a").unwrap();
        let q = s.write(false, &info("q", SaveMethod::Quick, [2026, 1, 2, 0, 0, 0]), b"state q").unwrap();
        assert!(a.dir.ends_with("Save0") && q.dir.ends_with("Save1"), "{:?} {:?}", a.dir, q.dir);
        let a2 = s.write(false, &info("a", SaveMethod::Named, [2026, 1, 3, 0, 0, 0]), b"state a2").unwrap();
        assert_eq!(a2.dir, a.dir);
        assert_eq!(s.read_state(&a2).unwrap(), b"state a2");
        let l = s.list(false);
        assert_eq!(l.iter().map(|e| e.info.name.as_str()).collect::<Vec<_>>(), ["a", "q"]);
        assert_eq!(s.quick(false).unwrap().info.name, "q");
        assert_eq!(s.last(false).unwrap().info.name, "a");
        assert!(s.list(true).is_empty());
        s.delete(&l[0]).unwrap();
        assert_eq!(s.list(false).len(), 1);
        let _ = std::fs::remove_dir_all(&tmp);
    }

    /// LOAD_GAME lists the original game's saves beside the port's own,
    /// as read-only entries; the port's own list and quick save ignore
    /// them, and they cannot be deleted from here.
    #[test]
    fn original_saves_listed_read_only() {
        let tmp = std::env::temp_dir().join(format!("m2native-origlist-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let s = SaveStore::at(tmp.join("own"));
        s.write(false, &info("mine", SaveMethod::Named, [2026, 1, 1, 0, 0, 0]), b"state").unwrap();
        let root = tmp.join("game").join("saves").join("singles");
        let g = root.join("save0");
        std::fs::create_dir_all(&g).unwrap();
        std::fs::write(g.join("info.sav"), "{name \"QuickSave-020126_10-00-00\"}\r\n{campaing_id \"{00000000 00000000 00000000 00000000}\"}\r\n{origin \"single_missions/single_01:single_01\"}\r\n{savemethod 1}\r\n{systime 2026 1 2 10 0 0}\r\n{day 3}\r\n").unwrap();
        std::fs::write(g.join("mission.sav"), b"m2s v1.1").unwrap();
        let all = s.list_with(false, &[root]);
        assert_eq!(all.len(), 2);
        let o = &all[0];
        assert!(o.orig && o.info.method == SaveMethod::Quick && o.info.day == 3, "{o:?}");
        assert_eq!(o.info.map, "map/single_missions/single_01");
        assert!(!all[1].orig);
        assert_eq!(s.list(false).len(), 1);
        assert!(s.quick(false).is_none());
        assert!(s.delete(o).is_err());
        assert!(g.join("info.sav").exists());
        let _ = std::fs::remove_dir_all(&tmp);
    }

    /// The program's path for an original save (`M2_ORIG_SAVE`, skipped
    /// without it): Game::load_orig, the camera where the save had it, and
    /// frames played on.
    #[test]
    fn install_original_save_loads_as_game() {
        let Ok(dirs) = std::env::var("M2_ORIG_SAVE") else { return };
        let Some(vfs) = m2_game::install::vfs() else { return };
        let vfs = std::sync::Arc::new(vfs);
        let gui = m2_ui::Gui::load(&vfs).unwrap();
        for dir in dirs.split(';').filter(|d| !d.is_empty()) {
            let mut g = crate::game::Game::load_orig(vfs.clone(), &gui, Path::new(dir), 7, (1280, 720)).unwrap();
            assert!(g.cam.cam.distance > 0.0);
            let t0 = g.world.now();
            for _ in 0..100 {
                g.frame(crate::world::TICK_MS);
            }
            assert!(g.world.now() > t0);
        }
    }

    /// The program's path: a mission played, saved through the store
    /// (info.sav + compressed state.sav), loaded back as a Game, and both
    /// run on with the same hash at every tick.
    #[test]
    fn install_game_save_round_trip() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let vfs = std::sync::Arc::new(vfs);
        let gui = m2_ui::Gui::load(&vfs).unwrap();
        let mut a = crate::game::Game::load(vfs.clone(), &gui, "single_01", 7, (1280, 720)).unwrap();
        for _ in 0..300 {
            a.frame(crate::world::TICK_MS);
        }
        let root = std::env::temp_dir().join(format!("m2native-game-save-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let store = SaveStore::at(&root);
        let info = a.save_info("round trip", SaveMethod::Named);
        assert_eq!(info.origin, "single_missions/single_01:single_01");
        let e = store.write(false, &info, &a.world.state().unwrap()).unwrap();
        let listed = store.list(false);
        assert_eq!(listed.len(), 1);
        let st = store.read_state(&listed[0]).unwrap();
        let mut b = crate::game::Game::load_save(vfs.clone(), &gui, &st, &e.info, (1280, 720)).unwrap();
        assert_eq!(a.world.hash(), b.world.hash());
        assert_eq!(b.cam.cam.distance, a.cam.cam.distance);
        // The end screen's statistics come back (game_statistic, 0x86e340).
        assert!(!a.world.stats.kingdoms.is_empty());
        assert_eq!(a.world.stats, b.world.stats);
        for t in 0..300 {
            a.frame(crate::world::TICK_MS);
            b.frame(crate::world::TICK_MS);
            assert_eq!(a.world.hash(), b.world.hash(), "tick {t} after load");
        }
        assert_eq!(a.world.stats, b.world.stats);
        let _ = std::fs::remove_dir_all(&root);
    }
}
