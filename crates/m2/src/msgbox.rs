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

use m2_ui::{DrawList, Gui, Input, UiEvent, Value, Window};
use m2_vfs::Vfs;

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
}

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
            if !m.picture.is_empty() {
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
        gui.draw(vfs, &win, size)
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
        self.queue.pop_front()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
