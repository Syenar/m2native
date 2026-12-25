//! `m2native://join/ROOM` links, as the server browser's Join buttons make them.
//!
//! The rules are m2online's join script (`installer/installer.ts`, `joinScript`):
//! `m2native://join/<ROOM>[/][?listed=1]`, ROOM is 1 to 16 of `A-Z a-z 0-9 _ -`
//! and is uppercased; scheme, `join` and the query compare without case. Opening one
//! sets `room` (and `listed=1` when the link says so or the room is PUBLIC, else
//! clears `listed`) in the settings, then starts the native game `m2` next to the
//! launcher if it is there. Majesty2.exe is never started.
//!
//! [`register_links`] makes the system send these links to `m2launch open-link`:
//! a per-user URL protocol under `HKCU\Software\Classes\m2native` on Windows, a
//! desktop entry plus `xdg-mime` on Linux. macOS needs an app bundle for that.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{anyhow, bail, Context, Result};

use crate::config::{Config, DEFAULT_ROOM};
use crate::fsutil;

/// The URL scheme.
pub const SCHEME: &str = "m2native";
/// The desktop entry written on Linux.
pub const DESKTOP_FILE: &str = "m2native-join.desktop";
/// Registry key of the URL protocol on Windows, under HKEY_CURRENT_USER.
pub const CLASS_KEY: &str = r"Software\Classes\m2native";

/// A parsed join link.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JoinLink {
    /// Uppercased room code.
    pub room: String,
    /// The link asked for the room to be listed in the server browser.
    pub listed: bool,
}

fn strip_prefix_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    (s.len() >= prefix.len() && s.as_bytes()[..prefix.len()].eq_ignore_ascii_case(prefix.as_bytes())).then(|| &s[prefix.len()..])
}

/// Parse `m2native://join/<ROOM>[/][?listed=1]`.
pub fn parse_link(url: &str) -> Result<JoinLink, String> {
    let bad = || format!("not an m2native join link: {url:?} (expected m2native://join/ROOM)");
    let s = url.trim();
    let rest = strip_prefix_ci(s, "m2native://").and_then(|r| strip_prefix_ci(r, "join/")).ok_or_else(bad)?;
    let (path, query) = match rest.split_once('?') {
        Some((p, q)) => (p, Some(q)),
        None => (rest, None),
    };
    let room = path.strip_suffix('/').unwrap_or(path);
    let ok = (1..=16).contains(&room.len()) && room.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    if !ok {
        return Err(bad());
    }
    let listed = match query {
        None => false,
        Some(q) if q.eq_ignore_ascii_case("listed=1") => true,
        Some(_) => return Err(bad()),
    };
    Ok(JoinLink { room: room.to_ascii_uppercase(), listed })
}

/// Put a link's room into the settings: `room`, and `listed=1` when the link asks for
/// it or the room is PUBLIC, otherwise `listed` cleared.
pub fn apply_link(cfg: &mut Config, link: &JoinLink) -> Result<(), String> {
    cfg.set("room", &link.room)?;
    cfg.set("listed", if link.listed || link.room == DEFAULT_ROOM { "1" } else { "" })
}

/// The native game program next to the launcher (`m2`, `m2.exe` on Windows), if any.
pub fn game_binary(exe_dir: &Path) -> Option<PathBuf> {
    let p = exe_dir.join(if cfg!(windows) { "m2.exe" } else { "m2" });
    fsutil::is_file(&p).then_some(p)
}

/// Handle a link with the given settings and launcher folder. `start` runs the game
/// program when there is one. Returns what happened, in words.
pub fn open_link_with(url: &str, cfg: &mut Config, exe_dir: Option<&Path>, start: &mut dyn FnMut(&Path) -> std::io::Result<()>) -> Result<String> {
    let link = parse_link(url).map_err(|e| anyhow!(e))?;
    apply_link(cfg, &link).map_err(|e| anyhow!(e))?;
    cfg.save().with_context(|| format!("saving the room to {}", cfg.path().map(|p| p.display().to_string()).unwrap_or_default()))?;
    let listed = if cfg.is_listed() { " (listed in the server browser)" } else { "" };
    match exe_dir.and_then(game_binary) {
        Some(game) => {
            start(&game).with_context(|| format!("starting {}", game.display()))?;
            Ok(format!("Room {}{listed} is set; starting {}.", link.room, game.display()))
        }
        None => Ok(format!(
            "Room {}{listed} is set in {}. Start m2native's game to join it.",
            link.room,
            cfg.path().map(|p| p.display().to_string()).unwrap_or_default()
        )),
    }
}

/// Handle a link for this process: the default settings file, the launcher's folder.
pub fn open_link(url: &str) -> Result<String> {
    let mut cfg = Config::load_default();
    let dir = fsutil::exe_dir();
    let mut start = |game: &Path| {
        let mut cmd = std::process::Command::new(game);
        if let Some(d) = game.parent() {
            cmd.current_dir(d);
        }
        cmd.spawn().map(|_| ())
    };
    open_link_with(url, &mut cfg, dir.as_deref(), &mut start)
}

/// The registry values that register the URL protocol on Windows:
/// (key under HKEY_CURRENT_USER, value name, value).
pub fn windows_entries(exe: &Path) -> Vec<(String, String, String)> {
    let cmd = format!("\"{}\" open-link \"%1\"", exe.display());
    vec![
        (CLASS_KEY.to_string(), String::new(), "URL:m2native".to_string()),
        (CLASS_KEY.to_string(), "URL Protocol".to_string(), String::new()),
        (format!(r"{CLASS_KEY}\shell\open\command"), String::new(), cmd),
    ]
}

/// One argument of a desktop entry's `Exec` line, quoted as the Desktop Entry
/// specification wants (before the general string escaping).
pub fn desktop_exec_arg(arg: &str) -> String {
    let reserved = |c: char| " \t\n\"'\\><~|&;$*?#()`".contains(c);
    let quoted = if arg.is_empty() || arg.chars().any(reserved) {
        let mut q = String::from("\"");
        for c in arg.chars() {
            if matches!(c, '"' | '`' | '$' | '\\') {
                q.push('\\');
            }
            q.push(c);
        }
        q.push('"');
        q
    } else {
        arg.to_string()
    };
    // `%` starts a field code.
    quoted.replace('%', "%%")
}

/// The desktop entry that hands `m2native:` links to `exe open-link`.
pub fn desktop_entry(exe: &Path) -> Result<String, String> {
    let path = exe.to_str().ok_or_else(|| format!("{} is not valid UTF-8; desktop entries can't name it", exe.display()))?;
    if path.chars().any(char::is_control) {
        return Err(format!("{path:?} has control characters"));
    }
    // The Exec value is unescaped as a string first (\\ -> \), then split into
    // arguments, so backslashes are doubled once more here.
    let exec = format!("{} open-link %u", desktop_exec_arg(path)).replace('\\', "\\\\");
    Ok(format!(
        "[Desktop Entry]\nType=Application\nName=m2native\nComment=Opens m2native://join/ROOM links from the server browser\n\
         Exec={exec}\nTerminal=false\nNoDisplay=true\nMimeType=x-scheme-handler/{SCHEME};\nX-m2native-Version={}\n",
        crate::VERSION
    ))
}

/// The user's data folder for desktop entries: `$XDG_DATA_HOME` (if absolute), else
/// `~/.local/share`.
pub fn data_home() -> Option<PathBuf> {
    if let Some(x) = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|p| p.is_absolute()) {
        return Some(x);
    }
    std::env::var_os("HOME").filter(|h| !h.is_empty()).map(|h| PathBuf::from(h).join(".local").join("share"))
}

/// Write the desktop entry into `<data_home>/applications`. Returns its path.
pub fn write_desktop_entry(data_home: &Path, exe: &Path) -> Result<PathBuf> {
    let text = desktop_entry(exe).map_err(|e| anyhow!(e))?;
    let dir = data_home.join("applications");
    fs::create_dir_all(&dir).with_context(|| format!("cannot create {}", dir.display()))?;
    let file = dir.join(DESKTOP_FILE);
    fsutil::write_atomic(&file, text.as_bytes()).with_context(|| format!("cannot write {}", file.display()))?;
    Ok(file)
}

/// Remove our desktop entry from `<data_home>/applications`. Returns whether there
/// was one; a file of that name that isn't ours is left alone.
pub fn remove_desktop_entry(data_home: &Path) -> Result<bool> {
    let file = data_home.join("applications").join(DESKTOP_FILE);
    let Some(text) = fsutil::read_text_capped(&file, 64 << 10) else { return Ok(false) };
    if !text.contains("X-m2native-Version=") {
        bail!("{} was not written by m2launch; leaving it alone", file.display());
    }
    fs::remove_file(&file).with_context(|| format!("cannot remove {}", file.display()))?;
    Ok(true)
}

fn launcher_path() -> Result<PathBuf> {
    let exe = std::env::current_exe().context("cannot find the m2launch program")?;
    Ok(fsutil::simplify(fs::canonicalize(&exe).unwrap_or(exe)))
}

/// Launch Services' registration tool.
#[cfg(target_os = "macos")]
const LSREGISTER: &str = "/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister";

/// The `.app` bundle a program runs from (`X.app/Contents/MacOS/prog`).
pub fn app_bundle(exe: &Path) -> Option<PathBuf> {
    let macos = exe.parent()?;
    let contents = macos.parent()?;
    let app = contents.parent()?;
    let named = |p: &Path, n: &str| p.file_name().is_some_and(|f| f == n);
    let is_app = app.extension().is_some_and(|e| e.eq_ignore_ascii_case("app"));
    (named(macos, "MacOS") && named(contents, "Contents") && is_app).then(|| app.to_path_buf())
}

/// Make the system open `m2native://` links with this `m2launch` (per user).
pub fn register_links() -> Result<String> {
    let exe = launcher_path()?;
    #[cfg(windows)]
    {
        for (key, name, value) in windows_entries(&exe) {
            crate::registry::set_user_string(&key, &name, &value).with_context(|| format!(r"cannot write HKEY_CURRENT_USER\{key}"))?;
        }
        Ok(format!("m2native:// links now open with {}", exe.display()))
    }
    #[cfg(target_os = "macos")]
    {
        // The bundle's Info.plist claims the scheme (CFBundleURLTypes), and
        // Launch Services reads it when the app is first seen; lsregister -f
        // makes it read it now. The link reaches the app as a Get URL event
        // (crate::macurl), which only the launcher window listens for.
        let Some(app) = app_bundle(&exe) else {
            bail!("on macOS, links open through m2native.app (its Info.plist claims m2native://); start m2launch from the app bundle")
        };
        let ok = std::process::Command::new(LSREGISTER).arg("-f").arg(&app).status().is_ok_and(|s| s.success());
        if !ok {
            bail!("lsregister could not register {}", app.display());
        }
        Ok(format!("m2native:// links now open with {}", app.display()))
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let home = data_home().ok_or_else(|| anyhow!("no home folder (HOME is not set)"))?;
        let file = write_desktop_entry(&home, &exe)?;
        let mut msg = format!("wrote {}", file.display());
        match fsutil::find_program("xdg-mime") {
            Some(x) => {
                let ok = std::process::Command::new(x)
                    .args(["default", DESKTOP_FILE, &format!("x-scheme-handler/{SCHEME}")])
                    .status()
                    .is_ok_and(|s| s.success());
                msg.push_str(if ok { "; xdg-mime now sends m2native:// links to it" } else { "; xdg-mime failed, links may not open yet" });
            }
            None => msg.push_str("; xdg-mime is not installed, so your desktop may not use it until it rescans"),
        }
        if let Some(u) = fsutil::find_program("update-desktop-database") {
            let _ = std::process::Command::new(u).arg(home.join("applications")).status();
        }
        Ok(msg)
    }
    #[cfg(not(any(windows, unix)))]
    {
        let _ = exe;
        bail!("registering links is not supported on this system")
    }
}

/// Where `m2native://` links go for this user, if they are registered: the command
/// (Windows) or the desktop entry (Linux).
pub fn registered() -> Option<String> {
    #[cfg(windows)]
    {
        use crate::registry::{Hive, Registry, WinRegistry};
        WinRegistry.value(Hive::CurrentUser, &format!(r"{CLASS_KEY}\shell\open\command"), "").filter(|c| !c.is_empty())
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let f = data_home()?.join("applications").join(DESKTOP_FILE);
        fsutil::read_text_capped(&f, 64 << 10).filter(|t| t.contains("X-m2native-Version=")).map(|_| f.display().to_string())
    }
    #[cfg(not(any(windows, all(unix, not(target_os = "macos")))))]
    {
        None
    }
}

/// Undo [`register_links`].
pub fn unregister_links() -> Result<String> {
    #[cfg(windows)]
    {
        use crate::registry::{Hive, Registry, WinRegistry};
        let cmd_key = format!(r"{CLASS_KEY}\shell\open\command");
        match WinRegistry.value(Hive::CurrentUser, &cmd_key, "") {
            None if WinRegistry.subkeys(Hive::CurrentUser, CLASS_KEY).is_empty()
                && WinRegistry.value(Hive::CurrentUser, CLASS_KEY, "").is_none() =>
            {
                Ok("m2native:// links were not registered".to_string())
            }
            Some(c) if !c.contains("open-link") => bail!(r"HKEY_CURRENT_USER\{CLASS_KEY} belongs to another program ({c}); leaving it alone"),
            _ => {
                crate::registry::delete_user_tree(CLASS_KEY).with_context(|| format!(r"cannot delete HKEY_CURRENT_USER\{CLASS_KEY}"))?;
                Ok("m2native:// links are no longer registered".to_string())
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        Ok("nothing to do on macOS: the app bundle claims m2native:// links while it is installed; delete m2native.app to stop that".to_string())
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let home = data_home().ok_or_else(|| anyhow!("no home folder (HOME is not set)"))?;
        if remove_desktop_entry(&home)? {
            if let Some(u) = fsutil::find_program("update-desktop-database") {
                let _ = std::process::Command::new(u).arg(home.join("applications")).status();
            }
            Ok(format!("removed {}", home.join("applications").join(DESKTOP_FILE).display()))
        } else {
            Ok("m2native:// links were not registered".to_string())
        }
    }
    #[cfg(not(any(windows, unix)))]
    {
        bail!("registering links is not supported on this system")
    }
}

#[cfg(test)]
mod bundle_tests {
    use super::app_bundle;
    use std::path::{Path, PathBuf};

    #[test]
    fn the_app_bundle_of_a_program() {
        assert_eq!(app_bundle(Path::new("/Applications/m2native.app/Contents/MacOS/m2launch")), Some(PathBuf::from("/Applications/m2native.app")));
        assert_eq!(app_bundle(Path::new("/Applications/m2native.app/Contents/Resources/m2launch")), None);
        assert_eq!(app_bundle(Path::new("/opt/m2native/Contents/MacOS/m2launch")), None);
        assert_eq!(app_bundle(Path::new("m2launch")), None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links() {
        let ok = |u: &str, room: &str, listed: bool| assert_eq!(parse_link(u), Ok(JoinLink { room: room.into(), listed }), "{u}");
        ok("m2native://join/k7qx2m", "K7QX2M", false);
        ok("m2native://join/PUBLIC/", "PUBLIC", false);
        ok("m2native://join/my_room-1?listed=1", "MY_ROOM-1", true);
        ok("m2native://join/abc/?listed=1", "ABC", true);
        ok("M2NATIVE://JOIN/abc?LISTED=1", "ABC", true);
        ok("  m2native://join/abc  ", "ABC", false);
        ok("m2native://join/0123456789abcdef", "0123456789ABCDEF", false);
        for bad in [
            "m2native://join/",
            "m2native://join//",
            "m2native://join/abc//",
            "m2native://join/0123456789abcdefg",
            "m2native://join/a b",
            "m2native://join/a%20b",
            "m2native://join/abc?listed=0",
            "m2native://join/abc?listed=1&x=2",
            "m2native://join/abc#x",
            "m2native://join/ab/cd",
            "m2native://host/abc",
            "m2online://join/abc",
            "m2native:join/abc",
            "https://join/abc",
            "",
        ] {
            assert!(parse_link(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn links_set_room_and_listed() {
        let mut c = Config::parse(b"room=OLD\nlisted=1\nname=Bob\n");
        apply_link(&mut c, &parse_link("m2native://join/friends").unwrap()).unwrap();
        assert_eq!((c.room().as_str(), c.listed()), ("FRIENDS", None));
        apply_link(&mut c, &parse_link("m2native://join/friends?listed=1").unwrap()).unwrap();
        assert_eq!(c.listed(), Some(true));
        apply_link(&mut c, &parse_link("m2native://join/public").unwrap()).unwrap();
        assert_eq!((c.room().as_str(), c.listed()), ("PUBLIC", Some(true)));
        assert_eq!(c.get("name"), Some("Bob"));
    }

    #[test]
    fn exec_quoting() {
        assert_eq!(desktop_exec_arg("/usr/bin/m2launch"), "/usr/bin/m2launch");
        assert_eq!(desktop_exec_arg("/opt/my games/m2launch"), "\"/opt/my games/m2launch\"");
        assert_eq!(desktop_exec_arg("/a/$x`y\"z"), "\"/a/\\$x\\`y\\\"z\"");
        assert_eq!(desktop_exec_arg("/a/100%"), "/a/100%%");
        assert_eq!(desktop_exec_arg(""), "\"\"");
        let e = desktop_entry(Path::new("/home/u/m2 native/m2launch")).unwrap();
        assert!(e.contains("\nExec=\"/home/u/m2 native/m2launch\" open-link %u\n"), "{e}");
        assert!(e.contains("\nMimeType=x-scheme-handler/m2native;\n") && e.contains("\nNoDisplay=true\n"));
        assert!(e.starts_with("[Desktop Entry]\n"));
        // A backslash is escaped for the quoting rules, then for the string rules.
        let e = desktop_entry(Path::new("/x/a\\b/m2launch")).unwrap();
        assert!(e.contains("Exec=\"/x/a\\\\\\\\b/m2launch\" open-link %u"), "{e}");
        assert!(desktop_entry(Path::new("/x/a\nb")).is_err());
    }

    #[test]
    fn windows_registry_entries() {
        let e = windows_entries(Path::new(r"C:\Games\m2native\m2launch.exe"));
        assert_eq!(e[0], (CLASS_KEY.to_string(), String::new(), "URL:m2native".to_string()));
        assert_eq!(e[1], (CLASS_KEY.to_string(), "URL Protocol".to_string(), String::new()));
        assert_eq!(e[2].0, r"Software\Classes\m2native\shell\open\command");
        assert!(e[2].2.ends_with(r#"m2launch.exe" open-link "%1""#) && e[2].2.starts_with('"'), "{}", e[2].2);
    }
}
