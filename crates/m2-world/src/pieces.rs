//! Building pieces: which pieces of a multi-piece building are drawn, and how
//! construction and damage add and remove them. Traced in Majesty2.exe
//! (Game::BuildingPiece, vtable 0x897258, ctor 0x541580; Game::Building).
//!
//! A building model only has bones; everything visible is a separate piece
//! entity linked to one of those bones (`{place "bone" "def"}` in the
//! building's `structure`). Pieces come in kinds told apart by their
//! BuildingPiece flags: individual parts (some `breakable`, the `_dust_`
//! ones), `static` merged meshes (one per level, the `dummy_static_N`
//! places, e.g. `castle_l0`: the whole finished level without the broken-off
//! edges), scaffolds, and props such as banners and torches.
//!
//! When a building with `{has_static}` is whole as it is set up (health at
//! least 95 % at map load), only the static meshes of the levels built so far
//! are drawn, plus scaffolds and the pieces something else still needs (an
//! animation, a linked entity, the visual state manager). Otherwise, and for
//! good once its health falls below 95 %, the individual parts are drawn, so
//! they can be built up and break off one by one. See [`drawn`] for the exact
//! rule and docs/render/buildings.md for the trace.

use m2_sdl::{Node, Value};

/// Level of a piece from its def name (0x53ad00): the digit right after the
/// first `_l` (case-sensitive), 0 when there is none or it is not a digit.
pub fn level_from_name(name: &str) -> i32 {
    match name.find("_l") {
        Some(i) => match name.as_bytes().get(i + 2) {
            Some(c @ b'0'..=b'9') => (c - b'0') as i32,
            _ => 0,
        },
        None => 0,
    }
}

/// A scaffold piece: the def name contains `scaffold` (BuildingPiece init,
/// notify 0x7ffffff1 in 0x5416d0, sets +0x38 and forces `built`).
pub fn is_scaffold(name: &str) -> bool {
    name.contains("scaffold")
}

/// BuildingPiece keys of one SDL block (loader 0x540880), `None` when absent.
/// A map block stores only what differs from the def (store 0x540b30), so the
/// value in effect is the map's, else the def's, else the ctor default.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PieceKeys {
    /// `built` (+0x3b).
    pub built: Option<bool>,
    /// `breakable` (+0x39).
    pub breakable: Option<bool>,
    /// `broken` (+0x3a).
    pub broken: Option<bool>,
    /// `static` (+0x3c).
    pub is_static: Option<bool>,
    /// `wanishing` (+0x64): fading out, deleted when transparent.
    pub vanishing: Option<bool>,
}

impl PieceKeys {
    /// Reads a `{"BuildingPiece" ...}` block (map extender or def node).
    pub fn parse(n: &Node) -> PieceKeys {
        let flag = |k: &str| {
            n.child(k).map(|c| match c.value(0) {
                Some(v) => v.as_f64().map(|x| x != 0.0).unwrap_or_else(|| matches!(v, Value::Word(w) if w.eq_ignore_ascii_case("true"))),
                None => true,
            })
        };
        PieceKeys { built: flag("built"), breakable: flag("breakable"), broken: flag("broken"), is_static: flag("static"), vanishing: flag("wanishing") }
    }

    /// `self` over `under`: a map block over its def prototype.
    pub fn over(self, under: PieceKeys) -> PieceKeys {
        PieceKeys {
            built: self.built.or(under.built),
            breakable: self.breakable.or(under.breakable),
            broken: self.broken.or(under.broken),
            is_static: self.is_static.or(under.is_static),
            vanishing: self.vanishing.or(under.vanishing),
        }
    }
}

/// One piece as the visibility and construction code sees it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PieceFlags {
    /// +0x34: [`level_from_name`] of the def name (the loader has no key for it).
    pub level: i32,
    /// +0x38: [`is_scaffold`].
    pub scaffold: bool,
    /// +0x3b.
    pub built: bool,
    /// +0x3c.
    pub is_static: bool,
    /// +0x39.
    pub breakable: bool,
    /// +0x3a: broken off; it falls, fades out over 6 s and hides (quant 0x540f60).
    pub broken: bool,
    /// +0x64.
    pub vanishing: bool,
    /// 0x53fbd0 holds: the piece has running animators, entities linked to it
    /// (eLinker downlinks), or the owner's visual state manager uses it
    /// (0x535760: it hosts one of its effects, or a `desc` `ref` names its def).
    /// The caller works this out; it keeps the piece drawn in static mode.
    pub keep: bool,
}

impl PieceFlags {
    /// Flags of a piece of def `name` with the keys in effect (map over def),
    /// ctor defaults (0x541580) for the rest: built 1, the others 0.
    pub fn new(name: &str, keys: PieceKeys) -> PieceFlags {
        let scaffold = is_scaffold(name);
        PieceFlags {
            level: level_from_name(name),
            scaffold,
            built: scaffold || keys.built.unwrap_or(true),
            is_static: keys.is_static.unwrap_or(false),
            breakable: keys.breakable.unwrap_or(false),
            broken: keys.broken.unwrap_or(false),
            vanishing: keys.vanishing.unwrap_or(false),
            keep: false,
        }
    }
}

/// What decides how a building shows its pieces.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BuildingState {
    /// An Upgrades extender. Attach (0x5401d0) acts only with Upgrades and
    /// Health; without them a piece keeps what its own spawn did.
    pub upgrades: bool,
    /// A Health extender (every structure has one; the first quant reads it).
    pub health: bool,
    /// `{"building" {has_static}}` (+0x13c): the mode passes run.
    pub has_static: bool,
    /// Current upgrade, Upgrades +0x208 (`currentupgrade`; ctor 0x53b620
    /// sets 0); 0 without Upgrades (0x543a40).
    pub upgrade: i32,
    /// Health percent, `value / max * 100` (NaN when max is 0).
    pub health_percent: f64,
    /// Building +0x81, static mode. Only the first building quant (0x546400,
    /// at map load or when a bought building spawns) sets it, when
    /// `95 <= pct` (NaN too) and `has_static`; the quant (0x549d49) clears
    /// it when health falls below 95 %. Nothing in play sets it again (the
    /// one other caller of 0x5446b0 is the nationality entity replacement
    /// at 0x416a30), so
    /// a building built or repaired in a session keeps showing its parts.
    pub static_mode: bool,
}

/// Which pass last set the visibility of the pieces of a building.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// No `has_static`: attach (or spawn) decides alone.
    None,
    /// Static mode (0x5446b0).
    Static,
    /// Pieces mode (0x543910, or the same loop inline at 0x549d49).
    Pieces,
}

impl BuildingState {
    /// The state the first building quant (0x546400) leaves at
    /// `health_percent`: static mode iff `has_static` and not below 95 %
    /// (asm 0x54671d..0x54672a: `fld 95; fcomp pct; test ah,0x41`, so NaN
    /// counts as full).
    pub fn first_quant(upgrades: bool, health: bool, has_static: bool, upgrade: i32, health_percent: f64) -> BuildingState {
        let static_mode = health && has_static && (health_percent >= 95.0 || health_percent.is_nan());
        BuildingState { upgrades, health, has_static, upgrade, health_percent, static_mode }
    }

    /// Health moves to `percent` (building quant 0x549820): falling from at
    /// least 95 % to below it leaves static mode.
    pub fn set_health(&mut self, percent: f64) {
        if self.static_mode && percent < 95.0 && 95.0 <= self.health_percent {
            self.static_mode = false;
        }
        self.health_percent = percent;
    }

    pub fn mode(&self) -> Mode {
        if !(self.health && self.has_static) {
            Mode::None
        } else if self.static_mode {
            Mode::Static
        } else {
            Mode::Pieces
        }
    }
}

/// Whether a piece is drawn once its building is set up (map load) or at a
/// steady health: visible (+0xb4 bit 12), opacity (+0x28) above zero and not
/// on its way out. The passes run in this order:
///
/// 1. Spawn (NC_Spawn, notify 7 of 0x5416d0) hides the piece unless it is
///    built, of level 0 and not static. Opacity stays 1.
/// 2. Attach (0x5401d0, from the first quant 0x546400), with Upgrades and
///    Health only: a level above the upgrade hides; built non-static shows
///    at opacity 1; unbuilt non-static hides at opacity 0; static shows only
///    below 95 % (`95.0 <= pct` hides).
/// 3. The mode pass ([`BuildingState::mode`]), over the pieces of levels up
///    to the upgrade (set +0x9c): static mode sets opacity 1 and shows a
///    piece iff (static and its name level <= upgrade) or scaffold or
///    [`PieceFlags::keep`], hiding the rest (0x53faa0); pieces mode hides
///    static pieces and shows the others (0x53f980), so unbuilt ones stay
///    invisible at opacity 0 after attach.
///
/// Broken pieces fade out (piece quant 0x540f60) and vanishing ones are
/// deleted, so neither counts as drawn.
pub fn drawn(b: &BuildingState, p: &PieceFlags) -> bool {
    let mut shown = p.built && p.level <= 0 && !p.is_static;
    let mut opaque = true;
    if b.upgrades && b.health {
        if p.level > b.upgrade {
            shown = false;
        } else if !p.is_static {
            shown = p.built;
            opaque = p.built;
        } else {
            shown = b.health_percent < 95.0;
        }
    }
    if p.level <= b.upgrade {
        match b.mode() {
            Mode::None => {}
            Mode::Static => {
                opaque = true;
                shown = p.is_static || p.scaffold || p.keep;
            }
            Mode::Pieces => shown = !p.is_static,
        }
    }
    shown && opaque && !p.broken && !p.vanishing
}

/// x87 single-precision store.
fn st(v: f64) -> f64 {
    v as f32 as f64
}

/// 0.001 as the f32 at 0x880134.
const STEP_SLACK: f64 = 0.001f32 as f64;

/// Health-percent price of one piece (0x547a30, computed when +0xc4 is
/// negative: set so by the ctor 0x546c90, a fall and an upgrade start
/// 0x5467f0): `(95 - last) / (broken + unbuilt)`, stored as f32, at least
/// 1e-7 (0x897918).
pub fn piece_price(last: f32, count: usize) -> f32 {
    let p = st((95.0 - last as f64) / count as f64);
    let min = 1e-7f32 as f64;
    // `fcompp; test ah,5; jnp`: the price is kept only when 1e-7 < p (NaN takes the minimum).
    (if min < p { p } else { min }) as f32
}

/// Pieces still unbuilt at `percent` for a price (0x547a30 asm
/// 0x547ac8..0x547b46): `trunc(max((95 - percent + price - 0.001) / price, 0))`,
/// the quotient rounded to f32 first.
pub fn pieces_left(percent: f32, price: f32) -> i64 {
    let inv = 1.0 / price as f64;
    let a = st(((95.0 - percent as f64) + price as f64 - STEP_SLACK) * inv);
    if 0.0 < a {
        a.trunc() as i64
    } else {
        0
    }
}

/// Intact breakable pieces a building keeps at `percent` (0x542c90):
/// `trunc(max(percent - 10, 0) / (85 / n))`, `n` = breakable built pieces (intact + broken).
pub fn intact_kept(percent: f32, n: usize) -> i64 {
    let x = st(percent as f64 - 10.0);
    let x = if 0.0 < x { x } else { 0.0 };
    (x / (85.0 / n as f64)).trunc() as i64
}

/// A piece taking part in construction and damage.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Part {
    pub flags: PieceFlags,
    /// Entity id (+0xa8), the tie-break of both orders.
    pub id: u32,
    /// World position of the piece entity (+0x54..+0x5c).
    pub pos: [f32; 3],
}

/// `a` before `b` in build order (comparator 0x542c40): lower world z first, then lower id.
pub fn builds_before(a: &Part, b: &Part) -> bool {
    let d = a.pos[2] as f64 - b.pos[2] as f64;
    if d == 0.0 {
        a.id < b.id
    } else {
        d < 0.0
    }
}

/// `a` before `b` in break order (comparator 0x54bc00 of the sort 0x54dc20):
/// nearer to `point` first, then lower id.
pub fn breaks_before(a: &Part, b: &Part, point: [f32; 3]) -> bool {
    let d2 = |p: &Part| (0..3).map(|i| (p.pos[i] as f64 - point[i] as f64).powi(2)).sum::<f64>();
    let d = d2(a) - d2(b);
    if d == 0.0 {
        a.id < b.id
    } else {
        d < 0.0
    }
}

fn sorted(idx: Vec<usize>, before: impl Fn(usize, usize) -> bool) -> Vec<usize> {
    let mut idx = idx;
    idx.sort_by(|&a, &b| {
        if before(a, b) {
            std::cmp::Ordering::Less
        } else if before(b, a) {
            std::cmp::Ordering::Greater
        } else {
            std::cmp::Ordering::Equal
        }
    });
    idx
}

/// Health rising from `last` to `percent` (0x547a30 with the fourth argument
/// 0). `price` is the building's +0xc4: when negative it is computed first
/// ([`piece_price`]) and kept for the next rises. Of the pieces of levels up
/// to `upgrade` (the sets 0x546400 fills), the broken and unbuilt ones are
/// candidates; `pieces_left(last) - pieces_left(percent)` of them are built in
/// [`builds_before`] order (0x53ffe0 marks a piece built and unbroken, and
/// 0x549f80 puts a fresh copy in its place that fades in).
/// Returns how many were built.
pub fn rise(parts: &mut [Part], upgrade: i32, last: f32, percent: f32, price: &mut f32) -> usize {
    let todo: Vec<usize> = (0..parts.len())
        .filter(|&i| {
            let f = &parts[i].flags;
            f.level <= upgrade && (!f.built || (f.breakable && f.broken))
        })
        .collect();
    if *price < 0.0 {
        *price = piece_price(last, todo.len());
    }
    let mut left = pieces_left(last, *price);
    let target = pieces_left(percent, *price);
    let order = sorted(todo, |a, b| builds_before(&parts[a], &parts[b]));
    let mut n = 0;
    for i in order {
        if left == target {
            break;
        }
        parts[i].flags.built = true;
        parts[i].flags.broken = false;
        left -= 1;
        n += 1;
    }
    n
}

/// Health falling from `last` to `percent` (0x5485c0). Of the pieces of
/// levels up to `upgrade`, the built, breakable, unbroken ones break in
/// [`breaks_before`] order around `point` until `intact_kept(last) -
/// intact_kept(percent)` have broken (0x53fdb0 sets +0x3a, or deletes a
/// piece that is not shown). With no hit the point is the building position
/// raised by 1000 (0x5485c0 start), so the top pieces go first. The price
/// is reset (-1), so the next rise computes a new one.
/// Returns how many broke.
pub fn fall(parts: &mut [Part], upgrade: i32, last: f32, percent: f32, point: [f32; 3], price: &mut f32) -> usize {
    *price = -1.0;
    let breakable = |f: &PieceFlags| f.level <= upgrade && f.built && f.breakable;
    let n = parts.iter().filter(|p| breakable(&p.flags)).count();
    let intact: Vec<usize> = (0..parts.len()).filter(|&i| breakable(&parts[i].flags) && !parts[i].flags.broken).collect();
    let mut kept = intact_kept(last, n);
    let target = intact_kept(percent, n);
    let order = sorted(intact, |a, b| breaks_before(&parts[a], &parts[b], point));
    let mut k = 0;
    for i in order {
        if kept == target {
            break;
        }
        parts[i].flags.broken = true;
        kept -= 1;
        k += 1;
    }
    k
}

/// Construction completion (0x544420 -> 0x540dd0): scaffolds of levels up to
/// `upgrade` start vanishing and are deleted.
pub fn complete(parts: &mut [Part], upgrade: i32) {
    for p in parts.iter_mut() {
        if p.flags.scaffold && p.flags.level <= upgrade {
            p.flags.vanishing = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flags(name: &str, built: Option<bool>, is_static: bool) -> PieceFlags {
        PieceFlags::new(name, PieceKeys { built, is_static: Some(is_static), ..Default::default() })
    }

    #[test]
    fn levels_from_names() {
        assert_eq!(level_from_name("castle_l0"), 0);
        assert_eq!(level_from_name("castle_l1_nati_"), 1);
        assert_eq!(level_from_name("object100_l2_nati_base_castle"), 2);
        assert_eq!(level_from_name("torch_base_castle"), 0);
        assert_eq!(level_from_name("object01_lamp_l1"), 0);
        assert_eq!(level_from_name("Object02_L1"), 0);
        assert!(is_scaffold("scaffold_l2__scaffold_castle"));
    }

    #[test]
    fn keys_fall_back_to_def_then_ctor() {
        let def = PieceKeys { built: Some(false), breakable: Some(true), ..Default::default() };
        let map = PieceKeys { built: Some(true), ..Default::default() };
        let f = PieceFlags::new("object37_l0_dust_castle", map.over(def));
        assert!(f.built && f.breakable && !f.broken && !f.is_static);
        // No key anywhere: built (ctor 0x541580).
        assert!(PieceFlags::new("object12_l0_ground_castle", PieceKeys::default()).built);
        // Scaffolds are always built.
        assert!(PieceFlags::new("scaffold_l0__scaffold_castle", def).built);
    }

    fn castle(pct: f64) -> BuildingState {
        BuildingState::first_quant(true, true, true, 1, pct)
    }

    #[test]
    fn finished_castle_shows_static_meshes() {
        let b = castle(100.0);
        assert_eq!(b.mode(), Mode::Static);
        assert!(drawn(&b, &flags("castle_l0", Some(true), true)));
        assert!(drawn(&b, &flags("castle_l1_nati_", Some(false), true)));
        assert!(!drawn(&b, &flags("castle_l2", Some(false), true)));
        assert!(!drawn(&b, &flags("object26_l0_base_castle", Some(true), false)));
        assert!(!drawn(&b, &flags("object37_l0_dust_castle", Some(true), false)));
        let mut banner = flags("banner04", Some(true), false);
        banner.keep = true;
        assert!(drawn(&b, &banner));
        assert!(!drawn(&b, &flags("scaffold_l2__scaffold_castle", None, false)));
        assert!(drawn(&b, &flags("scaffold_l1__scaffold_castle", None, false)));
    }

    #[test]
    fn damaged_castle_shows_parts() {
        let b = castle(60.0);
        assert_eq!(b.mode(), Mode::Pieces);
        assert!(!drawn(&b, &flags("castle_l0", Some(true), true)));
        assert!(drawn(&b, &flags("object26_l0_base_castle", Some(true), false)));
        assert!(!drawn(&b, &flags("object27_l0_base_castle", Some(false), false)));
        assert!(!drawn(&b, &flags("object26_l2_base_castle", Some(true), false)));
        let mut broken = flags("object37_l0_dust_castle", Some(true), false);
        broken.broken = true;
        assert!(!drawn(&b, &broken));
        // NaN health counts as full.
        assert_eq!(castle(f64::NAN).mode(), Mode::Static);
        // Falling below 95 % leaves static mode, rising again does not return to it.
        let mut b = castle(100.0);
        b.set_health(96.0);
        assert_eq!(b.mode(), Mode::Static);
        b.set_health(94.0);
        assert_eq!(b.mode(), Mode::Pieces);
        b.set_health(100.0);
        assert_eq!(b.mode(), Mode::Pieces);
    }

    #[test]
    fn without_has_static_or_upgrades() {
        // Attach alone: static pieces only below 95 %.
        let plain = BuildingState::first_quant(true, true, false, 1, 100.0);
        assert_eq!(plain.mode(), Mode::None);
        assert!(!drawn(&plain, &flags("x_l0", Some(true), true)));
        assert!(drawn(&BuildingState { health_percent: 50.0, ..plain }, &flags("x_l0", Some(true), true)));
        assert!(drawn(&plain, &flags("a_l1", None, false)));
        // No Upgrades: spawn, then the mode pass at upgrade 0.
        let bare = BuildingState::first_quant(false, true, false, 0, 100.0);
        assert!(drawn(&bare, &flags("a_l0", None, false)));
        assert!(!drawn(&bare, &flags("a_l1", None, false)));
        assert!(!drawn(&bare, &flags("a_l0", Some(false), false)));
        let bare_static = BuildingState::first_quant(false, true, true, 0, 100.0);
        assert!(drawn(&bare_static, &flags("s_l0", None, true)));
        assert!(!drawn(&bare_static, &flags("a_l0", None, false)));
        // Pieces mode without attach shows unbuilt pieces at full opacity.
        let bare_damaged = BuildingState::first_quant(false, true, true, 0, 50.0);
        assert!(drawn(&bare_damaged, &flags("a_l0", Some(false), false)));
    }

    #[test]
    fn construction_spreads_pieces_over_95_percent() {
        let price = piece_price(10.0, 17);
        assert_eq!(pieces_left(10.0, price), 17);
        assert_eq!(pieces_left(95.0, price), 0);
        let mut prev = 17;
        for p in 10..=95 {
            let l = pieces_left(p as f32, price);
            assert!(l <= prev);
            prev = l;
        }
        // (95 - 52.5 + 5 - 0.001) / 5 = 9.4998: 9 left, 8 built.
        assert_eq!(pieces_left(52.5, price), 9);
        let mut parts: Vec<Part> = (0..4)
            .map(|i| Part { flags: flags("p_l0", Some(false), false), id: 10 - i, pos: [0.0, 0.0, (i % 2) as f32] })
            .collect();
        let mut price = -1.0;
        assert_eq!(rise(&mut parts, 0, 10.0, 60.0, &mut price), 2);
        assert_eq!(price, 21.25);
        // z 0 first (ids 10 and 8), then z 1.
        assert!(parts[0].flags.built && parts[2].flags.built && !parts[1].flags.built);
        // The price stays at 21.25 per piece: one more past 73.75 %, the last at 95 %.
        assert_eq!(rise(&mut parts, 0, 60.0, 73.0, &mut price), 0);
        assert_eq!(rise(&mut parts, 0, 73.0, 74.0, &mut price), 1);
        assert_eq!(rise(&mut parts, 0, 74.0, 95.0, &mut price), 1);
        assert!(parts.iter().all(|p| p.flags.built));
    }

    #[test]
    fn damage_breaks_the_top_first() {
        assert_eq!(intact_kept(100.0, 85), 90);
        assert_eq!(intact_kept(10.0, 85), 0);
        assert_eq!(intact_kept(52.5, 40), 20);
        let mut parts: Vec<Part> = (0..3)
            .map(|i| {
                let mut f = flags("d_l0_dust", Some(true), false);
                f.breakable = true;
                Part { flags: f, id: i, pos: [0.0, 0.0, i as f32] }
            })
            .collect();
        // 3 breakable: kept(100) = 3, kept(50) = 1, so two break, highest first.
        let mut price = 5.0;
        assert_eq!(fall(&mut parts, 0, 100.0, 50.0, [0.0, 0.0, 1000.0], &mut price), 2);
        assert_eq!(price, -1.0);
        assert!(!parts[0].flags.broken && parts[1].flags.broken && parts[2].flags.broken);
    }

    #[test]
    fn completion_removes_built_levels_scaffolds() {
        let mut parts: Vec<Part> = ["scaffold_l0__scaffold_castle", "scaffold_l1__scaffold_castle", "object01_l0_base_castle"]
            .iter()
            .enumerate()
            .map(|(i, n)| Part { flags: flags(n, None, false), id: i as u32, pos: [0.0; 3] })
            .collect();
        complete(&mut parts, 0);
        assert!(parts[0].flags.vanishing && !parts[1].flags.vanishing && !parts[2].flags.vanishing);
        let b = BuildingState::first_quant(true, true, true, 0, 100.0);
        assert!(!drawn(&b, &parts[0].flags));
    }
}
