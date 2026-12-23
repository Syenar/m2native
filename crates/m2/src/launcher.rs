//! The edition chooser shown before the game starts.
//!
//! The original's Launcher (Launcher/Launcher.cpp) [O]: GameStateInitEngine
//! (0x4d41f0) tests the folders `resource.expansion_1..3` (0x74c930), hides
//! its splash window and, when any exists, runs a layered window
//! `M2_LauncherWindow` (0x40e4f0, built by 0x40e000) and waits for a pick.
//! The pick is the edition (0 base, 1..3 an expansion) stored in the
//! startup options (0x729b00 +0); `FUN_00729b00() > 2` is the Monster
//! Kingdom test the race buttons use. The close button quits.
//!
//! Layout (0x40e000; images `localization\launcher\<name>_n.bmp` and
//! `_h.bmp` under the mouse, 0x40e7c0):
//! * `m2_closebutton` at (405, 68), 32×32;
//! * `but_m2` at (100, 100), 300×80;
//! * `but_mp1`, `but_mp2`, `but_mp3` for the expansions installed, at
//!   x 100 from y 190 down in steps of 90, 300×80;
//! * the background `launcher_bg<n>.bmp`, n = 1 + the expansions shown
//!   (the window takes its size, centred on the desktop).
//!
//! The window procedure (0x40dbd0) takes the button under the mouse on
//! a left release: close → quit, `but_m2` → 0, `but_mpN` → N.
//!
//! The port draws the same images in its own window, centred, before the
//! interface loads (the original's is a separate desktop window [I]).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use m2_ui::{DrawCmd, DrawList, Image, Input, MouseButton, Rect};
use m2_vfs::Edition;

/// A launcher button: name and rectangle in the background's pixels.
#[derive(Debug, Clone, PartialEq)]
pub struct Button {
    pub name: &'static str,
    pub rect: Rect,
    /// None: the close button.
    pub pick: Option<Edition>,
}

/// What a click chose.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Pick {
    Edition(Edition),
    Quit,
}

/// Which expansions are installed (the folders 0x4d41f0 tests).
pub fn installed(game: &Path) -> [bool; 3] {
    [1, 2, 3].map(|n| game.join(format!("resource.expansion_{n}")).is_dir())
}

/// The buttons and background for the installed expansions (0x40e000).
pub fn layout(flags: [bool; 3]) -> (Vec<Button>, Option<String>) {
    let mut b = vec![
        Button { name: "m2_closebutton", rect: Rect { x: 0x195, y: 0x44, w: 32, h: 32 }, pick: None },
        Button { name: "but_m2", rect: Rect { x: 100, y: 100, w: 300, h: 80 }, pick: Some(Edition::Base) },
    ];
    const NAMES: [&str; 3] = ["but_mp1", "but_mp2", "but_mp3"];
    let mut y = 0xbe;
    let mut count = 1;
    for (i, on) in flags.iter().enumerate() {
        if *on {
            b.push(Button { name: NAMES[i], rect: Rect { x: 100, y, w: 300, h: 80 }, pick: Some(Edition::Expansion(i as u8 + 1)) });
            y += 0x5a;
            count += 1;
        }
    }
    let bg = (2..=4).contains(&count).then(|| format!("launcher_bg{count}.bmp"));
    (b, bg)
}

pub struct Launcher {
    pub buttons: Vec<Button>,
    pub bg: Option<String>,
    pub size: (i32, i32),
    pub hover: Option<usize>,
    images: HashMap<String, Image>,
}

impl Launcher {
    /// The chooser for an install, or None when no expansion is installed
    /// (the original then starts the base game without a window).
    pub fn new(game: &Path) -> Option<Launcher> {
        let flags = installed(game);
        if !flags.iter().any(|f| *f) {
            return None;
        }
        let (buttons, bg) = layout(flags);
        let dir = game.join("localization").join("launcher");
        let mut images = HashMap::new();
        let mut load = |file: String| {
            let p: PathBuf = dir.join(&file);
            match std::fs::read(&p).map_err(|e| e.to_string()).and_then(|d| Image::decode(&d).map_err(|e| format!("{e:?}"))) {
                Ok(img) => {
                    images.insert(key(&file), img);
                }
                Err(e) => eprintln!("launcher: {}: {e}", p.display()),
            }
        };
        if let Some(b) = &bg {
            load(b.clone());
        }
        for b in &buttons {
            load(format!("{}_n.bmp", b.name));
            load(format!("{}_h.bmp", b.name));
        }
        let size = bg.as_ref().and_then(|b| images.get(&key(b))).map(|i| (i.width as i32, i.height as i32)).unwrap_or((500, 500));
        Some(Launcher { buttons, bg, size, hover: None, images })
    }

    /// The images, for the interface's store (keys `launcher/<file>`).
    pub fn images(&self) -> impl Iterator<Item = (&String, &Image)> {
        self.images.iter()
    }

    fn origin(&self, screen: (i32, i32)) -> (i32, i32) {
        ((screen.0 - self.size.0) / 2, (screen.1 - self.size.1) / 2)
    }

    fn at(&self, screen: (i32, i32), x: i32, y: i32) -> Option<usize> {
        let (ox, oy) = self.origin(screen);
        self.buttons.iter().position(|b| b.rect.contains(x - ox, y - oy))
    }

    /// The background, then each button (`_h` under the mouse).
    pub fn draw(&self, screen: (i32, i32)) -> DrawList {
        let clip = Rect { x: 0, y: 0, w: screen.0, h: screen.1 };
        let (ox, oy) = self.origin(screen);
        let mut l = DrawList::default();
        l.cmds.push(DrawCmd::Fill { dst: [0.0, 0.0, screen.0 as f32, screen.1 as f32], color: 0xff00_0000, clip });
        let mut put = |file: &str, r: Rect| {
            let k = key(file);
            if self.images.contains_key(&k) {
                l.cmds.push(DrawCmd::Image { key: k, dst: [(ox + r.x) as f32, (oy + r.y) as f32, (ox + r.x + r.w) as f32, (oy + r.y + r.h) as f32], clip });
            }
        };
        if let Some(b) = &self.bg {
            put(b, Rect { x: 0, y: 0, w: self.size.0, h: self.size.1 });
        }
        for (i, b) in self.buttons.iter().enumerate() {
            let state = if self.hover == Some(i) { "h" } else { "n" };
            put(&format!("{}_{state}.bmp", b.name), b.rect);
        }
        l
    }

    /// The mouse: hover on moves, a pick on a left release over a button.
    pub fn input(&mut self, screen: (i32, i32), input: Input) -> Option<Pick> {
        match input {
            Input::Move { x, y } => {
                self.hover = self.at(screen, x, y);
                None
            }
            Input::Up { x, y, button: MouseButton::Left } => {
                let b = &self.buttons[self.at(screen, x, y)?];
                Some(b.pick.map_or(Pick::Quit, Pick::Edition))
            }
            _ => None,
        }
    }
}

fn key(file: &str) -> String {
    format!("launcher/{file}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_follows_0x40e000() {
        let (b, bg) = layout([true, false, true]);
        let names: Vec<_> = b.iter().map(|b| (b.name, b.rect.y)).collect();
        assert_eq!(names, vec![("m2_closebutton", 0x44), ("but_m2", 100), ("but_mp1", 190), ("but_mp3", 280)]);
        assert_eq!(bg.as_deref(), Some("launcher_bg3.bmp"));
        assert_eq!(b[3].pick, Some(Edition::Expansion(3)));
        assert_eq!(layout([true, true, true]).1.as_deref(), Some("launcher_bg4.bmp"));
    }

    #[test]
    fn install_launcher_picks_an_edition() {
        let game = PathBuf::from(std::env::var("M2_GAME").unwrap_or_else(|_| r"D:\SteamLibrary\steamapps\common\Majesty 2 Collection".into()));
        if !game.join("Majesty2.exe").exists() {
            return;
        }
        let Some(mut l) = Launcher::new(&game) else { return };
        assert!(l.images().count() >= 5, "the launcher's bitmaps load");
        let screen = (1280, 720);
        let (ox, oy) = ((screen.0 - l.size.0) / 2, (screen.1 - l.size.1) / 2);
        assert_eq!(l.input(screen, Input::Move { x: ox + 150, y: oy + 120 }), None);
        assert_eq!(l.hover, Some(1));
        assert!(l.draw(screen).cmds.iter().any(|c| matches!(c, DrawCmd::Image { key, .. } if key == "launcher/but_m2_h.bmp")));
        assert_eq!(l.input(screen, Input::Up { x: ox + 150, y: oy + 120, button: MouseButton::Left }), Some(Pick::Edition(Edition::Base)));
        assert_eq!(l.input(screen, Input::Up { x: ox + 0x195 + 5, y: oy + 0x44 + 5, button: MouseButton::Left }), Some(Pick::Quit));
        if let Some(i) = l.buttons.iter().position(|b| b.name == "but_mp3") {
            let r = l.buttons[i].rect;
            assert_eq!(l.input(screen, Input::Up { x: ox + r.x + 10, y: oy + r.y + 10, button: MouseButton::Left }), Some(Pick::Edition(Edition::Expansion(3))));
        }
    }
}
