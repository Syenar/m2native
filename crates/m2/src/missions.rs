//! The Single Mission list (docs/play.md, docs/saves.md §6).
//!
//! `SelectSingleMissionWindow` (Majesty2.exe, REA decompile-all evidence of
//! the exe) fills `LIST_mission` in 0x608670 / 0x608a00 from:
//!
//! 1. every `.mi` under `/map/Single_missions` (`xRepository::eSelect`
//!    0x5e8f80 with the extension filter 0x4722d0); the folder is the path
//!    between the first and last `/`, the mission the file's stem. The
//!    profile's `user_maps` are mounted there too (0x72bc60);
//! 2. the shop's missions (catalogue 0x484c60: `pp01`, `pp03`, `pp05`,
//!    `pp06`, `pp11`..`pp14`, located at `/map/<path>.mi`) the player owns.
//!
//! A row shows the title: `name` of an optional `<mission>.info` beside the
//! `.mi` (0x471e30), else `#<mission>_name` (0x46eae0). Selecting a row
//! (0x608100, 0x607be0) shows the title, the description (`description` of
//! the `.info`, else `#<mission>_briefing`, 0x409cc0) and
//! `<folder>/mission_image.dds`, and keeps the eLocation `folder:mission`
//! for Start (0x6ddd18, then evLoadSelectedMission 0x6ddd16).

use m2_vfs::Vfs;

/// The shop missions of the catalogue 0x484c60.
pub const SHOP_MISSIONS: [&str; 8] = ["pp01", "pp03", "pp05", "pp06", "pp11", "pp12", "pp13", "pp14"];

#[derive(Debug, Clone, PartialEq)]
pub struct MissionEntry {
    /// Map folder, `map/single_missions/single_01`.
    pub dir: String,
    /// Mission name, `single_01`.
    pub name: String,
    /// Title text (a `#key` or the `.info` name).
    pub title: String,
    /// Description text (a `#key` or the `.info` description).
    pub description: String,
    /// `mission_image.dds` path, when the folder has one.
    pub image: Option<String>,
    /// From the shop catalogue.
    pub shop: bool,
}

impl MissionEntry {
    /// The eLocation the game starts it with: `single_missions/single_01:single_01`.
    #[cfg(test)]
    pub fn location(&self) -> String {
        location(&self.dir, &self.name)
    }
}

/// `map/single_missions/single_01` + `single_01` →
/// `single_missions/single_01:single_01` (the select handler 0x608100).
pub fn location(dir: &str, name: &str) -> String {
    format!("{}:{name}", dir.trim_start_matches("map/"))
}

fn info_texts(vfs: &Vfs, dir: &str, name: &str) -> (Option<String>, Option<String>) {
    let Ok(data) = vfs.read(&format!("{dir}/{name}.info")) else { return (None, None) };
    let Ok(doc) = m2_sdl::parse(&data) else { return (None, None) };
    let get = |k: &str| doc.nodes().find(|n| n.name.eq_ignore_ascii_case(k)).and_then(|n| n.value(0)).and_then(|v| v.as_str()).map(str::to_owned);
    (get("name"), get("description"))
}

fn entry(vfs: &Vfs, loc: &m2_ui::Localization, mi: &str, shop: bool) -> Option<MissionEntry> {
    let (dir, file) = mi.rsplit_once('/')?;
    let name = file.strip_suffix(".mi")?.to_owned();
    let (iname, idesc) = info_texts(vfs, dir, &name);
    let key = |suffix: &str| {
        let k = format!("#{name}_{suffix}");
        loc.get(&k).is_some().then_some(k)
    };
    let title = iname.or_else(|| key("name")).unwrap_or_else(|| name.clone());
    let description = idesc.or_else(|| key("briefing")).unwrap_or_default();
    let img = format!("{dir}/mission_image.dds");
    Some(MissionEntry { dir: dir.to_owned(), name, title, description, image: vfs.exists(&img).then_some(img), shop })
}

/// The title of the mission in map folder `dir` (its `.info` name or
/// `#<mission>_name`), resolved.
pub fn title(vfs: &Vfs, loc: &m2_ui::Localization, dir: &str) -> String {
    let mi = crate::world::mission_file(vfs, dir);
    entry(vfs, loc, &mi, false).map(|e| loc.resolve(&e.title).to_owned()).unwrap_or_else(|| dir.rsplit('/').next().unwrap_or(dir).to_owned())
}

/// The list as the game builds it: the scan of `map/single_missions`
/// (alphabetical; [I] the pak order eSelect returns), then the shop's
/// missions found in the install ([U] whether a Steam install owns them; the
/// Collection ships them, so they are listed).
pub fn single_missions(vfs: &Vfs, loc: &m2_ui::Localization) -> Vec<MissionEntry> {
    let mut mis: Vec<&str> = vfs.names().into_iter().filter(|n| n.starts_with("map/single_missions/") && n.ends_with(".mi")).collect();
    mis.sort();
    let mut out: Vec<MissionEntry> = mis.iter().filter_map(|m| entry(vfs, loc, m, false)).collect();
    for p in SHOP_MISSIONS {
        let mi = format!("map/{p}/{p}.mi");
        if vfs.exists(&mi) {
            out.extend(entry(vfs, loc, &mi, true));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The base game's eight single missions come first with their titles
    /// and pictures; the shop missions of the install follow.
    #[test]
    fn install_single_missions() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let gui = m2_ui::Gui::load(&vfs).unwrap();
        let l = single_missions(&vfs, &gui.loc);
        let names: Vec<&str> = l.iter().map(|e| e.name.as_str()).collect();
        for n in ["pp02", "pp04", "single_01", "single_02", "single_03", "single_04", "single_05", "single_06"] {
            assert!(names.contains(&n), "{n} in {names:?}");
        }
        let s1 = l.iter().find(|e| e.name == "single_01").unwrap();
        assert_eq!(gui.loc.resolve(&s1.title), "Romantics of the Road");
        assert!(s1.description.starts_with('#'), "{}", s1.description);
        assert!(s1.image.is_some());
        assert_eq!(s1.location(), "single_missions/single_01:single_01");
        assert!(l.iter().all(|e| vfs.exists(&format!("{}/.heightmap", e.dir))), "every listed mission has a map");
        eprintln!("{names:?}");
    }
}
