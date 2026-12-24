//! The in-game chat of a multiplayer game (`panel_player_chat` in
//! GAME_WINDOW, IngameChatPanel: ctor 0x5c0b80, show 0x5c0ef0, texts
//! 0x5c0ce0, open 0x5c1320, send 0x5c10c0, add 0x5c13f0, tick 0x5c12b0,
//! network lines 0x5c1550) [O].
//!
//! Three modes (+8): 0 hidden, 1 the last line alone (`panel_message`) for
//! 10 s (+0x30 = 10.0f), 2 the history with the edit box (`panel_chat`,
//! `panel_message_fr`). 0x5c0ef0 sets `visible` true, `chat_vis` and
//! `edit_vis` for mode 2, `message_vis` for mode 1. A new line in mode 0
//! goes to mode 1 (0x5c13f0); the history keeps at most 2000 characters,
//! dropping the oldest lines up to a `|` past the 500th. Lines are
//! `<colour>name: text </>|` (a `<bot>` line without the name) and a
//! player who left `<colour>name #uiMultDisconected</>|` (0x5c1550). Send
//! (IngameChat_SendMessage, Enter in the edit box) takes the edit text,
//! clears it, says it to the game (Game::Multiplayer::ChatMessage) and
//! hides the panel; 0x61f760 toggles mode 2.

use m2_ui::{Value, Window};

/// Seconds a new line stays alone on screen (0x5c1320: 0x41200000).
pub const SHOW_SECS: f32 = 10.0;
const MAX_LEN: usize = 2000;
const CUT_FROM: usize = 500;

#[derive(Debug, Default)]
pub struct Chat {
    /// 0 hidden, 1 the last line, 2 the history with the edit box.
    pub mode: u8,
    timer: f32,
    /// The history: lines ending in `|`.
    pub history: String,
    pub last: String,
    /// The edit box.
    pub edit: m2_ui::edit::EditLine,
    /// A line typed and sent, for the network.
    pub outbox: Vec<String>,
    /// Shown at least once (the panel stays hidden in a single game).
    pub used: bool,
    dirty: bool,
    /// A line was added: the owner puts `chat_text` at its end after the
    /// next layout (0x5c13f0 → 0x795ae0).
    pub scroll_end: bool,
    /// The edit box's `max_text_length` (140 in GAME_WINDOW), read from
    /// the layout by [`Chat::fill`].
    max: Option<usize>,
}

impl Chat {
    fn set_mode(&mut self, m: u8) {
        self.mode = m;
        self.timer = SHOW_SECS;
        self.used = true;
        self.dirty = true;
    }

    /// A line from the network (0x5c1550 → 0x5c13f0).
    pub fn add(&mut self, name: &str, text: &str) {
        let line = if text.contains("<bot>") { text.replace("<bot>", "") } else { format!("{name}: {text} ") };
        self.push(line.replace('|', " "));
    }

    /// A player left (`#uiMultDisconected`).
    pub fn left(&mut self, name: &str, disconnected: &str) {
        self.push(format!("{name} {disconnected}"));
    }

    fn push(&mut self, line: String) {
        if self.mode == 0 {
            self.set_mode(1);
        }
        if self.history.len() > MAX_LEN {
            let cut = self.history.get(CUT_FROM..).and_then(|s| s.find('|')).map_or(CUT_FROM, |i| CUT_FROM + i);
            let cut = (0..=cut + 1).rev().find(|&i| self.history.is_char_boundary(i)).unwrap_or(0);
            self.history.drain(..cut.min(self.history.len()));
        }
        self.history.push_str(&line);
        self.history.push('|');
        self.last = line;
        self.dirty = true;
        self.scroll_end = true;
    }

    /// 0x61f760: the edit box opens, or closes when open.
    pub fn toggle(&mut self) {
        if self.mode == 2 {
            self.set_mode(0);
        } else {
            self.set_mode(2);
            // 0x5c1320 focuses the edit box (0x793d00), which selects
            // its text (0x7cdcc0).
            self.edit.focus();
        }
    }

    pub fn close(&mut self) {
        self.set_mode(0);
    }

    /// IngameChat_SendMessage (0x5c10c0).
    pub fn send(&mut self) {
        let text = std::mem::take(&mut self.edit).text;
        if !text.trim().is_empty() {
            self.outbox.push(text);
        }
        self.set_mode(0);
    }

    /// A key typed while the edit box is open: `\r` sends, backspace
    /// deletes. False when the chat is closed (the key is not its).
    pub fn key(&mut self, t: &str) -> bool {
        if self.mode != 2 {
            return false;
        }
        if self.edit.type_paste(t, self.max.unwrap_or(32000)) {
            self.dirty = true;
            return true;
        }
        for c in t.chars() {
            match c {
                '\r' | '\n' => self.send(),
                c => {
                    self.edit.key(m2_ui::edit::EditKey::from_char(c), self.max.unwrap_or(32000));
                }
            }
        }
        self.dirty = true;
        true
    }

    /// 0x5c12b0: the lone line goes after 10 s.
    pub fn tick(&mut self, dt: f32) {
        if self.mode == 1 {
            self.timer -= dt;
            if self.timer <= 0.0 {
                self.mode = 0;
                self.dirty = true;
            }
        }
    }

    /// Fill the panel (0x5c0ef0, 0x5c0ce0) when something changed.
    pub fn fill(&mut self, win: &mut Window, gui: &m2_ui::Gui) {
        if self.max.is_none() {
            self.max = win.root.find("new_message_text").map(m2_ui::edit::max_text_length);
        }
        if !std::mem::take(&mut self.dirty) || !self.used {
            return;
        }
        if let Some(p) = win.root.find_mut("panel_player_chat") {
            p.props.set("visible", Value::Bool(true));
        }
        win.set_var("chat_vis", Value::Bool(self.mode == 2));
        win.set_var("edit_vis", Value::Bool(self.mode == 2));
        win.set_var("message_vis", Value::Bool(self.mode == 1));
        // `|` ends a line in the game's chat text [I: shown as a break].
        let text = self.history.trim_end_matches('|').replace('|', "<br>");
        win.set_var("chat_text", Value::Str(text));
        win.set_var("message_text", Value::Str(self.last.clone()));
        // The frame and close button go with the history (not linked in
        // the layout; hidden there) [I].
        for n in ["panel_chat_frame", "chat_close"] {
            if let Some(c) = win.root.find_mut(n) {
                c.props.set("visible", Value::Bool(self.mode == 2));
            }
        }
        if let Some(e) = win.root.find_mut("new_message_text") {
            gui.fit_edit(e, &mut self.edit);
            self.edit.show(e, self.mode == 2);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chat_modes_and_history() {
        let mut c = Chat::default();
        c.add("Ann", "hello");
        assert_eq!((c.mode, c.last.as_str()), (1, "Ann: hello "));
        c.tick(9.9);
        assert_eq!(c.mode, 1);
        c.tick(0.2);
        assert_eq!(c.mode, 0, "the lone line goes after 10 s");
        c.toggle();
        assert_eq!(c.mode, 2);
        assert!(c.key("hi there\r"));
        assert_eq!((c.mode, c.outbox.as_slice()), (0, &["hi there".to_owned()][..]));
        assert!(!c.key("x"), "closed: keys are not the chat's");
        for i in 0..200 {
            c.add("Bob", &format!("line {i}"));
        }
        assert!(c.history.len() <= MAX_LEN + 40, "{}", c.history.len());
        assert!(c.history.ends_with("Bob: line 199 |"));
        c.add("x", "<bot>Bot joined");
        assert_eq!(c.last, "Bot joined");
    }
}
