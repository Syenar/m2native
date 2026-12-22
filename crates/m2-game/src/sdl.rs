//! Small helpers over `m2_sdl` nodes, matching the way the game's readers
//! look things up: child names are compared without case, a missing value
//! falls back to the reader's default, and a bare child node such as
//! `{CanGetFromCard}` is a flag that is set by being present.

use m2_sdl::{Item, Node, Value};

/// First child with this head, ignoring case.
pub fn child<'a>(n: &'a Node, name: &str) -> Option<&'a Node> {
    n.children().find(|c| c.name.eq_ignore_ascii_case(name))
}

/// Every child with this head, ignoring case, in file order.
pub fn children<'a>(n: &'a Node, name: &'a str) -> impl Iterator<Item = &'a Node> + 'a {
    n.children().filter(move |c| c.name.eq_ignore_ascii_case(name))
}

/// True when a child with this head exists (a flag node).
pub fn flag(n: &Node, name: &str) -> bool {
    child(n, name).is_some()
}

/// The `i`-th value of a node as f32 (ints convert).
pub fn f32_at(n: &Node, i: usize) -> Option<f32> {
    n.value(i).and_then(Value::as_f64).map(|v| v as f32)
}

/// The `i`-th value of a node as i64. Floats truncate toward zero, as the
/// game's `atoi`-style readers do for integer fields given a fraction.
pub fn i64_at(n: &Node, i: usize) -> Option<i64> {
    match n.value(i)? {
        Value::Int(v) => Some(*v),
        Value::Float(f) => Some(f.trunc() as i64),
        _ => None,
    }
}

/// The `i`-th value of a node as a string (quoted or bare word); numbers
/// are given back in their written form.
pub fn str_at(n: &Node, i: usize) -> Option<String> {
    match n.value(i)? {
        Value::Str(s) | Value::Word(s) => Some(s.clone()),
        Value::Int(v) => Some(v.to_string()),
        Value::Float(f) => Some(f.to_string()),
    }
}

/// `{name v}`: the first value of the named child as f32.
pub fn f32_of(n: &Node, name: &str) -> Option<f32> {
    child(n, name).and_then(|c| f32_at(c, 0))
}

/// `{name v}`: the first value of the named child as i64.
pub fn i64_of(n: &Node, name: &str) -> Option<i64> {
    child(n, name).and_then(|c| i64_at(c, 0))
}

/// `{name v}`: the first value of the named child as a string.
pub fn str_of(n: &Node, name: &str) -> Option<String> {
    child(n, name).and_then(|c| str_at(c, 0))
}

/// Every value of a node as strings (numbers in written form).
pub fn strings(n: &Node) -> Vec<String> {
    (0..n.values().count()).filter_map(|i| str_at(n, i)).collect()
}

/// A flat `key value key value ...` list inside a node, as in
/// `{loot_relations "monster" 2.0 "beast_rat" 5.0}`: pairs of a string and
/// a number. Values that do not pair up are skipped.
pub fn pairs(n: &Node) -> Vec<(String, f32)> {
    let vals: Vec<&Value> = n.values().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i + 1 < vals.len() {
        if let (Some(k), Some(v)) = (vals[i].as_str(), vals[i + 1].as_f64()) {
            out.push((k.to_string(), v as f32));
            i += 2;
        } else {
            i += 1;
        }
    }
    out
}

/// The tokens of a node in order: values as strings, child nodes skipped.
/// Used for rows like `armour max` or `potion_health high 5`, written as a
/// run of values inside one node.
pub fn tokens(n: &Node) -> Vec<Token> {
    n.items
        .iter()
        .filter_map(|i| match i {
            Item::Value(Value::Str(s)) | Item::Value(Value::Word(s)) => Some(Token::Word(s.clone())),
            Item::Value(Value::Int(v)) => Some(Token::Num(*v as f64)),
            Item::Value(Value::Float(f)) => Some(Token::Num(*f)),
            Item::Node(_) => None,
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq)]
pub enum Token {
    Word(String),
    Num(f64),
}

impl Token {
    pub fn word(&self) -> Option<&str> {
        match self {
            Token::Word(s) => Some(s),
            Token::Num(_) => None,
        }
    }
    pub fn num(&self) -> Option<f64> {
        match self {
            Token::Num(v) => Some(*v),
            Token::Word(_) => None,
        }
    }
}

/// Parse SDL text into its top-level nodes.
pub fn parse(data: &[u8]) -> Result<Vec<Node>, m2_sdl::ParseError> {
    Ok(m2_sdl::parse(data)?.nodes().cloned().collect())
}

/// The whole document as a synthetic root node named `""`, for files whose
/// top level is a bare list (`{ ... }` with no head, or loose values).
pub fn parse_root(data: &[u8]) -> Result<Node, m2_sdl::ParseError> {
    let doc = m2_sdl::parse(data)?;
    Ok(Node { name: String::new(), quoted_name: false, items: doc.items, line: 0 })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lookups() {
        let n = &parse(br#"{"Unit" {sos 0.6} {TaxCashCard {CanGetFromCard} {SatietyBarrier 250.0} {Classes "hero_warrior"}}}"#).unwrap()[0];
        assert_eq!(f32_of(n, "SOS"), Some(0.6));
        let c = child(n, "taxcashcard").unwrap();
        assert!(flag(c, "CanGetFromCard"));
        assert!(!flag(c, "CanPutToCard"));
        assert_eq!(f32_of(c, "SatietyBarrier"), Some(250.0));
        assert_eq!(strings(child(c, "Classes").unwrap()), vec!["hero_warrior"]);
    }

    #[test]
    fn pairs_and_tokens() {
        let n = &parse(br#"{loot_relations "monster" 2.0 "beast_rat" 5 "building" 2.0}"#).unwrap()[0];
        assert_eq!(pairs(n), vec![("monster".into(), 2.0), ("beast_rat".into(), 5.0), ("building".into(), 2.0)]);
        let t = &parse(b"{TypeNecessity armour max potion_health high 5}").unwrap()[0];
        assert_eq!(tokens(t).len(), 5);
    }
}
