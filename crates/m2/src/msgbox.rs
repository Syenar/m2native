//! A script's `Message box` on screen: the GAME_MSG window
//! (`Game::Ui::M2MessageBox`, registered at 0x5de300; filled at 0x5df660).
//!
//! SC_MessageBox (0x6ea810) queues a message (0x5de410 → 0x5ded40 /
//! 0x5dff50: title, text, picture and the close action `CloseM2MsgBox`) and
//! suspends the script until that action runs. The boxes show one at a time,
//! oldest first; the game is not paused under them (in the unattended
//! single_01 recording game time kept running for 390 s with the first box
//! open, docs/missions.md §8). OK, Enter or Escape closes the box
//! (`StandartDialogHotKeyProcessor` [I: the keys]); a box the script waits
//! on then sends `Command::CloseMessage` (opcode 30).

use std::collections::VecDeque;

use m2_ui::{DrawCmd, DrawList, Gui, Image, Input, UiEvent, Value, Window};
use m2_vfs::Vfs;
use m2_video::{Pacing, Player, PlayerOptions};

pub use crate::world::VIDEO_PICTURE;

/// The tutorial clip of a box whose picture names a video
/// ([`VIDEO_PICTURE`] prefix): `video/window_video/<name>.ogg`. 0x5df660
/// gives the name the `ogg` extension (0x74dc50) and drops the video when
/// the file does not exist (`xRepository::Exist`); then 0x639fb0 plays
/// `/video/window_video/<name>` looped into the window's `PANEL_video`.
pub fn video_path(picture: &str) -> Option<String> {
    let name = picture.strip_prefix(VIDEO_PICTURE)?;
    Some(format!("video/window_video/{}.ogg", m2_vfs::normalize(name)))
}

#[derive(Debug, Clone, PartialEq)]
pub struct Message {
    pub title: String,
    pub text: String,
    pub picture: String,
    /// The script waits for it (single player, the local kingdom).
    pub waits: bool,
}

#[derive(Default)]
pub struct MsgBoxes {
    queue: VecDeque<Message>,
    win: Option<Window>,
    size: (i32, i32),
    /// The front box's tutorial clip and its latest picture.
    video: Option<(Player, Option<Image>)>,
}

/// Painter key of the box's clip.
pub const VIDEO_KEY: &str = "msgbox_video";

fn set(win: &mut Window, name: &str, prop: &str, v: Value) {
    if let Some(c) = win.root.find_mut(name) {
        c.props.set(prop, v);
    }
}

impl MsgBoxes {
    pub fn push(&mut self, m: Message) {
        self.queue.push_back(m);
    }

    /// A box is on screen.
    pub fn open(&self) -> bool {
        !self.queue.is_empty()
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn current(&self) -> Option<&Message> {
        self.queue.front()
    }

    pub fn resize(&mut self, w: i32, h: i32) {
        self.size = (w, h);
        if let Some(win) = &mut self.win {
            win.layout(w, h);
        }
    }

    /// The window of the front message, built when it changes.
    fn window(&mut self, gui: &Gui, vfs: &Vfs) -> Option<&mut Window> {
        let m = self.queue.front()?.clone();
        if self.win.is_none() {
            let mut win = gui.window(vfs, "GAME_MSG").ok()?;
            // 0x5df660: a script box has the OK button only (no yes / no).
            set(&mut win, "but_yes", "visible", Value::Bool(false));
            set(&mut win, "but_not", "visible", Value::Bool(false));
            set(&mut win, "but_ok", "visible", Value::Bool(true));
            set(&mut win, "panel_hint", "visible", Value::Bool(false));
            set(&mut win, "win_title_text4", "caption", Value::Str(gui.loc.resolve(&m.title).to_owned()));
            set(&mut win, "win_text", "caption", Value::Str(gui.loc.resolve(&m.text).to_owned()));
            self.video = None;
            if let Some(path) = video_path(&m.picture) {
                // Silent like the menu movies here [I: the clips' sound
                // goes through the game's own player].
                if let Some(mut p) = vfs.read(&path).ok().and_then(|d| Player::open(d, PlayerOptions { looping: true, pacing: Pacing::Game, mute: false }).ok()) {
                    p.play();
                    self.video = Some((p, None));
                }
            } else if !m.picture.is_empty() {
                set(&mut win, "win_image", "texture", Value::Str(m.picture.to_ascii_uppercase()));
            }
            win.layout(self.size.0.max(1), self.size.1.max(1));
            self.win = Some(win);
        }
        self.win.as_mut()
    }

    pub fn draw(&mut self, gui: &mut Gui, vfs: &Vfs, size: (i32, i32)) -> DrawList {
        if self.size != size {
            self.resize(size.0, size.1);
        }
        let gui_ro: &Gui = gui;
        let Some(win) = self.window(gui_ro, vfs) else { return DrawList::default() };
        let win = win.clone();
        let mut list = gui.draw(vfs, &win, size);
        if self.video.as_ref().is_some_and(|v| v.1.is_some()) {
            if let Some(c) = win.root.find("PANEL_video") {
                let r = c.client;
                let dst = [r.x as f32, r.y as f32, (r.x + r.w) as f32, (r.y + r.h) as f32];
                list.cmds.push(DrawCmd::Image { key: VIDEO_KEY.into(), dst, clip: r });
            }
        }
        list
    }

    /// The front box's clip, for its sound.
    pub fn player_mut(&mut self) -> Option<&mut Player> {
        self.video.as_mut().map(|v| &mut v.0)
    }

    /// Advance the front box's clip by `dt` seconds; the new picture to
    /// upload under [`VIDEO_KEY`] when it changed.
    pub fn advance(&mut self, dt: f64) -> Option<&Image> {
        let (p, frame) = self.video.as_mut()?;
        let u = p.update(dt);
        if u.new_picture || frame.is_none() {
            let r = p.movie().picture_rect();
            let f = p.picture()?;
            *frame = Some(Image { width: r.width, height: r.height, rgba: f.to_rgba_region(r) });
            return frame.as_ref();
        }
        None
    }

    /// A mouse event while a box is open (it takes them all). Returns the
    /// closed message when OK was pressed.
    pub fn input(&mut self, gui: &Gui, vfs: &Vfs, input: Input) -> Option<Message> {
        let win = self.window(gui, vfs)?;
        let evs = win.handle(input);
        let ok = evs.iter().any(|e| matches!(e, UiEvent::Message { action: Some(a), .. } if a == "_SysMsg_OK" || a == "_SysMsg_Yes" || a == "_SysMsg_No"));
        ok.then(|| self.close()).flatten()
    }

    /// Close the front box (OK, Enter or Escape).
    pub fn close(&mut self) -> Option<Message> {
        self.win = None;
        self.video = None;
        self.queue.pop_front()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn video_pictures_name_window_clips() {
        assert_eq!(video_path("video:11_hire_hero_05").as_deref(), Some("video/window_video/11_hire_hero_05.ogg"));
        assert_eq!(video_path("IMG_MSG_MAIN_ADVISOR"), None);
    }

    /// The tutorial's `{Video ..}` boxes play their clip in
    /// `PANEL_video` (0x5df660 -> 0x639fb0).
    #[test]
    fn install_tutorial_box_plays_its_clip() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let Ok(gui) = Gui::load(&vfs) else { return };
        let mut q = MsgBoxes::default();
        q.push(Message { title: "#11_GenericName".into(), text: "#11_D4_Message_text1".into(), picture: format!("{VIDEO_PICTURE}11_hire_hero_05"), waits: true });
        q.resize(1280, 720);
        assert!(q.window(&gui, &vfs).is_some());
        assert!(q.video.is_some(), "clip did not open");
        let img = q.advance(0.04).expect("first picture");
        assert!(img.width > 0 && img.height > 0);
        let mut gui = gui;
        let list = q.draw(&mut gui, &vfs, (1280, 720));
        assert!(list.cmds.iter().any(|c| matches!(c, DrawCmd::Image { key, .. } if key == VIDEO_KEY)), "no clip drawn");
    }

    /// Run 69 (r69b, campaign_01/11_tutorial, record_guitree.js): the two
    /// start boxes of `mission_started` (#11_GenericName with
    /// #11_D0_Message_text1 / text2 and the clips 11_start_01 / 02) as the
    /// game showed them, GAME_MSG with the title, the text in `win_text`
    /// and `PANEL_video` shown. `M2_R69B_GTREE` names the dump.
    #[test]
    fn install_tutorial_start_boxes_match_run_69() {
        let Ok(gtree) = std::env::var("M2_R69B_GTREE") else { return };
        let Some(vfs) = m2_game::install::vfs() else { return };
        let Ok(gui) = Gui::load(&vfs) else { return };
        let dumps: Vec<serde_json::Value> = std::fs::read_to_string(&gtree).unwrap().lines().filter_map(|l| serde_json::from_str(l).ok()).collect();
        fn find<'a>(n: &'a serde_json::Value, name: &str) -> Option<&'a serde_json::Value> {
            if n["name"] == name {
                return Some(n);
            }
            n["kids"].as_array().into_iter().flatten().find_map(|k| find(k, name))
        }
        for (label, text, clip) in [("tut-box1", "#11_D0_Message_text1", "11_start_01"), ("tut-box2", "#11_D0_Message_text2", "11_start_02")] {
            let dump = dumps.iter().rev().find(|d| d["label"] == label).unwrap_or_else(|| panic!("no {label} dump"));
            let msg = dump["roots"].as_array().into_iter().flatten().find(|r| r["name"] == "GAME_MSG").expect("GAME_MSG");
            let cap = |n: &str| find(msg, n).and_then(|c| c["p"]["caption"].as_str()).unwrap_or("").to_owned();
            let rec_title = cap("win_title_text4");
            let rec_text = find(msg, "win_text").and_then(|w| find(w, "label")).and_then(|c| c["p"]["caption"].as_str()).unwrap_or("").to_owned();
            assert_eq!(find(msg, "PANEL_video").map(|v| v["p"]["visible"].as_i64()), Some(Some(1)), "{label}");
            let mut q = MsgBoxes::default();
            q.push(Message { title: "#11_GenericName".into(), text: text.into(), picture: format!("{VIDEO_PICTURE}{clip}"), waits: true });
            q.resize(1280, 720);
            let win = q.window(&gui, &vfs).expect("GAME_MSG");
            assert_eq!(win.root.find("win_title_text4").unwrap().props.str("caption"), rec_title, "{label} title");
            assert_eq!(win.root.find("win_text").unwrap().props.str("caption"), rec_text, "{label} text");
            assert!(win.root.find("PANEL_video").is_some());
            assert!(q.video.is_some(), "{label}: {clip} did not open");
        }
    }

    #[test]
    fn boxes_close_oldest_first() {
        let mut q = MsgBoxes::default();
        for t in ["a", "b"] {
            q.push(Message { title: String::new(), text: t.into(), picture: String::new(), waits: true });
        }
        assert!(q.open());
        assert_eq!(q.close().unwrap().text, "a");
        assert_eq!(q.current().unwrap().text, "b");
        q.close();
        assert!(!q.open());
    }
}
