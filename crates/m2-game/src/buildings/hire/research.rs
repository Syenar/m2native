//! Research: the inventions DB (graphml, init 0x479e80), Inventor progress (0x478300), the per-building
//! Laboratory queue (index 0x54bae0) and the global queue (Inventions SE). Shipped data has no global
//! inventions. A research runs two timers side by side [I]: the seller trade order (ctype 3, time =
//! DB time at CommodityInvention+0x258; its callback 0x580230 is empty) and the Inventor below, started
//! when that trade order becomes front (0x444d40 → Invent 0x644ec0); only the Inventor marks it invented.

use std::collections::{BTreeMap, VecDeque};

use m2_sim::num::st;

use super::{EntityId, Event};

/// Entry limit of the DB (0x128) [O].
pub const MAX_INVENTIONS: usize = 296;
/// |time| at or below this finishes an Inventor at once (f32 at 0x889534) [O].
pub const INVENTOR_INSTANT_TIME: f32 = 1e-5;

/// One invention (setter 0x479490 keys: cost money, building, building level, tag, time) [O].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct InventionInfo {
    /// Node label.
    pub name: String,
    /// "cost money" (price, float).
    pub price: f32,
    /// "building" entity id (+0x20).
    pub building: String,
    /// "building level" (byte +0x3c).
    pub building_level: u8,
    /// "tag" (+0x40).
    pub tag: String,
    /// "time" seconds (f32 +0x48).
    pub time: f32,
    /// Red fill 0xFFFF0000 = global (+0x44); green 0xFF008000 = per laboratory.
    pub global: bool,
}

/// The inventions DB with its parent matrix (edges source → target = parent → child) [O].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct InventionDb {
    /// Entries in file order.
    pub items: Vec<InventionInfo>,
    /// Parents per entry.
    pub parents: Vec<Vec<usize>>,
}

impl InventionDb {
    /// Index by name, ignoring case ([U] the exe's name matching).
    pub fn find(&self, name: &str) -> Option<usize> {
        self.items.iter().position(|i| i.name.eq_ignore_ascii_case(name))
    }

    /// Validation 0x479080 [O]: building set, level != 0, time >= 0; returns the failing names.
    /// [U] the exe's reaction to a failure.
    pub fn invalid(&self) -> Vec<&str> {
        let bad = |i: &InventionInfo| i.building.is_empty() || i.building_level == 0 || !(i.time >= 0.0);
        self.items.iter().filter(|i| bad(i)).map(|i| i.name.as_str()).collect()
    }
}

/// Inventor update 0x478300 [O]: no change at progress >= 1 (NaN continues); else progress += dt/time
/// rounded to f32, or 1 when |time| <= 1e-5.
pub fn inventor_step(progress: f32, dt: f32, time: f32) -> f32 {
    if progress >= 1.0 {
        progress
    } else if !(time.abs() <= INVENTOR_INSTANT_TIME) {
        st(dt as f64 / time as f64 + progress as f64)
    } else {
        1.0
    }
}

/// An Inventor (0x24 bytes, vt 0x8895d8, ctor 0x478550) [O].
#[derive(Clone, Debug, PartialEq)]
pub struct Inventor {
    /// +4 DB entry.
    pub invention: usize,
    /// +8 building.
    pub building: Option<EntityId>,
    /// +0x10 progress.
    pub progress: f32,
    /// +0x14 payer (0x4b1cf0, [U]).
    pub payer: u32,
    /// +0x18 kingdom.
    pub kingdom: u32,
}

/// Facts CanInvent reads besides the DB (0x642170).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InventCheck {
    /// Cost check 0x4b1220 (economy).
    pub cost_ok: bool,
    /// Building Upgrades+0x208 (0x643600).
    pub upgrade: i64,
}

/// CanInvent 0x642170 [O]: not invented, not in progress, cost ok, all parents invented, and
/// level <= upgrade + 1.
pub fn can_invent(db: &InventionDb, i: usize, check: InventCheck, invented: impl Fn(usize) -> bool, in_progress: bool) -> bool {
    let Some(info) = db.items.get(i) else { return false };
    if invented(i) || in_progress || !check.cost_ok {
        return false;
    }
    db.parents[i].iter().all(|&p| invented(p)) && (info.building_level as i64) <= check.upgrade + 1
}

/// Per-building Laboratory (OnNotify 0x643180) [O].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Laboratory {
    /// Invented entries (+0x24..+0x28, 0x641f70).
    pub invented: Vec<usize>,
    /// Running Inventors; only the front progresses.
    pub queue: VecDeque<Inventor>,
}

impl Laboratory {
    /// IsInvented 0x641f70 [O].
    pub fn is_invented(&self, i: usize) -> bool {
        self.invented.contains(&i)
    }
    /// In progress 0x644200 ([I] queue membership).
    pub fn in_progress(&self, i: usize) -> bool {
        self.queue.iter().any(|q| q.invention == i)
    }
    /// StartInvent 0x642370 (non-global Invent 0x644ec0) [O].
    pub fn start(&mut self, inv: Inventor) {
        self.queue.push_back(inv);
    }
    /// Cancel 0x644950 (CommodityInvention vt[15] 0x444fa0) [O].
    pub fn cancel(&mut self, i: usize) -> Option<Inventor> {
        let p = self.queue.iter().position(|q| q.invention == i)?;
        self.queue.remove(p)
    }
    /// Quant 0x642b50 [O]: the front steps; at progress >= 1 mark invented (0x432180), send 0x6ad168
    /// {name, Building, kingdom} and pop.
    pub fn quant(&mut self, dt: f32, db: &InventionDb, events: &mut Vec<Event>) -> Option<usize> {
        let f = self.queue.front_mut()?;
        f.progress = inventor_step(f.progress, dt, db.items[f.invention].time);
        if f.progress < 1.0 {
            return None;
        }
        let done = self.queue.pop_front().unwrap();
        self.invented.push(done.invention);
        events.push(Event::Invented { name: db.items[done.invention].name.clone(), building: done.building, kingdom: done.kingdom });
        Some(done.invention)
    }
}

/// Global research (Inventions SE: list +0x20, quant 0x645840 / 0x645750; invented per kingdom 0x477f90) [O].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GlobalResearch {
    /// Invented entries by kingdom.
    pub invented: BTreeMap<u32, Vec<usize>>,
    /// Running Inventors.
    pub queue: VecDeque<Inventor>,
}

impl GlobalResearch {
    /// Global Invent 0x644b10 [O]: refuses (the exe throws) when in progress or `can` is false.
    pub fn start(&mut self, inv: Inventor, can: bool) -> bool {
        if !can || self.queue.iter().any(|q| q.invention == inv.invention && q.kingdom == inv.kingdom) {
            return false;
        }
        self.queue.push_back(inv);
        true
    }
    /// Quant: front only; at completion 0x6ad168 then 0x57ffe0 ([U] 0x57ffe0).
    pub fn quant(&mut self, dt: f32, db: &InventionDb, events: &mut Vec<Event>) -> Option<usize> {
        let f = self.queue.front_mut()?;
        f.progress = inventor_step(f.progress, dt, db.items[f.invention].time);
        if f.progress < 1.0 {
            return None;
        }
        let done = self.queue.pop_front().unwrap();
        self.invented.entry(done.kingdom).or_default().push(done.invention);
        events.push(Event::Invented { name: db.items[done.invention].name.clone(), building: done.building, kingdom: done.kingdom });
        Some(done.invention)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> InventionDb {
        let it = |n: &str, l: u8| InventionInfo { name: n.into(), building: "smithy".into(), building_level: l, time: 1.0, ..Default::default() };
        InventionDb { items: vec![it("a", 1), it("b", 2)], parents: vec![vec![], vec![0]] }
    }

    #[test]
    fn inventor_and_lab() {
        assert_eq!(inventor_step(1.0, 0.5, 1.0), 1.0);
        assert_eq!(inventor_step(0.0, 0.5, 1.0), 0.5);
        assert_eq!(inventor_step(0.0, 0.5, 0.0), 1.0);
        let db = db();
        let ck = InventCheck { cost_ok: true, upgrade: 0 };
        let mut lab = Laboratory::default();
        assert!(can_invent(&db, 0, ck, |i| lab.is_invented(i), false));
        assert!(!can_invent(&db, 1, ck, |_| false, false));
        assert!(!can_invent(&db, 1, ck, |_| true, false));
        let inv = |i| Inventor { invention: i, building: None, progress: 0.0, payer: 0, kingdom: 1 };
        lab.start(inv(0));
        lab.start(inv(1));
        let mut ev = vec![];
        assert_eq!(lab.quant(0.5, &db, &mut ev), None);
        assert_eq!(lab.queue[1].progress, 0.0);
        assert_eq!(lab.quant(0.5, &db, &mut ev), Some(0));
        assert!(lab.is_invented(0) && lab.in_progress(1));
        assert_eq!(ev[0].id(), 0x6ad168);
        assert!(db.invalid().is_empty());
    }
}
