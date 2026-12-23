//! Editing a layer's SDL text in place.
//!
//! A save written by the port starts from a template layer (the original
//! save it was loaded from, or the map folder's `map` and `.mi`) and
//! changes only what the world changed: the rest of the text stays byte
//! for byte as the game wrote it (hex ids, float spelling, the order of
//! blocks), so nothing the port does not model is lost or re-spelled.
//!
//! [`Tree`] finds the byte span of every `{...}` node of a text; edits are
//! collected and applied back to front.

/// A node of the text: its head and where it is.
#[derive(Debug, Clone)]
pub struct Span {
    /// The head without quotes (`entity`, `"fsm"` -> `fsm`).
    pub head: String,
    /// The byte range of the whole node, `{` to `}` inclusive.
    pub start: usize,
    pub end: usize,
    /// The values after the head up to the first child or the end, as text
    /// tokens (quotes removed).
    pub values: Vec<String>,
    pub children: Vec<Span>,
}

impl Span {
    pub fn child(&self, head: &str) -> Option<&Span> {
        self.children.iter().find(|c| c.head.eq_ignore_ascii_case(head))
    }
    pub fn path(&self, heads: &[&str]) -> Option<&Span> {
        let mut s = self;
        for h in heads {
            s = s.child(h)?;
        }
        Some(s)
    }
    /// The first value as an integer (hex `0x..` or decimal).
    pub fn int(&self, i: usize) -> Option<i64> {
        parse_int(self.values.get(i)?)
    }
}

pub fn parse_int(t: &str) -> Option<i64> {
    let t = t.trim();
    if let Some(h) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
        i64::from_str_radix(h, 16).ok()
    } else if let Some(h) = t.strip_prefix("-0x") {
        i64::from_str_radix(h, 16).ok().map(|v| -v)
    } else {
        t.parse().ok()
    }
}

/// The top-level nodes of a text.
pub struct Tree {
    pub nodes: Vec<Span>,
}

impl Tree {
    pub fn parse(text: &[u8]) -> Tree {
        let mut i = 0;
        let mut nodes = Vec::new();
        while i < text.len() {
            match text[i] {
                b'{' => {
                    let (n, e) = node(text, i);
                    nodes.push(n);
                    i = e + 1;
                }
                b'"' => i = skip_str(text, i),
                b';' => i = skip_line(text, i),
                _ => i += 1,
            }
        }
        Tree { nodes }
    }
}

fn skip_str(t: &[u8], i: usize) -> usize {
    let mut j = i + 1;
    while j < t.len() && t[j] != b'"' {
        j += 1;
    }
    j + 1
}

fn skip_line(t: &[u8], i: usize) -> usize {
    let mut j = i;
    while j < t.len() && t[j] != b'\n' {
        j += 1;
    }
    j
}

/// A token at `i` (a quoted string or a bare word), its text and end.
fn token(t: &[u8], i: usize) -> (String, usize) {
    if t[i] == b'"' {
        let e = skip_str(t, i);
        (t[i + 1..(e - 1).max(i + 1)].iter().map(|&b| b as char).collect(), e)
    } else {
        let mut j = i;
        while j < t.len() && !matches!(t[j], b'{' | b'}' | b'"' | b' ' | b'\t' | b'\r' | b'\n') {
            j += 1;
        }
        (t[i..j].iter().map(|&b| b as char).collect(), j)
    }
}

/// The node opening at `i`; returns it and the index of its `}`.
fn node(t: &[u8], i: usize) -> (Span, usize) {
    let mut j = i + 1;
    let mut head = None;
    let mut values = Vec::new();
    let mut children = Vec::new();
    while j < t.len() {
        match t[j] {
            b'}' => break,
            b'{' => {
                let (c, e) = node(t, j);
                children.push(c);
                j = e + 1;
            }
            b' ' | b'\t' | b'\r' | b'\n' => j += 1,
            b';' => j = skip_line(t, j),
            _ => {
                let (s, e) = token(t, j);
                if head.is_none() {
                    head = Some(s);
                } else if children.is_empty() {
                    values.push(s);
                }
                j = e.max(j + 1);
            }
        }
    }
    (Span { head: head.unwrap_or_default(), start: i, end: j.min(t.len().saturating_sub(1)), values, children }, j)
}

/// Edits to a text: replacements of byte ranges, applied together.
#[derive(Default)]
pub struct Edits {
    list: Vec<(usize, usize, Vec<u8>)>,
}

impl Edits {
    /// Replace the bytes `start..=end` (a whole node) with `text`.
    pub fn replace(&mut self, s: &Span, text: impl Into<Vec<u8>>) {
        self.list.push((s.start, s.end + 1, text.into()));
    }
    /// Remove a node and the line break after it.
    pub fn remove(&mut self, s: &Span, src: &[u8]) {
        let mut e = s.end + 1;
        while e < src.len() && matches!(src[e], b'\r' | b'\n') {
            e += 1;
        }
        self.list.push((s.start, e, Vec::new()));
    }
    /// Insert `text` just before a node's closing brace.
    pub fn append_child(&mut self, s: &Span, text: impl Into<Vec<u8>>) {
        self.list.push((s.end, s.end, text.into()));
    }
    /// Insert `text` at byte `at`.
    pub fn insert(&mut self, at: usize, text: impl Into<Vec<u8>>) {
        self.list.push((at, at, text.into()));
    }
    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }
    /// The text with every edit made. Overlapping edits keep the first one
    /// made of those that start later in the text.
    pub fn apply(mut self, src: &[u8]) -> Vec<u8> {
        // Stable: inserts at one place keep the order they were made in.
        self.list.sort_by_key(|e| (e.0, e.1));
        let mut out = Vec::with_capacity(src.len());
        let mut at = 0;
        for (s, e, t) in self.list {
            if s < at {
                continue;
            }
            out.extend_from_slice(&src[at..s]);
            out.extend_from_slice(&t);
            at = e;
        }
        out.extend_from_slice(&src[at..]);
        out
    }
}

/// A float as the game's writer spells it (`%g`, six significant digits:
/// `1280.73`, `1.43051e-006`).
pub fn fmt_f(v: f64) -> String {
    if v == 0.0 || !v.is_finite() {
        return "0".into();
    }
    let exp = v.abs().log10().floor() as i32;
    if !(-5..6).contains(&exp) {
        let s = format!("{:.5e}", v);
        let (m, e) = s.split_once('e').unwrap();
        let m = trim_zeros(m);
        let e: i32 = e.parse().unwrap();
        return format!("{m}e{}{:03}", if e < 0 { '-' } else { '+' }, e.abs());
    }
    let decimals = (5 - exp).max(0) as usize;
    trim_zeros(&format!("{:.*}", decimals, v)).to_owned()
}

fn trim_zeros(s: &str) -> &str {
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.')
    } else {
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spans_and_edits() {
        let t = b"{entity \"hero\" 0x40aa\r\n\t{position 1.5 2}\r\n\t{\"level\"\r\n\t\t{currentexperience 111.707}\r\n\t}\r\n}\r\n{link 0x1ee {0x1eb \"p\"}}\r\n";
        let tree = Tree::parse(t);
        assert_eq!(tree.nodes.len(), 2);
        let e = &tree.nodes[0];
        assert_eq!((e.head.as_str(), e.values.clone()), ("entity", vec!["hero".to_string(), "0x40aa".to_string()]));
        assert_eq!(e.int(1), Some(0x40aa));
        assert_eq!(e.path(&["level", "currentexperience"]).unwrap().values, ["111.707"]);
        let mut ed = Edits::default();
        ed.replace(e.child("position").unwrap(), "{position 3 4}");
        ed.remove(&tree.nodes[1], t);
        let out = String::from_utf8(ed.apply(t)).unwrap();
        assert!(out.contains("{position 3 4}") && !out.contains("link"), "{out}");
    }

    #[test]
    fn floats_like_the_game() {
        assert_eq!(fmt_f(1280.73), "1280.73");
        assert_eq!(fmt_f(100.8), "100.8");
        assert_eq!(fmt_f(1.43051e-6), "1.43051e-006");
        assert_eq!(fmt_f(8.909090909), "8.90909");
        assert_eq!(fmt_f(19613.7), "19613.7");
        assert_eq!(fmt_f(295230.0), "295230");
        assert_eq!(fmt_f(-127.73), "-127.73");
    }
}
