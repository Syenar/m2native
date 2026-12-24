//! The `Edit` control's text rules (GUI::Edit, vftable 0x8cfe44: properties
//! 0x7ccb90, keys 0x7cf0f0, shown text 0x7ce270) [O exe decompile-all].
//!
//! The keys are DirectInput codes. Enter (0x1c) and Escape (0x01) give up
//! the focus (0x793a40(-1)); Tab (0x0f) does nothing. Home (0xc7) puts the
//! cursor (+0x178) at 0, End (0xcf) at the end, Left (0xcb) and Right
//! (0xcd) step it, Backspace (0x0e) deletes before it and Delete (0xd3) at
//! it. A typed character, or the clipboard on Ctrl+V / Shift+Insert, goes
//! in at the cursor only when the text's length plus the new text's is at
//! most `max_text_length` (default 32000); nothing is cut to fit. The text
//! is written to the `text` property after each key. `UPPER_CASE` and
//! `lower_case` change only the shown text (0x7ce270), not `text`.
//!
//! The clipboard is read only (Ctrl+V, Shift+Insert: `CF_TEXT` through
//! OpenClipboard / GetClipboardData); there is no copy or cut. A typed or
//! pasted text loses its characters below 0x20 and its `#` (the predicate
//! 0x7ccb00 given to remove_if) before it goes in.
//!
//! A text wider than the box scrolls sideways: the box shows the text from
//! a first character (+0x18e4) as far as it fits (+0x18c8, 0x7cded0), or
//! all of it from 0 when its width is less than the box's (0x7cdda0).
//! Home shows from 0; End shows the longest tail that fits (0x7ce0a0);
//! Left, Backspace and Delete bring the first character back to a cursor
//! before it, Backspace one more when the cursor reaches it; Right and an
//! insertion move it to cursor − shown length once the cursor passes the
//! shown part (0x7ccae0, which adds one when that is where it already
//! was) [O].

use crate::widget::{Component, Value};

/// `max_text_length` (0x7ccb90 default 32000).
pub fn max_text_length(c: &Component) -> usize {
    match c.props.get("max_text_length") {
        Some(v) => v.as_int().max(0) as usize,
        None => 32000,
    }
}

/// The text as the box shows it (0x7ce270): `UPPER_CASE` first, then
/// `lower_case`. A `password_mode` box skips both and shows a `*` for
/// each character: its draw (0x7cd2f0) passes the flag to the text draw
/// 0x7e2210, which then takes glyph `*` for every character, and the
/// widths (0x7e1ae0) count n × (advance of `*` + kerning) [O].
pub fn shown(c: &Component, text: &str) -> String {
    if c.props.bool("password_mode") {
        "*".repeat(text.chars().count())
    } else if c.props.bool("UPPER_CASE") {
        text.to_uppercase()
    } else if c.props.bool("lower_case") {
        text.to_lowercase()
    } else {
        text.to_owned()
    }
}

/// A key for an edit box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditKey {
    Char(char),
    Backspace,
    Delete,
    Left,
    Right,
    Home,
    End,
}

/// The cursor keys as characters, so a typed string can carry them
/// (private-use code points; Backspace is `\u{8}`).
pub const KEY_LEFT: char = '\u{F702}';
pub const KEY_RIGHT: char = '\u{F703}';
pub const KEY_HOME: char = '\u{F729}';
pub const KEY_END: char = '\u{F72B}';
pub const KEY_DELETE: char = '\u{F728}';
/// Leads a typed string that is the clipboard's text, for
/// [`EditLine::type_paste`].
pub const KEY_PASTE: char = '\u{F7FF}';

impl EditKey {
    pub fn from_char(c: char) -> EditKey {
        match c {
            '\u{8}' => EditKey::Backspace,
            KEY_LEFT => EditKey::Left,
            KEY_RIGHT => EditKey::Right,
            KEY_HOME => EditKey::Home,
            KEY_END => EditKey::End,
            KEY_DELETE => EditKey::Delete,
            c => EditKey::Char(c),
        }
    }
}

/// The characters a typed or pasted text keeps (0x7ccb00 drops
/// those below 0x20 and `#`).
pub fn keeps(c: char) -> bool {
    c >= ' ' && c != '#'
}

/// An edit box's text, cursor (in characters, +0x18e8), select-all
/// state (+0x190c) and sideways scroll: the first shown character
/// (+0x18e4) and how many are shown (+0x18c8's length).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EditLine {
    pub text: String,
    pub cursor: usize,
    pub select_all: bool,
    pub offset: usize,
    pub shown_len: usize,
    /// End was pressed: the next [`EditLine::fit`] shows the tail.
    end: bool,
    /// [`EditLine::fit`] has run since the text was set: until then all
    /// of it is shown and nothing scrolls.
    fitted: bool,
}

impl EditLine {
    pub fn new(text: impl Into<String>) -> EditLine {
        let text = text.into();
        let cursor = text.chars().count();
        EditLine { text, cursor, select_all: false, offset: 0, shown_len: cursor, end: false, fitted: false }
    }

    /// The box gets the focus (vt+0x40 = 0x7cdcc0): all of a non-empty
    /// text is selected.
    pub fn focus(&mut self) {
        self.select_all = !self.text.is_empty();
    }

    /// The box loses the focus (vt+0x44 = 0x7ccad0).
    pub fn blur(&mut self) {
        self.select_all = false;
    }

    pub fn clear(&mut self) {
        *self = EditLine::default();
    }

    fn byte(&self, i: usize) -> usize {
        self.text.char_indices().nth(i).map_or(self.text.len(), |(b, _)| b)
    }

    /// 0x7ccae0: a new first character; one further when it is already
    /// there.
    fn set_offset(&mut self, v: usize) {
        self.offset = if self.offset == v { v + 1 } else { v };
    }

    /// After the cursor moved right: keep it in the shown part.
    fn follow(&mut self) {
        if self.fitted && self.shown_len + self.offset <= self.cursor {
            self.set_offset(self.cursor - self.shown_len);
        }
    }

    /// Insert `s` at the cursor (a typed character or the clipboard):
    /// only when it fits `max` whole.
    fn insert(&mut self, s: &str, max: usize) -> bool {
        let s: String = s.chars().filter(|c| keeps(*c)).collect();
        let n = s.chars().count();
        let len = self.text.chars().count();
        if n == 0 || len + n > max {
            return false;
        }
        let b = self.byte(self.cursor);
        self.text.insert_str(b, &s);
        self.cursor += n;
        self.follow();
        true
    }

    /// Ctrl+V / Shift+Insert with the clipboard's text: as a typed
    /// character, a selected text is emptied first.
    pub fn paste(&mut self, s: &str, max: usize) -> bool {
        let mut changed = false;
        if self.select_all {
            if !s.chars().any(keeps) {
                return false;
            }
            self.clear();
            changed = true;
        }
        let len = self.text.chars().count();
        self.cursor = self.cursor.min(len);
        self.insert(s, max) || changed
    }

    /// Lay the text out in the box (0x7cded0 / 0x7ce0a0): `width` measures
    /// a string, `w` is the box's width.
    pub fn fit(&mut self, width: &dyn Fn(&str) -> f32, w: f32) {
        let chars: Vec<char> = self.text.chars().collect();
        let len = chars.len();
        let s = |a: usize, b: usize| chars[a..b].iter().collect::<String>();
        let end = std::mem::take(&mut self.end);
        self.fitted = true;
        if width(&self.text) < w {
            self.offset = 0;
            self.shown_len = len;
            return;
        }
        if end {
            let mut u = len;
            while u > 1 && width(&s(u - 1, len)) <= w {
                u -= 1;
            }
            self.offset = u;
            self.shown_len = len - u;
            return;
        }
        self.offset = self.offset.min(len);
        let mut n = 0;
        while self.offset + n < len && width(&s(self.offset, self.offset + n + 1)) <= w {
            n += 1;
        }
        self.shown_len = n;
    }

    /// One key (0x7cf0f0). True when the text changed. With all selected,
    /// a cursor key drops the selection (Left as Home, Right as End) and
    /// Backspace, Delete or a typed character first empties the text.
    pub fn key(&mut self, mut k: EditKey, max: usize) -> bool {
        let mut changed = false;
        if self.select_all {
            match k {
                EditKey::Home | EditKey::End => self.select_all = false,
                EditKey::Left => (self.select_all, k) = (false, EditKey::Home),
                EditKey::Right => (self.select_all, k) = (false, EditKey::End),
                EditKey::Backspace | EditKey::Delete => {
                    self.clear();
                    return true;
                }
                EditKey::Char(c) if keeps(c) => {
                    self.clear();
                    changed = true;
                }
                EditKey::Char(_) => {}
            }
        }
        let len = self.text.chars().count();
        self.cursor = self.cursor.min(len);
        match k {
            EditKey::Home => {
                self.cursor = 0;
                self.offset = 0;
            }
            EditKey::End => {
                self.cursor = len;
                self.end = true;
            }
            EditKey::Left if self.cursor > 0 => {
                self.cursor -= 1;
                self.offset = self.offset.min(self.cursor);
            }
            EditKey::Right if self.cursor < len => {
                self.cursor += 1;
                self.follow();
            }
            EditKey::Backspace if self.cursor > 0 => {
                let b = self.byte(self.cursor - 1);
                self.text.remove(b);
                self.cursor -= 1;
                if self.cursor < self.offset {
                    self.offset = self.cursor;
                } else if self.cursor == self.offset && self.offset > 0 {
                    self.offset -= 1;
                }
                return true;
            }
            EditKey::Delete if self.cursor < len => {
                let b = self.byte(self.cursor);
                self.text.remove(b);
                self.offset = self.offset.min(self.cursor);
                return true;
            }
            EditKey::Char(c) => {
                let mut buf = [0u8; 4];
                return self.insert(c.encode_utf8(&mut buf), max) || changed;
            }
            _ => {}
        }
        changed
    }

    /// A typed string from the window: a paste when it starts with
    /// [`KEY_PASTE`] (true), else nothing (false) and the caller types it
    /// a character at a time.
    pub fn type_paste(&mut self, s: &str, max: usize) -> bool {
        match s.strip_prefix(KEY_PASTE) {
            Some(p) => {
                self.paste(p, max);
                true
            }
            None => false,
        }
    }

    /// A typed string: [`EditKey::from_char`] for each character.
    pub fn type_str(&mut self, s: &str, max: usize) -> bool {
        if let Some(p) = s.strip_prefix(KEY_PASTE) {
            return self.paste(p, max);
        }
        let mut changed = false;
        for c in s.chars() {
            changed |= self.key(EditKey::from_char(c), max);
        }
        changed
    }

    /// The shown part of the text (+0x18c8), from the last
    /// [`EditLine::fit`].
    pub fn visible(&self) -> String {
        if !self.fitted {
            return self.text.clone();
        }
        self.text.chars().skip(self.offset).take(self.shown_len).collect()
    }

    /// Put the text and, when `focused`, the cursor and selection on the
    /// box for drawing (`text`, `caption` = the shown part, and the port's
    /// own `caret` (-1: none, else counted from the shown part's start)
    /// and `select_all`).
    pub fn show(&self, c: &mut Component, focused: bool) {
        c.props.set("text", Value::Str(self.text.clone()));
        c.props.set("caption", Value::Str(shown(c, &self.visible())));
        let caret = if self.fitted { self.cursor.saturating_sub(self.offset).min(self.shown_len) } else { self.cursor };
        c.props.set("caret", Value::Int(if focused { caret as i32 } else { -1 }));
        c.props.set("select_all", Value::Bool(focused && self.select_all));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_follow_0x7cf0f0() {
        let mut e = EditLine::new("abc");
        assert!(e.key(EditKey::Char('d'), 4));
        assert!(!e.key(EditKey::Char('e'), 4), "no room: nothing is cut to fit");
        assert_eq!(e.text, "abcd");
        e.key(EditKey::Home, 4);
        assert!(!e.key(EditKey::Backspace, 4), "nothing before the cursor");
        assert!(e.key(EditKey::Delete, 4));
        assert_eq!((e.text.as_str(), e.cursor), ("bcd", 0));
        e.key(EditKey::Right, 4);
        e.key(EditKey::Char('X'), 4);
        assert_eq!((e.text.as_str(), e.cursor), ("bXcd", 2));
        e.key(EditKey::End, 4);
        assert!(e.key(EditKey::Backspace, 4));
        assert_eq!(e.text, "bXc");
        e.key(EditKey::Left, 4);
        e.key(EditKey::Left, 4);
        e.key(EditKey::Left, 4);
        e.key(EditKey::Left, 4);
        assert_eq!(e.cursor, 0);
        assert!(!e.key(EditKey::Char('\t'), 4), "Tab does nothing");
    }

    #[test]
    fn focus_selects_all_until_a_key() {
        let mut e = EditLine::new("abc");
        e.focus();
        assert!(e.select_all);
        e.key(EditKey::Left, 9);
        assert_eq!((e.select_all, e.cursor), (false, 0), "Left goes Home");
        e.focus();
        assert!(e.key(EditKey::Char('x'), 9));
        assert_eq!((e.text.as_str(), e.cursor), ("x", 1), "a key replaces it all");
        e.focus();
        assert!(e.key(EditKey::Delete, 9));
        assert_eq!(e.text, "");
        e.focus();
        assert!(!e.select_all, "nothing to select");
        assert_eq!(EditKey::from_char(KEY_END), EditKey::End);
    }

    /// Each character 10 wide, a box 35 wide: three characters show.
    fn fit(e: &mut EditLine) {
        e.fit(&|s: &str| 10.0 * s.chars().count() as f32, 35.0);
    }

    #[test]
    fn a_long_text_scrolls_sideways() {
        let mut e = EditLine::default();
        fit(&mut e);
        for c in "abcdef".chars() {
            e.key(EditKey::Char(c), 99);
            fit(&mut e);
        }
        assert_eq!((e.offset, e.visible().as_str(), e.cursor), (3, "def", 6));
        e.key(EditKey::Home, 99);
        fit(&mut e);
        assert_eq!((e.offset, e.visible().as_str()), (0, "abc"));
        for _ in 0..3 {
            e.key(EditKey::Right, 99);
            fit(&mut e);
        }
        // 0x7ccae0: the cursor at offset + shown moves the start by one.
        assert_eq!((e.offset, e.visible().as_str()), (1, "bcd"));
        e.key(EditKey::Left, 99);
        e.key(EditKey::Left, 99);
        e.key(EditKey::Left, 99);
        fit(&mut e);
        assert_eq!((e.offset, e.cursor), (0, 0));
        e.key(EditKey::End, 99);
        fit(&mut e);
        assert_eq!((e.offset, e.visible().as_str()), (3, "def"), "End shows the tail");
        e.key(EditKey::Backspace, 99);
        fit(&mut e);
        assert_eq!((e.text.as_str(), e.offset), ("abcde", 3));
        e.key(EditKey::Backspace, 99);
        fit(&mut e);
        // Two characters fit whole: back to the start.
        e.key(EditKey::Backspace, 99);
        fit(&mut e);
        assert_eq!((e.text.as_str(), e.offset, e.visible().as_str()), ("abc", 0, "abc"));
        e.key(EditKey::Backspace, 99);
        fit(&mut e);
        assert_eq!((e.offset, e.visible().as_str()), (0, "ab"));
    }

    #[test]
    fn a_paste_goes_in_whole_without_controls_or_hashes() {
        let mut e = EditLine::new("ab");
        assert!(e.paste("x#y\r\nz", 9));
        assert_eq!((e.text.as_str(), e.cursor), ("abxyz", 5));
        assert!(!e.paste("12345", 9), "nothing is cut to fit");
        assert!(!e.key(EditKey::Char('#'), 9));
        e.focus();
        assert!(e.type_str(&format!("{KEY_PASTE}new"), 9));
        assert_eq!(e.text, "new", "a selected text is replaced");
    }

    #[test]
    fn limits_and_case_come_from_the_layout() {
        let mut c = Component::new("Edit");
        assert_eq!(max_text_length(&c), 32000);
        c.props.set("max_text_length", Value::Int(16));
        assert_eq!(max_text_length(&c), 16);
        c.props.set("UPPER_CASE", Value::Bool(true));
        assert_eq!(shown(&c, "Abc"), "ABC");
        c.props.set("password_mode", Value::Bool(true));
        assert_eq!(shown(&c, "Abc"), "***");
        let mut e = EditLine::new("ab");
        assert!(e.type_str("c", 3));
        assert!(!e.type_str("d", 3));
        assert!(e.type_str("\u{8}", 3));
        assert_eq!(e.text, "ab");
    }
}
