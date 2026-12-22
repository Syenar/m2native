//! Finding installs over fake Steam, GOG, Heroic, uninstall-entry and wine-style trees.
//! Every search runs on a made-up environment (`SearchEnv`), never the real one.

mod common;

use std::path::{Path, PathBuf, MAIN_SEPARATOR};
use std::time::{Duration, Instant};

use common::*;
use m2_launch::locate::{self, best_install, find_installs, validate, BottleKind, Install, Os, SearchEnv, Source};
use m2_launch::registry::{Hive, MemRegistry};

/// Make `<t>/<rel>/Majesty2.exe` (named `exe`); returns the canonical install folder.
fn game_as(t: &TempDir, rel: &str, exe: &str) -> PathBuf {
    t.file(&format!("{rel}/{exe}"), b"MZ not really the game");
    canon(&t.join(rel))
}

fn game(t: &TempDir, rel: &str) -> PathBuf {
    game_as(t, rel, "Majesty2.exe")
}

fn find<'a>(found: &'a [Install], path: &Path) -> &'a Install {
    found.iter().find(|i| i.path == path).unwrap_or_else(|| {
        panic!("{} not found; found: {:#?}", path.display(), found.iter().map(|i| &i.path).collect::<Vec<_>>())
    })
}

fn bottle(kind: BottleKind, prefix: &Path) -> Source {
    Source::Bottle { kind, prefix: prefix.to_path_buf() }
}

#[test]
fn windows_steam_gog_uninstall_usual_and_current_folder() {
    let t = TempDir::new("win-find");
    let steam = t.dir("Steam");
    let lib2 = t.dir("Lib2");
    t.file(
        "Steam/steamapps/libraryfolders.vdf",
        format!(
            "\"libraryfolders\"\n{{\n\t\"0\"\n\t{{\n\t\t\"path\"\t\t\"{}\"\n\t}}\n\t\"1\"\n\t{{\n\t\t\"path\"\t\t\"{}\"\n\t\t\"apps\" {{ \"73020\" \"1234\" }}\n\t}}\n}}\n",
            vdf_str(&steam),
            vdf_str(&lib2)
        ),
    );
    t.file("Lib2/steamapps/appmanifest_73020.acf", "\"AppState\"\n{\n\t\"appid\"\t\"73020\"\n\t\"installdir\"\t\"Majesty 2 Collection\"\n}\n");
    let collection = game(&t, "Lib2/steamapps/common/Majesty 2 Collection");
    let by_name = game(&t, "Steam/steamapps/common/Majesty 2");
    // A manifest whose installdir leaves steamapps/common is ignored.
    t.file("Steam/steamapps/appmanifest_25990.acf", "\"AppState\" { \"installdir\" \"..\\\\..\\\\..\\\\Escape\" }");
    let escape = game(&t, "Escape");
    let gog = game(&t, "GOG Games/Majesty 2");
    let retail = game(&t, "Retail/Majesty 2");
    let usual = game(&t, "PF86/Paradox Interactive/Majesty 2");
    let based = game(&t, "Games/Majesty 2 Collection");
    let cwd_game = game(&t, "Work/M2");
    t.dir("Work/M2/sub/deeper");

    let mut reg = MemRegistry::new();
    reg.set(Hive::CurrentUser, r"Software\Valve\Steam", "SteamPath", &t.join("Steam").display().to_string().replace('\\', "/"));
    let gog_key = r"SOFTWARE\WOW6432Node\GOG.com\Games\1207658862";
    reg.set(Hive::LocalMachine, gog_key, "gameName", "Majesty 2 Collection")
        .set(Hive::LocalMachine, gog_key, "path", &t.join("GOG Games/Majesty 2").display().to_string())
        .set(Hive::LocalMachine, gog_key, "exe", &format!("{}{MAIN_SEPARATOR}Majesty2.exe", t.join("GOG Games/Majesty 2").display()));
    // Another GOG game pointing at an install is not a GOG source for it.
    reg.set(Hive::LocalMachine, r"SOFTWARE\WOW6432Node\GOG.com\Games\1", "gameName", "Majesty Gold HD")
        .set(Hive::LocalMachine, r"SOFTWARE\WOW6432Node\GOG.com\Games\1", "path", &collection.display().to_string());
    let un = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\{0B3E8F55-0000-4D6B-9A1F-000000000002}";
    reg.set(Hive::LocalMachine, un, "DisplayName", "Majesty 2 - The Fantasy Kingdom Sim")
        .set(Hive::LocalMachine, un, "InstallLocation", &format!("\"{}{MAIN_SEPARATOR}\"", t.join("Retail/Majesty 2").display()));
    // An entry with only an icon path.
    let icon = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Majesty2";
    reg.set(Hive::CurrentUser, icon, "DisplayName", "MAJESTY 2")
        .set(Hive::CurrentUser, icon, "DisplayIcon", &format!("\"{}{MAIN_SEPARATOR}Majesty2.exe\",0", t.join("Steam/steamapps/common/Majesty 2").display()));

    let mut env = SearchEnv::new(Os::Windows);
    env.registry = Box::new(reg);
    env.set_var("ProgramFiles(x86)", t.join("PF86").into_os_string());
    env.game_bases = vec![t.join("Games"), t.join("Missing")];
    env.cwd = Some(t.join("Work/M2/sub/deeper"));
    env.steam_dirs = vec![t.join("Steam"), t.join("NoSteamHere")];

    let found = find_installs(&env, None);
    let order: Vec<&Path> = found.iter().map(|i| i.path.as_path()).collect();
    assert_eq!(order, [&by_name, &collection, &gog, &retail, &usual, &based, &cwd_game].map(PathBuf::as_path), "{found:#?}");
    assert_eq!(find(&found, &by_name).sources, [Source::Steam { app_id: None }, Source::Uninstall]);
    assert_eq!(find(&found, &collection).sources, [Source::Steam { app_id: Some(73020) }]);
    assert_eq!(find(&found, &gog).sources, [Source::Gog]);
    assert_eq!(find(&found, &retail).sources, [Source::Uninstall]);
    assert_eq!(find(&found, &usual).sources, [Source::UsualFolder]);
    assert_eq!(find(&found, &based).sources, [Source::UsualFolder]);
    assert_eq!(find(&found, &cwd_game).sources, [Source::CurrentDir]);
    assert!(!found.iter().any(|i| i.path == escape));
    assert!(found.iter().all(|i| !i.exe_case_differs()));

    // The configured folder comes first and keeps its other sources.
    let found = find_installs(&env, Some(&t.join("Lib2/steamapps/common/Majesty 2 Collection")));
    assert_eq!(found[0].path, collection);
    assert_eq!(found[0].sources, [Source::Configured, Source::Steam { app_id: Some(73020) }]);
    assert_eq!(found.len(), 7);
    // A configured folder without the game is not an install.
    assert_eq!(find_installs(&env, Some(&t.join("Work"))).len(), 7);
}

#[test]
fn linux_steam_proton_wine_heroic_lutris_bottles() {
    let t = TempDir::new("linux-find");
    let home = t.dir("home");
    // Old libraryfolders format, a differently cased steamapps and executable.
    t.file(
        "home/.local/share/Steam/steamapps/libraryfolders.vdf",
        format!("\"LibraryFolders\"\n{{\n\t\"TimeNextStatsReport\"\t\"1\"\n\t\"ContentStatsID\"\t\"-1\"\n\t\"1\"\t\"{}\"\n}}\n", vdf_str(&t.join("ExtLib"))),
    );
    t.file("ExtLib/SteamApps/appmanifest_73020.acf", "\"AppState\" { \"installdir\" \"Majesty 2 Collection\" }");
    let ext = game_as(&t, "ExtLib/SteamApps/common/Majesty 2 Collection", "majesty2.EXE");
    // A second Steam root listing the same library again.
    t.file("home/.steam/root/steamapps/libraryfolders.vdf", format!("\"libraryfolders\" {{ \"0\" {{ \"path\" \"{}\" }} }}", vdf_str(&t.join("ExtLib"))));
    let proton_pfx = t.join("home/.local/share/Steam/steamapps/compatdata/2147483649/pfx");
    let proton = game(&t, "home/.local/share/Steam/steamapps/compatdata/2147483649/pfx/drive_c/GOG Games/Majesty 2");
    let winepfx = t.dir("wp");
    let wine = game(&t, "wp/drive_c/Program Files (x86)/Majesty 2");
    // Steam installed inside ~/.wine, with a library the prefix can't map.
    t.file("home/.wine/drive_c/Program Files (x86)/Steam/steamapps/libraryfolders.vdf", "\"libraryfolders\" { \"1\" { \"path\" \"E:\\\\Steam\" } }");
    let wine_steam = game(&t, "home/.wine/drive_c/Program Files (x86)/Steam/steamapps/common/Majesty 2");
    t.file(
        "home/.config/heroic/gog_store/installed.json",
        serde_json::json!({ "installed": [{ "platform": "windows", "install_path": t.join("HeroicGames/Majesty 2").display().to_string(), "title": "Majesty 2" }] })
            .to_string(),
    );
    let heroic = game(&t, "HeroicGames/Majesty 2");
    let lutris_pfx = t.join("home/Games/majesty-2");
    let lutris = game(&t, "home/Games/majesty-2/drive_c/Games/Majesty 2");
    let bottles_pfx = t.join("home/.local/share/bottles/bottles/Majesty");
    let bottles = game(&t, "home/.local/share/bottles/bottles/Majesty/drive_c/Program Files/Majesty 2 Collection");
    let usual = game(&t, "home/GOG Games/Majesty 2");
    t.dir("home/GOG Games/Majesty 2/m2native");
    // A folder named like the executable is not one.
    t.dir("home/Games/Majesty 2 Collection/Majesty2.exe");

    let mut env = SearchEnv::new(Os::Linux);
    env.home = Some(home.clone());
    env.set_var("WINEPREFIX", winepfx.clone().into_os_string());
    env.exe_dir = Some(t.join("home/GOG Games/Majesty 2/m2native"));
    let found = find_installs(&env, None);

    let e = find(&found, &ext);
    assert_eq!(e.sources, [Source::Steam { app_id: Some(73020) }]);
    assert!(e.exe_case_differs());
    assert_eq!(e.exe.file_name().unwrap(), "majesty2.EXE");
    assert_eq!(find(&found, &proton).sources, [bottle(BottleKind::Proton, &proton_pfx)]);
    assert_eq!(find(&found, &wine).sources, [bottle(BottleKind::Wine, &winepfx)]);
    assert_eq!(find(&found, &wine_steam).sources, [Source::Steam { app_id: None }, bottle(BottleKind::Wine, &home.join(".wine"))]);
    assert_eq!(find(&found, &heroic).sources, [Source::Heroic]);
    assert_eq!(find(&found, &lutris).sources, [bottle(BottleKind::Lutris, &lutris_pfx)]);
    assert_eq!(find(&found, &bottles).sources, [bottle(BottleKind::Bottles, &bottles_pfx)]);
    assert_eq!(find(&found, &usual).sources, [Source::UsualFolder, Source::ExeDir]);
    assert_eq!(found.len(), 8, "{found:#?}");
    // Steam first, then Heroic, then prefixes, then the usual folders.
    assert_eq!(found[0].path, ext);
    assert_eq!(found.last().unwrap().path, usual);
}

#[test]
fn macos_steam_crossover_and_whisky() {
    let t = TempDir::new("mac-find");
    let home = t.dir("home");
    let steam = game(&t, "home/Library/Application Support/Steam/steamapps/common/Majesty 2 Collection");
    let cx = t.join("home/Library/Application Support/CrossOver/Bottles/Steam");
    t.file(
        "home/Library/Application Support/CrossOver/Bottles/Steam/drive_c/Program Files (x86)/Steam/steamapps/appmanifest_25990.acf",
        "\"AppState\" { \"installdir\" \"Majesty 2\" }",
    );
    let cx_game = game(&t, "home/Library/Application Support/CrossOver/Bottles/Steam/drive_c/Program Files (x86)/Steam/steamapps/common/Majesty 2");
    let wh = t.join("home/Library/Containers/com.isaacmarovitz.Whisky/Bottles/1F2E3D4C");
    let wh_game = game(&t, "home/Library/Containers/com.isaacmarovitz.Whisky/Bottles/1F2E3D4C/drive_c/GOG Games/Majesty 2");
    let mut env = SearchEnv::new(Os::MacOs);
    env.home = Some(home);
    let found = find_installs(&env, None);
    assert_eq!(find(&found, &steam).sources, [Source::Steam { app_id: None }]);
    assert_eq!(find(&found, &cx_game).sources, [Source::Steam { app_id: Some(25990) }, bottle(BottleKind::CrossOver, &cx)]);
    assert_eq!(find(&found, &wh_game).sources, [bottle(BottleKind::Whisky, &wh)]);
    assert_eq!(found.len(), 3);
}

#[test]
fn nothing_found_in_an_empty_environment() {
    for os in [Os::Windows, Os::MacOs, Os::Linux] {
        assert!(find_installs(&SearchEnv::new(os), None).is_empty());
    }
    let t = TempDir::new("empty-home");
    let mut env = SearchEnv::new(Os::Linux);
    env.home = Some(t.path().to_path_buf());
    env.cwd = Some(t.path().to_path_buf());
    assert!(find_installs(&env, None).is_empty());
}

#[test]
fn hostile_steam_files_are_bounded() {
    let t = TempDir::new("hostile");
    let home = t.dir("home");
    // Thousands of libraries, most missing, 300 real but empty; nested garbage; a
    // library list pointing back at itself.
    let mut vdf = String::from("\"libraryfolders\" {\n");
    for i in 0..3000 {
        let p = if i < 300 { t.dir(&format!("libs/{i}")) } else { t.join(&format!("missing/{i}")) };
        vdf.push_str(&format!("\"{i}\" {{ \"path\" \"{}\" }}\n", vdf_str(&p)));
    }
    vdf.push_str(&"\"x\" {".repeat(500));
    let root = t.join("home/.local/share/Steam");
    vdf.push_str(&format!("\"9999\" \"{}\"", vdf_str(&root)));
    t.file("home/.local/share/Steam/steamapps/libraryfolders.vdf", &vdf);
    // An oversized manifest is not read.
    t.file("home/.local/share/Steam/steamapps/appmanifest_73020.acf", format!("\"AppState\" {{ \"installdir\" \"Majesty 2\" {} }}", " ".repeat(17 << 20)));
    let g = game(&t, "home/.local/share/Steam/steamapps/common/Majesty 2");
    let mut env = SearchEnv::new(Os::Linux);
    env.home = Some(home);
    let start = Instant::now();
    let found = find_installs(&env, None);
    assert!(start.elapsed() < Duration::from_secs(60));
    // Found by folder name only: the manifest was too large to read.
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].path, g);
    assert_eq!(found[0].sources, [Source::Steam { app_id: None }]);
}

#[cfg(unix)]
#[test]
fn symlink_loops_and_odd_names_are_harmless() {
    use std::ffi::OsStr;
    use std::fs;
    use std::os::unix::ffi::OsStrExt;
    let t = TempDir::new("loops");
    let home = t.dir("home");
    let common = t.dir("home/.local/share/Steam/steamapps/common");
    std::os::unix::fs::symlink(&common, common.join("Majesty loop")).unwrap();
    // ~/.steam/steam is normally a link to the real Steam folder.
    t.dir("home/.steam");
    std::os::unix::fs::symlink(t.join("home/.local/share/Steam"), t.join("home/.steam/steam")).unwrap();
    // A name that isn't UTF-8 where the file system allows one (macOS doesn't).
    let odd = common.join(OsStr::from_bytes(b"Majesty 2 \xff"));
    let odd = if fs::create_dir_all(&odd).is_ok() {
        odd
    } else {
        let o = common.join("Majesty 2 \u{1F451}\n");
        fs::create_dir_all(&o).unwrap();
        o
    };
    fs::write(odd.join("Majesty2.exe"), b"MZ").unwrap();
    // A prefix whose drive_c links back to itself.
    let pfx = t.dir("home/Games/loopy");
    std::os::unix::fs::symlink(&pfx, pfx.join("drive_c")).unwrap();
    let mut env = SearchEnv::new(Os::Linux);
    env.home = Some(home);
    let found = find_installs(&env, None);
    assert_eq!(found.len(), 1, "{found:#?}");
    assert_eq!(found[0].path, canon(&odd));
}

#[test]
fn best_install_prefers_steam_then_the_first() {
    let t = TempDir::new("best");
    let a = game(&t, "a");
    let b = game(&t, "b");
    let inst = |p: &Path, s: Source| Install { path: p.to_path_buf(), exe: p.join("Majesty2.exe"), sources: vec![s] };
    let list = [inst(&a, Source::Gog), inst(&b, Source::Steam { app_id: None })];
    assert_eq!(best_install(&list).unwrap().path, b);
    let list = [inst(&a, Source::Gog), inst(&b, Source::UsualFolder)];
    assert_eq!(best_install(&list).unwrap().path, a);
    assert!(best_install(&[]).is_none());
}

#[test]
fn validate_reports_what_is_there_and_what_is_wrong() {
    let t = TempDir::new("validate");
    let ci = case_insensitive_fs(t.path());
    t.file("g/Majesty2.exe", b"MZ fake");
    t.file("g/resource/resource.pak", b"PK");
    t.file("g/resource.expansion_1/resource.expansion_1.pak", b"PK");
    t.dir("g/resource.expansion_2");
    t.file("g/resource.expansion_3/resource.expansion_3.pak", b"PK");
    let r = validate(&t.join("g"));
    assert!(r.exe.is_some() && r.resource_pak.is_some());
    assert_eq!(r.expansions, [1, 3]);
    assert!(!r.keys_ok(), "a fake executable has no key table");
    assert!(r.problems.iter().any(|p| p.contains("pak keys")), "{:?}", r.problems);
    assert!(r.problems.iter().any(|p| p.contains("expansion 2")), "{:?}", r.problems);
    assert_eq!(r.problems.len(), 2, "{:?}", r.problems);
    assert!(r.summary().contains("expansions 1, 3"));

    // Spelled differently: found either way; a problem only where case matters.
    t.file("h/MAJESTY2.EXE", b"MZ");
    t.file("h/RESOURCE/Resource.PAK", b"PK");
    let r = validate(&t.join("h"));
    assert!(r.exe.is_some() && r.resource_pak.is_some());
    let spelled = r.problems.iter().filter(|p| p.contains("spelled")).count();
    assert_eq!(spelled, if ci { 0 } else { 3 }, "{:?}", r.problems);

    let r = validate(&t.join("empty"));
    assert!(!r.ok() && r.problems[0].contains("not a folder"));
    t.dir("nothing");
    let r = validate(&t.join("nothing"));
    assert!(r.exe.is_none() && r.resource_pak.is_none() && r.expansions.is_empty());
    assert!(r.problems.iter().any(|p| p.contains(locate::EXE)));
}

#[test]
fn default_install_uses_the_configured_folder_if_it_is_one() {
    let t = TempDir::new("default-install");
    let steam = game(&t, "home/.local/share/Steam/steamapps/common/Majesty 2 Collection");
    let mine = game(&t, "mine");
    let mut env = SearchEnv::new(Os::Linux);
    env.home = Some(t.join("home"));
    let cfg = m2_launch::Config::parse(format!("game={}\n", t.join("mine").display()).as_bytes());
    assert_eq!(m2_launch::config::default_install_with(&env, &cfg).map(|p| canon(&p)), Some(mine));
    let cfg = m2_launch::Config::parse(format!("game={}\n", t.join("nope").display()).as_bytes());
    assert_eq!(m2_launch::config::default_install_with(&env, &cfg), Some(steam));
    let cfg = m2_launch::Config::parse(b"");
    assert!(m2_launch::config::default_install_with(&SearchEnv::new(Os::Linux), &cfg).is_none());
}

/// Set `M2NATIVE_TEST_GAME` to a real Majesty 2 Collection Steam install to run this.
#[test]
#[ignore]
fn real_install() {
    let Some(game) = std::env::var_os("M2NATIVE_TEST_GAME").map(PathBuf::from) else {
        eprintln!("M2NATIVE_TEST_GAME is not set; skipping");
        return;
    };
    let r = validate(&game);
    assert!(r.ok(), "{:?}", r.problems);
    assert!(r.keys_ok());
    eprintln!("{}", r.summary());
    // Find it through its Steam library only (no registry, no real home).
    let lib = game.parent().and_then(Path::parent).and_then(Path::parent).unwrap().to_path_buf();
    let mut env = SearchEnv::new(Os::host());
    env.steam_dirs = vec![lib];
    let found = find_installs(&env, None);
    let i = find(&found, &canon(&game));
    assert!(i.sources.contains(&Source::Steam { app_id: Some(73020) }), "{:?}", i.sources);
    assert_eq!(best_install(&found).unwrap().path, canon(&game));
}
