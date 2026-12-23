//! The save games of the original Majesty 2 (docs/saves.md §7).
//!
//! A save is a folder `profiles\<id>\saves\singles\save<N>\` (or
//! `campaigns\`) with `info.sav` (plain SDL), three scene layers
//! (`map.sav`, `mission.sav`, `state.sav`), `kingdoms.fogmap.tga` and
//! `sshot.dds`. The layers are SDL text written by `xIo::xSdl::eWriter`
//! (scene.dll `xScene::eManager::Store` 0x100bedd0, layers 1, 2 and 4) and
//! stored by Majesty2.exe 0x72f3e0 as `m2s ` `v1.1`, then the text padded
//! with zeros to 16 bytes and encrypted block by block with AES-128 (ECB)
//! under the key [`cipher`] derives from the file's name.
//!
//! Nothing of the game is shipped here: the 15 seed bytes of the key are
//! read from the player's own `Majesty2.exe` ([`cipher::KeySeed::from_exe`]).

pub mod cipher;
pub mod edit;
pub mod fogmap;
pub mod sshot;

use std::path::{Path, PathBuf};

use anyhow::{anyhow, bail, Context, Result};
use m2_sdl::{Document, Value};

/// `info.sav` (writer Majesty2.exe 0x48e0e0, reader 0x48e4c0).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct OrigInfo {
    pub name: String,
    /// `campaing_id` (sic): a GUID in braces, all zero for a single mission.
    pub campaign_id: String,
    /// The mission's eLocation, `single_missions/single_01:single_01`.
    pub origin: String,
    /// 0 auto, 1 quick, 2 named.
    pub savemethod: i64,
    /// Local time: year, month, day, hour, minute, second.
    pub systime: [u32; 6],
    pub day: i64,
}

impl OrigInfo {
    pub fn parse(data: &[u8]) -> Result<OrigInfo> {
        let doc = m2_sdl::parse(data).map_err(|e| anyhow!("info.sav: {e:?}"))?;
        let mut i = OrigInfo::default();
        let s = |n: &m2_sdl::Node| n.value(0).and_then(Value::as_str).unwrap_or("").to_owned();
        for n in doc.nodes() {
            match n.name.as_str() {
                "name" => i.name = s(n),
                "campaing_id" => i.campaign_id = s(n),
                "origin" => i.origin = s(n),
                "savemethod" => i.savemethod = n.value(0).and_then(Value::as_i64).unwrap_or(2),
                "systime" => {
                    for (k, v) in n.values().filter_map(Value::as_i64).take(6).enumerate() {
                        i.systime[k] = v.max(0) as u32;
                    }
                }
                "day" => i.day = n.value(0).and_then(Value::as_i64).unwrap_or(0),
                _ => {}
            }
        }
        Ok(i)
    }

    /// The map folder of `origin`: `map/single_missions/single_01` for
    /// `single_missions/single_01:single_01`.
    pub fn map_dir(&self) -> Option<String> {
        let dir = self.origin.split(':').next()?.trim().trim_matches('/');
        (!dir.is_empty()).then(|| format!("map/{}", dir.to_ascii_lowercase()))
    }

    /// The file as the writer 0x48e0e0 lays it out: one node per line,
    /// CR LF.
    pub fn to_text(&self) -> Vec<u8> {
        let t = self.systime;
        format!(
            "{{name \"{}\"}}\r\n{{campaing_id \"{}\"}}\r\n{{origin \"{}\"}}\r\n{{savemethod {}}}\r\n{{systime {} {} {} {} {} {}}}\r\n{{day {}}}\r\n",
            self.name, self.campaign_id, self.origin, self.savemethod, t[0], t[1], t[2], t[3], t[4], t[5], self.day
        )
        .into_bytes()
    }

    /// Whether the save belongs to a campaign (`campaing_id` not all zero).
    pub fn is_campaign(&self) -> bool {
        self.campaign_id.chars().any(|c| c.is_ascii_hexdigit() && c != '0')
    }
}

/// Whether a folder looks like an original save (its layers start with
/// the `m2s ` magic, or are plain SDL), without decrypting it.
pub fn is_orig_save(dir: &Path) -> bool {
    let Ok(b) = std::fs::read(dir.join("mission.sav")) else { return false };
    b.starts_with(cipher::MAGIC) && dir.join("info.sav").is_file()
}

/// One original save, read and decrypted.
pub struct OrigSave {
    pub dir: PathBuf,
    pub info: OrigInfo,
    /// Layer 1: land, clock (`"quant_control"`), clippers and scenery.
    pub map: Document,
    /// Layer 2: the mission (`.mi` format): entities, extenders, links,
    /// tags, kingdoms, diplomacy, days counter, zones, triggers, quests.
    pub mission: Document,
    /// Layer 4: camera, fog flag, statistics, quest and trigger state,
    /// running script threads, production orders, music.
    pub state: Document,
    /// The kingdoms' explored maps, if the file is there.
    pub fog: Option<fogmap::FogMaps>,
    /// The deciphered text of the layers: map, mission, state (a save
    /// the port writes starts from them, [`edit`]).
    pub texts: [Vec<u8>; 3],
}

impl OrigSave {
    /// Only the header (what the load list shows).
    pub fn info(dir: &Path) -> Result<OrigInfo> {
        OrigInfo::parse(&std::fs::read(dir.join("info.sav")).with_context(|| format!("{}", dir.display()))?)
    }

    /// Read and decrypt a save folder with the key seed of the player's exe.
    pub fn open(dir: &Path, seed: &cipher::KeySeed) -> Result<OrigSave> {
        let info = OrigSave::info(dir)?;
        let layer = |name: &str| -> Result<(Document, Vec<u8>)> {
            let raw = std::fs::read(dir.join(name)).with_context(|| format!("{}/{name}", dir.display()))?;
            let text = cipher::read_layer(seed, name, &raw).with_context(|| format!("{}/{name}", dir.display()))?;
            Ok((m2_sdl::parse(&text).map_err(|e| anyhow!("{}/{name}: {e:?}", dir.display()))?, text))
        };
        let ((map, t0), (mission, t1), (state, t2)) = (layer("map.sav")?, layer("mission.sav")?, layer("state.sav")?);
        let fog = match std::fs::read(dir.join("kingdoms.fogmap.tga")) {
            Ok(b) => Some(fogmap::FogMaps::parse(&b)?),
            Err(_) => None,
        };
        if info.systime[1] == 0 {
            bail!("{}: bad game save time", dir.display());
        }
        Ok(OrigSave { dir: dir.to_path_buf(), info, map, mission, state, fog, texts: [t0, t1, t2] })
    }

    /// `{"quant_control" {quant N}}` of the map layer: the scene clock in
    /// quants (ms) when the save was made.
    pub fn quant(&self) -> Option<i64> {
        self.map
            .nodes()
            .find(|n| n.name.eq_ignore_ascii_case("quant_control"))
            .and_then(|n| n.child("quant"))
            .and_then(|q| q.value(0))
            .and_then(Value::as_i64)
    }

    /// A top-level block of a layer by name.
    pub fn block<'a>(doc: &'a Document, name: &str) -> Option<&'a m2_sdl::Node> {
        doc.nodes().find(|n| n.name.eq_ignore_ascii_case(name))
    }
}

/// The game's save roots: `Documents\majesty2\profiles\<id>\saves\singles`
/// (or `campaigns`) of every profile, from the user's documents folder
/// (`M2_ORIG_PROFILES` overrides the `profiles` folder). Read only.
pub fn game_save_roots(campaign: bool) -> Vec<PathBuf> {
    let profiles = match std::env::var_os("M2_ORIG_PROFILES") {
        Some(p) => PathBuf::from(p),
        None => match std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) {
            Some(h) => PathBuf::from(h).join("Documents").join("majesty2").join("profiles"),
            None => return Vec::new(),
        },
    };
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir(&profiles) else { return out };
    let mut dirs: Vec<PathBuf> = rd.flatten().map(|d| d.path()).filter(|p| p.is_dir()).collect();
    dirs.sort();
    for p in dirs {
        let r = p.join("saves").join(if campaign { "campaigns" } else { "singles" });
        if r.is_dir() {
            out.push(r);
        }
    }
    out
}

/// Every original save folder under `root` whose header reads.
pub fn list(root: &Path) -> Vec<(PathBuf, OrigInfo)> {
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir(root) else { return out };
    for d in rd.flatten() {
        let dir = d.path();
        if !is_orig_save(&dir) {
            continue;
        }
        if let Ok(i) = OrigSave::info(&dir) {
            out.push((dir, i));
        }
    }
    out
}

/// What [`write_save`] puts in a save folder.
pub struct OrigFiles {
    pub info: OrigInfo,
    /// The plain SDL text of the three scene layers.
    pub map: Vec<u8>,
    pub mission: Vec<u8>,
    pub state: Vec<u8>,
    /// Explored cells per kingdom (512 x 512, `ix * 512 + iy`).
    pub fog: Vec<Vec<u8>>,
    /// `sshot.dds` (see [`sshot::write`]).
    pub sshot: Vec<u8>,
}

/// Write a save folder the game reads: `info.sav` plain, the layers
/// enciphered as 0x72f3e0 writes them, the fog map and the thumbnail.
/// Refuses to write into an existing folder that is not empty.
pub fn write_save(dir: &Path, seed: &cipher::KeySeed, f: &OrigFiles) -> Result<()> {
    if dir.exists() && std::fs::read_dir(dir)?.next().is_some() {
        bail!("{} is not empty", dir.display());
    }
    std::fs::create_dir_all(dir)?;
    std::fs::write(dir.join("info.sav"), f.info.to_text())?;
    for (name, text) in [("map.sav", &f.map), ("mission.sav", &f.mission), ("state.sav", &f.state)] {
        std::fs::write(dir.join(name), cipher::write_layer(seed, name, text))?;
    }
    std::fs::write(dir.join("kingdoms.fogmap.tga"), fogmap::FogMaps::write(&f.fog))?;
    std::fs::write(dir.join("sshot.dds"), &f.sshot)?;
    Ok(())
}
