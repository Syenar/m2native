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

use crate::widget::Component;

/// `max_text_length` (0x7ccb90 default 32000).
pub fn max_text_length(c: &Component) -> usize {
    match c.props.get("max_text_length") {
        Some(v) => v.as_int().max(0) as usize,
        None => 32000,
    }
}

/// The text as the box shows it (0x7ce270): `UPPER_CASE` first, then
/// `lower_case`. A `password_mode` box skips both; what it shows instead
/// (masking) was not traced [gap].
pub fn shown(c: &Component, text: &str) -> String {
    if c.props.bool("password_mode") {
        text.to_owned()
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

/// An edit box's text and cursor (in characters).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EditLine {
    pub text: String,
    pub cursor: usize,
}

impl EditLine {
    pub fn new(text: impl Into<String>) -> EditLine {
        let text = text.into();
        let cursor = text.chars().count();
        EditLine { text, cursor }
    }

    fn byte(&self, i: usize) -> usize {
        self.text.char_indices().nth(i).map_or(self.text.len(), |(b, _)| b)
    }

    /// One key (0x7cf0f0). True when the text changed.
    pub fn key(&mut self, k: EditKey, max: usize) -> bool {
        let len = self.text.chars().count();
        self.cursor = self.cursor.min(len);
        match k {
            EditKey::Home => self.cursor = 0,
            EditKey::End => self.cursor = len,
            EditKey::Left => self.cursor = self.cursor.saturating_sub(1),
            EditKey::Right => self.cursor = (self.cursor + 1).min(len),
            EditKey::Backspace if self.cursor > 0 => {
                let b = self.byte(self.cursor - 1);
                self.text.remove(b);
                self.cursor -= 1;
                return true;
            }
            EditKey::Delete if self.cursor < len => {
                let b = self.byte(self.cursor);
                self.text.remove(b);
                return true;
            }
            EditKey::Char(c) if !c.is_control() && len + 1 <= max => {
                let b = self.byte(self.cursor);
                self.text.insert(b, c);
                self.cursor += 1;
                return true;
            }
            _ => {}
        }
        false
    }
}

/// Typed text at the end of `text`, as the box takes it: backspace (`\u{8}`)
/// deletes the last character, other control characters are not the box's,
/// and a character goes in only while the text is under `max`.
pub fn type_at_end(text: &mut String, typed: char, max: usize) -> bool {
    let mut e = EditLine::new(std::mem::take(text));
    let k = if typed == '\u{8}' { EditKey::Backspace } else { EditKey::Char(typed) };
    let changed = e.key(k, max);
    *text = e.text;
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::widget::Value;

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
    fn limits_and_case_come_from_the_layout() {
        let mut c = Component::new("Edit");
        assert_eq!(max_text_length(&c), 32000);
        c.props.set("max_text_length", Value::Int(16));
        assert_eq!(max_text_length(&c), 16);
        c.props.set("UPPER_CASE", Value::Bool(true));
        assert_eq!(shown(&c, "Abc"), "ABC");
        c.props.set("password_mode", Value::Bool(true));
        assert_eq!(shown(&c, "Abc"), "Abc");
        let mut t = String::from("ab");
        assert!(type_at_end(&mut t, 'c', 3));
        assert!(!type_at_end(&mut t, 'd', 3));
        assert!(type_at_end(&mut t, '\u{8}', 3));
        assert_eq!(t, "ab");
    }
}
