//! The player's options: the game's `m2_options.set` (M2Options, singleton
//! 0x65e1b0) kept in the port's own profile folder, never the game's
//! `Documents\majesty2\profiles`. Read by path (`screen/full_screen`,
//! `m2_audio/master`, `healthbar_mode`...) as the OptionsWindow's getters
//! do (0x611c80 bool, 0x611e90 float, 0x611d90 string). Defaults come from
//! `/interface/cs/default_options.set` and `default_audio.set`
//! (SetDefaults 0x65f6e0). The port adds a `key_bindings` block for its
//! hot keys (the game hard-codes them: docs/hud.md "Hot keys").

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use m2_audio::defs::AudioOptions;
use m2_vfs::Vfs;

/// File name in the profile folder (0x65fd70).
pub const FILE: &str = "m2_options.set";

/// `healthbar_mode` (table 0x8af260): `all` 0, `over_cursors` 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BarsMode {
    All,
    Cursor,
}

/// The settings as leaf paths and values (`video/screen/full_screen` =
/// `1`); a bare `{flag}` is `1`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Settings {
    pub values: BTreeMap<String, String>,
    pub keys: KeyMap,
}

fn flatten(prefix: &str, n: &m2_sdl::Node, out: &mut BTreeMap<String, String>) {
    let path = if prefix.is_empty() { n.name.to_ascii_lowercase() } else { format!("{prefix}/{}", n.name.to_ascii_lowercase()) };
    let mut leaf = true;
    for c in n.children() {
        leaf = false;
        flatten(&path, c, out);
    }
    match n.value(0) {
        Some(v) => {
            let s = match v {
                m2_sdl::Value::Str(s) | m2_sdl::Value::Word(s) => s.clone(),
                m2_sdl::Value::Int(i) => i.to_string(),
                m2_sdl::Value::Float(f) => f.to_string(),
            };
            out.insert(path, s);
        }
        None if leaf => {
            out.insert(path, "1".into());
        }
        None => {}
    }
}

/// The blocks the game writes (0x65ed80 and the video/audio sections), in
/// its order: the paths each one holds.
const BLOCKS: [(&str, &[&str]); 4] = [
    ("video", &["screen/full_screen", "screen/resolution", "screen/vertical_sync", "screen/antialiasing/mode", "gamma", "lights_quality", "shadow_quality", "anisotropy", "texture_filtering", "refraction", "glow", "model_quality", "texture_quality", "grass", "fx_quality", "video_preset"]),
    ("audio", &["m2_audio/master", "m2_audio/environment", "m2_audio/voice", "m2_audio/interface", "m2_audio/sfx", "m2_audio/music"]),
    ("game_specific", &["healthbar_mode", "auto_save", "startup_video", "show_emotions", "auto_pause", "skip_shop_autorisation", "check_update"]),
    ("key_bindings", &[]),
];

impl Settings {
    /// The game's defaults (`default_options.set` with `default_audio.set`).
    pub fn defaults(vfs: &Vfs) -> Settings {
        let mut s = Settings { values: BTreeMap::new(), keys: KeyMap::default() };
        for f in ["interface/cs/default_options.set", "interface/cs/default_audio.set"] {
            if let Ok(b) = vfs.read(f) {
                s.merge(&b);
            }
        }
        // Values the shipped defaults leave out: the GameSpecificOptions
        // constructor (0x6604d0) and the audio defaults of m2-audio.
        for (k, v) in [("game_specific/startup_video", "1"), ("game_specific/check_update", "1"), ("game_specific/skip_shop_autorisation", "0"), ("video/video_preset", "custom"), ("video/screen/full_screen", "1")] {
            s.values.entry(k.into()).or_insert_with(|| v.into());
        }
        let a = AudioOptions::default();
        for (k, v) in [("master", a.master), ("environment", a.environment), ("voice", a.voice), ("interface", a.interface), ("sfx", a.sfx), ("music", a.music)] {
            s.values.entry(format!("audio/m2_audio/{k}")).or_insert_with(|| v.to_string());
        }
        s
    }

    /// Merge an `.set` file over these values (later blocks win, as the
    /// game reads repeated `video` and `audio` blocks).
    pub fn merge(&mut self, bytes: &[u8]) {
        let Ok(doc) = m2_sdl::parse(bytes) else { return };
        for n in doc.nodes() {
            if n.name.eq_ignore_ascii_case("key_bindings") {
                for c in n.children() {
                    if let Some(v) = c.value(0).and_then(m2_sdl::Value::as_str) {
                        self.keys.set(&c.name, v);
                    }
                }
                continue;
            }
            flatten("", n, &mut self.values);
        }
    }

    /// The profile's options over the defaults.
    pub fn load(vfs: &Vfs, profile: &Path) -> Settings {
        let mut s = Settings::defaults(vfs);
        if let Ok(b) = std::fs::read(profile.join(FILE)) {
            s.merge(&b);
        }
        s
    }

    pub fn path(profile: &Path) -> PathBuf {
        profile.join(FILE)
    }

    /// Write `m2_options.set` (CRLF, tab-indented brace blocks as the game
    /// writes them).
    pub fn save(&self, profile: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(profile)?;
        std::fs::write(profile.join(FILE), self.to_text())
    }

    pub fn to_text(&self) -> String {
        let mut out = String::new();
        for (block, paths) in BLOCKS {
            let mut lines: Vec<(Vec<&str>, String)> = Vec::new();
            if block == "key_bindings" {
                out.push_str("{key_bindings\r\n");
                for (a, k) in self.keys.list() {
                    out.push_str(&format!("\t{{{a} \"{k}\"}}\r\n"));
                }
                out.push_str("}\r\n");
                continue;
            }
            for p in paths {
                if let Some(v) = self.values.get(&format!("{block}/{p}")) {
                    lines.push((p.split('/').collect(), v.clone()));
                }
            }
            out.push_str(&format!("{{{block}\r\n"));
            write_tree(&mut out, &lines, 1);
            out.push_str("}\r\n");
        }
        out
    }

    fn get(&self, path: &str) -> Option<&str> {
        self.values.get(path).map(String::as_str)
    }

    pub fn set(&mut self, path: &str, v: impl Into<String>) {
        self.values.insert(path.to_owned(), v.into());
    }

    /// 0x611c80: `1`, `true`, `on` or a bare flag.
    pub fn bool(&self, path: &str) -> bool {
        self.get(path).is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "on" | "yes"))
    }

    pub fn set_bool(&mut self, path: &str, on: bool) {
        self.set(path, if on { "1" } else { "0" });
    }

    pub fn float(&self, path: &str, default: f32) -> f32 {
        self.get(path).and_then(|v| v.trim().parse().ok()).unwrap_or(default)
    }

    pub fn word(&self, path: &str) -> String {
        self.get(path).unwrap_or("").trim().to_ascii_lowercase()
    }

    pub fn fullscreen(&self) -> bool {
        self.bool("video/screen/full_screen")
    }

    /// `screen/resolution`, `"WxH"`.
    pub fn resolution(&self) -> Option<(u32, u32)> {
        let r = self.get("video/screen/resolution")?;
        let (w, h) = r.trim().split_once('x')?;
        Some((w.trim().parse().ok()?, h.trim().parse().ok()?))
    }

    pub fn bars_mode(&self) -> BarsMode {
        match self.word("game_specific/healthbar_mode").as_str() {
            "all" | "0" => BarsMode::All,
            _ => BarsMode::Cursor,
        }
    }

    pub fn audio(&self) -> AudioOptions {
        let d = AudioOptions::default();
        let f = |k: &str, d: f32| self.float(&format!("audio/m2_audio/{k}"), d).clamp(0.0, 1.0);
        AudioOptions { master: f("master", d.master), environment: f("environment", d.environment), voice: f("voice", d.voice), interface: f("interface", d.interface), sfx: f("sfx", d.sfx), music: f("music", d.music) }
    }

    /// `shadow_quality` as an index into off, low, medium, high, highest
    /// (table 0x8af104).
    pub fn shadow_quality(&self) -> usize {
        enum_index(&self.word("video/shadow_quality"), &SHADOW).unwrap_or(3)
    }

    /// The refraction layer (render.dll's `refraction` cvar, 0x1004dc00;
    /// the low and medium presets turn it off).
    pub fn refraction(&self) -> bool {
        self.bool("video/refraction")
    }

    pub fn grass(&self) -> bool {
        self.bool("video/grass")
    }

    /// Water reflection `real` (the game's `water/reflection`; the High
    /// preset turns it on).
    pub fn real_reflection(&self) -> bool {
        self.word("video/water/reflection") != "none"
    }
}

fn write_tree(out: &mut String, lines: &[(Vec<&str>, String)], depth: usize) {
    let mut i = 0;
    while i < lines.len() {
        let head = lines[i].0[0];
        let ind = "\t".repeat(depth);
        if lines[i].0.len() == 1 {
            let v = &lines[i].1;
            let q = if v.contains(['x', ' ']) && v.chars().next().is_some_and(|c| c.is_ascii_digit()) { format!("\"{v}\"") } else { v.clone() };
            out.push_str(&format!("{ind}{{{head} {q}}}\r\n"));
            i += 1;
            continue;
        }
        let mut j = i;
        let mut sub = Vec::new();
        while j < lines.len() && lines[j].0[0] == head && lines[j].0.len() > 1 {
            sub.push((lines[j].0[1..].to_vec(), lines[j].1.clone()));
            j += 1;
        }
        out.push_str(&format!("{ind}{{{head}\r\n"));
        write_tree(out, &sub, depth + 1);
        out.push_str(&format!("{ind}}}\r\n"));
        i = j;
    }
}

/// Enum names of `shadow_quality` (0x8af104).
pub const SHADOW: [&str; 5] = ["off", "low", "medium", "high", "highest"];
/// `texture_quality` presets (0x6603f0).
pub const TEXTURE: [&str; 3] = ["detail_low", "detail_medium", "detail_high"];
/// `texture_filtering` (0x8af134).
pub const FILTERING: [&str; 3] = ["none", "bilinear", "trilinear"];
/// `lights_quality` (0x8af0bc).
pub const LIGHTS: [&str; 3] = ["off", "medium", "full"];
/// `fx_quality` (0x8af09c) [I which table].
pub const FX: [&str; 3] = ["low", "medium", "high"];
/// `model_quality`: slider = 1 − index [I] (0 high, 1 low).
pub const MODEL: [&str; 2] = ["high", "low"];
/// `anisotropy` (0x8af210): the counter index × 2 (off, 2x .. 16x).
pub const ANISOTROPY: [&str; 5] = ["off", "2x", "4x", "8x", "16x"];
/// `video_preset` (0x8af0dc).
pub const PRESET: [&str; 4] = ["custom", "low", "medium", "high"];

pub fn enum_index(v: &str, names: &[&str]) -> Option<usize> {
    names.iter().position(|n| n.eq_ignore_ascii_case(v.trim()))
}

/// Hot keys of the port. The game hard-codes them (the OptionsWindow's
/// hot-key page is the static text `#uiHKeys...`, 0x60dd90); their
/// defaults are what that text lists. Keys are named as winit names them
/// (`J`, `F5`, `Space`, `+`, `` ` ``).
#[derive(Debug, Clone, PartialEq)]
pub struct KeyMap {
    pub binds: Vec<(Bind, String)>,
}

/// What a hot key does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bind {
    QuickSave,
    QuickLoad,
    Pause,
    SpeedUp,
    SpeedDown,
    FocusPalace,
    FocusSelection,
    QuestLog,
    BuildMenu,
    Info,
    Visitors,
    Graveyard,
    FlagAttack,
    FlagProtect,
    FlagExplore,
    FlagFear,
    Reward100,
    Reward500,
    Recruit,
    Lords,
}

/// (bind, name in the file, default key).
pub const BINDS: [(Bind, &str, &str); 20] = [
    (Bind::QuickSave, "quick_save", "F5"),
    (Bind::QuickLoad, "quick_load", "F9"),
    (Bind::Pause, "pause", "Space"),
    (Bind::SpeedUp, "speed_up", "+"),
    (Bind::SpeedDown, "speed_down", "-"),
    (Bind::FocusPalace, "focus_palace", "F"),
    (Bind::FocusSelection, "focus_selection", "`"),
    (Bind::QuestLog, "quest_log", "J"),
    (Bind::BuildMenu, "build_menu", "B"),
    (Bind::Info, "info", "I"),
    (Bind::Visitors, "visitors", "V"),
    (Bind::Graveyard, "graveyard", "G"),
    (Bind::FlagAttack, "flag_attack", "1"),
    (Bind::FlagProtect, "flag_protect", "2"),
    (Bind::FlagExplore, "flag_explore", "3"),
    (Bind::FlagFear, "flag_fear", "4"),
    (Bind::Reward100, "reward_100", "E"),
    (Bind::Reward500, "reward_500", "Q"),
    // Not a key of the game's (0x626b30 has none, nor the help text):
    // unbound unless the file binds it.
    (Bind::Recruit, "recruit", ""),
    // 0x626b30: L toggles the Hall of Lords' list (0x6233f0) [O].
    (Bind::Lords, "lords", "L"),
];

impl Default for KeyMap {
    fn default() -> Self {
        KeyMap { binds: BINDS.iter().map(|(b, _, k)| (*b, (*k).to_owned())).collect() }
    }
}

impl KeyMap {
    /// Rebind by file name; unknown names are ignored.
    pub fn set(&mut self, name: &str, key: &str) {
        if let Some((b, _, _)) = BINDS.iter().find(|(_, n, _)| n.eq_ignore_ascii_case(name.trim())) {
            if let Some(e) = self.binds.iter_mut().find(|(x, _)| x == b) {
                e.1 = key.trim().to_owned();
            }
        }
    }

    /// (file name, key) in table order.
    pub fn list(&self) -> Vec<(&'static str, String)> {
        BINDS.iter().map(|(b, n, d)| (*n, self.key(*b).unwrap_or(d).to_owned())).collect()
    }

    pub fn key(&self, b: Bind) -> Option<&str> {
        self.binds.iter().find(|(x, _)| *x == b).map(|(_, k)| k.as_str())
    }

    /// What a key press does. `key` is the key's name (case-insensitive);
    /// `=` also counts as `+` (the same key unshifted).
    pub fn bind_of(&self, key: &str) -> Option<Bind> {
        let k = if key == "=" { "+" } else { key };
        if k.is_empty() {
            return None;
        }
        self.binds.iter().find(|(_, n)| n.eq_ignore_ascii_case(k)).map(|(b, _)| *b)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEFAULTS: &str = "{video\n\t{bump}\n\t{shadow_quality high}\n\t{screen\n\t\t{full_screen 1}\n\t\t{resolution \"1280x1024\"}\n\t}\n\t{gamma 1.0}\n}\n{game_specific\n\t{healthbar_mode over_cursors}\n\t{auto_pause 1}\n}\n";

    #[test]
    fn options_round_trip_through_the_file() {
        let mut s = Settings::default();
        s.merge(DEFAULTS.as_bytes());
        assert!(s.fullscreen());
        assert_eq!(s.resolution(), Some((1280, 1024)));
        assert_eq!(s.bars_mode(), BarsMode::Cursor);
        assert_eq!(s.shadow_quality(), 3);
        assert!(s.bool("video/bump"));
        s.set_bool("video/screen/full_screen", false);
        s.set("video/screen/resolution", "1024x768");
        s.set("game_specific/healthbar_mode", "all");
        s.set("audio/m2_audio/music", "0.3");
        s.keys.set("quest_log", "L");
        let text = s.to_text();
        assert!(text.contains("{resolution \"1024x768\"}"), "{text}");
        let mut t = Settings::default();
        t.merge(text.as_bytes());
        assert!(!t.fullscreen());
        assert_eq!(t.resolution(), Some((1024, 768)));
        assert_eq!(t.bars_mode(), BarsMode::All);
        assert!((t.audio().music - 0.3).abs() < 1e-6);
        assert_eq!(t.keys.bind_of("l"), Some(Bind::QuestLog));
        assert_eq!(t.keys.bind_of("J"), None);
        assert_eq!(t.keys.bind_of("="), Some(Bind::SpeedUp));
    }

    #[test]
    fn install_defaults_come_from_the_game() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let s = Settings::defaults(&vfs);
        assert_eq!(s.resolution(), Some((1280, 1024)));
        assert_eq!(s.bars_mode(), BarsMode::Cursor);
        assert!((s.audio().master - 0.75).abs() < 1e-6);
        assert!(s.bool("game_specific/auto_pause"));
    }
}
