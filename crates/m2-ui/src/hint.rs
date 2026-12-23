//! Hints: the small `HINT` window over a component that carries a `hint`
//! (GUI::HintWindow, `.\SystemLevel\Windows\HintWindow.cpp`), and the
//! `tag` strings the game's hint panel reads (`Game::Ui::HintPanel`).
//! See docs/hud.md.

use crate::gui::Window;
use crate::widget::{Component, Rect};

/// Margin the hint window keeps from the screen edges (0x7edbe0).
pub const HINT_MARGIN: i32 = 10;

impl Window {
    /// The hint of the component under a point: the deepest component on
    /// the hit path whose `show_hint` is set and whose `hint` (its
    /// `inactive_hint` while inactive [I]) is not empty, with that
    /// component's client rectangle. Properties `show_hint`, `hint` and
    /// `inactive_hint` are the generic component properties the HintWindow
    /// reads.
    pub fn hint_at(&self, x: i32, y: i32) -> Option<(String, Rect)> {
        let path = self.hit(x, y)?;
        let mut chain: Vec<&Component> = vec![&self.root];
        let mut c = &self.root;
        for &i in &path {
            c = c.children.get(i)?;
            chain.push(c);
        }
        chain.into_iter().rev().find_map(|c| {
            if !c.props.bool("show_hint") {
                return None;
            }
            let h = if c.active() { c.props.str("hint") } else { c.props.str("inactive_hint") };
            let h = if h.trim().is_empty() { c.props.str("hint") } else { h };
            (!h.trim().is_empty()).then(|| (h, c.client))
        })
    }
}

/// Where the hint window of size `size` goes next to rectangle `r`
/// (0x7edbe0): right of `r` (`r.x + r.w - 1`) when `r`'s centre is in the
/// left half of the screen, else left of it (`r.x - width`); below
/// (`r.y + r.h - 1`) in the top half, else above (`r.y - height`); then
/// kept `HINT_MARGIN` pixels inside the screen. [R] for the four
/// positions and the clamp; the half-screen test is [I] (the constructor
/// stores 0.5 twice).
pub fn place_hint(r: Rect, size: (i32, i32), screen: (i32, i32)) -> (i32, i32) {
    let (w, h) = size;
    let cx = r.x * 2 + r.w;
    let cy = r.y * 2 + r.h;
    let mut x = if cx < screen.0 { r.x + r.w - 1 } else { r.x - w };
    let mut y = if cy < screen.1 { r.y + r.h - 1 } else { r.y - h };
    x = x.min(screen.0 - HINT_MARGIN - w).max(HINT_MARGIN);
    y = y.min(screen.1 - HINT_MARGIN - h).max(HINT_MARGIN);
    (x, y)
}

/// The fields of a hint tag: `name{#Strength_name}about{#Strength_desc}`
/// (parsed at 0x5c4ad0: `name`, `hotkey`, `about`, `extra`, `state`).
/// Braces nest; text between fields is ignored.
pub fn parse_tag(tag: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let b = tag.as_bytes();
    let mut i = 0;
    let mut key_start = 0;
    while i < b.len() {
        if b[i] == b'{' {
            let key = tag[key_start..i].trim().to_ascii_lowercase();
            let mut depth = 1;
            let start = i + 1;
            let mut j = start;
            while j < b.len() && depth > 0 {
                match b[j] {
                    b'{' => depth += 1,
                    b'}' => depth -= 1,
                    _ => {}
                }
                j += 1;
            }
            let end = if depth == 0 { j - 1 } else { j };
            let key = key.rsplit(|c: char| c.is_whitespace()).next().unwrap_or("").to_owned();
            out.push((key, tag[start..end].to_owned()));
            i = j;
            key_start = j;
            continue;
        }
        i += 1;
    }
    out
}

/// One field of a parsed tag.
pub fn tag_field<'a>(fields: &'a [(String, String)], key: &str) -> Option<&'a str> {
    fields.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_split_into_fields() {
        let f = parse_tag("name{#Strength_name}about{#Strength_desc}");
        assert_eq!(f, vec![("name".into(), "#Strength_name".into()), ("about".into(), "#Strength_desc".into())]);
        let f = parse_tag("name{a {b}} about{x}");
        assert_eq!(tag_field(&f, "name"), Some("a {b}"));
        assert_eq!(tag_field(&f, "about"), Some("x"));
        assert!(parse_tag("12").is_empty());
    }

    #[test]
    fn hint_goes_beside_the_component_and_stays_on_screen() {
        let screen = (1024, 768);
        // Top left: to the right and below.
        assert_eq!(place_hint(Rect { x: 100, y: 100, w: 48, h: 48 }, (150, 23), screen), (147, 147));
        // Bottom right: to the left and above.
        assert_eq!(place_hint(Rect { x: 900, y: 700, w: 48, h: 48 }, (150, 23), screen), (750, 677));
        // Clamped 10 pixels inside.
        assert_eq!(place_hint(Rect { x: 0, y: 0, w: 4, h: 4 }, (150, 23), screen), (10, 10));
    }
}
