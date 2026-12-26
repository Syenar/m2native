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
    /// `/gameData/CSS/camera_trajectories.set`: name → its keys.
    pub trajectories: BTreeMap<String, Vec<CamKey>>,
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
    /// Game ms it started.
    pub start: i64,
    /// The player skipped it (Escape, Enter or Space: 0x551950 → m2Rewind,
    /// CSSManager state 2): the rest runs at `m2EndCSSSpeedFactor` (20)
    /// with the screen black.
    pub skipping: bool,
}

/// `m2EndCSSSpeedFactor` (static init at 0x86475a: 20.0 from 0x88d8a8) [O].
pub const CSS_SKIP_SPEED: f32 = 20.0;
/// `m2CSSFadeTime` (static init near 0x86460a: fld1) [O], in game ms.
pub const CSS_FADE_MS: i64 = 1000;

/// One `eKeyFrame` of a camera trajectory (scene.dll 0x100e8f00, DDA
/// 0x100e9ba0): `time`, `position` (the eye), `look_at`, `fov` (degrees in
/// the file, radians here), `ease_from`, `ease_to` and `tension` (default 1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CamKey {
    pub time: f32,
    pub pos: [f32; 3],
    pub look: [f32; 3],
    pub fov: f32,
    pub ease_from: f32,
    pub ease_to: f32,
    pub tension: f32,
}

/// What a script presentation command asks of the screen.
#[derive(Debug, Clone, PartialEq)]
pub enum ScriptFx {
    /// `camera.linked_trajectory`: play the named trajectory relative to
    /// the entity (LinkedCameraPlayer 0x5506f0, its quant 0x550800 adds the
    /// entity's position every frame).
    Camera { trajectory: String, entity: Option<Id>, keys: Vec<CamKey> },
    /// `css.play` / `camera.trajectory` of a cut-scene: the keys in world
    /// coordinates (scene.dll ePlayer 0x100e86e0).
    CutScene { name: String, keys: Vec<CamKey> },
    /// The player skipped the cinematic (m2Rewind): black screen, speed 20.
    Skip,
    /// The cinematic mode ended (FinishCSS 0x551fc0: HUD back, input
    /// unlocked, speed 1, `m2FadeOut` over `m2CSSFadeTime`).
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
    /// Game ms the screen fader of the last FinishCSS runs to: message
    /// boxes wait while it fades (0x6ea810 asks ScreenFader 0x550c60).
    pub fade_until: i64,
    /// Message boxes the scripts wait on, oldest first: (title, message,
    /// picture). A loaded game shows them again.
    pub boxes: Vec<(String, String, String)>,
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
    /// The mission music asked for last (`Play music` fallback: tracks,
    /// pause min, pause max) and the ambience (`Play ambient`), for the
    /// original save's `musicstorer`. Presentation only: not in m2's saves
    /// (a game loaded from one writes the template's playlists).
    #[serde(skip)]
    pub music_now: Option<(Vec<String>, f32, f32)>,
    #[serde(skip)]
    pub ambient_now: Option<String>,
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
/// keys of each trajectory.
fn trajectories(vfs: &Vfs) -> BTreeMap<String, Vec<CamKey>> {
    let mut out = BTreeMap::new();
    let Ok(b) = vfs.read("gamedata/css/camera_trajectories.set") else { return out };
    let Ok(doc) = m2_sdl::parse(&b) else { return out };
    fn walk(n: &Node, out: &mut BTreeMap<String, Vec<CamKey>>) {
        let keys = camera_keys(n);
        if !keys.is_empty() {
            out.insert(n.name.trim().to_ascii_lowercase(), keys);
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

/// The length of a trajectory: its last key time.
pub fn keys_len(keys: &[CamKey]) -> f32 {
    keys.iter().map(|k| k.time).fold(0.0f32, f32::max)
}

/// The keys of a `{"camera.trajectory" {"keyNNN" {time}{position}{look_at}{fov}} ...}` block
/// (eKeyFrame::DDA_Handle 0x100e9ba0: `fov` in degrees × 0.017453292;
/// `ease_from`, `ease_to` default 0, `tension` 1).
pub fn camera_keys(n: &Node) -> Vec<CamKey> {
    let v3 = |k: &Node, name: &str| -> [f32; 3] {
        let v: Vec<f32> = k.child(name).map(|c| c.values().filter_map(|v| v.as_f64()).map(|f| f as f32).collect()).unwrap_or_default();
        [v.first().copied().unwrap_or(0.0), v.get(1).copied().unwrap_or(0.0), v.get(2).copied().unwrap_or(0.0)]
    };
    let f = |k: &Node, name: &str, d: f32| k.child(name).and_then(|t| t.value(0)).and_then(Value::as_f64).map_or(d, |v| v as f32);
    n.children()
        .filter(|k| k.child("time").is_some())
        .map(|k| CamKey {
            time: f(k, "time", 0.0),
            pos: v3(k, "position"),
            look: v3(k, "look_at"),
            fov: f(k, "fov", 65.0) * 0.017453292,
            ease_from: f(k, "ease_from", 0.0),
            ease_to: f(k, "ease_to", 0.0),
            tension: f(k, "tension", 1.0),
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
            self.end_cinematic(now);
        }
        self.autofog_quant();
    }

    /// FinishCSS (0x551fc0): `{m2GlobalHealthLock 0}{m2ClipCam 1}
    /// {m2SetGameSpeed 1}{m2FadeOut <m2CSSFadeTime>}`.
    pub fn end_cinematic(&mut self, now: i64) {
        if self.script.cinematic.take().is_some() {
            self.clock.speed = 1.0;
            self.script.fade_until = now + CSS_FADE_MS;
            self.events.push(Event::Script(ScriptFx::CinematicEnd));
            // The GUI comes back: a property batch on the HUD's tax counters,
            // whose first sync pushes their captions into the local kingdom
            // (`Kingdom::sync_hud_caps`) [O: counter virtual 0x7b4250 ->
            // 0x7b3d40 -> 0x7b3820 -> listener 0x5d9430; R run 7804: on
            // 12_trade_posts the caps stayed 100 through the opening
            // cut-scene 12_port_place_show and became 25 / 10 in the quant
            // its end released the scripts (visitport's victory, 9.2 s);
            // I: that the batch is the GUI's return, not another UI event].
            self.sync_hud_caps();
        }
    }

    /// Escape, Enter or Space during a cinematic (CSSManager 0x551950 in
    /// state 1 → 0x5518d0 `{m2Rewind}`, state 2; 0x551c10: `{m2FadeOut
    /// 10000000}{m2SetGameSpeed <m2EndCSSSpeedFactor>}`): the rest plays at
    /// speed 20 behind a black screen until FinishCSS.
    pub fn skip_cinematic(&mut self) {
        if let Some(c) = self.script.cinematic.as_mut().filter(|c| !c.skipping) {
            c.skipping = true;
            self.clock.stack.clear();
            self.clock.speed = CSS_SKIP_SPEED;
            self.events.push(Event::Script(ScriptFx::Skip));
        }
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
