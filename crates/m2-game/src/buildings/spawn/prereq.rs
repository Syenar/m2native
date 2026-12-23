//! Spawn prerequisites (`SpawnProgramPrerequsityCollection` ctor 0x49edd0,
//! DDA 0x49efc0, check 0x49ed70) and the city value (0x538690).

use super::super::sdl;
use super::{EntityId, SpawnWorld};
use m2_sdl::Node;
use m2_sim::num::st;

/// Min/max of city_value (vt 0x8b2b54) and dead_heroes (vt 0x8b2b08); after
/// reading, max = max(min, max) (0x687290 / 0x686f70).
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MinMax {
    /// Lower bound (inclusive).
    pub min: i64,
    /// Upper bound (exclusive).
    pub max: i64,
}

impl MinMax {
    fn parse(n: Option<&Node>, kmin: &str, kmax: &str) -> MinMax {
        let min = n.and_then(|n| sdl::i64_of(n, kmin)).unwrap_or(0);
        let max = n.and_then(|n| sdl::i64_of(n, kmax)).unwrap_or(0);
        MinMax { min, max: max.max(min) }
    }

    /// 0x687250: `min <= v < max` with the int bounds widened and `v` the f32 city value.
    pub fn city_pass(&self, v: f32) -> bool {
        let v = v as f64;
        (self.min as f64) <= v && v < (self.max as f64)
    }

    /// 0x686d40: `min <= n < max` compared as u32.
    pub fn dead_pass(&self, n: u32) -> bool {
        (self.min as u32) <= n && n < (self.max as u32)
    }
}

/// building_level operator (compare 0x687660).
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum LevelOp {
    /// "==" (ctor default 0x687430).
    Eq,
    /// "!=".
    Ne,
    /// ">".
    Gt,
    /// "<<" (less).
    Lt,
    /// ">=".
    Ge,
    /// "<<=" (less or equal).
    Le,
    /// Anything else: always false.
    Invalid,
}

impl LevelOp {
    /// Operator text lookup.
    pub fn parse_op(s: &str) -> LevelOp {
        match s {
            "==" => LevelOp::Eq,
            "!=" => LevelOp::Ne,
            ">" => LevelOp::Gt,
            "<<" => LevelOp::Lt,
            ">=" => LevelOp::Ge,
            "<<=" => LevelOp::Le,
            _ => LevelOp::Invalid,
        }
    }
}

/// building_level prerequisite (vt 0x8b2bc0, DDA 0x6875e0, check 0x687570).
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub struct LevelReq {
    /// `Level` (default 1; values below 2 become 1).
    pub level: i64,
    /// `Operation` (default "==").
    pub op: LevelOp,
}

impl LevelReq {
    fn parse(n: Option<&Node>) -> LevelReq {
        let level = n.and_then(|n| sdl::i64_of(n, "Level")).unwrap_or(1);
        let op = n.and_then(|n| sdl::str_of(n, "Operation")).map_or(LevelOp::Eq, |s| LevelOp::parse_op(&s));
        LevelReq { level: if level < 2 { 1 } else { level }, op }
    }

    /// `cur` is Upgrades+0x208 + 1 (`None` without Upgrades: fail); test `cur OP level` [I: operand order].
    pub fn pass(&self, cur: Option<i64>) -> bool {
        let Some(l) = cur else { return false };
        match self.op {
            LevelOp::Eq => l == self.level,
            LevelOp::Ne => l != self.level,
            LevelOp::Gt => l > self.level,
            LevelOp::Lt => l < self.level,
            LevelOp::Ge => l >= self.level,
            LevelOp::Le => l <= self.level,
            LevelOp::Invalid => false,
        }
    }
}

/// The three optional checks; enabled by `Prerequsities_list` (kind table
/// 0x8b2ab0: city_value 0, dead_heroes 1, building_level 2), fields in
/// `Prerequsities { <kind> {...} }`.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Prereqs {
    /// `Min_city_summ` / `Max_city_summ`.
    pub city_value: Option<MinMax>,
    /// `Min_dead_heroes` / `Max_dead_heroes`.
    pub dead_heroes: Option<MinMax>,
    /// `Operation` / `Level`.
    pub building_level: Option<LevelReq>,
}

impl Prereqs {
    /// Read from a program node (the type DDA reads it first).
    pub fn parse(n: &Node) -> Prereqs {
        let mut on = [false; 3];
        if let Some(l) = sdl::child(n, "Prerequsities_list") {
            for s in (0..).map_while(|i| sdl::str_at(l, i)) {
                for t in s.split_whitespace() {
                    match t.to_ascii_lowercase().as_str() {
                        "city_value" => on[0] = true,
                        "dead_heroes" => on[1] = true,
                        "building_level" => on[2] = true,
                        _ => {}
                    }
                }
            }
        }
        let p = sdl::child(n, "Prerequsities");
        let sub = |k: &str| p.and_then(|p| sdl::child(p, k));
        Prereqs {
            city_value: on[0].then(|| MinMax::parse(sub("city_value"), "Min_city_summ", "Max_city_summ")),
            dead_heroes: on[1].then(|| MinMax::parse(sub("dead_heroes"), "Min_dead_heroes", "Max_dead_heroes")),
            building_level: on[2].then(|| LevelReq::parse(sub("building_level"))),
        }
    }

    /// 0x49ed70: enabled checks in table order, stop at the first failure.
    pub fn pass<W: SpawnWorld + ?Sized>(&self, w: &W, owner: EntityId) -> bool {
        if let Some(c) = &self.city_value {
            if !c.city_pass(city_value(&w.city_buildings(w.kingdom(owner)))) {
                return false;
            }
        }
        if let Some(d) = &self.dead_heroes {
            if !d.dead_pass(w.dead_heroes(w.kingdom(owner))) {
                return false;
            }
        }
        if let Some(l) = &self.building_level {
            if !l.pass(w.building_level(owner)) {
                return false;
            }
        }
        true
    }
}

/// Inputs of one building for the city value.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct BuildingWorth {
    /// Building+0x24 building_value.
    pub value: f32,
    /// building_value of the Upgrades slots in slot order (Upgrades+0x40+i*0x60).
    pub slot_values: Vec<f32>,
    /// Upgrades+0x208 current upgrade (0 without Upgrades).
    pub upgrade: i32,
}

/// 0x543a90: (sum of the first `upgrade` slot values, unrounded) + base value.
pub fn building_value(b: &BuildingWorth) -> f64 {
    if b.upgrade > 0 {
        let mut s = 0.0f64;
        for v in b.slot_values.iter().take(b.upgrade as usize) {
            s += *v as f64;
        }
        s + b.value as f64
    } else {
        b.value as f64
    }
}

/// 0x538690: `acc = f32(building_value + acc)` over the observer list, from 0.
pub fn city_value(bs: &[BuildingWorth]) -> f32 {
    let mut acc = 0.0f32;
    for b in bs {
        acc = st(building_value(b) + acc as f64);
    }
    acc
}

#[cfg(test)]
mod tests {
    use super::super::super::sdl;
    use super::*;

    #[test]
    fn city_value_rounding() {
        let b = BuildingWorth { value: 0.2, slot_values: vec![0.35, 0.35, 9.0], upgrade: 2 };
        assert_eq!(city_value(&[b]), 0.9f32);
        let two = [BuildingWorth { value: 0.35, ..Default::default() }, BuildingWorth { value: 0.5, ..Default::default() }];
        assert_eq!(city_value(&two), 0.85f32); // exact tie, rounds to even
        assert_eq!(city_value(&[]), 0.0);
    }

    #[test]
    fn checks() {
        let m = MinMax { min: 1, max: 999 };
        assert!(!m.city_pass(0.9) && m.city_pass(1.0) && !m.city_pass(999.0));
        let d = MinMax { min: 0, max: 3 };
        assert!(d.dead_pass(2) && !d.dead_pass(3));
        assert!(LevelReq { level: 2, op: LevelOp::Ge }.pass(Some(2)));
        assert!(!LevelReq { level: 2, op: LevelOp::Ge }.pass(None));
        assert!(LevelReq { level: 3, op: LevelOp::Lt }.pass(Some(2)));
        assert!(!LevelReq { level: 1, op: LevelOp::Invalid }.pass(Some(1)));
    }

    #[test]
    fn parse_list() {
        let n = &sdl::parse(br#"{"x" {Prerequsities_list "city_value building_level"} {Prerequsities {city_value {Min_city_summ 5} {Max_city_summ 2}} {building_level {Operation ">="} {Level 0}}}}"#).unwrap()[0];
        let p = Prereqs::parse(n);
        assert_eq!(p.city_value, Some(MinMax { min: 5, max: 5 }));
        assert_eq!(p.dead_heroes, None);
        assert_eq!(p.building_level, Some(LevelReq { level: 1, op: LevelOp::Ge }));
    }
}
