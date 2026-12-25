//! m2launch: finds the Majesty 2 install, keeps m2native's settings, updates m2native
//! and opens `m2native://join/ROOM` links.
//!
//! Usage:
//!   m2launch                                 the launcher window when started from
//!                                            Explorer, Finder or the .app; else the menu
//!                                            (status when not run in a terminal)
//!   m2launch gui                             the launcher window
//!   m2launch find                            list the Majesty 2 installs found
//!   m2launch setup [--game DIR] [--expansion N]
//!   m2launch status                          settings, install, updates
//!   m2launch config [KEY [VALUE]]            show or change a setting ("" clears it)
//!   m2launch update [--check]                install the newest m2native release
//!   m2launch register-links | unregister-links
//!   m2launch open-link URL                   join the room of an m2native:// link
//!   m2launch --version

use std::ffi::OsString;
use std::io::{BufRead, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context, Result};
use m2_launch::config::{Config, KEYS};
use m2_launch::http::HttpFetch;
use m2_launch::locate::{self, best_install, find_installs, validate, Install, SearchEnv, Source};
use m2_launch::{links, update, TARGET, VERSION, VERSION_MARK};

const USAGE: &str = "\
Usage:
  m2launch                                 the launcher window when started from
                                           Explorer, Finder or the .app; else the menu
                                           (status when not run in a terminal)
  m2launch gui                             the launcher window
  m2launch find                            list the Majesty 2 installs found
  m2launch setup [--game DIR] [--expansion N]
                                           choose the install (default: the best found)
  m2launch status                          settings, install, updates
  m2launch config [KEY [VALUE]]            show or change a setting (\"\" clears it)
  m2launch update [--check]                install the newest m2native release
  m2launch register-links                  open m2native:// links with this m2launch
  m2launch unregister-links
  m2launch open-link URL                   join the room of an m2native:// link
  m2launch --version
";

fn main() {
    // Keep the version marker in the binary: the updater looks for it in a downloaded
    // m2launch.
    std::hint::black_box(VERSION_MARK);
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    for m in update::cleanup() {
        eprintln!("[update] {m}");
    }
    let opening_link = args.first().is_some_and(|a| a == "open-link");
    let result = run(&args);
    if let Err(e) = &result {
        eprintln!("m2launch: {e:#}");
    }
    // A link opened from the browser gets a console window of its own on Windows;
    // keep it open long enough to be read.
    if result.is_err() || opening_link {
        pause_if_console_closes();
    }
    if result.is_err() {
        std::process::exit(1);
    }
}

fn run(args: &[OsString]) -> Result<()> {
    let Some(first) = args.first() else {
        if opens_window() {
            return gui();
        }
        return if std::io::stdin().is_terminal() && std::io::stdout().is_terminal() { menu() } else { status() };
    };
    let cmd = first.to_str().ok_or_else(|| anyhow!("unknown command {first:?}\n\n{USAGE}"))?;
    let rest = &args[1..];
    match cmd {
        "find" => {
            no_more(rest)?;
            find()
        }
        "gui" => {
            no_more(rest)?;
            gui()
        }
        "setup" => setup(rest),
        "status" => {
            no_more(rest)?;
            status()
        }
        "config" => config_cmd(rest),
        "update" => update_cmd(rest),
        "register-links" => {
            no_more(rest)?;
            println!("{}", links::register_links()?);
            Ok(())
        }
        "unregister-links" => {
            no_more(rest)?;
            println!("{}", links::unregister_links()?);
            Ok(())
        }
        "open-link" => {
            let url = match rest {
                [u] => u.to_str().ok_or_else(|| anyhow!("not an m2native link: {u:?}"))?,
                _ => bail!("open-link takes one m2native://join/ROOM link"),
            };
            println!("{}", links::open_link(url)?);
            Ok(())
        }
        "--version" | "-V" | "version" => {
            println!("m2launch {VERSION} ({TARGET})");
            Ok(())
        }
        "--help" | "-h" | "help" => {
            print!("{USAGE}");
            Ok(())
        }
        other => bail!("unknown command {other:?}\n\n{USAGE}"),
    }
}

fn no_more(rest: &[OsString]) -> Result<()> {
    match rest.first() {
        Some(a) => bail!("unexpected argument {a:?}\n\n{USAGE}"),
        None => Ok(()),
    }
}

fn load_config(env: &SearchEnv) -> Config {
    let cfg = Config::load_from(env);
    if let Some(e) = cfg.load_error() {
        eprintln!("warning: {e}");
    }
    cfg
}

fn path_text(p: Option<&Path>) -> String {
    p.map_or_else(|| "(no location: no home folder?)".to_string(), |p| p.display().to_string())
}

fn expansion_text(n: u8) -> String {
    if n == 0 {
        "0 (base game)".to_string()
    } else {
        n.to_string()
    }
}

// ------------------------------------------------------------------ find / setup

/// The install m2native uses: the configured one if it holds Majesty2.exe, else the
/// best one found.
fn used_install(installs: &[Install]) -> Option<&Install> {
    installs.iter().find(|i| i.sources.contains(&Source::Configured)).or_else(|| best_install(installs))
}

fn print_install(n: Option<usize>, inst: &Install, used: bool) {
    let mark = if used { "*" } else { " " };
    match n {
        Some(n) => println!("{mark}{n:>2}) {}", inst.path.display()),
        None => println!("{mark} {}", inst.path.display()),
    }
    println!("      found by: {}", inst.sources_text());
    let r = validate(&inst.path);
    println!("      {}", r.summary());
    for p in &r.problems {
        println!("      problem: {p}");
    }
}

fn find() -> Result<()> {
    let env = SearchEnv::from_process();
    let cfg = load_config(&env);
    let installs = find_installs(&env, cfg.game().as_deref());
    if installs.is_empty() {
        bail!("no Majesty 2 install found; point m2native at yours with `m2launch setup --game <folder with Majesty2.exe>`");
    }
    let used = used_install(&installs);
    for inst in &installs {
        print_install(None, inst, used == Some(inst));
    }
    println!("\n* = the install m2native uses");
    Ok(())
}

fn setup(rest: &[OsString]) -> Result<()> {
    let mut game: Option<PathBuf> = None;
    let mut expansion: Option<u8> = None;
    let mut it = rest.iter();
    while let Some(a) = it.next() {
        match a.to_str() {
            Some("--game") => game = Some(PathBuf::from(it.next().context("--game needs a folder")?)),
            Some("--expansion") => {
                let v = it.next().and_then(|v| v.to_str()).context("--expansion needs 0, 1, 2 or 3")?;
                expansion = Some(v.parse::<u8>().ok().filter(|n| *n <= 3).context("--expansion is 0 (base game), 1, 2 or 3")?);
            }
            _ => bail!("unexpected argument {a:?}\n\n{USAGE}"),
        }
    }
    let env = SearchEnv::from_process();
    let mut cfg = load_config(&env);
    let game = match game {
        Some(g) => std::path::absolute(&g).unwrap_or(g),
        None => match cfg.game().filter(|g| locate::find_exe(g).is_some()) {
            Some(g) => g,
            None => {
                let found = find_installs(&env, None);
                best_install(&found).map(|i| i.path.clone()).ok_or_else(|| {
                    anyhow!("no Majesty 2 install found; run `m2launch setup --game <folder with Majesty2.exe>`")
                })?
            }
        },
    };
    let report = validate(&game);
    if report.exe.is_none() {
        bail!("no {} in {}", locate::EXE, game.display());
    }
    for p in &report.problems {
        eprintln!("warning: {p}");
    }
    let text = game.to_str().ok_or_else(|| anyhow!("{} is not valid UTF-8, which m2native.ini can't store", game.display()))?;
    cfg.set("game", text).map_err(|e| anyhow!(e))?;
    if let Some(n) = expansion {
        if n > 0 && !report.expansions.contains(&n) {
            bail!("expansion {n} is not installed in {}", game.display());
        }
        cfg.set("expansion", &n.to_string()).map_err(|e| anyhow!(e))?;
    }
    cfg.save().with_context(|| format!("cannot save {}", path_text(cfg.path())))?;
    println!("game = {}", game.display());
    println!("      {}", report.summary());
    println!("expansion = {}", expansion_text(cfg.expansion()));
    println!("saved in {}", path_text(cfg.path()));
    Ok(())
}

// ------------------------------------------------------------------ status

fn status() -> Result<()> {
    let env = SearchEnv::from_process();
    let cfg = load_config(&env);
    println!("m2launch {VERSION} ({TARGET})");
    let state = if cfg.load_error().is_some() {
        " (unreadable)"
    } else if cfg.exists() {
        ""
    } else {
        " (not written yet)"
    };
    println!("settings: {}{state}", path_text(cfg.path()));
    match cfg.game() {
        Some(g) => {
            let r = validate(&g);
            println!("game: {} (configured)", g.display());
            println!("      {}", r.summary());
            for p in &r.problems {
                println!("      problem: {p}");
            }
            if r.exe.is_none() {
                print_found(&env);
            }
        }
        None => {
            println!("game: not configured (`m2launch setup` chooses one)");
            print_found(&env);
        }
    }
    println!("expansion: {}", expansion_text(cfg.expansion()));
    println!("room: {}{}", cfg.room(), if cfg.is_listed() { " (listed in the server browser)" } else { "" });
    println!("name: {}", cfg.name());
    println!("relay: {}", cfg.relay().unwrap_or_else(|| "(none)".to_string()));
    let brokers = cfg.brokers();
    println!("brokers: {}", if brokers.is_empty() { "(built-in list)".to_string() } else { brokers.join(", ") });
    println!(
        "updates: {}",
        match (cfg.update(), cfg.prerelease()) {
            (false, _) => "manual (update=0)",
            (true, true) => "automatic, pre-releases included",
            (true, false) => "automatic, full releases only",
        }
    );
    match update::install_dir() {
        Some(dir) => {
            match update::installed_version(&dir, TARGET) {
                Some(v) => println!("this copy: release install of m2native {v} in {}", dir.display()),
                None => println!("this copy: not a release install (no {} for {TARGET}); it is never updated", update::MANIFEST),
            }
            if let Some(s) = update::read_status(&dir) {
                println!("last update: {s}");
            }
        }
        None => println!("this copy: unknown folder"),
    }
    match links::registered() {
        Some(r) => println!("links: m2native:// links open with {r}"),
        None => println!("links: not registered (`m2launch register-links`)"),
    }
    Ok(())
}

fn print_found(env: &SearchEnv) {
    let installs = find_installs(env, None);
    match best_install(&installs) {
        Some(b) => {
            println!("found: {} ({}), used when none is configured", b.path.display(), b.sources_text());
            println!("      {}", validate(&b.path).summary());
            if installs.len() > 1 {
                println!("      ({} installs found; `m2launch find` lists them)", installs.len());
            }
        }
        None => println!("found: no Majesty 2 install (`m2launch setup --game DIR`)"),
    }
}

// ------------------------------------------------------------------ config

/// What a key means to m2native right now (defaults applied).
fn effective(cfg: &Config, key: &str) -> Option<String> {
    let b = |v: bool| if v { "1" } else { "0" }.to_string();
    Some(match key {
        "game" => cfg.game().map(|g| g.display().to_string()).unwrap_or_default(),
        "expansion" => cfg.expansion().to_string(),
        "room" => cfg.room(),
        "name" => cfg.name(),
        "relay" => cfg.relay().unwrap_or_default(),
        "brokers" => cfg.brokers().join(","),
        "listed" => b(cfg.is_listed()),
        "update" => b(cfg.update()),
        "prerelease" => b(cfg.prerelease()),
        "verbose" => b(cfg.verbose()),
        _ => return cfg.get(key).map(str::to_string),
    })
}

fn config_cmd(rest: &[OsString]) -> Result<()> {
    let text: Vec<&str> = rest.iter().map(|a| a.to_str().ok_or_else(|| anyhow!("{a:?} is not valid UTF-8"))).collect::<Result<_>>()?;
    let env = SearchEnv::from_process();
    let mut cfg = load_config(&env);
    match text.as_slice() {
        [] => {
            println!("# {}{}", path_text(cfg.path()), if cfg.exists() { "" } else { " (not written yet)" });
            for (k, v) in cfg.entries() {
                println!("{k}={v}");
            }
            println!("\nKeys:");
            for (k, what) in KEYS {
                println!("  {k:<11} {what} (now: {})", effective(&cfg, k).unwrap_or_default());
            }
            Ok(())
        }
        [key] => {
            let k = key.trim().to_ascii_lowercase();
            match effective(&cfg, &k) {
                Some(v) => {
                    println!("{v}");
                    Ok(())
                }
                None => bail!("{k} is not set"),
            }
        }
        [key, value] => {
            let k = key.trim().to_ascii_lowercase();
            if !KEYS.iter().any(|(n, _)| *n == k) {
                eprintln!("note: {k} is not a key m2native knows; storing it anyway");
            }
            let stored = cfg.set_checked(&k, value).map_err(|e| anyhow!(e))?;
            cfg.save().with_context(|| format!("cannot save {}", path_text(cfg.path())))?;
            println!("{k}={stored}");
            Ok(())
        }
        _ => bail!("config takes at most a key and a value\n\n{USAGE}"),
    }
}

// ------------------------------------------------------------------ update

fn update_cmd(rest: &[OsString]) -> Result<()> {
    let check_only = match rest.iter().map(|a| a.to_str()).collect::<Vec<_>>().as_slice() {
        [] => false,
        [Some("--check")] => true,
        _ => bail!("update takes only --check\n\n{USAGE}"),
    };
    let env = SearchEnv::from_process();
    let cfg = load_config(&env);
    update_now(&cfg, check_only)
}

fn update_now(cfg: &Config, check_only: bool) -> Result<()> {
    let dir = update::install_dir().context("cannot find the folder of m2launch")?;
    let current = update::current_version(Some(&dir), TARGET);
    println!("m2native {current} ({TARGET}); asking GitHub for releases...");
    let sel = update::check_with(&HttpFetch, &current, cfg.prerelease(), TARGET)?;
    if cfg.verbose() {
        for n in &sel.notes {
            println!("  {n}");
        }
    }
    let Some(rel) = sel.release else {
        println!("m2native {current} is up to date.");
        return Ok(());
    };
    let kind = if rel.prerelease { "pre-release" } else { "release" };
    let page = rel.page.as_deref().map(|p| format!(", {p}")).unwrap_or_default();
    println!("m2native {} is available ({kind} {}{page}).", rel.version, rel.tag);
    if check_only {
        return Ok(());
    }
    if update::installed_version(&dir, TARGET).is_none() {
        bail!(
            "{} is not a release install of m2native (no {} for {TARGET}); leaving it alone. Download {} from the release page instead.",
            dir.display(),
            update::MANIFEST,
            rel.asset
        );
    }
    println!("downloading {}...", rel.asset);
    match update::apply(&HttpFetch, &rel, &dir) {
        Ok(v) => {
            update::write_status(&dir, &format!("updated m2native {current} to {v}"));
            println!("m2native {v} is installed in {}; start m2launch again to use it.", dir.display());
            Ok(())
        }
        Err(e) => {
            update::write_status(&dir, &format!("update to {} failed: {e:#}", rel.tag));
            Err(e)
        }
    }
}

/// Don't leave while the background updater is swapping files.
fn wait_for_update() {
    if !update::busy() {
        return;
    }
    println!("finishing the update...");
    let start = Instant::now();
    while update::busy() && start.elapsed() < Duration::from_secs(300) {
        std::thread::sleep(Duration::from_millis(100));
    }
}

// ------------------------------------------------------------------ menu

/// A line from stdin, trimmed; None at end of input.
fn prompt(text: &str) -> Result<Option<String>> {
    print!("{text}");
    std::io::stdout().flush()?;
    let mut line = String::new();
    if std::io::stdin().lock().read_line(&mut line)? == 0 {
        println!();
        return Ok(None);
    }
    Ok(Some(line.trim().to_string()))
}

fn menu() -> Result<()> {
    let env = SearchEnv::from_process();
    let mut cfg = load_config(&env);
    let _updater = update::start_background(&cfg);
    println!("m2launch {VERSION} ({TARGET})");
    println!("settings: {}", path_text(cfg.path()));
    let mut installs = find_installs(&env, cfg.game().as_deref());
    loop {
        println!();
        match cfg.game() {
            Some(g) => println!("Majesty 2: {} ({})", g.display(), validate(&g).summary()),
            None => match used_install(&installs) {
                Some(i) => println!("Majesty 2: {} (found, not chosen yet)", i.path.display()),
                None => println!("Majesty 2: not found"),
            },
        }
        if installs.len() > 1 {
            println!("{} installs found (1 lists them)", installs.len());
        }
        println!("\n1) Choose the Majesty 2 install\n2) Check for updates\n3) Quit");
        let Some(choice) = prompt("> ")? else { break };
        match choice.as_str() {
            "1" => {
                if let Err(e) = choose_install(&mut cfg, &installs) {
                    println!("{e:#}");
                }
                installs = find_installs(&env, cfg.game().as_deref());
            }
            "2" => {
                if let Err(e) = update_now(&cfg, false) {
                    println!("{e:#}");
                }
            }
            "3" | "q" | "Q" | "quit" | "exit" => break,
            "" => {}
            _ => println!("Type 1, 2 or 3."),
        }
    }
    wait_for_update();
    Ok(())
}

fn choose_install(cfg: &mut Config, installs: &[Install]) -> Result<()> {
    let used = used_install(installs);
    for (n, inst) in installs.iter().enumerate() {
        print_install(Some(n + 1), inst, used == Some(inst));
    }
    let hint = if installs.is_empty() { "No install found. Folder with Majesty2.exe" } else { "Number, or a folder with Majesty2.exe" };
    let Some(answer) = prompt(&format!("{hint} (Enter = keep): "))? else { return Ok(()) };
    if answer.is_empty() {
        return Ok(());
    }
    let game = match answer.parse::<usize>() {
        Ok(n) if (1..=installs.len()).contains(&n) => installs[n - 1].path.clone(),
        Ok(_) if !Path::new(&answer).exists() => bail!("no such choice"),
        _ => {
            let p = PathBuf::from(answer.trim_matches('"'));
            std::path::absolute(&p).unwrap_or(p)
        }
    };
    let report = validate(&game);
    if report.exe.is_none() {
        bail!("no {} in {}", locate::EXE, game.display());
    }
    for p in &report.problems {
        println!("warning: {p}");
    }
    let text = game.to_str().ok_or_else(|| anyhow!("{} is not valid UTF-8, which m2native.ini can't store", game.display()))?;
    cfg.set("game", text).map_err(|e| anyhow!(e))?;
    if !report.expansions.is_empty() {
        let list: Vec<String> = report.expansions.iter().map(|n| n.to_string()).collect();
        let q = format!("Expansion to play: 0 = base game, {} (Enter = {}): ", list.join(", "), cfg.expansion());
        if let Some(a) = prompt(&q)?.filter(|a| !a.is_empty()) {
            match a.parse::<u8>() {
                Ok(0) => cfg.set("expansion", "0").map_err(|e| anyhow!(e))?,
                Ok(n) if report.expansions.contains(&n) => cfg.set("expansion", &n.to_string()).map_err(|e| anyhow!(e))?,
                _ => println!("not an installed expansion; keeping {}", cfg.expansion()),
            }
        }
    }
    cfg.save().with_context(|| format!("cannot save {}", path_text(cfg.path())))?;
    println!("Saved: game = {}, expansion = {}", game.display(), expansion_text(cfg.expansion()));
    Ok(())
}

// ------------------------------------------------------------------ window

/// Started without arguments from a desktop rather than a shell: by
/// double-click on Windows (the console is this program's alone), or as the
/// executable of an `.app` bundle on macOS.
fn opens_window() -> bool {
    if !cfg!(feature = "gui") {
        return false;
    }
    let in_app = std::env::current_exe().is_ok_and(|e| e.to_string_lossy().contains(".app/Contents/MacOS/"));
    console_closes_on_exit() || (cfg!(target_os = "macos") && in_app)
}

#[cfg(feature = "gui")]
fn gui() -> Result<()> {
    hide_console();
    let r = m2_launch::gui::run();
    wait_for_update();
    r
}

#[cfg(not(feature = "gui"))]
fn gui() -> Result<()> {
    bail!("this m2launch was built without the launcher window (feature `gui`)")
}

/// The console window Explorer opened for this program goes away when the
/// launcher window opens.
#[cfg(all(windows, feature = "gui"))]
fn hide_console() {
    if console_closes_on_exit() {
        #[link(name = "kernel32")]
        extern "system" {
            fn FreeConsole() -> i32;
        }
        // SAFETY: no arguments; the process just stops using its console.
        unsafe { FreeConsole() };
    }
}

#[cfg(all(not(windows), feature = "gui"))]
fn hide_console() {}

// ------------------------------------------------------------------ console

/// True when this program is the only one on its console, so the window closes when
/// it exits (started from Explorer or by a browser link on Windows).
#[cfg(windows)]
fn console_closes_on_exit() -> bool {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetConsoleProcessList(list: *mut u32, count: u32) -> u32;
    }
    let mut ids = [0u32; 4];
    // SAFETY: the buffer and its length match.
    let n = unsafe { GetConsoleProcessList(ids.as_mut_ptr(), ids.len() as u32) };
    n == 1
}

#[cfg(not(windows))]
fn console_closes_on_exit() -> bool {
    false
}

fn pause_if_console_closes() {
    if console_closes_on_exit() && std::io::stdin().is_terminal() {
        print!("Press Enter to close this window. ");
        let _ = std::io::stdout().flush();
        let _ = std::io::stdin().read_line(&mut String::new());
    }
}
