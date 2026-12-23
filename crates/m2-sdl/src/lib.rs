//! Parser for Majesty 2 "SDL" text data.
//!
//! Most game data (`.def`, `.inc`, `.mi`, `.set`, `.material`, `.fx`, `.ebm`,
//! `.mover`, `.mdl`) is written as nested brace nodes:
//!
//! ```text
//! ;comment to end of line
//! {entity "s_fir_01" 0x35
//!     {position 91.18 -35.27}
//!     {"entityclasses" "tree"}
//! }
//! ```
//!
//! A node starts with `{`, then a head (a bare word or a quoted string), then
//! any mix of values and child nodes, then `}`. The file itself is a list of
//! top-level items. The game reads these through io.dll `xIo::xSdl::eReader`
//! and `eParser`; see `docs/formats/sdl.md` for what is known about them.
//!
//! Text is CP-1251. The parser works on bytes and keeps them losslessly
//! (each byte becomes the char with the same code point), so nothing is lost
//! before a later stage decodes display text.

use std::fmt;

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub enum Value {
    /// A quoted string, without the quotes.
    Str(String),
    /// A bare word that is not a number (identifiers, flags, `none`).
    Word(String),
    Int(i64),
    Float(f64),
}

impl Value {
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::Str(s) | Value::Word(s) => Some(s),
            _ => None,
        }
    }
    pub fn as_f64(&self) -> Option<f64> {
        match *self {
            Value::Int(i) => Some(i as f64),
            Value::Float(f) => Some(f),
            _ => None,
        }
    }
    pub fn as_i64(&self) -> Option<i64> {
        match *self {
            Value::Int(i) => Some(i),
            _ => None,
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub enum Item {
    Value(Value),
    Node(Node),
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub struct Node {
    /// The head word or string, e.g. `entity`, `position`, `Level`.
    pub name: String,
    /// True when the head was quoted (`{"Level" ...}`).
    pub quoted_name: bool,
    pub items: Vec<Item>,
    /// 1-based line of the opening brace.
    pub line: u32,
}

impl Node {
    pub fn values(&self) -> impl Iterator<Item = &Value> {
        self.items.iter().filter_map(|i| match i {
            Item::Value(v) => Some(v),
            _ => None,
        })
    }
    pub fn children(&self) -> impl Iterator<Item = &Node> {
        self.items.iter().filter_map(|i| match i {
            Item::Node(n) => Some(n),
            _ => None,
        })
    }
    /// First child node with this head (case-insensitive, as the game matches names).
    pub fn child(&self, name: &str) -> Option<&Node> {
        self.children().find(|n| n.name.eq_ignore_ascii_case(name))
    }
    pub fn value(&self, i: usize) -> Option<&Value> {
        self.values().nth(i)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Document {
    pub items: Vec<Item>,
    /// Recoverable problems, such as a stray closing brace.
    pub warnings: Vec<ParseError>,
}

impl Document {
    pub fn nodes(&self) -> impl Iterator<Item = &Node> {
        self.items.iter().filter_map(|i| match i {
            Item::Node(n) => Some(n),
            _ => None,
        })
    }
    pub fn node_count(&self) -> usize {
        fn count(items: &[Item]) -> usize {
            items
                .iter()
                .map(|i| match i {
                    Item::Node(n) => 1 + count(&n.items),
                    _ => 0,
                })
                .sum()
        }
        count(&self.items)
    }
}

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub struct ParseError {
    pub line: u32,
    pub message: String,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.message)
    }
}

struct Lexer<'a> {
    src: &'a [u8],
    pos: usize,
    line: u32,
}

#[derive(Debug, PartialEq)]
enum Tok {
    Open,
    Close,
    Str(String),
    Bare(String),
    Eof,
}

fn latin1(b: &[u8]) -> String {
    b.iter().map(|&c| c as char).collect()
}

impl<'a> Lexer<'a> {
    fn next(&mut self) -> Result<Tok, ParseError> {
        loop {
            let Some(&c) = self.src.get(self.pos) else { return Ok(Tok::Eof) };
            match c {
                b'\n' => {
                    self.line += 1;
                    self.pos += 1;
                }
                b' ' | b'\t' | b'\r' | 0x0b | 0x0c => self.pos += 1,
                // UTF-8 BOM, seen at the start of some files.
                0xef if self.src[self.pos..].starts_with(&[0xef, 0xbb, 0xbf]) => self.pos += 3,
                b';' => {
                    while self.pos < self.src.len() && self.src[self.pos] != b'\n' {
                        self.pos += 1;
                    }
                }
                b'{' => {
                    self.pos += 1;
                    return Ok(Tok::Open);
                }
                b'}' => {
                    self.pos += 1;
                    return Ok(Tok::Close);
                }
                b'"' => {
                    self.pos += 1;
                    let start = self.pos;
                    let start_line = self.line;
                    while self.pos < self.src.len() && self.src[self.pos] != b'"' {
                        if self.src[self.pos] == b'\n' {
                            self.line += 1;
                        }
                        self.pos += 1;
                    }
                    if self.pos >= self.src.len() {
                        return Err(ParseError { line: start_line, message: "unterminated string".into() });
                    }
                    let s = latin1(&self.src[start..self.pos]);
                    self.pos += 1;
                    return Ok(Tok::Str(s));
                }
                _ => {
                    let start = self.pos;
                    while self.pos < self.src.len() {
                        let c = self.src[self.pos];
                        if c.is_ascii_whitespace() || matches!(c, b'{' | b'}' | b'"' | b';') {
                            break;
                        }
                        self.pos += 1;
                    }
                    return Ok(Tok::Bare(latin1(&self.src[start..self.pos])));
                }
            }
        }
    }
}

fn bare_value(s: String) -> Value {
    let t = s.as_str();
    if let Some(h) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
        if let Ok(v) = i64::from_str_radix(h, 16) {
            return Value::Int(v);
        }
    }
    if let Ok(v) = t.parse::<i64>() {
        return Value::Int(v);
    }
    let numeric_start = t.starts_with(|c: char| c.is_ascii_digit() || c == '-' || c == '+' || c == '.');
    if numeric_start {
        if let Ok(v) = t.parse::<f64>() {
            return Value::Float(v);
        }
    }
    Value::Word(s)
}

/// Parse a whole SDL document.
///
/// Two quirks of the shipped data are accepted, as the game accepts them:
/// * head-less nodes, where `{` is followed directly by a child node
///   (`{ ;comment\n {money 75} ... }` in building upgrade lists); the node
///   gets an empty name;
/// * a stray `}` at top level after the last node (a few `.material` files).
///   It is recorded in [`Document::warnings`] and ignored.
pub fn parse(src: &[u8]) -> Result<Document, ParseError> {
    let mut lx = Lexer { src, pos: 0, line: 1 };
    let mut warnings = Vec::new();
    // Stack of open nodes; the bottom frame is the document.
    let mut stack: Vec<Node> = vec![Node { name: String::new(), quoted_name: false, items: Vec::new(), line: 0 }];
    // True right after `{`, while the node head has not been read yet.
    let mut want_head = false;
    loop {
        let line = lx.line;
        let tok = lx.next()?;
        if want_head {
            want_head = false;
            match tok {
                Tok::Bare(s) => {
                    stack.last_mut().unwrap().name = s;
                    continue;
                }
                Tok::Str(s) => {
                    let n = stack.last_mut().unwrap();
                    n.name = s;
                    n.quoted_name = true;
                    continue;
                }
                _ => {} // head-less node: handle the token as content
            }
        }
        match tok {
            Tok::Open => {
                stack.push(Node { name: String::new(), quoted_name: false, items: Vec::new(), line });
                want_head = true;
            }
            Tok::Close => {
                if stack.len() == 1 {
                    warnings.push(ParseError { line, message: "stray '}' ignored".into() });
                    continue;
                }
                let n = stack.pop().unwrap();
                stack.last_mut().unwrap().items.push(Item::Node(n));
            }
            Tok::Str(s) => stack.last_mut().unwrap().items.push(Item::Value(Value::Str(s))),
            Tok::Bare(s) => stack.last_mut().unwrap().items.push(Item::Value(bare_value(s))),
            Tok::Eof => {
                if stack.len() > 1 {
                    let open = stack.last().unwrap();
                    return Err(ParseError {
                        line: open.line,
                        message: format!("node '{}' is not closed", open.name),
                    });
                }
                return Ok(Document { items: stack.pop().unwrap().items, warnings });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_entity_instance() {
        let src = b"{entity \"s_fir_01\" 0x35\r\n\t{position 91.18 -35.27}\r\n\t{xform zl -141.04}\r\n\t{\"entityclasses\"\r\n\t\t\"tree\"\r\n\t}\r\n}\r\n";
        let d = parse(src).unwrap();
        let e = d.nodes().next().unwrap();
        assert_eq!(e.name, "entity");
        assert_eq!(e.value(0), Some(&Value::Str("s_fir_01".into())));
        assert_eq!(e.value(1), Some(&Value::Int(0x35)));
        let p = e.child("position").unwrap();
        assert_eq!(p.value(1).and_then(Value::as_f64), Some(-35.27));
        let ec = e.child("entityclasses").unwrap();
        assert!(ec.quoted_name);
        assert_eq!(ec.value(0).and_then(Value::as_str), Some("tree"));
        assert_eq!(d.node_count(), 4);
    }

    #[test]
    fn comments_and_paths() {
        let d = parse(b";SDL\n{snow\n\t{stage air \"$/smoke/smoke_turb\" ; tail\n\t\t{max 0.1 0.03}}}\n").unwrap();
        let stage = d.nodes().next().unwrap().child("stage").unwrap();
        assert_eq!(stage.value(0), Some(&Value::Word("air".into())));
        assert_eq!(stage.value(1), Some(&Value::Str("$/smoke/smoke_turb".into())));
    }

    #[test]
    fn headless_nodes_and_stray_brace() {
        let d = parse(b"{\"Upgrades\"\n{available\n{;1st\n{money 75}\n}\n}\n}\n}\n").unwrap();
        let av = d.nodes().next().unwrap().child("available").unwrap();
        let lvl = av.children().next().unwrap();
        assert_eq!(lvl.name, "");
        assert_eq!(lvl.child("money").unwrap().value(0), Some(&Value::Int(75)));
        assert_eq!(d.warnings.len(), 1);
    }

    #[test]
    fn reports_unclosed() {
        let e = parse(b"{a\n{b}\n").unwrap_err();
        assert_eq!(e.line, 1);
    }
}
