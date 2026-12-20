//! Unit avoidance (Majesty2.exe 0x41f760), run by `FollowPath` after a unit
//! is placed. See docs/simulation.md §2.7.
//!
//! A moving unit keeps a 2-D `offset` from its path; it is placed at path
//! position + offset. Each quant it looks at the movers within 2.0 of its new
//! position (spatial mask 0x80, itself excluded, only movers with the avoid
//! flag at +0x20):
//!
//! * A standing neighbour touched by the step `old -> new`
//!   (`SqrDistance(segment, E) <= (rS + rE)^2`) is pushed sideways by
//!   `dir * delta` (1 m/s), if that spot is free, and the unit's offset moves
//!   the other way by the same amount, whether or not the push happened.
//! * A moving neighbour adds `dir(new - E) * rS / max(|new - E|, 0.1)` to the
//!   repulsion `rep`.
//!
//! With no repulsion the offset relaxes toward zero. `rep` is capped at 4,
//! then `offset += rep * delta`, capped at `4 * rS`.

use crate::loco::V2;
use crate::num::st;

/// `Vec2::I`, the fallback direction for a zero-length vector.
const I: (f64, f64) = (1.0, 0.0);
const EPS: f64 = 1e-5;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Neighbour {
    pub pos: V2,
    /// Pather profile radius (0x4213d0; 1e-4 without a profile).
    pub radius: f32,
    /// The neighbour's mover reports moving (vtable +0x74).
    pub moving: bool,
}

/// What a call changed.
#[derive(Debug, Clone, PartialEq)]
pub struct Avoidance {
    pub offset: V2,
    /// Standing neighbours pushed: (index into `neighbours`, new position).
    pub pushed: Vec<(usize, V2)>,
}

/// `(v / |v|, |v|)`, or `(I, 0)` when `|v|^2 <= 1e-5`.
fn unit(x: f64, y: f64) -> ((f64, f64), f64) {
    let l2 = x * x + y * y;
    if l2 <= EPS {
        (I, 0.0)
    } else {
        let l = l2.sqrt();
        let k = 1.0 / l;
        ((k * x, k * y), l)
    }
}

/// Squared distance from point `p` to segment `a -> b`.
fn sqr_distance(a: (f64, f64), b: (f64, f64), p: (f64, f64)) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let l2 = dx * dx + dy * dy;
    let t = if l2 > 0.0 { (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / l2).clamp(0.0, 1.0) } else { 0.0 };
    let (qx, qy) = (a.0 + dx * t - p.0, a.1 + dy * t - p.1);
    qx * qx + qy * qy
}

/// One avoidance step for a unit of radius `rs` that moved `old -> new`.
/// `neighbours` must already be the movers within 2.0 of `new`, without the
/// unit itself. `blocked` says whether a pushed neighbour's spot is blocked.
pub fn avoid(rs: f32, old: V2, new: V2, offset: V2, neighbours: &[Neighbour], delta: f32, blocked: impl Fn(V2) -> bool) -> Avoidance {
    let rs64 = rs as f64;
    let dt = delta as f64;
    let (o, n) = ((old.x as f64, old.y as f64), (new.x as f64, new.y as f64));
    let (mut off_x, mut off_y) = (offset.x, offset.y);
    let (mut rep_x, mut rep_y) = (0.0f32, 0.0f32);
    let mut pushed = Vec::new();

    for (i, e) in neighbours.iter().enumerate() {
        let ep = (e.pos.x as f64, e.pos.y as f64);
        if !e.moving {
            let reach = st((rs64 + e.radius as f64) * (rs64 + e.radius as f64)) as f64;
            let d2 = st(sqr_distance(o, n, ep)) as f64;
            #[allow(clippy::neg_cmp_op_on_partial_ord)] // NaN counts as out of reach
            if !(d2 <= reach) {
                continue;
            }
            // No motion: straight away from the unit, no sign test. Otherwise
            // perpendicular to the step, turned toward the neighbour.
            let dir = if old == new {
                unit(ep.0 - o.0, ep.1 - o.1).0
            } else {
                let mut d = unit(n.1 - o.1, -(n.0 - o.0)).0;
                if (ep.0 - o.0) * d.0 + (ep.1 - o.1) * d.1 < 0.0 {
                    d = (-d.0, -d.1);
                }
                d
            };
            let (px, py) = (st(dt * dir.0), st(dir.1 * dt));
            let to = V2::new(st(px as f64 + ep.0), st(ep.1 + py as f64));
            if !blocked(to) {
                pushed.push((i, to));
            }
            off_x = st(off_x as f64 - px as f64);
            off_y = st(off_y as f64 - py as f64);
        } else {
            let (d, l) = unit(n.0 - ep.0, n.1 - ep.1);
            let k = rs64 / l.max(0.1);
            rep_x = st(d.0 * k + rep_x as f64);
            rep_y = st(d.1 * k + rep_y as f64);
        }
    }

    if (rep_x.abs() as f64) <= EPS && (rep_y.abs() as f64) <= EPS {
        let (u, l) = unit(off_x as f64, off_y as f64);
        if rs64 + rs64 < l {
            rep_x = st(rep_x as f64 - u.0);
            rep_y = st(rep_y as f64 - u.1);
        } else {
            let s = -(l / (rs64 + rs64)).sqrt();
            rep_x = st(u.0 * s + rep_x as f64);
            rep_y = st(u.1 * s + rep_y as f64);
        }
    }
    let r2 = rep_x as f64 * rep_x as f64 + rep_y as f64 * rep_y as f64;
    if 16.0 < r2 {
        let k = 4.0 / r2.sqrt();
        rep_x = st(k * rep_x as f64);
        rep_y = st(k * rep_y as f64);
    }
    off_x = st(dt * rep_x as f64 + off_x as f64);
    off_y = st(off_y as f64 + dt * rep_y as f64);
    let cap = rs64 * 4.0;
    let o2 = off_x as f64 * off_x as f64 + off_y as f64 * off_y as f64;
    if cap * cap < o2 {
        let k = cap / o2.sqrt();
        off_x = st(off_x as f64 * k);
        off_y = st(k * off_y as f64);
    }
    Avoidance { offset: V2::new(off_x, off_y), pushed }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FREE: fn(V2) -> bool = |_| false;

    #[test]
    fn alone_with_no_offset_stays_put() {
        let a = avoid(0.5, V2::new(0.0, 0.0), V2::new(0.1, 0.0), V2::new(0.0, 0.0), &[], 0.05, FREE);
        assert_eq!(a.offset, V2::new(0.0, 0.0));
        assert!(a.pushed.is_empty());
    }

    #[test]
    fn small_offset_relaxes_by_sqrt_rule() {
        // |offset| = 0.5 <= 2 rS = 1: rep = -u * sqrt(0.5 / 1)
        let a = avoid(0.5, V2::new(0.0, 0.0), V2::new(0.1, 0.0), V2::new(0.5, 0.0), &[], 0.1, FREE);
        let want = 0.5 - 0.1 * (0.5f64).sqrt();
        assert!((a.offset.x as f64 - want).abs() < 1e-6);
        assert_eq!(a.offset.y, 0.0);
    }

    #[test]
    fn large_offset_relaxes_at_one_metre_per_second() {
        let a = avoid(0.5, V2::new(0.0, 0.0), V2::new(0.1, 0.0), V2::new(0.0, 1.5), &[], 0.1, FREE);
        assert!((a.offset.y - 1.4).abs() < 1e-6);
    }

    #[test]
    fn standing_neighbour_is_pushed_sideways() {
        let n = [Neighbour { pos: V2::new(0.5, 0.3), radius: 0.5, moving: false }];
        let a = avoid(0.5, V2::new(0.0, 0.0), V2::new(1.0, 0.0), V2::new(0.0, 0.0), &n, 0.1, FREE);
        // perpendicular to +x is (0, -1), flipped toward the neighbour: (0, 1)
        assert_eq!(a.pushed, vec![(0, V2::new(0.5, 0.4))]);
        // offset -= push, then relaxes back with rep = -u * sqrt(0.1)
        let want = -0.1 + 0.1 * (0.1f64).sqrt();
        assert!((a.offset.y as f64 - want).abs() < 1e-6, "{:?}", a.offset);
    }

    #[test]
    fn blocked_push_still_moves_the_offset() {
        let n = [Neighbour { pos: V2::new(0.5, 0.3), radius: 0.5, moving: false }];
        let a = avoid(0.5, V2::new(0.0, 0.0), V2::new(1.0, 0.0), V2::new(0.0, 0.0), &n, 0.1, |_| true);
        assert!(a.pushed.is_empty());
        assert!(a.offset.y < 0.0);
    }

    #[test]
    fn moving_neighbour_repels_and_rep_caps_at_four() {
        let n = [Neighbour { pos: V2::new(1.0, 0.0), radius: 0.5, moving: true }];
        // |new - E| = 1: rep = (-1, 0) * 0.5
        let a = avoid(0.5, V2::new(0.0, 0.0), V2::new(0.0, 0.0), V2::new(0.0, 0.0), &n, 0.1, FREE);
        assert!((a.offset.x + 0.05).abs() < 1e-7);
        // very close: rS / 0.1 = 5, capped to 4
        let n = [Neighbour { pos: V2::new(0.01, 0.0), radius: 0.5, moving: true }];
        let a = avoid(0.5, V2::new(0.0, 0.0), V2::new(0.0, 0.0), V2::new(0.0, 0.0), &n, 0.1, FREE);
        assert!((a.offset.x + 0.4).abs() < 1e-6);
    }

    #[test]
    fn offset_caps_at_four_radii() {
        let n = [Neighbour { pos: V2::new(0.01, 0.0), radius: 0.5, moving: true }];
        let a = avoid(0.5, V2::new(0.0, 0.0), V2::new(0.0, 0.0), V2::new(-1.9, 0.0), &n, 0.1, FREE);
        assert!((a.offset.x + 2.0).abs() < 1e-6);
    }
}
