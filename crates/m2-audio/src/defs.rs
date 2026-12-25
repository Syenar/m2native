//! Sound and music definitions: what audio.dll and the game read from the
//! data before anything plays.
//!
//! * `sound/sound.set`: channels (`percent`) and loudness presets
//!   (audio.dll eManager::LoadLocal, 0x1000bbc0).
//! * `sound/**/folder.set`: channel tag and loudness per folder, inherited
//!   by subfolders (eFolderInfo::LoadLocal 0x1000daf0, CreateFolder
//!   0x1000c1d0).
//! * `sound/snd_playlists.xml`, `sound/snd_effect.xml`,
//!   `sound/snd_material_playlists.xml`: playlist templates, effect to
//!   playlist pairs and the weapon/armour hit matrix
//!   (exe GlobalSoundDesc::InitLoad 0x496d20).
//! * `gamedata/units/ask.xml`: unit speech ("asks").
//! * `music/music.set`, `gamedata/music/ducking.xml`: music channels and
//!   the ducking matrix (exe 0x49b6b0).
//! * `interface/cs/default_audio.set`: the `m2_audio` option volumes.
//!
//! snd_playlists.xml, snd_effect.xml and ask.xml are among the files the
//! game's repository merges across mounted packages (XMLFileMerger, table at
//! exe 0x8c1b58, registered with `xIo::xRepository::RegisterFileMerger`):
//! later copies append their entries, so the loaders here read every mounted
//! copy in mount order and lookups take the first match, as the template
//! lookup at exe 0x496430 does.

use std::collections::BTreeMap;

use m2_sdl::{Item, Node as SdlNode, Value as SdlValue};
use m2_vfs::Vfs;

use crate::excel;
use crate::rng::{CrtRand, StdRandom};

/// One `{percent "tag" P [cap]}` line: a channel ("category") of sounds
/// with its share of the 3-D voices.
#[derive(Debug, Clone, PartialEq)]
pub struct ChannelDef {
    pub tag: String,
    /// `P * 0.01`.
    pub share: f32,
    /// The optional cap on the channel's voices, 1000 when absent.
    pub cap: i32,
}

/// One `{loudness "tag" min max [priority]}` preset.
#[derive(Debug, Clone, PartialEq)]
pub struct LoudnessDef {
    pub tag: String,
    pub min: f32,
    pub max: f32,
    /// -1 unless given.
    pub priority: i32,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct SoundSet {
    pub channels: Vec<ChannelDef>,
    pub loudness: Vec<LoudnessDef>,
}

fn sdl_str(v: &SdlValue) -> Option<String> {
    match v {
        SdlValue::Str(s) | SdlValue::Word(s) => Some(s.clone()),
        SdlValue::Int(i) => Some(i.to_string()),
        SdlValue::Float(f) => Some(f.to_string()),
    }
}

fn walk<'a>(items: &'a [Item], f: &mut dyn FnMut(&'a SdlNode)) {
    for it in items {
        if let Item::Node(n) = it {
            f(n);
            walk(&n.items, f);
        }
    }
}

impl SoundSet {
    pub fn parse(data: &[u8]) -> Result<Self, String> {
        let doc = m2_sdl::parse(data).map_err(|e| e.to_string())?;
        let mut s = SoundSet::default();
        for n in doc.nodes() {
            let vals: Vec<&SdlValue> = n.values().collect();
            if n.name.eq_ignore_ascii_case("percent") {
                let Some(tag) = vals.first().and_then(|v| sdl_str(v)) else { continue };
                let p = vals.get(1).and_then(|v| v.as_f64()).unwrap_or(0.0);
                let cap = vals.get(2).and_then(|v| v.as_f64()).map(|v| v as i32).unwrap_or(1000);
                let share = (p * 0.01) as f32;
                let tag = tag.to_ascii_lowercase();
                match s.channels.iter_mut().find(|c| c.tag == tag) {
                    Some(c) => {
                        c.share = share;
                        c.cap = cap;
                    }
                    None => s.channels.push(ChannelDef { tag, share, cap }),
                }
            } else if n.name.eq_ignore_ascii_case("loudness") {
                let Some(tag) = vals.first().and_then(|v| sdl_str(v)) else { continue };
                let tag = tag.to_ascii_lowercase();
                let min = vals.get(1).and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
                let max = vals.get(2).and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
                let pri = vals.get(3).and_then(|v| v.as_f64()).map(|v| v as i32);
                match s.loudness.iter_mut().find(|l| l.tag == tag) {
                    Some(l) => {
                        l.min = min;
                        l.max = max;
                        if let Some(p) = pri {
                            l.priority = p;
                        }
                    }
                    None => s.loudness.push(LoudnessDef { tag, min, max, priority: pri.unwrap_or(-1) }),
                }
            }
        }
        Ok(s)
    }

    pub fn channel_index(&self, tag: &str) -> Option<usize> {
        self.channels.iter().position(|c| c.tag.eq_ignore_ascii_case(tag))
    }

    /// Exact preset (audio.dll 0x100034e0).
    pub fn loudness_exact(&self, tag: &str) -> Option<&LoudnessDef> {
        self.loudness.iter().find(|l| l.tag.eq_ignore_ascii_case(tag))
    }

    /// The preset, or `"default"` when there is none (0x1000ba40).
    pub fn loudness(&self, tag: &str) -> Option<&LoudnessDef> {
        self.loudness_exact(tag).or_else(|| self.loudness_exact("default"))
    }
}

/// What one folder.set says.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FolderSettings {
    pub tag: Option<String>,
    pub loudness: Option<String>,
}

impl FolderSettings {
    pub fn parse(data: &[u8]) -> Result<Self, String> {
        let doc = m2_sdl::parse(data).map_err(|e| e.to_string())?;
        let mut f = FolderSettings::default();
        for n in doc.nodes() {
            let v = n.value(0).and_then(sdl_str);
            if n.name.eq_ignore_ascii_case("tag") {
                f.tag = v.map(|s| s.to_ascii_lowercase());
            } else if n.name.eq_ignore_ascii_case("loudness") {
                f.loudness = v.map(|s| s.to_ascii_lowercase());
            }
        }
        Ok(f)
    }
}

/// A folder's resolved settings after inheritance.
#[derive(Debug, Clone, PartialEq)]
pub struct FolderInfo {
    pub tag: String,
    pub loudness: String,
    pub min: f32,
    pub max: f32,
    pub priority: i32,
}

/// The sound files under `/sound/`, by folder. Folder keys are relative to
/// `sound/` without a trailing slash (`""` is the root); file names have no
/// extension. Both are lowercase. Files are sorted: audio.dll finds a file
/// by name in its folder's vector, and the shuffle bag indexes it.
#[derive(Debug, Clone, Default)]
pub struct Catalog {
    pub folders: BTreeMap<String, Vec<String>>,
    /// Every folder that exists, including ones without sounds.
    pub dirs: std::collections::BTreeSet<String>,
}

impl Catalog {
    pub fn from_names<'a>(names: impl IntoIterator<Item = &'a str>) -> Self {
        let mut c = Catalog::default();
        c.dirs.insert(String::new());
        for n in names {
            let Some(rel) = n.strip_prefix("sound/") else { continue };
            let (dir, file) = match rel.rfind('/') {
                Some(p) => (&rel[..p], &rel[p + 1..]),
                None => ("", rel),
            };
            let mut d = dir.to_owned();
            loop {
                c.dirs.insert(d.clone());
                match d.rfind('/') {
                    Some(p) => d.truncate(p),
                    None if d.is_empty() => break,
                    None => d.clear(),
                }
            }
            if let Some(stem) = file.strip_suffix(".wav") {
                c.folders.entry(dir.to_owned()).or_default().push(stem.to_owned());
            }
        }
        for v in c.folders.values_mut() {
            v.sort();
            v.dedup();
        }
        c
    }

    pub fn files(&self, folder: &str) -> &[String] {
        self.folders.get(folder).map(|v| v.as_slice()).unwrap_or(&[])
    }

    pub fn is_dir(&self, name: &str) -> bool {
        self.dirs.contains(name)
    }

    /// How audio.dll reads a sound name: a folder (play any file in it) or
    /// `folder/file`. Returns (folder, file or "").
    pub fn split<'a>(&self, name: &'a str) -> (String, String) {
        let n = m2_vfs::normalize(name);
        let n = n.strip_prefix("sound/").unwrap_or(&n).trim_end_matches('/').to_owned();
        if self.is_dir(&n) {
            return (n, String::new());
        }
        let n = n.strip_suffix(".wav").unwrap_or(&n).to_owned();
        match n.rfind('/') {
            Some(p) => (n[..p].to_owned(), n[p + 1..].to_owned()),
            None => (String::new(), n),
        }
    }

    /// Whether a sound name refers to something playable.
    pub fn resolves(&self, name: &str) -> bool {
        let (folder, file) = self.split(name);
        let files = self.files(&folder);
        if file.is_empty() {
            !files.is_empty()
        } else {
            files.binary_search(&file).is_ok()
        }
    }
}

/// One playable entry of a playlist template.
#[derive(Debug, Clone, PartialEq)]
pub struct SoundDesc {
    pub name: String,
    pub posi: bool,
    pub looped: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Template {
    pub name: String,
    /// The `template_type` it sits in: `effects` or `animations`.
    pub kind: String,
    pub descs: Vec<SoundDesc>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Playlists {
    pub templates: Vec<Template>,
}

fn tx_bool(n: &m2_txml::Node, k: &str) -> Option<bool> {
    match n.value(k)? {
        m2_txml::Value::Bool(b) => Some(*b),
        m2_txml::Value::Int(i) => Some(*i != 0),
        m2_txml::Value::Str(s) => Some(s.eq_ignore_ascii_case("true") || s == "1"),
        _ => None,
    }
}

fn tx_str(n: &m2_txml::Node, k: &str) -> Option<String> {
    match n.value(k)? {
        m2_txml::Value::Str(s) => Some(s.clone()),
        m2_txml::Value::Int(i) => Some(i.to_string()),
        m2_txml::Value::Float(f) => Some(f.to_string()),
        _ => None,
    }
}

impl Playlists {
    /// Append the templates of one copy of snd_playlists.xml.
    pub fn add(&mut self, data: &[u8]) -> Result<(), String> {
        let root = m2_txml::parse_any(data).map_err(|e| e.to_string())?;
        for tt in root.children_named("template_type") {
            let kind = tt.attribute("type").unwrap_or("").to_owned();
            for t in tt.children_named("template") {
                let descs = t
                    .children_named("desc")
                    .map(|d| SoundDesc {
                        name: tx_str(d, "name").unwrap_or_default(),
                        posi: tx_bool(d, "posi").unwrap_or(false),
                        looped: tx_bool(d, "looped").unwrap_or(false),
                    })
                    .collect();
                self.templates.push(Template { name: tx_str(t, "name").unwrap_or_default(), kind: kind.clone(), descs });
            }
        }
        Ok(())
    }

    /// First template with this name, as the linear lookup at 0x496430.
    pub fn get(&self, name: &str) -> Option<&Template> {
        self.templates.iter().find(|t| t.name == name)
    }

    /// The entry the game plays: `rand() % count` when `random`, else the
    /// first (exe 0x496430). The lookup goes on past a template of that name
    /// with no descs, so the first template with the name and at least one
    /// desc is used; `rand` is not called when there is none.
    pub fn choose(&self, name: &str, random: bool, rand: &mut CrtRand) -> Option<&SoundDesc> {
        let t = self.templates.iter().find(|t| t.name == name && !t.descs.is_empty())?;
        let i = if random { rand.next() as usize % t.descs.len() } else { 0 };
        t.descs.get(i)
    }
}

/// `effect2playlist` pairs of snd_effect.xml.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct EffectPlaylists {
    pub pairs: Vec<(String, String)>,
}

impl EffectPlaylists {
    pub fn add(&mut self, data: &[u8]) -> Result<(), String> {
        let root = m2_txml::parse_any(data).map_err(|e| e.to_string())?;
        for p in root.children_named("effect2playlist") {
            self.pairs.push((tx_str(p, "effect").unwrap_or_default(), tx_str(p, "playlist").unwrap_or_default()));
        }
        Ok(())
    }

    pub fn playlist(&self, effect: &str) -> Option<&str> {
        self.pairs.iter().find(|p| p.0 == effect).map(|p| p.1.as_str())
    }
}

/// The weapon x armour hit matrix of snd_material_playlists.xml.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MaterialPlaylists {
    pub sheet: String,
    pub weapons: Vec<String>,
    pub armours: Vec<String>,
    /// `cells[armour][weapon]`, playlist template names.
    pub cells: Vec<Vec<String>>,
}

impl MaterialPlaylists {
    pub fn parse(data: &[u8]) -> Option<Self> {
        let sheets = excel::parse(data);
        let s = sheets.into_iter().next()?;
        let header = s.rows.first()?;
        let weapons: Vec<String> = header.iter().skip(1).cloned().collect();
        let mut m = MaterialPlaylists { sheet: s.name.clone(), weapons, ..Default::default() };
        for r in s.rows.iter().skip(1) {
            let Some(a) = r.first().filter(|a| !a.is_empty()) else { continue };
            m.armours.push(a.clone());
            m.cells.push((0..m.weapons.len()).map(|i| r.get(i + 1).cloned().unwrap_or_default()).collect());
        }
        Some(m)
    }

    pub fn playlist(&self, weapon: &str, armour: &str) -> Option<&str> {
        let w = self.weapons.iter().position(|x| x == weapon)?;
        let a = self.armours.iter().position(|x| x == armour)?;
        self.cells.get(a)?.get(w).map(|s| s.as_str()).filter(|s| !s.is_empty())
    }
}

/// One unit event of ask.xml.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AskEvent {
    pub event: String,
    pub prob: f32,
    /// `val0`..`val3`, the sound names (folders or files under /sound/).
    pub vals: Vec<String>,
    pub min_pause: Option<f32>,
    pub max_pause: Option<f32>,
    pub use_skip_counter: Option<bool>,
}

impl AskEvent {
    /// The variant the game plays: uniform over val0..val(n-1), counting
    /// `n` the way exe 0x67d6c0 does (from the last filled slot down).
    pub fn choose(&self, rng: &mut StdRandom) -> Option<&str> {
        let filled = |i: usize| self.vals.get(i).is_some_and(|s| !s.is_empty());
        let n = if filled(3) {
            4
        } else if filled(2) {
            3
        } else {
            1 + filled(1) as u32
        };
        let i = rng.below(n) as usize;
        self.vals.get(i).map(|s| s.as_str()).filter(|s| !s.is_empty())
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Asks {
    /// (unit, events) in file order; merged copies append.
    pub units: Vec<(String, Vec<AskEvent>)>,
}

impl Asks {
    pub fn add(&mut self, data: &[u8]) -> Result<(), String> {
        let root = m2_txml::parse_any(data).map_err(|e| e.to_string())?;
        let list = root.child("UnitsAskList").unwrap_or(&root);
        for u in &list.children {
            let events = u
                .children
                .iter()
                .map(|e| AskEvent {
                    event: e.name.clone(),
                    prob: e.value("prob").and_then(|v| v.as_f32()).unwrap_or(0.0),
                    vals: (0..4).map(|i| tx_str(e, &format!("val{i}")).unwrap_or_default()).collect(),
                    min_pause: e.value("min_pause").and_then(|v| v.as_f32()),
                    max_pause: e.value("max_pause").and_then(|v| v.as_f32()),
                    use_skip_counter: tx_bool(e, "use_skip_counter"),
                })
                .collect();
            self.units.push((u.name.clone(), events));
        }
        Ok(())
    }

    pub fn event(&self, unit: &str, event: &str) -> Option<&AskEvent> {
        self.units.iter().filter(|u| u.0 == unit).flat_map(|u| u.1.iter()).find(|e| e.event == event)
    }
}

/// The ducking matrix: `factor[ducked][active]`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DuckingTable {
    pub channels: Vec<String>,
    pub factor: Vec<Vec<f32>>,
}

impl DuckingTable {
    pub fn parse(data: &[u8]) -> Option<Self> {
        let s = excel::parse(data).into_iter().next()?;
        let header = s.rows.first()?;
        let channels: Vec<String> = header.iter().skip(1).cloned().collect();
        let n = channels.len();
        let mut factor = vec![vec![1.0f32; n]; n];
        for r in s.rows.iter().skip(1) {
            let Some(name) = r.first() else { continue };
            let Some(i) = channels.iter().position(|c| c == name) else { continue };
            for j in 0..n {
                if let Some(v) = r.get(j + 1).and_then(|v| v.trim().parse::<f32>().ok()) {
                    factor[i][j] = v;
                }
            }
        }
        Some(DuckingTable { channels, factor })
    }
}

/// The `m2_audio` option block (interface/cs/default_audio.set and the
/// player's saved options).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AudioOptions {
    pub master: f32,
    pub environment: f32,
    pub voice: f32,
    pub interface: f32,
    pub sfx: f32,
    pub music: f32,
}

impl Default for AudioOptions {
    fn default() -> Self {
        AudioOptions { master: 0.75, environment: 1.0, voice: 1.0, interface: 1.0, sfx: 1.0, music: 1.0 }
    }
}

fn clamp01(v: f32) -> f32 {
    if v >= 1.0 {
        1.0
    } else if v <= 0.0 {
        0.0
    } else {
        v
    }
}

impl AudioOptions {
    pub fn parse(data: &[u8]) -> Option<Self> {
        let doc = m2_sdl::parse(data).ok()?;
        let mut found = None;
        walk(&doc.items, &mut |n| {
            if n.name.eq_ignore_ascii_case("m2_audio") && found.is_none() {
                found = Some(n.clone());
            }
        });
        let n = found?;
        let mut o = AudioOptions::default();
        for c in n.children() {
            let Some(v) = c.value(0).and_then(|v| v.as_f64().or_else(|| v.as_str().and_then(|s| s.parse().ok()))) else { continue };
            let v = v as f32;
            match c.name.to_ascii_lowercase().as_str() {
                "master" => o.master = v,
                "environment" => o.environment = v,
                "voice" => o.voice = v,
                "interface" => o.interface = v,
                "sfx" => o.sfx = v,
                "music" => o.music = v,
                _ => {}
            }
        }
        Some(o)
    }

    /// Channel volumes the game sets from the options (exe 0x65f4a0):
    /// `("sound/<tag>" | "music/<channel>", volume)`.
    pub fn channel_volumes(&self) -> Vec<(&'static str, f32)> {
        let m = self.master;
        let env = clamp01(self.environment * m);
        let voice = clamp01(self.voice * m);
        vec![
            ("music/ambience", env),
            ("sound/environment", env),
            ("music/log", clamp01(voice - 0.2)),
            ("music/message", clamp01(voice - 0.05)),
            ("sound/voice", voice),
            ("sound/interface", clamp01(self.interface * m)),
            ("sound/sfx", clamp01(self.sfx * m)),
            ("music/main_music", clamp01(self.music * m)),
        ]
    }
}

/// Console settings that tune the sound code (interface/cs/*.con and the
/// static defaults of audio.dll).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SoundConsole {
    /// `snd_updatesPerSec` (exe 0x6798e0 to audio.dll 0x10016130), >= 1.
    pub updates_per_sec: i32,
    /// `m2SoundDuck` first argument: fade time when a channel ducks deeper.
    pub duck_in: f32,
    /// `m2SoundDuck` second argument: fade time when ducking releases.
    pub duck_out: f32,
}

impl Default for SoundConsole {
    fn default() -> Self {
        // audio.dll and exe statics (0x10016130 = 3, 0x9b448c = 0x9b4490 = 0.1)
        SoundConsole { updates_per_sec: 3, duck_in: 0.1, duck_out: 0.1 }
    }
}

impl SoundConsole {
    pub fn apply_con(&mut self, text: &[u8]) {
        for line in String::from_utf8_lossy(text).lines() {
            let line = line.split(';').next().unwrap_or("");
            let mut w = line.split_whitespace();
            let Some(cmd) = w.next() else { continue };
            let args: Vec<f32> = w.filter_map(|a| a.parse().ok()).collect();
            match cmd.to_ascii_lowercase().as_str() {
                "snd_updatespersec" => {
                    if let Some(v) = args.first() {
                        self.updates_per_sec = (*v as i32).max(1);
                    }
                }
                "m2soundduck" => {
                    // The console atom (exe 0x49bc90) calls 0x49ab60, which
                    // clamps both times to [0.1, 7].
                    if let Some(v) = args.first() {
                        self.duck_in = v.clamp(0.1, 7.0);
                    }
                    if let Some(v) = args.get(1) {
                        self.duck_out = v.clamp(0.1, 7.0);
                    }
                }
                _ => {}
            }
        }
    }
}

/// Everything above, loaded from a mounted install.
#[derive(Debug, Clone, Default)]
pub struct SoundDefs {
    pub sound_set: SoundSet,
    /// folder.set contents by folder key (see [`Catalog`]).
    pub folder_sets: BTreeMap<String, FolderSettings>,
    pub catalog: Catalog,
    pub playlists: Playlists,
    pub effects: EffectPlaylists,
    pub materials: Option<MaterialPlaylists>,
    pub asks: Asks,
    /// music.set channels in order.
    pub music_channels: Vec<String>,
    pub ducking: Option<DuckingTable>,
    pub options: AudioOptions,
    pub console: SoundConsole,
    /// Files that failed to parse, and similar.
    pub warnings: Vec<String>,
}

impl SoundDefs {
    pub fn load(vfs: &Vfs) -> Self {
        let mut d = SoundDefs { catalog: Catalog::from_names(vfs.names()), ..Default::default() };
        let mut warnings = Vec::new();
        let mut warn = |w: String| warnings.push(w);
        match vfs.read("sound/sound.set").map_err(|e| e.to_string()).and_then(|b| SoundSet::parse(&b)) {
            Ok(s) => d.sound_set = s,
            Err(e) => warn(format!("sound/sound.set: {e}")),
        }
        for n in vfs.names() {
            let Some(rel) = n.strip_prefix("sound/") else { continue };
            let Some(dir) = rel.strip_suffix("folder.set") else { continue };
            if !(dir.is_empty() || dir.ends_with('/')) {
                continue;
            }
            match vfs.read(n).map_err(|e| e.to_string()).and_then(|b| FolderSettings::parse(&b)) {
                Ok(f) => {
                    d.folder_sets.insert(dir.trim_end_matches('/').to_owned(), f);
                }
                Err(e) => warn(format!("{n}: {e}")),
            }
        }
        for copy in vfs.read_merged("sound/snd_playlists.xml").unwrap_or_default() {
            if let Err(e) = d.playlists.add(&copy) {
                warn(format!("sound/snd_playlists.xml: {e}"));
            }
        }
        for copy in vfs.read_merged("sound/snd_effect.xml").unwrap_or_default() {
            if let Err(e) = d.effects.add(&copy) {
                warn(format!("sound/snd_effect.xml: {e}"));
            }
        }
        d.materials = vfs.read("sound/snd_material_playlists.xml").ok().and_then(|b| MaterialPlaylists::parse(&b));
        for copy in vfs.read_merged("gamedata/units/ask.xml").unwrap_or_default() {
            if let Err(e) = d.asks.add(&copy) {
                warn(format!("gamedata/units/ask.xml: {e}"));
            }
        }
        if let Ok(b) = vfs.read("music/music.set") {
            if let Ok(doc) = m2_sdl::parse(&b) {
                for n in doc.nodes() {
                    if n.name.eq_ignore_ascii_case("channel") {
                        if let Some(c) = n.value(0).and_then(sdl_str) {
                            d.music_channels.push(c.to_ascii_lowercase());
                        }
                    }
                }
            }
        }
        d.ducking = vfs.read("gamedata/music/ducking.xml").ok().and_then(|b| DuckingTable::parse(&b));
        if let Some(o) = vfs.read("interface/cs/default_audio.set").ok().and_then(|b| AudioOptions::parse(&b)) {
            d.options = o;
        }
        if let Ok(b) = vfs.read("interface/cs/initialize.con") {
            d.console.apply_con(&b);
        }
        d.warnings = warnings;
        d
    }

    /// A folder's settings after inheritance from the root down
    /// (CreateFolder 0x1000c1d0): each level starts as a copy of its
    /// parent, applies its own folder.set, then looks its loudness preset up
    /// again (falling back to `"default"`).
    pub fn folder_info(&self, folder: &str) -> FolderInfo {
        let mut info = FolderInfo { tag: String::new(), loudness: String::new(), min: 0.0, max: 0.0, priority: -1 };
        let apply = |key: &str, info: &mut FolderInfo| {
            if let Some(f) = self.folder_sets.get(key) {
                if let Some(t) = &f.tag {
                    info.tag = t.clone();
                }
                if let Some(l) = &f.loudness {
                    info.loudness = l.clone();
                }
            }
            if let Some(l) = self.sound_set.loudness(&info.loudness) {
                info.min = l.min;
                info.max = l.max;
                info.priority = l.priority;
            }
        };
        apply("", &mut info);
        let mut at = 0;
        let f = folder.trim_matches('/');
        if !f.is_empty() {
            loop {
                let end = f[at..].find('/').map(|p| at + p).unwrap_or(f.len());
                apply(&f[..end], &mut info);
                if end >= f.len() {
                    break;
                }
                at = end + 1;
            }
        }
        info
    }
}

/// Sound references in .def/.inc sound extenders: `name` and
/// `template name` values of `param` nodes inside `{"sound" ...}` blocks.
/// Returns (kind, value, line) with kind `name` or `template`.
pub fn extender_refs(data: &[u8]) -> Vec<(&'static str, String, u32)> {
    let Ok(doc) = m2_sdl::parse(data) else { return Vec::new() };
    let mut out = Vec::new();
    walk(&doc.items, &mut |n| {
        if n.name.eq_ignore_ascii_case("sound") {
            walk(&n.items, &mut |p| {
                if p.name.eq_ignore_ascii_case("param") {
                    for c in p.children() {
                        let kind = if c.name.eq_ignore_ascii_case("name") {
                            "name"
                        } else if c.name.eq_ignore_ascii_case("template name") {
                            "template"
                        } else {
                            continue;
                        };
                        if let Some(v) = c.value(0).and_then(sdl_str) {
                            out.push((kind, v, c.line));
                        }
                    }
                }
            });
        }
    });
    out
}

/// Music references in mission scripts: `Play music` `Music` lists and
/// `Play ambient` `ambient` paths. Returns (action, path, line).
pub fn mission_music_refs(data: &[u8]) -> Vec<(&'static str, String, u32)> {
    let Ok(doc) = m2_sdl::parse(data) else { return Vec::new() };
    let mut out = Vec::new();
    walk(&doc.items, &mut |n| {
        let (action, key) = if n.name.eq_ignore_ascii_case("Play music") {
            ("Play music", "Music")
        } else if n.name.eq_ignore_ascii_case("Play ambient") {
            ("Play ambient", "ambient")
        } else {
            return;
        };
        walk(&n.items, &mut |c| {
            if c.name.eq_ignore_ascii_case(key) {
                if let Some(v) = c.value(0).and_then(sdl_str) {
                    for p in v.split_whitespace() {
                        out.push((action, p.to_owned(), c.line));
                    }
                }
            }
        });
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn template_choice_skips_empty_same_name() {
        let desc = |n: &str| SoundDesc { name: n.into(), posi: false, looped: false };
        let p = Playlists {
            templates: vec![
                Template { name: "hit".into(), kind: "effects".into(), descs: vec![] },
                Template { name: "hit".into(), kind: "effects".into(), descs: vec![desc("a"), desc("b")] },
                Template { name: "none".into(), kind: "effects".into(), descs: vec![] },
            ],
        };
        let mut r = CrtRand::new(1);
        // First rand() with seed 1 is 41: 41 % 2 = 1.
        assert_eq!(p.choose("hit", true, &mut r).unwrap().name, "b");
        assert_eq!(p.choose("hit", false, &mut r).unwrap().name, "a");
        let before = r;
        assert!(p.choose("none", true, &mut r).is_none());
        assert_eq!(r, before);
    }

    #[test]
    fn sound_set_lines() {
        let s = SoundSet::parse(
            b";{percent \"units\" 25 32}\n{percent \"sfx\" 63 32}\n{percent \"voice\" 9}\n\
              {loudness \"default\" 15 100}\n{loudness \"30_90_voice\" 30 90 80}\n{loudness \"default\" 20 120}",
        )
        .unwrap();
        assert_eq!(s.channels.len(), 2);
        assert_eq!(s.channels[0], ChannelDef { tag: "sfx".into(), share: 0.63, cap: 32 });
        assert_eq!(s.channels[1].cap, 1000);
        assert_eq!(s.loudness("30_90_voice").unwrap().priority, 80);
        let d = s.loudness("nope").unwrap();
        assert_eq!((d.min, d.max, d.priority), (20.0, 120.0, -1));
    }

    #[test]
    fn folder_inheritance() {
        let mut d = SoundDefs::default();
        d.sound_set = SoundSet::parse(b"{percent \"sfx\" 63 32}{loudness \"default\" 15 100}{loudness \"v\" 30 90 80}").unwrap();
        d.folder_sets.insert("".into(), FolderSettings::parse(b"{tag environment}{loudness \"default\"}").unwrap());
        d.folder_sets.insert("asks".into(), FolderSettings::parse(b"{tag voice}{loudness \"v\"}").unwrap());
        d.folder_sets.insert("asks/deep".into(), FolderSettings::parse(b"{tag sfx}").unwrap());
        assert_eq!(d.folder_info("units").tag, "environment");
        let i = d.folder_info("asks/deep/more");
        assert_eq!((i.tag.as_str(), i.loudness.as_str(), i.min, i.max, i.priority), ("sfx", "v", 30.0, 90.0, 80));
    }

    #[test]
    fn catalog_split() {
        let names = ["sound/asks/#attack_x_ask.wav", "sound/asks/#attack_y_ask.wav", "sound/a/b/c.wav", "sound/folder.set"];
        let c = Catalog::from_names(names.iter().copied());
        assert_eq!(c.split("asks/#Attack_X_ask"), ("asks".into(), "#attack_x_ask".into()));
        assert_eq!(c.split("/sound/a/b/"), ("a/b".into(), String::new()));
        assert!(c.resolves("a/b"));
        assert!(c.resolves("a/b/c"));
        assert!(!c.resolves("a"));
        assert!(!c.resolves("asks/#attack_z_ask"));
        assert_eq!(c.files("asks").len(), 2);
    }

    #[test]
    fn options_mapping() {
        let o = AudioOptions::parse(b"{audio{m2_audio{master 0.75}{environment 1.0}{voice 1.0}{interface 0.5}{sfx 1.0}{music 2.0}}}").unwrap();
        let v = o.channel_volumes();
        let get = |k: &str| v.iter().find(|x| x.0 == k).unwrap().1;
        assert_eq!(get("sound/environment"), 0.75);
        assert_eq!(get("music/log"), 0.75 - 0.2);
        assert_eq!(get("music/message"), 0.75 - 0.05);
        assert_eq!(get("sound/interface"), 0.375);
        assert_eq!(get("music/main_music"), 1.0);
    }

    #[test]
    fn console_lines() {
        let mut c = SoundConsole::default();
        c.apply_con(b"snd_updatesPerSec 3\nm2LogSoundDelay 3\nm2SoundDuck 0.5 2.0 ;duck fadeIn fadeOut\n");
        assert_eq!(c, SoundConsole { updates_per_sec: 3, duck_in: 0.5, duck_out: 2.0 });
    }

    #[test]
    fn duck_times_clamped_like_0x49ab60() {
        let mut c = SoundConsole::default();
        c.apply_con(b"m2SoundDuck 0 9\n");
        assert_eq!((c.duck_in, c.duck_out), (0.1, 7.0));
        c.apply_con(b"m2SoundDuck -1 0.05\n");
        assert_eq!((c.duck_in, c.duck_out), (0.1, 0.1));
    }

    #[test]
    fn ask_choice_counts_filled_slots() {
        let e = AskEvent { vals: vec!["a".into(), "b".into(), String::new(), String::new()], ..Default::default() };
        let mut r = StdRandom::new(1);
        let mut seen = std::collections::BTreeSet::new();
        for _ in 0..50 {
            seen.insert(e.choose(&mut r).unwrap().to_owned());
        }
        assert_eq!(seen.len(), 2);
    }

    #[test]
    fn extender_and_mission_refs() {
        let r = extender_refs(b"{\"sound\" {\"x\" {state \"s\" {desc {param {name \"buildings/crash/a\"}{looped}{posi}}}}}}");
        assert_eq!(r, vec![("name", "buildings/crash/a".to_string(), 1)]);
        let m = mission_music_refs(b"{\"Play music\" {properties {type fallback}{Music \"/music/ge1.mp3 /music/ge3.mp3\"}}}\n{\"Play ambient\" {properties {ambient \"/music/ambient/a.mp3\"}}}");
        assert_eq!(m.len(), 3);
        assert_eq!(m[1].1, "/music/ge3.mp3");
    }
}
