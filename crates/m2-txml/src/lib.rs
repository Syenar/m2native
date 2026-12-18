//! Reader for binary TXML (`txml binv2.0`), the format of the game data
//! tables (`gamedata/units/rpg_params.xml`, `unit_actions.xml`,
//! `magic/spells.xml` and more; the `.xsd` beside each still describes it).
//!
//! Traced with REA in Majesty2.exe (`TXML::BinaryReader::LoadNode`,
//! 0x73e980, Source\TXMLBin.cpp):
//!
//! * Header: `"txml binv2.0"`, then 5 `u32`s (the first is 1 in shipped
//!   files, the rest 0).
//! * String table: `u32` count, `u32` blob size, `count` pairs of `u32`
//!   offset and length into the blob, then the blob. Id 0 is the empty
//!   string.
//! * Node: `u32` name id; `u32` attribute count, each a name id and a text
//!   id; `u32` value count, each a name id, a `u32` type and its data (see
//!   [`Value`]); `u32` child count and the children.

use thiserror::Error;

#[derive(Debug, Error)]
pub enum TxmlError {
    #[error("not a binary TXML document")]
    Magic,
    #[error("unexpected end of data at offset {0}")]
    Eof(usize),
    #[error("bad string id {0}")]
    String(u32),
    #[error("invalid value type {ty} at offset {at}")]
    Type { ty: u32, at: usize },
}

pub type Result<T> = std::result::Result<T, TxmlError>;

/// A typed value. Types 5, 6, 7, 10 and 11 are read by size; what they hold
/// (vectors, rectangles) is not traced yet.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// Type 0.
    Int(i32),
    /// Type 1.
    Float(f32),
    /// Type 2.
    Str(String),
    /// Type 3.
    Bool(bool),
    /// Type 8: 4 bytes (a colour, by its size and use).
    U32(u32),
    /// Types 5, 6, 10 (8 bytes), 7 (12 bytes) and 11 (16 bytes).
    Raw(u32, Vec<u8>),
    /// Type 9: `u32` size and bytes.
    Blob(Vec<u8>),
}

impl Value {
    pub fn as_f32(&self) -> Option<f32> {
        match self {
            Value::Float(f) => Some(*f),
            Value::Int(i) => Some(*i as f32),
            _ => None,
        }
    }
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::Str(s) => Some(s),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Node {
    pub name: String,
    pub attributes: Vec<(String, String)>,
    pub values: Vec<(String, Value)>,
    pub children: Vec<Node>,
}

impl Node {
    pub fn child(&self, name: &str) -> Option<&Node> {
        self.children.iter().find(|c| c.name == name)
    }
    pub fn children_named<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Node> {
        self.children.iter().filter(move |c| c.name == name)
    }
    pub fn value(&self, name: &str) -> Option<&Value> {
        self.values.iter().find(|v| v.0 == name).map(|v| &v.1)
    }
    pub fn attribute(&self, name: &str) -> Option<&str> {
        self.attributes.iter().find(|a| a.0 == name).map(|a| a.1.as_str())
    }

    /// Indented text form, for inspection.
    pub fn dump(&self, depth: usize, out: &mut String) {
        use std::fmt::Write;
        let pad = "  ".repeat(depth);
        let _ = write!(out, "{pad}<{}", self.name);
        for (k, v) in &self.attributes {
            let _ = write!(out, " {k}=\"{v}\"");
        }
        let _ = writeln!(out, ">");
        for (k, v) in &self.values {
            let v = match v {
                Value::Int(i) => i.to_string(),
                Value::Float(f) => f.to_string(),
                Value::Str(s) => format!("{s:?}"),
                Value::Bool(b) => b.to_string(),
                Value::U32(u) => format!("{u:#010x}"),
                Value::Raw(t, b) => format!("type{t}:{}", b.iter().map(|x| format!("{x:02x}")).collect::<String>()),
                Value::Blob(b) => format!("blob[{}]", b.len()),
            };
            let _ = writeln!(out, "{pad}  {k} = {v}");
        }
        for c in &self.children {
            c.dump(depth + 1, out);
        }
    }
}

pub const MAGIC: &[u8] = b"txml binv2.0";

struct Reader<'a> {
    d: &'a [u8],
    p: usize,
    strings: Vec<String>,
}

impl Reader<'_> {
    fn bytes(&mut self, n: usize) -> Result<&[u8]> {
        let e = self.p.checked_add(n).filter(|&e| e <= self.d.len()).ok_or(TxmlError::Eof(self.p))?;
        let s = &self.d[self.p..e];
        self.p = e;
        Ok(s)
    }
    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.bytes(4)?.try_into().unwrap()))
    }
    fn string(&mut self) -> Result<String> {
        let id = self.u32()?;
        self.strings.get(id as usize).cloned().ok_or(TxmlError::String(id))
    }
    fn node(&mut self, depth: u32) -> Result<Node> {
        let mut n = Node { name: self.string()?, ..Default::default() };
        for _ in 0..self.u32()? {
            n.attributes.push((self.string()?, self.string()?));
        }
        for _ in 0..self.u32()? {
            let name = self.string()?;
            let at = self.p;
            let ty = self.u32()?;
            let v = match ty {
                0 => Value::Int(self.u32()? as i32),
                1 => Value::Float(f32::from_bits(self.u32()?)),
                2 => Value::Str(self.string()?),
                3 => Value::Bool(self.bytes(1)?[0] != 0),
                8 => Value::U32(self.u32()?),
                5 | 6 | 10 => Value::Raw(ty, self.bytes(8)?.to_vec()),
                7 => Value::Raw(ty, self.bytes(12)?.to_vec()),
                11 => Value::Raw(ty, self.bytes(16)?.to_vec()),
                9 => {
                    let len = self.u32()? as usize;
                    Value::Blob(self.bytes(len)?.to_vec())
                }
                _ => return Err(TxmlError::Type { ty, at }),
            };
            n.values.push((name, v));
        }
        if depth < 256 {
            for _ in 0..self.u32()? {
                n.children.push(self.node(depth + 1)?);
            }
        }
        Ok(n)
    }
}

pub fn is_binary(data: &[u8]) -> bool {
    data.starts_with(MAGIC)
}

/// Parse a binary TXML document and return its root node.
pub fn parse(data: &[u8]) -> Result<Node> {
    if !is_binary(data) {
        return Err(TxmlError::Magic);
    }
    let mut r = Reader { d: data, p: MAGIC.len() + 20, strings: Vec::new() };
    let count = r.u32()? as usize;
    let size = r.u32()? as usize;
    let table = r.bytes(count.checked_mul(8).ok_or(TxmlError::Eof(r.p))?)?.to_vec();
    let blob = r.bytes(size)?.to_vec();
    for e in table.chunks_exact(8) {
        let (o, l) = (u32::from_le_bytes(e[..4].try_into().unwrap()) as usize, u32::from_le_bytes(e[4..].try_into().unwrap()) as usize);
        let s = blob.get(o..o + l).ok_or(TxmlError::Eof(o))?;
        r.strings.push(s.iter().map(|&b| b as char).collect());
    }
    r.node(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc() -> Vec<u8> {
        let strings = ["", "Root", "type", "guard", "maxHealth", "Child"];
        let mut d = MAGIC.to_vec();
        for v in [1u32, 0, 0, 0, 0] {
            d.extend(v.to_le_bytes());
        }
        let blob: String = strings.concat();
        d.extend((strings.len() as u32).to_le_bytes());
        d.extend((blob.len() as u32).to_le_bytes());
        let mut o = 0u32;
        for s in strings {
            d.extend(o.to_le_bytes());
            d.extend((s.len() as u32).to_le_bytes());
            o += s.len() as u32;
        }
        d.extend(blob.as_bytes());
        // Root: no attributes, values type="guard" (str) and maxHealth=100.0, one child.
        for v in [1u32, 0, 2, 2, 2, 3, 4, 1, 100f32.to_bits(), 1, 5, 0, 0, 0] {
            d.extend(v.to_le_bytes());
        }
        d
    }

    #[test]
    fn parses_values_and_children() {
        let n = parse(&doc()).unwrap();
        assert_eq!(n.name, "Root");
        assert_eq!(n.value("type").and_then(Value::as_str), Some("guard"));
        assert_eq!(n.value("maxHealth").and_then(Value::as_f32), Some(100.0));
        assert_eq!(n.child("Child").map(|c| c.children.len()), Some(0));
    }

    #[test]
    fn truncated_is_an_error() {
        let d = doc();
        assert!(parse(&d[..d.len() - 3]).is_err());
    }
}
