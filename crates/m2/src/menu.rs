//! The front end: the game's menu windows over the main menu movie.

use anyhow::{Context, Result};
use m2_ui::{DrawCmd, DrawList, Gui, Image, Input, Rect, UiEvent, Window};
use m2_video::{Pacing, Player, PlayerOptions};
use m2_vfs::Vfs;

/// What a menu click asks the program to do.
#[derive(Debug, Clone, PartialEq)]
pub enum MenuAction {
    /// Start a single mission.
    Play,
    Exit,
    None,
}

pub struct Menu {
    pub win: Window,
    size: (i32, i32),
    movie: Option<Player>,
    /// The menu movie's picture, refreshed when the player decodes a frame.
    frame: Option<Image>,
}

/// The main menu movie: the first entry of `video/mainmenu.playlist`.
fn open_movie(vfs: &Vfs) -> Result<Player> {
    let list = String::from_utf8_lossy(&vfs.read("video/mainmenu.playlist")?).into_owned();
    let first = list.lines().map(str::trim).find(|l| !l.is_empty()).context("empty playlist")?;
    let path = format!("video/{}", m2_vfs::normalize(first));
    let mut p = Player::open(vfs.read(&path)?, PlayerOptions { looping: true, pacing: Pacing::Game, mute: true }).with_context(|| format!("opening {path}"))?;
    p.play();
    Ok(p)
}

impl Menu {
    pub fn new(gui: &Gui, vfs: &Vfs, name: &str, w: i32, h: i32) -> Result<Menu> {
        let mut win = gui.window(vfs, name)?;
        win.layout(w, h);
        let movie = match open_movie(vfs) {
            Ok(p) => Some(p),
            Err(e) => {
                eprintln!("menu movie: {e:#}");
                None
            }
        };
        Ok(Menu { win, size: (w, h), movie, frame: None })
    }

    /// Switch to another menu window (MENU_MAIN, MENU_SINGLE ...).
    pub fn open(&mut self, gui: &Gui, vfs: &Vfs, name: &str) -> Result<()> {
        let mut win = gui.window(vfs, name)?;
        win.layout(self.size.0, self.size.1);
        self.win = win;
        Ok(())
    }

    pub fn resize(&mut self, w: i32, h: i32) {
        if self.size != (w, h) {
            self.size = (w, h);
            self.win.layout(w, h);
        }
    }

    /// Advance the movie by `dt` seconds; true when its picture changed.
    pub fn advance(&mut self, dt: f64) -> bool {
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

    /// The movie's current picture.
    pub fn picture(&self) -> Option<&Image> {
        self.frame.as_ref()
    }

    /// The interface over the movie (the movie as the first command, key `movie`).
    pub fn draw(&mut self, gui: &mut Gui, vfs: &Vfs) -> DrawList {
        let (w, h) = self.size;
        let mut list = gui.draw(vfs, &self.win, (w, h));
        if let Some(f) = &self.frame {
            let r = m2_video::letterbox(f.width, f.height, w as u32, h as u32);
            let dst = [r.x as f32, r.y as f32, (r.x + r.width) as f32, (r.y + r.height) as f32];
            list.cmds.insert(0, DrawCmd::Image { key: "movie".into(), dst, clip: Rect { x: 0, y: 0, w, h } });
        }
        list
    }

    pub fn input(&mut self, input: Input) -> Vec<UiEvent> {
        self.win.handle(input)
    }

    /// Follow a click: open the next window, or ask to play or exit.
    pub fn action(&mut self, gui: &Gui, vfs: &Vfs, ev: &UiEvent) -> MenuAction {
        let UiEvent::Message { action: Some(a), message, component } = ev else { return MenuAction::None };
        if !message.eq_ignore_ascii_case("MT_MOUSELCLICK") {
            return MenuAction::None;
        }
        let open = |m: &mut Menu, n: &str| {
            if let Err(e) = m.open(gui, vfs, n) {
                eprintln!("{n}: {e:#}");
            }
        };
        match (a.as_str(), component.as_str()) {
            ("OpenSingleMissionSelectAction", _) => {
                open(self, "MENU_SINGLE");
                MenuAction::None
            }
            // Quick mission (and continue, and load) start the mission directly:
            // the mission list and the save games are not built yet.
            ("SingleMenuSelect" | "SingleMenu_ContinueGame" | "SingleMenuLoad", _) => MenuAction::Play,
            ("SingleMenuBack", _) => {
                open(self, "MENU_MAIN");
                MenuAction::None
            }
            ("OpenCampaignMenuAction", _) => MenuAction::Play,
            ("ExitGameAction", _) => MenuAction::Exit,
            (_, c) if c.eq_ignore_ascii_case("but_back") => {
                open(self, "MENU_MAIN");
                MenuAction::None
            }
            _ => MenuAction::None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use m2_ui::MouseButton;

    /// Click the centre of a named component; the actions it leads to.
    fn click(m: &mut Menu, gui: &Gui, vfs: &Vfs, name: &str) -> (Vec<UiEvent>, Vec<MenuAction>) {
        let r = m.win.root.find(name).unwrap_or_else(|| panic!("{name}")).frame;
        let (x, y) = (r.x + r.w / 2, r.y + r.h / 2);
        let mut evs = m.input(Input::Move { x, y });
        evs.extend(m.input(Input::Down { x, y, button: MouseButton::Left }));
        evs.extend(m.input(Input::Up { x, y, button: MouseButton::Left }));
        let acts = evs.iter().map(|e| m.action(gui, vfs, e)).filter(|a| *a != MenuAction::None).collect();
        (evs, acts)
    }

    /// Main menu > Single Mission > Quick Mission asks to play; Back returns;
    /// Exit asks to leave. The buttons make their sounds.
    #[test]
    fn install_menu_flow() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let gui = Gui::load(&vfs).unwrap();
        let mut m = Menu::new(&gui, &vfs, "MENU_MAIN", 1280, 720).unwrap();
        assert!(m.advance(0.04), "the menu movie shows a picture");
        let (evs, acts) = click(&mut m, &gui, &vfs, "but_single");
        assert!(acts.is_empty());
        assert!(evs.iter().any(|e| matches!(e, UiEvent::Sound(_))), "{evs:?}");
        assert!(m.win.name.eq_ignore_ascii_case("MENU_SINGLE"), "{}", m.win.name);
        let (_, acts) = click(&mut m, &gui, &vfs, "but_quick_mission");
        assert_eq!(acts, [MenuAction::Play]);
        click(&mut m, &gui, &vfs, "but_back");
        assert!(m.win.name.eq_ignore_ascii_case("MENU_MAIN"));
        let (_, acts) = click(&mut m, &gui, &vfs, "but_exit");
        assert_eq!(acts, [MenuAction::Exit]);
    }
}
