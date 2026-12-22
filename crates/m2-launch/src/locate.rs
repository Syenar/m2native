//! Finding Majesty 2 installs on Windows, macOS and Linux, and checking one.
//!
//! [`find_installs`] looks wherever the game is commonly installed: every Steam library
//! (both Steam editions: the Collection, app 73020, and the standalone game, app 25990),
//! GOG (registry and Heroic), registry uninstall entries (retail discs, other stores),
//! wine-style prefixes on Linux and macOS (wine, CrossOver, Whisky, Bottles, Lutris,
//! Heroic, Proton), the usual folders, and the current and launcher folders and their
//! parents. A folder counts when it holds `Majesty2.exe` (any case). Results are
//! deduplicated by the folder's identity and remember every way they were found.
//!
//! Everything the search reads from outside the file system (home folder, environment,
//! registry, current folder) comes from a [`SearchEnv`], so tests can run it over fake
//! trees in temporary folders.

use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::fmt;
use std::path::{Path, PathBuf};

use crate::fsutil::{self, canonical, child_ci, file_ci, is_dir, join_ci, list_subdirs, read_text_capped};
use crate::registry::{self, Hive, NoRegistry, Registry};
use crate::vdf;

/// The game executable every edition has.
pub const EXE: &str = "Majesty2.exe";

/// Steam app ids: Majesty 2 Collection, then the standalone Majesty 2.
pub const STEAM_APPS: [u32; 2] = [73020, 25990];

/// Folder names installers commonly use, relative to a base such as Program Files.
pub const USUAL_NAMES: [&str; 6] = [
    "Majesty 2",
    "Majesty 2 Collection",
    "Paradox Interactive/Majesty 2",
    "1C Company/Majesty 2",
    "GOG Galaxy/Games/Majesty 2",
    "GOG Galaxy/Games/Majesty 2 Collection",
];

/// Most parent folders walked up from the current and launcher folders.
const MAX_PARENTS: usize = 64;
/// Most Steam libraries looked at in total.
const MAX_LIBRARIES: usize = 256;
/// Most wine-style prefixes looked at in total.
const MAX_PREFIXES: usize = 512;
/// Largest VDF/JSON file read.
const MAX_TEXT: u64 = 16 << 20;
/// Largest Majesty2.exe the key table is read from (the real one is about 7 MB).
const MAX_EXE: u64 = 256 << 20;

/// Which operating system's conventions to search with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Os {
    Windows,
    MacOs,
    /// Linux and other Unix systems.
    Linux,
}

impl Os {
    /// The system this program runs on.
    pub fn host() -> Os {
        if cfg!(windows) {
            Os::Windows
        } else if cfg!(target_os = "macos") {
            Os::MacOs
        } else {
            Os::Linux
        }
    }
}

/// Everything the search takes from the environment.
pub struct SearchEnv {
    pub os: Os,
    /// The user's home folder.
    pub home: Option<PathBuf>,
    /// Environment variables (names are case-insensitive when `os` is Windows).
    pub vars: HashMap<String, OsString>,
    pub registry: Box<dyn Registry>,
    pub cwd: Option<PathBuf>,
    /// The folder of the running launcher.
    pub exe_dir: Option<PathBuf>,
    /// Steam folders that are not derived from the registry or environment
    /// (`C:\Program Files (x86)\Steam` on Windows).
    pub steam_dirs: Vec<PathBuf>,
    /// Extra bases for [`USUAL_NAMES`] (`C:\Games`, `D:\GOG Games`, ... on Windows).
    pub game_bases: Vec<PathBuf>,
}

impl SearchEnv {
    /// An empty environment: no home, variables, registry or fixed folders.
    pub fn new(os: Os) -> SearchEnv {
        SearchEnv {
            os,
            home: None,
            vars: HashMap::new(),
            registry: Box::new(NoRegistry),
            cwd: None,
            exe_dir: None,
            steam_dirs: Vec::new(),
            game_bases: Vec::new(),
        }
    }

    /// The environment of this process.
    pub fn from_process() -> SearchEnv {
        let os = Os::host();
        let vars: HashMap<String, OsString> =
            std::env::vars_os().filter_map(|(k, v)| Some((k.into_string().ok()?, v))).collect();
        let mut env = SearchEnv::new(os);
        env.vars = vars;
        env.home = match os {
            Os::Windows => env.var_path("USERPROFILE").or_else(|| {
                let mut p = PathBuf::from(env.var("HOMEDRIVE")?);
                p.push(env.var("HOMEPATH")?);
                Some(p)
            }),
            _ => env.var_path("HOME"),
        };
        env.registry = registry::system();
        env.cwd = std::env::current_dir().ok();
        env.exe_dir = fsutil::exe_dir();
        if os == Os::Windows {
            env.steam_dirs = vec![PathBuf::from(r"C:\Program Files (x86)\Steam"), PathBuf::from(r"C:\Program Files\Steam")];
            env.game_bases = [r"C:\Games", r"D:\Games", r"C:\GOG Games", r"D:\GOG Games"].iter().map(PathBuf::from).collect();
        }
        env
    }

    /// A non-empty environment variable.
    pub fn var(&self, name: &str) -> Option<&OsStr> {
        let v = match self.vars.get(name) {
            Some(v) => Some(v),
            None if self.os == Os::Windows => self.vars.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v),
            None => None,
        }?;
        (!v.is_empty()).then_some(v.as_os_str())
    }

    /// A variable holding an absolute path.
    pub fn var_path(&self, name: &str) -> Option<PathBuf> {
        let p = PathBuf::from(self.var(name)?);
        p.is_absolute().then_some(p)
    }

    pub fn set_var(&mut self, name: &str, value: impl Into<OsString>) -> &mut Self {
        self.vars.insert(name.to_string(), value.into());
        self
    }
}

/// The kind of wine-style prefix an install was found in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BottleKind {
    Wine,
    CrossOver,
    Whisky,
    Bottles,
    Lutris,
    Heroic,
    Proton,
}

impl fmt::Display for BottleKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            BottleKind::Wine => "wine prefix",
            BottleKind::CrossOver => "CrossOver bottle",
            BottleKind::Whisky => "Whisky bottle",
            BottleKind::Bottles => "Bottles bottle",
            BottleKind::Lutris => "Lutris prefix",
            BottleKind::Heroic => "Heroic prefix",
            BottleKind::Proton => "Proton prefix",
        })
    }
}

/// How an install was found.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Source {
    /// The `game` setting.
    Configured,
    /// A Steam library: through the app manifest (with its id) or by folder name.
    Steam { app_id: Option<u32> },
    /// GOG's registry entries (GOG Galaxy and GOG's offline installers).
    Gog,
    /// Heroic Games Launcher's GOG library.
    Heroic,
    /// A Windows uninstall entry (retail discs, other stores).
    Uninstall,
    /// Inside a wine-style prefix.
    Bottle { kind: BottleKind, prefix: PathBuf },
    /// One of the usual install folders.
    UsualFolder,
    /// The current folder or one of its parents.
    CurrentDir,
    /// The launcher's folder or one of its parents.
    ExeDir,
}

impl fmt::Display for Source {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Source::Configured => f.write_str("configured"),
            Source::Steam { app_id: Some(id) } => write!(f, "Steam (app {id})"),
            Source::Steam { app_id: None } => f.write_str("Steam library"),
            Source::Gog => f.write_str("GOG"),
            Source::Heroic => f.write_str("Heroic (GOG)"),
            Source::Uninstall => f.write_str("uninstall entry"),
            Source::Bottle { kind, prefix } => write!(f, "{kind} {}", prefix.display()),
            Source::UsualFolder => f.write_str("usual folder"),
            Source::CurrentDir => f.write_str("current folder"),
            Source::ExeDir => f.write_str("launcher folder"),
        }
    }
}

/// A folder with Majesty2.exe in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Install {
    /// The install folder (canonical form).
    pub path: PathBuf,
    /// The game executable as it is spelled on disk.
    pub exe: PathBuf,
    /// Every way it was found, in search order.
    pub sources: Vec<Source>,
}

impl Install {
    /// True when the executable's name is not spelled exactly `Majesty2.exe`.
    pub fn exe_case_differs(&self) -> bool {
        self.exe.file_name() != Some(OsStr::new(EXE))
    }

    pub fn is_steam(&self) -> bool {
        self.sources.iter().any(|s| matches!(s, Source::Steam { .. }))
    }

    /// The sources as one line: `Steam (app 73020), uninstall entry`.
    pub fn sources_text(&self) -> String {
        self.sources.iter().map(|s| s.to_string()).collect::<Vec<_>>().join(", ")
    }
}

/// The game executable in `dir`, as spelled on disk (exact name preferred, else any
/// case).
pub fn find_exe(dir: &Path) -> Option<PathBuf> {
    file_ci(dir, EXE)
}

/// True for a name such as "Majesty 2", "majesty2" or "Majesty 2 Collection" (the
/// installer's `/majesty\s*2/i`).
pub fn matches_majesty2(s: &str) -> bool {
    let l = s.to_ascii_lowercase();
    l.match_indices("majesty").any(|(i, m)| l[i + m.len()..].trim_start().starts_with('2'))
}

/// Translate a Windows path stored inside a wine-style prefix to the host path:
/// `C:\x` is `<prefix>/drive_c/x`, `Z:\x` is `/x`, and other letters go through the
/// prefix's `dosdevices/<letter>:` links when present.
pub fn map_prefix_path(prefix: &Path, win: &str) -> Option<PathBuf> {
    let b = win.as_bytes();
    if b.len() < 2 || !b[0].is_ascii_alphabetic() || b[1] != b':' {
        return win.starts_with('/').then(|| PathBuf::from(win));
    }
    let mut out = drive_root(prefix, b[0].to_ascii_lowercase() as char)?;
    for part in win[2..].split(['\\', '/']).filter(|s| !s.is_empty() && *s != ".") {
        if part.contains(':') {
            return None;
        }
        out.push(part);
    }
    Some(out)
}

fn drive_root(prefix: &Path, letter: char) -> Option<PathBuf> {
    // A `d:` part is only safe to build on Unix: on Windows it would be a drive prefix.
    #[cfg(unix)]
    {
        let dev = prefix.join("dosdevices").join(format!("{letter}:"));
        if let Ok(target) = std::fs::read_link(&dev) {
            return Some(if target.is_absolute() { target } else { prefix.join("dosdevices").join(target) });
        }
        if is_dir(&dev) {
            return Some(dev);
        }
    }
    match letter {
        'c' => Some(prefix.join("drive_c")),
        'z' => Some(PathBuf::from("/")),
        _ => None,
    }
}

/// An identity for a folder: (device, inode) on Unix, the canonical path (lowercased)
/// on Windows.
fn path_key(p: &Path) -> String {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if let Ok(m) = std::fs::metadata(p) {
            return format!("{}:{}", m.dev(), m.ino());
        }
    }
    let c = canonical(p);
    let s = c.to_string_lossy();
    let s = s.trim_end_matches(['/', '\\']);
    if cfg!(windows) {
        s.to_lowercase()
    } else {
        s.to_string()
    }
}

/// A registry path value cleaned up: quotes and spaces trimmed, a trailing `*.exe`
/// removed when `strip_exe`, trailing separators removed (but not from a drive root).
fn clean_dir_value(s: &str, strip_exe: bool) -> Option<String> {
    let mut s = s.trim().trim_matches('"').trim().to_string();
    if strip_exe && s.to_ascii_lowercase().ends_with(".exe") {
        let cut = s.rfind(['\\', '/'])?;
        s.truncate(cut);
    }
    while s.len() > 1 && (s.ends_with('\\') || s.ends_with('/')) && !s.ends_with(":\\") && !s.ends_with(":/") {
        s.pop();
    }
    (!s.is_empty() && !s.ends_with(':')).then_some(s)
}

/// The folder of a `DisplayIcon` value such as `"C:\Games\Majesty 2\Majesty2.exe",0`.
fn icon_dir(s: &str) -> Option<String> {
    let s = s.trim();
    let s = match s.rfind(',') {
        Some(i) if s[i + 1..].trim().trim_start_matches('-').bytes().all(|b| b.is_ascii_digit()) => &s[..i],
        _ => s,
    };
    clean_dir_value(s, true)
}

/// An `installdir` from an app manifest, as a relative path, or None if it tries to
/// leave `steamapps/common`.
fn safe_install_dir(dir: &str) -> Option<String> {
    let parts: Vec<&str> = dir.split(['/', '\\']).filter(|s| !s.is_empty() && *s != ".").collect();
    if parts.is_empty() || dir.starts_with(['/', '\\']) || parts.iter().any(|p| *p == ".." || p.contains(':')) {
        return None;
    }
    Some(parts.join("/"))
}

/// `install_path` values from Heroic's `gog_store/installed.json`.
pub fn heroic_install_paths(json: &str) -> Vec<String> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(json) else { return Vec::new() };
    let list = v.get("installed").and_then(|i| i.as_array()).or_else(|| v.as_array());
    list.into_iter()
        .flatten()
        .filter_map(|e| e.get("install_path")?.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

/// How library paths in a Steam root's `libraryfolders.vdf` are read.
#[derive(Clone)]
enum Ctx {
    /// As host paths.
    Native,
    /// As Windows paths inside this prefix.
    Prefix(PathBuf),
}

impl Ctx {
    fn map(&self, raw: &str) -> Option<PathBuf> {
        match self {
            Ctx::Native => Some(PathBuf::from(raw)),
            Ctx::Prefix(p) => map_prefix_path(p, raw),
        }
    }
}

fn add_source(list: &mut Vec<Source>, s: Source) {
    if list.contains(&s) {
        return;
    }
    if let Source::Steam { app_id } = s {
        if let Some(pos) = list.iter().position(|x| matches!(x, Source::Steam { .. })) {
            // Found by manifest beats found by folder name; one Steam entry is enough.
            if app_id.is_some() && list[pos] == (Source::Steam { app_id: None }) {
                list[pos] = s;
            }
            return;
        }
    }
    list.push(s);
}

struct Finder<'a> {
    env: &'a SearchEnv,
    installs: Vec<Install>,
    index: HashMap<String, usize>,
    roots_done: HashSet<String>,
    libs_done: HashSet<String>,
    prefixes_done: HashSet<String>,
    depth: usize,
}

impl Finder<'_> {
    fn consider(&mut self, dir: &Path, sources: &[Source]) -> bool {
        if dir.as_os_str().is_empty() {
            return false;
        }
        let Some(exe) = find_exe(dir) else { return false };
        let key = path_key(dir);
        let i = match self.index.get(&key) {
            Some(&i) => i,
            None => {
                self.index.insert(key, self.installs.len());
                self.installs.push(Install { path: canonical(dir), exe, sources: Vec::new() });
                self.installs.len() - 1
            }
        };
        for s in sources {
            add_source(&mut self.installs[i].sources, s.clone());
        }
        true
    }

    fn steam(&mut self) {
        for root in self.native_steam_roots() {
            self.steam_root(&root, &Ctx::Native, &[]);
        }
    }

    fn native_steam_roots(&self) -> Vec<PathBuf> {
        let env = self.env;
        let mut v = Vec::new();
        match env.os {
            Os::Windows => {
                for (hive, key, name) in [
                    (Hive::CurrentUser, r"Software\Valve\Steam", "SteamPath"),
                    (Hive::LocalMachine, r"SOFTWARE\WOW6432Node\Valve\Steam", "InstallPath"),
                    (Hive::LocalMachine, r"SOFTWARE\Valve\Steam", "InstallPath"),
                ] {
                    if let Some(p) = env.registry.value(hive, key, name).and_then(|p| clean_dir_value(&p, false)) {
                        // SteamPath is written with forward slashes.
                        v.push(PathBuf::from(if cfg!(windows) { p.replace('/', "\\") } else { p }));
                    }
                }
            }
            Os::Linux => {
                if let Some(h) = &env.home {
                    for rel in [
                        ".steam/steam",
                        ".steam/root",
                        ".steam/debian-installation",
                        ".local/share/Steam",
                        ".var/app/com.valvesoftware.Steam/.local/share/Steam",
                        ".var/app/com.valvesoftware.Steam/data/Steam",
                        "snap/steam/common/.local/share/Steam",
                    ] {
                        v.push(fsutil::join_rel(h, rel));
                    }
                }
                if let Some(x) = env.var_path("XDG_DATA_HOME") {
                    v.push(x.join("Steam"));
                }
            }
            Os::MacOs => {
                if let Some(h) = &env.home {
                    v.push(fsutil::join_rel(h, "Library/Application Support/Steam"));
                }
            }
        }
        v.extend(env.steam_dirs.iter().cloned());
        v
    }

    fn steam_root(&mut self, root: &Path, ctx: &Ctx, extra: &[Source]) {
        if !is_dir(root) || !self.roots_done.insert(path_key(root)) {
            return;
        }
        let mut libs = vec![root.to_path_buf()];
        let vdfs = [
            child_ci(root, "steamapps").and_then(|s| child_ci(&s, "libraryfolders.vdf")),
            child_ci(root, "config").and_then(|c| child_ci(&c, "libraryfolders.vdf")),
        ];
        for path in vdfs.into_iter().flatten() {
            if let Some(text) = read_text_capped(&path, MAX_TEXT) {
                libs.extend(vdf::library_folders(&text).iter().filter_map(|raw| ctx.map(raw)));
            }
        }
        for lib in libs {
            self.steam_library(&lib, ctx, extra);
        }
    }

    fn steam_library(&mut self, lib: &Path, ctx: &Ctx, extra: &[Source]) {
        if self.libs_done.len() >= MAX_LIBRARIES || !is_dir(lib) || !self.libs_done.insert(path_key(lib)) {
            return;
        }
        let Some(steamapps) = child_ci(lib, "steamapps") else { return };
        let common = child_ci(&steamapps, "common").unwrap_or_else(|| steamapps.join("common"));
        for app in STEAM_APPS {
            let Some(acf) = child_ci(&steamapps, &format!("appmanifest_{app}.acf")) else { continue };
            let Some(dir) = read_text_capped(&acf, MAX_TEXT).and_then(|t| vdf::app_install_dir(&t)) else { continue };
            let Some(rel) = safe_install_dir(&dir) else { continue };
            let mut src = vec![Source::Steam { app_id: Some(app) }];
            src.extend_from_slice(extra);
            self.consider(&join_ci(&common, &rel), &src);
        }
        for d in list_subdirs(&common) {
            let name = d.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
            if name.contains("majesty") {
                let mut src = vec![Source::Steam { app_id: None }];
                src.extend_from_slice(extra);
                self.consider(&d, &src);
            }
        }
        // Proton prefixes: GOG or retail copies added to Steam as non-Steam games.
        if self.env.os != Os::Windows && matches!(ctx, Ctx::Native) {
            if let Some(compat) = child_ci(&steamapps, "compatdata") {
                for d in list_subdirs(&compat) {
                    let pfx = d.join("pfx");
                    if is_dir(&pfx.join("drive_c")) {
                        self.prefix(BottleKind::Proton, &pfx);
                    }
                }
            }
        }
    }

    fn gog_registry(&mut self) {
        let env = self.env;
        let reg = &*env.registry;
        for key in [r"SOFTWARE\WOW6432Node\GOG.com\Games", r"SOFTWARE\GOG.com\Games"] {
            for sub in reg.subkeys(Hive::LocalMachine, key).into_iter().take(fsutil::MAX_LIST) {
                let k = format!(r"{key}\{sub}");
                let name = reg
                    .value(Hive::LocalMachine, &k, "gameName")
                    .or_else(|| reg.value(Hive::LocalMachine, &k, "GAMENAME"))
                    .unwrap_or_default();
                if !matches_majesty2(&name) {
                    continue;
                }
                for v in ["path", "PATH", "workingDir", "exe"] {
                    if let Some(p) = reg.value(Hive::LocalMachine, &k, v).and_then(|p| clean_dir_value(&p, true)) {
                        self.consider(Path::new(&p), &[Source::Gog]);
                    }
                }
            }
        }
    }

    fn heroic(&mut self) {
        let env = self.env;
        let mut dirs = Vec::new();
        if let Some(h) = &env.home {
            for rel in [".config/heroic", "Library/Application Support/heroic", ".var/app/com.heroicgameslauncher.hgl/config/heroic"] {
                dirs.push(fsutil::join_rel(h, rel));
            }
        }
        if let Some(x) = env.var_path("XDG_CONFIG_HOME") {
            dirs.push(x.join("heroic"));
        }
        if let Some(a) = env.var_path("APPDATA") {
            dirs.push(a.join("heroic"));
        }
        for d in dirs {
            let file = join_ci(&d, "gog_store/installed.json");
            let Some(text) = read_text_capped(&file, MAX_TEXT) else { continue };
            for p in heroic_install_paths(&text) {
                self.consider(Path::new(&p), &[Source::Heroic]);
            }
        }
    }

    fn uninstall_entries(&mut self) {
        let env = self.env;
        let reg = &*env.registry;
        for (hive, key) in [
            (Hive::LocalMachine, r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall"),
            (Hive::LocalMachine, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"),
            (Hive::CurrentUser, r"Software\Microsoft\Windows\CurrentVersion\Uninstall"),
        ] {
            for sub in reg.subkeys(hive, key).into_iter().take(4 * fsutil::MAX_LIST) {
                let k = format!(r"{key}\{sub}");
                if !reg.value(hive, &k, "DisplayName").is_some_and(|n| matches_majesty2(&n)) {
                    continue;
                }
                let loc = reg.value(hive, &k, "InstallLocation").and_then(|s| clean_dir_value(&s, true));
                let found = loc.is_some_and(|l| self.consider(Path::new(&l), &[Source::Uninstall]));
                if !found {
                    if let Some(d) = reg.value(hive, &k, "DisplayIcon").and_then(|s| icon_dir(&s)) {
                        self.consider(Path::new(&d), &[Source::Uninstall]);
                    }
                }
            }
        }
    }

    fn prefix_candidates(&self) -> Vec<(BottleKind, PathBuf)> {
        let env = self.env;
        let mut v = Vec::new();
        if let Some(p) = env.var_path("WINEPREFIX") {
            v.push((BottleKind::Wine, p));
        }
        let mut bottles_homes = Vec::new();
        if let Some(h) = &env.home {
            v.push((BottleKind::Wine, h.join(".wine")));
            let lists: [(BottleKind, &str); 7] = [
                (BottleKind::CrossOver, "Library/Application Support/CrossOver/Bottles"),
                (BottleKind::CrossOver, ".cxoffice"),
                (BottleKind::Whisky, "Library/Containers/com.isaacmarovitz.Whisky/Bottles"),
                (BottleKind::Bottles, ".var/app/com.usebottles.bottles/data/bottles/bottles"),
                (BottleKind::Lutris, "Games"),
                (BottleKind::Heroic, "Games/Heroic/Prefixes"),
                (BottleKind::Heroic, "Games/Heroic/Prefixes/default"),
            ];
            for (kind, rel) in lists {
                v.extend(list_subdirs(&fsutil::join_rel(h, rel)).into_iter().map(|d| (kind, d)));
            }
            bottles_homes.push(fsutil::join_rel(h, ".local/share"));
        }
        if let Some(x) = env.var_path("XDG_DATA_HOME") {
            bottles_homes.push(x);
        }
        for b in bottles_homes {
            v.extend(list_subdirs(&fsutil::join_rel(&b, "bottles/bottles")).into_iter().map(|d| (BottleKind::Bottles, d)));
        }
        v.retain(|(_, p)| is_dir(&p.join("drive_c")));
        v
    }

    fn bottles(&mut self) {
        if self.env.os == Os::Windows {
            return;
        }
        for (kind, p) in self.prefix_candidates() {
            self.prefix(kind, &p);
        }
    }

    fn prefix(&mut self, kind: BottleKind, p: &Path) {
        // A Steam inside a prefix can't hold further prefixes that matter; stop there.
        if self.depth > 0 || self.prefixes_done.len() >= MAX_PREFIXES || !self.prefixes_done.insert(path_key(p)) {
            return;
        }
        self.depth += 1;
        let src = [Source::Bottle { kind, prefix: p.to_path_buf() }];
        let ctx = Ctx::Prefix(p.to_path_buf());
        let dc = p.join("drive_c");
        for steam in ["Program Files (x86)/Steam", "Program Files/Steam"] {
            self.steam_root(&join_ci(&dc, steam), &ctx, &src);
        }
        for base in ["GOG Games", "Program Files (x86)/GOG Galaxy/Games", "Program Files/GOG Galaxy/Games", "Games"] {
            for d in list_subdirs(&join_ci(&dc, base)) {
                self.consider(&d, &src);
            }
        }
        for base in ["Program Files (x86)", "Program Files"] {
            let b = join_ci(&dc, base);
            if is_dir(&b) {
                for name in USUAL_NAMES {
                    self.consider(&join_ci(&b, name), &src);
                }
            }
        }
        self.depth -= 1;
    }

    fn usual_folders(&mut self) {
        let env = self.env;
        let mut bases = Vec::new();
        match env.os {
            Os::Windows => {
                for v in ["ProgramFiles(x86)", "ProgramFiles", "ProgramW6432"] {
                    bases.extend(env.var_path(v));
                }
            }
            _ => {
                if let Some(h) = &env.home {
                    bases.push(h.join("Games"));
                    bases.push(h.join("GOG Games"));
                }
            }
        }
        bases.extend(env.game_bases.iter().cloned());
        for b in bases {
            if is_dir(&b) {
                for name in USUAL_NAMES {
                    self.consider(&join_ci(&b, name), &[Source::UsualFolder]);
                }
            }
        }
    }

    fn walk_up(&mut self, start: &Path, src: Source) {
        for d in start.ancestors().take(MAX_PARENTS) {
            self.consider(d, std::slice::from_ref(&src));
        }
    }
}

/// Every Majesty 2 install that can be found, in search order: the configured folder
/// (if given and it holds Majesty2.exe), Steam, GOG, Heroic, uninstall entries,
/// prefixes, usual folders, the current folder and the launcher folder.
pub fn find_installs(env: &SearchEnv, configured: Option<&Path>) -> Vec<Install> {
    let mut f = Finder {
        env,
        installs: Vec::new(),
        index: HashMap::new(),
        roots_done: HashSet::new(),
        libs_done: HashSet::new(),
        prefixes_done: HashSet::new(),
        depth: 0,
    };
    if let Some(c) = configured {
        f.consider(c, &[Source::Configured]);
    }
    f.steam();
    f.gog_registry();
    f.heroic();
    f.uninstall_entries();
    f.bottles();
    f.usual_folders();
    if let Some(c) = &env.cwd {
        f.walk_up(c, Source::CurrentDir);
    }
    if let Some(e) = &env.exe_dir {
        f.walk_up(e, Source::ExeDir);
    }
    f.installs
}

/// The install to use when none is configured: prefer one whose Majesty2.exe yields the
/// pak key table, then one found through Steam, then the one found first.
pub fn best_install(installs: &[Install]) -> Option<&Install> {
    if installs.len() <= 1 {
        return installs.first();
    }
    let keys: Vec<bool> = installs.iter().map(|i| keys_readable(&i.exe)).collect();
    (0..installs.len())
        .max_by_key(|&i| (keys[i], installs[i].is_steam(), std::cmp::Reverse(i)))
        .map(|i| &installs[i])
}

fn keys_readable(exe: &Path) -> bool {
    std::fs::metadata(exe).is_ok_and(|m| m.len() <= MAX_EXE) && m2_vfs::KeyTable::load(exe).is_ok()
}

/// What [`validate`] found out about a folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstallReport {
    pub path: PathBuf,
    /// Majesty2.exe as spelled on disk.
    pub exe: Option<PathBuf>,
    /// Whether the pak key table could be read from Majesty2.exe (needed for the
    /// encrypted paks of the expansions, DLC and localized text).
    pub keys: Result<(), String>,
    /// `resource/resource.pak` as spelled on disk.
    pub resource_pak: Option<PathBuf>,
    /// The expansions whose `resource.expansion_N` folder is present.
    pub expansions: Vec<u8>,
    /// Everything that is wrong, in words.
    pub problems: Vec<String>,
}

impl InstallReport {
    /// No problems found.
    pub fn ok(&self) -> bool {
        self.problems.is_empty()
    }

    pub fn keys_ok(&self) -> bool {
        self.keys.is_ok()
    }

    /// One line: `Majesty2.exe ok, pak keys ok, resource.pak ok, expansions 1, 2, 3`.
    pub fn summary(&self) -> String {
        let yes = |b: bool| if b { "ok" } else { "missing" };
        let mut s = format!(
            "{EXE} {}, pak keys {}, resource.pak {}",
            yes(self.exe.is_some()),
            if self.keys.is_ok() { "ok" } else { "not readable" },
            yes(self.resource_pak.is_some())
        );
        if self.expansions.is_empty() {
            s.push_str(", no expansions");
        } else {
            let e: Vec<String> = self.expansions.iter().map(|n| n.to_string()).collect();
            s.push_str(&format!(", expansions {}", e.join(", ")));
        }
        s
    }
}

/// A case problem: `found` exists but `wanted` (the exact spelling m2native opens) does
/// not, which only happens on a case-sensitive file system.
fn case_problem(found: &Path, wanted: &Path, what: &str) -> Option<String> {
    let differs = found.file_name() != wanted.file_name();
    (differs && !wanted.exists()).then(|| {
        format!(
            "{what} is spelled {} on disk; rename it to {} (this file system is case-sensitive)",
            found.display(),
            wanted.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
        )
    })
}

/// Check a folder: Majesty2.exe there and readable as a pak key table, the base game's
/// `resource/resource.pak`, and which expansions are installed.
pub fn validate(path: &Path) -> InstallReport {
    let mut r = InstallReport {
        path: path.to_path_buf(),
        exe: None,
        keys: Err(format!("no {EXE}")),
        resource_pak: None,
        expansions: Vec::new(),
        problems: Vec::new(),
    };
    if !is_dir(path) {
        r.problems.push(format!("{} is not a folder", path.display()));
        return r;
    }
    r.exe = find_exe(path);
    match &r.exe {
        None => r.problems.push(format!("no {EXE} in {}", path.display())),
        Some(exe) => {
            r.problems.extend(case_problem(exe, &path.join(EXE), EXE));
            let size = std::fs::metadata(exe).map(|m| m.len()).unwrap_or(0);
            r.keys = if size > MAX_EXE {
                Err(format!("{EXE} is {size} bytes, far larger than the game's"))
            } else {
                m2_vfs::KeyTable::load(exe).map(|_| ()).map_err(|e| e.to_string())
            };
            if let Err(e) = &r.keys {
                r.problems.push(format!("cannot read the pak keys from {EXE} (is it the original game executable?): {e}"));
            }
        }
    }
    let res_dir = child_ci(path, "resource");
    r.resource_pak = res_dir.as_ref().and_then(|d| file_ci(d, "resource.pak"));
    match &r.resource_pak {
        None => r.problems.push("resource/resource.pak is missing".to_string()),
        Some(p) => {
            if let Some(d) = &res_dir {
                r.problems.extend(case_problem(d, &path.join("resource"), "the resource folder"));
            }
            r.problems.extend(case_problem(p, &path.join("resource").join("resource.pak"), "resource.pak"));
        }
    }
    for n in 1..=3u8 {
        let name = format!("resource.expansion_{n}");
        let Some(dir) = child_ci(path, &name).filter(|d| is_dir(d)) else { continue };
        let pak = format!("{name}.pak");
        match file_ci(&dir, &pak) {
            None => r.problems.push(format!("{name} has no {pak}, so expansion {n} can't be played")),
            Some(p) => {
                r.expansions.push(n);
                r.problems.extend(case_problem(&dir, &path.join(&name), &name));
                r.problems.extend(case_problem(&p, &path.join(&name).join(&pak), &pak));
            }
        }
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn majesty2_names() {
        for yes in ["Majesty 2", "majesty2", "Majesty 2 Collection", "MAJESTY  2 - The Fantasy Kingdom Sim", "The Majesty 2"] {
            assert!(matches_majesty2(yes), "{yes}");
        }
        for no in ["Majesty HD", "Majesty Gold HD", "Majestic 2", "Majesty", "", "majesty x2"] {
            assert!(!matches_majesty2(no), "{no}");
        }
        assert!(matches_majesty2("Majesty HD and Majesty 2"));
    }

    #[test]
    fn registry_values_cleaned() {
        assert_eq!(clean_dir_value(r#" "C:\Games\Majesty 2\" "#, false).as_deref(), Some(r"C:\Games\Majesty 2"));
        assert_eq!(clean_dir_value(r"C:\GOG Games\Majesty 2\Majesty2.exe", true).as_deref(), Some(r"C:\GOG Games\Majesty 2"));
        assert_eq!(clean_dir_value(r"C:\", false).as_deref(), Some(r"C:\"));
        assert_eq!(clean_dir_value("Majesty2.exe", true), None);
        assert_eq!(clean_dir_value("  ", false), None);
        assert_eq!(clean_dir_value("C:", false), None);
        assert_eq!(icon_dir(r#""C:\Games\Majesty 2\Majesty2.exe",0"#).as_deref(), Some(r"C:\Games\Majesty 2"));
        assert_eq!(icon_dir(r"C:\Games\M2\m2.ico").as_deref(), Some(r"C:\Games\M2\m2.ico"));
        assert_eq!(icon_dir(r"C:\Games\M2\Majesty2.exe,-101").as_deref(), Some(r"C:\Games\M2"));
    }

    #[test]
    fn install_dir_must_stay_inside_common() {
        assert_eq!(safe_install_dir("Majesty 2 Collection").as_deref(), Some("Majesty 2 Collection"));
        assert_eq!(safe_install_dir("a\\b").as_deref(), Some("a/b"));
        for bad in ["..", "../x", "a/../../b", "/etc", "\\x", "C:\\x", ""] {
            assert_eq!(safe_install_dir(bad), None, "{bad}");
        }
    }

    #[test]
    fn prefix_paths() {
        let p = Path::new("pfx");
        assert_eq!(map_prefix_path(p, r"C:\Program Files (x86)\Steam"), Some(p.join("drive_c").join("Program Files (x86)").join("Steam")));
        assert_eq!(map_prefix_path(p, r"c:/x"), Some(p.join("drive_c").join("x")));
        let z = map_prefix_path(p, r"Z:\home\u\lib").unwrap();
        assert_eq!(z, PathBuf::from("/").join("home").join("u").join("lib"));
        assert_eq!(map_prefix_path(p, "/mnt/lib"), Some(PathBuf::from("/mnt/lib")));
        assert_eq!(map_prefix_path(p, r"relative\x"), None);
        assert_eq!(map_prefix_path(p, r"C:\a\b:c"), None);
        assert_eq!(map_prefix_path(p, r"D:\Games"), None);
    }

    #[test]
    fn heroic_json() {
        let j = r#"{"installed":[{"platform":"windows","executable":"Majesty2.exe","install_path":"/home/u/Games/Heroic/Majesty 2 Collection","title":"Majesty 2 Collection"},{"install_path":""},{"title":"no path"}]}"#;
        assert_eq!(heroic_install_paths(j), ["/home/u/Games/Heroic/Majesty 2 Collection"]);
        assert_eq!(heroic_install_paths(r#"[{"install_path":"C:\\G"}]"#), [r"C:\G"]);
        assert!(heroic_install_paths("{not json").is_empty());
        assert!(heroic_install_paths(r#"{"installed":{"x":1}}"#).is_empty());
    }

    #[test]
    fn sources_merge() {
        let mut v = Vec::new();
        add_source(&mut v, Source::Steam { app_id: None });
        add_source(&mut v, Source::Uninstall);
        add_source(&mut v, Source::Steam { app_id: Some(73020) });
        add_source(&mut v, Source::Steam { app_id: Some(25990) });
        add_source(&mut v, Source::Uninstall);
        assert_eq!(v, [Source::Steam { app_id: Some(73020) }, Source::Uninstall]);
        assert_eq!(Source::Steam { app_id: Some(73020) }.to_string(), "Steam (app 73020)");
    }

    #[test]
    fn env_vars_case_insensitive_on_windows() {
        let mut e = SearchEnv::new(Os::Windows);
        e.set_var("PROGRAMFILES(X86)", "x");
        assert_eq!(e.var("ProgramFiles(x86)"), Some(OsStr::new("x")));
        let mut e = SearchEnv::new(Os::Linux);
        e.set_var("HOME", "/h").set_var("EMPTY", "");
        assert_eq!(e.var("home"), None);
        assert_eq!(e.var("EMPTY"), None);
        assert_eq!(e.var_path("HOME").is_some(), Path::new("/h").is_absolute());
    }
}
