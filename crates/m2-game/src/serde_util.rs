//! Save-game helpers for fields serde cannot load as they are.

use std::collections::HashSet;
use std::sync::Mutex;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

static INTERNED: Mutex<Option<HashSet<&'static str>>> = Mutex::new(None);

/// One `&'static str` for each distinct text loaded (the class tags and
/// names these fields hold come from a small fixed set).
pub fn intern(s: &str) -> &'static str {
    let mut g = INTERNED.lock().unwrap();
    let set = g.get_or_insert_with(HashSet::new);
    if let Some(v) = set.get(s) {
        return v;
    }
    let v: &'static str = Box::leak(s.to_owned().into_boxed_str());
    set.insert(v);
    v
}

/// `Vec<&'static str>` stored as strings.
pub mod static_strs {
    use super::*;
    pub fn serialize<S: Serializer>(v: &[&'static str], s: S) -> Result<S::Ok, S::Error> {
        v.serialize(s)
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<&'static str>, D::Error> {
        Ok(Vec::<String>::deserialize(d)?.iter().map(|s| intern(s)).collect())
    }
}

/// `&'static str` stored as a string.
pub mod static_str {
    use super::*;
    pub fn serialize<S: Serializer>(v: &&'static str, s: S) -> Result<S::Ok, S::Error> {
        v.serialize(s)
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<&'static str, D::Error> {
        Ok(intern(&String::deserialize(d)?))
    }
}
