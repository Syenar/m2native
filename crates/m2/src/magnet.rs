//! The magnet cursor: what the mouse is over in the world (the game's hover
//! pick, 0x575c80 -> 0x575940 -> 0x43b000).
//!
//! * The pick box (0x574bb0): the screen square of the mouse ± `(int)
//!   m2MagnetCursorArea` pixels (the cvar is truncated by 0x43ab20), every
//!   depth (z 0 .. 1 after the camera's Xform).
//! * Candidates, each with its pivot in the view frustum (0x5782e0,
//!   0x578270, 0x578420): the pivot inside the box (0x576a80, bounds
//!   inclusive), or the projected bounding rectangle of a `VA_SELECT` model
//!   volume overlapping it (0x577cd0, strict), or for a building its
//!   `build_area` zone shrunk by `m2MagnetCursorBldAreaScale` of its half
//!   sizes on each side and raised from the pivot by
//!   `m2MagnetCursorBldHeightScale` times the larger half size (0x577000,
//!   globals 0x9bac70 / 0x9bac74). A flag counts by its sprite rectangle
//!   (0x593e10 over 0x593970).
//! * Each gets a class (0x43d120): 1 a flag, 2 a unit, 4 a building, 0x10 a
//!   chest, 0x80 what the player's kingdom cannot select, 0x100 a unit
//!   without its death and health extenders.
//! * Some are dropped (0x43add0 through 0x43c950): buildings and dead units
//!   under the fog (0x59bf20); flags whose rectangle misses the box
//!   (0x43ac00).
//! * The rest are sorted by class, then by the distance of their pivot to
//!   the camera's near plane rounded to 3 decimals (0x43ad00, 0x43b1f0 with
//!   the table 0x88524c[3] = 1000, round half away from zero 0x43b180),
//!   nearest first, and the first is the hovered thing (0x43aef0).
//!
//! `m2MagnetCursorUnitArea`, `m2MagnetCursorChestArea` and
//! `m2MagnetCursorBuildAreaCoeff` are stored (0x9b1de8, 0x9b1dec, 0x9b1df0)
//! and never read: REA finds no other reference.

use m2_vfs::Vfs;

/// The `cursor.con` cvars the pick reads.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MagnetCvars {
    /// `m2MagnetCursorArea` (0x9b1de4).
    pub area: f32,
    /// `m2MagnetCursorBldAreaScale` (0x9bac70).
    pub bld_area_scale: f32,
    /// `m2MagnetCursorBldHeightScale` (0x9bac74).
    pub bld_height_scale: f32,
}

impl Default for MagnetCvars {
    /// The static initial values (0x9b1de4 = 75.0, 0x9bac70 = 0.1,
    /// 0x9bac74 = 0.3), before `cursor.con` runs.
    fn default() -> Self {
        MagnetCvars { area: 75.0, bld_area_scale: 0.1, bld_height_scale: 0.3 }
    }
}

impl MagnetCvars {
    /// Apply a console script's `name value` lines (`;` starts a comment).
    pub fn apply(&mut self, text: &str) {
        for line in text.lines() {
            let line = line.split(';').next().unwrap_or("").trim();
            let mut it = line.split_whitespace();
            let (Some(k), Some(v)) = (it.next(), it.next()) else { continue };
            let Ok(f) = v.trim_matches('"').parse::<f32>() else { continue };
            match k.to_ascii_lowercase().as_str() {
                "m2magnetcursorarea" => self.area = f,
                "m2magnetcursorbldareascale" => self.bld_area_scale = f,
                "m2magnetcursorbldheightscale" => self.bld_height_scale = f,
                _ => {}
            }
        }
    }

    /// `interface/cs/cursor.con`, run by `m2startup.con` (`exec "cursor"`).
    pub fn load(vfs: &Vfs) -> MagnetCvars {
        let mut c = MagnetCvars::default();
        if let Ok(b) = vfs.read("interface/cs/cursor.con") {
            c.apply(&String::from_utf8_lossy(&b));
        }
        c
    }

    /// The pick box around the mouse in screen pixels (0x574bb0):
    /// `[x0, y0, x1, y1]`, the area truncated to whole pixels (0x43ab20 ->
    /// ftol) like the mouse position.
    pub fn pick_box(&self, mx: f32, my: f32) -> [f32; 4] {
        let a = self.area as i32;
        let (x, y) = (mx as i32, my as i32);
        [(x - a) as f32, (y - a) as f32, (x + a) as f32, (y + a) as f32]
    }
}

/// The selection classes of 0x43d120, in sort order.
#[allow(dead_code)]
pub mod class {
    pub const FLAG: u32 = 1;
    pub const UNIT: u32 = 2;
    pub const BUILDING: u32 = 4;
    pub const CHEST: u32 = 0x10;
    pub const UNSELECTABLE: u32 = 0x80;
    pub const OTHER: u32 = 0x100;
}

/// 0x576a80: the projected pivot inside the box (bounds included).
pub fn point_in(b: [f32; 4], x: f32, y: f32) -> bool {
    b[0] <= x && x <= b[2] && b[1] <= y && y <= b[3]
}

/// 0x577cd0 / 0x577000: the projected rectangle `[x0, y0, x1, y1]`
/// overlapping the box (strict on both axes [I: the y test of 0x577cd0 is
/// `box.y0 <= max`, a difference of one boundary pixel line]).
pub fn rect_overlaps(b: [f32; 4], r: [f32; 4]) -> bool {
    r[0] < b[2] && b[0] < r[2] && r[1] < b[3] && b[1] <= r[3]
}

/// The screen rectangle of projected points (None if empty).
pub fn bounds(pts: impl IntoIterator<Item = (f32, f32)>) -> Option<[f32; 4]> {
    let mut r: Option<[f32; 4]> = None;
    for (x, y) in pts {
        r = Some(match r {
            None => [x, y, x, y],
            Some([a, b, c, d]) => [a.min(x), b.min(y), c.max(x), d.max(y)],
        });
    }
    r
}

/// 0x43b1f0 with 3 decimals: `round(v * 1000) / 1000`, rounding halves away
/// from zero (0x43b180).
pub fn round3(v: f32) -> f32 {
    let k = 1000.0f32;
    let x = v * k;
    let r = if x >= 0.0 { (x as f64 + 0.5).floor() } else { (x as f64 - 0.5).ceil() };
    (r / k as f64) as f32
}

/// 0x577000: the eight corners of a building's `build_area` box, from its
/// world rectangle `[x0, y0, x1, y1]` and pivot height `z`.
pub fn build_area_corners(c: &MagnetCvars, area: [f32; 4], z: f32) -> [[f32; 3]; 8] {
    let (hx, hy) = ((area[2] - area[0]) * 0.5, (area[3] - area[1]) * 0.5);
    let (x0, y0) = (area[0] + hx * c.bld_area_scale, area[1] + hy * c.bld_area_scale);
    let (x1, y1) = (area[2] - hx * c.bld_area_scale, area[3] - hy * c.bld_area_scale);
    let z1 = hx.max(hy) * c.bld_height_scale + z;
    let mut out = [[0.0; 3]; 8];
    for (k, o) in out.iter_mut().enumerate() {
        *o = [if k & 1 == 0 { x0 } else { x1 }, if k & 2 == 0 { y0 } else { y1 }, if k & 4 == 0 { z } else { z1 }];
    }
    out
}

/// One candidate of the pick.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Candidate<T> {
    pub what: T,
    pub class: u32,
    /// Signed distance of the pivot to the camera's near plane.
    pub depth: f32,
}

/// 0x43c710 with the comparator 0x43ad00: by class, then by the rounded
/// absolute depth, nearest first; the first wins.
pub fn best<T: Copy>(mut c: Vec<Candidate<T>>) -> Option<T> {
    c.sort_by(|a, b| a.class.cmp(&b.class).then(round3(a.depth).abs().total_cmp(&round3(b.depth).abs())));
    c.first().map(|c| c.what)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursor_con_values() {
        let mut c = MagnetCvars::default();
        c.apply("; magnet radius\nm2MagnetCursorArea 5\nm2MagnetCursorUnitArea 3\nm2MagnetCursorBldAreaScale 0.3\nm2MagnetCursorBldHeightScale 0.41");
        assert_eq!(c, MagnetCvars { area: 5.0, bld_area_scale: 0.3, bld_height_scale: 0.41 });
        assert_eq!(c.pick_box(100.7, 50.2), [95.0, 45.0, 105.0, 55.0]);
    }

    #[test]
    fn classes_before_depth() {
        let c = vec![
            Candidate { what: 'b', class: class::BUILDING, depth: 3.0 },
            Candidate { what: 'u', class: class::UNIT, depth: 40.0 },
            Candidate { what: 'n', class: class::UNIT, depth: 20.0 },
            Candidate { what: 'f', class: class::FLAG, depth: 90.0 },
        ];
        assert_eq!(best(c.clone()), Some('f'));
        assert_eq!(best(c[..3].to_vec()), Some('n'));
        assert_eq!(best(c[..1].to_vec()), Some('b'));
        assert_eq!(best::<char>(Vec::new()), None);
    }

    #[test]
    fn tests_and_rounding() {
        let b = [95.0, 45.0, 105.0, 55.0];
        assert!(point_in(b, 95.0, 55.0) && !point_in(b, 94.9, 50.0));
        assert!(rect_overlaps(b, [80.0, 40.0, 96.0, 46.0]) && !rect_overlaps(b, [80.0, 40.0, 95.0, 46.0]));
        assert_eq!(round3(1.2345), 1.235);
        assert_eq!(round3(-1.2345), -1.235);
        let k = build_area_corners(&MagnetCvars { area: 5.0, bld_area_scale: 0.3, bld_height_scale: 0.41 }, [0.0, 0.0, 10.0, 4.0], 2.0);
        assert_eq!(k[0], [1.5, 0.6, 2.0]);
        assert_eq!(k[7], [8.5, 3.4, 5.0 * 0.41 + 2.0]);
    }
}
