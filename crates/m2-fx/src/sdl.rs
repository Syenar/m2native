//! SDL nodes as the GEM reader hands them to loaders.
//!
//! io.dll `eReader::Get` (0x10019ab0 -> 0x10018490) skips disabled blocks
//! with SkipBlock (0x10018980): a head starting with `##` (`{## ...}`,
//! `{##+ ...}`, `{##particle_flow ...}`) hides the whole subtree. `#+` is an
//! editor marker on an enabled block and is stripped; m2_sdl keeps it in the
//! head (`#+particle_flow`) or, with a space, as the head itself with the real
//! head as the first value (`{#+ "shape.sprite" ...}`). Keys are matched
//! case-insensitively, as the data mixes `Sprite`, `Axis`, `Visibility`.

use m2_sdl::{Node, Value};

use crate::rng::Rp;

#[derive(Clone, Copy)]
pub(crate) struct El<'a> {
    pub name: &'a str,
    pub node: &'a Node,
    /// Values taken by the head (1 for `{#+ head ...}`).
    skip: usize,
}

/// The enabled view of a node, or None when the reader would skip it.
pub(crate) fn el(node: &Node) -> Option<El<'_>> {
    let n = node.name.as_str();
    if n.starts_with("##") {
        return None;
    }
    if let Some(rest) = n.strip_prefix("#+") {
        let rest = rest.trim_start();
        if rest.is_empty() {
            let head = node.values().next().and_then(Value::as_str)?;
            return Some(El { name: head, node, skip: 1 });
        }
        return Some(El { name: rest, node, skip: 0 });
    }
    if n.starts_with('#') {
        return None;
    }
    Some(El { name: n, node, skip: 0 })
}

/// Enabled child nodes of a node.
pub(crate) fn kids(node: &Node) -> impl Iterator<Item = El<'_>> {
    node.children().filter_map(el)
}

impl<'a> El<'a> {
    pub fn is(&self, k: &str) -> bool {
        self.name.eq_ignore_ascii_case(k)
    }

    pub fn key(&self) -> String {
        self.name.to_ascii_lowercase()
    }

    pub fn line(&self) -> u32 {
        self.node.line
    }

    pub fn values(&self) -> Vec<&'a Value> {
        self.node.values().skip(self.skip).collect()
    }

    pub fn value(&self, i: usize) -> Option<&'a Value> {
        self.node.values().nth(self.skip + i)
    }

    pub fn str(&self, i: usize) -> Option<&'a str> {
        self.value(i).and_then(Value::as_str)
    }

    pub fn f32(&self, i: usize) -> Option<f32> {
        self.value(i).and_then(num)
    }

    pub fn children(&self) -> impl Iterator<Item = El<'a>> + 'a {
        kids(self.node)
    }

    pub fn child(&self, k: &str) -> Option<El<'a>> {
        self.children().find(|c| c.is(k))
    }

    pub fn has(&self, k: &str) -> bool {
        self.child(k).is_some()
    }

    /// A bare word among the values (`{"effect.move" local_cs ...}`).
    pub fn has_word(&self, w: &str) -> bool {
        self.values().iter().any(|v| matches!(v, Value::Word(s) if s.eq_ignore_ascii_case(w)))
    }

    /// The node's random parameter (its leading values).
    pub fn rp(&self) -> Option<Rp> {
        rp_of(&self.values())
    }

    pub fn child_rp(&self, k: &str) -> Option<Rp> {
        self.child(k).and_then(|c| c.rp())
    }

    pub fn child_f32(&self, k: &str) -> Option<f32> {
        self.child(k).and_then(|c| c.f32(0))
    }

    pub fn child_str(&self, k: &str) -> Option<&'a str> {
        self.child(k).and_then(|c| c.str(0))
    }

    /// eReader::GetBool of a flag node: `{flag}` is on, `{flag 0}` or
    /// `{flag false}` is off.
    pub fn flag(&self) -> bool {
        match self.value(0) {
            None => true,
            Some(Value::Int(i)) => *i != 0,
            Some(Value::Float(f)) => *f != 0.0,
            Some(v) => !v.as_str().is_some_and(|s| s.eq_ignore_ascii_case("false") || s == "0"),
        }
    }

    pub fn child_flag(&self, k: &str) -> bool {
        self.child(k).is_some_and(|c| c.flag())
    }

    /// First three numbers (`{offset x y z}`), missing ones as 0.
    pub fn v3(&self) -> [f32; 3] {
        let v: Vec<f32> = self.values().iter().filter_map(|v| num(v)).collect();
        [0, 1, 2].map(|i| v.get(i).copied().unwrap_or(0.0))
    }
}

pub(crate) fn num(v: &Value) -> Option<f32> {
    match v {
        Value::Int(i) => Some(*i as f32),
        Value::Float(f) => Some(*f as f32),
        // eReader accepts a quoted number where a number is expected.
        Value::Str(s) => s.trim().parse::<f32>().ok(),
        Value::Word(_) => None,
    }
}

/// eRandomParameter::Load: `a` is a constant, `a s` (two numbers) is a +- s,
/// and a quoted `"a b"` is the range [a, b].
pub(crate) fn rp_of(vals: &[&Value]) -> Option<Rp> {
    match vals.first()? {
        Value::Str(s) => {
            let n: Vec<f32> = s.split_whitespace().filter_map(|t| t.parse().ok()).collect();
            match n.as_slice() {
                [a] => Some(Rp::k(*a)),
                [a, b, ..] => Some(Rp::range(*a, *b)),
                [] => None,
            }
        }
        v @ (Value::Int(_) | Value::Float(_)) => {
            let base = num(v)?;
            let spread = vals.get(1).and_then(|v| match v {
                Value::Int(_) | Value::Float(_) => num(v),
                _ => None,
            });
            Some(Rp { base, spread: spread.unwrap_or(0.0) })
        }
        Value::Word(_) => None,
    }
}

/// An `0xAARRGGBB` colour value.
pub(crate) fn argb(v: &Value) -> Option<u32> {
    match v {
        Value::Int(i) => Some(*i as u32),
        Value::Float(f) => Some(*f as i64 as u32),
        Value::Str(s) | Value::Word(s) => {
            let t = s.trim();
            let h = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X"))?;
            u32::from_str_radix(h, 16).ok()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(src: &str) -> m2_sdl::Document {
        m2_sdl::parse(src.as_bytes()).unwrap()
    }

    #[test]
    fn disabled_and_marked_heads() {
        let d = doc("{fx {## particle_flow \"a\" {x}} {##+ light} {##light} {#+ particle_flow \"b\" {y}} {#+light {z}} {#+ \"shape.sprite\" {sprite \"s\"}} {delay 1}}");
        let fx = el(d.nodes().next().unwrap()).unwrap();
        let names: Vec<&str> = fx.children().map(|c| c.name).collect();
        assert_eq!(names, ["particle_flow", "light", "shape.sprite", "delay"]);
        let pf = fx.children().next().unwrap();
        assert_eq!(pf.str(0), Some("b"));
        assert!(pf.has("y"));
        let sh = fx.children().nth(2).unwrap();
        assert_eq!(sh.child_str("sprite"), Some("s"));
        assert_eq!(sh.value(0), None);
    }

    #[test]
    fn random_parameter_forms() {
        let d = doc("{a 2} {b 2 0.5} {c \"1 3\"} {d \"4\"} {e -1.5 -180} {f sphere 2}");
        let r: Vec<Option<Rp>> = d.nodes().map(|n| el(n).unwrap().rp()).collect();
        assert_eq!(r[0], Some(Rp::k(2.0)));
        assert_eq!(r[1], Some(Rp { base: 2.0, spread: 0.5 }));
        assert_eq!(r[2], Some(Rp { base: 2.0, spread: 1.0 }));
        assert_eq!(r[3], Some(Rp::k(4.0)));
        assert_eq!(r[4], Some(Rp { base: -1.5, spread: -180.0 }));
        assert_eq!(r[5], None);
    }

    #[test]
    fn flags_and_colours() {
        let d = doc("{a} {b 0} {c false} {d 1} {e 0xff49fe56}");
        let f: Vec<bool> = d.nodes().map(|n| el(n).unwrap().flag()).collect();
        assert_eq!(f, [true, false, false, true, true]);
        let e = d.nodes().nth(4).unwrap();
        assert_eq!(argb(e.value(0).unwrap()), Some(0xff49_fe56));
    }
}
