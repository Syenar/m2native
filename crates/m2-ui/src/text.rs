//! Text: alignment names, the tagged text of localized strings and line
//! layout.
//!
//! Localized strings use two tags: `<font face="..." color="...">` and
//! `<block align="TAL_*" indent="n" bottommargin="n">` (a paragraph). Those
//! are the only tags in the English `locdata.md`.

use std::collections::HashMap;

use crate::gui::Font;
use crate::skin::Skin;
use crate::xml;

/// `s_text_align` values (`TAL_*`, numbered 0..7 by the name table at
/// 0x7c5010).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Align {
    #[default]
    Left,
    Right,
    Center,
    /// Justified; laid out as left-aligned here.
    Width,
    Top,
    Bottom,
    VCenter,
    VhCenter,
}

impl Align {
    pub fn parse(s: &str) -> Align {
        match s.trim().to_ascii_uppercase().as_str() {
            "TAL_RIGHT" => Align::Right,
            "TAL_CENTER" => Align::Center,
            "TAL_WIDTH" => Align::Width,
            "TAL_TOP" => Align::Top,
            "TAL_BOTTOM" => Align::Bottom,
            "TAL_VCENTER" => Align::VCenter,
            "TAL_VHCENTER" => Align::VhCenter,
            _ => Align::Left,
        }
    }

    pub fn vcenter(&self) -> bool {
        matches!(self, Align::VCenter | Align::VhCenter)
    }
}

/// Text settings of a component.
#[derive(Debug, Clone, Default)]
pub struct Options {
    pub align: Align,
    pub dx: i32,
    pub dy: i32,
    pub kerning: i32,
    pub spacing: i32,
    pub wrap: bool,
    pub underline: bool,
    /// `formatted_mode`: the tagged-text engine lays it out, with the
    /// `interface/enguine/common/taggedtext.xml` Defaults (read at
    /// 0x7d7030): `TAL_WIDTH` blocks, and lines as tall as their tallest
    /// glyph (the real quest log's 22 px lines of 17-22 px glyphs).
    pub formatted: bool,
}

/// A piece of text in one font and colour.
#[derive(Debug, Clone, PartialEq)]
pub struct Run {
    pub text: String,
    pub font: String,
    pub color: u32,
    /// Set inside a `<font>` tag: its own `kerning` attribute, -1 without
    /// one (the tag parser 0x7da1a0 keeps a per-run kerning at style+0x38;
    /// the real game draws `<font face=..>` quest titles 1 px tighter a
    /// glyph than the label's kerning 0, docs/visual-compare.md). None:
    /// the component's kerning.
    pub kerning: Option<i32>,
}

impl Run {
    /// The kerning this run is drawn with in a component of `kerning`.
    pub fn kerning(&self, kerning: i32) -> i32 {
        self.kerning.unwrap_or(kerning)
    }
}

/// One laid-out line.
#[derive(Debug, Clone, Default)]
pub struct Line {
    pub runs: Vec<Run>,
    /// Alignment from an enclosing `<block>`.
    pub align: Option<Align>,
    pub indent: f32,
    /// Extra space after the line (a block's bottom margin).
    pub after: f32,
    /// The line ended because the next word did not fit (TAL_WIDTH
    /// justifies only such lines).
    pub wrapped: bool,
}

/// Split tagged text into runs. Text without `<` is one run.
pub fn parse_tagged(s: &str, font: &str, color: u32, skin: &Skin) -> Vec<Piece> {
    let mut out = Vec::new();
    let mut stack: Vec<(String, u32, &'static str, Option<i32>)> = vec![(font.to_owned(), color, "", None)];
    let mut block: Vec<(Option<Align>, f32, f32)> = Vec::new();
    let mut rest = s;
    while !rest.is_empty() {
        let Some(lt) = rest.find('<') else {
            push_text(&mut out, rest, &stack);
            break;
        };
        push_text(&mut out, &rest[..lt], &stack);
        let tail = &rest[lt..];
        let Some(gt) = tail.find('>') else {
            push_text(&mut out, tail, &stack);
            break;
        };
        let tag = &tail[..=gt];
        rest = &tail[gt + 1..];
        let closing = tag[1..].trim_start().starts_with('/');
        let el = if closing { None } else { xml::parse_fragment(tag).into_iter().find(|e| !e.name.is_empty()) };
        let name = if closing { tag[1..].trim_start()[1..].trim_end_matches('>').trim().to_ascii_lowercase() } else { el.as_ref().map(|e| e.name.to_ascii_lowercase()).unwrap_or_default() };
        match (name.as_str(), closing) {
            ("font", false) => {
                let e = el.unwrap();
                let top = stack.last().unwrap().clone();
                let f = e.attr("face").map(str::to_owned).unwrap_or(top.0);
                let c = e.attr("color").and_then(|c| skin.color(c)).unwrap_or(top.1);
                let k = e.attr("kerning").and_then(|v| v.trim().parse().ok()).unwrap_or(-1);
                stack.push((f, c, "font", Some(k)));
            }
            ("font", true) => {
                if stack.len() > 1 {
                    stack.pop();
                }
            }
            ("block", false) => {
                let e = el.unwrap();
                let a = e.attr("align").map(Align::parse);
                let indent = e.attr("indent").and_then(|v| v.trim().parse().ok()).unwrap_or(0.0);
                let after = e.attr("bottommargin").and_then(|v| v.trim().parse().ok()).unwrap_or(0.0);
                out.push(Piece::Break { align: a, indent, after: 0.0 });
                block.push((a, indent, after));
            }
            ("block", true) => {
                let (_, _, after) = block.pop().unwrap_or((None, 0.0, 0.0));
                out.push(Piece::Break { align: block.last().and_then(|b| b.0), indent: 0.0, after });
            }
            ("br", _) => out.push(Piece::Break { align: block.last().and_then(|b| b.0), indent: 0.0, after: 0.0 }),
            // A tag named after a skin colour (`<green>+50</green>`, which
            // the selection panel writes, 0x5d7c30) colours its text [I: the
            // tag handling seen, 0x7da1a0, reads `font` and `block`; the
            // real panel shows the +50 green [R]].
            (n, false) if !n.is_empty() && skin.colors.contains_key(&n.to_ascii_uppercase()) => {
                let top = stack.last().unwrap().clone();
                let c = skin.color(n).unwrap_or(top.1);
                stack.push((top.0, c, "color", top.3));
            }
            (n, true) if !n.is_empty() && skin.colors.contains_key(&n.to_ascii_uppercase()) => {
                if stack.len() > 1 && stack.last().is_some_and(|t| t.2 == "color") {
                    stack.pop();
                }
            }
            _ => {} // unknown tags are dropped
        }
    }
    out
}

/// Runs and paragraph breaks of tagged text.
#[derive(Debug, Clone, PartialEq)]
pub enum Piece {
    Run(Run),
    Break { align: Option<Align>, indent: f32, after: f32 },
}

fn push_text(out: &mut Vec<Piece>, t: &str, stack: &[(String, u32, &'static str, Option<i32>)]) {
    if t.is_empty() {
        return;
    }
    let t = xml::unescape(t);
    let (f, c, _, k) = stack.last().unwrap();
    for (i, part) in t.split('\n').enumerate() {
        if i > 0 {
            out.push(Piece::Break { align: None, indent: 0.0, after: 0.0 });
        }
        let part = part.trim_end_matches('\r');
        if !part.is_empty() {
            out.push(Piece::Run(Run { text: part.to_owned(), font: f.clone(), color: *c, kerning: *k }));
        }
    }
}

fn font<'a>(fonts: &'a HashMap<String, Font>, name: &str) -> Option<&'a Font> {
    fonts.get(&name.to_ascii_uppercase())
}

/// Width of a line in pixels.
pub fn line_width(l: &Line, fonts: &HashMap<String, Font>, kerning: i32) -> f32 {
    l.runs.iter().map(|r| font(fonts, &r.font).map_or(0.0, |f| r.text.chars().map(|c| f.advance(c, r.kerning(kerning))).sum())).sum::<f32>() + l.indent
}

/// Break pieces into lines; with `wrap`, also at spaces to fit `width`.
pub fn layout(pieces: &[Piece], fonts: &HashMap<String, Font>, o: &Options, width: f32) -> Vec<Line> {
    let mut lines = vec![Line::default()];
    let mut cur_align: Option<Align> = None;
    for p in pieces {
        match p {
            Piece::Break { align, indent, after } => {
                let last = lines.last_mut().unwrap();
                last.after += after;
                if !last.runs.is_empty() || *after > 0.0 {
                    lines.push(Line { align: *align, indent: *indent, ..Default::default() });
                } else {
                    last.align = *align;
                    last.indent = *indent;
                }
                cur_align = *align;
            }
            Piece::Run(r) => {
                if !o.wrap {
                    lines.last_mut().unwrap().runs.push(r.clone());
                    continue;
                }
                let f = font(fonts, &r.font);
                let adv = |s: &str| f.map_or(0.0, |f| s.chars().map(|c| f.advance(c, r.kerning(o.kerning))).sum::<f32>());
                for word in split_keep_spaces(&r.text) {
                    let used = line_width(lines.last().unwrap(), fonts, o.kerning);
                    if used > 0.0 && used + adv(word.trim_end()) > width && !lines.last().unwrap().runs.is_empty() {
                        lines.last_mut().unwrap().wrapped = true;
                        lines.push(Line { align: cur_align, ..Default::default() });
                        if word.trim().is_empty() {
                            continue;
                        }
                    }
                    let last = lines.last_mut().unwrap();
                    match last.runs.last_mut() {
                        Some(lr) if lr.font == r.font && lr.color == r.color && lr.kerning == r.kerning => lr.text.push_str(word),
                        _ => last.runs.push(Run { text: word.to_owned(), font: r.font.clone(), color: r.color, kerning: r.kerning }),
                    }
                }
            }
        }
    }
    while lines.len() > 1 && lines.last().is_some_and(|l| l.runs.is_empty() && l.after == 0.0) {
        lines.pop();
    }
    lines
}

/// Words with their trailing spaces.
fn split_keep_spaces(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b' ' {
            while i < b.len() && b[i] == b' ' {
                i += 1;
            }
            out.push(&s[start..i]);
            start = i;
        } else {
            i += 1;
        }
    }
    if start < s.len() {
        out.push(&s[start..]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colour_name_tags() {
        let mut skin = Skin::default();
        skin.colors.insert("GREEN".into(), 0xFF00_FF00);
        let runs: Vec<(String, u32)> = parse_tagged("6900<green>+50</green>!", "f", 0xFFFF_FFFF, &skin)
            .into_iter()
            .filter_map(|p| match p {
                Piece::Run(r) => Some((r.text, r.color)),
                _ => None,
            })
            .collect();
        assert_eq!(runs, [("6900".to_owned(), 0xFFFF_FFFF), ("+50".to_owned(), 0xFF00_FF00), ("!".to_owned(), 0xFFFF_FFFF)]);
    }

    #[test]
    fn splits_words() {
        assert_eq!(split_keep_spaces("a bc  d"), vec!["a ", "bc  ", "d"]);
    }

    #[test]
    fn align_names() {
        assert_eq!(Align::parse("TAL_CENTER"), Align::Center);
        assert_eq!(Align::parse(" tal_right"), Align::Right);
        assert_eq!(Align::parse(""), Align::Left);
    }
}
