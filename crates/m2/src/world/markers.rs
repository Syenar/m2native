//! Trade-post markers (`place_tradepost`): taken away when a building is
//! put on one, put back when a trade post dies. Read from Majesty2.exe
//! through REA and recorded on 12_trade_posts (round H, pid 24896):
//!
//! - A building's spawn effect 0x430b90 (vtable entry 0x8843a8, next to
//!   WoodCutter's 0x8843c8 [O, REA xrefs]; run on the building's ground
//!   stamp like WoodCutter [I]) looks at every scene entity of raw
//!   `place_tradepost` within 10 m of the building that is also within
//!   10 m of a zone whose name has `@`, and runs SoftDeleter (0x745080)
//!   on it with 2.0 s (logs "Moving place_tradepost to zone") [O, REA
//!   decompile-all]. SoftDeleter (0x744ff0 / 0x744ca0) fades the marker
//!   and deletes it when the time is up [O]. Recorded: the marker
//!   (41.76, -68.91) was deleted by 0x744ca0 3.45 s after the trade post
//!   spawned [R]; the 1.45 s before the fade starts is the time until the
//!   ground stamp, which the port does not wait for (it runs the effects
//!   at spawn, as it does WoodCutter) [I].
//! - TradepostsObserver 0x670430, on event 0x32e7 (entity deleted) of a
//!   "tradepost" building, spawns a `place_tradepost` at the post's own
//!   position and runs SmartSpawn 0x567080 on it with
//!   `m2TradepostsObserver_SpawnTime` 5 and `_SpawnDelay` 10 [O]. Recorded:
//!   the unfinished post killed with `bldhp tradepost 0` was deleted in the
//!   same quant and the new marker spawned then, at (41.80, -68.90), with
//!   time 5.0 and delay 10.0 [R]. The port puts it back when the trade post
//!   dies (its kill); what SmartSpawn shows between spawn and deadline is
//!   not read: the port shows the marker from `now + delay`, fading in over
//!   the spawn time [I].
//!
//! The markers stand in the static scene: the port hides a map marker's
//! draws while it is gone, and a put-back marker is drawn with the draws
//! of the map marker within 1 m (the game's put-back stands at the post's
//! position, a few cm from the map marker it replaced). A marker put back
//! where no map marker stood keeps its state but is not drawn [I].

use m2_game::economy::income::{smart_spawn_deadline, DEFAULT_TRADEPOST_SPAWN_DELAY, DEFAULT_TRADEPOST_SPAWN_TIME};
use m2_sim::loco::V2;
use serde::{Deserialize, Serialize};

use super::{Id, Kind, World};

/// SoftDeleter's time for a marker under a new building (0x430b90:
/// `0x40000000` = 2.0 s), ms.
pub const MARKER_FADE_MS: i64 = 2000;
/// 0x430b90's reach: building to marker, and marker to an `@` zone, m.
pub const MARKER_REACH: f32 = 10.0;
/// A put-back marker's fade-in (SmartSpawn time 5 s), ms [I].
pub const MARKER_SPAWN_MS: i64 = (DEFAULT_TRADEPOST_SPAWN_TIME * 1000.0) as i64;

/// One trade-post marker.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Marker {
    /// The map object's id, or `None` for one TradepostsObserver put back.
    pub map_id: Option<i64>,
    pub pos: V2,
    /// Game ms its SoftDeleter started (0x430b90); gone `MARKER_FADE_MS` on.
    pub gone_ms: Option<i64>,
    /// A put-back marker's SmartSpawn deadline, game ms.
    pub due_ms: Option<i64>,
}

impl Marker {
    /// The marker is an entity at `now` (spawned and not yet deleted).
    pub fn exists(&self, now: i64) -> bool {
        self.gone_ms.is_none_or(|g| now - g < MARKER_FADE_MS)
    }

    /// Its opacity at `now`: 0 when not shown, fading in after a put-back
    /// deadline and out under SoftDeleter (0x744ca0, floor 0.01).
    pub fn opacity(&self, now: i64) -> f32 {
        if !self.exists(now) {
            return 0.0;
        }
        let mut a = 1.0f32;
        if let Some(d) = self.due_ms {
            if now < d {
                return 0.0;
            }
            a = a.min(((now - d) as f32 / MARKER_SPAWN_MS as f32).min(1.0));
        }
        if let Some(g) = self.gone_ms {
            a = a.min(m2_game::buildings::spawn::effects::fade_opacity(now - g, MARKER_FADE_MS));
        }
        a
    }
}

impl World {
    /// 0x430b90 for building `id`: every marker within reach of it and of
    /// an `@` zone starts its 2 s SoftDeleter.
    pub fn take_markers(&mut self, id: Id) {
        let Some(e) = self.ents.get(&id).filter(|e| e.kind == Kind::Building) else { return };
        let p = e.pos;
        let now = self.now();
        let near = |a: V2, b: V2| ((a.x - b.x).powi(2) + (a.y - b.y).powi(2)).sqrt() < MARKER_REACH;
        let sites: Vec<V2> = self.zones.iter().filter(|(n, _)| n.contains('@')).map(|(_, z)| z.center).collect();
        for m in &mut self.markers {
            if m.gone_ms.is_some() || m.due_ms.is_some_and(|d| d > now) || !near(p, m.pos) || !sites.iter().any(|s| near(*s, m.pos)) {
                continue;
            }
            m.gone_ms = Some(now);
        }
        let ms = self.markers.clone();
        // A deleted put-back marker is dropped once its fade ends.
        self.markers = ms.into_iter().filter(|m| m.map_id.is_some() || m.exists(now - MARKER_FADE_MS)).collect();
    }

    /// TradepostsObserver 0x670430: a trade post `id` is gone, a marker is
    /// put back at its position with SmartSpawn's deadline.
    pub fn put_back_marker(&mut self, id: Id) {
        let Some(e) = self.ents.get(&id).filter(|e| e.kind == Kind::Building && is_tradepost(&e.def.name)) else { return };
        let now = self.now();
        self.markers.push(Marker { map_id: None, pos: e.pos, gone_ms: None, due_ms: Some(smart_spawn_deadline(now, DEFAULT_TRADEPOST_SPAWN_DELAY)) });
    }

    /// The map marker whose draws show at opacity `a`, per map id: gone
    /// map markers at their fade, brought back by a put-back marker within
    /// 1 m.
    pub fn marker_draws(&self) -> Vec<(i64, f32)> {
        let now = self.now();
        self.markers
            .iter()
            .filter_map(|m| m.map_id.map(|id| (id, m)))
            .map(|(id, m)| {
                let back = self.markers.iter().filter(|b| b.map_id.is_none() && ((b.pos.x - m.pos.x).powi(2) + (b.pos.y - m.pos.y).powi(2)).sqrt() < 1.0).map(|b| b.opacity(now)).fold(0.0f32, f32::max);
                (id, m.opacity(now).max(back))
            })
            .collect()
    }
}

/// A "tradepost" building (the def `tradepost`, any level suffix).
pub fn is_tradepost(raw: &str) -> bool {
    let r = raw.to_ascii_lowercase();
    r == "tradepost" || r.starts_with("tradepost_")
}

/// A map object of raw `place_tradepost`.
pub fn is_marker(raw: &str) -> bool {
    raw.eq_ignore_ascii_case("place_tradepost")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marker_opacity() {
        let m = Marker { map_id: Some(1), pos: V2::new(0.0, 0.0), gone_ms: Some(1000), due_ms: None };
        assert!(m.exists(2999) && !m.exists(3000));
        assert!((m.opacity(2000) - 0.5).abs() < 1e-6);
        assert_eq!(m.opacity(3000), 0.0);
        let b = Marker { map_id: None, pos: V2::new(0.0, 0.0), gone_ms: None, due_ms: Some(smart_spawn_deadline(1000, 10.0)) };
        assert_eq!(b.due_ms, Some(11_000));
        assert_eq!(b.opacity(10_999), 0.0);
        assert!((b.opacity(13_500) - 0.5).abs() < 1e-6);
        assert_eq!(b.opacity(20_000), 1.0);
    }
}
