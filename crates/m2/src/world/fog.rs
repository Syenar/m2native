//! The fog of war as game state: each kingdom's explored map and the
//! FogVisors that clear it as their owners move (docs/render/fog.md).
//!
//! * A FogVisor (Majesty2.exe `Game::FogVisor`, notify handler 0x59b630)
//!   explores on its first quant and on every NC_Placement notify (0x1c),
//!   which `eEntity::OnPlacementChange` (scene.dll 0x10003940) sends on
//!   every placement change. Explore (0x59b090) marks a disc of
//!   `multi * radius` (0x59b12a) on the map of every kingdom whose relation
//!   to the owner's fatherland is Same or Ally, when the visor is enabled,
//!   and moves the visor's render disc to the owner's position.
//! * The explored map (`M2Fogmap`, 512 x 512 over the map's haze box,
//!   explore 0x4d14a0) never clears, so whatever was seen stays revealed.
//! * Fogged (0x59bda0) asks the map of the player's kingdom; ordinary
//!   entities are hidden where it holds (UsingFog 0x59bba0, VisibleByUser
//!   0x59ba70).
//!
//! The render map (discs drawn every frame, blurred, accumulated) is
//! presentation and lives in `m2_render::fog::FogOfWar`; [`WorldFog::discs`]
//! hands it the visors' discs.

use std::collections::BTreeMap;

use m2_render::fog::{ExploredMap, Rect, VisorDef};

use super::{Ent, Id};

/// `{diplomacyrelation V}` values (Majesty2.exe names at 0x898ae0).
pub const NEUTRAL: u8 = 0;
#[cfg_attr(not(test), allow(dead_code))]
pub const ENEMY: u8 = 1;
pub const ALLY: u8 = 2;
pub const SAME: u8 = 3;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct WorldFog {
    pub rect: Rect,
    /// One explored map per kingdom of `World::kingdoms`.
    maps: Vec<ExploredMap>,
    /// `relation[a][b]` between kingdoms; the diagonal is [`SAME`].
    relation: Vec<Vec<u8>>,
    /// Where each visor last explored: a visor explores again only after its
    /// owner's placement changed (NC_Placement).
    last: BTreeMap<Id, [f32; 2]>,
}

impl WorldFog {
    /// Empty maps over `rect` for kingdoms related by `relation` (square,
    /// one row per kingdom; the diagonal is taken as Same).
    pub fn new(rect: Rect, mut relation: Vec<Vec<u8>>) -> WorldFog {
        let n = relation.len();
        for (i, row) in relation.iter_mut().enumerate() {
            row.resize(n, NEUTRAL);
            row[i] = SAME;
        }
        WorldFog { rect, maps: (0..n).map(|_| ExploredMap::new()).collect(), relation, last: BTreeMap::new() }
    }

    /// Put kingdom `k`'s explored cells back (512 x 512, `ix * 512 + iy`,
    /// non-zero for explored), as a save holds them; the block counters are
    /// counted from the cells.
    pub fn set_cells(&mut self, k: usize, cells: Vec<u8>) {
        const CELLS: usize = m2_render::fog::CELLS;
        if cells.len() != CELLS * CELLS || k >= self.maps.len() {
            return;
        }
        let cells: Vec<u8> = cells.into_iter().map(|c| (c != 0) as u8).collect();
        let mut blocks = vec![0u32; 16 * 16];
        for (i, &c) in cells.iter().enumerate() {
            if c != 0 {
                let (ix, iy) = (i / CELLS, i % CELLS);
                blocks[(ix / 32) * 16 + iy / 32] += 1;
            }
        }
        if let Some(m) = ExploredMap::from_parts(cells, blocks) {
            self.maps[k] = m;
        }
    }

    /// Whether `b` sees what `a` explores: the same kingdom or allies.
    pub fn shares_vision(&self, a: usize, b: usize) -> bool {
        a == b || self.relation.get(a).and_then(|r| r.get(b)).is_some_and(|&v| v == SAME || v == ALLY)
    }

    /// Explore 0x59b090 for a visor of `kingdom` at (x, y).
    pub fn explore(&mut self, kingdom: usize, x: f32, y: f32, r: f32) {
        let rect = self.rect;
        for k in 0..self.maps.len() {
            if self.shares_vision(kingdom, k) {
                self.maps[k].explore(&rect, x, y, r);
            }
        }
    }

    /// Fogged 0x59bda0: (x, y) is unexplored for `kingdom`. False for a
    /// kingdom without a map, as the game answers without one.
    pub fn fogged(&self, kingdom: usize, x: f32, y: f32) -> bool {
        self.maps.get(kingdom).is_some_and(|m| m.fogged(&self.rect, x, y))
    }

    pub fn map(&self, kingdom: usize) -> Option<&ExploredMap> {
        self.maps.get(kingdom)
    }

    /// Explored cells of every kingdom (for the state hash and change checks).
    pub fn counts(&self) -> impl Iterator<Item = u32> + '_ {
        self.maps.iter().map(ExploredMap::count)
    }

    /// One quant of the visors: every enabled visor with a kingdom whose
    /// owner is new or has moved explores at its position. Visors of
    /// entities that are gone are forgotten.
    pub fn update(&mut self, ents: &BTreeMap<Id, Ent>) {
        self.last.retain(|id, _| ents.contains_key(id));
        for (id, e) in ents {
            let (Some(v), Some(k)) = (e.visor, e.kingdom) else { continue };
            let p = [e.pos.x, e.pos.y];
            if self.last.get(id) == Some(&p) {
                continue;
            }
            self.last.insert(*id, p);
            if !v.disabled {
                self.explore(k, p[0], p[1], v.radius);
            }
        }
    }

    /// The render discs the player sees this frame: the visors of kingdoms
    /// sharing vision with `player`, enabled or not (the disc code 0x59b190
    /// does not test the flag), at their owners' positions.
    pub fn discs<'a>(&'a self, ents: &'a BTreeMap<Id, Ent>, player: usize) -> impl Iterator<Item = [f32; 3]> + 'a {
        ents.values().filter_map(move |e| {
            let (v, k): (VisorDef, usize) = (e.visor?, e.kingdom?);
            self.shares_vision(k, player).then_some([e.pos.x, e.pos.y, v.radius])
        })
    }
}

/// The relation matrix of a `.mi` `{"diplomacy" ...}`: `names` are its
/// kingdoms in order, `rel` the lower triangle row by row, (1,0), (2,0),
/// (2,1), ... (Majesty2.exe 0x557310); `find` maps a name to a world kingdom.
pub fn relations(n: usize, names: &[String], rel: &[i64], find: impl Fn(&str) -> Option<usize>) -> Vec<Vec<u8>> {
    let mut out = vec![vec![NEUTRAL; n]; n];
    let idx: Vec<Option<usize>> = names.iter().map(|s| find(s)).collect();
    for row in 1..names.len() {
        for col in 0..row {
            let v = rel.get(row * (row - 1) / 2 + col).copied().unwrap_or(0).clamp(0, 3) as u8;
            if let (Some(a), Some(b)) = (idx[row], idx[col]) {
                out[a][b] = v;
                out[b][a] = v;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect() -> Rect {
        Rect::new([-256.0, -256.0], [256.0, 256.0]).unwrap()
    }

    #[test]
    fn relations_from_the_lower_triangle() {
        let names: Vec<String> = ["a", "b", "c"].iter().map(|s| s.to_string()).collect();
        // (1,0) enemy, (2,0) ally, (2,1) neutral.
        let r = relations(3, &names, &[1, 2, 0], |s| names.iter().position(|n| n == s));
        assert_eq!(r[1][0], ENEMY);
        assert_eq!(r[0][2], ALLY);
        assert_eq!(r[2][1], NEUTRAL);
        let f = WorldFog::new(rect(), r);
        assert!(f.shares_vision(0, 0));
        assert!(f.shares_vision(0, 2) && f.shares_vision(2, 0));
        assert!(!f.shares_vision(0, 1) && !f.shares_vision(1, 2));
    }

    #[test]
    fn explore_reaches_allies_only() {
        let mut f = WorldFog::new(rect(), vec![vec![0, 1, 2], vec![1, 0, 0], vec![2, 0, 0]]);
        assert!(f.fogged(0, 10.0, 10.0) && f.fogged(1, 10.0, 10.0) && f.fogged(2, 10.0, 10.0));
        f.explore(0, 10.0, 10.0, 15.0);
        assert!(!f.fogged(0, 10.0, 10.0));
        assert!(!f.fogged(2, 10.0, 10.0), "allies share the explored map");
        assert!(f.fogged(1, 10.0, 10.0), "enemies do not");
        // 1 cell = 1 m here; the disc reaches 14 m but not 16 m.
        assert!(!f.fogged(0, 24.0, 10.0));
        assert!(f.fogged(0, 26.5, 10.0));
        // Outside the map is always fogged, and an unknown kingdom never.
        assert!(f.fogged(0, 300.0, 0.0));
        assert!(!f.fogged(7, 300.0, 0.0));
    }

    #[test]
    fn explored_cells_never_clear() {
        let mut f = WorldFog::new(rect(), vec![vec![3]]);
        f.explore(0, 0.0, 0.0, 10.0);
        let n = f.counts().next().unwrap();
        assert!(n > 0);
        f.explore(0, 0.0, 0.0, 10.0);
        assert_eq!(f.counts().next().unwrap(), n, "exploring again adds nothing");
        f.explore(0, 50.0, 0.0, 10.0);
        assert!(f.counts().next().unwrap() > n);
        assert!(!f.fogged(0, 0.0, 0.0));
    }
}
