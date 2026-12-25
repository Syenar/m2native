//! `Game::BuildingSpawnPlaceFinder` (scene extender vt 0x8b27b4, static info
//! 0xad8504): queued searches for a free building spot around a point.
//! Quant (vt+0x24) 0x685110 runs in scene bucket {1,0} (QuantInfo 0x542830).

use super::{KingdomId, PlaceWorld, ProbeId};
use m2_sim::num::{st, Lcg};

/// pi/180 as stored at 0x8b2738 and 0x8851dc.
pub const DEG2RAD: f32 = f32::from_bits(0x3c8e_fa35);
/// 1/360 at 0x8b2894: spiral radius in cells per degree of turn.
pub const PER_TURN: f32 = f32::from_bits(0x3b36_0b61);
/// 5/11 at 0x8b2890: the search box is the middle 10/11 of the map clipper.
pub const HALF_SPAN: f32 = f32::from_bits(0x3ee8_ba2e);
/// Spiral table size (StackArray<0x790>, 0x685b74).
pub const TABLE_CELLS: usize = 0x790;
/// Requests per queue (StackArray<16>, 0x6852a0).
pub const QUEUE_CAP: usize = 16;

/// Console settings of the finder (none is in the shipped m2gameconst.con).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FinderSettings {
    /// m2BSPFCellSize: value 0xad0bc0, compiled default 3.0 (0x870845).
    pub cell_size: f32,
    /// m2BSPFRandomParts: value 0xad0bf0, default 3.0 (0x870895).
    pub random_parts: f32,
    /// m2ShowDebugBSPF: value 0xad0b60, default false (0x87079f): 1 candidate a quant and a visible probe.
    pub debug: bool,
}

impl Default for FinderSettings {
    fn default() -> FinderSettings {
        FinderSettings { cell_size: 3.0, random_parts: 3.0, debug: false }
    }
}

/// Cell offsets tried around the origin (0xad0bf8 for queue A, 0xad4880 for B).
/// The game builds each once per process and reshuffles it in place on every
/// request, so the order carries over between requests (and maps).
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct SpiralTable {
    /// (dx, dy) cells, unique.
    pub cells: Vec<(i32, i32)>,
}

impl SpiralTable {
    /// 0x685b70: r = 0, 0.5, 1 ...; cell = (floor(r cos(r deg) / 360), floor(sin(f32(r deg)) r / 360)),
    /// kept if new, until 1936 cells. The cos uses the unrounded angle, the sin the f32 one.
    pub fn build() -> SpiralTable {
        let c1 = DEG2RAD as f64;
        let c2 = PER_TURN as f64;
        let mut cells: Vec<(i32, i32)> = Vec::with_capacity(TABLE_CELLS);
        let mut r: f32 = 0.0;
        while cells.len() < TABLE_CELLS {
            let rf = r as f64;
            let ang = c1 * rf;
            let dx = ((rf * ang.cos()) * c2).floor() as i32;
            let dy = (((ang as f32) as f64).sin() * rf * c2).floor() as i32;
            if !cells.contains(&(dx, dy)) {
                cells.push((dx, dy));
            }
            r = st(rf + 0.5);
        }
        SpiralTable { cells }
    }

    /// 0x685bf4: `parts` segments of trunc(len / parts) cells (the tail past
    /// parts*len is never moved), each MSVC `random_shuffle`d: for i in 1..n swap(i, draw % (i + 1)).
    pub fn shuffle(&mut self, parts: f32, rng: &mut Lcg) {
        let n = self.cells.len() as u32;
        let parts = parts as f64;
        if !(parts > 0.0) {
            return;
        }
        let seg = (n as f64 / parts).trunc() as i64 as u32;
        let mut start: u32 = 0;
        let mut k: u32 = 0;
        loop {
            let a = if start == 0 { 0 } else { start.min(n) };
            let mut b = start.wrapping_add(seg);
            if b != 0 && b >= n {
                b = n;
            }
            if a < b {
                let v = &mut self.cells[a as usize..b as usize];
                for i in 1..v.len() {
                    let m = (i + 1) as u32;
                    let j = ((rng.next_raw() >> 8) % m) % m;
                    v.swap(i, j as usize);
                }
            }
            start = start.wrapping_add(seg);
            k += 1;
            if !((k as f64) < parts) {
                break;
            }
        }
    }
}

/// 0x685abe: fixed probe turn, f32(deg * pi/180).
pub fn fixed_turn_angle(deg: f32) -> f32 {
    st(deg as f64 * DEG2RAD as f64)
}

/// 0x49e3c0: random building turn from one synced draw `r24 = s >> 8`:
/// f32((t - r24 * t * 2^-23) * pi/180), uniform in (-t, t] degrees.
pub fn rand_turn_angle(t: f32, r24: u32) -> f32 {
    let t = t as f64;
    let x = (r24 as f64 * t) * (1.0 / 8_388_608.0);
    st((t - x) * DEG2RAD as f64)
}

/// Turn a direction in the xy plane: c, s = f32 cos/sin of `ang`, then
/// (f32(c dx - s dy), f32(s dx + c dy), 0) (0x49e447, 0x685ade).
pub fn rotate_dir(dir: [f32; 3], ang: f32) -> [f32; 3] {
    let c = st((ang as f64).cos()) as f64;
    let s = st((ang as f64).sin()) as f64;
    let (dx, dy) = (dir[0] as f64, dir[1] as f64);
    [st(c * dx - s * dy), st(s * dx + c * dy), 0.0]
}

/// Arguments of one search (0x6852a0).
#[derive(Debug, Clone, PartialEq)]
pub struct PlaceArgs<'a, C> {
    /// Building raw (probe and result).
    pub raw: &'a str,
    /// Search origin.
    pub origin: [f32; 3],
    /// Free radius (`Remoutness`).
    pub remoutness: f32,
    /// Who gets the result.
    pub callback: C,
    /// Kingdom for the placement test.
    pub kingdom: KingdomId,
    /// Queue B / table 0xad4880 / std RNG (spawning always uses A).
    pub alt: bool,
    /// `Rand turn`: the probe is turned by +this many degrees.
    pub rand_turn: f32,
}

/// One queued search (0x70-byte object, ctor 0x6859b0).
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub struct PlaceRequest<C> {
    /// Origin (+0x00).
    pub origin: [f32; 3],
    /// Raw (+0x0c).
    pub raw: String,
    /// Callback (+0x30).
    pub callback: C,
    /// Kingdom (+0x3c descriptor).
    pub kingdom: KingdomId,
    /// Remoutness (+0x48).
    pub remoutness: f32,
    /// Queue B flag (+0x6c).
    pub alt: bool,
    /// Next table index (+0x2c).
    pub cursor: u32,
    /// Finished (+0x34).
    pub done: bool,
    /// Probe entity (+0x28).
    pub probe: Option<ProbeId>,
    /// Search box [min x, min y, max x, max y] (+0x64, +0x68, +0x5c, +0x60).
    pub bounds: [f32; 4],
    /// Rand turn used for the probe.
    pub rand_turn: f32,
}

/// A finished search: the callback's vt[1](raw, pos) (City: 0x68fe30).
#[derive(Debug, Clone, PartialEq)]
pub struct Delivery<C> {
    /// Callback of the request.
    pub callback: C,
    /// Raw of the request.
    pub raw: String,
    /// Found point, or the origin when nothing was found; z = land altitude.
    pub pos: [f32; 3],
}

/// The finder: two FIFO queues (A +0x10 first, B +0x54) and their tables.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub struct PlaceFinder<C> {
    /// Queue A (alt = false).
    pub queue_a: Vec<PlaceRequest<C>>,
    /// Queue B (alt = true).
    pub queue_b: Vec<PlaceRequest<C>>,
    /// Table of queue A (built on first use, flag 0xad0b30).
    pub table_a: Option<SpiralTable>,
    /// Table of queue B (flag 0xad0b31).
    pub table_b: Option<SpiralTable>,
}

impl<C> Default for PlaceFinder<C> {
    fn default() -> Self {
        PlaceFinder { queue_a: Vec::new(), queue_b: Vec::new(), table_a: None, table_b: None }
    }
}

impl<C: Clone> PlaceFinder<C> {
    /// Empty finder (fresh process: tables not built).
    pub fn new() -> Self {
        Self::default()
    }

    /// 0x6852a0: queue a search; a full queue (16) drops it with no draws.
    /// Builds the probe (turned by +rand_turn, hidden), the table if needed,
    /// reshuffles it (queue A: synced `rng`, 1932 draws with the defaults;
    /// queue B: `rng_std`), and the box from the clipper. Making the probe
    /// (0x545010, [`PlaceWorld::probe_create`]) can itself draw `xRnd::std`
    /// before the reshuffle (seen at run time, tests/oracle_finder.rs); it
    /// never drew the synced generator.
    pub fn add<W: PlaceWorld + ?Sized>(&mut self, a: PlaceArgs<'_, C>, s: &FinderSettings, rng: &mut Lcg, rng_std: &mut Lcg, world: &mut W) -> bool {
        let len = if a.alt { self.queue_b.len() } else { self.queue_a.len() };
        if len >= QUEUE_CAP {
            return false;
        }
        let req = self.request(a, s, rng, rng_std, world);
        if req.alt {
            self.queue_b.push(req);
        } else {
            self.queue_a.push(req);
        }
        true
    }

    /// 0x685370: one search run to its end at once, outside the queues
    /// (the RandomizationManager's placements 0x411cc0): the request is
    /// built as [`Self::add`] builds it (ctor 0x6859b0, the table reshuffled),
    /// then stepped (0x684e00) until it delivers; the found point, or the
    /// origin, with z the land altitude.
    pub fn place_now<W: PlaceWorld + ?Sized>(&mut self, a: PlaceArgs<'_, C>, s: &FinderSettings, rng: &mut Lcg, rng_std: &mut Lcg, world: &mut W) -> [f32; 3] {
        let mut req = self.request(a, s, rng, rng_std, world);
        let tab = if req.alt { &self.table_b } else { &self.table_a };
        let cells: &[(i32, i32)] = tab.as_ref().map_or(&[], |t| t.cells.as_slice());
        loop {
            if let Some(d) = step(&mut req, cells, s, world) {
                return d.pos;
            }
        }
    }

    /// The request ctor 0x6859b0.
    fn request<W: PlaceWorld + ?Sized>(&mut self, a: PlaceArgs<'_, C>, s: &FinderSettings, rng: &mut Lcg, rng_std: &mut Lcg, world: &mut W) -> PlaceRequest<C> {
        let clip = world.clipper();
        let (x0, y0, x1, y1) = (clip[0] as f64, clip[1] as f64, clip[2] as f64, clip[3] as f64);
        let (w, h) = (st(x1 - x0) as f64, st(y1 - y0) as f64);
        let (cx, cy) = (st((x0 + x1) * 0.5) as f64, st((y1 + y0) * 0.5) as f64);
        let probe = world.probe_create(a.raw);
        if let Some(p) = probe {
            if a.rand_turn != 0.0 {
                world.probe_turn(p, fixed_turn_angle(a.rand_turn));
            }
            if !s.debug {
                world.probe_hide(p);
            }
        }
        let table = if a.alt { &mut self.table_b } else { &mut self.table_a };
        let t = table.get_or_insert_with(SpiralTable::build);
        if a.alt {
            t.shuffle(s.random_parts, rng_std);
        } else {
            t.shuffle(s.random_parts, rng);
        }
        let k = HALF_SPAN as f64;
        let bounds = [st(cx - w * k), st(cy - h * k), st(w.abs() * k + cx), st(h.abs() * k + cy)];
        PlaceRequest {
            origin: a.origin,
            raw: a.raw.to_string(),
            callback: a.callback,
            kingdom: a.kingdom,
            remoutness: a.remoutness,
            alt: a.alt,
            cursor: 0,
            done: false,
            probe,
            bounds,
            rand_turn: a.rand_turn,
        }
    }

    /// 0x685110: work on the head of queue A (else B): remove it if done,
    /// else one step 0x684e00 (origin first, then 25 table cells; past the
    /// table end it gives up and delivers the origin).
    pub fn quant<W: PlaceWorld + ?Sized>(&mut self, s: &FinderSettings, world: &mut W) -> Option<Delivery<C>> {
        let PlaceFinder { queue_a, queue_b, table_a, table_b } = self;
        let q = if !queue_a.is_empty() {
            queue_a
        } else if !queue_b.is_empty() {
            queue_b
        } else {
            return None;
        };
        if q[0].done {
            q.remove(0);
            return None;
        }
        let r = &mut q[0];
        let tab = if r.alt { &*table_b } else { &*table_a };
        let cells: &[(i32, i32)] = match tab {
            Some(t) => t.cells.as_slice(),
            None => &[],
        };
        step(r, cells, s, world)
    }
}

/// 0x684eb8 clamp on the unrounded value: <= lo -> lo, < hi (or NaN) -> f32(v), else hi.
fn clamp(v: f64, lo: f32, hi: f32) -> f32 {
    if v < lo as f64 || v == lo as f64 {
        lo
    } else if v < hi as f64 || v.is_nan() {
        st(v)
    } else {
        hi
    }
}

fn step<C: Clone, W: PlaceWorld + ?Sized>(r: &mut PlaceRequest<C>, cells: &[(i32, i32)], s: &FinderSettings, world: &mut W) -> Option<Delivery<C>> {
    if r.done {
        return None;
    }
    if r.cursor == 0 && fits(r, r.origin, world) {
        let o = r.origin;
        return Some(finish(r, o, world));
    }
    let per: i32 = if s.debug { 1 } else { 25 };
    let start = r.cursor as i32;
    let cell = s.cell_size as f64;
    let mut i = start;
    while i < start + per {
        if (i as u32) >= cells.len() as u32 {
            // "Can not spawn building <raw> by BSPF cause place not found!" (0x684f62)
            let o = r.origin;
            return Some(finish(r, o, world));
        }
        let (dx, dy) = cells[i as usize];
        let x = clamp(dx as f64 * cell + r.origin[0] as f64, r.bounds[0], r.bounds[2]);
        let y = clamp(dy as f64 * cell + r.origin[1] as f64, r.bounds[1], r.bounds[3]);
        // the game leaves the candidate z uninitialised [U]
        let cand = [x, y, 0.0];
        if fits(r, cand, world) {
            return Some(finish(r, cand, world));
        }
        i += 1;
    }
    r.cursor = (start + per) as u32;
    None
}

/// 0x684ca0: probe fits, no building OBB and no sewer within Remoutness.
fn fits<C, W: PlaceWorld + ?Sized>(r: &PlaceRequest<C>, pos: [f32; 3], world: &mut W) -> bool {
    let Some(p) = r.probe else { return false };
    if !world.probe_fits(p, pos, r.kingdom) || !world.probe_allowed(&r.raw, pos, fixed_turn_angle(r.rand_turn)) {
        return false;
    }
    let xy = [pos[0], pos[1]];
    world.buildings_touching(xy, r.remoutness) as u64 + world.sewers_within(xy, r.remoutness) as u64 == 0
}

/// 0x684d40: done, delete the probe, z = land altitude, deliver.
fn finish<C: Clone, W: PlaceWorld + ?Sized>(r: &mut PlaceRequest<C>, pos: [f32; 3], world: &mut W) -> Delivery<C> {
    r.done = true;
    if let Some(p) = r.probe.take() {
        world.probe_destroy(p);
    }
    let z = world.land_altitude([pos[0], pos[1]]);
    Delivery { callback: r.callback.clone(), raw: r.raw.clone(), pos: [pos[0], pos[1], z] }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Flat {
        fit_x: f32,
    }

    impl PlaceWorld for Flat {
        fn clipper(&self) -> [f32; 4] {
            [0.0, 0.0, 110.0, 110.0]
        }
        fn probe_create(&mut self, _raw: &str) -> Option<ProbeId> {
            Some(1)
        }
        fn probe_turn(&mut self, _p: ProbeId, _a: f32) {}
        fn probe_hide(&mut self, _p: ProbeId) {}
        fn probe_fits(&mut self, _p: ProbeId, pos: [f32; 3], _k: KingdomId) -> bool {
            pos[0] >= self.fit_x
        }
        fn probe_destroy(&mut self, _p: ProbeId) {}
        fn buildings_touching(&self, _xy: [f32; 2], _r: f32) -> u32 {
            0
        }
        fn sewers_within(&self, _xy: [f32; 2], _r: f32) -> u32 {
            0
        }
        fn land_altitude(&self, _xy: [f32; 2]) -> f32 {
            2.5
        }
    }

    #[test]
    fn spiral_table() {
        let t = SpiralTable::build();
        assert_eq!(t.cells.len(), TABLE_CELLS);
        assert_eq!(&t.cells[..5], &[(0, 0), (-1, 0), (-1, -1), (0, -1), (1, 0)], "{:?}", &t.cells[..12]);
        let mut u = t.cells.clone();
        u.sort();
        u.dedup();
        assert_eq!(u.len(), TABLE_CELLS);
        let r = t.cells.iter().map(|c| c.0.abs().max(c.1.abs())).max().unwrap();
        assert!(r <= 30, "{r}");
    }

    #[test]
    fn shuffle_draws() {
        let base = SpiralTable::build();
        let mut t = base.clone();
        let mut rng = Lcg::new(7);
        t.shuffle(3.0, &mut rng);
        assert_eq!(rng.counter, 3 * 644);
        assert_eq!(t.cells[1935], base.cells[1935]);
        let (mut a, mut b) = (t.cells.clone(), base.cells.clone());
        a.sort();
        b.sort();
        assert_eq!(a, b);
    }

    #[test]
    fn angles() {
        assert_eq!(rand_turn_angle(50.0, 1 << 23), 0.0);
        assert_eq!(rand_turn_angle(0.0, 12345), 0.0);
        assert_eq!(rand_turn_angle(50.0, 0), fixed_turn_angle(50.0));
        assert_eq!(rotate_dir([1.0, 0.0, 0.0], 0.0), [1.0, 0.0, 0.0]);
    }

    #[test]
    fn search_fail_and_find() {
        let s = FinderSettings::default();
        let mut f: PlaceFinder<u8> = PlaceFinder::new();
        let (mut rng, mut rs) = (Lcg::new(1), Lcg::new(2));
        let mut w = Flat { fit_x: 1000.0 };
        let args = |cb: u8| PlaceArgs { raw: "hut", origin: [50.0, 50.0, 0.0], remoutness: 8.0, callback: cb, kingdom: 1, alt: false, rand_turn: 0.0 };
        assert!(f.add(args(7), &s, &mut rng, &mut rs, &mut w));
        assert_eq!(rng.counter, 1932);
        assert_eq!(rs.counter, 0);
        assert_eq!(f.queue_a[0].bounds[2], 105.0);
        let mut quants = 0;
        let d = loop {
            quants += 1;
            if let Some(d) = f.quant(&s, &mut w) {
                break d;
            }
        };
        assert_eq!((quants, d.callback, d.pos), (78, 7, [50.0, 50.0, 2.5]));
        assert!(f.quant(&s, &mut w).is_none());
        assert!(f.queue_a.is_empty());
        w.fit_x = 51.0;
        assert!(f.add(args(8), &s, &mut rng, &mut rs, &mut w));
        let d = f.quant(&s, &mut w).expect("a cell with dx >= 1 in the first 25");
        assert!(d.pos[0] >= 53.0 && (d.pos[0] - 50.0) % 3.0 == 0.0, "{:?}", d.pos);
        for i in 0..16u8 {
            let ok = f.add(args(i), &s, &mut rng, &mut rs, &mut w);
            assert_eq!(ok, i < 15, "{i}");
        }
    }
}
