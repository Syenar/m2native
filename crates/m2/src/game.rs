//! A mission being played: the map scene, the world tick, the units'
//! models, the game camera and the HUD.

use std::sync::Arc;

use anyhow::{Context, Result};
use glam::{Vec3, Vec4};
use m2_render::camera::{CameraConfig, GameCamera, ZRange};
use m2_render::effects::{Effects, SceneWorld};
use m2_render::fog::FogOfWar;
use m2_render::gpu::Dynamic;
use m2_render::{Renderer, Scene, View};
use m2_ui::Gui;
use m2_vfs::Vfs;

use crate::hud::{Hud, HudAction};
use crate::models::Models;
use crate::world::{Command, Event, Id, Kind, World};

/// The game camera and what it needs from the scene (as m2view's).
pub struct Cam {
    pub cam: GameCamera,
    pub home: GameCamera,
    heights: ZRange,
    bounds: Option<[f32; 4]>,
    water: f32,
}

impl Cam {
    pub fn new(scene: &Scene, cfg: CameraConfig) -> Cam {
        let mut heights = ZRange::default();
        if let Some(hm) = &scene.heightmap {
            let (mut lo, mut hi) = (f32::MAX, f32::MIN);
            for y in 0..hm.height as usize {
                for x in 0..hm.width as usize {
                    let h = hm.height_m(x, y);
                    lo = lo.min(h);
                    hi = hi.max(h);
                }
            }
            heights.include_heightmap(lo, hi);
        }
        let mut cam = GameCamera::new(cfg);
        match scene.castle {
            Some((castle, door)) => cam.start_at(castle, door),
            None => {
                cam.target = (scene.min + scene.max) * 0.5;
                cam.target.z = 0.0;
                cam.distance = 43.6;
            }
        }
        let mut c = Cam { home: cam.clone(), cam, heights, bounds: scene.camera_rect, water: scene.water_altitude };
        c.update(scene, 1.0);
        c.update(scene, 1.0);
        c.home = c.cam.clone();
        c
    }

    pub fn update(&mut self, scene: &Scene, dt_cs: f32) {
        let water = self.water;
        let ground = |x: f32, y: f32| scene.heightmap.as_ref().map_or(0.0, |h| h.ground(x, y).max(water));
        self.cam.update(dt_cs, &ground, self.bounds);
    }

    pub fn view(&self, scene: &Scene, w: u32, h: u32, time: f32) -> View {
        let mut z = self.heights;
        z.haze_end = scene.env.haze_range(self.cam.distance).map(|r| r.1);
        let (proj, _, _) = self.cam.projection(w, h, &z);
        let (rproj, _, _) = self.cam.reflection_projection(w, h, &z, self.water);
        View {
            view: self.cam.view(),
            proj,
            eye: self.cam.eye(),
            distance: self.cam.distance,
            time,
            reflection: Some((self.cam.reflected_view(self.water), rproj)),
            target: self.cam.target,
            heights: [z.min_height, z.max_height],
        }
    }
}

pub struct Game {
    pub vfs: Arc<Vfs>,
    pub scene: Scene,
    pub cam: Cam,
    pub fx: Option<Effects>,
    pub world: World,
    /// Missiles, hits, fires, level ups, spells and hero looks shown over
    /// the world (read-only on it).
    pub visuals: crate::visuals::Visuals,
    pub models: Models,
    pub hud: Hud,
    pub sel: Option<Id>,
    /// Seconds of wall-clock time shown (water, wind).
    pub time: f32,
    /// World events for the presentation (sounds, music, messages).
    pub events: Vec<Event>,
    /// World sound (presentation only; the world never sees it).
    pub sound: crate::sound::WorldSound,
    /// Player commands for the next quant, encoded as lockstep inputs: the
    /// world changes only through these and the clock.
    inputs: Vec<Vec<u8>>,
    /// The render fog map (discs of the visors the player sees, blurred and
    /// accumulated every frame); None without a fog of war.
    fog_map: Option<FogOfWar>,
    /// Explored cells of the player's kingdom when the hidden draws were last
    /// worked out.
    fog_seen: Option<u32>,
    /// Destroyed map buildings whose static draws are hidden.
    ruins_hidden: usize,
    /// The campaign and level being played (names), None for a single mission.
    pub campaign: Option<(String, String)>,
    /// MENU_INGAME, SAVE_GAME or LOAD_GAME over the game; the world waits
    /// while one is open.
    pub overlay: Option<crate::dialogs::Dialog>,
    /// The ground under the cursor (placing a building or a flag).
    pub pointer: Option<m2_sim::loco::V2>,
    /// Health and mana bars over the entities.
    pub bars: crate::bars::Bars,
    /// The magnet cursor's cvars (`cursor.con`).
    pub magnet: crate::magnet::MagnetCvars,
    /// The player's `healthbar_mode` is `all` (else under the cursor only).
    pub bars_all: bool,
    /// Alt is held: every bar shows (ReplaceHealthBarMode 0x628570).
    pub bars_alt: bool,
    /// The `show_emotions` option (0x9bbdcc): mood icons over heroes.
    pub show_emotions: bool,
    /// The selection marker under the selected entity.
    marker: crate::selection::Marker,
    /// The entity under the cursor.
    pub hovered: Option<Id>,
    /// The original save this game was loaded from: a save for the original
    /// game starts from it (docs/saves.md §7.8).
    pub orig_template: Option<crate::world::origsave::Template>,
    /// Cut-scenes and linked camera trajectories on screen.
    pub cinema: crate::cinema::Cinema,
    /// Script message boxes (GAME_MSG), oldest first.
    pub boxes: crate::msgbox::MsgBoxes,
    /// LORD_TRANSFER after a won campaign level; `lords_done` once it was
    /// committed.
    pub lords: Option<crate::lords::LordsTransfer>,
    pub lords_done: bool,
    /// A multiplayer game: the network, whose lockstep ticks drive the
    /// world (docs/net.md "Playing from the game").
    pub mp: Option<crate::mpnet::MpNet>,
    /// The last lockstep tick run.
    mp_last: Option<u32>,
    /// The sync-restore question on screen (syncdlg.rs).
    pub sync: Option<crate::syncdlg::SyncDlg>,
    /// Host: the tick held for a sync restore, and whether Yes was given.
    sync_held: Option<(u32, bool)>,
    /// Leave the multiplayer game: Some(true) back to the room, Some(false)
    /// to the main menu (main.rs takes it).
    pub mp_exit: Option<bool>,
    /// The game ended under us: leave when the message box closes.
    mp_over: bool,
    /// `#uiOutOfSync` was shown.
    mp_desync_shown: bool,
}

/// The `.sav` key seed of the install's Majesty2.exe, found once.
pub fn orig_key(vfs: &Vfs) -> Result<m2_origsave::cipher::KeySeed> {
    static KEY: std::sync::OnceLock<Option<m2_origsave::cipher::KeySeed>> = std::sync::OnceLock::new();
    let exe = vfs.install().join("Majesty2.exe");
    KEY.get_or_init(|| std::fs::read(&exe).ok().and_then(|b| m2_origsave::cipher::KeySeed::from_exe(&b)))
        .ok_or_else(|| anyhow::anyhow!("no save key in {} (not the shipped Majesty2.exe?)", exe.display()))
}

/// `single_01` → `map/single_missions/single_01`; a path stays a path.
pub fn map_dir(vfs: &Vfs, name: &str) -> Result<String> {
    let n = m2_vfs::normalize(name).trim_end_matches('/').to_owned();
    for d in [n.clone(), format!("map/single_missions/{n}"), format!("map/{n}"), format!("map/multiplayer/{n}"), format!("map/multiplayer_missions/{n}")] {
        if vfs.exists(&format!("{d}/.heightmap")) {
            return Ok(d);
        }
    }
    anyhow::bail!("no map {name} (try single_01, or a folder such as map/single_missions/single_01)")
}

impl Game {
    pub fn load(vfs: Arc<Vfs>, gui: &Gui, map: &str, seed: u32, size: (u32, u32)) -> Result<Game> {
        let dir = map_dir(&vfs, map)?;
        Game::build(vfs, gui, &dir, size, |vfs, water| World::load(vfs, &dir, water, seed))
    }

    /// A multiplayer game: the setup's mission, the same on every machine
    /// (`seed`, start gold, places), seen from `slot`'s kingdom.
    pub fn load_mp(vfs: Arc<Vfs>, gui: &Gui, setup: &crate::mpnet::Setup, seed: u64, slot: Option<u8>, size: (u32, u32)) -> Result<Game> {
        let mut g = Game::build(vfs, gui, &setup.map, size, |vfs, water| crate::mprun::load_world(vfs, setup, seed, slot, water))?;
        let c = g.castle();
        g.sel = c;
        g.focus(c);
        Ok(g)
    }

    /// The mission is loaded: tell the others, wait for them
    /// (`#uiLoadWait4Players`).
    pub fn start_mp(&mut self, gui: &Gui, mut net: crate::mpnet::MpNet) {
        net.loaded();
        let now = self.world.now();
        self.hud.advise(gui, "#uiLoadWait4Players", now);
        self.mp = Some(net);
    }

    /// The end screen's columns (0x62e980 → 0x62d910): the players'
    /// kingdoms, by place in a multiplayer game, else the player's alone;
    /// (name, kingdom colour, statistics).
    pub fn aftermath_columns(&self) -> Vec<(String, u32, crate::stats::KingdomStats)> {
        let w = &self.world;
        let col = |k: usize, name: String| {
            let c = w.kingdoms.list.get(k).map_or(0xffff_ffff, |k| k.color | 0xff00_0000);
            (name, c, self.world.stats.kingdoms.get(k).cloned().unwrap_or(crate::stats::KingdomStats { days: 1, ..Default::default() }))
        };
        match (&w.mp, &self.mp) {
            (Some(st), Some(net)) => st
                .places
                .iter()
                .take(4)
                .map(|(slot, &k)| col(k, net.setup.seat(*slot).map_or_else(|| format!("#{slot}"), |s| s.name.clone())))
                .collect(),
            // The profile's name in a single game (0x4aba10); the port's
            // player name (m2native.ini, else the system user).
            _ => w.player.map(|k| vec![col(k, m2_launch::config::Config::load_default().name())]).unwrap_or_default(),
        }
    }

    /// What the network said, for the player: chat, players leaving, the
    /// state out of step (`#uiOutOfSync`, 0x726c70), the game ending.
    pub fn mp_notes(&mut self, gui: &Gui) {
        let Some(net) = &mut self.mp else { return };
        // Lines typed in the chat panel (IngameChat_SendMessage →
        // Game::Multiplayer::ChatMessage).
        for t in std::mem::take(&mut self.hud.chat.outbox) {
            net.say(&t, false);
        }
        let notes = std::mem::take(&mut net.notes);
        let now = self.world.now();
        for n in notes {
            let text = match n {
                // 0x5c1550: chat lines and players leaving go to the chat
                // panel.
                crate::mpnet::Note::Chat { name, text } => {
                    self.hud.chat.add(&name, &text);
                    continue;
                }
                crate::mpnet::Note::Left(name) => {
                    self.hud.chat.left(&name, gui.loc.resolve("#uiMultDisconected"));
                    continue;
                }
                crate::mpnet::Note::Desync { tick, slots } => {
                    eprintln!("multiplayer: state out of step at tick {tick} (slots {slots:?})");
                    // The host is asked whether to restore everyone from its
                    // state (GameStateConfirmSyncRestore).
                    if self.sync_held.is_none() && self.sync.is_none() {
                        if let Some(net) = self.mp.as_mut().filter(|n| n.is_host()) {
                            if let Some(t) = net.hold_for_restore() {
                                self.sync_held = Some((t, false));
                                self.sync = crate::syncdlg::SyncDlg::new(gui, &self.vfs, true, self.hud.size());
                            }
                        }
                    }
                    if std::mem::replace(&mut self.mp_desync_shown, true) {
                        continue;
                    }
                    gui.loc.resolve("#uiOutOfSync").to_owned()
                }
                crate::mpnet::Note::SyncWait { .. } => {
                    if self.sync.is_none() {
                        self.sync = crate::syncdlg::SyncDlg::new(gui, &self.vfs, false, self.hud.size());
                    }
                    continue;
                }
                crate::mpnet::Note::Restore { tick, state } => {
                    self.sync = None;
                    if let Err(e) = self.restore_mp(&state, tick) {
                        eprintln!("sync restore: {e:#}");
                        self.mp_exit = Some(false);
                        continue;
                    }
                    if let Some(net) = &mut self.mp {
                        net.restored(tick);
                    }
                    self.mp_desync_shown = false;
                    continue;
                }
                crate::mpnet::Note::Resumed { .. } => continue,
                crate::mpnet::Note::Ended(why) => {
                    // 0x727460 / 0x5f3f10: `#uiServerDisconnect`, then the
                    // main menu.
                    self.sync = None;
                    self.mp_over = true;
                    self.boxes.push(crate::msgbox::Message { title: String::new(), text: "#uiServerDisconnect".into(), picture: String::new(), waits: false });
                    eprintln!("multiplayer: {why}");
                    continue;
                }
                _ => continue,
            };
            self.hud.advise(gui, &text, now);
        }
        if self.mp.as_ref().is_some_and(|n| n.phase == crate::mpnet::Phase::Running) && self.hud.showing_message() && self.mp_last.is_none() {
            // The start: the waiting message goes.
            self.hud.advise(gui, "", -20_000);
        }
    }

    /// An answer to the sync-restore question.
    pub fn sync_answer(&mut self, act: crate::syncdlg::SyncAct) {
        use crate::syncdlg::SyncAct;
        match act {
            SyncAct::None => return,
            SyncAct::Yes => {
                if let Some(h) = &mut self.sync_held {
                    h.1 = true;
                }
            }
            // The host ends the game and goes back (0x453f50); a player
            // who stops waiting leaves for the main menu.
            SyncAct::No => self.mp_exit = Some(true),
            SyncAct::Cancel => self.mp_exit = Some(false),
        }
        self.sync = None;
    }

    /// The world from the host's state after `tick` (a sync restore); the
    /// map's scene stays.
    fn restore_mp(&mut self, state: &[u8], tick: u32) -> Result<()> {
        let me = self.mp.as_ref().and_then(|n| n.my_slot());
        let (vfs, water) = (self.vfs.clone(), self.world.water);
        // Loading takes seconds: the network goes on meanwhile, so the host
        // does not take us for a player gone silent.
        let load = || crate::mprun::restore_world(vfs, water, me, state);
        self.world = match &mut self.mp {
            Some(net) => crate::mpnet::MpNet::polling_while(&mut [net], load),
            None => load(),
        }?;
        self.mp_last = Some(tick);
        self.visuals = crate::visuals::Visuals::new(&self.vfs);
        self.models = Models::default();
        self.sel = None;
        self.mp_desync_shown = false;
        Ok(())
    }

    /// A saved mission: the map of the save, then its world state, the
    /// camera where it was.
    pub fn load_save(vfs: Arc<Vfs>, gui: &Gui, state: &[u8], info: &crate::saves::SaveInfo, size: (u32, u32)) -> Result<Game> {
        let (dir, _) = crate::world::save::state_head(state)?;
        let mut g = Game::build(vfs, gui, &dir, size, |vfs, water| World::restore(vfs, water, state))?;
        if info.camera[2] > 0.0 {
            g.cam.cam.target.x = info.camera[0];
            g.cam.cam.target.y = info.camera[1];
            g.cam.cam.distance = info.camera[2];
        }
        g.campaign = (!info.campaign.is_empty()).then(|| (info.campaign.clone(), info.level.clone()));
        Ok(g)
    }

    /// A save of the original game (docs/saves.md §7): its layers are
    /// decrypted with the key seed of this install's Majesty2.exe, the
    /// world is built from them (`World::from_original`), and the camera
    /// goes where the save had it. What the save holds that the port does
    /// not read yet is printed.
    pub fn load_orig(vfs: Arc<Vfs>, gui: &Gui, dir: &std::path::Path, seed: u32, size: (u32, u32)) -> Result<Game> {
        let key = orig_key(&vfs)?;
        let save = m2_origsave::OrigSave::open(dir, &key)?;
        let map = crate::world::origsave::map_dir(&vfs, &save)?;
        let (mut notes, mut camera, mut yaw, mut stats, mut template) = (Vec::new(), None, None, Vec::new(), None);
        let mut g = Game::build(vfs, gui, &map, size, |vfs, water| {
            let l = World::from_original(vfs, &save, water, seed)?;
            notes = l.notes;
            camera = l.camera;
            yaw = l.yaw;
            stats = l.stats;
            template = Some(l.template);
            Ok(l.world)
        })?;
        g.orig_template = template;
        if let Some(y) = yaw {
            g.cam.cam.yaw = y;
        }
        let n = g.world.kingdoms.list.len();
        g.world.stats.kingdoms.resize(n, crate::stats::KingdomStats { days: 1, ..Default::default() });
        for (k, s) in stats {
            if k < n {
                g.world.stats.kingdoms[k] = s;
            }
        }
        for n in &notes {
            eprintln!("original save {}: {n}", dir.display());
        }
        if let Some([x, y, d]) = camera.filter(|c| c[2] > 0.0) {
            g.cam.cam.target.x = x;
            g.cam.cam.target.y = y;
            g.cam.cam.distance = d;
        }
        Ok(g)
    }

    /// Write this game as a save of the original game into `dir` (a new,
    /// empty folder; docs/saves.md §7.8). Returns what could not be written.
    /// A rendered frame (RGBA rows) becomes the thumbnail, as the game grabs
    /// its screen (0x613740); without one the minimap picture is used.
    pub fn save_orig(&self, dir: &std::path::Path, name: &str, method: i64, frame: Option<(usize, usize, &[u8])>) -> Result<Vec<String>> {
        let key = orig_key(&self.vfs)?;
        let tpl = match &self.orig_template {
            Some(t) => t.clone(),
            None => crate::world::origwrite::template_of_map(&self.world)?,
        };
        let x = crate::world::origwrite::Extra {
            name: name.to_owned(),
            method,
            systime: crate::saves::now(),
            camera: Some([self.cam.cam.target.x, self.cam.cam.target.y, self.cam.cam.distance, self.cam.cam.yaw]),
            stats: &self.world.stats.kingdoms,
            sshot: match frame {
                Some((w, h, px)) => crate::world::origwrite::sshot_of_frame(w, h, px),
                None => crate::world::origwrite::sshot_of(&self.world),
            },
        };
        let w = self.world.to_original(&tpl, &x);
        m2_origsave::write_save(dir, &key, &w.files)?;
        Ok(w.notes)
    }

    /// What `info.sav` says about this game.
    pub fn save_info(&self, name: &str, method: crate::saves::SaveMethod) -> crate::saves::SaveInfo {
        let mi = crate::world::mission_file(&self.vfs, &self.world.dir);
        let mission = mi.rsplit('/').next().unwrap_or("").trim_end_matches(".mi").to_owned();
        let (campaign, level) = self.campaign.clone().unwrap_or_default();
        crate::saves::SaveInfo {
            name: name.to_owned(),
            campaign,
            level,
            origin: crate::missions::location(&self.world.dir, &mission),
            method,
            systime: crate::saves::now(),
            day: self.world.days.day,
            map: self.world.dir.clone(),
            camera: [self.cam.cam.target.x, self.cam.cam.target.y, self.cam.cam.distance],
        }
    }

    fn build(vfs: Arc<Vfs>, gui: &Gui, dir: &str, size: (u32, u32), world: impl FnOnce(Arc<Vfs>, f32) -> Result<World>) -> Result<Game> {
        let dir = dir.to_owned();
        // The fog of war is played: the scene lists the entities the fog
        // hides, the world explores, and each frame redraws the fog map.
        // The player's options: grass and water reflection are read at load.
        let settings = crate::options::Settings::load(&vfs, &crate::saves::SaveStore::default_profile().profile);
        let opts = m2_render::LoadOptions { fog_dynamic: true, grass: settings.grass(), real_reflection: settings.real_reflection(), ..Default::default() };
        let mut scene = m2_render::load(&vfs, &dir, None, &opts).with_context(|| format!("loading {dir}"))?;
        let world = world(vfs.clone(), scene.water_altitude)?;
        nation_colours(&mut scene, &world);
        carry_props(&mut scene, &world);
        // Boxes a saved script still waits on are shown again.
        let mut boxes = crate::msgbox::MsgBoxes::default();
        for (title, text, picture) in &world.script.boxes {
            boxes.push(crate::msgbox::Message { title: title.clone(), text: text.clone(), picture: picture.clone(), waits: true });
        }
        let cam = Cam::new(&scene, CameraConfig::load(&vfs));
        // Always there: the game starts effects of its own as it runs.
        let fx = Some(Effects::new(&vfs, &scene.fx));
        let visuals = crate::visuals::Visuals::new(&vfs);
        let mut hud = Hud::new(gui, &vfs, size.0 as i32, size.1 as i32)?;
        if let Some(h) = &scene.heightmap {
            let cell = h.cell_size_cm as f32 / 100.0;
            let (x0, y0) = (-h.params[0], -h.params[1]);
            hud.load_minimap(&vfs, &dir, [x0, y0, x0 + h.width as f32 * cell, y0 + h.height as f32 * cell]);
        }
        let bars = crate::bars::Bars::new(gui, &vfs);
        let magnet = crate::magnet::MagnetCvars::load(&vfs);
        let fog_map = world.fog.as_ref().filter(|_| world.player.is_some()).map(|f| {
            // Visors are filtered by the world's diplomacy, so this one is empty.
            FogOfWar::new(f.rect, m2_render::fog::Diplomacy { kingdoms: Vec::new(), relations: Vec::new() }, 0)
        });
        let mut sound = crate::sound::WorldSound::new(vfs.clone());
        sound.load_map(&dir);
        Ok(Game {
            vfs,
            scene,
            cam,
            fx,
            world,
            visuals,
            models: Models::default(),
            hud,
            sel: None,
            time: 0.0,
            events: Vec::new(),
            sound,
            inputs: Vec::new(),
            fog_map,
            fog_seen: None,
            ruins_hidden: 0,
            campaign: None,
            overlay: None,
            pointer: None,
            bars,
            magnet,
            bars_all: settings.bars_mode() == crate::options::BarsMode::All,
            bars_alt: false,
            show_emotions: settings.bool("game_specific/show_emotions"),
            marker: Default::default(),
            hovered: None,
            orig_template: None,
            cinema: Default::default(),
            boxes,
            lords: None,
            lords_done: false,
            mp: None,
            mp_last: None,
            sync: None,
            sync_held: None,
            mp_exit: None,
            mp_over: false,
            mp_desync_shown: false,
        })
    }

    /// One rendered frame of `ms` real milliseconds: one world quant (the
    /// game's QuantControl clamps the frame), the camera and the effects.
    pub fn frame(&mut self, ms: u32) {
        self.hud.chat.tick(ms as f32 / 1000.0);
        self.hud.tick_index(ms as f32 / 1000.0);
        if self.mp_over && !self.boxes.open() {
            self.mp_exit = Some(false);
        }
        if let Some(d) = &mut self.sync {
            // The sync-restore question counts down.
            let act = d.tick(ms as f32 / 1000.0);
            self.sync_answer(act);
        }
        if let Some((t, true)) = self.sync_held {
            // Host: run to the held tick, then everyone (the host too) loads
            // the host's state.
            if let Some(net) = &mut self.mp {
                net.poll(std::time::Instant::now());
                crate::mprun::step(net, &mut self.world, &mut self.mp_last, Some(t));
                net.hashes.clear();
            }
            if self.mp_last == Some(t) {
                self.sync_held = None;
                // Saving takes seconds: the network goes on meanwhile.
                let w = &self.world;
                let st = match &mut self.mp {
                    Some(net) => crate::mpnet::MpNet::polling_while(&mut [net], || w.state()),
                    None => w.state(),
                };
                match st {
                    Ok(st) => {
                        if let Some(net) = &mut self.mp {
                            net.send_restore(&st);
                        }
                        if let Err(e) = self.restore_mp(&st, t) {
                            eprintln!("sync restore: {e:#}");
                        }
                    }
                    Err(e) => eprintln!("sync restore: {e:#}"),
                }
            }
            return;
        }
        if self.sync_held.is_some() {
            // The host has not answered yet: the game waits.
            if let Some(net) = &mut self.mp {
                net.poll(std::time::Instant::now());
            }
            return;
        }
        if let Some(net) = &mut self.mp {
            // The lockstep game: commands go to the session, the world runs
            // the ticks every player sealed; no pause, speed or modal
            // message (0x5cb380, 0x627f40).
            net.poll(std::time::Instant::now());
            for b in std::mem::take(&mut self.inputs) {
                match Command::decode(&b) {
                    Some(Command::Pause(_) | Command::Speed(_) | Command::CloseMessage | Command::SkipCinematic) | None => {}
                    Some(_) => net.submit(b),
                }
            }
            let frames = crate::mprun::step_within(net, &mut self.world, &mut self.mp_last, None, Some(crate::mprun::CATCH_UP_BUDGET));
            net.hashes.clear();
            if !frames.is_empty() {
                let from = self.events.len();
                self.after_quant();
                if let Some(fx) = &mut self.fx {
                    self.visuals.update(&self.world, &self.events[from..], &mut self.models, fx, &self.vfs);
                }
            }
            // The waiting window (0x5e48a0): the host lists the players
            // lagging behind (it seals without them, so it shows only when
            // the host itself stalls), a client the other players
            // [I]; the host's kicks go out.
            let Some(net) = &mut self.mp else { return };
            let host = net.is_host();
            let me = net.my_slot();
            let places = self.world.mp.as_ref().map(|m| (m.places.clone(), m.gone.clone())).unwrap_or_default();
            let slots: Vec<u8> = match (&net.session, host) {
                (Some(s), true) => s.waiting_for(),
                _ => places.0.keys().copied().filter(|s| Some(*s) != me && !places.1.contains(s)).collect(),
            };
            let waited = slots
                .into_iter()
                .map(|s| {
                    let name = net.setup.seat(s).map_or_else(|| format!("#{s}"), |x| x.name.clone());
                    let color = places.0.get(&s).and_then(|&k| self.world.kingdoms.list.get(k)).map_or(0xffff_ffff, |k| k.color | 0xff00_0000);
                    (s, name, color)
                })
                .collect();
            self.hud.waiting.update(ms as f32 / 1000.0, !frames.is_empty(), waited, host);
            for s in std::mem::take(&mut self.hud.waiting.kicks) {
                if let Some(sess) = &mut net.session {
                    sess.kick(s, "kicked");
                }
            }
            let flags = self.world.player.and_then(|k| self.world.mp.as_ref().map(|m| (self.world.flags_of(k) as u32, m.flag_limit)));
            self.hud.multiplayer(flags);
        } else if self.overlay.is_none() {
            for b in std::mem::take(&mut self.inputs) {
                if let Some(c) = Command::decode(&b) {
                    self.world.command(&c);
                }
            }
            self.world.quant(ms);
            let from = self.events.len();
            self.after_quant();
            if let Some(fx) = &mut self.fx {
                self.visuals.update(&self.world, &self.events[from..], &mut self.models, fx, &self.vfs);
            }
            let now = self.world.now();
            for e in &self.events[from..] {
                match e {
                    Event::Script(fx) => self.cinema.event(fx, now, &self.cam.cam),
                    Event::MessageBox { title, message, picture, waits } => {
                        self.boxes.push(crate::msgbox::Message { title: title.clone(), text: message.clone(), picture: picture.clone(), waits: *waits });
                    }
                    _ => {}
                }
            }
        }
        // The cinematic camera replaces the player's while it runs.
        self.cinema.frame(&self.world, &mut self.cam.cam);
        if self.cinema.locked() {
            self.time += ms as f32 / 1000.0;
            if let Some(fx) = &mut self.fx {
                let world = SceneWorld { heightmap: self.scene.heightmap.as_ref(), water: self.scene.water_altitude, wind: self.scene.env.wind.speed };
                fx.advance(ms, 50, &world);
            }
            return;
        }
        self.cam.update(&self.scene, (ms as f32 * 0.1).min(50.0));
        self.time += ms as f32 / 1000.0;
        if let Some(fx) = &mut self.fx {
            let world = SceneWorld { heightmap: self.scene.heightmap.as_ref(), water: self.scene.water_altitude, wind: self.scene.env.wind.speed };
            fx.advance(ms, 50, &world);
        }
    }

    /// The player closed the front message box (OK, Enter, Escape): the
    /// script waiting on it goes on (CloseM2MsgBox → Command::CloseMessage).
    pub fn close_box(&mut self) {
        if let Some(m) = self.boxes.close() {
            self.sound.message_box_closed();
            if m.waits {
                self.command(Command::CloseMessage);
            }
        }
    }

    /// The window gained or lost activation (WM_ACTIVATE): see
    /// [`focus_changed`]; a cut-scene is skipped as by Escape, else
    /// GAME_WINDOW's `PANEL_PAUSE_vis` takes the pause state.
    pub fn activation_changed(&mut self, active: bool, auto_pause: bool) {
        match focus_changed(&mut self.world, active, auto_pause, self.mp.is_some()) {
            Some(FocusOutcome::Skip) => self.command(Command::SkipCinematic),
            Some(FocusOutcome::PausePanel(v)) => {
                self.hud.win.set_var("PANEL_PAUSE_vis", m2_ui::Value::Bool(v));
            }
            None => {}
        }
    }

    /// Queue a player command (pause, speed, recruit) for the next quant.
    pub fn command(&mut self, c: Command) {
        self.inputs.push(c.encode());
    }

    fn after_quant(&mut self) {
        for e in &self.world.events {
            if let crate::world::Event::Hit { target, .. } = e {
                self.hud.ping(&self.world, *target);
            }
        }
        let mut stats = std::mem::take(&mut self.world.stats);
        stats.observe(&self.world, &self.world.events);
        self.world.stats = stats;
        self.events.append(&mut self.world.events);
        if self.sel.is_some_and(|s| !self.world.ents.contains_key(&s) && !self.world.flags.iter().any(|f| f.id == s)) {
            self.sel = None;
        }
    }

    /// Upload the frame's dynamic geometry: effects and units.
    pub fn upload(&mut self, r: &mut Renderer) {
        let mut d = match &mut self.fx {
            Some(fx) => fx.build(&self.vfs, r, self.cam.cam.eye(), self.cam.cam.target),
            None => Dynamic::default(),
        };
        self.models.build(&self.vfs, r, &self.world, &self.visuals, &mut d);
        falling_trees(&self.scene, &self.world, &mut d);
        // The building being placed, finished, where it would stand.
        if let (Some((_, raw)), Some(p)) = (self.hud.placing.clone(), self.pointer) {
            let vfs = self.vfs.clone();
            if let Some(def) = self.world.defs.get(&vfs, &raw) {
                let fwd = self.facing(p);
                // As it will stand once built.
                self.models.site_at(&vfs, r, &def.name, &def.dir, 0, Some((100.0, 100.0, false)), p, self.world.ground(p), fwd, &mut d);
            }
        }
        self.marker.build(&self.vfs, r, &self.world, self.sel, &mut d);
        r.set_dynamic(&d);
        self.upload_fog(r);
    }

    /// The fog of war of this frame: the visors' discs into the render map
    /// (render.dll eLayerFogmap 0x1003f120) and, when the player's explored
    /// map has grown, which map entities stay hidden.
    fn upload_fog(&mut self, r: &mut Renderer) {
        let (Some(map), Some(fog), Some(player)) = (&mut self.fog_map, &self.world.fog, self.world.player) else {
            r.set_fog(None);
            return;
        };
        for [x, y, rad] in fog.discs(&self.world.ents, player) {
            map.disc(x, y, rad);
        }
        map.frame();
        r.set_fog(Some((map.texture(), map.uv_transform())));
        let seen = fog.map(player).map(|m| m.count());
        // Ruins and damaged map buildings leave the static scene (their
        // pieces are drawn with the units); the hash notices a change.
        let gone = self
            .world
            .ents
            .iter()
            .filter(|(_, e)| !e.spawned && (e.ruined.is_some() || damaged_static(e) || self.world.upgraded_map_building(e)))
            .fold(0usize, |h, (id, e)| h.wrapping_mul(31).wrapping_add(*id as usize + 1).wrapping_mul(31).wrapping_add(health_step(e)).wrapping_mul(31).wrapping_add(e.upgrade.unwrap_or(0) as usize));
        let gone = self.world.felled.keys().fold(gone, |h, t| h.wrapping_mul(31).wrapping_add(*t as usize + 7));
        let gone = self.world.marker_draws().iter().filter(|(_, a)| *a <= 0.0).fold(gone, |h, (t, _)| h.wrapping_mul(31).wrapping_add(*t as usize + 11));
        if seen != self.fog_seen || gone != self.ruins_hidden {
            self.fog_seen = seen;
            self.ruins_hidden = gone;
            let mut hidden = fog_hidden(&self.scene, |x, y| fog.fogged(player, x, y));
            hide_ruins(&self.scene, &self.world, &mut hidden);
            r.set_hidden(&hidden);
        }
    }

    pub fn view(&self, w: u32, h: u32) -> View {
        self.cam.view(&self.scene, w, h, self.time)
    }

    /// Screen position of a world point, if in front of the camera.
    fn project(v: &View, p: Vec3, w: u32, h: u32) -> Option<(f32, f32)> {
        let c = v.proj * v.view * Vec4::new(p.x, p.y, p.z, 1.0);
        if c.w <= 0.01 {
            return None;
        }
        let (x, y) = (c.x / c.w, c.y / c.w);
        Some(((x * 0.5 + 0.5) * w as f32, (0.5 - y * 0.5) * h as f32))
    }

    /// The ground point under a screen pixel: the eye ray walked down to
    /// the land (or the water).
    pub fn ground_at(&self, x: f32, y: f32, w: u32, h: u32) -> Option<m2_sim::loco::V2> {
        let v = self.view(w, h);
        let inv = (v.proj * v.view).inverse();
        let (nx, ny) = (x / w as f32 * 2.0 - 1.0, 1.0 - y / h as f32 * 2.0);
        let a = inv * Vec4::new(nx, ny, 0.0, 1.0);
        let b = inv * Vec4::new(nx, ny, 1.0, 1.0);
        let (a, b) = (a.truncate() / a.w, b.truncate() / b.w);
        let dir = (b - a).normalize_or_zero();
        let water = self.scene.water_altitude;
        let ground = |p: Vec3| self.world.heightmap.ground(p.x, p.y).max(water);
        let mut p = a;
        let mut step = 1.0;
        for _ in 0..4000 {
            let q = p + dir * step;
            if q.z <= ground(q) {
                if step < 0.05 {
                    return Some(m2_sim::loco::V2::new(q.x, q.y));
                }
                step *= 0.5;
                continue;
            }
            p = q;
        }
        None
    }

    /// The way a placed building faces: towards the camera.
    pub fn facing(&self, p: m2_sim::loco::V2) -> m2_sim::loco::V2 {
        let e = self.cam.cam.eye();
        let (dx, dy) = (e.x - p.x, e.y - p.y);
        let l = (dx * dx + dy * dy).sqrt();
        if l > 1e-3 { m2_sim::loco::V2::new(dx / l, dy / l) } else { m2_sim::loco::V2::new(1.0, 0.0) }
    }

    /// Act on a HUD action the world or the game handles.
    pub fn hud_action(&mut self, a: &HudAction) {
        match a {
            HudAction::Build { .. } => self.hud.flag_mode = None,
            HudAction::CancelBuild => self.hud.end_placing(&self.world),
            HudAction::CreateFlag(_) => {
                self.hud.placing = None;
            }
            HudAction::Command(c) => self.command(c.clone()),
            HudAction::Building { action, owner } => {
                for c in building_commands(&self.world, action, *owner) {
                    self.command(c);
                }
                match action.as_str() {
                    "GatherPartyAction" => self.hud.bp.open_party(*owner),
                    "GraveyardResurrectAction" => self.hud.bp.open_graveyard(*owner),
                    "HallOfLordsOpenLordListAction" => self.hud.bp.open_lords(*owner),
                    _ => {}
                }
            }
            HudAction::Panel { action, component, row } => {
                use crate::bpanels::PanelAction as P;
                match self.hud.bp.click(&self.world, action, component, *row, false) {
                    P::Command(c) => self.command(c),
                    P::Select(id) => {
                        self.sel = Some(id);
                        self.focus(Some(id));
                    }
                    P::None => {}
                }
            }
            HudAction::BeginSpell(name) => {
                // Instant spells go at once (no target point).
                let instant = self.world.spells.get(name).is_some_and(|s| s.instant);
                if let (true, Some(k)) = (instant, self.world.player) {
                    self.hud.spell_mode = None;
                    self.command(Command::Cast { kingdom: k as u8, spell: name.clone(), x: 0.0, y: 0.0, target: None });
                }
            }
            _ => {}
        }
    }

    /// The cursor moved over the world.
    pub fn hover(&mut self, x: f32, y: f32, w: u32, h: u32) {
        let pick = self.pick(x, y, w, h);
        self.hovered = pick.filter(|id| self.world.ents.contains_key(id));
        self.hud.hovered_site = pick.filter(|id| self.world.site(*id).is_some());
        self.pointer = if self.hud.placing.is_some() || self.hud.flag_mode.is_some() || self.hud.spell_mode.is_some() { self.ground_at(x, y, w, h) } else { None };
    }

    /// Right click in the world: drop the building or flag being placed.
    pub fn cancel(&mut self) -> bool {
        let busy = self.hud.placing.is_some() || self.hud.flag_mode.is_some() || self.hud.spell_mode.is_some();
        if self.hud.placing.is_some() {
            self.hud.end_placing(&self.world);
        }
        self.hud.flag_mode = None;
        self.hud.spell_mode = None;
        busy
    }

    /// Left click in the world: place the building or flag in hand, or
    /// select what is under the cursor.
    pub fn world_click(&mut self, x: f32, y: f32, w: u32, h: u32) {
        if let Some((seller, raw)) = self.hud.placing.clone() {
            let Some(p) = self.ground_at(x, y, w, h) else { return };
            if !self.world.can_place(&raw, p) {
                return;
            }
            let f = self.facing(p);
            self.command(Command::Build { seller, raw, x: p.x, y: p.y, fx: f.x, fy: f.y });
            self.hud.end_placing(&self.world);
            return;
        }
        if let Some(spell) = self.hud.spell_mode.take() {
            let Some(p) = self.ground_at(x, y, w, h) else { return };
            let old = self.sel;
            self.click(x, y, w, h);
            let target = self.sel.filter(|s| self.world.ents.contains_key(s));
            self.sel = old;
            if let Some(k) = self.world.player {
                self.command(Command::Cast { kingdom: k as u8, spell, x: p.x, y: p.y, target });
            }
            return;
        }
        if let Some(kind) = self.hud.flag_mode.take() {
            let Some(p) = self.ground_at(x, y, w, h) else { return };
            let old = self.sel;
            self.click(x, y, w, h);
            let target = self.sel.filter(|s| self.world.ents.contains_key(s));
            self.sel = old;
            let reward = self.world.flag_cost(kind);
            self.command(Command::Flag { kind: kind as u8, x: p.x, y: p.y, target, reward });
            return;
        }
        self.click(x, y, w, h);
        // The scene control's mouse-up click branch (0x576220): the picked
        // item goes to the card list when its flag is set (0x574f40), and a
        // non-empty list sends 0x6ad0e2 (0x576690), on which the interface
        // fills the selection panel (0x625060 -> 0x623b10) and an open card
        // follows a hero, taxer or building (0x5d78b0 / 0x5d7c30) [O, REA].
        if let Some(id) = self.sel {
            self.hud.panels.click_card(&self.world, id);
        }
    }

    /// The footprint ring of the building being placed, green where it can
    /// stand and red where not, as screen points.
    pub fn footprint(&mut self, w: u32, h: u32) -> Option<(Vec<(f32, f32)>, bool)> {
        let ((_, raw), p) = (self.hud.placing.clone()?, self.pointer?);
        let vfs = self.vfs.clone();
        let r = self.world.defs.get(&vfs, &raw)?.radius.max(2.0);
        let ok = self.world.can_place(&raw, p);
        let v = self.view(w, h);
        let pts = (0..48)
            .filter_map(|k| {
                let a = k as f32 / 48.0 * std::f32::consts::TAU;
                let q = m2_sim::loco::V2::new(p.x + a.cos() * r, p.y + a.sin() * r);
                Self::project(&v, Vec3::new(q.x, q.y, self.world.ground(q) + 0.2), w, h)
            })
            .collect();
        Some((pts, ok))
    }

    /// Left click in the world: select the unit or building under the cursor.
    pub fn click(&mut self, x: f32, y: f32, w: u32, h: u32) {
        self.sel = self.pick(x, y, w, h);
    }

    /// The unit, building or flag under a screen point: the game's magnet
    /// cursor (`magnet`, 0x575c80).
    pub fn pick(&self, x: f32, y: f32, w: u32, h: u32) -> Option<Id> {
        use crate::magnet::{bounds, build_area_corners, class, point_in, rect_overlaps, Candidate};
        let v = self.view(w, h);
        let b = self.magnet.pick_box(x, y);
        let eye = self.cam.cam.eye();
        let fwd = (self.cam.cam.target - eye).normalize_or_zero();
        let depth = |p: Vec3| (p - eye).dot(fwd);
        let proj = |p: [f32; 3]| Self::project(&v, Vec3::from(p), w, h);
        let rect = |pts: &[[f32; 3]]| bounds(pts.iter().filter_map(|&p| proj(p)));
        let mut cands = Vec::new();
        for e in self.world.ents.values() {
            // Inside a building a unit is out of the scene [I].
            if !e.visible() {
                continue;
            }
            let pivot = [e.pos.x, e.pos.y, e.z];
            // eCamera::InView of the pivot.
            let Some((sx, sy)) = proj(pivot) else { continue };
            if sx < 0.0 || sy < 0.0 || sx > w as f32 || sy > h as f32 {
                continue;
            }
            let f = glam::Vec2::new(e.fwd.x, e.fwd.y).normalize_or(glam::Vec2::X);
            let s = glam::Vec2::new(-f.y, f.x);
            let at = Vec3::from(pivot);
            let place = |p: [f32; 3]| -> [f32; 3] { (at + Vec3::new(f.x, f.y, 0.0) * p[0] + Vec3::new(s.x, s.y, 0.0) * p[1] + Vec3::Z * p[2]).into() };
            let mut hit = point_in(b, sx, sy);
            // The VA_SELECT volumes (0x577cd0): a unit's as posed last frame.
            for sv in &e.def.sel_volumes {
                if hit {
                    break;
                }
                let corners: Vec<[f32; 3]> = match self.models.posed_bone(e.id, &sv.bone) {
                    Some((bone, rot, at)) => sv.corners(&sv.local.then(&bone)).iter().map(|&p| (rot * Vec3::from(p) + at).into()).collect(),
                    None => sv.corners(&sv.rest).iter().map(|&p| place(p)).collect(),
                };
                hit = rect(&corners).is_some_and(|r| rect_overlaps(b, r));
            }
            // A building's `build_area` box (0x577000).
            if let (false, Kind::Building, Some([cx, cy, ex, ey])) = (hit, e.kind, e.def.build_area) {
                let c = place([cx, cy, 0.0]);
                let (hx, hy) = (f.x.abs() * ex + s.x.abs() * ey, f.y.abs() * ex + s.y.abs() * ey);
                let corners = build_area_corners(&self.magnet, [c[0] - hx, c[1] - hy, c[0] + hx, c[1] + hy], e.z);
                hit = rect(&corners).is_some_and(|r| rect_overlaps(b, r));
            }
            if !hit {
                continue;
            }
            // 0x43d120 / 0x43add0: a chest (class tag `chest`, 0x572560)
            // stays under the fog; buildings and the dead under it are
            // dropped, and the port drops living units too [I: the
            // extender filters of 0x464000 are not traced].
            let chest = e.def.classes.iter().any(|c| c.eq_ignore_ascii_case("chest"));
            if !chest && !self.world.seen(e) {
                continue;
            }
            let class = match e.kind {
                _ if chest => class::CHEST,
                Kind::Unit => class::UNIT,
                Kind::Building => class::BUILDING,
            };
            cands.push(Candidate { what: e.id, class, depth: depth(at) });
        }
        // Flags by their sprite rectangle (0x593e10), before all (class 1).
        for fl in &self.world.flags {
            let base = Vec3::new(fl.pos.x, fl.pos.y, self.world.ground(fl.pos));
            let Some(r) = Self::flag_rect(&v, base, w, h) else { continue };
            if rect_overlaps(b, r) {
                cands.push(Candidate { what: fl.id, class: class::FLAG, depth: depth(base) });
            }
        }
        // A building site (class 0x40, after the chests): only when nothing
        // above is there, as every class the port picks sorts before it.
        crate::magnet::best(cands).or_else(|| self.ground_at(x, y, w, h).and_then(|p| self.world.hover_site(p)))
    }

    /// A flag's billboard on screen, `[x0, y0, x1, y1]` (`{"flagview"
    /// {"offset" 0 0 1.8}}` of entity/items/flags/*.def).
    fn flag_rect(v: &View, base: Vec3, w: u32, h: u32) -> Option<[f32; 4]> {
        let ((x0, y0), (_, y1)) = (Self::project(v, base, w, h)?, Self::project(v, base + Vec3::Z * 3.6, w, h)?);
        let ht = (y0 - y1).clamp(12.0, 160.0);
        Some([x0 - ht * 0.35, y0 - ht, x0 + ht * 0.35, y0])
    }

    /// This frame's health bars (SceneBars 0x5ab3e0, see `bars`).
    pub fn scene_bars(&self, w: u32, h: u32) -> Vec<crate::bars::Bar> {
        let v = self.view(w, h);
        let eye = self.cam.cam.eye();
        let cfg = &self.cam.cam.cfg;
        // The ground direction from the screen's top towards its bottom.
        let fwd = self.cam.cam.target - eye;
        let down = glam::Vec2::new(-fwd.x, -fwd.y).normalize_or_zero();
        let all = self.bars_alt || self.bars_all;
        let mut out = Vec::new();
        for e in self.world.ents.values() {
            if !self.bars.shown(&self.world, e.id, self.sel, self.hovered, all) {
                continue;
            }
            // The view test is on the entity's own position (0x5ab3e0:
            // eCamera::InView of +0x54) [O, REA kai-decomp], where the port
            // tested the moved anchor.
            let own = Vec3::new(e.pos.x, e.pos.y, e.z);
            if !crate::bars::in_view(Self::project(&v, own, w, h), w, h) {
                continue;
            }
            // xEntity::Radius (scene 0x1005df10: the zones extender's
            // +0xbc x scale, `Def::zone_radius`) for both the anchor and
            // the building scale (0x5ab3e0, 0x5aac30) [O]; the obstacle
            // bound the port used made the castle's bar 199 px where run
            // r62-23120 drew 178 [R].
            let r = e.def.zone_radius.max(0.0);
            let p = if down == glam::Vec2::ZERO { Vec3::new(e.pos.x, e.pos.y, e.z + r) } else { Vec3::new(e.pos.x + down.x * r, e.pos.y + down.y * r, e.z) };
            let Some((sx, sy)) = Self::project(&v, p, w, h) else { continue };
            let dist = (Vec3::new(e.pos.x, e.pos.y, e.z) - eye).length();
            let building = (e.kind == Kind::Building).then_some(r);
            let scale = self.bars.cvars.scale(building, dist, cfg.distance_min, cfg.distance_max);
            let rel = crate::world::quest::relation(&self.world, self.world.player, e.kingdom);
            let f = &e.fighter;
            out.push(crate::bars::Bar {
                id: e.id,
                x: sx,
                y: sy,
                scale,
                health: crate::bars::percent(e.hp, e.max_hp),
                mana: f.has_mana.then(|| crate::bars::percent(f.mana, f.max_mana)),
                color: crate::bars::bar_color(rel),
            });
        }
        out
    }

    /// The mood icons over the heroes (M2FlagViewPainter 0x592f60 ->
    /// 0x58fdf0 / 0x58fc20, `world::emotion`): ff_atlas frame `0x20 +
    /// index` (texture/fx/billboards/mood/<name>.dds) at the
    /// `head_fx_point` bone, skipped under the fog, inside a building or
    /// without the bone. Size `m2FlagSize` (64) times the distance scale
    /// of `m2FlagScale` (1.0 .. 1.13 over 0..50 m, 0x5937d0), raised by
    /// `m2FlagEmoteOffset` y (0.62 sizes) [I: the parallel-camera units of
    /// 0x5937d0 taken as screen pixels]; the alpha of 0x58fc20.
    fn draw_emoticons(&self, gui: &mut Gui, v: &View, w: u32, h: u32, clip: m2_ui::Rect, out: &mut m2_ui::DrawList) {
        const FLAG_SIZE: f32 = 64.0;
        const SCALE: (f32, f32) = (1.0, 1.13);
        const EMOTE_OFFSET_Y: f32 = 0.62;
        let eye = self.cam.cam.eye();
        for e in self.world.ents.values() {
            if !e.alive || e.inside.is_some() || !self.world.seen(e) {
                continue;
            }
            let Some((name, alpha)) = self.world.emoticon(e.id) else { continue };
            let Some(m) = self.models.bone_world(e.id, "head_fx_point") else { continue };
            let head = Vec3::from(m[3]);
            let Some((x, y)) = Self::project(v, head, w, h) else { continue };
            let d = (head - eye).length().clamp(0.0, 50.0);
            let s = SCALE.0 + d * 0.02 * (SCALE.1 - SCALE.0);
            let half = FLAG_SIZE * s * 0.5;
            let cy = y - EMOTE_OFFSET_Y * FLAG_SIZE * s;
            let a = (alpha * 255.0).round() as u32;
            let color = (a << 24) | 0x00ff_ffff;
            gui.draw_image_file(&self.vfs, &format!("texture/fx/billboards/mood/{name}.dds"), [x - half, cy - half, x + half, cy + half], color, clip, out);
        }
    }

    /// The HUD over the frame.
    pub fn hud_list(&mut self, gui: &mut Gui) -> m2_ui::DrawList {
        let vfs = self.vfs.clone();
        let size = self.hud.size();
        if self.cinema.locked() {
            // m2GUIVisible 0, the shutter, the fader.
            return self.cinema.draw(size.0, size.1);
        }
        if let Some(l) = &self.lords {
            // The lords window covers the screen (AL_CLIENT); boxes over it.
            let mut list = gui.draw(&vfs, &l.win, size);
            if self.boxes.open() {
                list.cmds.extend(self.boxes.draw(gui, &vfs, size).cmds);
            }
            return list;
        }
        self.hud.fill_magic(gui, &vfs, &self.world);
        self.hud.hovered = self.hovered;
        self.hud.fill_panels(gui, &vfs, &self.world);
        let t = self.cam.cam.target;
        let (w, h) = (self.hud.size().0 as u32, self.hud.size().1 as u32);
        let ring = self.footprint(w, h);
        // Flags stand as billboards (`{"flagview" {"offset" 0 0 1.8}}` in
        // entity/items/flags/*.def) of texture/fx/billboards/factionflags.
        let mut under = m2_ui::DrawList::default();
        let v = self.view(w, h);
        let clip = m2_ui::Rect { x: 0, y: 0, w: w as i32, h: h as i32 };
        for f in &self.world.flags {
            let base = Vec3::new(f.pos.x, f.pos.y, self.world.ground(f.pos));
            let Some(rect) = Self::flag_rect(&v, base, w, h) else { continue };
            let kind = match f.kind {
                m2_game::targets::flags::FlagKind::Attack => "attack",
                m2_game::targets::flags::FlagKind::Protect => "protect",
                m2_game::targets::flags::FlagKind::Fear => "fear",
                m2_game::targets::flags::FlagKind::Explore => "explore",
            };
            let color = if self.sel == Some(f.id) { 0xffff_ffff } else { 0xffe0_e0e0 };
            gui.draw_image_file(&self.vfs, &format!("texture/fx/billboards/factionflags/flag_{kind}_bl.dds"), rect, color, clip, &mut under);
        }
        if self.show_emotions {
            self.draw_emoticons(gui, &v, w, h, clip, &mut under);
        }
        let bars = self.scene_bars(w, h);
        if let Some(bw) = self.bars.window(&bars, (w as i32, h as i32)) {
            under.cmds.extend(gui.draw(&self.vfs, &bw, (w as i32, h as i32)).cmds);
        }
        // The minimap's fog overlay and the camera footprint.
        self.hud.minimap_fog = match (&self.fog_map, &self.hud.minimap) {
            (Some(f), Some((img, m))) => Some((crate::hud::fog_minimap(img, *m, f.texture(), f.rect()), *m)),
            _ => None,
        };
        let corners = [(0.0, 0.0), (w as f32, 0.0), (w as f32, h as f32), (0.0, h as f32)].map(|(x, y)| self.ground_at(x, y, w, h));
        let view = if corners.iter().all(Option::is_some) { Some(corners.map(|c| c.map(|p| (p.x, p.y)).unwrap())) } else { let _ = t; None };
        let mut list = self.hud.draw(gui, &self.vfs, &self.world, view);
        list.cmds.splice(0..0, under.cmds);
        if let Some((pts, ok)) = ring {
            let color = if ok { 0xff40_e040 } else { 0xffe0_3030 };
            let clip = m2_ui::Rect { x: 0, y: 0, w: w as i32, h: h as i32 };
            let dots = pts.iter().map(|&(x, y)| m2_ui::DrawCmd::Fill { dst: [x - 2.0, y - 2.0, x + 2.0, y + 2.0], color, clip });
            // Under the interface.
            list.cmds.splice(0..0, dots);
        }
        if self.boxes.open() {
            list.cmds.extend(self.boxes.draw(gui, &vfs, size).cmds);
        }
        if let Some(d) = &mut self.sync {
            d.resize(size.0, size.1);
            list.cmds.extend(d.draw(gui, &vfs, size).cmds);
        }
        if let Some(o) = &self.overlay {
            list.cmds.extend(o.draw(gui, &self.vfs).cmds);
        }
        list.cmds.extend(self.cinema.draw(size.0, size.1).cmds);
        list
    }

    /// Look at a world position (a minimap click).
    pub fn look_at(&mut self, x: f32, y: f32) {
        self.cam.cam.target.x = x;
        self.cam.cam.target.y = y;
    }

    /// Centre the camera on the selection.
    /// The player's castle goes back to the start view (`Cam::home`: its
    /// door bone, pitch, yaw and distance), as the game's focus on the
    /// castle's log row left it [R run r81-35676, test
    /// `install_castle_focus_camera_against_run_81`]; other entities keep
    /// the plain centring, not yet recorded.
    pub fn focus(&mut self, id: Option<Id>) {
        if id.is_some() && id == self.castle() {
            self.cam.cam = self.cam.home.clone();
            return;
        }
        if let Some(e) = id.and_then(|i| self.world.ents.get(&i)) {
            self.cam.cam.target = Vec3::new(e.pos.x, e.pos.y, e.z);
        }
    }

    /// An event log row's focus (EventLogPanel_ItemSelect, EventFocusEntity
    /// 0x5cfc40): the castle as `focus`; any other entity puts the target
    /// at its (x, y) at height 0, not its ground height [R run r83-40536:
    /// a guild_warrior's build row at (-70, 100), ground 9.75 in the port,
    /// gave target (-70, 100, 0), eye 30.04 above it, pitch, yaw and
    /// distance kept]. Only this path: the mover behind 0x6ad0f0 is not
    /// located [U], so other focuses keep the ground height.
    pub fn log_focus(&mut self, id: Option<Id>) {
        if id.is_some() && id == self.castle() {
            return self.focus(id);
        }
        if let Some(e) = id.and_then(|i| self.world.ents.get(&i)) {
            self.cam.cam.target = Vec3::new(e.pos.x, e.pos.y, 0.0);
        }
    }

    /// The player's castle.
    pub fn castle(&self) -> Option<Id> {
        self.world.ents.values().find(|e| e.kingdom == self.world.player && e.has_class("castle")).map(|e| e.id)
    }

    /// Recruit at the selected guild (R).
    pub fn recruit(&mut self) -> Option<Command> {
        let g = self.sel?;
        let e = self.world.ents.get(&g)?;
        (e.kingdom == self.world.player && self.world.guild_hero(g).is_some()).then_some(Command::Recruit { guild: g })
    }
}

/// Per static draw of `scene`, whether the fog hides it: the draws of each
/// ordinary map entity whose position is `fogged`.
/// Stop drawing the static model of a destroyed map building: its ruin is
/// drawn with the units (`Models::build`) until it is deleted.
pub fn hide_ruins(scene: &Scene, world: &crate::world::World, hidden: &mut [bool]) {
    // Trade-post markers taken by a building, until one is put back
    // (world::markers; the fades are not drawn).
    let markers_gone: Vec<i64> = world.marker_draws().into_iter().filter(|(_, a)| *a <= 0.0).map(|(id, _)| id).collect();
    for (id, draws) in &scene.entity_draws {
        let wid = *id as crate::world::Id;
        let ruined = world.ents.get(&wid).is_some_and(|e| !e.spawned && e.ruined.is_some());
        // A tree a building's WoodCutter felled (0x42f8f0).
        let ruined = ruined || world.felled.contains_key(id) || markers_gone.contains(id);
        // An upgraded map building is drawn with the units, at its level.
        let upgraded = || {
            let owner = scene.piece_owner.get(id).map_or(wid, |o| *o as crate::world::Id);
            world.ents.get(&owner).is_some_and(|e| world.upgraded_map_building(e))
        };
        // A piece of a map building: at full health as loaded, damaged as
        // its health step shows it.
        let broken = || {
            let owner = scene.piece_owner.get(id)?;
            match world.ents.get(&(*owner as crate::world::Id)).filter(|e| !e.spawned && damaged_static(e)) {
                Some(e) => scene.health_hidden.get(health_step(e)).map(|set| set.contains(id)),
                None => Some(scene.damage_pieces.contains(id)),
            }
        };
        // A map building the randomizer moved (world::randomize): drawn
        // with the units at its new place.
        let moved = || {
            let owner = scene.piece_owner.get(id).map_or(wid, |o| *o as crate::world::Id);
            world.ents.get(&owner).is_some_and(|e| e.spawned)
        };
        if ruined || upgraded() || moved() || broken().unwrap_or(false) {
            for h in &mut hidden[draws.clone()] {
                *h = true;
            }
        }
    }
}

/// The map scenery the zone randomizer carried (`World::carried_props`,
/// 0x41b6d0): its static draws moved by the zone's move, and its fog
/// position with them. Ground decals among the draws move as they are [I].
pub fn carry_props(scene: &mut Scene, world: &World) {
    for (id, d) in world.carried_props() {
        let Some(r) = scene.entity_draws.iter().find(|(e, _)| *e == id).map(|(_, r)| r.clone()) else { continue };
        let mut seen = std::collections::HashSet::new();
        for k in r.clone() {
            let dr = &mut scene.draws[k];
            dr.center = [dr.center[0] + d[0], dr.center[1] + d[1], dr.center[2] + d[2]];
            let (a, n) = (dr.first_index as usize, dr.index_count as usize);
            for &i in &scene.indices[a..a + n] {
                if seen.insert(i) {
                    let v = &mut scene.vertices[i as usize];
                    v.pos = [v.pos[0] + d[0], v.pos[1] + d[1], v.pos[2] + d[2]];
                }
            }
        }
        for f in scene.fog_entities.iter_mut().filter(|f| f.draws.contains(&r.start)) {
            f.pos = [f.pos[0] + d[0], f.pos[1] + d[1]];
        }
    }
}

/// Felled map trees while their SoftDeleter runs: the tree's own static
/// draws (hidden in the static scene, see [`hide_ruins`]) copied into the
/// dynamic geometry, turned about the foot along the spin and faded
/// (m2_game::buildings::spawn::effects::{fall_angle, fade_opacity}).
pub fn falling_trees(scene: &Scene, world: &World, d: &mut Dynamic) {
    use m2_game::buildings::spawn::effects::{fade_opacity, fall_angle, TREE_FADE_MS};
    let now = world.now();
    for (id, f) in &world.felled {
        let t = now - f.at_ms;
        if !(0..TREE_FADE_MS).contains(&t) {
            continue;
        }
        let Some((_, draws)) = scene.entity_draws.iter().find(|(e, _)| e == id) else { continue };
        let Some((_, p)) = world.trees.iter().find(|(e, _)| e == id) else { continue };
        if let (Some(fog), Some(player)) = (&world.fog, world.player) {
            if fog.fogged(player, p.x, p.y) {
                continue;
            }
        }
        let foot = Vec3::new(p.x, p.y, world.ground(*p));
        let used = || draws.clone().flat_map(|k| {
            let dr = &scene.draws[k];
            scene.indices[dr.first_index as usize..(dr.first_index + dr.index_count) as usize].iter().map(|&i| &scene.vertices[i as usize])
        });
        let top = used().map(|v| v.pos[2]).fold(foot.z, f32::max);
        let w0 = (f.spin[0] * f.spin[0] + f.spin[1] * f.spin[1]).sqrt();
        let axis = Vec3::new(f.spin[0], f.spin[1], 0.0).normalize_or(Vec3::Y);
        let rot = glam::Mat3::from_axis_angle(axis, fall_angle(t as f32 / 1000.0, w0, top - foot.z));
        let first = d.draws.len();
        for k in draws.clone() {
            let dr = &scene.draws[k];
            let base = d.indices.len() as u32;
            for &i in &scene.indices[dr.first_index as usize..(dr.first_index + dr.index_count) as usize] {
                let mut v = scene.vertices[i as usize];
                v.pos = (rot * (Vec3::from(v.pos) - foot) + foot).into();
                v.normal = (rot * Vec3::from(v.normal)).normalize_or_zero().into();
                let tg = (rot * Vec3::new(v.tangent[0], v.tangent[1], v.tangent[2])).normalize_or_zero();
                v.tangent = [tg.x, tg.y, tg.z, v.tangent[3]];
                d.indices.push(d.vertices.len() as u32);
                d.vertices.push(v);
            }
            let mut nd = dr.clone();
            nd.first_index = base;
            nd.center = (rot * (Vec3::from(dr.center) - foot) + foot).into();
            d.draws.push(nd);
        }
        crate::models::fade_draws(d, first, fade_opacity(t, TREE_FADE_MS));
    }
}

/// The 5 % step of a building's health the broken pieces are looked up at.
fn health_step(e: &crate::world::Ent) -> usize {
    if e.max_hp <= 0.0 {
        return 20;
    }
    ((e.hp / e.max_hp * 20.0).ceil().clamp(0.0, 20.0)) as usize
}

/// A map building below full health: its broken pieces leave the static
/// scene (Scene::health_hidden).
pub fn damaged_static(e: &crate::world::Ent) -> bool {
    !e.is_unit() && e.alive && e.ruined.is_none() && e.max_hp > 0.0 && e.hp < e.max_hp && e.site.is_none()
}

pub fn fog_hidden(scene: &Scene, fogged: impl Fn(f32, f32) -> bool) -> Vec<bool> {
    let mut hidden = vec![false; scene.draws.len()];
    for e in &scene.fog_entities {
        if fogged(e.pos[0], e.pos[1]) {
            for h in &mut hidden[e.draws.clone()] {
                *h = true;
            }
        }
    }
    hidden
}

/// The pause owner of a focus loss (the game's MainGameWindow pause object,
/// 0x476270/0x4762c0), apart from the player's own (1).
pub const FOCUS_PAUSE: u32 = 2;

/// What a change of activation does besides the clock.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FocusOutcome {
    /// Skip the cut-scene (CSSManager 0x5518d0: state 1 → `{m2Rewind}`).
    Skip,
    /// GAME_WINDOW's `PANEL_PAUSE_vis` (0x61fab0).
    PausePanel(bool),
}

/// A change of window activation [O, REA]: app.dll's eWindow::Proc
/// (0x10011bf0) on WM_ACTIVATE takes active = LOWORD(wParam) ≠ 0 and not
/// minimized; on a change eWindowStd::OnActive (0x100131f0) sends eEvent
/// 0x12 with it. MainGameWindow's OnEvent (0x625060), with GAME_WINDOW
/// shown and the options' `auto_pause` set (M2Options +0x34: game_specific
/// +0x28, registered as `auto_pause` by 0x65ed80 [I] on the base offset):
/// in a cut-scene (CSSManager +0x20 ≠ 0) it calls 0x5518d0, which skips one
/// still playing (state 1, either way the focus goes); otherwise the
/// object at +0x4c (vtable 0x8a9578) gets slot 0 (0x61fb40) on losing
/// activation, slot 1 (0x61fb70) on regaining it: in single player
/// BeginPause / EndPause (0x476270 / 0x4762c0; multiplayer neither), then
/// 0x61fab0 sets `PANEL_PAUSE_vis` to the clock's paused state, false in
/// multiplayer. It is not the in-game menu.
pub fn focus_changed(w: &mut World, active: bool, auto_pause: bool, mp: bool) -> Option<FocusOutcome> {
    if !auto_pause {
        return None;
    }
    if let Some(c) = &w.script.cinematic {
        return (!c.skipping).then_some(FocusOutcome::Skip);
    }
    if !mp {
        if active {
            w.clock.end_pause(FOCUS_PAUSE);
        } else {
            w.clock.begin_pause(FOCUS_PAUSE);
        }
    }
    Some(FocusOutcome::PausePanel(!mp && w.clock.paused()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The event log's focus on the castle row [R run r81-35676, single_01,
    /// exec.js `logfocus` (EventFocusEntity 0x5cfc40) then `cam`]: the
    /// camera settled at target (13.08, 32.03, 6.24), pitch 0.76, yaw 0.31,
    /// distance 43.6, the castle standing at (15.34, 25.03). Compared here
    /// with the port's start view (`Cam::home`, SetDefaultCameraPosition
    /// 0x4cbdf0: the castle's door bone) and with `Game::focus`'s target.
    #[test]
    fn install_castle_focus_camera_against_run_81() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let opts = m2_render::LoadOptions::default();
        let scene = m2_render::load(&vfs, "map/single_missions/single_01", None, &opts).unwrap();
        let cam = Cam::new(&scene, CameraConfig::load(&vfs));
        let h = &cam.home;
        let got = (h.target.x, h.target.y, h.target.z, h.pitch, h.yaw, h.distance);
        eprintln!("home {got:?}");
        let near = |a: f32, b: f32, tol: f32| (a - b).abs() <= tol;
        assert!(near(h.target.x, 13.08, 0.05) && near(h.target.y, 32.03, 0.05) && near(h.target.z, 6.24, 0.05), "{got:?}");
        assert!(near(h.pitch, 0.76, 0.01) && near(h.yaw, 0.31, 0.01) && near(h.distance, 43.6, 0.05), "{got:?}");
    }

    /// The event log's focus on a fresh build row [R run r83-40536,
    /// single_01, exec.js `logfocus` on the guild_warrior's
    /// `#ui_Log_build` row within its 15 s, then `cam`]: the row's +0x5c
    /// held the building, and the camera target went to (-70, 100, 0),
    /// the building's ground point, with pitch 0.76, yaw 0.3109 and
    /// distance 43.6 kept: `Game::log_focus`.
    #[test]
    fn install_build_row_focus_target_matches_run_83() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let gui = Gui::load(&vfs).unwrap();
        let mut g = Game::load(Arc::new(vfs), &gui, "single_missions/single_01", 1, (3840, 2160)).unwrap();
        let before = g.cam.cam.clone();
        let id = g.world.ents.values().find(|e| e.alive && e.def.name.eq_ignore_ascii_case("guild_warrior")).map(|e| e.id).unwrap();
        g.world.ents.get_mut(&id).unwrap().pos = m2_sim::loco::V2::new(-70.0, 100.0);
        assert!(g.world.ground(m2_sim::loco::V2::new(-70.0, 100.0)) > 1.0, "the ground is not flat there");
        g.log_focus(Some(id));
        let c = &g.cam.cam;
        assert_eq!((c.target.x, c.target.y, c.target.z), (-70.0, 100.0, 0.0));
        assert_eq!((c.pitch, c.yaw, c.distance), (before.pitch, before.yaw, before.distance));
    }

    /// Losing and regaining activation [O, REA 0x625060 / 0x61fb40 /
    /// 0x61fb70 / 0x61fab0]: single player pauses and shows PANEL_PAUSE,
    /// keeps the player's own pause on return; multiplayer neither pauses
    /// nor shows it; `auto_pause` off does nothing; a cut-scene is skipped
    /// instead, once.
    #[test]
    fn install_focus_loss_pauses_like_the_game() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let vfs = std::sync::Arc::new(vfs);
        let mut w = World::load(vfs.clone(), "map/single_missions/single_01", 0.0, 1).unwrap();
        w.quant(crate::world::TICK_MS);
        assert_eq!(focus_changed(&mut w, false, false, false), None);
        assert!(!w.clock.paused());
        assert_eq!(focus_changed(&mut w, false, true, false), Some(FocusOutcome::PausePanel(true)));
        assert!(w.clock.paused());
        assert_eq!(focus_changed(&mut w, true, true, false), Some(FocusOutcome::PausePanel(false)));
        assert!(!w.clock.paused());
        // The player's own pause stays, and so does the panel.
        w.command(&Command::Pause(true));
        assert_eq!(focus_changed(&mut w, false, true, false), Some(FocusOutcome::PausePanel(true)));
        assert_eq!(focus_changed(&mut w, true, true, false), Some(FocusOutcome::PausePanel(true)));
        assert!(w.clock.paused());
        w.command(&Command::Pause(false));
        // Multiplayer: no pause, the panel forced off.
        assert_eq!(focus_changed(&mut w, false, true, true), Some(FocusOutcome::PausePanel(false)));
        assert!(!w.clock.paused());
        // A cut-scene playing is skipped; one already skipping is left.
        w.script.cinematic = Some(crate::world::mstate::Cinematic { name: "c".into(), until: 1_000_000, start: 0, skipping: false });
        assert_eq!(focus_changed(&mut w, false, true, false), Some(FocusOutcome::Skip));
        assert!(!w.clock.paused());
        w.skip_cinematic();
        assert_eq!(focus_changed(&mut w, true, true, false), None);
        // GAME_WINDOW has the PANEL_PAUSE_vis variable the game sets.
        let gui = Gui::load(&vfs).unwrap();
        let mut hud = crate::hud::Hud::new(&gui, &vfs, 1280, 725).unwrap();
        assert!(hud.win.set_var("PANEL_PAUSE_vis", m2_ui::Value::Bool(true)));
    }

    #[test]
    fn fog_hides_listed_entities_only() {
        let mut scene = m2_render::scene::Scene::new("t".into());
        scene.draws.resize(5, scene_draw());
        scene.fog_entities.push(m2_render::scene::FogEntity { draws: 1..3, pos: [10.0, 0.0] });
        scene.fog_entities.push(m2_render::scene::FogEntity { draws: 3..4, pos: [-10.0, 0.0] });
        let hidden = fog_hidden(&scene, |x, _| x > 0.0);
        assert_eq!(hidden, vec![false, true, true, false, false]);
        assert_eq!(fog_hidden(&scene, |_, _| false), vec![false; 5]);
    }

    fn scene_draw() -> m2_render::scene::Draw {
        m2_render::scene::Draw {
            first_index: 0,
            index_count: 0,
            layer: m2_render::scene::Layer::Ground,
            cull: m2_render::scene::Cull::None,
            material: m2_render::scene::DrawMaterial::simple(None),
            center: [0.0; 3],
        }
    }
}

/// Colour the `*nati_*` pieces of the map's buildings with their kingdom's
/// `color` (Majesty2.exe 0x65c8a0: Kingdom+0xf4 into the piece's colour,
/// drawn as the view's TFACTOR; the player's blue roofs, on bump and
/// simple materials alike: measured on the warrior guild's tiles, real =
/// untinted × (0.42, 0.66, 0.97) = 0xff6cabff, the player's colour [R]).
fn nation_colours(scene: &mut m2_render::Scene, world: &World) {
    for (owner, draws) in scene.nati_draws.clone() {
        let Some(k) = world.ents.get(&(owner as crate::world::Id)).and_then(|e| e.kingdom).and_then(|k| world.kingdoms.list.get(k)) else { continue };
        let c = k.color;
        let rgba = [((c >> 16) & 0xff) as f32 / 255.0, ((c >> 8) & 0xff) as f32 / 255.0, (c & 0xff) as f32 / 255.0, ((c >> 24) & 0xff) as f32 / 255.0];
        for d in &mut scene.draws[draws] {
            d.material.tfactor = [rgba[0], rgba[1], rgba[2], d.material.tfactor[3]];
            // simple_ps multiplies TFACTOR only when the flag says so (the
            // warrior guild's roof); bump always does (the castle's).
            d.material.flags |= m2_render::scene::flags::TFACTOR;
        }
    }
}

/// The commands a building button sends before its window opens: the
/// tavern's GatherPartyAction starts the casting (GatherPartyUserAction
/// 0x5b5dc0) when it can; the graveyard and the Hall of Lords only open
/// their windows (`bpanels`).
pub fn building_commands(w: &World, action: &str, owner: Id) -> Vec<Command> {
    match action {
        "GatherPartyAction" if w.can_gather(owner) => vec![Command::GatherParty { tavern: owner }],
        _ => Vec::new(),
    }
}
