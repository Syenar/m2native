//! Shared loaders for the gameplay oracle tests (recordings from
//! tools/oracle/record_*.js; see tools/oracle/README.md).
#![allow(dead_code)]

use m2_sim::num::Lcg;
use serde_json::Value;

/// The recording named by `var`, one JSON object per line, or None (the
/// test is skipped) when the variable is unset.
pub fn recording(var: &str) -> Option<Vec<Value>> {
    Some(read(&std::env::var(var).ok()?))
}

/// The lines of one recording file.
pub fn read(path: &str) -> Vec<Value> {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"));
    // A recording cut mid-line (the game was stopped) loses its last line.
    text.lines().filter_map(|l| serde_json::from_str(l).ok()).collect()
}

/// An f32 recorded as raw bits.
pub fn f(v: &Value) -> f32 {
    f32::from_bits(u(v))
}
pub fn u(v: &Value) -> u32 {
    v.as_u64().unwrap_or_else(|| panic!("not a u32: {v}")) as u32
}
pub fn i(v: &Value) -> i64 {
    v.as_i64().unwrap_or_else(|| panic!("not an integer: {v}"))
}
pub fn s(v: &Value) -> &str {
    v.as_str().unwrap_or_else(|| panic!("not a string: {v}"))
}
pub fn arr(v: &Value) -> &Vec<Value> {
    v.as_array().unwrap_or_else(|| panic!("not an array: {v}"))
}
pub fn ev(v: &Value) -> &str {
    v["ev"].as_str().unwrap_or("")
}
/// The synced generator as recorded: `[state, counter]`.
pub fn rng(v: &Value) -> Lcg {
    Lcg { state: u(&v[0]), counter: u(&v[1]) }
}

/// Counts of checked cases by name, printed at the end of a test.
#[derive(Default)]
pub struct Tally(pub std::collections::BTreeMap<&'static str, usize>);

impl Tally {
    pub fn add(&mut self, k: &'static str) {
        self.add_n(k, 1);
    }
    pub fn add_n(&mut self, k: &'static str, n: usize) {
        *self.0.entry(k).or_default() += n;
    }
    pub fn get(&self, k: &str) -> usize {
        self.0.get(k).copied().unwrap_or(0)
    }
    pub fn print(&self, what: &str) {
        eprintln!("{what}: {:?}", self.0);
    }
}
