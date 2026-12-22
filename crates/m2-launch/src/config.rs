//! The settings file `m2native.ini`, shared by every m2native program.
//!
//! The format is m2online's `m2online.ini`: `key=value` lines, `#` and `;` comments,
//! `[sections]` ignored (their keys count as global), later lines win. Rewriting keeps
//! comments, unknown keys, blank lines and order; only changed lines are rewritten.
//!
//! Where it lives, first match wins:
//! 1. the file named by the `M2NATIVE_CONFIG` environment variable;
//! 2. `m2native.ini` next to the running program, if it exists (a portable install);
//! 3. Windows `%APPDATA%\m2native\m2native.ini`, macOS
//!    `~/Library/Application Support/m2native/m2native.ini`, Linux
//!    `$XDG_CONFIG_HOME/m2native/m2native.ini` (default `~/.config/m2native/`).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::fsutil;
use crate::locate::{self, Os, SearchEnv};

/// The settings file's name.
pub const FILE_NAME: &str = "m2native.ini";
/// Environment variable that names the settings file.
pub const ENV_VAR: &str = "M2NATIVE_CONFIG";
/// The open lobby; the room used when none is set.
pub const DEFAULT_ROOM: &str = "PUBLIC";
/// Largest settings file read.
const MAX_FILE: u64 = 1 << 20;

/// The known keys and what they do.
pub const KEYS: [(&str, &str); 10] = [
    ("game", "folder of the Majesty 2 install (the one with Majesty2.exe)"),
    ("expansion", "0 = base game, 1, 2 or 3 = that expansion"),
    ("room", "multiplayer room code (A-Z, 0-9, _ and -, up to 16); PUBLIC is the open lobby"),
    ("name", "player name"),
    ("relay", "optional relay server, host:port"),
    ("brokers", "meeting-point MQTT brokers, comma-separated host[:port] (empty = built-in list)"),
    ("listed", "1 = show a private room in the server browser (PUBLIC always is)"),
    ("update", "0 = don't install new m2native versions automatically"),
    ("prerelease", "0 = update to full releases only"),
    ("verbose", "1 = detailed logs"),
];

#[derive(Clone, Debug)]
enum Line {
    /// Comments, blank lines, sections and anything unparseable, kept byte for byte.
    Other(Vec<u8>),
    /// `key=value`. `raw` is the original line, dropped once the value changes.
    Entry { key: String, written: String, value: String, raw: Option<Vec<u8>> },
}

/// The settings, as read from (and written back to) one file.
#[derive(Clone, Debug, Default)]
pub struct Config {
    path: Option<PathBuf>,
    lines: Vec<Line>,
    crlf: bool,
    bom: bool,
    /// Set when the file exists but could not be read; saving would destroy it.
    load_error: Option<String>,
}

/// `1/true/yes/on` or `0/false/no/off`, any case.
pub fn parse_bool(v: &str) -> Option<bool> {
    match v.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Some(true),
        "0" | "false" | "no" | "off" => Some(false),
        _ => None,
    }
}

/// A room code made of 1 to 16 of `A-Z a-z 0-9 _ -`, uppercased; None if invalid.
pub fn normalize_room(room: &str) -> Option<String> {
    let r = room.trim();
    let ok = (1..=16).contains(&r.len()) && r.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    ok.then(|| r.to_ascii_uppercase())
}

/// `host:port` with a port of 1-65535 (`[v6addr]:port` for IPv6).
pub fn valid_host_port(s: &str) -> bool {
    let (host, port) = match s.rsplit_once(':') {
        Some(x) => x,
        None => return false,
    };
    let host_ok = if let Some(h) = host.strip_prefix('[') {
        h.strip_suffix(']').is_some_and(|h| !h.is_empty() && h.bytes().all(|b| b.is_ascii_hexdigit() || b == b':' || b == b'.'))
    } else {
        !host.is_empty() && host.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-' || b == b'_')
    };
    host_ok && port.parse::<u16>().is_ok_and(|p| p > 0)
}

fn decode(raw: &[u8]) -> String {
    match std::str::from_utf8(raw) {
        Ok(s) => s.to_string(),
        // Written by an editor in a legacy code page: read it as Latin-1.
        Err(_) => raw.iter().map(|&b| b as char).collect(),
    }
}

fn parse_line(raw: &[u8]) -> Line {
    let text = decode(raw);
    let t = text.trim();
    if t.is_empty() || t.starts_with('#') || t.starts_with(';') || t.starts_with('[') {
        return Line::Other(raw.to_vec());
    }
    match t.split_once('=') {
        Some((k, v)) if !k.trim().is_empty() => Line::Entry {
            key: k.trim().to_ascii_lowercase(),
            written: k.trim().to_string(),
            value: v.trim().to_string(),
            raw: Some(raw.to_vec()),
        },
        _ => Line::Other(raw.to_vec()),
    }
}

fn valid_key(k: &str) -> bool {
    !k.is_empty()
        && !k.starts_with(['#', ';', '['])
        && k.chars().all(|c| !c.is_control() && c != '=' && !c.is_whitespace())
}

impl Config {
    /// An empty settings file at `path` (not written until [`Config::save`]).
    pub fn new_at(path: &Path) -> Config {
        let mut c = Config { path: Some(path.to_path_buf()), crlf: cfg!(windows), ..Config::default() };
        for l in [
            "# m2native settings. Change them with `m2launch config KEY VALUE`, or edit this file.",
            "# Keys: game, expansion, room, name, relay, brokers, listed, update, prerelease, verbose.",
        ] {
            c.lines.push(Line::Other(l.as_bytes().to_vec()));
        }
        c
    }

    /// Settings from file contents (with no file to save to).
    pub fn parse(bytes: &[u8]) -> Config {
        let (bom, body) = match bytes.strip_prefix(b"\xef\xbb\xbf") {
            Some(b) => (true, b),
            None => (false, bytes),
        };
        let crlf = match body.iter().position(|&b| b == b'\n') {
            Some(i) => i > 0 && body[i - 1] == b'\r',
            None => cfg!(windows),
        };
        let mut pieces: Vec<&[u8]> = body.split(|&b| b == b'\n').collect();
        if pieces.last().is_some_and(|l| l.is_empty()) {
            pieces.pop();
        }
        let lines = pieces.into_iter().map(|l| parse_line(l.strip_suffix(b"\r").unwrap_or(l))).collect();
        Config { path: None, lines, crlf, bom, load_error: None }
    }

    /// Read the settings file at `path`. A missing file gives empty settings at that
    /// path; an unreadable one is an error.
    pub fn load(path: &Path) -> io::Result<Config> {
        match fs::metadata(path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Config::new_at(path)),
            Err(e) => return Err(e),
            Ok(m) if m.len() > MAX_FILE => {
                return Err(io::Error::new(io::ErrorKind::InvalidData, format!("{} is larger than {MAX_FILE} bytes", path.display())))
            }
            Ok(_) => {}
        }
        let mut c = Config::parse(&fs::read(path)?);
        c.path = Some(path.to_path_buf());
        Ok(c)
    }

    /// Where the settings file is for this environment (see the module docs).
    pub fn default_path(env: &SearchEnv) -> Option<PathBuf> {
        if let Some(p) = env.var(ENV_VAR) {
            return Some(PathBuf::from(p));
        }
        if let Some(d) = &env.exe_dir {
            let p = d.join(FILE_NAME);
            if fsutil::is_file(&p) {
                return Some(p);
            }
        }
        let dir = match env.os {
            Os::Windows => env.var_path("APPDATA").or_else(|| env.home.as_ref().map(|h| h.join("AppData").join("Roaming")))?,
            Os::MacOs => env.home.as_ref()?.join("Library").join("Application Support"),
            Os::Linux => env.var_path("XDG_CONFIG_HOME").or_else(|| env.home.as_ref().map(|h| h.join(".config")))?,
        };
        Some(dir.join("m2native").join(FILE_NAME))
    }

    /// The settings for an environment. If the file can't be read the settings are
    /// empty and [`Config::save`] refuses to overwrite it ([`Config::load_error`] says
    /// why).
    pub fn load_from(env: &SearchEnv) -> Config {
        match Config::default_path(env) {
            Some(p) => Config::load(&p).unwrap_or_else(|e| {
                let mut c = Config::new_at(&p);
                c.load_error = Some(format!("cannot read {}: {e}", p.display()));
                c
            }),
            None => Config::default(),
        }
    }

    /// The settings of this process (its environment and the default location).
    pub fn load_default() -> Config {
        Config::load_from(&SearchEnv::from_process())
    }

    /// The file these settings are saved to.
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// Why the file could not be read, if it couldn't.
    pub fn load_error(&self) -> Option<&str> {
        self.load_error.as_deref()
    }

    /// True if the file exists on disk.
    pub fn exists(&self) -> bool {
        self.path.as_deref().is_some_and(fsutil::is_file)
    }

    /// The value of `key` (ignoring ASCII case; the last line wins).
    pub fn get(&self, key: &str) -> Option<&str> {
        let key = key.trim().to_ascii_lowercase();
        self.lines.iter().rev().find_map(|l| match l {
            Line::Entry { key: k, value, .. } if *k == key => Some(value.as_str()),
            _ => None,
        })
    }

    /// Every `key=value` pair in file order (keys lowercased).
    pub fn entries(&self) -> Vec<(&str, &str)> {
        self.lines
            .iter()
            .filter_map(|l| match l {
                Line::Entry { key, value, .. } => Some((key.as_str(), value.as_str())),
                _ => None,
            })
            .collect()
    }

    /// Set `key` to `value` (trimmed; line breaks become spaces). Every line with that
    /// key is updated, so readers that take the first or the last line agree; a new
    /// key goes at the end.
    pub fn set(&mut self, key: &str, value: &str) -> Result<(), String> {
        let written = key.trim();
        if !valid_key(written) {
            return Err(format!("not a valid settings key: {key:?}"));
        }
        let lk = written.to_ascii_lowercase();
        let v: String = value.chars().map(|c| if c.is_control() && c != '\t' { ' ' } else { c }).collect();
        let v = v.trim().to_string();
        let mut found = false;
        for l in &mut self.lines {
            if let Line::Entry { key, value, raw, .. } = l {
                if *key == lk {
                    found = true;
                    if *value != v {
                        value.clone_from(&v);
                        *raw = None;
                    }
                }
            }
        }
        if !found {
            self.lines.push(Line::Entry { key: lk, written: written.to_string(), value: v, raw: None });
        }
        Ok(())
    }

    /// Remove every line with `key`. Returns whether there was one.
    pub fn remove(&mut self, key: &str) -> bool {
        let lk = key.trim().to_ascii_lowercase();
        let before = self.lines.len();
        self.lines.retain(|l| !matches!(l, Line::Entry { key, .. } if *key == lk));
        self.lines.len() != before
    }

    /// The file contents these settings would be saved as.
    pub fn to_bytes(&self) -> Vec<u8> {
        let nl: &[u8] = if self.crlf { b"\r\n" } else { b"\n" };
        let mut out = Vec::new();
        if self.bom {
            out.extend_from_slice(b"\xef\xbb\xbf");
        }
        for l in &self.lines {
            match l {
                Line::Other(raw) | Line::Entry { raw: Some(raw), .. } => out.extend_from_slice(raw),
                Line::Entry { written, value, raw: None, .. } => out.extend_from_slice(format!("{written}={value}").as_bytes()),
            }
            out.extend_from_slice(nl);
        }
        out
    }

    /// Write the settings to their file, creating its folder. A settings file that is
    /// a symlink is written through.
    pub fn save(&self) -> io::Result<()> {
        if let Some(e) = &self.load_error {
            return Err(io::Error::other(format!("{e}; not overwriting it")));
        }
        let path = self.path.as_deref().ok_or_else(|| io::Error::other("no settings file location (no home folder?)"))?;
        self.save_to(path)
    }

    /// Write the settings to `path`.
    pub fn save_to(&self, path: &Path) -> io::Result<()> {
        let target = fsutil::resolve_links(path);
        if let Some(dir) = target.parent().filter(|d| !d.as_os_str().is_empty()) {
            fs::create_dir_all(dir)?;
        }
        fsutil::write_atomic(&target, &self.to_bytes())
    }

    /// The configured install folder (`game`), with surrounding quotes removed (as
    /// Explorer's "Copy as path" adds them) and a leading `~` expanded.
    pub fn game(&self) -> Option<PathBuf> {
        let v = self.get("game")?.trim().trim_matches('"').trim();
        if v.is_empty() {
            return None;
        }
        if v == "~" || v.starts_with("~/") || v.starts_with("~\\") {
            let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).filter(|h| !h.is_empty())?;
            return Some(fsutil::join_rel(Path::new(&home), &v[1..]));
        }
        Some(PathBuf::from(v))
    }

    /// The expansion to play: 0 (base game) to 3. Anything else counts as 0.
    pub fn expansion(&self) -> u8 {
        self.get("expansion").and_then(|v| v.parse::<u8>().ok()).filter(|n| *n <= 3).unwrap_or(0)
    }

    /// The room code, uppercased; `PUBLIC` when unset.
    pub fn room(&self) -> String {
        match self.get("room").map(str::trim) {
            Some(r) if !r.is_empty() => r.to_uppercase(),
            _ => DEFAULT_ROOM.to_string(),
        }
    }

    /// The player name; the system user name, or `Player`, when unset.
    pub fn name(&self) -> String {
        match self.get("name") {
            Some(n) if !n.is_empty() => n.to_string(),
            _ => ["USERNAME", "USER", "LOGNAME"]
                .iter()
                .find_map(|v| std::env::var(v).ok().filter(|s| !s.trim().is_empty()))
                .unwrap_or_else(|| "Player".to_string()),
        }
    }

    /// The relay server (`host:port`), if set.
    pub fn relay(&self) -> Option<String> {
        self.get("relay").filter(|v| !v.is_empty()).map(str::to_string)
    }

    /// The configured MQTT brokers (empty: use the built-in list).
    pub fn brokers(&self) -> Vec<String> {
        self.get("brokers")
            .map(|v| v.split(',').map(str::trim).filter(|s| !s.is_empty()).map(str::to_string).collect())
            .unwrap_or_default()
    }

    /// `listed` as written: Some(true/false) when set, None when unset or empty.
    pub fn listed(&self) -> Option<bool> {
        self.get("listed").and_then(parse_bool)
    }

    /// Whether this room shows up in the server browser: PUBLIC always does, a
    /// private room with `listed=1`.
    pub fn is_listed(&self) -> bool {
        self.room() == DEFAULT_ROOM || self.listed() == Some(true)
    }

    /// Install new m2native versions automatically (default on).
    pub fn update(&self) -> bool {
        self.get("update").and_then(parse_bool).unwrap_or(true)
    }

    /// Pre-releases count as updates (default on, as they are how m2native ships).
    pub fn prerelease(&self) -> bool {
        self.get("prerelease").and_then(parse_bool).unwrap_or(true)
    }

    pub fn verbose(&self) -> bool {
        self.get("verbose").and_then(parse_bool).unwrap_or(false)
    }

    /// Check and normalize a value for a known key, then set it (what
    /// `m2launch config KEY VALUE` does). An empty value clears the setting. Unknown
    /// keys are stored as given. Returns the value stored.
    pub fn set_checked(&mut self, key: &str, value: &str) -> Result<String, String> {
        let k = key.trim().to_ascii_lowercase();
        let v = value.trim();
        let stored = if v.is_empty() {
            String::new()
        } else {
            match k.as_str() {
                "game" => {
                    let p = Path::new(v.trim_matches('"'));
                    if locate::find_exe(p).is_none() {
                        return Err(format!("no {} in {}", locate::EXE, p.display()));
                    }
                    p.to_string_lossy().into_owned()
                }
                "expansion" => match v.parse::<u8>() {
                    Ok(n) if n <= 3 => n.to_string(),
                    _ => return Err("expansion is 0 (base game), 1, 2 or 3".into()),
                },
                "room" => normalize_room(v).ok_or("a room code is 1 to 16 letters, digits, _ or -")?,
                "name" => {
                    if v.chars().count() > 32 || v.chars().any(char::is_control) {
                        return Err("a player name is at most 32 characters, no control characters".into());
                    }
                    v.to_string()
                }
                "relay" => {
                    if !valid_host_port(v) {
                        return Err("relay is host:port, e.g. relay.example.org:27777".into());
                    }
                    v.to_string()
                }
                "brokers" => {
                    let list: Vec<&str> = v.split(',').map(str::trim).filter(|s| !s.is_empty()).collect();
                    let bad = list.iter().find(|b| !(valid_host_port(b) || valid_host_port(&format!("{b}:1"))));
                    if let Some(b) = bad {
                        return Err(format!("not a broker address: {b} (host or host:port)"));
                    }
                    list.join(",")
                }
                "listed" | "update" | "prerelease" | "verbose" => match parse_bool(v) {
                    Some(b) => if b { "1" } else { "0" }.to_string(),
                    None => return Err(format!("{k} is 0 or 1")),
                },
                _ => v.to_string(),
            }
        };
        self.set(&k, &stored)?;
        Ok(stored)
    }
}

/// The Majesty 2 install m2native programs should use: the configured `game` folder if
/// it holds Majesty2.exe, else the best install found ([`locate::best_install`]),
/// else None.
pub fn default_install() -> Option<PathBuf> {
    let env = SearchEnv::from_process();
    default_install_with(&env, &Config::load_from(&env))
}

/// [`default_install`] for a given environment and settings.
pub fn default_install_with(env: &SearchEnv, cfg: &Config) -> Option<PathBuf> {
    if let Some(g) = cfg.game() {
        if locate::find_exe(&g).is_some() {
            return Some(g);
        }
    }
    let found = locate::find_installs(env, None);
    locate::best_install(&found).map(|i| i.path.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "# my settings\r\n[m2native]\r\nGame = C:\\Games\\Majesty 2 \r\n; old relay\r\nrelay=\r\nfoo=bar=baz\r\nnot a pair\r\n\r\nroom=friends\r\nroom=late\r\n";

    #[test]
    fn parse_and_get() {
        let c = Config::parse(SAMPLE.as_bytes());
        assert_eq!(c.get("game"), Some(r"C:\Games\Majesty 2"));
        assert_eq!(c.get("GAME"), c.get("game"));
        assert_eq!(c.get("foo"), Some("bar=baz"));
        assert_eq!(c.room(), "LATE"); // the last line wins
        assert_eq!(c.relay(), None);
        assert_eq!(c.get("not a pair"), None);
        assert_eq!(c.to_bytes(), SAMPLE.as_bytes()); // untouched: byte for byte
    }

    #[test]
    fn rewrite_keeps_everything_else() {
        let mut c = Config::parse(SAMPLE.as_bytes());
        c.set("ROOM", "abc").unwrap();
        c.set("update", "0").unwrap();
        let out = String::from_utf8(c.to_bytes()).unwrap();
        assert_eq!(
            out,
            "# my settings\r\n[m2native]\r\nGame = C:\\Games\\Majesty 2 \r\n; old relay\r\nrelay=\r\nfoo=bar=baz\r\nnot a pair\r\n\r\nroom=abc\r\nroom=abc\r\nupdate=0\r\n"
        );
        assert!(!c.update());
        assert!(c.remove("room"));
        assert_eq!(c.room(), DEFAULT_ROOM);
        assert!(!c.remove("room"));
    }

    #[test]
    fn values_cannot_inject_lines() {
        let mut c = Config::parse(b"");
        c.set("name", "evil\nupdate=0\r\nx").unwrap();
        assert_eq!(c.get("name"), Some("evil update=0  x"));
        assert_eq!(c.get("update"), None);
        assert!(c.set("a=b", "1").is_err());
        assert!(c.set("#x", "1").is_err());
        assert!(c.set("", "1").is_err());
        assert!(c.set("two words", "1").is_err());
    }

    #[test]
    fn bom_lf_and_latin1() {
        let c = Config::parse(b"\xef\xbb\xbfname=J\xf6rg\nroom=x\n");
        assert_eq!(c.get("name"), Some("J\u{f6}rg"));
        let mut c2 = c.clone();
        c2.set("room", "y").unwrap();
        // The untouched Latin-1 line and the BOM survive byte for byte; LF stays LF.
        assert_eq!(c2.to_bytes(), b"\xef\xbb\xbfname=J\xf6rg\nroom=y\n");
        // No trailing newline in the original: one is added.
        assert_eq!(Config::parse(b"a=1").to_bytes(), if cfg!(windows) { b"a=1\r\n".to_vec() } else { b"a=1\n".to_vec() });
    }

    #[test]
    fn typed_getters_and_defaults() {
        let c = Config::parse(b"");
        assert_eq!(c.room(), "PUBLIC");
        assert_eq!(c.expansion(), 0);
        assert!(c.update() && c.prerelease() && !c.verbose());
        assert_eq!(c.listed(), None);
        assert!(c.is_listed());
        assert!(c.brokers().is_empty());
        assert!(c.game().is_none());
        assert!(!c.name().is_empty());
        let c = Config::parse(b"expansion=3\nlisted=\nupdate=false\nprerelease=0\nverbose=yes\nbrokers= a.example:1883, ,b.example \ngame=\"C:\\x y\"\nroom=Friends\nname=Bob\n");
        assert_eq!(c.expansion(), 3);
        assert_eq!(c.listed(), None);
        assert!(!c.is_listed());
        assert!(Config::parse(b"room=friends\nlisted=on\n").is_listed());
        assert!(Config::parse(b"room=public\nlisted=0\n").is_listed(), "PUBLIC is always listed");
        assert!(!c.update() && !c.prerelease() && c.verbose());
        assert_eq!(c.brokers(), ["a.example:1883", "b.example"]);
        assert_eq!(c.game(), Some(PathBuf::from(r"C:\x y")));
        assert_eq!(c.room(), "FRIENDS");
        assert_eq!(c.name(), "Bob");
        assert_eq!(Config::parse(b"expansion=7").expansion(), 0);
        assert_eq!(Config::parse(b"expansion=x").expansion(), 0);
        assert_eq!(Config::parse(b"listed=1").listed(), Some(true));
    }

    #[test]
    fn checked_values() {
        let mut c = Config::parse(b"");
        assert_eq!(c.set_checked("room", "k7qx2m").unwrap(), "K7QX2M");
        assert!(c.set_checked("room", "has space").is_err());
        assert!(c.set_checked("room", "seventeen-chars-x").is_err());
        assert_eq!(c.set_checked("expansion", "2").unwrap(), "2");
        assert!(c.set_checked("expansion", "4").is_err());
        assert_eq!(c.set_checked("update", "off").unwrap(), "0");
        assert!(c.set_checked("verbose", "maybe").is_err());
        assert_eq!(c.set_checked("relay", "relay.example.org:27777").unwrap(), "relay.example.org:27777");
        assert_eq!(c.set_checked("relay", "[::1]:27777").unwrap(), "[::1]:27777");
        assert!(c.set_checked("relay", "nohost").is_err());
        assert!(c.set_checked("relay", "h:0").is_err());
        assert!(c.set_checked("relay", "h:70000").is_err());
        assert_eq!(c.set_checked("brokers", "a.example, b.example:8883").unwrap(), "a.example,b.example:8883");
        assert!(c.set_checked("brokers", "bad host").is_err());
        assert!(c.set_checked("game", "/definitely/not/here").is_err());
        assert_eq!(c.set_checked("relay", "").unwrap(), "");
        assert_eq!(c.relay(), None);
        assert_eq!(c.set_checked("custom", "kept").unwrap(), "kept");
        assert_eq!(c.get("custom"), Some("kept"));
    }

    #[test]
    fn rooms() {
        assert_eq!(normalize_room("public").as_deref(), Some("PUBLIC"));
        assert_eq!(normalize_room("a_b-C9").as_deref(), Some("A_B-C9"));
        for bad in ["", "a b", "ä", "x/y", "12345678901234567"] {
            assert_eq!(normalize_room(bad), None, "{bad}");
        }
    }

    #[test]
    fn default_locations() {
        let mut e = SearchEnv::new(Os::Linux);
        e.home = Some(PathBuf::from("/home/u"));
        assert_eq!(Config::default_path(&e), Some(PathBuf::from("/home/u/.config").join("m2native").join(FILE_NAME)));
        e.set_var("XDG_CONFIG_HOME", if cfg!(windows) { r"C:\xdg" } else { "/xdg" });
        assert_eq!(Config::default_path(&e).map(|p| p.ends_with("m2native/m2native.ini")), Some(true));
        assert!(Config::default_path(&e).unwrap().starts_with(if cfg!(windows) { r"C:\xdg" } else { "/xdg" }));
        e.set_var("XDG_CONFIG_HOME", "relative/ignored");
        assert!(Config::default_path(&e).unwrap().starts_with("/home/u/.config"));
        e.set_var(ENV_VAR, "/explicit/m2.ini");
        assert_eq!(Config::default_path(&e), Some(PathBuf::from("/explicit/m2.ini")));

        let mut e = SearchEnv::new(Os::MacOs);
        e.home = Some(PathBuf::from("/Users/u"));
        assert_eq!(
            Config::default_path(&e),
            Some(PathBuf::from("/Users/u").join("Library").join("Application Support").join("m2native").join(FILE_NAME))
        );
        let mut e = SearchEnv::new(Os::Windows);
        e.home = Some(PathBuf::from(r"C:\Users\u"));
        assert_eq!(Config::default_path(&e), Some(PathBuf::from(r"C:\Users\u").join("AppData").join("Roaming").join("m2native").join(FILE_NAME)));
        assert_eq!(Config::default_path(&SearchEnv::new(Os::Linux)), None);
    }
}
