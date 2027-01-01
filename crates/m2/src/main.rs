//! m2: Majesty 2 played on m2native, from the player's own install.
//!
//! The main menu (the game's interface over the menu movie, with its music
//! and button sounds); Single Mission lists the missions of the install,
//! Campaign opens the campaigns and their maps, Load lists the saves (or
//! `--map` goes straight in). A mission is the map as m2-render draws it,
//! the HUD, and the world tick (m2-sim movement and clock, m2-game
//! behaviour, tasks, spawning and economy) moving the units, drawn with
//! their animated models. Saves: docs/saves.md.
//!
//! ```text
//! m2 [--game DIR] [--expansion N] [--map NAME] [--windowed | --fullscreen] [--mute] [--seed N]
//! m2 --shot OUT.png [--map NAME [--ticks N] [--select DEF] [--distance M]
//!     [--build RAW] [--flag KIND] [--open GROUP] [--place RAW] [--bars] [--card] [--cursor X,Y] [--camera X,Y,Z,YAW,PITCH,DIST] [--close-boxes | --okbox-at S,..] [--fxdemo] [--aa MODE]] [--menu NAME] [--size WxH]
//! m2 --map NAME --ticks N --headless      (the world tick alone; prints its state hash and explored share)
//! m2 --headless --mp host|join [--map MP] ...  (a multiplayer player without a screen; docs/net.md)
//! m2 --headless --autoplay DIR [--minutes N] [--assist] [--report F]  (a bot plays one mission; docs/playthrough.md)
//! m2 --headless --siege DIR [--minutes N] [--out F] [--compare REC]  (no player action; tools/oracle/record_siege.js)
//! m2 --playthrough [--jobs N] [--minutes N] [--assist] [--out DIR] [--only S]  (every mission, in parallel)
//! ```
//!
//! Window: borderless fullscreen by default, Alt+Enter toggles windowed.
//! In a mission: WASD or arrows scroll, the wheel zooms, the middle or
//! right button rotates, left click selects, R recruits at a selected
//! guild, Space pauses, + and - change the game speed, Home goes to the
//! castle, F5 saves and F9 loads the quick save, Escape (or the menu
//! button) opens the in-game menu: save, load, restart, leave.

mod audio;
mod autoplay;
mod kingdom_bot;
mod siege;
mod bars;
mod bpanels;
mod chat;
mod cursor;
mod loadscr;
mod magnet;
mod cinema;
mod dialogs;
mod game;
mod hud;
mod lords;
mod menu;
mod missions;
mod mpmenu;
mod mpnet;
mod mprun;
mod models;
mod moviesound;
mod msgbox;
mod options;
mod optionswin;
mod selection;
mod painter;
mod panels;
mod questlog;
mod saves;
mod visuals;
mod sound;
mod stats;
mod syncdlg;
mod launcher;
mod waiting;
mod world;

use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{Context, Result};
use m2_render::{gpu, Renderer};
use m2_ui::{Gui, Input, MouseButton as UiButton, Painter, UiEvent};
use m2_vfs::{Edition, Vfs};
use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::keyboard::{Key, ModifiersState, NamedKey};
use winit::window::{Fullscreen, Window, WindowId};

use game::Game;
use hud::HudAction;
use dialogs::{Act, Dialog, Kind};
use menu::{Launch, Menu, MenuAction};
use saves::{SaveEntry, SaveMethod, SaveStore};
use painter::UiPainter;
use world::{Command, Event};

const USAGE: &str = "usage: m2 [--game DIR] [--expansion N] [--map NAME] [--windowed | --fullscreen] [--mute] [--seed N]\n       \
                     m2 --shot OUT.png [--map NAME [--ticks N] [--select DEF] [--distance M] [--build RAW] [--flag KIND] [--open GROUP] [--place RAW] [--bars] [--card] [--cursor X,Y] [--camera X,Y,Z,YAW,PITCH,DIST] [--close-boxes | --okbox-at S,..] [--fxdemo] [--aa MODE]] [--menu NAME] [--size WxH]\n       \
                     m2 --map NAME --ticks N --headless\n       \
                     m2 --headless --autoplay DIR [--minutes N] [--assist] [--report F] [--stall-minutes N] [--no-desync] [--no-save-check]\n       \
                     m2 --playthrough [--jobs N] [--minutes N] [--assist] [--out DIR] [--only S] [--wall S]\n       \
                     m2 --headless --mp host|join [--map MP] [--players N] [--seconds S] [--leave-at T | --crash-at T] [--save-at T] [--sync-restore yes|no]\n       \
                        [--room CODE] [--name N] [--brokers A,B] [--stun A,B] [--relay H:P] [--net-fast] [--tick-ms MS] [--stall-secs S] [--seal-ms MS]";

struct Opts {
    game: Option<PathBuf>,
    edition: Edition,
    /// `--expansion` was given (else the launcher asks when an expansion
    /// is installed).
    edition_set: bool,
    map: Option<String>,
    shot: Option<String>,
    ticks: u32,
    size: (u32, u32),
    /// `--fullscreen` / `--windowed`; else the profile's options.
    fullscreen: Option<bool>,
    menu: String,
    mute: bool,
    seed: u32,
    select: Option<String>,
    distance: Option<f32>,
    headless: bool,
    /// `--fxdemo`: a shot of the game's effects (heroes with gear, a fight
    /// with missiles, a damaged castle).
    fxdemo: bool,
    /// `--aa MODE`: the shot's antialiasing ("none", "2x" .. "16x") over the profile's.
    aa: Option<String>,
    /// `--fx NAME`: start that fx entity at the camera's target before the
    /// ticks run (repeatable).
    fx: Vec<String>,
    /// Shots: buy this building at the castle before the ticks run.
    build: Option<String>,
    /// Shots: put one unit of this def beside the player's castle before
    /// the ticks run (what exec.js's `m2SpawnCrowd "RAW" "player" 1` does
    /// in the original, for a card to compare).
    spawn: Option<String>,
    castle_level: Option<i64>,
    /// Shots: place a flag (attack, protect, fear, explore) before the ticks.
    flag: Option<String>,
    /// Shots: show this control group for the selection.
    open: Option<String>,
    /// Shots: chat lines (`name:text`, `;`-separated) in the chat panel,
    /// `+` first to show the history with the edit box.
    chat: Option<String>,
    /// Shots: the end screen (`win` or `lose`) after the ticks.
    aftermath: Option<bool>,
    /// Shots: the waiting window, as the host, `name:seconds` per player.
    waiting: Option<String>,
    /// Shots: be placing this building, the cursor at the screen's centre.
    place: Option<String>,
    /// Shots: every health bar (the `all` mode).
    bars: bool,
    /// Shots: the selection's entity card.
    card: bool,
    /// Shots: the cursor here (tool tips, hint panel).
    cursor: Option<(i32, i32)>,
    /// `--camera`: target x, y, z, yaw, pitch, distance (eCamera fields as
    /// the original's `cameraPerspective` holds them), for frame comparison.
    camera: Option<[f32; 6]>,
    /// Shots: the player closes every script message box at once.
    close_boxes: bool,
    /// `--okbox-at S,S,..`: shots press OK on the oldest open box at these
    /// game seconds, as the oracle's exec.js `okbox` (0x5de200) does in a
    /// real run, so the script goes on as it did there.
    okbox_at: Vec<f32>,
    /// `--mp host|join` (with `--headless`): play a multiplayer game.
    mp: Option<String>,
    mp_players: usize,
    mp_seconds: Option<u32>,
    mp_leave_at: Option<u32>,
    mp_crash: bool,
    mp_save_at: Option<u32>,
    mp_bot_every: u32,
    mp_desync_at: Option<u32>,
    mp_sync_restore: Option<bool>,
    /// The network: `--room`, `--name`, `--brokers A,B`, `--stun A,B`,
    /// `--relay H:P`, `--bind`, `--net-fast`, `--tick-ms`, `--stall-secs`,
    /// `--seal-ms` (else m2native.ini).
    net: mpnet::NetOpts,
    /// `--autoplay` and `--playthrough` (docs/playthrough.md).
    ap: AutoArgs,
}

#[derive(Default)]
struct AutoArgs {
    autoplay: Option<String>,
    siege: Option<String>,
    compare: Option<String>,
    playthrough: bool,
    minutes: Option<u32>,
    report: Option<String>,
    stall_minutes: Option<u32>,
    no_desync: bool,
    no_save_check: bool,
    assist: bool,
    jobs: Option<usize>,
    out: Option<String>,
    only: Option<String>,
    wall: Option<u64>,
}

fn parse() -> Result<Opts> {
    let mut o = Opts {
        game: None,
        edition: Edition::Base,
        edition_set: false,
        map: None,
        shot: None,
        ticks: 0,
        size: (1280, 720),
        fullscreen: None,
        menu: "MENU_MAIN".into(),
        mute: false,
        seed: 1,
        select: None,
        distance: None,
        headless: false,
        fxdemo: false,
        aa: None,
        fx: Vec::new(),
        build: None,
        spawn: None,
        castle_level: None,
        flag: None,
        open: None,
        chat: None,
        aftermath: None,
        waiting: None,
        place: None,
        bars: false,
        card: false,
        cursor: None,
        camera: None,
        close_boxes: false,
        okbox_at: Vec::new(),
        mp: None,
        mp_players: 2,
        mp_seconds: None,
        mp_leave_at: None,
        mp_crash: false,
        mp_save_at: None,
        mp_bot_every: 20,
        mp_desync_at: None,
        mp_sync_restore: None,
        net: mpnet::NetOpts::from_config(),
        ap: AutoArgs::default(),
    };
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--game" => o.game = Some(args.next().context("--game DIR")?.into()),
            "--expansion" => {
                o.edition = Edition::Expansion(args.next().context("--expansion N")?.parse()?);
                o.edition_set = true;
            }
            "--map" => o.map = Some(args.next().context("--map NAME")?),
            "--shot" => o.shot = Some(args.next().context("--shot OUT.png")?),
            "--ticks" => o.ticks = args.next().context("--ticks N")?.parse()?,
            "--menu" => o.menu = args.next().context("--menu NAME")?,
            "--select" => o.select = Some(args.next().context("--select DEF")?),
            "--distance" => o.distance = Some(args.next().context("--distance M")?.parse()?),
            "--build" => o.build = Some(args.next().context("--build RAW")?),
            "--spawn" => o.spawn = Some(args.next().context("--spawn RAW")?),
            "--castle-level" => o.castle_level = Some(args.next().context("--castle-level N")?.parse()?),
            "--flag" => o.flag = Some(args.next().context("--flag KIND")?),
            "--open" => o.open = Some(args.next().context("--open GROUP")?),
            "--chat" => o.chat = Some(args.next().context("--chat LINES")?),
            "--waiting" => o.waiting = Some(args.next().context("--waiting NAME:SECS,..")?),
            "--aftermath" => o.aftermath = Some(args.next().context("--aftermath win|lose")? == "win"),
            "--close-boxes" => o.close_boxes = true,
            "--okbox-at" => {
                let s = args.next().context("--okbox-at SECONDS,..")?;
                o.okbox_at = s.split(',').map(|t| t.trim().parse()).collect::<Result<_, _>>().context("--okbox-at SECONDS,..")?;
                o.okbox_at.sort_by(f32::total_cmp);
            }
            "--place" => o.place = Some(args.next().context("--place RAW")?),
            "--bars" => o.bars = true,
            "--card" => o.card = true,
            "--cursor" => {
                let s = args.next().context("--cursor X,Y")?;
                let (x, y) = s.split_once(',').context("--cursor X,Y")?;
                o.cursor = Some((x.parse()?, y.parse()?));
            }
            "--camera" => {
                let s = args.next().context("--camera X,Y,Z,YAW,PITCH,DIST")?;
                let v: Vec<f32> = s.split(',').map(|t| t.trim().parse()).collect::<Result<_, _>>().context("--camera X,Y,Z,YAW,PITCH,DIST")?;
                o.camera = Some(v.try_into().map_err(|_| anyhow::anyhow!("--camera takes six numbers"))?);
            }
            "--seed" => o.seed = args.next().context("--seed N")?.parse()?,
            "--size" => {
                let s = args.next().context("--size WxH")?;
                let (w, h) = s.split_once('x').context("--size WxH")?;
                o.size = (w.parse()?, h.parse()?);
            }
            "--fullscreen" => o.fullscreen = Some(true),
            "--windowed" => o.fullscreen = Some(false),
            "--mute" => o.mute = true,
            "--headless" => o.headless = true,
            // Read in main (docs/saves.md §7.8).
            "--orig-save" | "--orig-load" => {
                args.next().context("--orig-save DIR / --orig-load DIR")?;
            }
            "--autoplay" => o.ap.autoplay = Some(args.next().context("--autoplay MISSION")?),
            "--siege" => o.ap.siege = Some(args.next().context("--siege MISSION")?),
            "--compare" => o.ap.compare = Some(args.next().context("--compare RECORDING")?),
            "--playthrough" => o.ap.playthrough = true,
            "--minutes" => o.ap.minutes = Some(args.next().context("--minutes N")?.parse()?),
            "--report" => o.ap.report = Some(args.next().context("--report OUT.json")?),
            "--stall-minutes" => o.ap.stall_minutes = Some(args.next().context("--stall-minutes N")?.parse()?),
            "--no-desync" => o.ap.no_desync = true,
            "--no-save-check" => o.ap.no_save_check = true,
            "--assist" => o.ap.assist = true,
            "--jobs" => o.ap.jobs = Some(args.next().context("--jobs N")?.parse()?),
            "--out" => o.ap.out = Some(args.next().context("--out DIR")?),
            "--only" => o.ap.only = Some(args.next().context("--only TEXT")?),
            "--wall" => o.ap.wall = Some(args.next().context("--wall SECONDS")?.parse()?),
            "--fxdemo" => o.fxdemo = true,
            "--aa" => o.aa = args.next(),
            "--fx" => o.fx.push(args.next().context("--fx NAME")?),
            "--mp" => o.mp = Some(args.next().context("--mp host|join")?),
            "--players" => o.mp_players = args.next().context("--players N")?.parse()?,
            "--seconds" => o.mp_seconds = Some(args.next().context("--seconds S")?.parse()?),
            "--leave-at" => o.mp_leave_at = Some(args.next().context("--leave-at TICK")?.parse()?),
            "--crash-at" => {
                o.mp_leave_at = Some(args.next().context("--crash-at TICK")?.parse()?);
                o.mp_crash = true;
            }
            "--save-at" => o.mp_save_at = Some(args.next().context("--save-at TICK")?.parse()?),
            "--desync-at" => o.mp_desync_at = Some(args.next().context("--desync-at TICK")?.parse()?),
            "--sync-restore" => o.mp_sync_restore = Some(args.next().context("--sync-restore yes|no")? == "yes"),
            "--bot-every" => o.mp_bot_every = args.next().context("--bot-every TICKS")?.parse()?,
            "--room" => o.net.room = args.next().context("--room CODE")?,
            "--name" => o.net.name = args.next().context("--name NAME")?,
            "--brokers" => o.net.brokers = args.next().context("--brokers A,B")?.split(',').filter(|s| !s.is_empty()).map(str::to_owned).collect(),
            "--stun" => o.net.stun = args.next().context("--stun A,B")?.split(',').filter(|s| !s.is_empty()).map(str::to_owned).collect(),
            "--relay" => o.net.relay = Some(args.next().context("--relay HOST:PORT")?),
            "--bind" => o.net.bind = args.next().context("--bind ADDR")?,
            "--net-fast" => o.net.fast = true,
            "--tick-ms" => o.net.tick = std::time::Duration::from_millis(args.next().context("--tick-ms MS")?.parse()?),
            "--stall-secs" => o.net.stall = std::time::Duration::from_secs(args.next().context("--stall-secs S")?.parse()?),
            "--seal-ms" => o.net.seal_slack = std::time::Duration::from_millis(args.next().context("--seal-ms MS")?.parse()?),
            "--help" | "-h" => {
                println!("{USAGE}");
                std::process::exit(0);
            }
            other => anyhow::bail!("unknown argument {other}\n{USAGE}"),
        }
    }
    Ok(o)
}

fn default_install() -> Option<PathBuf> {
    let cwd = std::env::current_dir().ok()?;
    if let Ok(p) = Vfs::find_install(&cwd) {
        return Some(p);
    }
    m2_launch::default_install()
}

fn main() -> Result<()> {
    let o = parse()?;
    let game = o.game.clone().or_else(default_install).context("Majesty 2 install not found; pass --game DIR")?;
    if o.ap.playthrough {
        let out = PathBuf::from(o.ap.out.clone().unwrap_or_else(|| "target/playthrough".into()));
        let jobs = o.ap.jobs.unwrap_or_else(|| std::thread::available_parallelism().map_or(4, |n| n.get().max(2) - 1));
        let reps = autoplay::playthrough(&std::env::current_exe()?, &game, jobs, o.ap.minutes.unwrap_or(60), &out, o.ap.only.as_deref(), o.ap.wall.unwrap_or(3600), o.ap.assist)?;
        println!("{}", autoplay::TABLE_HEAD);
        for r in &reps {
            println!("{}", autoplay::table_row(r));
        }
        println!("reports in {}", out.display());
        return Ok(());
    }
    let vfs = Arc::new(Vfs::mount_install(&game, o.edition)?);
    // `--orig-save OUT` (headless): write the world as an original save
    // (docs/saves.md §7.8), from `--map` or `--orig-load DIR`.
    let argv: Vec<String> = std::env::args().collect();
    let after = |k: &str| argv.iter().position(|a| a == k).and_then(|i| argv.get(i + 1)).cloned();
    if let (true, Some(out)) = (o.headless, after("--orig-save")) {
        let load = after("--orig-load").map(PathBuf::from);
        return world::origwrite::headless(vfs, o.map.as_deref(), load.as_deref(), o.ticks, o.seed, std::path::Path::new(&out), o.build.as_deref());
    }
    if let (true, Some(m)) = (o.headless, &o.ap.siege) {
        let dir = game::map_dir(&vfs, m)?;
        let lines = siege::play(vfs, &dir, o.seed, o.ap.minutes.unwrap_or(15) as i64 * 60_000)?;
        if let Some(f) = &o.ap.out {
            siege::write(f, &lines)?;
        }
        if let Some(g) = &o.ap.compare {
            println!("{}", siege::compare(&siege::read(g)?, &lines));
        }
        return Ok(());
    }
    if let (true, Some(m)) = (o.headless, &o.ap.autoplay) {
        let dir = game::map_dir(&vfs, m)?;
        let ao = autoplay::Opts {
            minutes: o.ap.minutes.unwrap_or(60),
            seed: o.seed,
            stall_minutes: o.ap.stall_minutes.unwrap_or(15),
            desync: !o.ap.no_desync,
            save_check: !o.ap.no_save_check,
            assist: o.ap.assist,
        };
        let r = autoplay::run_caught(vfs, o.edition, &dir, &ao);
        println!("{}\n{}", autoplay::TABLE_HEAD, autoplay::table_row(&r));
        for l in &r.log {
            println!("  {l}");
        }
        for q in r.quests.iter().filter(|q| q.state != "won") {
            println!("  open quest {} ({}{}): {}", q.name, q.state, if q.main { ", main" } else { "" }, q.goal);
        }
        for e in &r.script_errors {
            println!("  script error: {e}");
        }
        if let Some(f) = &o.ap.report {
            std::fs::write(f, serde_json::to_vec_pretty(&r)?)?;
        }
        return Ok(());
    }
    if let (true, Some(role)) = (o.headless, &o.mp) {
        let net = mpnet::MpNet::connect(o.net.clone())?;
        let h = mprun::HeadlessMp {
            host: role == "host",
            map: o.map.clone().unwrap_or_else(|| "mp_01".into()),
            players: o.mp_players,
            seconds: o.mp_seconds.or((role == "host").then_some(60)),
            leave_at: o.mp_leave_at,
            crash: o.mp_crash,
            save_at: o.mp_save_at,
            bot_every: o.mp_bot_every,
            seed: o.seed as u64,
            desync_at: o.mp_desync_at,
            sync_restore: o.mp_sync_restore,
        };
        return mprun::headless(vfs, net, &h);
    }
    if o.headless {
        return headless(vfs, &o);
    }
    if let Some(out) = o.shot.clone() {
        return shot(vfs, &o, &out);
    }
    let gui = Gui::load(&vfs).context("loading the interface")?;
    let store = SaveStore::default_profile();
    // The player's options (m2_options.set in the port's profile).
    let settings = options::Settings::load(&vfs, &store.profile);
    let audio = if o.mute { None } else { audio::Audio::new(vfs.clone()) };
    if let Some(a) = &audio {
        a.apply_options(&settings.audio());
    }
    let mut o = o;
    if options::Settings::path(&store.profile).exists() && o.size == (1280, 720) {
        if let Some(r) = settings.resolution() {
            o.size = r;
        }
    }
    // The original's launcher (0x40e4f0) asks for the edition when an
    // expansion is installed; `--expansion` or `--map` skip it.
    let launcher = (!o.edition_set && o.map.is_none()).then(|| launcher::Launcher::new(&game)).flatten();
    let el = EventLoop::new()?;
    let mut app = App {
        game: game.clone(),
        launcher: launcher.map(Box::new),
        instance: Some(wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle())),
        gfx: None,
        screen: Screen::Start,
        fullscreen: o.fullscreen.unwrap_or_else(|| settings.fullscreen()),
        settings,
        vfs,
        gui,
        audio,
        movie_sounds: Default::default(),
        opts: o,
        cursor: (0.0, 0.0),
        cursors: Default::default(),
        drag: None,
        last: None,
        keys: [false; 8],
        modifiers: ModifiersState::empty(),
        frame_at: std::time::Instant::now(),
        store,
        current: None,
        mp_net: None,
        mp_back: None,
        load_scr: None,
        start_caps: false,
    };
    el.run_app(&mut app)?;
    Ok(())
}

/// What the loading screen shows for a launch.
fn loadscr_what(vfs: &Vfs, gui: &Gui, l: &Launch) -> loadscr::What {
    match l {
        // A campaign level: `#<level>_name` and the briefing
        // `#<level>_briefing` (Localization::GenerateBriefingKey 0x409cc0);
        // `#<level>_desc` is a "Work in progress" stub [O, R run 44088].
        Launch::Map { campaign: Some((_, level)), .. } => loadscr::What::Mission { title: format!("#{level}_name"), description: format!("#{level}_briefing"), campaign: true },
        Launch::Map { map, .. } => {
            let dir = if map.contains('/') { map.clone() } else { format!("map/single_missions/{map}") };
            let mi = world::mission_file(vfs, &dir);
            match missions::entry(vfs, &gui.loc, &mi, false) {
                Some(e) => loadscr::What::Mission { title: e.title, description: e.description, campaign: false },
                None => loadscr::What::Mission { title: map.clone(), description: String::new(), campaign: false },
            }
        }
        Launch::Multiplayer { setup, .. } => loadscr::What::Multiplayer { title: setup.map.clone(), description: String::new() },
        Launch::Save(_) => loadscr::What::Save,
    }
}

/// The mission `--map` defaults to without the menu (headless, shots).
const DEFAULT_MAP: &str = "single_01";

/// The world tick alone: `ticks` lockstep ticks, then the state hash.
fn headless(vfs: Arc<Vfs>, o: &Opts) -> Result<()> {
    let dir = game::map_dir(&vfs, o.map.as_deref().unwrap_or(DEFAULT_MAP))?;
    let water = m2_render::load(&vfs, &dir, None, &m2_render::LoadOptions { sky: false, real_reflection: false, fog: false, grass: false, ..Default::default() })?.water_altitude;
    let mut w = world::World::load(vfs, &dir, water, o.seed)?;
    let t0 = std::time::Instant::now();
    for _ in 0..o.ticks {
        w.quant(world::TICK_MS);
    }
    let units = w.ents.values().filter(|e| e.is_unit() && e.alive).count();
    let buildings = w.ents.values().filter(|e| !e.is_unit()).count();
    println!(
        "{}: {} ticks ({:.1} game s) in {:.2} s: day {}, {units} units, {buildings} buildings, treasury {}, state hash {:016x}",
        w.dir,
        o.ticks,
        w.now() as f32 / 1000.0,
        t0.elapsed().as_secs_f32(),
        w.days.day,
        w.treasury(w.player),
        w.hash()
    );
    if let (Some(f), Some(p)) = (&w.fog, w.player) {
        let n = f.map(p).map_or(0, |m| m.count());
        let all = m2_render::fog::CELLS * m2_render::fog::CELLS;
        println!("  fog of war: {n} of {all} cells explored ({:.1}%)", n as f64 * 100.0 / all as f64);
    }
    let mut by: std::collections::BTreeMap<String, Vec<String>> = Default::default();
    for e in w.ents.values().filter(|e| e.is_unit() && e.alive) {
        let t = e.unit.as_ref().and_then(|u| u.task.as_ref()).map(|t| world::ai::label(t.kind)).unwrap_or("-");
        by.entry(e.def.name.clone()).or_default().push(format!("{t} ({:.0}, {:.0})", e.pos.x, e.pos.y));
    }
    for (k, v) in by {
        println!("  {k} x{}: {}", v.len(), v.join(", "));
    }
    let mut houses: std::collections::BTreeMap<String, usize> = Default::default();
    for e in w.ents.values().filter(|e| !e.is_unit()) {
        let k = e.kingdom.and_then(|k| w.kingdoms.list.get(k)).map_or("-", |k| k.name.as_str());
        *houses.entry(format!("{} ({k})", e.def.name)).or_default() += 1;
    }
    println!("  buildings: {}", houses.iter().map(|(k, n)| format!("{k} x{n}")).collect::<Vec<_>>().join(", "));
    Ok(())
}

/// Copy a rendered texture back to the CPU.
fn readback(device: &wgpu::Device, queue: &wgpu::Queue, tex: &wgpu::Texture, w: u32, h: u32) -> Result<Vec<u8>> {
    let row = (w * 4).div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: (row * h) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut enc = device.create_command_encoder(&Default::default());
    enc.copy_texture_to_buffer(
        tex.as_image_copy(),
        wgpu::TexelCopyBufferInfo { buffer: &buf, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(h) } },
        wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
    );
    queue.submit([enc.finish()]);
    buf.slice(..).map_async(wgpu::MapMode::Read, |_| {});
    device.poll(wgpu::PollType::wait_indefinitely())?;
    let data = buf.slice(..).get_mapped_range()?.to_vec();
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h as usize {
        out.extend_from_slice(&data[y * row as usize..y * row as usize + w as usize * 4]);
    }
    Ok(out)
}

/// `--shot`: the menu, or a mission after `--ticks` quants, to a PNG.
/// `--fxdemo`: next to the castle a level 15 death knight in the best
/// armour and sword, a hunter and a mage with a pack of rats to shoot at,
/// and the castle at 40 % health. Returns the knight.
fn visuals_demo(game: &mut Game) -> Option<world::Id> {
    use m2_game::items::Item;
    let c = game.castle()?;
    let cp = game.world.ents[&c].pos;
    let p = game.world.player;
    let at = |dx: f32, dy: f32| m2_sim::loco::V2::new(cp.x + dx, cp.y + dy);
    println!("fx demo: {} actions with effects, {} unit looks", game.visuals.looks.actions.len(), game.visuals.looks.units.len());
    let mut knight = None;
    for (raw, dx, dy, lvl) in [("hero_death_knight", 16.0, 8.0, 15u32), ("hero_warrior", 17.0, 5.0, 12), ("hero_hunter", 18.0, 1.0, 8), ("hero_mage", 18.0, -2.0, 8)] {
        let Some(id) = game.world.spawn_unit_at(raw, at(dx, dy), p, None) else {
            println!("fx demo: no {raw}");
            continue;
        };
        let e = game.world.ents.get_mut(&id)?;
        e.fighter.level.level = lvl;
        e.level = lvl as i64;
        let class = e.def.name.clone();
        if let Some(u) = game.visuals.looks.units.get(&class) {
            let best = u.armour.keys().max().copied().unwrap_or(0);
            game.world.give_item(id, Item::Armour { class: class.clone(), grade: best });
        }
        if raw == "hero_death_knight" {
            game.world.give_item(id, Item::Weapon("hero_death_knight_sword05".into()));
            knight = Some(id);
        }
        knight.get_or_insert(id);
    }
    let foe = (0..game.world.kingdoms.list.len()).find(|&k| Some(k) != p && p.is_some_and(|p| game.world.war.get(p).and_then(|w| w.get(k)).copied().unwrap_or(false)));
    for k in 0..5 {
        game.world.spawn_unit_at("beast_rat", at(28.0 + k as f32, 2.0 + k as f32), foe, None);
    }
    let e = game.world.ents.get_mut(&c)?;
    e.hp = e.max_hp * 0.4;
    // The knight's level up effect (the Level extender's notify 0x35).
    if let Some(k) = knight {
        game.world.events.push(world::Event::LevelUp(k, 15));
    }
    knight
}

fn shot(vfs: Arc<Vfs>, o: &Opts, out: &str) -> Result<()> {
    let (w, h) = o.size;
    let g = gpu::Gpu::headless()?;
    let (device, queue) = (g.device.clone(), g.queue.clone());
    let mut gui = Gui::load(&vfs).context("loading the interface")?;
    let fmt = gpu::TARGET_FORMAT;
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("shot"),
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: fmt,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let view = tex.create_view(&Default::default());
    let mut painter = UiPainter::new(device.clone(), queue.clone());
    painter.size = (w, h);
    // `--orig-save DIR` (and `--orig-load DIR`): the shot's game is also
    // written as an original save, the shot as its thumbnail.
    let argv: Vec<String> = std::env::args().collect();
    let after = |k: &str| argv.iter().position(|a| a == k).and_then(|i| argv.get(i + 1)).cloned();
    let orig_load = after("--orig-load");
    let mut orig_game: Option<Game> = None;
    let mut scene_px: Option<Vec<u8>> = None;
    let map_or_load = o.map.clone().or_else(|| orig_load.as_ref().map(|_| String::new()));
    if let (Some(map), None, false) = (&map_or_load, &o.mp, o.menu.eq_ignore_ascii_case("LOADING_SCR")) {
        let t0 = std::time::Instant::now();
        let mut game = match &orig_load {
            Some(d) => Game::load_orig(vfs.clone(), &gui, std::path::Path::new(d), o.seed, (w, h))?,
            None => Game::load(vfs.clone(), &gui, map, o.seed, (w, h))?,
        };
        println!("loaded {} in {:.1} s", game.scene.title, t0.elapsed().as_secs_f32());
        let settings = options::Settings::load(&vfs, &SaveStore::default_profile().profile);
        apply_texture_quality(&vfs, &settings);
        let mut r = Renderer::new(device.clone(), queue.clone(), &game.scene);
        apply_shadows(&mut r, &settings);
        if let Some(aa) = &o.aa {
            r.msaa = antialiasing_samples(aa);
        }
        let t1 = std::time::Instant::now();
        game.frame(world::TICK_MS);
        let castle = game.castle();
        if let (Some(n), Some(c)) = (o.castle_level, castle) {
            // The castle at upgrade level N (a shot of an upgraded map
            // building).
            if let Some(e) = game.world.ents.get_mut(&c) {
                let old = e.upgrade.unwrap_or(0);
                e.upgrade = Some(n);
                game.world.refresh_door(c, old);
            }
        }
        let mut built = None;
        if let (Some(raw), Some(c)) = (&o.build, castle) {
            let cpos = game.world.ents[&c].pos;
            let spot = (3..40).flat_map(|ring| (0..16).map(move |k| (ring, k))).find_map(|(ring, k)| {
                let a = k as f32 * std::f32::consts::TAU / 16.0;
                let q = m2_sim::loco::V2::new(cpos.x + a.cos() * ring as f32 * 2.0, cpos.y + a.sin() * ring as f32 * 2.0);
                game.world.can_place(raw, q).then_some(q)
            });
            let st = game.world.build_offer(c, raw);
            println!("build {raw}: {:?}, cost {:?}, spot {spot:?}", st.offer, st.cost);
            if let Some(q) = spot {
                let f = game.facing(q);
                built = game.world.build(c, raw, q, f);
            }
        }
        if let (Some(raw), Some(c)) = (&o.spawn, castle) {
            let cpos = game.world.ents[&c].pos;
            let k = game.world.player;
            let id = game.world.spawn_unit_at(raw, m2_sim::loco::V2::new(cpos.x + 10.0, cpos.y + 10.0), k, None);
            println!("spawn {raw}: {id:?}");
        }
        if let Some(kind) = &o.flag {
            let k = ["attack", "protect", "fear", "explore"].iter().position(|n| n.eq_ignore_ascii_case(kind)).context("--flag attack|protect|fear|explore")?;
            let kind = m2_game::targets::flags::FlagKind::from_code(k as i32).unwrap();
            let p = game.world.player;
            let target = match kind {
                m2_game::targets::flags::FlagKind::Attack => game.world.ents.values().filter(|e| e.alive && world::ai::at_war(&game.world, p, e.kingdom)).map(|e| e.id).next(),
                m2_game::targets::flags::FlagKind::Protect => castle,
                _ => None,
            };
            let at = target.or(castle).and_then(|t| game.world.ents.get(&t)).map(|e| m2_sim::loco::V2::new(e.pos.x + 12.0, e.pos.y + 6.0)).unwrap_or(m2_sim::loco::V2::new(0.0, 0.0));
            let reward = game.world.flag_cost(kind).max(100.0);
            let id = game.world.place_flag(kind, at, target, reward);
            println!("flag {kind:?}: {id:?} on {target:?}");
            if o.select.is_none() {
                game.sel = id;
                if let Some(f) = game.world.flags.iter().find(|f| Some(f.id) == id) {
                    game.look_at(f.pos.x, f.pos.y);
                }
            }
        }
        let demo = o.fxdemo.then(|| visuals_demo(&mut game)).flatten();
        for name in &o.fx {
            let t = game.cam.cam.target;
            let m = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [t.x, t.y, game.world.ground(m2_sim::loco::V2::new(t.x, t.y))]];
            if game.fx.as_mut().and_then(|f| f.spawn(&vfs, name, m, 1)).is_none() {
                println!("fx {name}: not started");
            }
        }
        let mut okbox = o.okbox_at.iter().copied().peekable();
        for _ in 0..o.ticks {
            game.frame(world::TICK_MS);
            let now_s = game.world.now() as f32 / 1000.0;
            while okbox.next_if(|&t| t <= now_s).is_some() {
                if game.boxes.open() {
                    println!("okbox at {now_s:.1} s");
                    game.close_box();
                }
            }
            if o.fxdemo || !o.fx.is_empty() {
                // Pose the units every frame: effects ride on their bones.
                game.upload(&mut r);
            }
            for ev in std::mem::take(&mut game.events) {
                game.hud.panels.log_event(&gui, &game.world, &ev);
                game.hud.panels.voices.clear();
                match ev {
                    Event::Message(m) => {
                        let now = game.world.now();
                        game.hud.advise(&gui, &m, now);
                        println!("advisor: {}", gui.loc.resolve(&m));
                    }
                    Event::MessageBox { title, message, .. } => {
                        println!("message box at {:.1} s: {} / {}", game.world.now() as f32 / 1000.0, gui.loc.resolve(&title), gui.loc.resolve(&message));
                        if o.close_boxes {
                            game.close_box();
                        }
                    }
                    Event::Script(fx) => match &fx {
                        world::mstate::ScriptFx::Camera { trajectory, keys, .. } => println!("camera {trajectory} ({} keys) at {:.1} s", keys.len(), game.world.now() as f32 / 1000.0),
                        world::mstate::ScriptFx::CutScene { name, keys } => println!("cut-scene {name} ({} keys) at {:.1} s", keys.len(), game.world.now() as f32 / 1000.0),
                        world::mstate::ScriptFx::CinematicEnd => println!("cinematic end at {:.1} s", game.world.now() as f32 / 1000.0),
                        _ => {}
                    },
                    Event::Quest { name, state, .. } => println!("quest {name}: {}", match state {
                        None => "launched",
                        Some(true) => "won",
                        Some(false) => "failed",
                    }),
                    Event::MissionEnd { victory } => {
                        println!("mission {}", if victory { "won" } else { "lost" });
                        let cols = game.aftermath_columns();
                        game.hud.finish(&gui, &vfs, victory, &cols, false)?;
                    }
                    _ => {}
                }
            }
        }
        if let Some(sel) = &o.select {
            // The one nearest the camera (the castle at the start), or to
            // the point of `DEF@X,Y` (exec.js `selbld DEF X Y` in the
            // original picks the same one).
            let (def, at) = match sel.split_once('@').and_then(|(d, p)| Some((d, p.split_once(',')?))) {
                Some((d, (x, y))) => (d, Some((x.trim().parse::<f32>()?, y.trim().parse::<f32>()?))),
                None => (sel.as_str(), None),
            };
            let t = at.map_or(game.cam.cam.target, |(x, y)| glam::Vec3::new(x, y, 0.0));
            let id = game
                .world
                .ents
                .values()
                .filter(|e| e.def.name.eq_ignore_ascii_case(def) && e.alive)
                .min_by(|a, b| {
                    let da = (a.pos.x - t.x).powi(2) + (a.pos.y - t.y).powi(2);
                    let db = (b.pos.x - t.x).powi(2) + (b.pos.y - t.y).powi(2);
                    da.total_cmp(&db)
                })
                .map(|e| e.id);
            game.sel = id;
            game.focus(id);
        }
        if let (Some(b), None) = (built, &o.select) {
            if game.world.ents.contains_key(&b) {
                game.sel = Some(b);
                game.focus(Some(b));
                let e = &game.world.ents[&b];
                println!("{} at {:.0}% ({} of {} hp){}", e.def.name, e.hp / e.max_hp * 100.0, e.hp as i64, e.max_hp as i64, if e.in_build { ", under construction" } else { "" });
            }
        }
        if let Some(raw) = &o.place {
            game.sel = castle;
            game.hud.update(&game.world, game.sel);
            if let Some(c) = castle {
                game.hud.placing = Some((c, raw.clone()));
                game.hud.menu.group = "castle_build_in_progress".into();
            }
        }
        if let Some(id) = demo.filter(|_| o.select.is_none()) {
            game.focus(Some(id));
            if let Some(fx) = &game.fx {
                for (p, e) in fx.failed.iter().take(10) {
                    println!("fx failed {p}: {e}");
                }
            }
            println!("fx: {} running, {} particles, {} missiles in flight", game.fx.as_ref().map_or(0, |f| f.len()), game.fx.as_ref().map_or(0, |f| f.particle_count()), game.visuals.flights.len());
        }
        if let Some(d) = o.distance {
            let c = &mut game.cam.cam;
            c.cfg.distance_min = c.cfg.distance_min.min(d);
            c.distance = d;
        }
        {
            let c = &game.cam.cam;
            println!("camera: target {:.4},{:.4},{:.4} yaw {:.4} pitch {:.4} distance {:.4} eye {:?}; castle and door {:?}", c.target.x, c.target.y, c.target.z, c.yaw, c.pitch, c.distance, c.eye(), game.scene.castle);
        }
        if !game.cinema.locked() {
            game.cam.update(&game.scene, 50.0);
        }
        if let Some([x, y, z, yaw, pitch, d]) = o.camera {
            let c = &mut game.cam.cam;
            c.target = glam::Vec3::new(x, y, z);
            c.yaw = yaw;
            c.pitch = pitch;
            c.distance = d;
        }
        // `--menu` over a mission: one of the in-game windows.
        if !o.menu.eq_ignore_ascii_case("MENU_MAIN") {
            let mut d = Dialog::open(&gui, &vfs, &o.menu, Dialog::kind_of(&o.menu), (w as i32, h as i32))?;
            match d.kind {
                Kind::QuestLog => d.quests = Some(questlog::QuestLog::new(&game.world)),
                Kind::Options => d.options = Some(optionswin::OptionsWin::new(&vfs, options::Settings::load(&vfs, &SaveStore::default_profile().profile), &[(1920, 1080), (1680, 1050), (1280, 1024), (1024, 768)])),
                _ => {}
            }
            if d.kind == Kind::Save || matches!(d.kind, Kind::Load { .. }) {
                let store = SaveStore::default_profile();
                d.missions = missions::single_missions(&vfs, &gui.loc);
                d.saves = store.list_all(false);
                if d.kind == Kind::Save {
                    d.edit = m2_ui::edit::EditLine::new(saves::default_name(&missions::title(&vfs, &gui.loc, &game.world.dir), saves::now()));
                } else {
                    d.sel = (!d.saves.is_empty()).then_some(0);
                }
            }
            d.refresh(&mut gui, &vfs);
            game.overlay = Some(d);
        }
        if let Some(v) = o.aftermath {
            let cols = game.aftermath_columns();
            game.hud.finish(&gui, &vfs, v, &cols, false)?;
            while game.boxes.open() {
                game.close_box();
            }
        }
        if let Some(wt) = &o.waiting {
            // Each player has been waited for its seconds (longest first).
            let mut rows: Vec<(u8, String, f32)> = wt.split(',').enumerate().map(|(i, p)| {
                let (n, t) = p.split_once(':').unwrap_or((p, "0"));
                (i as u8 + 1, n.to_owned(), t.parse().unwrap_or(0.0))
            }).collect();
            rows.sort_by(|a, b| b.2.total_cmp(&a.2));
            let end = rows.first().map_or(0.0, |r| r.2);
            let mut t = 0.0f32;
            game.hud.waiting.update(waiting::STALL_SECS, false, rows.iter().take(1).map(|(s, n, _)| (*s, n.clone(), 0xff6c_abff)).collect(), true);
            while t < end {
                let w = rows.iter().filter(|r| end - r.2 <= t).map(|(s, n, _)| (*s, n.clone(), 0xff6c_abffu32)).collect();
                game.hud.waiting.update(0.05, false, w, true);
                t += 0.05;
            }
            while game.boxes.open() {
                game.close_box();
            }
        }
        if let Some(c) = &o.chat {
            let (open, lines) = c.strip_prefix('+').map_or((false, c.as_str()), |l| (true, l));
            for l in lines.split(';').filter(|l| !l.is_empty()) {
                let (n, t) = l.split_once(':').unwrap_or(("", l));
                game.hud.chat.add(n, t);
            }
            if open {
                game.hud.chat.toggle();
            }
        }
        game.hud.update(&game.world, game.sel);
        if let Some(g) = &o.open {
            game.hud.menu.group = g.clone();
            game.hud.update(&game.world, game.sel);
        }
        if let Some(p) = game.hud.win.root.find("place_but_action") {
            if !p.children.is_empty() {
                println!("action panel: {}", game.hud.menu.group);
            }
            for (c, d) in p.children.iter().zip(&game.hud.menu.controls) {
                let state = if !c.visible() { "hidden" } else if c.active() { "active" } else { "greyed" };
                println!("  {} {} {state} {}", d.action.as_deref().or(d.transition.as_deref()).unwrap_or(""), d.userdata, c.props.str("text"));
            }
        }
        if let (Some(raw), Some(c)) = (&o.place, castle) {
            // The cursor on a free spot near the castle, or the screen's centre.
            let cpos = game.world.ents[&c].pos;
            let spot = (3..40).flat_map(|ring| (0..16).map(move |k| (ring, k))).find_map(|(ring, k)| {
                let a = k as f32 * std::f32::consts::TAU / 16.0;
                let q = m2_sim::loco::V2::new(cpos.x + a.cos() * ring as f32 * 2.0, cpos.y + a.sin() * ring as f32 * 2.0);
                game.world.can_place(raw, q).then_some(q)
            });
            game.hover(w as f32 * 0.5, h as f32 * 0.45, w, h);
            if let Some(q) = spot {
                game.look_at(q.x, q.y);
                game.pointer = spot;
            }
            game.hud.update(&game.world, game.sel);
        }
        game.bars_all |= o.bars;
        if o.card {
            game.hud.update(&game.world, game.sel);
            game.hud.toggle_card();
        }
        if let Some((x, y)) = o.cursor {
            game.hud.input(m2_ui::Input::Move { x, y });
            game.hover(x as f32, y as f32, w, h);
        }
        game.upload(&mut r);
        r.render(&view, fmt, w, h, &game.view(w, h));
        // The thumbnail of an original save is the scene without the
        // interface.
        if after("--orig-save").is_some() {
            scene_px = Some(readback(&device, &queue, &tex, w, h)?);
        }
        if let Some((img, _)) = &game.hud.minimap {
            painter.update_image("minimap", img);
        }
        if let Some(img) = game.boxes.advance(0.04) {
            painter.update_image(msgbox::VIDEO_KEY, img);
        }
        if let Some(img) = game.hud.advance_movie(0.04) {
            painter.update_image(hud::AFTERMATH_MOVIE, img);
        }
        let mut list = game.hud_list(&mut gui);
        if let Some((img, _)) = &game.hud.minimap_fog {
            painter.update_image("minimap_fog", img);
        }
        if let Some((x, y)) = o.cursor {
            // The game cursor at `--cursor` (cursor.rs).
            let name = if game.hud.spell_mode.is_some() { "cursor_magic" } else if game.hovered.is_some() { "pick" } else { "default" };
            let mut cs = cursor::Cursors::default();
            list.cmds.extend(cs.cmd(&vfs, name, (x as f64, y as f64), (w, h), |k, img| painter.update_image(k, img)));
        }
        painter.paint(&list, &gui.store);
        let mut enc = device.create_command_encoder(&Default::default());
        painter.render(&mut enc, &view, fmt, None);
        queue.submit([enc.finish()]);
        let units = game.world.ents.values().filter(|e| e.is_unit() && e.alive).count();
        println!(
            "{} ticks ({:.1} game s) in {:.2} s: day {}, {units} units, treasury {}, state hash {:016x}",
            o.ticks,
            game.world.now() as f32 / 1000.0,
            t1.elapsed().as_secs_f32(),
            game.world.days.day,
            game.world.treasury(game.world.player),
            game.world.hash()
        );
        orig_game = Some(game);
    } else if o.menu.eq_ignore_ascii_case("LAUNCHER") {
        // `--menu LAUNCHER [--cursor X,Y]`: the edition chooser.
        let game = o.game.clone().or_else(default_install).context("install")?;
        let mut l = launcher::Launcher::new(&game).context("no expansion installed: no launcher")?;
        for (k, img) in l.images() {
            gui.store.images.insert(k.clone(), img.clone());
        }
        if let Some((x, y)) = o.cursor {
            l.input((w as i32, h as i32), Input::Move { x, y });
        }
        let list = l.draw((w as i32, h as i32));
        painter.paint(&list, &gui.store);
        let mut enc = device.create_command_encoder(&Default::default());
        painter.render(&mut enc, &view, fmt, Some(wgpu::Color::BLACK));
        queue.submit([enc.finish()]);
    } else if o.menu.eq_ignore_ascii_case("LOADING_SCR") {
        // `--menu LOADING_SCR [--map M]`: the loading screen of a mission,
        // loaded (Start shown) after `--ticks` frames of 40 ms.
        let map = o.map.clone().unwrap_or_else(|| DEFAULT_MAP.into());
        let what = loadscr_what(&vfs, &gui, &Launch::Map { map, campaign: None });
        let mut l = loadscr::LoadScreen::new(&gui, &vfs, &what, (w as i32, h as i32), 1).context("LOADING_SCR")?;
        l.loaded();
        for _ in 0..o.ticks {
            l.advance(&gui, 0.04);
        }
        let list = l.draw(&mut gui, &vfs);
        painter.paint(&list, &gui.store);
        let mut enc = device.create_command_encoder(&Default::default());
        painter.render(&mut enc, &view, fmt, Some(wgpu::Color::BLACK));
        queue.submit([enc.finish()]);
    } else {
        let first = if o.mp.is_some() { "MENU_MULTIPLAYER" } else { &o.menu };
        let mut menu = Menu::new(&mut gui, &vfs, first, w as i32, h as i32, SaveStore::default_profile())?;
        // `--mp host --menu MPLAYER_LOBBY_NEW | MULT_FRACTION_NEW [--map MP]`:
        // the multiplayer windows, in the room of the network options.
        if o.mp.is_some() {
            let host = o.menu.eq_ignore_ascii_case("MULT_FRACTION_NEW").then(|| o.map.clone().unwrap_or_else(|| "mp_01".into()));
            menu.shot_mp(&mut gui, &vfs, o.net.clone(), host.as_deref())?;
        }
        for _ in 0..o.ticks.max(1) {
            menu.advance(0.04);
        }
        if let Some(f) = menu.picture() {
            painter.update_image("movie", f);
        }
        let list = menu.draw(&mut gui, &vfs);
        painter.paint(&list, &gui.store);
        let mut enc = device.create_command_encoder(&Default::default());
        painter.render(&mut enc, &view, fmt, Some(wgpu::Color::BLACK));
        queue.submit([enc.finish()]);
    }
    let px = readback(&device, &queue, &tex, w, h)?;
    gpu::save_png(out, w, h, &px)?;
    if let (Some(g), Some(dir)) = (&orig_game, after("--orig-save")) {
        let frame = scene_px.as_deref().unwrap_or(&px);
        let notes = g.save_orig(std::path::Path::new(&dir), "m2native", 2, Some((w as usize, h as usize, frame)))?;
        for n in notes {
            println!("  orig save: {n}");
        }
        println!("wrote original save {dir}");
    }
    for m in gui.missing.iter().take(8) {
        println!("  missing {m}");
    }
    println!("wrote {out}");
    Ok(())
}

/// The shadow type of the player's `shadow_quality` (the map's size stays
/// as the renderer made it), the texture filtering and the glow.
/// `video/texture_quality` (the `/texture/quality.set` preset): textures
/// uploaded from now on drop that many top mip levels.
fn apply_texture_quality(vfs: &Vfs, s: &options::Settings) {
    let name = s.word("video/texture_quality");
    m2_render::texture::set_quality(m2_render::texture::TextureQuality::load(vfs, &name));
}

fn apply_shadows(r: &mut Renderer, s: &options::Settings) {
    use m2_render::shadow::{ShadowQuality as Q, ShadowSettings};
    let q = [Q::Off, Q::Low, Q::Medium, Q::High, Q::Highest][s.shadow_quality().min(4)];
    r.shadow_settings.kind = ShadowSettings::for_quality(q).kind;
    // xRender::SetFiltering (render.dll 0x10059bd0): trilinear or not, and
    // the anisotropy ("off", "2x" .. "16x").
    let aniso = s.word("video/anisotropy").trim_end_matches('x').parse::<u16>().unwrap_or(0);
    r.set_filtering(m2_render::gpu::Filtering { trilinear: s.word("video/texture_filtering") == "trilinear", anisotropy: aniso });
    // The glow pass's amount (video/glow, 0 turns it off).
    r.glow_amount = s.float("video/glow", m2_render::post::GLOW_AMOUNT).max(0.0);
    // video/refraction: the refraction layer (render.dll 0x1004dac0).
    r.refraction = s.refraction();
    // lights_quality (MostEffective, render.dll 0x10040980): off no local
    // lights, medium 3, full all.
    r.max_local_lights = match options::enum_index(&s.word("video/lights_quality"), &options::LIGHTS) {
        Some(0) => 0,
        Some(1) => 3,
        _ => m2_render::gpu::MAX_LOCAL_LIGHTS,
    };
    // screen/antialiasing/mode: "none", or "Nx" as an N-sample back buffer;
    // the renderer draws the nearest count the device has at or below it.
    r.msaa = antialiasing_samples(&s.word("video/screen/antialiasing/mode"));
}

/// Samples per pixel for an antialiasing mode word ("none", "4x", ...;
/// D3DMULTISAMPLE_TYPE names, 2x to 16x).
fn antialiasing_samples(mode: &str) -> u32 {
    mode.trim().trim_matches('"').trim_end_matches(['x', 'X']).parse::<u32>().ok().filter(|n| (2..=16).contains(n)).unwrap_or(1)
}

/// A key's name as the profile's `key_bindings` write it.
fn key_name(k: &Key) -> Option<String> {
    match k {
        Key::Character(c) => Some(c.to_string()),
        Key::Named(NamedKey::Space) => Some("Space".into()),
        Key::Named(n) => Some(format!("{n:?}")),
        _ => None,
    }
}

/// The clipboard's text behind [`m2_ui::edit::KEY_PASTE`], for the edit
/// boxes; None when there is no text.
fn clipboard_paste() -> Option<String> {
    let text = arboard::Clipboard::new().ok()?.get_text().ok()?;
    Some(format!("{}{text}", m2_ui::edit::KEY_PASTE))
}

/// Fullscreen is borderless windowed (Alt+Tab is instant); Alt+Enter toggles it.
fn display_mode(fullscreen: bool) -> Option<Fullscreen> {
    fullscreen.then_some(Fullscreen::Borderless(None))
}

struct Gfx {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    device: wgpu::Device,
    queue: wgpu::Queue,
    painter: UiPainter,
    /// The display gamma ramp of the video options (m2_render::gamma),
    /// when the surface can be copied from.
    gamma: Option<m2_render::gamma::GammaPass>,
    caps: wgpu::SurfaceCapabilities,
}

/// The options' display ramp: `video/gamma` (1 + 0.1 × the slider);
/// brightness and contrast are console variables only (defaults 1).
fn display_gamma(s: &options::Settings) -> m2_render::gamma::Gamma {
    m2_render::gamma::Gamma::new(s.float("video/gamma", 1.0), 1.0, 1.0)
}

/// Present mode for `video/screen/vertical_sync`. The options window only
/// lets the box be changed in full screen (exe 0x60f3c0 enables
/// `ToggleVsinc_CHECKBOX` when `ToggleWindowed_CHECKBOX` is off); a window
/// stays synchronised by the desktop compositor [I].
fn present_mode(s: &options::Settings, fullscreen: bool, caps: &wgpu::SurfaceCapabilities) -> wgpu::PresentMode {
    if !fullscreen || s.bool("video/screen/vertical_sync") {
        return wgpu::PresentMode::Fifo;
    }
    [wgpu::PresentMode::Immediate, wgpu::PresentMode::Mailbox].into_iter().find(|m| caps.present_modes.contains(m)).unwrap_or(wgpu::PresentMode::Fifo)
}

enum Screen {
    Start,
    Menu(Menu),
    /// Load this on the next frame (the menu stays on screen meanwhile).
    Loading(Menu, Launch),
    Game(Box<Game>, Box<Renderer>),
    /// The edition chooser before the main menu (launcher.rs).
    Launcher(Box<launcher::Launcher>),
}

struct App {
    /// The install, for mounting the edition the launcher picks.
    game: PathBuf,
    /// The game cursor's bitmaps (cursor.rs).
    cursors: cursor::Cursors,
    /// The launcher until the window opens.
    launcher: Option<Box<launcher::Launcher>>,
    instance: Option<wgpu::Instance>,
    gfx: Option<Gfx>,
    screen: Screen,
    fullscreen: bool,
    /// The player's options and hot keys.
    settings: options::Settings,
    vfs: Arc<Vfs>,
    gui: Gui,
    audio: Option<audio::Audio>,
    /// The sound of the menu movie, a message box clip and the result movie.
    movie_sounds: [moviesound::MovieSound; 3],
    opts: Opts,
    cursor: (f64, f64),
    drag: Option<MouseButton>,
    last: Option<(f64, f64)>,
    /// Up, Down, Left, Right, then W, S, A, D.
    keys: [bool; 8],
    modifiers: ModifiersState,
    frame_at: std::time::Instant,
    store: SaveStore,
    /// What the mission played was started from (Restart starts it again).
    current: Option<Launch>,
    /// The network of the multiplayer game being loaded.
    mp_net: Option<mpnet::MpNet>,
    /// The network to show the room over after a failed load.
    mp_back: Option<mpnet::MpNet>,
    /// The loading screen: over the menu while the mission loads (drawn
    /// once before), then over the loaded game until Start.
    load_scr: Option<(loadscr::LoadScreen, bool)>,
    /// Whether Start on the loading screen runs the game window's reset for
    /// a freshly loaded mission (see [`App::start_from_load_screen`]).
    start_caps: bool,
}

fn ui_button(b: MouseButton) -> Option<UiButton> {
    match b {
        MouseButton::Left => Some(UiButton::Left),
        MouseButton::Right => Some(UiButton::Right),
        MouseButton::Middle => Some(UiButton::Middle),
        _ => None,
    }
}

impl App {
    fn size(&self) -> (u32, u32) {
        self.gfx.as_ref().map_or(self.opts.size, |g| (g.config.width, g.config.height))
    }

    fn open_menu(&mut self, name: &str) -> Option<Menu> {
        let (w, h) = self.size();
        let modes = self.modes();
        match Menu::new(&mut self.gui, &self.vfs, name, w as i32, h as i32, self.store.clone()) {
            Ok(mut m) => {
                m.modes = modes;
                if let Some(a) = &self.audio {
                    a.menu_music();
                }
                Some(m)
            }
            Err(e) => {
                eprintln!("menu: {e:#}");
                None
            }
        }
    }

    fn sounds(&self, evs: &[UiEvent]) {
        if let Some(a) = &self.audio {
            for e in evs {
                if let UiEvent::Sound(s) = e {
                    a.ui(s);
                }
            }
        }
    }

    fn load_game(&mut self, launch: &Launch) -> Option<Screen> {
        let g = self.gfx.as_mut()?;
        let (w, h) = (g.config.width, g.config.height);
        let t0 = std::time::Instant::now();
        let loaded = match launch {
            Launch::Map { map, campaign } => Game::load(self.vfs.clone(), &self.gui, map, self.opts.seed, (w, h)).map(|mut g| {
                g.campaign = campaign.clone();
                // 0x4094b0 on 0x3304: the campaign (+0xaaccc) or single
                // (+0xaaccd) box of the profile [O].
                g.world.randomization = self.store.random(if campaign.is_some() { saves::RND_CAMPAIGN } else { saves::RND_SINGLE });
                g.world.randomize_all();
                // The campaign's lords can be summoned in the level.
                if let Some((c, _)) = campaign {
                    g.world.set_lords(self.store.lords(c));
                }
                g
            }),
            Launch::Save(e) if e.orig => Game::load_orig(self.vfs.clone(), &self.gui, &e.dir, self.opts.seed, (w, h)),
            Launch::Save(e) => self.store.read_state(e).and_then(|st| Game::load_save(self.vfs.clone(), &self.gui, &st, &e.info, (w, h))),
            Launch::Multiplayer { setup, seed, slot } => match self.mp_net.take() {
                Some(mut net) => crate::mpnet::MpNet::polling_while(&mut [&mut net], || Game::load_mp(self.vfs.clone(), &self.gui, setup, *seed, *slot, (w, h))).map(|mut g| {
                    g.start_mp(&self.gui, net);
                    g
                }),
                None => Err(anyhow::anyhow!("no network for the multiplayer game")),
            },
        };
        if loaded.is_err() {
            if let Some(mut n) = self.mp_net.take() {
                n.leave();
                self.mp_back = Some(n);
            }
        }
        match loaded {
            Ok(mut game) => {
                apply_texture_quality(&self.vfs, &self.settings);
                // The upload takes seconds too: the network stays polled.
                let scene = &game.scene;
                let new = || Renderer::new(g.device.clone(), g.queue.clone(), scene);
                let mut r = match game.mp.as_mut() {
                    Some(net) => crate::mpnet::MpNet::polling_while(&mut [net], new),
                    None => new(),
                };
                apply_shadows(&mut r, &self.settings);
                if let Some((img, _)) = &game.hud.minimap {
                    g.painter.update_image("minimap", img);
                }
                println!("loaded {} in {:.1} s", game.scene.title, t0.elapsed().as_secs_f32());
                if let Some(a) = &self.audio {
                    a.stop_menu_music();
                    // The loading screen's briefing voice (new missions only).
                    if let Launch::Map { .. } = launch {
                        if let Some(path) = sound::briefing_voice(&self.vfs, &game.world.dir) {
                            a.engine(|e| {
                                if let Err(err) = e.play_message(&path) {
                                    eprintln!("briefing voice {path}: {err}");
                                }
                            });
                        }
                    }
                }
                // A save restarts as the mission it was saved from.
                self.current = Some(match launch {
                    Launch::Save(_) => Launch::Map { map: game.world.dir.clone(), campaign: game.campaign.clone() },
                    l => l.clone(),
                });
                Some(Screen::Game(Box::new(game), Box::new(r)))
            }
            Err(e) => {
                eprintln!("{e:#}");
                None
            }
        }
    }

    /// Load `launch` now from inside a mission (Load, F9, Restart).
    fn relaunch(&mut self, launch: Launch) {
        if self.audio.is_some() {
            self.audio = None;
            self.audio = audio::Audio::new(self.vfs.clone());
        }
        match self.load_game(&launch) {
            Some(s) => {
                self.screen = s;
                self.frame_at = std::time::Instant::now();
            }
            None => self.leave_mission(),
        }
    }

    /// Write a save of the mission played; the entry, or None if it failed.
    fn save_game(&mut self, name: Option<&str>, method: SaveMethod) -> Option<SaveEntry> {
        let Screen::Game(g, _) = &mut self.screen else { return None };
        let t = saves::now();
        let name = match name {
            Some(n) => n.to_owned(),
            None => saves::quick_name(t),
        };
        let info = g.save_info(&name, method);
        let res = g.world.state().and_then(|st| self.store.write(g.campaign.is_some(), &info, &st));
        match res {
            Ok(e) => {
                println!("saved {} ({})", e.info.name, e.dir.display());
                Some(e)
            }
            Err(e) => {
                eprintln!("save: {e:#}");
                None
            }
        }
    }

    /// The in-game windows over the mission.
    fn overlay(&mut self, name: &str) {
        let (w, h) = self.size();
        let modes = if name == "OPTIONS" { self.modes() } else { Vec::new() };
        let Screen::Game(g, _) = &mut self.screen else { return };
        let kind = match name {
            "LOAD_GAME" => Kind::Load { campaign: g.campaign.is_some() },
            n => Dialog::kind_of(n),
        };
        match Dialog::open(&self.gui, &self.vfs, name, kind.clone(), (w as i32, h as i32)) {
            Ok(mut d) => {
                let campaign = g.campaign.is_some();
                match kind {
                    Kind::Save | Kind::Load { .. } => {
                        d.missions = missions::single_missions(&self.vfs, &self.gui.loc);
                        // SAVE_GAME writes the port's own saves only;
                        // LOAD_GAME lists the original game's too.
                        d.saves = if kind == Kind::Save { self.store.list(campaign) } else { self.store.list_all(campaign) };
                        if kind == Kind::Save {
                            // 0x613850: the default name is the mission and the time.
                            let title = missions::title(&self.vfs, &self.gui.loc, &g.world.dir);
                            d.edit = m2_ui::edit::EditLine::new(saves::default_name(&title, saves::now()));
                        } else {
                            d.sel = (!d.saves.is_empty()).then_some(0);
                        }
                    }
                    // 0x61eb70: in a multiplayer game Save and Load are
                    // off, Restart hidden, "back to server select" shown.
                    Kind::InGame if g.mp.is_some() => {
                        for (n, on) in [("but_save_game", false), ("but_load_game", false)] {
                            if let Some(c) = d.win.root.find_mut(n) {
                                c.props.set("active", m2_ui::Value::Bool(on));
                            }
                        }
                        if let Some(c) = d.win.root.find_mut("but_restart_mission") {
                            c.props.set("visible", m2_ui::Value::Bool(false));
                        }
                        d.win.set_var("b_but_back2serverselect_vis", m2_ui::Value::Bool(true));
                        d.win.set_var("b_but_back2serverselect_act", m2_ui::Value::Bool(true));
                        if let Some(c) = d.win.root.find_mut("but_back2serverselect") {
                            c.props.set("visible", m2_ui::Value::Bool(true));
                            c.props.set("active", m2_ui::Value::Bool(true));
                        }
                    }
                    Kind::QuestLog => d.quests = Some(questlog::QuestLog::new(&g.world)),
                    Kind::Options => d.options = Some(optionswin::OptionsWin::new(&self.vfs, self.settings.clone(), &modes)),
                    _ => {}
                }
                d.refresh(&mut self.gui, &self.vfs);
                g.overlay = Some(d);
            }
            Err(e) => eprintln!("{name}: {e:#}"),
        }
    }

    /// Follow what an in-game window asks.
    fn overlay_act(&mut self, act: Act) {
        let mp = matches!(&self.screen, Screen::Game(g, _) if g.mp.is_some());
        if mp {
            match act {
                Act::OpenSave | Act::OpenLoad | Act::SaveAs(_) | Act::LoadSave(_) => return,
                // but_back2serverselect sends MissionRestartAction too.
                Act::Restart => return self.leave_mp(true),
                Act::MainMenu => return self.leave_mp(false),
                Act::Exit => return self.exit(),
                _ => {}
            }
        }
        match act {
            Act::None => {}
            Act::Close => {
                if let Screen::Game(g, _) = &mut self.screen {
                    // Save and Load go back to the in-game menu, which closes to the game.
                    let back = g.overlay.as_ref().is_some_and(|d| matches!(d.kind, Kind::Save | Kind::Load { .. }));
                    g.overlay = None;
                    if back {
                        self.overlay("MENU_INGAME");
                    }
                }
            }
            Act::OpenSave => self.overlay("SAVE_GAME"),
            Act::OpenLoad => self.overlay("LOAD_GAME"),
            Act::SaveAs(name) => {
                if self.save_game(Some(&name), SaveMethod::Named).is_some() {
                    if let Screen::Game(g, _) = &mut self.screen {
                        g.overlay = None;
                    }
                }
            }
            Act::LoadSave(e) => self.relaunch(Launch::Save(e)),
            Act::Restart => {
                if let Some(l) = self.current.clone() {
                    self.relaunch(l);
                }
            }
            Act::MainMenu | Act::Exit => {
                let exit = act == Act::Exit;
                if let Screen::Game(g, _) = &mut self.screen {
                    if let Some(d) = g.overlay.as_mut() {
                        d.ask_leave(&self.gui, &self.vfs, exit);
                    }
                }
            }
            Act::Leave(false) => self.leave_mission(),
            Act::Leave(true) => self.exit(),
            Act::Options(o) => self.options_act(o),
            Act::Open(name) => {
                if let Screen::Game(g, _) = &mut self.screen {
                    g.overlay = None;
                }
                self.overlay(&name);
            }
            _ => {}
        }
    }

    /// A hot key in the game (the profile's `key_bindings`, defaults as
    /// the game's own keys: docs/hud.md "Hot keys").
    fn game_key(&mut self, k: &Key) {
        use options::Bind as B;
        let Some(bind) = key_name(k).and_then(|n| self.settings.keys.bind_of(&n)) else { return };
        // 0x5cb380 / 0x5cb3c0 / 0x5cb440: no pause, speed, quick save or
        // load in a multiplayer game.
        if matches!(&self.screen, Screen::Game(g, _) if g.mp.is_some()) && matches!(bind, options::Bind::QuickSave | options::Bind::QuickLoad | options::Bind::Pause | options::Bind::SpeedUp | options::Bind::SpeedDown) {
            return;
        }
        match bind {
            // 0x626b30: F5 quick save (0x4ac480), F9 quick load (0x4abfb0).
            B::QuickSave => {
                self.save_game(None, SaveMethod::Quick);
            }
            B::QuickLoad => {
                let Screen::Game(g, _) = &self.screen else { return };
                let campaign = g.campaign.is_some();
                if let Some(e) = self.store.quick(campaign) {
                    self.relaunch(Launch::Save(e));
                }
            }
            B::QuestLog => self.overlay("QUEST_LOG"),
            _ => {
                let Screen::Game(g, _) = &mut self.screen else { return };
                match bind {
                    B::Pause => {
                        if let Some(c) = g.hud.toggle_pause() {
                            g.command(c);
                        }
                    }
                    // 0x626b30: + and − step the speed counter, which
                    // tells the switcher (0x5cb920) [O].
                    B::SpeedUp | B::SpeedDown => {
                        if let Some(s) = g.hud.step_speed(if bind == B::SpeedUp { 1 } else { -1 }) {
                            for c in g.hud.set_speed(s) {
                                g.command(c);
                            }
                        }
                    }
                    // 0x626b30: F and B both run SelectMyCastleAction
                        // (0x6241d0); only F then sends the camera event
                        // 0x6ad0f0 (0x435460) [O].
                    B::FocusPalace | B::BuildMenu => {
                        let c = g.castle();
                        g.sel = c;
                        if bind == B::FocusPalace {
                            g.focus(c);
                        } else {
                            g.hud.update(&g.world, g.sel);
                            g.hud.menu.group = "castle_build_guild".into();
                        }
                    }
                    B::FocusSelection => {
                        let s = g.sel;
                        g.focus(s);
                    }
                    B::Info => {
                        g.hud.update(&g.world, g.sel);
                        g.hud.toggle_card();
                    }
                    B::Visitors => {
                        if let Some(s) = g.sel {
                            g.hud.panels.card = Some((s, panels::Tab::Visitors));
                        }
                    }
                    B::FlagAttack | B::FlagProtect | B::FlagExplore | B::FlagFear => {
                        use m2_game::targets::flags::FlagKind as F;
                        let k = match bind {
                            B::FlagAttack => F::Attack,
                            B::FlagProtect => F::Protect,
                            B::FlagExplore => F::Explore,
                            _ => F::Fear,
                        };
                        g.hud.placing = None;
                        g.hud.spell_mode = None;
                        g.hud.flag_mode = Some(k);
                    }
                    B::Reward100 | B::Reward500 => {
                        let by = if bind == B::Reward100 { 100.0 } else { 500.0 };
                        let mine = g.sel.filter(|s| g.world.flags.iter().any(|f| f.id == *s && Some(f.kingdom) == g.world.player));
                        if let Some(flag) = mine {
                            g.command(Command::RaiseFlag { flag, by });
                        }
                    }
                    B::Recruit => {
                        if let Some(cmd) = g.recruit() {
                            g.command(cmd);
                        }
                    }
                    B::Lords => {
                        // L (0x6233f0): close the lords' list if open, else
                        // open it at the player's first Hall of Lords that
                        // can offer a lord (0x5c0050), selecting the hall [O].
                        if g.hud.bp.lords.is_some() {
                            g.hud.bp.lords = None;
                        } else {
                            let w = &g.world;
                            let can = w.player.is_some_and(|k| w.lords_present(k) < m2_game::lords::MAX_PRESENT && !w.lord_offers(k).is_empty());
                            let hall = w.ents.values().filter(|e| e.alive && !e.in_build && e.kingdom.is_some() && e.kingdom == w.player && e.def.name.eq_ignore_ascii_case("hall_of_lords")).map(|e| e.id).min();
                            if let (true, Some(h)) = (can, hall) {
                                g.sel = Some(h);
                                g.hud.bp.open_lords(h);
                            }
                        }
                    }
                    B::Graveyard => {
                        // G: the graveyard window of the player's first
                        // graveyard, or closed again.
                        let gy = g.world.ents.values().find(|e| e.alive && e.def.grave && e.kingdom.is_some() && e.kingdom == g.world.player).map(|e| e.id);
                        match gy {
                            Some(_) if g.hud.bp.graveyard.is_some() => g.hud.bp.graveyard = None,
                            Some(gy) => g.hud.bp.open_graveyard(gy),
                            None => {}
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    /// The display modes of the window's monitor (the options window's
    /// resolution list).
    fn modes(&self) -> Vec<(u32, u32)> {
        let Some(g) = &self.gfx else { return vec![self.opts.size] };
        let mon = g.window.current_monitor();
        let mut v: Vec<(u32, u32)> = mon.map(|m| m.video_modes().map(|v| (v.size().width, v.size().height)).collect()).unwrap_or_default();
        if v.is_empty() {
            v.push(self.size());
        }
        v
    }

    /// Apply options: volumes, windowed or full screen (borderless, as
    /// Alt+Enter), the window size when windowed, the health bar mode.
    /// Graphics options the renderer reads at load (grass, reflection)
    /// take effect with the next mission.
    fn apply_settings(&mut self) {
        let s = self.settings.clone();
        if let Some(a) = &self.audio {
            a.apply_options(&s.audio());
        }
        let full = s.fullscreen();
        if let Some(g) = &mut self.gfx {
            if full != self.fullscreen {
                g.window.set_fullscreen(display_mode(full));
            }
            let mode = present_mode(&s, full, &g.caps);
            if mode != g.config.present_mode {
                g.config.present_mode = mode;
                g.surface.configure(&g.device, &g.config);
            }
            if !full {
                if let Some((w, h)) = s.resolution() {
                    let _ = g.window.request_inner_size(winit::dpi::PhysicalSize::new(w, h));
                }
            }
        }
        self.fullscreen = full;
        if let Screen::Game(g, r) = &mut self.screen {
            g.bars_all = s.bars_mode() == options::BarsMode::All;
            g.show_emotions = s.bool("game_specific/show_emotions");
            apply_shadows(r, &s);
        }
    }

    fn options_act(&mut self, a: optionswin::OptionsAct) {
        use optionswin::OptionsAct as O;
        let accept = matches!(a, O::Accept(_));
        match a {
            O::None => {}
            O::Apply(s) => {
                self.settings = *s;
                self.apply_settings();
            }
            O::Accept(s) | O::Cancel(s) => {
                self.settings = *s;
                self.apply_settings();
                // Accept writes m2_options.set (0x60dd40); Cancel only
                // restores what the window opened with (0x60dd70).
                if accept {
                    if let Err(e) = self.settings.save(&self.store.profile) {
                        eprintln!("options: {e:#}");
                    }
                }
                // Back to the in-game menu it was opened from.
                if let Screen::Game(g, _) = &mut self.screen {
                    g.overlay = None;
                }
                self.overlay("MENU_INGAME");
            }
        }
    }

    /// After the aftermath window: a campaign level is complete (victory)
    /// and the campaign map shows what opened; a single mission goes back
    /// to the menu.
    fn proceed(&mut self) {
        let size = self.size();
        let Screen::Game(g, _) = &mut self.screen else { return };
        if g.mp.is_some() {
            return self.leave_mp(true);
        }
        let won = g.world.outcome == Some(true);
        let campaign = g.campaign.clone();
        let Some((cname, level)) = campaign else {
            self.leave_mission();
            return;
        };
        // A won level first shows the lords window (LordsTransferWindow);
        // its Proceed comes back here.
        if won && !g.lords_done {
            if g.lords.is_none() {
                match lords::LordsTransfer::open(&self.gui, &self.vfs, &g.world, self.store.lords(&cname), (size.0 as i32, size.1 as i32)) {
                    Ok(l) => {
                        g.lords = Some(l);
                        return;
                    }
                    Err(e) => eprintln!("lords window: {e:#}"),
                }
            } else {
                return;
            }
        }
        let all = m2_game::campaign::Campaign::all(&self.vfs);
        if let (true, Some(c)) = (won, all.iter().find(|c| c.name == cname)) {
            if let Some(i) = c.level(&level) {
                let mut p = self.store.campaign(c).unwrap_or_else(|| c.start());
                // Every won level completes with result 3, gold: the
                // victory handlers 0x5a2d00 / 0x62d010 pass 3 to
                // CompleteLevel 0x760920 → MakeComplete 0x759d70; the game
                // computes no silver or bronze [O].
                c.complete(&mut p, i, 3, &|_| true);
                if let Err(e) = self.store.set_campaign(c, &p) {
                    eprintln!("campaign progress: {e:#}");
                }
            }
        }
        self.leave_mission();
        if let Screen::Menu(m) = &mut self.screen {
            if let Err(e) = m.open_campaign_map(&mut self.gui, &self.vfs, &cname) {
                eprintln!("{e:#}");
            }
        }
    }

    fn mouse(&mut self, input: Input, world_click: Option<(f32, f32)>) {
        let (w, h) = self.size();
        // The loading screen takes the mouse until Start.
        if let Some((l, _)) = &mut self.load_scr {
            if matches!(self.screen, Screen::Game(..)) {
                if l.input(input) {
                    self.start_from_load_screen();
                }
                return;
            } else if matches!(self.screen, Screen::Loading(..)) {
                return;
            }
        }
        if let Screen::Launcher(l) = &mut self.screen {
            match l.input((w as i32, h as i32), input) {
                Some(launcher::Pick::Edition(e)) => self.start_edition(e),
                Some(launcher::Pick::Quit) => self.screen = Screen::Start,
                None => {}
            }
            return;
        }
        match &mut self.screen {
            Screen::Menu(m) => {
                let (evs, act) = m.input(&mut self.gui, &self.vfs, input);
                self.sounds(&evs);
                self.menu_act(act);
            }
            Screen::Game(g, _) if g.overlay.is_some() => {
                let store = self.store.clone();
                let Some(d) = g.overlay.as_mut() else { return };
                let (evs, act) = d.input(&mut self.gui, &self.vfs, &store, input);
                self.sounds(&evs);
                self.overlay_act(act);
            }
            // A cinematic locks the player's input (m2LockGuiInput 1).
            Screen::Game(g, _) if g.cinema.locked() => {}
            Screen::Game(g, _) if g.lords.is_some() && !g.boxes.open() => {
                let Some(mut l) = g.lords.take() else { return };
                match l.input(&self.gui, &self.vfs, &mut g.world, input) {
                    lords::Act::None => g.lords = Some(l),
                    lords::Act::ConfirmBack => {
                        g.boxes.push(msgbox::Message { title: "#uiLordErrorHeader".into(), text: "#uiLordError".into(), picture: String::new(), waits: false });
                        g.lords = Some(l);
                    }
                    lords::Act::Back => self.overlay_act(Act::Restart),
                    lords::Act::Proceed => {
                        let roster = l.commit(&g.world);
                        if let Some((c, _)) = &g.campaign {
                            if let Err(e) = self.store.set_lords(c, &roster) {
                                eprintln!("lords: {e:#}");
                            }
                        }
                        g.lords_done = true;
                        self.proceed();
                    }
                }
            }
            // The sync-restore question takes every mouse event.
            Screen::Game(g, _) if g.sync.is_some() => {
                let act = g.sync.as_mut().map_or(syncdlg::SyncAct::None, |d| d.input(input));
                g.sync_answer(act);
            }
            // A message box takes every mouse event.
            Screen::Game(g, _) if g.boxes.open() => {
                if let Some(m) = g.boxes.input(&self.gui, &self.vfs, input) {
                    g.sound.message_box_closed();
                    if m.waits {
                        g.command(Command::CloseMessage);
                    }
                }
            }
            Screen::Game(g, _) => {
                // A ScrollText's or a list's bar under the mouse takes the event.
                let bar = self.gui.scroll_bar_input(&self.vfs, &mut g.hud.win, input);
                let (evs, over) = if bar { (Vec::new(), true) } else { g.hud.input(input) };
                let acts: Vec<HudAction> = evs.iter().map(|e| g.hud.action(e)).collect();
                let menu = acts.contains(&HudAction::Menu);
                let quests = acts.contains(&HudAction::QuestLog);
                let proceed = acts.contains(&HudAction::Proceed);
                let replay = acts.contains(&HudAction::Replay);
                for a in acts {
                    match a {
                        HudAction::TogglePause => {
                            if let Some(c) = g.hud.toggle_pause() {
                                g.command(c);
                            }
                        }
                        HudAction::Speed(s) => {
                            if g.mp.is_none() {
                                for c in g.hud.set_speed(s) {
                                    g.command(c);
                                }
                            }
                        }
                        HudAction::Minimap => {
                            let (x, y) = (self.cursor.0 as i32, self.cursor.1 as i32);
                            if let Some((wx, wy)) = g.hud.minimap_to_world(x, y) {
                                g.look_at(wx, wy);
                            }
                        }
                        HudAction::FocusSelection => {
                            let s = g.sel;
                            g.focus(s);
                        }
                        HudAction::FocusCastle => {
                            let c = g.castle();
                            g.sel = c;
                            g.focus(c);
                        }
                        HudAction::Build { .. } | HudAction::CancelBuild | HudAction::CreateFlag(_) | HudAction::Command(_) | HudAction::Building { .. } | HudAction::Panel { .. } | HudAction::BeginSpell(_) => g.hud_action(&a),
                        HudAction::Select { id, focus } => {
                            g.sel = Some(id);
                            if focus {
                                g.focus(Some(id));
                            }
                        }
                        HudAction::LookAt(x, y) => g.look_at(x, y),
                        HudAction::LogFocus(id) => {
                            g.sel = Some(id);
                            g.log_focus(Some(id));
                        }
                        HudAction::QuestLog | HudAction::Menu | HudAction::Proceed | HudAction::Replay | HudAction::None => {}
                    }
                }
                if !over {
                    match input {
                        Input::Move { x, y } => g.hover(x as f32, y as f32, w, h),
                        Input::Down { button: UiButton::Right, .. } => {
                            g.cancel();
                        }
                        _ => {}
                    }
                }
                if let (false, Some((x, y))) = (over, world_click) {
                    g.world_click(x, y, w, h);
                }
                self.sounds(&evs);
                // The in-game menu button opens MENU_INGAME, as Escape.
                if menu {
                    self.overlay("MENU_INGAME");
                } else if quests {
                    self.overlay("QUEST_LOG");
                } else if proceed {
                    self.proceed();
                } else if replay {
                    self.overlay_act(Act::Restart);
                }
            }
            _ => {}
        }
    }

    /// Follow what the menu asks.
    fn menu_act(&mut self, act: MenuAction) {
        match act {
            MenuAction::Launch(l) => {
                let Screen::Menu(m) = std::mem::replace(&mut self.screen, Screen::Start) else { return };
                let (w, h) = self.size();
                let what = loadscr_what(&self.vfs, &self.gui, &l);
                let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.subsec_nanos());
                self.load_scr = loadscr::LoadScreen::new(&self.gui, &self.vfs, &what, (w as i32, h as i32), seed).map(|s| (s, false));
                self.screen = Screen::Loading(m, l);
            }
            MenuAction::Exit => self.exit(),
            MenuAction::Options(o) => self.options_act(o),
            MenuAction::None => {}
        }
    }

    /// Leave the program; a multiplayer game or room is left first (BYE).
    fn exit(&mut self) {
        match &mut self.screen {
            Screen::Game(g, _) => {
                if let Some(n) = &mut g.mp {
                    n.close();
                }
            }
            Screen::Menu(m) | Screen::Loading(m, _) => {
                if let Some(mut n) = m.take_net() {
                    n.close();
                }
            }
            Screen::Start | Screen::Launcher(_) => {}
        }
        self.screen = Screen::Start;
    }

    /// Leave a multiplayer game: back to the room (`room`), else to the
    /// main menu with the network closed.
    fn leave_mp(&mut self, room: bool) {
        let net = match &mut self.screen {
            Screen::Game(g, _) => g.mp.take(),
            _ => None,
        };
        let Some(mut net) = net else {
            self.leave_mission();
            return;
        };
        if !room {
            net.close();
            self.leave_mission();
            return;
        }
        net.leave();
        self.leave_mission();
        if let Screen::Menu(m) = &mut self.screen {
            m.open_room(&mut self.gui, &self.vfs, net);
        }
    }

    /// Start on the loading screen over a loaded game (`StartGameProcess`
    /// 0x407ae0 via 0x408190). For a fresh mission this resets the main game
    /// window (0x623910), whose entity-card refresh (0x5d95f0 -> 0x5d9540)
    /// gives the HUD tax counters their first sync: the local kingdom's duty
    /// and collect minimums become 25 / 10 (`World::sync_hud_caps`) [R r54,
    /// 13_giant_ogre: listener 0x5d9430 at game t=0, 0.46 s after the click,
    /// via 0x40819c -> 0x623aad -> 0x5d95f8; r53b: minimum 10 from 0.134 s].
    /// 0x623910 returns before the refresh when `0x77a270(2,0)` is false; it
    /// passed in 13 and 12_tradepost [R r54, r57], what it tests is not known
    /// [I]. A loaded save keeps its minimums: the game's refresh after a quick
    /// load fired no listener [R r57] (saved with the kingdom, STATE_VERSION
    /// 45). Multiplayer is not recorded [U].
    fn start_from_load_screen(&mut self) {
        self.load_scr = None;
        self.frame_at = std::time::Instant::now();
        if std::mem::take(&mut self.start_caps) {
            if let Screen::Game(g, _) = &mut self.screen {
                g.world.sync_hud_caps();
            }
        }
    }

    /// Drop the mission and show the main menu, with a fresh sound engine so
    /// the mission's music and ambience stop.
    fn leave_mission(&mut self) {
        self.load_scr = None;
        self.start_caps = false;
        if self.audio.is_some() {
            self.audio = None;
            self.audio = audio::Audio::new(self.vfs.clone());
        }
        let name = self.opts.menu.clone();
        self.screen = match self.open_menu(&name) {
            Some(m) => Screen::Menu(m),
            None => Screen::Start,
        };
    }

    /// The launcher's pick: mount that edition, load its interface and
    /// options, and open the main menu.
    fn start_edition(&mut self, e: Edition) {
        let vfs = match Vfs::mount_install(&self.game, e) {
            Ok(v) => Arc::new(v),
            Err(err) => {
                eprintln!("mounting {e:?}: {err:#}");
                self.screen = Screen::Start;
                return;
            }
        };
        let gui = match Gui::load(&vfs) {
            Ok(g) => g,
            Err(err) => {
                eprintln!("loading the interface: {err:#}");
                self.screen = Screen::Start;
                return;
            }
        };
        self.opts.edition = e;
        self.vfs = vfs;
        self.gui = gui;
        self.settings = options::Settings::load(&self.vfs, &self.store.profile);
        if self.audio.is_some() {
            self.audio = audio::Audio::new(self.vfs.clone());
            if let Some(a) = &self.audio {
                a.apply_options(&self.settings.audio());
            }
        }
        let name = self.opts.menu.clone();
        self.screen = self.open_menu(&name).map(Screen::Menu).unwrap_or(Screen::Start);
        self.frame_at = std::time::Instant::now();
    }

    /// The game cursor for the screen and what the player is doing
    /// (cursor.rs).
    fn cursor_name(&self) -> &'static str {
        if self.load_scr.as_ref().is_some_and(|l| !l.0.ready) || matches!(self.screen, Screen::Loading(..)) {
            return "busy";
        }
        let Screen::Game(g, _) = &self.screen else { return "default" };
        if g.hud.spell_mode.is_some() {
            return "cursor_magic";
        }
        if let Some(k) = g.hud.flag_mode {
            use m2_game::targets::flags::FlagKind;
            return match k {
                FlagKind::Attack => "cursor_flag_attack",
                FlagKind::Protect => "cursor_flag_protect",
                FlagKind::Fear => "cursor_flag_fear",
                FlagKind::Explore => "cursor_flag_explore",
            };
        }
        if g.hovered.is_some() {
            return "pick";
        }
        "default"
    }

    fn redraw(&mut self) {
        // The loading screen is drawn once before the load blocks.
        let wait = matches!(self.screen, Screen::Loading(..)) && self.load_scr.as_ref().is_some_and(|l| !l.1);
        if let Some(l) = &mut self.load_scr {
            l.1 = true;
        }
        if let (Screen::Loading(..), false) = (&self.screen, wait) {
            let Screen::Loading(mut m, launch) = std::mem::replace(&mut self.screen, Screen::Start) else { unreachable!() };
            if let Launch::Multiplayer { .. } = launch {
                self.mp_net = m.take_net();
            }
            let mp = matches!(launch, Launch::Multiplayer { .. });
            self.start_caps = matches!(launch, Launch::Map { .. });
            self.screen = match self.load_game(&launch) {
                Some(s) => {
                    if let Some((l, _)) = &mut self.load_scr {
                        if mp {
                            l.waiting(&self.gui);
                        } else {
                            l.loaded();
                        }
                    }
                    s
                }
                None => {
                    self.load_scr = None;
                    if let Some(n) = self.mp_back.take() {
                        m.open_room(&mut self.gui, &self.vfs, n);
                    }
                    Screen::Menu(m)
                }
            };
            self.frame_at = std::time::Instant::now();
        }
        // The multiplayer room: the network, and a game starting.
        if let Screen::Menu(m) = &mut self.screen {
            let act = m.poll(&mut self.gui, &self.vfs);
            if act != MenuAction::None {
                self.menu_act(act);
            }
        }
        // A multiplayer game: what the network said; the loading screen
        // goes once every machine has loaded and the session runs.
        if let Screen::Game(g, _) = &mut self.screen {
            g.mp_notes(&self.gui);
            let running = g.mp.as_ref().is_some_and(|n| n.session.as_ref().is_none_or(|s| s.state() != &m2_net::lockstep::State::Lobby));
            if running && self.load_scr.as_ref().is_some_and(|l| !l.0.ready) {
                self.load_scr = None;
                self.frame_at = std::time::Instant::now();
            }
        }
        let now = std::time::Instant::now();
        let ms = now.duration_since(self.frame_at).as_millis().min(1000) as u32;
        self.frame_at = now;
        // Interface show/hide fades run on the shown frames' time (shots
        // never advance it, so their fades complete at once).
        self.gui.advance(ms);
        let cursor_name = self.cursor_name();
        let Some(g) = self.gfx.as_mut() else { return };
        let frame = match g.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(f) | wgpu::CurrentSurfaceTexture::Suboptimal(f) => f,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                g.surface.configure(&g.device, &g.config);
                return;
            }
            _ => return,
        };
        let view = frame.texture.create_view(&Default::default());
        let (w, h) = (g.config.width, g.config.height);
        g.painter.size = (w, h);
        if let Some((l, _)) = &mut self.load_scr {
            if !matches!(self.screen, Screen::Menu(_) | Screen::Start) {
                l.advance(&self.gui, ms as f64 / 1000.0);
                let list = l.draw(&mut self.gui, &self.vfs);
                let mut list = list;
                list.cmds.extend(self.cursors.cmd(&self.vfs, cursor_name, self.cursor, (w, h), |k, img| g.painter.update_image(k, img)));
                g.painter.paint(&list, &self.gui.store);
                let mut enc = g.device.create_command_encoder(&Default::default());
                g.painter.render(&mut enc, &view, g.config.format, Some(wgpu::Color::BLACK));
                g.queue.submit([enc.finish()]);
                if let Some(pass) = g.gamma.as_mut() {
                    let mut enc = g.device.create_command_encoder(&Default::default());
                    pass.apply(&g.device, &g.queue, &mut enc, &frame.texture, &display_gamma(&self.settings));
                    g.queue.submit([enc.finish()]);
                }
                g.queue.present(frame);
                return;
            }
        }
        match &mut self.screen {
            Screen::Menu(m) | Screen::Loading(m, _) => {
                self.movie_sounds[0].feed(m.player_mut(), self.audio.as_ref());
                self.movie_sounds[1].feed(None, self.audio.as_ref());
                self.movie_sounds[2].feed(None, self.audio.as_ref());
                if m.advance(ms as f64 / 1000.0) {
                    if let Some(f) = m.picture() {
                        g.painter.update_image("movie", f);
                    }
                }
                let list = m.draw(&mut self.gui, &self.vfs);
                let mut list = list;
                list.cmds.extend(self.cursors.cmd(&self.vfs, cursor_name, self.cursor, (w, h), |k, img| g.painter.update_image(k, img)));
                g.painter.paint(&list, &self.gui.store);
                let mut enc = g.device.create_command_encoder(&Default::default());
                g.painter.render(&mut enc, &view, g.config.format, Some(wgpu::Color::BLACK));
                g.queue.submit([enc.finish()]);
            }
            Screen::Game(gm, r) => {
                gm.frame(ms.max(1));
                if let Some(room) = gm.mp_exit.take() {
                    // The multiplayer game is over for us (sync restore
                    // refused or given up, the host gone).
                    return self.leave_mp(room);
                }
                let events = std::mem::take(&mut gm.events);
                let started = std::mem::take(&mut gm.visuals.started);
                if let Some(a) = &self.audio {
                    // The listener first: 3-D sounds beyond their folder's
                    // range from it do not start.
                    a.listener(gm.cam.cam.eye(), gm.cam.cam.target);
                    let eye = gm.cam.cam.eye().to_array();
                    let view = sound::View { world: &gm.world, models: &gm.models, eye, selected: gm.sel };
                    let ws = &mut gm.sound;
                    a.engine(|e| {
                        ws.frame(e, &view, &events);
                        ws.effect_sounds(e, &started);
                    });
                }
                for ev in events {
                    gm.hud.panels.log_event(&self.gui, &gm.world, &ev);
                    for key in std::mem::take(&mut gm.hud.panels.voices) {
                        if let Some(a) = &self.audio {
                            let ws = &mut gm.sound;
                            a.engine(|e| ws.voice(e, &key));
                        }
                    }
                    match ev {
                        Event::Message(key) => {
                            let now = gm.world.now();
                            gm.hud.advise(&self.gui, &key, now);
                        }
                        Event::Music { tracks, pause_min, pause_max } => {
                            if let Some(a) = &self.audio {
                                a.game_music(tracks, pause_min, pause_max);
                            }
                        }
                        Event::MusicAction { track, fade_in, fade_out } => {
                            if let Some(a) = &self.audio {
                                a.action_music(&track, fade_in, fade_out);
                            }
                        }
                        Event::Ambient(name) => {
                            if let Some(a) = &self.audio {
                                a.ambient(&name);
                            }
                        }
                        Event::MissionEnd { victory } => {
                            // The game pauses under the aftermath window;
                            // a multiplayer game goes on (0x62e980 hides
                            // Replay there).
                            if gm.mp.is_none() {
                                gm.command(Command::Pause(true));
                            }
                            let cols = gm.aftermath_columns();
                            if let Err(e) = gm.hud.finish(&self.gui, &self.vfs, victory, &cols, gm.mp.is_some()) {
                                eprintln!("aftermath: {e:#}");
                            }
                        }
                        Event::Quest { title, state, .. } => {
                            let what = match state {
                                None => "quest",
                                Some(true) => "quest done",
                                Some(false) => "quest failed",
                            };
                            eprintln!("{what}: {}", self.gui.loc.resolve(&title));
                        }
                        Event::Unsupported(what) => eprintln!("mission script: {what} is not carried out yet"),
                        _ => {}
                    }
                }
                gm.hud.update(&gm.world, gm.sel);
                gm.upload(r);
                r.render(&view, g.config.format, w, h, &gm.view(w, h));
                if let Some(img) = gm.boxes.advance(ms as f64 / 1000.0) {
                    g.painter.update_image(msgbox::VIDEO_KEY, img);
                }
                if let Some(img) = gm.hud.advance_movie(ms as f64 / 1000.0) {
                    g.painter.update_image(hud::AFTERMATH_MOVIE, img);
                }
                self.movie_sounds[0].feed(None, self.audio.as_ref());
                self.movie_sounds[1].feed(gm.boxes.player_mut(), self.audio.as_ref());
                self.movie_sounds[2].feed(gm.hud.aftermath_movie.as_mut().map(|m| &mut m.0), self.audio.as_ref());
                let list = gm.hud_list(&mut self.gui);
                if let Some((img, _)) = &gm.hud.minimap_fog {
                    g.painter.update_image("minimap_fog", img);
                }
                let mut list = list;
                list.cmds.extend(self.cursors.cmd(&self.vfs, cursor_name, self.cursor, (w, h), |k, img| g.painter.update_image(k, img)));
                g.painter.paint(&list, &self.gui.store);
                let mut enc = g.device.create_command_encoder(&Default::default());
                g.painter.render(&mut enc, &view, g.config.format, None);
                g.queue.submit([enc.finish()]);
            }
            Screen::Launcher(l) => {
                let list = l.draw((w as i32, h as i32));
                let mut list = list;
                list.cmds.extend(self.cursors.cmd(&self.vfs, cursor_name, self.cursor, (w, h), |k, img| g.painter.update_image(k, img)));
                g.painter.paint(&list, &self.gui.store);
                let mut enc = g.device.create_command_encoder(&Default::default());
                g.painter.render(&mut enc, &view, g.config.format, Some(wgpu::Color::BLACK));
                g.queue.submit([enc.finish()]);
            }
            Screen::Start => {}
        }
        if let Some(a) = &self.audio {
            a.update(ms as f32 / 1000.0);
        }
        if let Some(pass) = g.gamma.as_mut() {
            let mut enc = g.device.create_command_encoder(&Default::default());
            pass.apply(&g.device, &g.queue, &mut enc, &frame.texture, &display_gamma(&self.settings));
            g.queue.submit([enc.finish()]);
        }
        g.queue.present(frame);
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.gfx.is_some() {
            return;
        }
        let Some(instance) = self.instance.take() else { return };
        let (w, h) = self.opts.size;
        let attrs = Window::default_attributes()
            .with_title("Majesty 2 (m2native)")
            .with_inner_size(winit::dpi::PhysicalSize::new(w, h))
            .with_fullscreen(display_mode(self.fullscreen));
        let window = Arc::new(el.create_window(attrs).expect("window"));
        // The game draws its own cursor (cursor.rs).
        window.set_cursor_visible(false);
        let surface = instance.create_surface(window.clone()).expect("surface");
        let g = match pollster::block_on(gpu::Gpu::new(instance, Some(&surface))) {
            Ok(g) => g,
            Err(e) => {
                eprintln!("{e:#}");
                el.exit();
                return;
            }
        };
        let size = window.inner_size();
        let mut config = surface.get_default_config(&g.adapter, size.width.max(1), size.height.max(1)).expect("surface config");
        // Shading is in gamma space like the original: present without sRGB encoding.
        let caps = surface.get_capabilities(&g.adapter);
        if let Some(f) = caps.formats.iter().find(|f| f.remove_srgb_suffix() == **f) {
            config.format = *f;
        }
        config.present_mode = present_mode(&self.settings, self.fullscreen, &caps);
        let gamma = caps.usages.contains(wgpu::TextureUsages::COPY_SRC).then(|| {
            config.usage |= wgpu::TextureUsages::COPY_SRC;
            m2_render::gamma::GammaPass::new(&g.device, config.format)
        });
        surface.configure(&g.device, &config);
        let painter = UiPainter::new(g.device.clone(), g.queue.clone());
        self.gfx = Some(Gfx { window, surface, config, device: g.device, queue: g.queue, painter, gamma, caps });
        if let Some(l) = self.launcher.take() {
            for (k, img) in l.images() {
                self.gui.store.images.insert(k.clone(), img.clone());
            }
            self.screen = Screen::Launcher(l);
            self.frame_at = std::time::Instant::now();
            return;
        }
        let next = match self.opts.map.clone() {
            // `--map` goes straight into the mission.
            Some(map) => self.load_game(&Launch::Map { map, campaign: None }),
            None => {
                let name = self.opts.menu.clone();
                self.open_menu(&name).map(Screen::Menu)
            }
        };
        match next {
            Some(s) => self.screen = s,
            None => {
                el.exit();
                return;
            }
        }
        self.frame_at = std::time::Instant::now();
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        if matches!(self.screen, Screen::Start) && self.gfx.is_some() {
            el.exit();
            return;
        }
        match event {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::Resized(s) => {
                let Some(g) = self.gfx.as_mut() else { return };
                g.config.width = s.width.max(1);
                g.config.height = s.height.max(1);
                g.surface.configure(&g.device, &g.config);
                let (w, h) = (g.config.width as i32, g.config.height as i32);
                if let Some((l, _)) = &mut self.load_scr {
                    l.resize(w as i32, h as i32);
                }
                match &mut self.screen {
                    Screen::Menu(m) | Screen::Loading(m, _) => m.resize(w, h),
                    Screen::Game(gm, _) => {
                        gm.hud.resize(w, h);
                        if let Some(d) = &mut gm.overlay {
                            d.resize(w, h);
                        }
                    }
                    Screen::Start | Screen::Launcher(_) => {}
                }
                g.window.request_redraw();
            }
            // Activation (WM_ACTIVATE → eEvent 0x12 → MainGameWindow
            // 0x625060): pause or skip the cut-scene, game::focus_changed.
            WindowEvent::Focused(active) => {
                let auto_pause = self.settings.bool("game_specific/auto_pause");
                if let Screen::Game(g, _) = &mut self.screen {
                    g.activation_changed(active, auto_pause);
                }
            }
            WindowEvent::ModifiersChanged(m) => {
                self.modifiers = m.state();
                // Holding Alt shows every health bar (0x628570).
                if let Screen::Game(g, _) = &mut self.screen {
                    g.bars_alt = self.modifiers.alt_key();
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                if let (Some(MouseButton::Middle | MouseButton::Right), Some((lx, ly)), Screen::Game(g, _)) = (self.drag, self.last, &mut self.screen) {
                    if g.cinema.locked() {
                        return;
                    }
                    g.cam.cam.rotate_pixels((position.x - lx) as f32, (position.y - ly) as f32);
                }
                self.last = Some((position.x, position.y));
                self.cursor = (position.x, position.y);
                self.mouse(Input::Move { x: position.x as i32, y: position.y as i32 }, None);
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let (x, y) = (self.cursor.0 as i32, self.cursor.1 as i32);
                let down = state == ElementState::Pressed;
                self.drag = down.then_some(button);
                self.last = None;
                if let Some(b) = ui_button(button) {
                    let input = if down { Input::Down { x, y, button: b } } else { Input::Up { x, y, button: b } };
                    let click = (down && button == MouseButton::Left).then_some((x as f32, y as f32));
                    self.mouse(input, click);
                }
            }
            WindowEvent::MouseWheel { delta, .. } if self.drag != Some(MouseButton::Middle) => {
                let notches = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y.round() as i32,
                    MouseScrollDelta::PixelDelta(p) => (p.y / 120.0).round() as i32,
                };
                match &mut self.screen {
                    Screen::Game(g, _) => match &mut g.overlay {
                        Some(d) => d.wheel(&mut self.gui, &self.vfs, notches),
                        None if g.cinema.locked() => {}
                        // A ScrollText, or a list with a scroll bar, under the mouse takes
                        // the wheel (0x7e0330).
                        None if self.gui.wheel_scroll_hovered(&self.vfs, &mut g.hud.win, notches) => {}
                        None => g.cam.cam.zoom_wheel(notches, self.modifiers.control_key(), self.modifiers.shift_key()),
                    },
                    Screen::Menu(m) => m.wheel(&mut self.gui, &self.vfs, notches),
                    _ => {}
                }
            }
            WindowEvent::KeyboardInput { event, .. } => {
                let down = event.state == ElementState::Pressed;
                let key = match &event.logical_key {
                    Key::Named(NamedKey::ArrowUp) => Some(0),
                    Key::Named(NamedKey::ArrowDown) => Some(1),
                    Key::Named(NamedKey::ArrowLeft) => Some(2),
                    Key::Named(NamedKey::ArrowRight) => Some(3),
                    Key::Character(c) => ["w", "s", "a", "d"].iter().position(|k| c.eq_ignore_ascii_case(k)).map(|i| i + 4),
                    _ => None,
                };
                if let Some(k) = key {
                    self.keys[k] = down;
                    if let Screen::Game(g, _) = &mut self.screen {
                        // 0x4cb950: the arrows with `cam_enableArrows`; WASD
                        // with `cam_enableWASD` and only while GAME_WINDOW is
                        // the top window (0x61f7f0) [O] — here no overlay
                        // and the chat not being typed in [I]. Up wins over
                        // Down and Left over Right (if / else if).
                        let c = &g.cam.cam.cfg;
                        let arrows = c.enable_arrows;
                        let wasd = c.enable_wasd && g.overlay.is_none() && g.hud.chat.mode != 2;
                        let held = |i: usize| (arrows && self.keys[i]) || (wasd && self.keys[i + 4]);
                        let fwd = if held(0) { 1 } else if held(1) { -1 } else { 0 };
                        let right = if held(2) { -1 } else if held(3) { 1 } else { 0 };
                        g.cam.cam.set_scroll_keys(fwd, right);
                    }
                }
                if !down {
                    return;
                }
                if let (Key::Named(NamedKey::Enter), true, false) = (&event.logical_key, self.modifiers.alt_key(), event.repeat) {
                    self.fullscreen = !self.fullscreen;
                    if let Some(g) = &self.gfx {
                        g.window.set_fullscreen(display_mode(self.fullscreen));
                    }
                    return;
                }
                // Typed text goes to the window with a name box (SAVE_GAME).
                let typed = match &event.logical_key {
                    Key::Named(NamedKey::Backspace) => Some("\u{8}".to_owned()),
                    Key::Named(NamedKey::Enter) => Some("\r".to_owned()),
                    // The edit boxes' cursor keys (0x7cf0f0).
                    Key::Named(NamedKey::ArrowLeft) => Some(m2_ui::edit::KEY_LEFT.to_string()),
                    Key::Named(NamedKey::ArrowRight) => Some(m2_ui::edit::KEY_RIGHT.to_string()),
                    Key::Named(NamedKey::Home) => Some(m2_ui::edit::KEY_HOME.to_string()),
                    Key::Named(NamedKey::End) => Some(m2_ui::edit::KEY_END.to_string()),
                    Key::Named(NamedKey::Delete) => Some(m2_ui::edit::KEY_DELETE.to_string()),
                    // Ctrl+V and Shift+Insert paste the clipboard's text
                    // (0x7cf0f0: CF_TEXT); nothing when it holds none.
                    Key::Named(NamedKey::Insert) if self.modifiers.shift_key() => clipboard_paste(),
                    Key::Character(c) if self.modifiers.control_key() && c.eq_ignore_ascii_case("v") => clipboard_paste(),
                    _ => event.text.as_ref().map(|t| t.to_string()),
                };
                // The loading screen over the loaded game: Enter or Space
                // starts it.
                if let (Some((l, _)), Screen::Game(..)) = (&self.load_scr, &self.screen) {
                    if l.ready && matches!(event.logical_key, Key::Named(NamedKey::Enter | NamedKey::Space)) {
                        self.start_from_load_screen();
                    }
                    return;
                }
                // The multiplayer chat: Escape closes its edit box, typed
                // text goes there while it is open, Enter opens it (0x61f760)
                // [I: the key].
                if let Screen::Game(g, _) = &mut self.screen {
                    if g.mp.is_some() && g.overlay.is_none() {
                        if g.hud.chat.mode == 2 && matches!(event.logical_key, Key::Named(NamedKey::Escape)) {
                            g.hud.chat.close();
                            return;
                        }
                        if let Some(t) = &typed {
                            if g.hud.chat.key(t) {
                                return;
                            }
                        }
                        if matches!(event.logical_key, Key::Named(NamedKey::Enter)) && !g.boxes.open() && !g.cinema.locked() {
                            g.hud.chat.toggle();
                            return;
                        }
                    }
                }
                // Tab moves the focus of an open in-game window (0x7942d0 →
                // 0x793e10) [O].
                if matches!(event.logical_key, Key::Named(NamedKey::Tab)) {
                    if let Screen::Game(g, _) = &mut self.screen {
                        if let Some(d) = g.overlay.as_mut().filter(|d| d.kind != Kind::Save) {
                            d.win.focus_next();
                            return;
                        }
                    }
                }
                if let Some(t) = typed {
                    match &mut self.screen {
                        Screen::Game(g, _) if g.overlay.as_ref().is_some_and(|d| d.kind == Kind::Save) => {
                            let d = g.overlay.as_mut().unwrap();
                            let act = d.key_text(&mut self.gui, &self.vfs, &t);
                            self.overlay_act(act);
                            return;
                        }
                        Screen::Menu(m) => {
                            let a = m.text(&mut self.gui, &self.vfs, &t);
                            self.menu_act(a);
                            return;
                        }
                        _ => {}
                    }
                }
                // The options window: Escape cancels, Enter accepts; the
                // quest log closes on Enter, Escape and its own key (0x60a280).
                let opts_dlg = match &self.screen {
                    Screen::Game(g, _) => g.overlay.as_ref().and_then(|d| d.options.as_ref()),
                    Screen::Menu(m) => m.dlg.options.as_ref(),
                    _ => None,
                };
                let enter = matches!(event.logical_key, Key::Named(NamedKey::Enter));
                if let (Some(o), true) = (opts_dlg, enter || matches!(event.logical_key, Key::Named(NamedKey::Escape))) {
                    let a = o.key(enter);
                    if let Screen::Menu(m) = &mut self.screen {
                        m.open(&mut self.gui, &self.vfs, "MENU_MAIN").ok();
                    }
                    self.options_act(a);
                    return;
                }
                let quest_log = matches!(&self.screen, Screen::Game(g, _) if g.overlay.as_ref().is_some_and(|d| d.kind == Kind::QuestLog));
                if quest_log && (enter || key_name(&event.logical_key).is_some_and(|k| self.settings.keys.bind_of(&k) == Some(options::Bind::QuestLog))) {
                    self.overlay_act(Act::Close);
                    return;
                }
                let in_overlay = matches!(&self.screen, Screen::Game(g, _) if g.overlay.is_some());
                if let (Screen::Game(g, _), false) = (&mut self.screen, in_overlay) {
                    let skip_key = matches!(event.logical_key, Key::Named(NamedKey::Escape | NamedKey::Enter | NamedKey::Space));
                    // CSSManager 0x551950: Escape (1), Enter (0x1c) or Space
                    // (0x39) skips the cinematic; other keys do nothing.
                    if g.cinema.locked() {
                        if skip_key && !event.repeat {
                            g.command(Command::SkipCinematic);
                        }
                        return;
                    }
                    if g.boxes.open() && matches!(event.logical_key, Key::Named(NamedKey::Escape | NamedKey::Enter)) {
                        g.close_box();
                        return;
                    }
                }
                match (&mut self.screen, &event.logical_key) {
                    // Escape closes the window over the game, else opens MENU_INGAME.
                    (Screen::Game(..), Key::Named(NamedKey::Escape)) if in_overlay => self.overlay_act(Act::Close),
                    // A building window (graveyard, party, lords) closes first.
                    (Screen::Game(g, _), Key::Named(NamedKey::Escape)) if g.hud.bp.any_open() => {
                        if let crate::bpanels::PanelAction::Command(c) = g.hud.bp.close_top() {
                            g.command(c);
                        }
                    }
                    (Screen::Game(..), Key::Named(NamedKey::Escape)) => self.overlay("MENU_INGAME"),
                    (Screen::Menu(m), Key::Named(NamedKey::Escape)) => {
                        if m.back(&mut self.gui, &self.vfs) {
                            el.exit();
                        }
                    }
                    (Screen::Game(g, _), Key::Named(NamedKey::Home)) if !in_overlay => {
                        let c = g.castle();
                        g.sel = c;
                        g.focus(c);
                    }
                    (Screen::Game(..), k) if !in_overlay => {
                        let k = k.clone();
                        self.game_key(&k);
                    }
                    _ => {}
                }
            }
            WindowEvent::RedrawRequested => self.redraw(),
            _ => {}
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        if matches!(self.screen, Screen::Start) && self.gfx.is_some() {
            el.exit();
            return;
        }
        if let Some(g) = &self.gfx {
            g.window.request_redraw();
        }
    }
}

#[cfg(test)]
mod aa_tests {
    #[test]
    fn antialiasing_modes() {
        assert_eq!(super::antialiasing_samples("none"), 1);
        assert_eq!(super::antialiasing_samples("\"4x\""), 4);
        assert_eq!(super::antialiasing_samples("4x"), 4);
        assert_eq!(super::antialiasing_samples("8x"), 8);
        assert_eq!(super::antialiasing_samples("nonmaskable"), 1);
        assert_eq!(super::antialiasing_samples("32x"), 1);
        // The renderer draws the largest supported count at or below.
        assert_eq!(m2_render::gpu::supported_samples(8, &[2, 4]), 4);
        assert_eq!(m2_render::gpu::supported_samples(3, &[4]), 1);
        assert_eq!(m2_render::gpu::supported_samples(16, &[2, 4, 8, 16]), 16);
        assert_eq!(super::antialiasing_samples(""), 1);
    }
}
