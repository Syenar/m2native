//! Navigation: the path network of a map and the units' path handles.
//!
//! The network is m2-sim's `pnet::Network` (the scene's pather blocks,
//! 10 m grid over the map's world clipper) with the obstacle polygons of the
//! placed entities inserted the way scene.dll inserts them, built with the
//! BSP of `pnet::Network::build`. Paths come from `pquery` (A* over portals,
//! gates relaxed and shortcut), become curves with `curve::CurveBuilder` and
//! are followed with `curve::follow_step`, as `Game::AI::FootMover` does.
//!
//! Not traced here: the terrain regions the game also inserts (water and
//! steep slopes from the land quadtree, scene.dll 0x100faca0); water is kept
//! out of destinations instead. One network (the DEFAULT profile, radius
//! 0.8) serves every unit.

use m2_sim::curve::{self, Controller, CurveBuilder, Seg};
use m2_sim::loco::{FootMover, V2};
use m2_sim::num::Lcg;
use m2_sim::pnet::{Block, Network, Shape};
use m2_sim::pquery::Query;

use m2_game::tasks::movement::bits;

/// `g_pnetGridSize`.
pub const GRID: f32 = 10.0;
/// The DEFAULT pass-ability profile (`set/pp_profiles.set`, network "medium").
pub const PROFILE_RADIUS: f32 = 0.8;
/// Cost of an impassable obstacle for the profile (`-1` in pp_profiles, as stored).
pub const BLOCKED: f32 = 100000.0;
/// The tasks' cost limit (recorded `maxCost`, 100000): a search never
/// crosses an obstacle.
pub const MAX_COST: f32 = 100000.0;

/// The map's network and the terrain it needs.
pub struct Nav {
    pub net: Option<Network>,
    /// Pather clipper: min x, min y, max x, max y.
    pub rect: [f32; 4],
    pub obstacles: usize,
}

/// An obstacle outline in world space, counter-clockwise.
pub struct Outline {
    /// Zone name in the model (`obstacle_l0_`), for the instance's `areadisable`.
    pub name: String,
    pub radius: f32,
    pub verts: Vec<V2>,
}

impl Outline {
    /// The `ePolygon2` vertex records: position and the edge's outward normal.
    fn shape(&self) -> Option<Shape> {
        let n = self.verts.len();
        if n < 3 {
            return None;
        }
        let mut verts = Vec::with_capacity(n);
        for i in 0..n {
            let (p, q) = (self.verts[i], self.verts[(i + 1) % n]);
            let (dx, dy) = (q.x - p.x, q.y - p.y);
            let l = (dx * dx + dy * dy).sqrt();
            if l <= 1e-6 {
                return None;
            }
            verts.push((p, V2::new(dy / l, -dx / l)));
        }
        Some(Shape::Polygon { radius: self.radius, verts })
    }

    /// Area sign (> 0 counter-clockwise).
    pub fn area2(&self) -> f32 {
        let n = self.verts.len();
        (0..n).map(|i| {
            let (a, b) = (self.verts[i], self.verts[(i + 1) % n]);
            a.x * b.y - b.x * a.y
        })
        .sum()
    }
}

impl Nav {
    /// Build over the world clipper `world` with these obstacles.
    pub fn build(world: [f32; 4], pather: [f32; 4], outlines: &[Outline], rng: &mut Lcg) -> Nav {
        let nx = ((world[2] - world[0]) / GRID).ceil().max(1.0) as usize;
        let ny = ((world[3] - world[1]) / GRID).ceil().max(1.0) as usize;
        let mut net = Network {
            size: GRID,
            origin: V2::new(world[0], world[1]),
            nx,
            ny,
            slots: 1,
            obstacles: Vec::new(),
            blocks: vec![Block::default(); nx * ny],
            nodes: Vec::new(),
            portals: Vec::new(),
            margin: PROFILE_RADIUS,
            inflate: PROFILE_RADIUS + 0.005,
            obstacle_free: Vec::new(),
            node_free: Vec::new(),
            portal_free: Vec::new(),
        };
        let mut costs = [0.0f32; 8];
        costs[0] = BLOCKED;
        let mut n = 0;
        for o in outlines {
            let mut o2 = Outline { name: String::new(), radius: o.radius, verts: o.verts.clone() };
            if o2.area2() < 0.0 {
                o2.verts.reverse();
            }
            if let Some(s) = o2.shape() {
                if net.insert_shape(&s, &costs, false).is_some() {
                    n += 1;
                }
            }
        }
        net.build(rng);
        Nav { net: Some(net), rect: pather, obstacles: n }
    }

    /// No network (straight paths only).
    #[cfg(test)]
    pub fn none(pather: [f32; 4]) -> Nav {
        Nav { net: None, rect: pather, obstacles: 0 }
    }

    /// Inside an obstacle (the obstacle the point's leaf belongs to).
    pub fn blocked(&self, p: V2) -> bool {
        let Some(net) = &self.net else { return false };
        let bx = ((p.x - net.origin.x) / net.size).floor() as i64;
        let by = ((p.y - net.origin.y) / net.size).floor() as i64;
        if bx < 0 || by < 0 || bx >= net.nx as i64 || by >= net.ny as i64 {
            return true;
        }
        let b = &net.blocks[net.nx * by as usize + bx as usize];
        b.obstacles.iter().any(|&o| {
            let ob = &net.obstacles[o];
            !ob.disabled() && ob.costs.first().is_some_and(|&c| c >= BLOCKED) && ob.contains(p)
        })
    }

    /// Waypoints from `from` to `to` (both included), or None when no path.
    pub fn path(&self, from: V2, to: V2, radius: f32) -> Option<Vec<V2>> {
        let Some(net) = &self.net else { return Some(vec![from, to]) };
        // Recorded walk queries are all partial with the 100000 limit: the
        // unit walks as close as it can get.
        let q = Query { from, to, rect: self.rect, slot: 0, radius, partial: true, smooth: true, max_cost: MAX_COST };
        let out = net.get_path(&q);
        let gates = out.gates?;
        let mut pts: Vec<V2> = gates
            .iter()
            .rev()
            .map(|g| V2::new((g.t as f64 * g.d.x as f64 + g.p.x as f64) as f32, (g.p.y as f64 + g.d.y as f64 * g.t as f64) as f32))
            .collect();
        pts.dedup_by(|a, b| (a.x - b.x).abs() < 1e-4 && (a.y - b.y).abs() < 1e-4);
        if pts.len() < 2 {
            pts = vec![out.from, out.to];
        }
        Some(pts)
    }
}

/// One move request of a unit (`PathHandle`, docs/simulation.md §2.4).
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone)]
pub struct Move {
    pub handle: u32,
    /// [`bits`]: found, not found, moving, done, failed.
    pub status: u32,
    /// Stop this far from the destination (−1: at it).
    pub stop_dist: f32,
    pub segs: Vec<Seg>,
    pub ctl: Option<Controller>,
    /// Phase 0 (the motionless arming quant) has passed.
    pub armed: bool,
    /// A pure rotation towards this point.
    pub face: Option<V2>,
}

/// The unit's movement state: its FootMover and its current path handle.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone)]
pub struct Motion {
    pub foot: FootMover,
    pub radius: f32,
    pub next: u32,
    pub cur: Option<Move>,
    /// Avoidance offset carried between quants.
    pub offset: V2,
    /// Moved this quant (animation and avoidance).
    pub moving: bool,
}

impl Motion {
    pub fn new(foot: FootMover) -> Motion {
        Motion { foot, radius: PROFILE_RADIUS, next: 1, cur: None, offset: V2::new(0.0, 0.0), moving: false }
    }

    fn handle(&mut self) -> u32 {
        let h = self.next;
        self.next = self.next.wrapping_add(1).max(1);
        h
    }

    /// FindPath + BuildLocomotion: a curve from `pos` (facing `fwd`) to `dest`.
    pub fn walk(&mut self, nav: &Nav, pos: V2, fwd: V2, dest: V2, stop_dist: f32, dest_ok: bool) -> u32 {
        let handle = self.handle();
        // The new curve starts where the unit stands, avoidance offset
        // included, so the offset starts again from zero ([I]: not traced).
        self.offset = V2::new(0.0, 0.0);
        let mut m = Move { handle, status: 0, stop_dist, segs: Vec::new(), ctl: None, armed: false, face: None };
        let pts = if dest_ok { nav.path(pos, dest, self.radius) } else { None };
        match pts {
            None => m.status = bits::NOT_FOUND | bits::FAILED,
            Some(mut pts) => {
                pts[0] = pos;
                let len: f32 = pts.windows(2).map(|w| dist(w[0], w[1])).sum();
                if len <= 0.1 {
                    m.status = bits::FOUND | bits::DONE;
                } else {
                    let mut b = CurveBuilder::new(pts.clone(), self.foot.r_min, self.foot.r);
                    // useDir: the unit's facing is within 90° of the first leg.
                    let leg = V2::new(pts[1].x - pts[0].x, pts[1].y - pts[0].y);
                    if leg.x * fwd.x + leg.y * fwd.y > 0.0 {
                        b.start_dir = Some(fwd);
                    }
                    b.build_rotors();
                    b.clean_rotors();
                    let mut segs = curve::create(&b);
                    curve::build(&mut segs);
                    let ctl = Controller::new(&segs);
                    if ctl.total <= 0.1 || !ctl.total.is_finite() {
                        m.status = bits::FOUND | bits::DONE;
                    } else {
                        m.status = bits::FOUND;
                        m.segs = segs;
                        m.ctl = Some(ctl);
                    }
                }
            }
        }
        self.cur = Some(m);
        handle
    }

    pub fn rotate(&mut self, point: V2) -> u32 {
        let handle = self.handle();
        self.cur = Some(Move { handle, status: bits::FOUND, stop_dist: -1.0, segs: Vec::new(), ctl: None, armed: false, face: Some(point) });
        handle
    }

    pub fn status(&self, h: u32) -> u32 {
        match &self.cur {
            Some(m) if m.handle == h => m.status,
            _ => bits::FAILED,
        }
    }

    pub fn stop(&mut self, h: u32) {
        if self.cur.as_ref().is_some_and(|m| m.handle == h) {
            self.cur = None;
        }
    }

    /// One quant of `MoveStep`: arm, turn on the spot towards the path, or
    /// follow it. Returns the new position and facing.
    pub fn step(&mut self, pos: V2, fwd: V2, delta: f32, normal: (f32, f32)) -> (V2, V2) {
        self.moving = false;
        let Some(m) = self.cur.as_mut() else { return (pos, fwd) };
        if m.status & (bits::DONE | bits::FAILED | bits::NOT_FOUND) != 0 {
            return (pos, fwd);
        }
        let turn = self.foot.turn_step(delta);
        if let Some(face) = m.face {
            let want = V2::new(face.x - pos.x, face.y - pos.y);
            let err = curve::heading_change(fwd, want) as f32;
            if want.x == 0.0 && want.y == 0.0 || err.abs() <= 1f32.to_radians() {
                m.status = (m.status & !bits::MOVING) | bits::DONE;
                return (pos, fwd);
            }
            m.status |= bits::MOVING;
            return (pos, rotate(fwd, err.clamp(-turn, turn)));
        }
        let Some(ctl) = m.ctl.as_mut() else {
            m.status |= bits::DONE;
            return (pos, fwd);
        };
        if !m.armed {
            m.armed = true;
            m.status |= bits::MOVING;
            return (pos, fwd);
        }
        let tan = ctl.tangent(&m.segs);
        let err = curve::heading_change(fwd, tan) as f32;
        if ctl.seg == 0 && ctl.t == 0.0 && err.abs() > turn {
            return (pos, rotate(fwd, err.clamp(-turn, turn)));
        }
        let side = V2::new(-fwd.y, fwd.x);
        let s = curve::follow_step(ctl, &m.segs, self.foot.cur_speed, delta, normal, fwd, side, self.offset);
        self.moving = true;
        let arrived = m.stop_dist > 0.0 && ctl.to_end() <= m.stop_dist;
        if ctl.is_end(&m.segs) || arrived {
            m.status = (m.status & !bits::MOVING) | bits::DONE;
        }
        (s.pos, s.fwd)
    }
}

pub fn dist(a: V2, b: V2) -> f32 {
    ((a.x - b.x).powi(2) + (a.y - b.y).powi(2)).sqrt()
}

pub fn rotate(v: V2, a: f32) -> V2 {
    let (s, c) = a.sin_cos();
    let r = V2::new(c * v.x - s * v.y, s * v.x + c * v.y);
    let l = (r.x * r.x + r.y * r.y).sqrt().max(1e-9);
    V2::new(r.x / l, r.y / l)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(cx: f32, cy: f32, h: f32) -> Outline {
        Outline { name: String::new(), radius: 0.0, verts: vec![V2::new(cx - h, cy - h), V2::new(cx + h, cy - h), V2::new(cx + h, cy + h), V2::new(cx - h, cy + h)] }
    }

    #[test]
    fn paths_go_around_an_obstacle() {
        let mut rng = Lcg::new(1);
        let nav = Nav::build([0.0, 0.0, 100.0, 100.0], [0.0, 0.0, 100.0, 100.0], &[square(50.0, 50.0, 10.0)], &mut rng);
        assert_eq!(nav.obstacles, 1);
        assert!(nav.blocked(V2::new(50.0, 50.0)));
        assert!(!nav.blocked(V2::new(20.0, 20.0)));
        let p = nav.path(V2::new(30.0, 50.0), V2::new(70.0, 50.0), PROFILE_RADIUS).expect("a path");
        assert!(p.len() >= 3, "{p:?}");
        for w in &p {
            assert!(!nav.blocked(*w), "{w:?} inside");
        }
    }

    #[test]
    fn a_unit_walks_to_its_destination() {
        let nav = Nav::none([0.0, 0.0, 100.0, 100.0]);
        let mut m = Motion::new(FootMover::new([3.0, 3.0, 1.5], 300.0, 2.0, true));
        let (mut pos, mut fwd) = (V2::new(10.0, 10.0), V2::new(1.0, 0.0));
        let h = m.walk(&nav, pos, fwd, V2::new(20.0, 10.0), -1.0, true);
        for _ in 0..200 {
            (pos, fwd) = m.step(pos, fwd, 0.05, (0.0, 0.0));
        }
        assert_ne!(m.status(h) & bits::DONE, 0);
        assert!(dist(pos, V2::new(20.0, 10.0)) < 0.01, "{pos:?}");
        let _ = fwd;
    }
}
