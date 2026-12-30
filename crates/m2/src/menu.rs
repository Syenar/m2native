//! The front end: the game's menu windows over the main menu movie.

use anyhow::{Context, Result};
use m2_game::campaign::Campaign;
use m2_ui::{DrawCmd, DrawList, Gui, Image, Input, Rect, UiEvent};

use crate::dialogs::{Act, Dialog, Kind};
use crate::missions;
use crate::saves::{SaveEntry, SaveStore};
use m2_video::{Pacing, Player, PlayerOptions};
use m2_vfs::Vfs;

/// The build string MainMenuWindow shows in `version_text` (0x727c60).
const GAME_VERSION: &str = "1.5.356 en (paradox) 2010-04-21";

/// What to start.
#[derive(Debug, Clone, PartialEq)]
pub enum Launch {
    /// A mission by map folder or name; with the campaign and level names
    /// when it is a campaign level.
    Map { map: String, campaign: Option<(String, String)> },
    /// A save game.
    Save(SaveEntry),
    /// A multiplayer game: the network is the menu's (`Menu::take_net`).
    Multiplayer { setup: crate::mpnet::Setup, seed: u64, slot: Option<u8> },
}

/// What a menu click asks the program to do.
#[derive(Debug, Clone, PartialEq)]
pub enum MenuAction {
    Launch(Launch),
    Exit,
    /// The options window's answer (applied by the program).
    Options(crate::optionswin::OptionsAct),
    None,
}

pub struct Menu {
    /// The window shown (MENU_MAIN, MENU_SINGLE, MISSION_SINGLE ...).
    pub dlg: Dialog,
    size: (i32, i32),
    movie: Option<Player>,
    /// The menu movie's picture, refreshed when the player decodes a frame.
    frame: Option<Image>,
    pub store: SaveStore,
    campaigns: Option<Vec<Campaign>>,
    /// The movie file shown (empty: the main menu movie) and the looping
    /// one that follows a campaign's intro.
    movie_file: String,
    after: Option<String>,
    /// Movies still to play before `after` (the campaign's other outros).
    queue: Vec<String>,
    /// The monitor's display modes, for the options window.
    pub modes: Vec<(u32, u32)>,
    /// The multiplayer windows, over the menu while the player is in the
    /// room or a game's lobby.
    pub mp: Option<crate::mpmenu::MpMenu>,
    /// The credits' scroll: (offset, viewport height, text height).
    credits: Option<(i32, i32, i32)>,
}

/// A movie of `video/`, playing.
fn open_video(vfs: &Vfs, file: &str, looping: bool) -> Result<Player> {
    let path = format!("video/{}", m2_vfs::normalize(file));
    let mut p = Player::open(vfs.read(&path)?, PlayerOptions { looping, pacing: Pacing::Game, mute: false }).with_context(|| format!("opening {path}"))?;
    p.play();
    Ok(p)
}

/// The main menu movie: the first entry of `video/mainmenu.playlist`.
fn open_movie(vfs: &Vfs) -> Result<Player> {
    let list = String::from_utf8_lossy(&vfs.read("video/mainmenu.playlist")?).into_owned();
    let first = list.lines().map(str::trim).find(|l| !l.is_empty()).context("empty playlist")?;
    let path = format!("video/{}", m2_vfs::normalize(first));
    let mut p = Player::open(vfs.read(&path)?, PlayerOptions { looping: true, pacing: Pacing::Game, mute: false }).with_context(|| format!("opening {path}"))?;
    p.play();
    Ok(p)
}

impl Menu {
    pub fn new(gui: &mut Gui, vfs: &Vfs, name: &str, w: i32, h: i32, store: SaveStore) -> Result<Menu> {
        let dlg = Dialog::open(gui, vfs, name, Kind::Plain, (w, h))?;
        let movie = match open_movie(vfs) {
            Ok(p) => Some(p),
            Err(e) => {
                eprintln!("menu movie: {e:#}");
                None
            }
        };
        let mut m = Menu { dlg, size: (w, h), movie, frame: None, store, campaigns: None, movie_file: String::new(), after: None, queue: Vec::new(), modes: Vec::new(), mp: None, credits: None };
        m.open(gui, vfs, name)?;
        Ok(m)
    }

    fn campaigns(&mut self, vfs: &Vfs) -> Vec<Campaign> {
        self.campaigns.get_or_insert_with(|| Campaign::all(vfs)).clone()
    }

    /// Switch to another menu window (MENU_MAIN, MENU_SINGLE ...), filled
    /// as the game fills it.
    pub fn open(&mut self, gui: &mut Gui, vfs: &Vfs, name: &str) -> Result<()> {
        let kind = Dialog::kind_of(name);
        if let Kind::CampaignMap { .. } = kind {
            let i = self.continue_campaign(vfs).unwrap_or(0);
            return self.open_map(gui, vfs, i);
        }
        if !self.movie_file.is_empty() {
            self.set_movie(vfs, "", true);
        }
        let mut d = Dialog::open(gui, vfs, name, kind.clone(), self.size)?;
        let set_active = |d: &mut Dialog, n: &str, on: bool| {
            if let Some(c) = d.win.root.find_mut(n) {
                c.props.set("active", m2_ui::Value::Bool(on));
            }
        };
        match name.to_ascii_uppercase().as_str() {
            // MainMenuWindow activate (0x6172b0) sets `version_text` to the
            // build string 0x727c60 makes: "%s %s (%s) %s" of the version, the
            // static language "en" (0xa0ba58), "paradox" and "2010-04-21"; the
            // shown text "1.5.356 en (paradox) 2010-04-21" [R run 33668].
            "MENU_MAIN" => {
                if let Some(c) = d.win.root.find_mut("version_text") {
                    c.props.set("caption", m2_ui::Value::Str(GAME_VERSION.into()));
                }
            }
            // 0x609130: Load needs a single save, Continue the last one too.
            "MENU_SINGLE" => {
                let any = !self.store.list_all(false).is_empty();
                set_active(&mut d, "but_load_mission", any);
                set_active(&mut d, "but_continue", any && self.store.last(false).is_some());
            }
            "MENU_CAMPAIGN" => {
                let cont = self.continue_campaign(vfs).is_some();
                set_active(&mut d, "but_continue", cont);
                set_active(&mut d, "but_load_campaign", !self.store.list_all(true).is_empty());
            }
            _ => {}
        }
        match kind {
            Kind::Options => {
                let s = crate::options::Settings::load(vfs, &self.store.profile);
                d.options = Some(crate::optionswin::OptionsWin::new(vfs, s, &self.modes));
            }
            Kind::Missions => {
                d.missions = missions::single_missions(vfs, &gui.loc);
                d.sel = (!d.missions.is_empty()).then_some(0);
                d.show_random(&self.store);
            }
            Kind::Load { .. } => {}
            Kind::Campaigns => {
                d.campaigns = self.campaigns(vfs);
                d.sel = (!d.campaigns.is_empty()).then_some(0);
            }
            _ => {}
        }
        d.refresh(gui, vfs);
        // CreditsWindow (0x62ae10): the text runs up through its box, one
        // line of pixels a GUI tick (0x62aaf0 adds 1 / (text height - box
        // height) of the range per event 0x3309; the 1.0 stored at
        // 0x86c4f9), from below the box (a top margin of the box's height)
        // until it has left at the top (the same margin after), then again.
        self.credits = None;
        if name.eq_ignore_ascii_case("CREDITS") {
            if let Some(c) = d.win.root.find("credits_text") {
                let view = c.client.h;
                let text = gui.caption_height(vfs, c);
                self.credits = Some((-view, view, text));
            }
        }
        self.dlg = d;
        Ok(())
    }

    /// LOAD_GAME for single missions or campaigns.
    fn open_load(&mut self, gui: &mut Gui, vfs: &Vfs, campaign: bool) -> Result<()> {
        let mut d = Dialog::open(gui, vfs, "LOAD_GAME", Kind::Load { campaign }, self.size)?;
        d.missions = missions::single_missions(vfs, &gui.loc);
        d.saves = self.store.list_all(campaign);
        d.sel = (!d.saves.is_empty()).then_some(0);
        d.refresh(gui, vfs);
        self.dlg = d;
        Ok(())
    }

    /// The campaign map of campaign `i` with its stored progress.
    fn open_map(&mut self, gui: &mut Gui, vfs: &Vfs, i: usize) -> Result<()> {
        let all = self.campaigns(vfs);
        let Some(c) = all.get(i) else { return Ok(()) };
        let mut p = self.store.campaign(c).unwrap_or_else(|| c.start());
        // Movie-only levels (the intro) are done once shown.
        while let Some(&j) = c.available(&p).iter().find(|&&j| c.levels[j].movie_only) {
            c.complete(&mut p, j, 1, &|_| false);
            if let Err(e) = self.store.set_campaign(c, &p) {
                eprintln!("campaign progress: {e:#}");
            }
        }
        // The map's background movie (`s_video`), after the intro if one plays.
        if !c.video.is_empty() {
            if self.after.is_some() {
                self.after = Some(c.video.clone());
            } else if self.movie_file != c.video {
                self.set_movie(vfs, &c.video.clone(), true);
            }
        }
        let mut d = Dialog::open(gui, vfs, "CAMPAIGN_MAP", Kind::CampaignMap { campaign: i }, self.size)?;
        d.campaigns = all;
        d.progress = Some(p);
        d.show_random(&self.store);
        d.refresh(gui, vfs);
        self.dlg = d;
        Ok(())
    }

    /// The campaign Continue goes back to: the last one played, if started.
    fn continue_campaign(&mut self, vfs: &Vfs) -> Option<usize> {
        let name = self.store.last_campaign()?;
        let all = self.campaigns(vfs);
        let i = all.iter().position(|c| c.name == name)?;
        self.store.campaign(&all[i]).map(|_| i)
    }

    /// Show the map of the campaign named `name` (after a campaign level).
    /// A campaign with no level left first plays its outro movies
    /// (`CampaignCompleteInfo/Movies`), then the map.
    pub fn open_campaign_map(&mut self, gui: &mut Gui, vfs: &Vfs, name: &str) -> Result<()> {
        let all = self.campaigns(vfs);
        match all.iter().position(|c| c.name == name) {
            Some(i) => {
                let c = &all[i];
                let done = self.store.campaign(c).is_some_and(|p| c.finished(&p));
                if done {
                    let mut movies = c.outro_movies(&|_| true);
                    if !movies.is_empty() {
                        let first = movies.remove(0);
                        let bg = c.video.clone();
                        if self.set_movie(vfs, &first, false) {
                            self.queue = movies;
                            self.after = Some(bg);
                        }
                    }
                }
                self.open_map(gui, vfs, i)
            }
            None => self.open(gui, vfs, "MENU_CAMPAIGN"),
        }
    }

    /// A new campaign (StartNewCampaignAction, then CAMPAIGN_SELECT's
    /// Start): every level open, the movie-only levels (the intro) played
    /// at once, then the map.
    fn start_campaign(&mut self, gui: &mut Gui, vfs: &Vfs, i: usize) -> Result<()> {
        let all = self.campaigns(vfs);
        let Some(c) = all.get(i) else { return Ok(()) };
        let p = c.start();
        if let Err(e) = self.store.set_campaign(c, &p) {
            eprintln!("campaign progress: {e:#}");
        }
        // A new campaign shows its `s_videoINTRO` first (0x458550), then
        // the map with its own movie.
        let (intro, bg) = (c.video_intro.clone(), c.video.clone());
        if !intro.is_empty() && self.set_movie(vfs, &intro, false) {
            self.after = Some(bg);
        }
        self.open_map(gui, vfs, i)
    }

    pub fn resize(&mut self, w: i32, h: i32) {
        if self.size != (w, h) {
            self.size = (w, h);
            self.dlg.resize(w, h);
            if let Some(mp) = &mut self.mp {
                mp.resize(w, h);
            }
        }
    }
    /// Show movie `file` of `video/` (empty: the main menu movie); false
    /// when it cannot be opened (the old one stays).
    fn set_movie(&mut self, vfs: &Vfs, file: &str, looping: bool) -> bool {
        let p = if file.is_empty() { open_movie(vfs) } else { open_video(vfs, file, looping) };
        match p {
            Ok(p) => {
                self.movie = Some(p);
                self.frame = None;
                self.movie_file = file.to_owned();
                self.after = None;
                true
            }
            Err(e) => {
                eprintln!("movie {file}: {e:#}");
                false
            }
        }
    }

    /// The campaign intro is playing (a click skips it).
    pub fn intro_playing(&self) -> bool {
        self.after.is_some()
    }

    /// Skip the campaign intro to the movie after it.
    pub fn skip_intro(&mut self, vfs: &Vfs) {
        while !self.queue.is_empty() {
            let next = self.queue.remove(0);
            let after = self.after.take();
            let rest = std::mem::take(&mut self.queue);
            if self.set_movie(vfs, &next, false) {
                self.after = after;
                self.queue = rest;
                return;
            }
            self.after = after;
            self.queue = rest;
        }
        if let Some(next) = self.after.take() {
            if !self.set_movie(vfs, &next, true) {
                self.set_movie(vfs, "", true);
            }
        }
    }

    /// Advance the movie by `dt` seconds; true when its picture changed.
    pub fn advance(&mut self, dt: f64) -> bool {
        if let Some((off, view, text)) = &mut self.credits {
            *off += 1;
            if *off > *text {
                *off = -*view;
            }
            if let Some(c) = self.dlg.win.root.find_mut("credits_text") {
                c.props.set("current_slider_pos", m2_ui::Value::Int(*off));
            }
        }
        let Some(p) = &mut self.movie else { return false };
        let u = p.update(dt);
        if u.new_picture || self.frame.is_none() {
            let r = p.movie().picture_rect();
            if let Some(f) = p.picture() {
                self.frame = Some(Image { width: r.width, height: r.height, rgba: f.to_rgba_region(r) });
                return true;
            }
        }
        false
    }

    /// The playing movie, for its sound.
    pub fn player_mut(&mut self) -> Option<&mut Player> {
        self.movie.as_mut()
    }

    /// The movie's current picture.
    pub fn picture(&self) -> Option<&Image> {
        self.frame.as_ref()
    }

    /// The campaign map's still picture (`win_bg`, MAP_M2_WORLD, 1024 wide)
    /// stands in for the background movie: 0x604390 starts the campaign's
    /// `s_video` (0x477840) and sets `win_bg` visible only when there is
    /// none or it did not start (0x60454a..0x604609) [O].
    fn show_map_still(&mut self) {
        if !matches!(self.dlg.kind, Kind::CampaignMap { .. }) {
            return;
        }
        let playing = self.movie.is_some() && !self.movie_file.is_empty();
        if let Some(c) = self.dlg.win.root.find_mut("win_bg") {
            c.props.set("visible", m2_ui::Value::Bool(!playing));
        }
    }

    /// The interface over the movie (the movie as the first command, key `movie`).
    pub fn draw(&mut self, gui: &mut Gui, vfs: &Vfs) -> DrawList {
        // The intro ended: the map's own movie.
        if self.after.is_some() && self.movie.as_ref().is_some_and(|p| matches!(p.state(), m2_video::PlayState::Finished | m2_video::PlayState::Error)) {
            self.skip_intro(vfs);
        }
        let (w, h) = self.size;
        self.show_map_still();
        // The intro plays alone, full screen.
        let mut list = if self.intro_playing() {
            DrawList::default()
        } else if let Some(mp) = &self.mp {
            mp.draw(gui, vfs)
        } else {
            self.dlg.draw(gui, vfs)
        };
        if let Some(f) = &self.frame {
            let r = m2_video::letterbox(f.width, f.height, w as u32, h as u32);
            let dst = [r.x as f32, r.y as f32, (r.x + r.width) as f32, (r.y + r.height) as f32];
            list.cmds.insert(0, DrawCmd::Image { key: "movie".into(), dst, clip: Rect { x: 0, y: 0, w, h } });
        }
        list
    }

    /// Route a mouse event and follow what it asks for.
    pub fn input(&mut self, gui: &mut Gui, vfs: &Vfs, input: Input) -> (Vec<UiEvent>, MenuAction) {
        // A click skips the campaign intro.
        if self.intro_playing() {
            if let Input::Down { .. } = input {
                self.skip_intro(vfs);
                return (Vec::new(), MenuAction::None);
            }
        }
        if let Some(mp) = &mut self.mp {
            // The create-server popup's box (+0xaacce, 0x5f3100 / 0x5f3380).
            let click = matches!(input, Input::Down { .. } | Input::Up { .. });
            if click {
                mp.random = self.store.random(crate::saves::RND_SERVER);
            }
            let (evs, act) = mp.input(gui, vfs, input);
            if click {
                if let Err(e) = self.store.set_random(crate::saves::RND_SERVER, mp.random) {
                    eprintln!("profile: {e:#}");
                }
            }
            return (evs, self.follow_mp(gui, vfs, act));
        }
        let (evs, act) = self.dlg.input(gui, vfs, &self.store.clone(), input);
        if let Input::Up { .. } = input {
            self.dlg.store_random(&self.store);
        }
        // The window's own answer, else the plain menu buttons.
        let own = act != Act::None;
        let mut out = self.follow(gui, vfs, act);
        if !own {
            for e in &evs {
                let a = self.action(gui, vfs, e);
                if a != MenuAction::None {
                    out = a;
                    break;
                }
            }
        }
        (evs, out)
    }

    /// Typed text and the wheel go to the window shown.
    pub fn text(&mut self, gui: &mut Gui, vfs: &Vfs, t: &str) -> MenuAction {
        if let Some(mp) = &mut self.mp {
            let a = mp.text(gui, vfs, t);
            return self.follow_mp(gui, vfs, a);
        }
        let _ = self.dlg.key_text(gui, vfs, t);
        MenuAction::None
    }

    pub fn wheel(&mut self, gui: &mut Gui, vfs: &Vfs, notches: i32) {
        if let Some(mp) = &mut self.mp {
            mp.wheel(gui, vfs, notches);
            return;
        }
        self.dlg.wheel(gui, vfs, notches);
    }

    /// Every frame: the multiplayer network.
    pub fn poll(&mut self, gui: &mut Gui, vfs: &Vfs) -> MenuAction {
        let Some(mp) = &mut self.mp else { return MenuAction::None };
        let a = mp.poll(gui, vfs);
        self.follow_mp(gui, vfs, a)
    }

    /// Shots: the room, or (`host`: a mission name) a game hosted on it.
    pub fn shot_mp(&mut self, gui: &mut Gui, vfs: &Vfs, opts: crate::mpnet::NetOpts, host: Option<&str>) -> Result<()> {
        let mut m = crate::mpmenu::MpMenu::open(gui, vfs, self.size, opts)?;
        if let Some(h) = host {
            m.host_now(gui, vfs, h);
        }
        let t = std::time::Instant::now();
        while t.elapsed() < std::time::Duration::from_millis(1500) {
            m.poll(gui, vfs);
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        self.mp = Some(m);
        Ok(())
    }

    /// The network of the multiplayer game being launched.
    pub fn take_net(&mut self) -> Option<crate::mpnet::MpNet> {
        self.mp.as_mut().and_then(|m| m.take_net())
    }

    /// Show the room again over `net` (back from a multiplayer game).
    pub fn open_room(&mut self, gui: &mut Gui, vfs: &Vfs, net: crate::mpnet::MpNet) {
        match crate::mpmenu::MpMenu::with_net(gui, vfs, self.size, net) {
            Ok(m) => self.mp = Some(m),
            Err(e) => eprintln!("MPLAYER_LOBBY_NEW: {e:#}"),
        }
    }

    fn follow_mp(&mut self, gui: &mut Gui, vfs: &Vfs, a: crate::mpmenu::MpAct) -> MenuAction {
        use crate::mpmenu::MpAct;
        match a {
            MpAct::None => MenuAction::None,
            MpAct::Back => {
                self.mp = None;
                self.go(gui, vfs, "MENU_MULTIPLAYER");
                MenuAction::None
            }
            MpAct::Launch { setup, seed, slot } => MenuAction::Launch(Launch::Multiplayer { setup, seed, slot }),
        }
    }

    /// Escape: back one window, or `true` to leave from the main menu.
    pub fn back(&mut self, gui: &mut Gui, vfs: &Vfs) -> bool {
        if let Some(mp) = &mut self.mp {
            let a = mp.back(gui, vfs);
            self.follow_mp(gui, vfs, a);
            return false;
        }
        let to = match self.dlg.kind {
            Kind::Missions => "MENU_SINGLE",
            Kind::Load { campaign: false } => "MENU_SINGLE",
            Kind::Load { campaign: true } | Kind::Campaigns | Kind::CampaignMap { .. } => "MENU_CAMPAIGN",
            _ if self.dlg.name().eq_ignore_ascii_case("MENU_MAIN") => return true,
            _ => "MENU_MAIN",
        };
        self.go(gui, vfs, to);
        false
    }

    fn go(&mut self, gui: &mut Gui, vfs: &Vfs, name: &str) {
        if let Err(e) = self.open(gui, vfs, name) {
            eprintln!("{name}: {e:#}");
        }
    }

    fn follow(&mut self, gui: &mut Gui, vfs: &Vfs, act: Act) -> MenuAction {
        match act {
            Act::None => MenuAction::None,
            Act::Open(n) => {
                self.go(gui, vfs, &n);
                MenuAction::None
            }
            Act::Close => {
                let back = if matches!(self.dlg.kind, Kind::Load { campaign: true }) { "MENU_CAMPAIGN" } else { "MENU_SINGLE" };
                self.go(gui, vfs, back);
                MenuAction::None
            }
            Act::StartMission(m) => MenuAction::Launch(Launch::Map { map: m.dir, campaign: None }),
            Act::LoadSave(e) => MenuAction::Launch(Launch::Save(e)),
            Act::StartCampaign(i) => {
                if let Err(e) = self.start_campaign(gui, vfs, i) {
                    eprintln!("campaign: {e:#}");
                }
                MenuAction::None
            }
            Act::Briefing { campaign, level } => {
                // The map button sends 0x6ddd16 with the level (0x604700) and
                // the state tree goes on to the shop login / loading screen,
                // which shows `#<level>_briefing`. The BRIEFING window opens
                // only from GameStateBriefing (0x458720 -> 0x62c950), and that
                // state is never built: its vftable 0x887ed8 is written only
                // by its constructor 0x4587d0 (no callers) and destructor
                // 0x458840 [O, REA]; run 44088 showed no briefing window [R].
                // So no level, with or without a starting shop, gets one.
                self.follow(gui, vfs, Act::PlayLevel { campaign, level })
            }
            Act::ShowMap(i) => {
                if let Err(e) = self.open_map(gui, vfs, i) {
                    eprintln!("campaign: {e:#}");
                }
                MenuAction::None
            }
            Act::PlayLevel { campaign, level } => {
                let all = self.campaigns(vfs);
                let c = &all[campaign];
                MenuAction::Launch(Launch::Map { map: c.level_dir(level), campaign: Some((c.name.clone(), c.levels[level].name.clone())) })
            }
            Act::Exit => MenuAction::Exit,
            Act::Options(o) => {
                if !matches!(o, crate::optionswin::OptionsAct::Apply(_)) {
                    self.go(gui, vfs, "MENU_MAIN");
                }
                MenuAction::Options(o)
            }
            _ => MenuAction::None,
        }
    }

    /// Follow a button of a plain menu: open the next window, or ask to play
    /// or exit.
    fn action(&mut self, gui: &mut Gui, vfs: &Vfs, ev: &UiEvent) -> MenuAction {
        let UiEvent::Message { action: Some(a), message, component } = ev else { return MenuAction::None };
        if !message.eq_ignore_ascii_case("MT_MOUSELCLICK") {
            return MenuAction::None;
        }
        if self.dlg.win.root.find(component).is_some_and(|c| !c.active()) {
            return MenuAction::None;
        }
        match (a.as_str(), component.as_str()) {
            ("OpenSingleMissionSelectAction", _) => self.go(gui, vfs, "MENU_SINGLE"),
            // Quick Mission opens the mission list (evOpenSingleSelectMission).
            ("SingleMenuSelect", _) => self.go(gui, vfs, "MISSION_SINGLE"),
            // Continue loads the last single save (0x6098f0, 0x616610).
            ("SingleMenu_ContinueGame", _) => {
                if let Some(e) = self.store.last(false) {
                    return MenuAction::Launch(Launch::Save(e));
                }
            }
            ("SingleMenuLoad", _) => {
                if let Err(e) = self.open_load(gui, vfs, false) {
                    eprintln!("LOAD_GAME: {e:#}");
                }
            }
            ("SingleMenuBack", _) => self.go(gui, vfs, "MENU_MAIN"),
            ("OpenCampaignMenuAction", _) => self.go(gui, vfs, "MENU_CAMPAIGN"),
            ("OpenCampaignSelectWindowAction", _) => {
                if let Some(i) = self.continue_campaign(vfs) {
                    if let Err(e) = self.open_map(gui, vfs, i) {
                        eprintln!("CAMPAIGN_MAP: {e:#}");
                    }
                }
            }
            ("StartNewCampaignAction", _) => self.go(gui, vfs, "CAMPAIGN_SELECT"),
            ("OpenCampaignLoadDlgAction", _) => {
                if let Err(e) = self.open_load(gui, vfs, true) {
                    eprintln!("LOAD_GAME: {e:#}");
                }
            }
            ("ExitGameAction", _) => return MenuAction::Exit,
            ("OpenMultiplayerMenuAction", _) => self.go(gui, vfs, "MENU_MULTIPLAYER"),
            // LAN and Internet both join the room of m2native.ini through
            // m2-net (docs/net.md) [I: the original's LAN broadcast and
            // GameSpy have no counterpart].
            ("StartLANAction" | "StartGameSpyAction", _) => {
                let opts = crate::mpnet::NetOpts::from_config();
                match crate::mpmenu::MpMenu::open(gui, vfs, self.size, opts) {
                    Ok(m) => self.mp = Some(m),
                    Err(e) => eprintln!("multiplayer: {e:#}"),
                }
            }
            ("BackToMainMenuAction", _) => self.go(gui, vfs, "MENU_MAIN"),
            // Credits (0x62abe0 opens CREDITS; but_close is
            // CreditsWindow_Cancel back to the main menu).
            ("OpenCreditsWindowAction", _) => self.go(gui, vfs, "CREDITS"),
            ("CreditsWindow_Cancel", _) => self.go(gui, vfs, "MENU_MAIN"),
            ("CloseWindow", _) if self.dlg.kind == Kind::Plain => self.go(gui, vfs, "MENU_MAIN"),
            (_, c) if c.eq_ignore_ascii_case("but_back") && self.dlg.kind == Kind::Plain => self.go(gui, vfs, "MENU_MAIN"),
            _ => {}
        }
        MenuAction::None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use m2_ui::MouseButton;

    fn click_at(m: &mut Menu, gui: &mut Gui, vfs: &Vfs, x: i32, y: i32) -> (Vec<UiEvent>, Vec<MenuAction>) {
        let mut evs = Vec::new();
        let mut acts = Vec::new();
        for i in [Input::Move { x, y }, Input::Down { x, y, button: MouseButton::Left }, Input::Up { x, y, button: MouseButton::Left }] {
            let (e, a) = m.input(gui, vfs, i);
            evs.extend(e);
            if a != MenuAction::None {
                acts.push(a);
            }
        }
        (evs, acts)
    }

    /// Click the centre of a named component; the actions it leads to.
    fn click(m: &mut Menu, gui: &mut Gui, vfs: &Vfs, name: &str) -> (Vec<UiEvent>, Vec<MenuAction>) {
        let r = m.dlg.win.root.find(name).unwrap_or_else(|| panic!("{name}")).frame;
        click_at(m, gui, vfs, r.x + r.w / 2, r.y + r.h / 2)
    }

    fn temp_store(tag: &str) -> SaveStore {
        let p = std::env::temp_dir().join(format!("m2native-menu-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        SaveStore::at(p)
    }

    /// MISSION_SINGLE's `but_random` is shown ticked as the profile has it
    /// (0x608c50) and a click keeps the new state in the profile (0x607b60);
    /// the campaign map has its own box (0x604390).
    #[test]
    fn install_random_box() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let mut gui = Gui::load(&vfs).unwrap();
        let store = temp_store("rnd");
        let mut m = Menu::new(&mut gui, &vfs, "MISSION_SINGLE", 1280, 720, store.clone()).unwrap();
        let b = m.dlg.win.root.find("but_random").unwrap();
        assert!(b.visible() && !b.props.bool("checked"));
        click(&mut m, &mut gui, &vfs, "but_random");
        assert!(store.random(crate::saves::RND_SINGLE) && !store.random(crate::saves::RND_CAMPAIGN));
        m.go(&mut gui, &vfs, "MISSION_SINGLE");
        assert!(m.dlg.win.root.find("but_random").unwrap().props.bool("checked"));
        click(&mut m, &mut gui, &vfs, "but_random");
        assert!(!store.random(crate::saves::RND_SINGLE));
        m.open_campaign_map(&mut gui, &vfs, "Campaign_01").unwrap();
        assert!(m.dlg.name().eq_ignore_ascii_case("CAMPAIGN_MAP"));
        assert!(m.dlg.win.root.find("but_random").unwrap().visible());
        click(&mut m, &mut gui, &vfs, "but_random");
        assert!(store.random(crate::saves::RND_CAMPAIGN) && !store.random(crate::saves::RND_SINGLE));
    }

    /// Main menu > Single Mission > Quick Mission opens the mission list;
    /// picking a row shows its title and Start plays it; Back returns;
    /// Exit asks to leave. Without saves, Continue and Load are off.
    #[test]
    fn install_menu_flow() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let mut gui = Gui::load(&vfs).unwrap();
        let store = temp_store("flow");
        let mut m = Menu::new(&mut gui, &vfs, "MENU_MAIN", 1280, 720, store.clone()).unwrap();
        assert!(m.advance(0.04), "the menu movie shows a picture");
        // MainMenuWindow 0x6172b0: the build string, not `#uiGameVersion` [R run 33668].
        assert_eq!(m.dlg.win.root.find("version_text").unwrap().props.str("caption"), "1.5.356 en (paradox) 2010-04-21");
        let (evs, acts) = click(&mut m, &mut gui, &vfs, "but_single");
        assert!(acts.is_empty());
        assert!(evs.iter().any(|e| matches!(e, UiEvent::Sound(_))), "{evs:?}");
        assert!(m.dlg.name().eq_ignore_ascii_case("MENU_SINGLE"), "{}", m.dlg.name());
        assert!(!m.dlg.win.root.find("but_continue").unwrap().active());
        assert!(!m.dlg.win.root.find("but_load_mission").unwrap().active());
        let (_, acts) = click(&mut m, &mut gui, &vfs, "but_quick_mission");
        assert!(acts.is_empty());
        assert!(m.dlg.name().eq_ignore_ascii_case("MISSION_SINGLE"));
        assert!(m.dlg.missions.len() >= 8);
        let i = m.dlg.missions.iter().position(|e| e.name == "single_02").unwrap();
        // Scroll it into view, then click its row.
        m.wheel(&mut gui, &vfs, -(i as i32));
        let r = m.dlg.win.root.find(&format!("item{i}")).expect("row of single_02").client;
        click_at(&mut m, &mut gui, &vfs, r.x + 10, r.y + r.h / 2);
        assert_eq!(m.dlg.sel, Some(i));
        let title = m.dlg.win.root.find("select_mission_name").unwrap().props.str("caption");
        assert_eq!(title, gui.loc.resolve("#single_02_name"));
        let (_, acts) = click(&mut m, &mut gui, &vfs, "but_start");
        assert_eq!(acts, [MenuAction::Launch(Launch::Map { map: "map/single_missions/single_02".into(), campaign: None })]);
        let (evs, _) = click(&mut m, &mut gui, &vfs, "but_back");
        assert!(m.dlg.name().eq_ignore_ascii_case("MENU_SINGLE"), "{evs:?}");
        click(&mut m, &mut gui, &vfs, "but_back");
        assert!(m.dlg.name().eq_ignore_ascii_case("MENU_MAIN"));
        click(&mut m, &mut gui, &vfs, "but_credits");
        assert!(m.dlg.name().eq_ignore_ascii_case("CREDITS"), "{}", m.dlg.name());
        // The credits start below the box and run up a pixel a tick.
        let (_, view, text) = m.credits.unwrap();
        assert!(text > view * 3, "{text} {view}");
        m.advance(0.016);
        m.advance(0.016);
        assert_eq!(m.dlg.win.root.find("credits_text").unwrap().props.int("current_slider_pos"), 2 - view);
        click(&mut m, &mut gui, &vfs, "but_close");
        assert!(m.dlg.name().eq_ignore_ascii_case("MENU_MAIN"));
        let (_, acts) = click(&mut m, &mut gui, &vfs, "but_exit");
        assert_eq!(acts, [MenuAction::Exit]);
        let _ = std::fs::remove_dir_all(&store.profile);
    }

    /// With a save on disk: Continue loads it, Load lists it and loads the
    /// picked row.
    #[test]
    fn install_menu_load() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let mut gui = Gui::load(&vfs).unwrap();
        let store = temp_store("load");
        let info = crate::saves::SaveInfo {
            name: "Before the ogre".into(),
            campaign: String::new(),
            level: String::new(),
            origin: "single_missions/single_01:single_01".into(),
            method: crate::saves::SaveMethod::Named,
            systime: [2026, 12, 23, 10, 0, 0],
            day: 2,
            map: "map/single_missions/single_01".into(),
            camera: [0.0, 0.0, 40.0],
        };
        let e = store.write(false, &info, b"state").unwrap();
        let mut m = Menu::new(&mut gui, &vfs, "MENU_SINGLE", 1280, 720, store.clone()).unwrap();
        let (_, acts) = click(&mut m, &mut gui, &vfs, "but_continue");
        assert_eq!(acts, [MenuAction::Launch(Launch::Save(e.clone()))]);
        click(&mut m, &mut gui, &vfs, "but_load_mission");
        assert!(m.dlg.name().eq_ignore_ascii_case("LOAD_GAME"));
        assert_eq!(m.dlg.saves.len(), 1);
        let label = m.dlg.win.root.find("item0").and_then(|r| r.find("mission_name")).unwrap().props.str("caption");
        assert!(label.starts_with("Before the ogre\nRomantics of the Road, day 2"), "{label}");
        let (_, acts) = click(&mut m, &mut gui, &vfs, "but_load");
        assert_eq!(acts, [MenuAction::Launch(Launch::Save(e))]);
        let _ = std::fs::remove_dir_all(&store.profile);
    }

    /// Campaign > New > Start: the intro is played at once and the map
    /// shows the first levels; clicking one plays it.
    #[test]
    fn install_menu_campaign() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let mut gui = Gui::load(&vfs).unwrap();
        let store = temp_store("campaign");
        let mut m = Menu::new(&mut gui, &vfs, "MENU_MAIN", 1280, 720, store.clone()).unwrap();
        click(&mut m, &mut gui, &vfs, "but_campaign");
        assert!(m.dlg.name().eq_ignore_ascii_case("MENU_CAMPAIGN"), "{}", m.dlg.name());
        assert!(!m.dlg.win.root.find("but_continue").unwrap().active());
        click(&mut m, &mut gui, &vfs, "but_new_campaign");
        assert!(m.dlg.name().eq_ignore_ascii_case("CAMPAIGN_SELECT"));
        let i = m.dlg.campaigns.iter().position(|c| c.name == "Campaign_01").unwrap();
        assert_eq!(i, 0, "the main campaign is first");
        click(&mut m, &mut gui, &vfs, "but_start");
        assert!(m.dlg.name().eq_ignore_ascii_case("CAMPAIGN_MAP"));
        // The campaign's intro movie plays first; a click skips it.
        assert!(m.intro_playing(), "the intro movie plays");
        m.skip_intro(&vfs);
        let p = m.dlg.progress.clone().unwrap();
        let c = &m.dlg.campaigns[0];
        let open: Vec<&str> = c.available(&p).iter().map(|&j| c.levels[j].name.as_str()).collect();
        assert_eq!(open, ["11_tutorial", "12_tradepost"]);
        // battle_1 is the intro's (complete, not on the map); the open
        // levels follow (0x604cc0).
        assert!(!m.dlg.win.root.find("battle_1").unwrap().visible());
        let r = m.dlg.win.root.find("battle_2").unwrap().client;
        // No briefing window (GameStateBriefing is never built): the level
        // launches, its briefing on the loading screen.
        let (_, acts) = click_at(&mut m, &mut gui, &vfs, r.x + r.w / 2, r.y + r.h / 2);
        assert!(!matches!(m.dlg.kind, Kind::Briefing { .. }), "{}", m.dlg.name());
        assert_eq!(acts.len(), 1, "{acts:?}");
        let MenuAction::Launch(Launch::Map { map, campaign: Some((cn, _)) }) = &acts[0] else { panic!("{acts:?}") };
        assert_eq!(cn, "Campaign_01");
        assert!(map.starts_with("map/campaign_01/1"), "{map}");
        assert_eq!(store.last_campaign().as_deref(), Some("Campaign_01"));
        let _ = std::fs::remove_dir_all(&store.profile);
    }

    /// The campaign map's battle_N slots against run lords13 [R cmap2 and
    /// cmap3 at 1280x725]: intro, 12, 21, 22 won, then 24 too.
    #[test]
    fn install_campaign_map_matches_run_lords13() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let mut gui = Gui::load(&vfs).unwrap();
        let store = temp_store("cmap13");
        let mut m = Menu::new(&mut gui, &vfs, "MENU_MAIN", 1280, 725, store.clone()).unwrap();
        click(&mut m, &mut gui, &vfs, "but_campaign");
        click(&mut m, &mut gui, &vfs, "but_new_campaign");
        click(&mut m, &mut gui, &vfs, "but_start");
        m.skip_intro(&vfs);
        let c = m.dlg.campaigns[0].clone();
        let mut p = c.start();
        for w in ["intro", "12_tradepost", "21_gasterbaters", "22_attack"] {
            c.complete(&mut p, c.level(w).unwrap(), 3, &|_| true);
        }
        // (slot, panel visible, active, ended/opened/hidden button shown, texture)
        let check = |m: &Menu, want: &[(usize, bool, bool, &str, &str)]| {
            for &(k, vis, act, which, tex) in want {
                let b = m.dlg.win.root.find(&format!("battle_{k}")).unwrap();
                assert_eq!((b.visible(), b.active()), (vis, act), "battle_{k}");
                if !vis {
                    continue;
                }
                for w in ["ended", "opened", "hidden"] {
                    let x = b.find(&format!("but_{w}_battle")).unwrap();
                    assert_eq!(x.visible(), w == which, "battle_{k} {w}");
                    assert_eq!(x.active(), act, "battle_{k} {w}");
                    if w != "hidden" {
                        assert_eq!(x.props.str("texture"), tex, "battle_{k} {w}");
                    }
                }
            }
        };
        m.dlg.progress = Some(p.clone());
        m.dlg.refresh(&mut gui, &vfs);
        check(&m, &[
            (1, false, true, "", ""),
            (2, true, true, "ended", "but_cmap_02_tradeposts_f"),
            (3, true, true, "ended", "but_cmap_05_twotowers_f"),
            (4, true, true, "ended", "but_cmap_06_baron_f"),
            (5, true, true, "opened", "but_cmap_03_ogre_n"),
            (6, true, true, "opened", "but_cmap_07_darkmage_n"),
            (7, true, true, "opened", "but_cmap_01_tutorial_n"),
            (8, true, false, "opened", "but_cmap_08_dragon_n"),
            (9, true, false, "hidden", "but_cmap_04_ratking_n"),
            (12, true, false, "hidden", "but_cmap_11_lich_n"),
            (17, true, false, "hidden", "but_cmap_16_barlog_n"),
            (18, false, true, "", ""),
            (30, false, true, "", ""),
        ]);
        c.complete(&mut p, c.level("24_dark_mage").unwrap(), 3, &|_| true);
        m.dlg.progress = Some(p);
        m.dlg.refresh(&mut gui, &vfs);
        check(&m, &[
            (5, true, true, "ended", "but_cmap_07_darkmage_f"),
            (6, true, true, "opened", "but_cmap_03_ogre_n"),
            (7, true, true, "opened", "but_cmap_08_dragon_n"),
            (8, true, true, "opened", "but_cmap_01_tutorial_n"),
            (9, true, false, "hidden", "but_cmap_04_ratking_n"),
        ]);
        // Places: the window's 1280x725 times p2_location, truncated.
        let at = |k: usize| { let b = m.dlg.win.root.find(&format!("battle_{k}")).unwrap(); (b.props.int("left"), b.props.int("top")) };
        assert_eq!([at(2), at(3), at(4), at(5), at(6), at(7), at(8), at(9), at(10), at(11), at(12)],
            [(604, 304), (895, 325), (988, 274), (1085, 344), (393, 229), (1004, 403), (733, 279), (306, 331), (458, 357), (345, 466), (529, 418)]);
        // The names are texture units of `texture_units.xml` (atlases
        // `but_cmap` = cmp_icons.dds and the expansions' `but_cmap2..4`),
        // so every button draws: no missing texture.
        gui.missing.clear();
        let list = m.dlg.draw(&mut gui, &vfs);
        let icons = list.cmds.iter().filter(|c| matches!(c, m2_ui::draw::DrawCmd::Quad(q) if q.texture.to_ascii_lowercase().contains("cmp_icons"))).count();
        assert!(icons >= 7, "{icons} quads from cmp_icons");
        let missing: Vec<&String> = gui.missing.iter().filter(|t| t.to_ascii_lowercase().contains("cmap")).collect();
        assert!(missing.is_empty(), "{missing:?}");
        let units = |n: &str| gui.skin.units.get(n).map(|u| (u.file.clone(), u.tuv));
        assert_eq!(units("BUT_CMAP_02_TRADEPOSTS_F"), Some(("BUT_CMAP".into(), 33)));
        assert_eq!(units("BUT_CMAP_08_DRAGON_N"), Some(("BUT_CMAP".into(), 7)));
        let _ = std::fs::remove_dir_all(&store.profile);
    }

    /// The still map (`win_bg`) shows only without the campaign's movie: it
    /// is 1024 wide and covered half the movie on wider screens.
    #[test]
    fn install_campaign_map_still_only_without_movie() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let mut gui = Gui::load(&vfs).unwrap();
        let store = temp_store("cmapbg");
        let mut m = Menu::new(&mut gui, &vfs, "MENU_MAIN", 1920, 1080, store.clone()).unwrap();
        click(&mut m, &mut gui, &vfs, "but_campaign");
        click(&mut m, &mut gui, &vfs, "but_new_campaign");
        click(&mut m, &mut gui, &vfs, "but_start");
        m.skip_intro(&vfs);
        let still = |l: &DrawList| l.cmds.iter().any(|c| matches!(c, DrawCmd::Quad(q) if q.texture.to_ascii_lowercase().contains("map_m2_world")));
        assert!(!m.movie_file.is_empty(), "the map's movie plays");
        let l = m.draw(&mut gui, &vfs);
        assert!(!still(&l), "the still map covers the movie");
        // No campaign movie (it could not be opened): the still map shows.
        m.movie = None;
        m.frame = None;
        let l = m.draw(&mut gui, &vfs);
        assert!(still(&l), "the still map stands in for the movie");
        let _ = std::fs::remove_dir_all(&store.profile);
    }

    /// The last level of a campaign done: the map plays the outro, then
    /// the map's own movie.
    #[test]
    fn install_menu_campaign_outro() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let mut gui = Gui::load(&vfs).unwrap();
        let store = temp_store("outro");
        let all = m2_game::campaign::Campaign::all(&vfs);
        let c = all.iter().find(|c| c.name == "Campaign_01").unwrap();
        let mut p = c.start();
        while let Some(&i) = c.available(&p).first() {
            c.complete(&mut p, i, 3, &|_| true);
        }
        store.set_campaign(c, &p).unwrap();
        let mut m = Menu::new(&mut gui, &vfs, "MENU_MAIN", 1280, 720, store.clone()).unwrap();
        m.open_campaign_map(&mut gui, &vfs, "Campaign_01").unwrap();
        assert!(m.intro_playing(), "the outro plays");
        assert!(m.movie_file.eq_ignore_ascii_case("M2_Campaign01_OUTRO_1024_theora.ogg"), "{}", m.movie_file);
        m.skip_intro(&vfs);
        assert!(!m.intro_playing());
        assert_eq!(m.movie_file, c.video);
        let _ = std::fs::remove_dir_all(&store.profile);
    }

    /// Every playable campaign level has the briefing's `#<level>_name` and
    /// `#<level>_desc` texts in the decoded locdata table (BriefingWindow 0x62c710 builds them with Localization::GenerateEntityNameKey 0x46eae0 / GenerateEntityDescKey 0x5c6560: `#` + level name + `_name` / `_desc`, into the link-table controls
    /// win_title_text and mission_description).
    #[test]
    fn install_briefing_keys_exist() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let gui = Gui::load(&vfs).unwrap();
        let mut missing = Vec::new();
        let mut found = 0;
        for c in m2_game::campaign::Campaign::all(&vfs) {
            for l in c.levels.iter().filter(|l| !l.movie_only) {
                for k in [format!("#{}_name", l.name), format!("#{}_briefing", l.name)] {
                    match gui.loc.get(&k) {
                        Some(t) if !t.trim().is_empty() => found += 1,
                        _ => missing.push(format!("{}: {k}", c.name)),
                    }
                }
            }
        }
        eprintln!("{found} briefing texts found");
        assert!(missing.is_empty(), "{missing:?}");
        assert!(found >= 32, "{found}");
    }
}
