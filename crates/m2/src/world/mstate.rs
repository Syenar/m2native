//! What the mission script keeps in the world beyond the trigger and quest
//! state (`m2_game::mission::run::Mission`): orders waiting for a unit's
//! first quant, health locks, the last spell cast, regal artefacts, zones
//! linked to entities, autofog zones, cut-scenes and the interface locks.
//!
//! The data read from the mission file (waypoints, autofog circles, camera
//! trajectories) is read again on load; the rest is saved.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use m2_sdl::{Node, Value};
use m2_sim::loco::V2;
use m2_vfs::Vfs;

use super::orders::{Order, Waypoints};
use super::{Event, Id, World, Zone};

/// Mission data the script state reads (not saved).
#[derive(Debug, Clone, Default)]
pub struct ScriptData {
    pub waypoints: Waypoints,
    /// `autofog_zones/zones`: (id, circle) in file order.
    pub autofog: Vec<(String, Zone)>,
    /// `/gameData/CSS/camera_trajectories.set`: name → length in seconds.
    pub trajectories: BTreeMap<String, f32>,
    /// `upgrades_limitations`: building def → `max_up_level` (the
    /// mission's starting shop).
    pub upgrade_limits: BTreeMap<String, i64>,
}

/// A cut-scene or a linked camera trajectory being shown (CSSManager
/// state 1, StartCSS 0x5516f0 / FinishCSS 0x551fc0).
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub struct Cinematic {
    pub name: String,
    /// Game ms it ends.
    pub until: i64,
}

/// What a script presentation command asks of the screen.
#[derive(Debug, Clone, PartialEq)]
pub enum ScriptFx {
    /// `camera.linked_trajectory`: play the named trajectory relative to
    /// the entity (LinkedCameraPlayer 0x5506f0).
    Camera { trajectory: String, entity: Option<Id> },
    /// `css.play` / `camera.trajectory` of a cut-scene: the keys
    /// `(time, position, look_at, fov)` in world coordinates.
    CutScene { name: String, keys: Vec<(f32, [f32; 3], [f32; 3], f32)> },
    /// The cinematic mode ended (HUD back, input unlocked).
    CinematicEnd,
    /// `Link fx`: attach or remove an effect on an entity's bone.
    LinkFx { entity: Id, fx: String, bone: String, add: bool },
    /// `entity.spawn "name"`: an effect entity at the script entity or the
    /// local castle.
    SpawnFx { name: String, at: V2 },
    /// `gui.lock_item`: lock or unlock interface buttons.
    GuiLock { buttons: Vec<String>, lock: bool },
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Default)]
pub struct ScriptState {
    #[serde(skip)]
    pub data: Rc<ScriptData>,
    /// Orders for units whose behaviour has not run yet.
    pub orders: BTreeMap<Id, Order>,
    /// `Health lock` (Health +0x2d): the health does not change.
    pub health_locked: BTreeSet<Id>,
    /// The last spell any kingdom cast (event 0x6ddd29, `Player spell casted`).
    pub last_spell: Option<String>,
    /// `player.regal_artefact` (RegalList, at most 50), per kingdom.
    pub regal: BTreeMap<usize, Vec<String>>,
    /// `Link zone`: zone id → the entity it moves with.
    pub zone_links: BTreeMap<String, Id>,
    /// Autofog zones not opened yet (in file order) and the round-robin
    /// cursor (AutofogZones +0x40 / +0x54).
    pub autofog_closed: Vec<String>,
    pub autofog_cursor: usize,
    pub autofog_loaded: bool,
    /// Cut-scene or linked trajectory in progress.
    pub cinematic: Option<Cinematic>,
    /// Interface buttons locked by `gui.lock_item`.
    pub gui_locked: BTreeSet<String>,
    /// Abilities, artefacts and elixirs given by the script that the
    /// world's item and action model does not hold, per entity.
    pub given: BTreeMap<Id, Vec<String>>,
    /// A lockstep session of several players: message boxes do not stop
    /// the scripts there (Game::Multiplayer::Initialized in 0x6ea810).
    pub multiplayer: bool,
    /// Headless runs: the player closes every message box at once.
    pub auto_close: bool,
}

impl ScriptState {
    pub fn load(vfs: &Vfs, docs: &[m2_sdl::Document]) -> ScriptState {
        let mut data = ScriptData::default();
        for n in docs.iter().flat_map(|d| d.nodes()) {
            match n.name.to_ascii_lowercase().as_str() {
                "helper/waypoints" => data.waypoints = Waypoints::load(n),
                "upgrades_limitations" => {
                    for u in n.children().filter(|c| c.name.eq_ignore_ascii_case("upgrade")) {
                        let name = u.value(0).and_then(Value::as_str).map(|s| s.trim().to_ascii_lowercase());
                        let lim = u.child("lim").and_then(|l| l.child("max_up_level")).and_then(|m| m.value(0)).and_then(Value::as_f64);
                        if let (Some(name), Some(lim)) = (name, lim) {
                            data.upgrade_limits.insert(name, lim as i64);
                        }
                    }
                }
                "autofog_zones" => {
                    if let Some(z) = n.child("zones") {
                        for c in z.children().filter(|c| c.name.eq_ignore_ascii_case("circle")) {
                            let p: Vec<f32> = c.child("position").map(|p| p.values().filter_map(|v| v.as_f64()).map(|f| f as f32).collect()).unwrap_or_default();
                            let id = c.child("id").and_then(|i| i.value(0)).and_then(Value::as_str).map(|s| s.trim().to_owned());
                            let r = c.child("radius").and_then(|i| i.value(0)).and_then(Value::as_f64);
                            if let (Some(id), Some(r), true) = (id, r, p.len() >= 2) {
                                data.autofog.push((id, Zone { center: V2::new(p[0], p[1]), radius: r as f32 }));
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        data.trajectories = trajectories(vfs);
        let autofog_closed = data.autofog.iter().map(|(id, _)| id.clone()).collect();
        ScriptState { data: Rc::new(data), autofog_closed, autofog_loaded: true, ..Default::default() }
    }

    /// Keep the mission data while taking the saved state.
    pub fn restore(&mut self, mut saved: ScriptState) {
        saved.data = self.data.clone();
        *self = saved;
    }

    pub fn hp_locked(&self, id: Id) -> bool {
        self.health_locked.contains(&id) || self.cinematic.is_some()
    }
}

impl std::ops::Deref for ScriptState {
    type Target = ScriptData;
    fn deref(&self) -> &ScriptData {
        &self.data
    }
}

/// `camera_trajectories.set`: `{"name" {"key000" {time t} ...} ...}`, the
/// length of each trajectory (its last key time).
fn trajectories(vfs: &Vfs) -> BTreeMap<String, f32> {
    let mut out = BTreeMap::new();
    let Ok(b) = vfs.read("gamedata/css/camera_trajectories.set") else { return out };
    let Ok(doc) = m2_sdl::parse(&b) else { return out };
    fn keys_len(n: &Node) -> Option<f32> {
        n.children().filter_map(|k| k.child("time").and_then(|t| t.value(0)).and_then(Value::as_f64)).map(|t| t as f32).reduce(f32::max)
    }
    fn walk(n: &Node, out: &mut BTreeMap<String, f32>) {
        if let Some(len) = keys_len(n) {
            out.insert(n.name.trim().to_ascii_lowercase(), len);
        } else {
            for c in n.children() {
                walk(c, out);
            }
        }
    }
    for n in doc.nodes() {
        walk(n, &mut out);
    }
    out
}

/// The keys of a `{"camera.trajectory" {"keyNNN" {time}{position}{look_at}{fov}} ...}` block.
pub fn camera_keys(n: &Node) -> Vec<(f32, [f32; 3], [f32; 3], f32)> {
    let v3 = |k: &Node, name: &str| -> [f32; 3] {
        let v: Vec<f32> = k.child(name).map(|c| c.values().filter_map(|v| v.as_f64()).map(|f| f as f32).collect()).unwrap_or_default();
        [v.first().copied().unwrap_or(0.0), v.get(1).copied().unwrap_or(0.0), v.get(2).copied().unwrap_or(0.0)]
    };
    n.children()
        .filter(|k| k.child("time").is_some())
        .map(|k| {
            let t = k.child("time").and_then(|t| t.value(0)).and_then(Value::as_f64).unwrap_or(0.0) as f32;
            let fov = k.child("fov").and_then(|t| t.value(0)).and_then(Value::as_f64).unwrap_or(0.0) as f32;
            (t, v3(k, "position"), v3(k, "look_at"), fov)
        })
        .collect()
}

impl World {
    /// Per quant: zones follow their linked entities, cut-scenes end,
    /// autofog zones open.
    pub(super) fn script_quant(&mut self, now: i64) {
        // Link zone: the zone moves with its entity [I: the zone_linker
        // extender 0x5638c0 is fed the zone names].
        let links: Vec<(String, Id)> = self.script.zone_links.iter().map(|(z, e)| (z.clone(), *e)).collect();
        for (z, e) in links {
            match self.ents.get(&e).filter(|e| e.alive).map(|e| e.pos) {
                Some(p) => {
                    if let Some(zone) = self.zones.get_mut(&z) {
                        zone.center = p;
                    }
                }
                None => {
                    self.script.zone_links.remove(&z);
                }
            }
        }
        if self.script.cinematic.as_ref().is_some_and(|c| now >= c.until) {
            self.script.cinematic = None;
            self.events.push(Event::Script(ScriptFx::CinematicEnd));
        }
        self.autofog_quant();
    }

    /// AutofogZones tick (0x533730): one not-opened zone per call, round
    /// robin; when a unit of the local player is inside it, it opens
    /// (OpenFogOfWarUserAction 0x533cb0 → OpenZone 0x59c920) together with
    /// every not-opened zone that intersects it, transitively (0x534560).
    fn autofog_quant(&mut self) {
        let Some(player) = self.script_player() else { return };
        if self.script.autofog_closed.is_empty() {
            return;
        }
        let i = self.script.autofog_cursor % self.script.autofog_closed.len();
        let id = self.script.autofog_closed[i].clone();
        let Some(z) = self.script.autofog.iter().find(|(n, _)| *n == id).map(|(_, z)| *z) else {
            self.script.autofog_closed.remove(i);
            return;
        };
        let opener = self
            .ents
            .values()
            .find(|e| e.alive && e.is_unit() && e.kingdom == Some(player) && {
                let (dx, dy) = (e.pos.x - z.center.x, e.pos.y - z.center.y);
                dx * dx + dy * dy <= z.radius * z.radius
            })
            .and_then(|e| e.kingdom);
        let Some(k) = opener else {
            self.script.autofog_cursor = i + 1;
            return;
        };
        // The zone and every closed zone touching the opened set.
        let mut open = vec![(id.clone(), z)];
        loop {
            let more: Vec<(String, Zone)> = self
                .script
                .autofog
                .iter()
                .filter(|(n, _)| self.script.autofog_closed.contains(n) && !open.iter().any(|(o, _)| o == n))
                .filter(|(_, c)| open.iter().any(|(_, o)| {
                    let (dx, dy) = (o.center.x - c.center.x, o.center.y - c.center.y);
                    (dx * dx + dy * dy).sqrt() < o.radius + c.radius
                }))
                .cloned()
                .collect();
            if more.is_empty() {
                break;
            }
            open.extend(more);
        }
        for (n, c) in &open {
            self.script.autofog_closed.retain(|x| x != n);
            self.open_fog(k, c.center, c.radius);
        }
        self.script.autofog_cursor = i;
    }

    /// FogOfWarOpener (0x59c7f0 / 0x59cae0): explore the disc for the
    /// kingdom and its allies, permanently.
    pub fn open_fog(&mut self, k: usize, at: V2, r: f32) {
        if let Some(f) = self.fog.as_mut() {
            f.explore(k, at.x, at.y, r);
        }
    }
}
