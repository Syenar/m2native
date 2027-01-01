//! World sound: what the running world sounds like. Building states (fire,
//! construction, people, destruction, selection), timed entity sounds
//! (`generic` groups such as the hens), animation frame sounds (`*_snd`
//! frame notifies: swings, steps, death cries), weapon-on-armour hits and
//! hit cries, unit voices (`ask.xml` through the ask manager), the
//! advisor's voice and player spell sounds. It reads the world and its
//! events and drives `m2_audio::engine::Engine`; it never writes to the
//! world, and draws only the audio engine's own generators, so the lockstep
//! simulation and its state hash do not see it.
//!
//! Traced in Majesty2.exe with REA (docs/audio.md "World sound" gives the
//! evidence): the sound extender (0x679c90 notifies, 0x679e30 events), the
//! sound groups (Generic 0x490c70..0x4910a0, DestroyableBGroup 0x4921e0),
//! the event code table (0x492a20), building health events (0x542af0,
//! 0x4e2090), selection (0x4e2180), hits (0x4d2d80 -> 0x679830 ->
//! 0x4e21f0), the desc player (0x67a800) and the ask manager (loader
//! 0x67f6d0, ask 0x680390, queue 0x67d810).

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use m2_audio::defs::SoundDefs;
use m2_audio::engine::Engine;
use m2_audio::manager::{SoundHandle, INVALID};
use m2_sdl::{Node, Value};
use m2_vfs::Vfs;

use crate::world::{Ent, Event, Id, World};

/// Sound event codes (the table built at 0x492a20).
#[allow(dead_code)]
pub mod code {
    pub const GENERIC: u8 = 0;
    pub const ONE_PAST_ILL: u8 = 4;
    pub const ONE_TO_FULL: u8 = 5;
    pub const DESTROIED: u8 = 6;
    pub const IS_BUILDING: u8 = 7;
    pub const MATERIAL_HIT: u8 = 8;
    pub const BUILDING_IS_SELECTED: u8 = 9;
    pub const READY_IS_SELECTED: u8 = 10;
    pub const ANIM_REACH_FRAME: u8 = 0xb;
    pub const PEOPLE_AMBIENT: u8 = 0xc;
    pub const CHEST_OPENING: u8 = 0xd;
    pub const LIVE_75: u8 = 0xe;
    pub const LIVE_50: u8 = 0xf;
    pub const LIVE_25: u8 = 0x10;
    pub const CARAVAN_EXITED: u8 = 0x11;
    pub const CARAVAN_ARRIVED: u8 = 0x12;

    /// State name (any case) -> code, as 0x492a20 registers them.
    pub fn of(name: &str) -> Option<u8> {
        const T: [(&str, u8); 19] = [
            ("generic", 0),
            ("motive_work", 1),
            ("motive_lazy", 2),
            ("motive_safe", 3),
            ("building_one_past_ill", 4),
            ("building_one_to_full", 5),
            ("building_destroied", 6),
            ("building_is_building", 7),
            ("material_hit", 8),
            ("building_building_is_selected", 9),
            ("building_ready_is_selected", 10),
            ("anim_reach_frame", 0xb),
            ("building_people_ambient", 0xc),
            ("chest_opening", 0xd),
            ("building_75_live", 0xe),
            ("building_50_live", 0xf),
            ("building_25_live", 0x10),
            ("caravan_exited", 0x11),
            ("caravan_arrived", 0x12),
        ];
        T.iter().find(|t| t.0.eq_ignore_ascii_case(name)).map(|t| t.1)
    }
}

/// `{desc {template T}}` or `{desc {param {name N} {looped} {posi}}}`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Desc {
    pub template: Option<String>,
    pub name: String,
    pub looped: bool,
    pub posi: bool,
}

impl Desc {
    fn parse(n: &Node) -> Desc {
        let mut d = Desc::default();
        if let Some(t) = n.child("template").and_then(|t| t.value(0)).and_then(Value::as_str) {
            d.template = Some(t.to_owned());
        }
        if let Some(p) = n.child("param") {
            d.name = p.child("name").and_then(|t| t.value(0)).and_then(Value::as_str).unwrap_or("").to_owned();
            d.looped = p.child("looped").is_some();
            d.posi = p.child("posi").is_some();
        }
        d
    }
    fn is_empty(&self) -> bool {
        self.template.is_none() && self.name.is_empty()
    }
}

/// One group of a def's `"sound"` extender.
#[derive(Debug, Clone, PartialEq)]
pub enum Group {
    /// `{"generic" {desc ...} {timer {range R} {rand X}}}` (0x490ea0): with a
    /// timer it plays every `range + rand * u` seconds; without one it plays
    /// once when the entity appears (0x490cb0).
    Generic { desc: Desc, period: f32, rand: f32 },
    /// `{"destroyable_building" {state "NAME" {desc ...}} ...}`.
    Destroyable { states: Vec<(u8, Desc)> },
}

/// What a def contributes to world sound.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DefSound {
    /// `snd_props`: `attackprop`, `hitprop`, `cryhitprop` (lower case).
    pub props: HashMap<String, String>,
    pub groups: Vec<Group>,
    /// Frame notifies ending in `_snd` per clip (lower case):
    /// `(frame, tag)` from the FSM's `AnimName "clip" {frame n "TAG"}`.
    pub frames: HashMap<String, Vec<(i32, String)>>,
    /// VisualStateManager (`"visialstatemanager"`) effect descs of the
    /// ENTERING_HERO and EXITING_HERO states: (bone, effect def). A unit
    /// entering a home (0x56c2f0 -> 0x535270) or leaving it (0x56ba80 ->
    /// 0x5352d0) switches the state; 0x535a30 spawns the effect at the bone
    /// (mode 1), whose `{fx {sound ..}}` is the door sound.
    pub doors: [Option<(String, String)>; 2],
}

impl DefSound {
    pub fn from_def(def: &m2_def::EntityDef) -> DefSound {
        let mut d = DefSound::default();
        for p in def.components("snd_props") {
            for prop in p.children().filter(|c| c.name.eq_ignore_ascii_case("prop")) {
                let tag = prop.child("tag").and_then(|t| t.value(0)).and_then(Value::as_str);
                let val = prop.child("val").and_then(|t| t.value(0)).and_then(Value::as_str);
                if let (Some(t), Some(v)) = (tag, val) {
                    d.props.insert(t.to_ascii_lowercase(), v.to_owned());
                }
            }
        }
        for s in def.components("sound") {
            d.groups.extend(Self::groups(s));
        }
        for vsm in def.components("visialstatemanager") {
            for desc in vsm.children().filter(|c| c.name.eq_ignore_ascii_case("desc") && c.child("effect").is_some()) {
                let s = |k: &str| desc.child(k).and_then(|c| c.value(0)).and_then(Value::as_str).map(str::to_owned);
                let slot = match s("enable").map(|e| e.to_ascii_uppercase()).as_deref() {
                    Some("ENTERING_HERO") => 0,
                    Some("EXITING_HERO") => 1,
                    _ => continue,
                };
                if let (Some(bone), Some(fx)) = (s("ref"), s("name")) {
                    d.doors[slot].get_or_insert((bone, fx));
                }
            }
        }
        if let Some(fsm) = def.component("FSM.AnimationsFSM") {
            for work in fsm.children().filter(|c| c.name.eq_ignore_ascii_case("StateWork")) {
                for a in work.children().filter(|c| c.name.eq_ignore_ascii_case("AnimName")) {
                    let Some(clip) = a.value(0).and_then(Value::as_str) else { continue };
                    let list: Vec<(i32, String)> = a
                        .children()
                        .filter(|c| c.name.eq_ignore_ascii_case("frame"))
                        .filter_map(|c| {
                            let f = c.value(0).and_then(Value::as_f64)? as i32;
                            let tag = c.value(1).and_then(Value::as_str)?.to_ascii_lowercase();
                            // Notify 0x38 (frame >= 0, 0x4c85f0) with a tag
                            // ending in "_snd" (0x679c90).
                            (f >= 0 && tag.len() > 4 && tag.ends_with("_snd")).then_some((f, tag))
                        })
                        .collect();
                    if !list.is_empty() {
                        d.frames.entry(clip.to_ascii_lowercase()).or_insert(list);
                    }
                }
            }
        }
        d
    }

    /// The groups of one `"sound"` extender node.
    pub fn groups(s: &Node) -> Vec<Group> {
        let mut out = Vec::new();
        for g in s.children() {
            if g.name.eq_ignore_ascii_case("generic") {
                let desc = g.child("desc").map(Desc::parse).unwrap_or_default();
                let timer = g.child("timer");
                // 0x490ea0: a negative value keeps the default 0.
                let f = |k: &str| timer.and_then(|t| t.child(k)).and_then(|c| c.value(0)).and_then(Value::as_f64).map(|v| v as f32).filter(|v| *v >= 0.0).unwrap_or(0.0);
                out.push(Group::Generic { desc, period: f("range"), rand: f("rand") });
            } else if g.name.eq_ignore_ascii_case("destroyable_building") {
                let states = g
                    .children()
                    .filter(|c| c.name.eq_ignore_ascii_case("state"))
                    .filter_map(|c| {
                        let code = code::of(c.value(0).and_then(Value::as_str)?)?;
                        Some((code, c.child("desc").map(Desc::parse).unwrap_or_default()))
                    })
                    .collect();
                out.push(Group::Destroyable { states });
            }
        }
        out
    }

    fn destroyable(&self) -> Option<&Vec<(u8, Desc)>> {
        self.groups.iter().find_map(|g| match g {
            Group::Destroyable { states } => Some(states),
            _ => None,
        })
    }
}

/// The unit types of the ask table, in the order of 0x67ddc0 (the first
/// class an entity has picks its row, 0x67d7a0).
pub const ASK_TYPES: [&str; 36] = [
    "mks_guard", "guard", "peasant_male", "peasant_female", "caravan", "mage", "ice_mage", "rogue", "hunter", "warrior", "elf", "dwarf", "cleric", "priest",
    "darkpriest", "paladin", "marksman", "blademaster", "beastmaster", "death_knight", "mks_hero_goblin_archer", "mks_hero_goblin_champion", "mks_hero_goblin_shaman",
    "mks_hero_goblin_spear", "mks_hero_lich", "mks_hero_lizardman", "mks_hero_minotaur", "mks_hero_ratman", "mks_hero_ratman_paladin", "mks_hero_werewolf", "mks_gnomes",
    "mks_lizardman_friendly_target", "mks_werewolf_friendly_target", "mks_gnomes2", "taxer_sound", "mks_taxer_sound",
];

/// The ask events in the order of 0x67d9e0 (tags 0xad0a38..0xad0a80).
pub const ASK_EVENTS: [&str; 19] = [
    "hero", "fight", "level_up", "pay_duty", "collect_duty", "help", "theft", "repair", "buying", "purchase", "go_safety_building_fear", "go_safety_building_lazy",
    "assign_leader", "collect_loot", "search_adventure", "attack_quest", "protect_quest", "explore_quest", "undergo_treatment",
];

/// `rangeMax` default (0x6807d0 sets 100 before the load and squares it);
/// ask.xml's own value replaces it (70 in the install: r48's asks draw up to
/// 69.95 m from the camera and none from 70.05 m) [R].
pub const ASK_RANGE: f32 = 100.0;
/// Queued asks (StackArray<16>) and remembered units (StackArray<100>).
const ASK_QUEUE: usize = 16;
const ASK_RECENT: usize = 100;

/// One cell of the ask table (0x28 bytes at +0xf8).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AskEntry {
    pub use_skip_counter: bool,
    pub prob: f32,
    /// `min_pause` and `max_pause - min_pause` (0 under 1.1920929e-07): the
    /// delay in seconds before the voice starts.
    pub delay_min: f32,
    pub delay_range: f32,
    pub vals: [String; 4],
    /// `askRndMinCount` and `askRndMaxCount - askRndMinCount` (0 when not
    /// positive): the skip counter.
    pub count_min: u32,
    pub count_range: u32,
}

impl AskEntry {
    /// 0x67d6c0: n = 4 with val3, 3 with val2, else 1 + (val1 set); one
    /// `std` draw.
    fn choose(&self, rng: &mut m2_audio::rng::StdRandom) -> &str {
        let n = if !self.vals[3].is_empty() {
            4
        } else if !self.vals[2].is_empty() {
            3
        } else {
            1 + !self.vals[1].is_empty() as u32
        };
        &self.vals[rng.below(n) as usize]
    }
}

/// The ask table (`ask.xml`, loader 0x67f6d0): later copies of a unit's
/// event replace earlier ones; an empty element (`<collect_duty/>`) leaves
/// the cell alone.
pub fn ask_table(defs: &SoundDefs) -> Vec<[AskEntry; 19]> {
    let mut t: Vec<[AskEntry; 19]> = vec![Default::default(); ASK_TYPES.len()];
    for (ui, (unit, events)) in defs.asks.units.iter().enumerate() {
        let Some(ti) = ASK_TYPES.iter().position(|x| x.eq_ignore_ascii_case(unit)) else { continue };
        let (lo, hi) = defs.asks.counts.get(ui).copied().unwrap_or((0, 0));
        for e in events {
            let Some(ei) = ASK_EVENTS.iter().position(|x| x.eq_ignore_ascii_case(&e.event)) else { continue };
            let empty = e.prob == 0.0 && e.vals.iter().all(String::is_empty) && e.min_pause.is_none() && e.max_pause.is_none() && e.use_skip_counter.is_none();
            if empty {
                continue;
            }
            let c = &mut t[ti][ei];
            c.use_skip_counter = e.use_skip_counter.unwrap_or(c.use_skip_counter);
            c.prob = e.prob;
            c.delay_min = e.min_pause.unwrap_or(c.delay_min);
            let max = e.max_pause.unwrap_or(c.delay_min + c.delay_range);
            let r = max - c.delay_min;
            c.delay_range = if r <= 1.192_092_9e-7 { 0.0 } else { r };
            for i in 0..4 {
                c.vals[i] = e.vals.get(i).cloned().unwrap_or_default();
            }
            // The unit's skip-counter range, stored in each cell it sets
            // (+0x20 min, +0x24 max - min, 0 when not positive) [O 0x67f6d0].
            c.count_min = lo.max(0) as u32;
            c.count_range = (hi - lo).max(0) as u32;
        }
    }
    t
}

/// One queued voice (0x30 bytes at +0x6bdc).
#[derive(Debug, Clone)]
struct Pending {
    handle: SoundHandle,
    /// Game ms to start at; 0 once started.
    start: i64,
    unit: Id,
    ty: usize,
    ev: usize,
    name: String,
}

/// The ask manager (`Game::Sound::AskManager`).
#[derive(Debug, Default)]
pub struct Asks {
    table: Vec<[AskEntry; 19]>,
    queue: Vec<Pending>,
    /// (unit id as u16, skip counter), oldest first.
    recent: Vec<(u16, u8)>,
    range2: f32,
}

/// What an ask attempt did (tests).
#[derive(Debug, Clone, PartialEq)]
pub enum AskOutcome {
    /// Out of range, no row or cell, the probability draw failed, or an
    /// empty sound.
    Silent,
    /// Counted but not queued (queue full, skip counter, or the same type
    /// and event already queued).
    Skipped(String),
    Queued { name: String, delay: f32 },
}

impl Asks {
    pub fn new(defs: &SoundDefs) -> Asks {
        let range = defs.asks.range_max.unwrap_or(ASK_RANGE);
        Asks { table: ask_table(defs), queue: Vec::new(), recent: Vec::new(), range2: range * range }
    }

    /// The row of an entity: its first class in [`ASK_TYPES`] order.
    pub fn row(e: &Ent) -> Option<usize> {
        ASK_TYPES.iter().position(|t| e.has_class(t))
    }

    /// Ask 0x680390 for `unit` (already checked to be the player's).
    #[allow(clippy::too_many_arguments)]
    pub fn ask(&mut self, eng: &mut Engine, unit: Id, row: usize, pos: [f32; 3], eye: [f32; 3], event: &str, now: i64) -> AskOutcome {
        let Some(ev) = ASK_EVENTS.iter().position(|x| *x == event) else { return AskOutcome::Silent };
        let d2 = (0..3).map(|i| (eye[i] - pos[i]) * (eye[i] - pos[i])).sum::<f32>();
        if !(d2 < self.range2) || row >= self.table.len() {
            return AskOutcome::Silent;
        }
        let entry = self.table[row][ev].clone();
        let rng = &mut eng.sound.rng;
        let r = rng.next_state() >> 8;
        if !((r as f64 * 5.960_464_5e-8) < entry.prob as f64) {
            return AskOutcome::Silent;
        }
        let name = entry.choose(rng).to_owned();
        if name.is_empty() {
            return AskOutcome::Silent;
        }
        // The unit's skip counter (0x67d650): the old value less one.
        let key = unit as u16;
        let old = match self.recent.iter().position(|r| r.0 == key) {
            Some(i) => {
                let c = self.recent.remove(i).1 as i32 - 1;
                c
            }
            None => 0,
        };
        if self.recent.len() + 1 >= ASK_RECENT && !self.recent.is_empty() {
            self.recent.remove(0);
        }
        let mut count = entry.count_min + if entry.count_range != 0 { rng.below(entry.count_range) } else { 0 };
        if old >= 1 {
            count = old as u32;
        }
        self.recent.push((key, count as u8));
        if self.queue.len() >= ASK_QUEUE || (entry.use_skip_counter && old >= 1) {
            return AskOutcome::Skipped(name);
        }
        if self.queue.iter().any(|p| p.ty == row && p.ev == ev) {
            return AskOutcome::Skipped(name);
        }
        let r = rng.next_state() >> 8;
        let delay = (r as f64 * entry.delay_range as f64 * 5.960_464_5e-8 + entry.delay_min as f64) as f32;
        // 0x680a80: start = now - round(delay * -1000).
        let start = now - (delay as f64 * -1000.0).round_ties_even() as i64;
        self.queue.push(Pending { handle: INVALID, start, unit, ty: row, ev, name: name.clone() });
        AskOutcome::Queued { name, delay }
    }

    /// The per-frame queue walk (0x67d810): start what is due at the unit,
    /// follow the unit while it plays, drop what ended or lost its unit.
    pub fn update(&mut self, eng: &mut Engine, now: i64, pos_of: impl Fn(Id) -> Option<[f32; 3]>, log: &mut Option<Vec<Played>>) {
        let mut i = 0;
        while i < self.queue.len() {
            let p = &mut self.queue[i];
            let mut keep = !(p.start == 0 && p.handle == INVALID);
            if p.handle != INVALID {
                keep = false;
                if eng.is_playing(p.handle) {
                    if let Some(at) = pos_of(p.unit) {
                        eng.update_position(p.handle, at);
                        keep = true;
                    }
                }
            }
            if p.start != 0 && now >= p.start {
                p.start = 0;
                match pos_of(p.unit) {
                    Some(at) => {
                        p.handle = eng.play_3d(&p.name, at, false);
                        keep = p.handle != INVALID;
                        if let Some(l) = log.as_mut() {
                            l.push(Played { kind: "ask", name: p.name.clone(), at: Some(at), handle: p.handle });
                        }
                    }
                    None => keep = false,
                }
            }
            if keep {
                i += 1;
            } else {
                let p = self.queue.remove(i);
                if p.handle != INVALID {
                    eng.stop(p.handle);
                }
            }
        }
    }

    #[allow(dead_code)]
    pub fn queued(&self) -> usize {
        self.queue.len()
    }
}

/// One sound started (for tests and `--sound-log`).
#[derive(Debug, Clone, PartialEq)]
pub struct Played {
    pub kind: &'static str,
    pub name: String,
    pub at: Option<[f32; 3]>,
    pub handle: SoundHandle,
}

/// A generic group's live state.
#[derive(Debug, Default, Clone)]
struct GenericState {
    /// Game ms of the next play; 0 when not timed.
    next: i64,
    handle: SoundHandle,
}

/// Per-entity live state.
#[derive(Debug, Clone)]
struct EntState {
    def: Rc<DefSound>,
    /// Destroyable state handles by code.
    states: HashMap<u8, SoundHandle>,
    generic: Vec<GenericState>,
    /// Health percent, alive and in_build last frame (buildings).
    pct: f32,
    alive: bool,
    in_build: bool,
    /// Units inside (people ambient).
    inside: usize,
    /// Clip and rounded frame last frame (frame notifies).
    clip: Option<(String, i32)>,
    /// The home a unit was inside last frame (door sounds).
    home: Option<Id>,
}

/// What the world sound driver needs to see each frame.
pub struct View<'a> {
    pub world: &'a World,
    pub models: &'a crate::models::Models,
    /// Render camera position (the ask range is measured from it, 0x680390).
    pub eye: [f32; 3],
    pub selected: Option<Id>,
}

pub struct WorldSound {
    vfs: Arc<Vfs>,
    index: Option<m2_render::scene::DefIndex>,
    defs: HashMap<String, Rc<DefSound>>,
    ents: HashMap<Id, EntState>,
    asks: Option<Asks>,
    /// Weapon name -> `s_soundtype`; (unit class, armour grade) -> `s_soundtype`
    /// (unit_decour.xml; equipping sets `attackprop` / `hitprop`, 0x58da30).
    weapon_snd: HashMap<String, String>,
    armour_snd: HashMap<(String, i32), String>,
    selected: Option<Id>,
    /// Map entities with their own `"sound"` node (`dummy_snd` emitters,
    /// some hens): the groups replace the def's; position from the map.
    overrides: HashMap<Id, (Rc<DefSound>, [f32; 2], Option<f32>)>,
    /// Every sound started, when set.
    pub log: Option<Vec<Played>>,
    /// Door effect def -> its `{fx {sound ..}}` name.
    door_fx: HashMap<String, Option<String>>,
    /// Building model bones (model space, lower-case names) and def scale,
    /// per def name.
    bones: HashMap<String, Option<(HashMap<String, [f32; 3]>, f32)>>,
    /// The advisor's voice lines, see `voice` / `message_voice`.
    voices: Voices,
}

/// The two voice notifiers [O, REA rest-b 0x49c590, 0x49c630, 0x49cab0,
/// 0x49cbb0, 0x49c8a0, 0x49ce20]: a message's line (object 0xa13448) and
/// an event-log row's line (object 0xa13468).
#[derive(Default)]
struct Voices {
    /// 0xa13448 +0xc: the message line waiting (one slot, the latest wins).
    msg_queued: Option<String>,
    /// 0xa13448 +8: the message line speaking, until its channel is quiet.
    msg_speaking: Option<String>,
    /// 0xa13468 +8: the row line waiting.
    row: Option<String>,
    /// A message box was closed since the last update (see
    /// `message_box_closed`).
    box_closed: bool,
    /// The game plays the two lines on two channels, the message's on
    /// 0xa13408 and the row's on 0xa1340c (0x49cbb0 / 0x49c8a0 take a
    /// reference on each before 0x495860); the port has one `message`
    /// slot, so this says whose line it holds (true: the row's).
    row_playing: bool,
}

impl Voices {
    /// 0x49cab0's channel test (0x4947f0 on 0xa1340c): a row line sounds.
    fn row_busy(&self, eng: &Engine) -> bool {
        self.row_playing && eng.message_playing()
    }
    /// 0x49cbb0's end test (0x4947f0 on 0xa13408): a message line sounds.
    fn message_busy(&self, eng: &Engine) -> bool {
        !self.row_playing && eng.message_playing()
    }
}

fn decour_sounds(vfs: &Vfs) -> (HashMap<String, String>, HashMap<(String, i32), String>) {
    let (mut w, mut a) = (HashMap::new(), HashMap::new());
    let s = |n: &m2_txml::Node, k: &str| n.value(k).and_then(|v| v.as_str()).map(str::to_owned);
    for data in vfs.read_merged("gamedata/units/unit_decour.xml").unwrap_or_default() {
        let Ok(root) = m2_txml::parse_any(&data) else { continue };
        for ws in root.children_named("Weapons") {
            for g in ws.children_named("WeaponGroup") {
                for wp in g.children_named("Weapon") {
                    if let (Some(n), Some(t)) = (s(wp, "name"), s(wp, "soundtype")) {
                        w.insert(n.to_ascii_lowercase(), t);
                    }
                }
            }
        }
        for us in root.children_named("Units") {
            for u in us.children_named("Unit") {
                let Some(class) = s(u, "class") else { continue };
                for ar in u.children_named("Armour") {
                    for set in ar.children_named("Set") {
                        let grade = set.value("grade").and_then(|v| v.as_f32()).unwrap_or(0.0) as i32;
                        if let Some(t) = s(set, "soundtype") {
                            a.insert((class.to_ascii_lowercase(), grade), t);
                        }
                    }
                }
            }
        }
    }
    (w, a)
}

/// The loading screen's voice (0x4083e0, a new mission from a `.mi`):
/// Localization::GenerateBriefingKey (0x409cc0) makes `#<mission>_briefing`
/// from the map's name and VoiceNotifier (0x49cdc0, `#` keys) plays
/// `music/voice/<key>.mp3` on the message channel. The port has no loading
/// screen, so it starts with the mission [I: whether the real loading
/// screen stops it when the mission begins].
pub fn briefing_voice(vfs: &Vfs, map_dir: &str) -> Option<String> {
    let name = map_dir.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next()?.to_ascii_lowercase();
    if name.is_empty() {
        return None;
    }
    let path = format!("music/voice/#{name}_briefing.mp3");
    vfs.exists(&path).then_some(path)
}

fn pos3(e: &Ent) -> [f32; 3] {
    [e.pos.x, e.pos.y, e.z]
}

fn pct(e: &Ent) -> f32 {
    if e.max_hp > 0.0 {
        e.hp / e.max_hp * 100.0
    } else {
        100.0
    }
}

/// Health thresholds crossed (0x4e2090): 25 before 50 before 75.
pub fn threshold(a: f32, b: f32) -> Option<u8> {
    let (lo, hi) = if b <= a { (b, a) } else { (a, b) };
    let crosses = |t: f32| !(t <= lo || hi <= t);
    if crosses(25.0) {
        Some(code::LIVE_25)
    } else if crosses(50.0) {
        Some(code::LIVE_50)
    } else if crosses(75.0) {
        Some(code::LIVE_75)
    } else {
        None
    }
}

/// A building's health change (0x542af0 with `built` = not under
/// construction): the codes to raise, and whether to stop IS_BUILDING.
/// Each raised code says whether it is instant.
pub fn health_events(old: f32, new: f32, built: bool) -> (Vec<(u8, bool)>, bool) {
    let mut out = Vec::new();
    if built && ((new as f64).ceil() - (old as f64).ceil()).abs() >= 1.0 {
        if let Some(c) = threshold(old, new) {
            out.push((c, false));
        }
    }
    let mut stop_building = false;
    if new >= 100.0 {
        stop_building = true;
    } else if old < new && !built {
        out.push((code::IS_BUILDING, false));
    }
    if new <= 1.192_092_9e-7 {
        out.push((code::DESTROIED, true));
    }
    (out, stop_building)
}

impl WorldSound {
    pub fn new(vfs: Arc<Vfs>) -> WorldSound {
        let (weapon_snd, armour_snd) = decour_sounds(&vfs);
        WorldSound { vfs, index: None, defs: HashMap::new(), ents: HashMap::new(), asks: None, weapon_snd, armour_snd, selected: None, overrides: HashMap::new(), log: None, door_fx: HashMap::new(), bones: HashMap::new(), voices: Voices::default() }
    }

    /// Read the map's per-entity `"sound"` nodes (`{dir}/map`). The map's
    /// `dummy_snd` entities carry the river, lake, swamp and bird sounds
    /// this way (a recording of the original plays them from 0x4910a0).
    pub fn load_map(&mut self, dir: &str) {
        let path = format!("{}/map", dir.trim_end_matches('/'));
        let Ok(data) = self.vfs.read(&path) else { return };
        let Ok(doc) = m2_sdl::parse(&data) else { return };
        for n in doc.nodes() {
            if !n.name.eq_ignore_ascii_case("entity") {
                continue;
            }
            let Some(snd) = n.children().find(|c| c.quoted_name && c.name.eq_ignore_ascii_case("sound")) else { continue };
            let (Some(def), Some(id)) = (n.value(0).and_then(Value::as_str), n.value(1).and_then(Value::as_i64)) else { continue };
            let Some(p) = n.child("position") else { continue };
            let c = |i: usize| p.value(i).and_then(Value::as_f64).map(|v| v as f32);
            let (Some(x), Some(y)) = (c(0), c(1)) else { continue };
            let mut d = (*self.def(def)).clone();
            d.groups = DefSound::groups(snd);
            self.overrides.insert(id as Id, (Rc::new(d), [x, y], c(2)));
        }
    }

    /// The sound data of a def, loaded once.
    pub fn def(&mut self, name: &str) -> Rc<DefSound> {
        let key = name.to_ascii_lowercase();
        if let Some(d) = self.defs.get(&key) {
            return d.clone();
        }
        let index = self.index.get_or_insert_with(|| m2_render::scene::DefIndex::new(&self.vfs));
        let d = index.path(&key).and_then(|p| m2_def::EntityDef::load(&self.vfs, p, None).ok()).map(|d| DefSound::from_def(&d)).unwrap_or_default();
        let d = Rc::new(d);
        self.defs.insert(key, d.clone());
        d
    }

    /// An entity's `attackprop` / `hitprop` / `cryhitprop`: the equipped
    /// weapon's or armour's sound type (0x58da30 sets it when equipped),
    /// else the def's `snd_props`.
    pub fn prop(&mut self, e: &Ent, tag: &str) -> Option<String> {
        for it in &e.fighter.items {
            match (tag, it) {
                ("attackprop", m2_game::items::Item::Weapon(n)) => {
                    if let Some(t) = self.weapon_snd.get(&n.to_ascii_lowercase()) {
                        return Some(t.clone());
                    }
                }
                ("hitprop", m2_game::items::Item::Armour { class, grade }) => {
                    if let Some(t) = self.armour_snd.get(&(class.to_ascii_lowercase(), *grade)) {
                        return Some(t.clone());
                    }
                }
                _ => {}
            }
        }
        self.def(&e.def.name).props.get(tag).cloned()
    }

    fn played(&mut self, kind: &'static str, name: &str, at: Option<[f32; 3]>, handle: SoundHandle) {
        if let Some(l) = self.log.as_mut() {
            l.push(Played { kind, name: name.to_owned(), at, handle });
        }
    }

    /// The desc player (0x67a800): a template picks its desc (0x496430,
    /// `rand() % n`); positional descs play in 3-D at `at`, others in 2-D.
    fn play_desc(&mut self, eng: &mut Engine, kind: &'static str, d: &Desc, at: [f32; 3]) -> SoundHandle {
        let (name, posi, looped) = match &d.template {
            Some(t) => {
                // Playlists::choose with the engine's CRT generator.
                let Some(descs) = eng.defs().playlists.templates.iter().find(|x| x.name.eq_ignore_ascii_case(t) && !x.descs.is_empty()).map(|x| x.descs.clone()) else { return INVALID };
                let c = &descs[eng.crt.next() as usize % descs.len()];
                (c.name.clone(), c.posi, c.looped)
            }
            None => (d.name.clone(), d.posi, d.looped),
        };
        if name.is_empty() {
            return INVALID;
        }
        let h = if posi { eng.play_3d(&name, at, looped) } else { eng.play_2d(&name, looped) };
        if h != INVALID {
            self.played(kind, &name, posi.then_some(at), h);
        }
        h
    }

    fn play_template(&mut self, eng: &mut Engine, kind: &'static str, template: &str, at: [f32; 3]) -> SoundHandle {
        let d = Desc { template: Some(template.to_owned()), ..Default::default() };
        self.play_desc(eng, kind, &d, at)
    }

    /// DestroyableBGroup (0x4921e0) for event `c` of entity `id`.
    fn destroyable(&mut self, eng: &mut Engine, id: Id, at: [f32; 3], c: u8, instant: bool) {
        let Some(st) = self.ents.get(&id) else { return };
        let Some(states) = st.def.destroyable().cloned() else { return };
        let Some((_, desc)) = states.iter().find(|s| s.0 == c).cloned() else { return };
        let playing = |s: &EntState, eng: &Engine, c: u8| s.states.get(&c).is_some_and(|&h| eng.is_playing(h));
        let st = &self.ents[&id];
        if c == code::DESTROIED && !playing(st, eng, c) {
            let hs: Vec<SoundHandle> = st.states.values().copied().collect();
            for h in hs {
                eng.stop(h);
            }
            self.ents.get_mut(&id).unwrap().states.clear();
        }
        if desc.is_empty() {
            return;
        }
        if instant {
            self.play_desc(eng, "state", &desc, at);
            return;
        }
        if playing(&self.ents[&id], eng, c) {
            return;
        }
        if matches!(c, code::LIVE_75 | code::LIVE_50 | code::LIVE_25) {
            for f in [code::LIVE_75, code::LIVE_50, code::LIVE_25] {
                if let Some(h) = self.ents.get_mut(&id).unwrap().states.remove(&f) {
                    eng.stop(h);
                }
            }
        }
        let h = self.play_desc(eng, "state", &desc, at);
        self.ents.get_mut(&id).unwrap().states.insert(c, h);
    }

    /// 0x679a20 with vt+0x14: stop the state's sound.
    fn stop_state(&mut self, eng: &mut Engine, id: Id, c: u8) {
        if let Some(h) = self.ents.get_mut(&id).and_then(|s| s.states.remove(&c)) {
            eng.stop(h);
        }
    }

    fn reschedule(eng: &mut Engine, now: i64, period: f32, rand: f32) -> i64 {
        // 0x490e30: t = (rand() % 100000) * rand * 1e-5; next = now -
        // round((t + period) * -1000).
        let t = if rand > 0.0 { ((eng.crt.next() % 100_000) as f32 * rand) as f64 * 1e-5 } else { 0.0 };
        let t = t as f32;
        now - (((t + period) as f64) * -1000.0).round_ties_even() as i64
    }

    /// An event-log row's advisor line (0x49cfa0 -> 0x49ce20): a `#id` key
    /// of two or more characters is taken only while the row channel
    /// 0xa1340c is quiet (0x49cab0: channel check 0x4947f0; its other test,
    /// the row notifier's +0x18 below 3.0 (0x9b44d8), is a fade time that
    /// 0x49c8a0 holds at 3.0 while the row channel sounds and counts down
    /// after, so it adds nothing), else dropped; a message line speaking on
    /// its own channel does not drop it. It waits in one slot (the latest
    /// wins) until no message line waits or speaks (0x49c8a0 tests the
    /// message notifier's +8 / +0xc, 0xa13450 / 0xa13454), then plays
    /// music/voice/#id.mp3 (`update_voices`).
    pub fn voice(&mut self, eng: &mut Engine, key: &str) {
        if key.len() >= 2 && key.starts_with('#') && !self.voices.row_busy(eng) {
            self.voices.row = Some(key.to_owned());
        }
    }

    /// A message's advisor line (0x49cdc0 -> 0x49c630): a `#id` key waits
    /// in one slot (the latest wins) whatever plays, and the speaking line
    /// is let go (0x49c630 empties +8 as it fills +0xc), so the new line
    /// starts at the next update even while the old one still sounds; the
    /// start waits only for the row channel (0x49cbb0 tests 0x49cab0).
    /// (0x49c630's other branch, the string at 0xa13410, comes from a
    /// closed message box: `message_box_closed`.)
    fn message_voice(&mut self, key: &str) {
        if key.len() >= 2 && key.starts_with('#') {
            self.voices.msg_queued = Some(key.to_owned());
            self.voices.msg_speaking = None;
        }
    }

    /// The front message box was closed. Its close 0x5de200 calls
    /// 0x49cfe0(8), which hands 0x49cdc0 the string at 0xa13410: 0x49c630's
    /// other branch stops the message channel 0xa13408 and empties both
    /// message slots [O, REA kai-decomp 0x5de200, rest-b 0x49cfe0,
    /// 0x49c630]. Applied at the next `update_voices`.
    pub fn message_box_closed(&mut self) {
        self.voices.box_closed = true;
    }

    fn play_voice(&mut self, eng: &mut Engine, key: &str, row: bool) {
        let path = format!("music/voice/{key}.mp3");
        self.voices.row_playing = row;
        if self.vfs.exists(&path) {
            if let Err(err) = eng.play_message(&path) {
                eprintln!("advisor voice {path}: {err}");
            }
            self.played("voice", &path, None, INVALID);
        }
    }

    /// The notifiers' updates, once a frame. 0x49cbb0: a waiting message
    /// line starts when none speaks and the row channel is quiet; a
    /// speaking one ends when its own channel (0xa13408) is quiet again
    /// (the game then tells the message box, 0x5de9e0, and fades the
    /// ducking back; the fade, whose end +0x1c the test also waits for, is
    /// not modelled). 0x49c8a0: the row line plays when no message line
    /// waits or speaks.
    pub fn update_voices(&mut self, eng: &mut Engine) {
        if std::mem::take(&mut self.voices.box_closed) {
            if self.voices.message_busy(eng) {
                eng.music_stop("message", None, 0.0);
            }
            self.voices.msg_queued = None;
            self.voices.msg_speaking = None;
        }
        if self.voices.msg_speaking.is_none() && self.voices.msg_queued.is_some() && !self.voices.row_busy(eng) {
            let k = self.voices.msg_queued.take().unwrap();
            self.play_voice(eng, &k, false);
            self.voices.msg_speaking = Some(k);
        } else if self.voices.msg_speaking.is_some() && self.voices.msg_queued.is_none() && !self.voices.message_busy(eng) {
            self.voices.msg_speaking = None;
        }
        if self.voices.msg_queued.is_none() && self.voices.msg_speaking.is_none() {
            if let Some(k) = self.voices.row.take() {
                self.play_voice(eng, &k, true);
            }
        }
    }

    /// One presentation frame: entity sounds, then the world's events.
    /// Effects started on units (actions, hits, level-ups, spell targets):
    /// an effect listed in snd_effect.xml plays its playlist where it
    /// starts. GlobalSoundDesc::InitLoad (0x496d20) reads the
    /// `effect`/`playlist` pairs into the map at +0x20 of the desc object
    /// (app +0x28); the reader of that map was not found [I: played at
    /// the effect's start, like the player spells].
    pub fn effect_sounds(&mut self, eng: &mut Engine, started: &[(String, [f32; 3])]) {
        for (fx, at) in started {
            if let Some(p) = eng.defs().effects.playlist(fx).map(str::to_owned) {
                self.play_template(eng, "effect", &p, *at);
            }
        }
    }

    pub fn frame(&mut self, eng: &mut Engine, v: &View, events: &[Event]) {
        let w = v.world;
        let now = w.now();
        if self.asks.is_none() {
            self.asks = Some(Asks::new(eng.defs()));
        }
        self.update_voices(eng);
        // Entities gone: their sounds end.
        let gone: Vec<Id> = self.ents.keys().filter(|id| !w.ents.contains_key(id) && !self.overrides.contains_key(id)).copied().collect();
        for id in gone {
            if let Some(s) = self.ents.remove(&id) {
                for h in s.states.values().chain(s.generic.iter().map(|g| &g.handle)) {
                    eng.stop(*h);
                }
            }
        }
        let mut inside: HashMap<Id, usize> = HashMap::new();
        for e in w.ents.values() {
            if let Some(b) = e.inside {
                *inside.entry(b).or_default() += 1;
            }
        }
        let ids: Vec<Id> = w.ents.keys().copied().collect();
        for id in ids {
            let e = &w.ents[&id];
            let at = pos3(e);
            if !self.ents.contains_key(&id) {
                let def = match self.overrides.get(&id) {
                    Some(o) => o.0.clone(),
                    None => self.def(&e.def.name),
                };
                self.attach(eng, id, def, at, e.alive, now, pct(e), e.in_build);
            }
            self.entity(eng, v, e, now, inside.get(&id).copied().unwrap_or(0));
        }
        // Map emitters the world has no entity for.
        let emitters: Vec<(Id, Rc<DefSound>, [f32; 3])> = self
            .overrides
            .iter()
            .filter(|(id, _)| !w.ents.contains_key(id))
            .map(|(id, (d, p, z))| (*id, d.clone(), [p[0], p[1], z.unwrap_or_else(|| w.ground(m2_sim::loco::V2::new(p[0], p[1])))]))
            .collect();
        for (id, def, at) in emitters {
            if !self.ents.contains_key(&id) {
                self.attach(eng, id, def, at, true, now, 100.0, false);
            }
            self.generic(eng, id, at, true, now);
        }
        // Selection (0x4e2180): 9 under construction, else 10; instant.
        if v.selected != self.selected {
            self.selected = v.selected;
            if let Some(e) = v.selected.and_then(|id| w.ents.get(&id)) {
                let c = if !e.is_unit() && e.in_build { code::BUILDING_IS_SELECTED } else { code::READY_IS_SELECTED };
                self.destroyable(eng, e.id, pos3(e), c, true);
            }
        }
        for ev in events {
            self.event(eng, v, ev, now);
        }
        let pos_of = |id: Id| w.ents.get(&id).map(pos3);
        if let Some(a) = self.asks.as_mut() {
            a.update(eng, now, pos_of, &mut self.log);
        }
    }

    /// A sound owner appears: generic groups schedule their first play
    /// (0x490ea0 -> 0x490e30) or, without a timer, play now (0x490cb0).
    #[allow(clippy::too_many_arguments)]
    fn attach(&mut self, eng: &mut Engine, id: Id, def: Rc<DefSound>, at: [f32; 3], alive: bool, now: i64, pct: f32, in_build: bool) {
        let mut generic = Vec::new();
        for g in &def.groups {
            if let Group::Generic { desc, period, rand } = g {
                let mut s = GenericState { next: 0, handle: INVALID };
                if period + rand > 0.0 {
                    s.next = Self::reschedule(eng, now, *period, *rand);
                } else if alive {
                    s.handle = self.play_desc(eng, "generic", desc, at);
                }
                generic.push(s);
            }
        }
        self.ents.insert(id, EntState { def, states: HashMap::new(), generic, pct, alive, in_build, inside: 0, clip: None, home: None });
    }

    /// Generic groups each frame (0x4910a0): a timed group plays when due;
    /// a looped desc (+0x34 [I]) starts again whenever it is not playing,
    /// so an emitter out of range starts once the listener comes near
    /// (the recording shows the river emitters retried every quant).
    fn generic(&mut self, eng: &mut Engine, id: Id, at: [f32; 3], alive: bool, now: i64) {
        let def = self.ents[&id].def.clone();
        let mut gi = 0;
        for g in &def.groups {
            let Group::Generic { desc, period, rand } = g else { continue };
            let s = self.ents[&id].generic[gi].clone();
            let mut s2 = s.clone();
            let timed = period + rand > 0.0;
            let due = timed && (s.next == 0 || s.next <= now);
            let lapsed = desc.looped && !eng.is_playing(s.handle);
            if alive && (due || lapsed) {
                eng.stop(s.handle);
                s2.handle = self.play_desc(eng, "generic", desc, at);
                s2.next = if timed { Self::reschedule(eng, now, *period, *rand) } else { 0 };
            } else if s.handle != INVALID {
                eng.update_position(s.handle, at);
            }
            self.ents.get_mut(&id).unwrap().generic[gi] = s2;
            gi += 1;
        }
    }

    fn entity(&mut self, eng: &mut Engine, v: &View, e: &Ent, now: i64, inside: usize) {
        let id = e.id;
        let at = pos3(e);
        let def = self.ents[&id].def.clone();
        self.generic(eng, id, at, e.alive, now);
        // Buildings: health, destruction, people (0x542af0, 0x56c2f0).
        if def.destroyable().is_some() {
            let st = &self.ents[&id];
            let (old, was_alive, old_inside) = (st.pct, st.alive, st.inside);
            let new = if e.alive { pct(e) } else { 0.0 };
            if new != old || (was_alive && !e.alive) {
                let (codes, stop) = health_events(old, new, !e.in_build);
                if stop {
                    self.stop_state(eng, id, code::IS_BUILDING);
                }
                for (c, instant) in codes {
                    self.destroyable(eng, id, at, c, instant);
                }
            }
            if inside > 0 && old_inside == 0 {
                self.destroyable(eng, id, at, code::PEOPLE_AMBIENT, false);
            } else if inside == 0 && old_inside > 0 {
                self.stop_state(eng, id, code::PEOPLE_AMBIENT);
            }
            let st = self.ents.get_mut(&id).unwrap();
            st.pct = new;
            st.inside = inside;
        }
        let st = self.ents.get_mut(&id).unwrap();
        st.alive = e.alive;
        st.in_build = e.in_build;
        if e.is_unit() && st.home != e.inside {
            let old = std::mem::replace(&mut st.home, e.inside);
            // Leaving (0x56ba80 -> 0x5352d0), then entering (0x56c2f0 -> 0x535270).
            if let Some(b) = old {
                self.door(eng, v.world, b, 1);
            }
            if let Some(b) = e.inside {
                self.door(eng, v.world, b, 0);
            }
        }
        let st = self.ents.get_mut(&id).unwrap();
        // Frame notifies (0x679c90 on notify 0x38): only for an entity the
        // player sees (0x574690).
        if e.is_unit() && e.visible() && v.world.seen(e) {
            if let Some((clip, frame)) = v.models.unit_clip(e) {
                let clip = clip.to_ascii_lowercase();
                let f = m2_sim::anim::round_half_away(frame);
                let prev = match &st.clip {
                    Some((c, p)) if *c == clip => Some(*p),
                    _ => None,
                };
                st.clip = Some((clip.clone(), f));
                let due: Vec<String> = def
                    .frames
                    .get(&clip)
                    .map(|list| {
                        list.iter()
                            .filter(|(ef, _)| match prev {
                                None => *ef <= f,
                                Some(p) if f >= p => *ef > p && *ef <= f,
                                // Wrapped round a looping clip.
                                Some(p) => *ef > p || *ef <= f,
                            })
                            .map(|(_, t)| t.clone())
                            .collect()
                    })
                    .unwrap_or_default();
                for t in due {
                    self.play_template(eng, "frame", &t, at);
                }
            }
        } else {
            st.clip = None;
        }
    }

    fn event(&mut self, eng: &mut Engine, v: &View, ev: &Event, now: i64) {
        let w = v.world;
        match ev {
            Event::Hit { target, attacker } => {
                // 0x4e21f0 with event 8: attacker attackprop x target
                // hitprop (0x496520), then the target's cryhitprop.
                let (Some(t), Some(a)) = (w.ents.get(target), w.ents.get(attacker)) else { return };
                let at = pos3(t);
                if let (Some(wp), Some(ar)) = (self.prop(a, "attackprop"), self.prop(t, "hitprop")) {
                    if let Some(p) = eng.defs().materials.as_ref().and_then(|m| m.playlist(&wp, &ar)).map(str::to_owned) {
                        self.play_template(eng, "hit", &p, at);
                    }
                }
                if let Some(cry) = self.prop(t, "cryhitprop") {
                    self.play_template(eng, "cry", &cry, at);
                }
            }
            Event::Ask { unit, event } => self.ask(eng, v, *unit, event, now),
            // 0x679e30 event 0xd: 0x4e1f60 plays the template `chest_open`
            // (0xad0990) at the chest, instant.
            Event::LootOpened(id) => {
                if let Some(e) = w.ents.get(id) {
                    self.play_template(eng, "chest", "chest_open", pos3(e));
                }
            }
            // 0x679e30 events 0x11 / 0x12: `caravan_exited` (0xad0994) /
            // `caravan_arrived` (0xad0998), only for the local player's
            // caravans (kingdom == 0x6549f0's).
            Event::Caravan { kingdom, at, arrived } => {
                if kingdom.is_some() && *kingdom == w.player {
                    self.play_template(eng, "caravan", if *arrived { "caravan_arrived" } else { "caravan_exited" }, *at);
                }
            }
            Event::LevelUp(id, _) => self.ask(eng, v, *id, "level_up", now),
            Event::Message(key) | Event::MessageBox { message: key, .. } => self.message_voice(key),
            Event::CastAt { spell, at } => {
                let fx = w.spells.get(spell).map(|s| s.player_spell_gfx.clone()).unwrap_or_default();
                if let Some(p) = eng.defs().effects.playlist(&fx).map(str::to_owned) {
                    let z = w.ground(*at);
                    self.play_template(eng, "spell", &p, [at.x, at.y, z]);
                }
            }
            _ => {}
        }
    }

    /// The door sound of home `b`: the VisualStateManager's ENTERING_HERO
    /// (`slot` 0) or EXITING_HERO (1) effect spawned at its bone (0x535a30
    /// mode 1); the effect's `{fx {sound ..}}` plays there in 3-D, once
    /// (recorded: `misc/door_open` / `misc/door_close`, flags 1, from
    /// 0x535d98).
    fn door(&mut self, eng: &mut Engine, w: &World, b: Id, slot: usize) {
        let Some(e) = w.ents.get(&b) else { return };
        let def = self.def(&e.def.name);
        let Some((bone, fx)) = def.doors[slot].clone() else { return };
        let Some(name) = self.door_sound(&fx) else { return };
        let at = self.bone_at(e, &bone).unwrap_or_else(|| pos3(e));
        let d = Desc { name, posi: true, ..Default::default() };
        self.play_desc(eng, "door", &d, at);
    }

    fn door_sound(&mut self, fx: &str) -> Option<String> {
        let key = fx.to_ascii_lowercase();
        if let Some(s) = self.door_fx.get(&key) {
            return s.clone();
        }
        let index = self.index.get_or_insert_with(|| m2_render::scene::DefIndex::new(&self.vfs));
        let s = index
            .path(&key)
            .and_then(|p| self.vfs.read(p).ok())
            .and_then(|d| m2_sdl::parse(&d).ok())
            .and_then(|doc| {
                doc.nodes()
                    .filter(|n| n.name.eq_ignore_ascii_case("fx"))
                    .find_map(|n| n.child("sound").and_then(|c| c.value(0)).and_then(Value::as_str).map(str::to_owned))
            });
        self.door_fx.insert(key, s.clone());
        s
    }

    /// World position of a bone of building `e`: eBone::Find from the
    /// entity's root bone (0x535a30 mode 1) reaches the bones of the pieces
    /// linked by its `structure` too (the castle's door bone `object31_l0_`
    /// is in the piece `object31_l0_dust_castle`). Model space through the
    /// def scale, the facing and the spot, as the fire points
    /// (`visuals::building_bone`).
    pub fn bone_at(&mut self, e: &Ent, bone: &str) -> Option<[f32; 3]> {
        let key = e.def.name.to_ascii_lowercase();
        if !self.bones.contains_key(&key) {
            let v = self.load_bones(&key, &e.def.dir);
            self.bones.insert(key.clone(), v);
        }
        let (map, scale) = self.bones.get(&key)?.as_ref()?;
        let p = map.get(&bone.to_ascii_lowercase())?;
        let f = glam::Vec3::new(e.fwd.x, e.fwd.y, 0.0).normalize_or(glam::Vec3::X);
        let rot = glam::Mat3::from_cols(f, glam::Vec3::new(-f.y, f.x, 0.0), glam::Vec3::Z) * *scale;
        Some((rot * glam::Vec3::from(*p) + glam::Vec3::new(e.pos.x, e.pos.y, e.z)).into())
    }

    fn load_bones(&mut self, key: &str, dir: &str) -> Option<(HashMap<String, [f32; 3]>, f32)> {
        let model = m2_render::scene::Model::load(&self.vfs, dir)?;
        let index = self.index.get_or_insert_with(|| m2_render::scene::DefIndex::new(&self.vfs));
        let path = index.path(key).map(str::to_owned);
        let scale = path
            .as_deref()
            .and_then(|p| self.vfs.read(p).ok())
            .and_then(|d| m2_sdl::parse(&d).ok())
            .and_then(|doc| doc.nodes().filter_map(m2_render::scene::def_scale).last())
            .unwrap_or(1.0);
        let world = model.skeleton.world();
        let mut map: HashMap<String, [f32; 3]> = model.skeleton.bones.iter().zip(&world).map(|(b, w)| (b.name.to_ascii_lowercase(), w.pos)).collect();
        let info = m2_render::scene::DefInfo::load(&self.vfs, path.as_deref());
        for (place, piece) in info.building.map(|b| b.places).unwrap_or_default() {
            let Some(b) = model.skeleton.find(&place) else { continue };
            let Some(ppath) = index.path(&piece.to_ascii_lowercase()).map(str::to_owned) else { continue };
            let pdir = ppath.rsplit_once('/').map_or("", |p| p.0);
            let Some(pm) = m2_render::scene::Model::load(&self.vfs, pdir) else { continue };
            for (pb, pw) in pm.skeleton.bones.iter().zip(pm.skeleton.world()) {
                map.entry(pb.name.to_ascii_lowercase()).or_insert_with(|| pw.then(&world[b]).pos);
            }
        }
        Some((map, scale))
    }

    /// Ask 0x680820: the local player's units only (+ 0x680390).
    fn ask(&mut self, eng: &mut Engine, v: &View, unit: Id, event: &str, now: i64) {
        let w = v.world;
        let Some(e) = w.ents.get(&unit) else { return };
        if e.kingdom.is_none() || e.kingdom != w.player || !e.visible() {
            return;
        }
        let Some(row) = Asks::row(e) else { return };
        let at = pos3(e);
        if let Some(a) = self.asks.as_mut() {
            a.ask(eng, unit, row, at, v.eye, event, now);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thresholds_follow_0x4e2090() {
        assert_eq!(threshold(80.0, 70.0), Some(code::LIVE_75));
        assert_eq!(threshold(80.0, 20.0), Some(code::LIVE_25));
        assert_eq!(threshold(60.0, 40.0), Some(code::LIVE_50));
        assert_eq!(threshold(40.0, 60.0), Some(code::LIVE_50));
        assert_eq!(threshold(75.0, 70.0), None);
        assert_eq!(threshold(80.0, 75.0), None);
    }

    #[test]
    fn health_events_follow_0x542af0() {
        // Construction: rising health loops the construction sound; 100 stops it.
        assert_eq!(health_events(10.0, 12.0, false), (vec![(code::IS_BUILDING, false)], false));
        assert_eq!(health_events(99.0, 100.0, false), (vec![], true));
        // A finished building on fire, then destroyed.
        assert_eq!(health_events(80.0, 70.0, true), (vec![(code::LIVE_75, false)], false));
        assert_eq!(health_events(20.0, 0.0, true), (vec![(code::DESTROIED, true)], false));
        // Both within one whole percent (same ceiling): no threshold check.
        assert_eq!(health_events(75.9, 75.1, true), (vec![], false));
        // The ceilings differ, so 75 counts as crossed.
        assert_eq!(health_events(75.4, 74.9, true), (vec![(code::LIVE_75, false)], false));
    }

    /// The install's sound data parses the way the game reads it: the
    /// warrior's guild states, the hens' timer, the archer's shot frame, the
    /// hero weapon and armour materials and the ask table.
    #[test]
    fn install_world_sound_data() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let vfs = Arc::new(vfs);
        let mut ws = WorldSound::new(vfs.clone());
        let g = ws.def("guild_warrior");
        let st = g.destroyable().expect("guild states");
        let fire = st.iter().find(|s| s.0 == code::LIVE_25).expect("25% fire");
        assert!(fire.1.looped && fire.1.posi && fire.1.name.contains("fire"), "{fire:?}");
        let sel = st.iter().find(|s| s.0 == code::READY_IS_SELECTED).expect("select");
        assert!(!sel.1.posi);
        let hen = ws.def("chicken");
        assert!(hen.groups.iter().any(|g| matches!(g, Group::Generic { period, rand, .. } if *period == 45.0 && *rand == 5.0)), "{:?}", hen.groups);
        let ranger = ws.def("hero_hunter");
        assert!(ranger.frames.values().flatten().any(|f| f.1.ends_with("shot_snd")), "{:?}", ranger.frames);
        assert!(!ws.weapon_snd.is_empty() && !ws.armour_snd.is_empty());
        let e = m2_audio::engine::Engine::from_vfs(vfs, m2_audio::manager::SoundConfig::default());
        let m = e.defs().materials.as_ref().expect("materials");
        assert!(m.playlist("arrow_light", "flesh").is_some());
        assert_eq!(e.defs().asks.range_max, Some(70.0));
        let t = ask_table(e.defs());
        let warrior = ASK_TYPES.iter().position(|x| *x == "warrior").unwrap();
        let lvl = ASK_EVENTS.iter().position(|x| *x == "level_up").unwrap();
        assert!(t[warrior][lvl].prob > 0.0 && !t[warrior][lvl].vals[0].is_empty(), "{:?}", t[warrior][lvl]);
    }

    /// Ask 0x680390 draw for draw against a record_sound.js recording (each
    /// ask with the unit, its position, the camera and xRnd::std before and
    /// after; default r48, 13_giant_ogre, 1,146 asks). From the recorded std
    /// state the port's ask must make the game's draws: none out of range,
    /// one for a failed probability, else the variant, the skip-counter
    /// draw (askRndMinCount/MaxCount) and the delay when queued. The queue
    /// empties as voices end (playback, not replayed here), so it is
    /// cleared before each ask: a game skip the port queues is counted as a
    /// queue skip; every skip the port makes from the counter alone must be
    /// a game skip.
    #[test]
    fn oracle_ask_draws() {
        let path = std::env::var("M2_ORACLE_ASK").unwrap_or_else(|_| "D:/m2native/target/oracle-recordings/r48-27408/m2oracle-27408-sound.jsonl".into());
        let (Ok(text), Some(vfs)) = (std::fs::read_to_string(&path), m2_game::install::vfs()) else { return };
        let vfs = Arc::new(vfs);
        let mut defs = crate::world::defs::Defs::new(&vfs);
        let mut eng = m2_audio::engine::Engine::from_vfs(vfs.clone(), m2_audio::manager::SoundConfig::default());
        let mut asks = Asks::new(eng.defs());
        let mut ids: HashMap<String, Id> = HashMap::new();
        let (mut n, mut queue_skips, mut by_draws) = (0, 0, [0usize; 5]);
        for r in text.lines().filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok()).filter(|r| r["ev"] == "ask") {
            let (Some(name), Some(ev)) = (r["name"].as_str(), r["event"].as_u64()) else { continue };
            let v3 = |k: &str| -> [f32; 3] { std::array::from_fn(|i| r[k][i].as_f64().unwrap() as f32) };
            let st = |k: &str, i: usize| r[k][i].as_u64().unwrap() as u32;
            let def = defs.get(&vfs, name).expect("the unit's def");
            let Some(row) = ASK_TYPES.iter().position(|t| def.has_class(t)) else {
                assert_eq!(st("std_after", 1), st("std", 1), "{name}: no ask row, no draws");
                continue;
            };
            let next = ids.len() as Id + 1;
            let unit = *ids.entry(r["unit"].as_str().unwrap().to_owned()).or_insert(next);
            eng.sound.rng = m2_audio::rng::StdRandom { seed: st("std", 0), calls: st("std", 1) };
            asks.queue.clear();
            let out = asks.ask(&mut eng, unit, row, v3("pos"), v3("eye"), ASK_EVENTS[ev as usize], r["now"].as_i64().unwrap());
            let game = st("std_after", 1) - st("std", 1);
            let port = eng.sound.rng.calls - st("std", 1);
            by_draws[game.min(4) as usize] += 1;
            n += 1;
            if game == port {
                assert_eq!(eng.sound.rng.seed, st("std_after", 0));
            } else {
                // The queue was full, or held this type and event.
                assert!(game + 1 == port && matches!(out, AskOutcome::Queued { .. }), "{name} {} at {}: game {game} draws, port {port} ({out:?})", ASK_EVENTS[ev as usize], r["now"]);
                queue_skips += 1;
            }
        }
        eprintln!("{n} asks, by game draws {by_draws:?}; {queue_skips} queue skips");
        assert!(n > 100);
    }

    /// single_01 with warriors set on a rogue house: the fight sounds (hits,
    /// frame notifies are off without models), the house's fire states and
    /// its crash, and the warriors' voices all start, read from the world's
    /// events only.
    /// snd_effect.xml names effects the actions start on units
    /// (action_effects.xml): those are the ones `effect_sounds` voices.
    #[test]
    fn install_action_effects_have_sounds() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let defs = m2_audio::defs::SoundDefs::load(&vfs);
        let looks = crate::visuals::Looks::load(&vfs);
        let mut names: Vec<&str> = looks.actions.values().flat_map(|a| [&a.caster, &a.weapon, &a.target, &a.arrow]).map(|s| s.effect.as_str()).filter(|e| defs.effects.playlist(e).is_some()).collect();
        names.sort();
        names.dedup();
        eprintln!("{} of {} snd_effect pairs are action effects: {names:?}", names.len(), defs.effects.pairs.len());
        assert!(!names.is_empty());
    }

    /// The loading screen's voice key (0x409cc0): campaign maps have one,
    /// the single missions none.
    #[test]
    fn install_briefing_voices() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        assert_eq!(briefing_voice(&vfs, "map/campaign_01/11_tutorial").as_deref(), Some("music/voice/#11_tutorial_briefing.mp3"));
        assert_eq!(briefing_voice(&vfs, "map/single_missions/single_01/"), None);
    }

    /// Door sounds: units going in and out of homes play the
    /// The voice notifiers [O, 0x49ce20 / 0x49c8a0 / 0x49cbb0]: a row line
    /// asked for while a line plays is dropped (run r72-8476: the guild_mage
    /// row's `#NewBuilding_Adviser_ask` 311 ms after the guild_cleric row's,
    /// which streamed at 6331 ms, never streamed [R]); a message line waits
    /// for the channel and keeps a row line back until it has spoken.
    #[test]
    fn install_voice_notifiers_drop_and_wait() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let vfs = Arc::new(vfs);
        let mut eng = m2_audio::engine::Engine::from_vfs(vfs.clone(), m2_audio::manager::SoundConfig::default());
        let mut ws = WorldSound::new(vfs);
        ws.log = Some(Vec::new());
        let voices = |ws: &mut WorldSound| ws.log.as_mut().unwrap().drain(..).filter(|p| p.kind == "voice").map(|p| p.name).collect::<Vec<_>>();
        ws.voice(&mut eng, "#NewBuilding_Adviser_ask");
        ws.update_voices(&mut eng);
        assert_eq!(voices(&mut ws), ["music/voice/#NewBuilding_Adviser_ask.mp3"]);
        assert!(eng.message_playing());
        eng.render_offline(48_000 / 3);
        ws.voice(&mut eng, "#NewBuilding_Adviser_ask");
        ws.update_voices(&mut eng);
        assert!(voices(&mut ws).is_empty(), "a row line while one plays is dropped");
        // A message line waits for the channel.
        ws.message_voice("#QuestComp_Adviser_text1");
        ws.update_voices(&mut eng);
        assert!(voices(&mut ws).is_empty());
        let mut n = 0;
        while eng.message_playing() && n < 600 {
            eng.render_offline(4800);
            n += 1;
        }
        assert!(!eng.message_playing(), "the first line never ended");
        // The message line speaks; a row line taken now waits behind it.
        ws.update_voices(&mut eng);
        assert_eq!(voices(&mut ws), ["music/voice/#QuestComp_Adviser_text1.mp3"]);
        ws.voices.row = Some("#ResearchComp_Adviser_ask".into());
        ws.update_voices(&mut eng);
        assert!(voices(&mut ws).is_empty(), "the row line waits for the message line");
        let mut n = 0;
        while eng.message_playing() && n < 600 {
            eng.render_offline(4800);
            n += 1;
        }
        ws.update_voices(&mut eng);
        ws.update_voices(&mut eng);
        assert_eq!(voices(&mut ws), ["music/voice/#ResearchComp_Adviser_ask.mp3"]);
        let mut n = 0;
        while eng.message_playing() && n < 600 {
            eng.render_offline(4800);
            n += 1;
        }
        // A message line speaking does not drop a row line (the row gate
        // looks at the row channel only); the row waits behind it.
        ws.message_voice("#QuestComp_Adviser_text1");
        ws.update_voices(&mut eng);
        assert_eq!(voices(&mut ws), ["music/voice/#QuestComp_Adviser_text1.mp3"]);
        ws.voice(&mut eng, "#NewBuilding_Adviser_ask");
        assert_eq!(ws.voices.row.as_deref(), Some("#NewBuilding_Adviser_ask"), "taken while the message speaks");
        // A new message line lets the speaking one go and starts at once.
        ws.message_voice("#ResearchComp_Adviser_ask");
        ws.update_voices(&mut eng);
        assert_eq!(voices(&mut ws), ["music/voice/#ResearchComp_Adviser_ask.mp3"]);
        let mut n = 0;
        while eng.message_playing() && n < 600 {
            eng.render_offline(4800);
            n += 1;
        }
        ws.update_voices(&mut eng);
        ws.update_voices(&mut eng);
        assert_eq!(voices(&mut ws), ["music/voice/#NewBuilding_Adviser_ask.mp3"]);
        let mut n = 0;
        while eng.message_playing() && n < 600 {
            eng.render_offline(4800);
            n += 1;
        }
        // Closing the box stops its line at once and lets a held row play.
        ws.message_voice("#QuestComp_Adviser_text1");
        ws.update_voices(&mut eng);
        assert_eq!(voices(&mut ws), ["music/voice/#QuestComp_Adviser_text1.mp3"]);
        ws.voice(&mut eng, "#ResearchComp_Adviser_ask");
        ws.message_box_closed();
        ws.update_voices(&mut eng);
        assert_eq!(voices(&mut ws), ["music/voice/#ResearchComp_Adviser_ask.mp3"], "the row plays in the same update");
    }

    /// VisualStateManager effects' sounds at the door bone. The recording
    /// of single_01 (record_sound.js) has `misc/door_open` and
    /// `misc/door_close` at the castle at (17.457, 22.884, 9.251) [R].
    #[test]
    fn install_door_sounds() {
        use crate::world::{World, TICK_MS};
        let Some(vfs) = m2_game::install::vfs() else { return };
        let vfs = Arc::new(vfs);
        let mut w = World::load(vfs.clone(), "map/single_missions/single_01", 0.0, 3).expect("single_01 loads");
        let mut eng = m2_audio::engine::Engine::from_vfs(vfs.clone(), m2_audio::manager::SoundConfig::default());
        let mut ws = WorldSound::new(vfs);
        ws.log = Some(Vec::new());
        let models = crate::models::Models::default();
        w.quant(TICK_MS);
        let castle = w.ents.values().find(|e| e.def.name.eq_ignore_ascii_case("castle")).map(|e| e.id).expect("castle");
        let d = ws.def("castle");
        let (bone, fx) = d.doors[0].clone().expect("castle entering desc");
        assert_eq!(ws.door_sound(&fx).as_deref(), Some("misc/door_open"));
        assert_eq!(d.doors[1].as_ref().and_then(|x| ws.door_sound(&x.1.clone())).as_deref(), Some("misc/door_close"));
        let at = ws.bone_at(&w.ents[&castle], &bone).expect("door bone");
        let rec = [17.456_98_f32, 22.884_281, 9.251_1];
        eprintln!("castle door {at:?}, recorded {rec:?}");
        // x and y match to the float; z is 5 cm high, the castle's own
        // height offset (visual-compare.md: the start camera target, the
        // castle's door_p, is 3 cm high at scale 0.6).
        assert!((at[0] - rec[0]).abs() < 1e-3 && (at[1] - rec[1]).abs() < 1e-3, "castle door {at:?} vs {rec:?}");
        assert!((at[2] - rec[2]).abs() < 0.06, "castle door {at:?} vs {rec:?}");
        let eye = [at[0], at[1], at[2] + 40.0];
        eng.set_listener(eye, [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]);
        eng.set_camera(Some(eye));
        for _ in 0..3000 {
            w.quant(TICK_MS);
            let events = std::mem::take(&mut w.events);
            ws.frame(&mut eng, &View { world: &w, models: &models, eye, selected: None }, &events);
            eng.update(TICK_MS as f32 / 1000.0);
        }
        let log = ws.log.take().unwrap();
        let doors: Vec<_> = log.iter().filter(|p| p.kind == "door").collect();
        eprintln!("{} door sounds: {:?}", doors.len(), doors.iter().take(6).map(|p| (&p.name, p.at)).collect::<Vec<_>>());
        assert!(doors.iter().any(|p| p.name == "misc/door_open"), "no door opened");
        for p in &doors {
            assert!(eng.defs().catalog.resolves(&p.name), "{} does not resolve", p.name);
        }
    }

    #[test]
    fn install_fight_sounds() {
        use crate::world::{World, TICK_MS};
        let Some(vfs) = m2_game::install::vfs() else { return };
        let vfs = Arc::new(vfs);
        let mut w = World::load(vfs.clone(), "map/single_missions/single_01", 0.0, 3).expect("single_01 loads");
        let mut eng = m2_audio::engine::Engine::from_vfs(vfs.clone(), m2_audio::manager::SoundConfig::default());
        let mut ws = WorldSound::new(vfs);
        ws.load_map("map/single_missions/single_01");
        assert!(ws.overrides.len() >= 20, "{} map emitters", ws.overrides.len());
        ws.log = Some(Vec::new());
        let models = crate::models::Models::default();
        w.quant(TICK_MS);
        let house = w.ents.values().find(|e| e.tags.iter().any(|t| t == "rouge_house")).map(|e| e.id).unwrap();
        let p = w.ents[&house].pos;
        let r = w.ents[&house].def.radius + 3.0;
        for k in 0..3 {
            let a = k as f32 * 2.1;
            w.spawn_unit_at("hero_warrior", m2_sim::loco::V2::new(p.x + r * a.cos(), p.y + r * a.sin()), w.player, None);
        }
        let eye = [p.x, p.y, w.ground(p) + 40.0];
        eng.set_listener(eye, [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]);
        eng.set_camera(Some(eye));
        for _ in 0..6000 {
            w.quant(TICK_MS);
            let events = std::mem::take(&mut w.events);
            ws.frame(&mut eng, &View { world: &w, models: &models, eye, selected: None }, &events);
            eng.update(TICK_MS as f32 / 1000.0);
            if w.ents.get(&house).is_none_or(|e| !e.alive) {
                break;
            }
        }
        let log = ws.log.take().unwrap();
        let kinds = |k: &str| log.iter().filter(|p| p.kind == k).map(|p| p.name.as_str()).collect::<Vec<_>>();
        for k in ["hit", "cry", "state", "ask", "generic"] {
            let v = kinds(k);
            eprintln!("{k}: {} {:?}", v.len(), &v[..v.len().min(6)]);
        }
        for p in &log {
            assert!(eng.defs().catalog.resolves(&p.name), "{} does not resolve", p.name);
            assert_ne!(p.handle, INVALID, "{} did not start", p.name);
        }
        assert!(!kinds("hit").is_empty(), "no hit sounds: {log:?}");
        let states = kinds("state");
        assert!(states.iter().any(|n| n.contains("fire")), "no fire: {states:?}");
        assert!(states.iter().any(|n| n.contains("crash")), "no crash: {states:?}");
        assert!(!kinds("ask").is_empty(), "no voices: {log:?}");
        assert!(kinds("generic").iter().any(|n| n.starts_with("environment/")), "no map emitters");
    }

    /// Replays a recording of the original's sound starts
    /// (tools/oracle/record_sound.js in single_01, `M2_ORACLE_SOUND` names
    /// the .jsonl): the untimed emitters the original tries on its first
    /// quant are the map's untimed `dummy_snd` groups, and each timed
    /// emitter's gaps lie in `range + [0, 32767e-5 * rand]` (0x490e30 with
    /// the CRT's 15-bit rand()).
    #[test]
    fn oracle_door_sounds() {
        use crate::world::{World, TICK_MS};
        let (Ok(path), Some(vfs)) = (std::env::var("M2_ORACLE_SOUND"), m2_game::install::vfs()) else { return };
        let vfs = Arc::new(vfs);
        let mut w = World::load(vfs.clone(), "map/single_missions/single_01", 0.0, 3).expect("single_01 loads");
        w.quant(TICK_MS);
        let mut ws = WorldSound::new(vfs);
        // Every home's door sounds at its bone.
        let mut doors: Vec<(String, [f32; 3])> = Vec::new();
        let mut spots: Vec<[f32; 2]> = Vec::new();
        for e in w.ents.values().filter(|e| !e.is_unit()) {
            spots.push([e.pos.x, e.pos.y]);
            let d = ws.def(&e.def.name);
            for (bone, fx) in d.doors.iter().flatten() {
                if let (Some(name), Some(at)) = (ws.door_sound(fx), ws.bone_at(e, bone)) {
                    doors.push((name, at));
                }
            }
        }
        let text = std::fs::read_to_string(&path).expect("recording");
        let (mut n, mut later) = (0, 0);
        for r in text.lines().filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok()) {
            let name = r["name"].as_str().unwrap_or("");
            if r["ev"] != "alloc" || !name.starts_with("misc/door_") {
                continue;
            }
            let p: Vec<f32> = (0..3).map(|i| r["pos"][i].as_f64().unwrap() as f32).collect();
            assert_eq!(r["flags"].as_i64(), Some(1), "door sounds are positional one-shots");
            let hit = doors.iter().find(|(dn, at)| dn == name && (at[0] - p[0]).abs() < 1e-3 && (at[1] - p[1]).abs() < 1e-3 && (at[2] - p[2]).abs() < 0.06);
            if hit.is_some() {
                n += 1;
            } else {
                // A building raised during the recorded run (none of the
                // map's stands there).
                assert!(!spots.iter().any(|s| (s[0] - p[0]).hypot(s[1] - p[1]) < 6.0), "{name} at {p:?}: a home stands there but its door is elsewhere");
                later += 1;
            }
        }
        eprintln!("{n} recorded door sounds at a map home's door bone; {later} at buildings raised later");
        assert!(n > 0);
    }

    #[test]
    fn oracle_sound_emitters() {
        let (Ok(path), Some(vfs)) = (std::env::var("M2_ORACLE_SOUND"), m2_game::install::vfs()) else { return };
        let mut ws = WorldSound::new(Arc::new(vfs));
        ws.load_map("map/single_missions/single_01");
        let text = std::fs::read_to_string(&path).expect("recording");
        let rows: Vec<serde_json::Value> = text.lines().filter_map(|l| serde_json::from_str(l).ok()).filter(|r: &serde_json::Value| r["ev"] == "alloc").collect();
        let pos = |r: &serde_json::Value| [r["pos"][0].as_f64().unwrap() as f32, r["pos"][1].as_f64().unwrap() as f32];
        let near = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).abs() < 0.01 && (a[1] - b[1]).abs() < 0.01;
        let t0 = rows.iter().filter_map(|r| r["now"].as_i64()).filter(|t| *t >= 0).min().unwrap();
        let mut first: Vec<(String, [f32; 2])> = rows.iter().filter(|r| r["now"].as_i64() == Some(t0)).map(|r| (r["name"].as_str().unwrap().to_owned(), pos(r))).collect();
        let mut want: Vec<(String, [f32; 2])> = ws
            .overrides
            .values()
            .flat_map(|(d, p, _)| {
                d.groups.iter().filter_map(move |g| match g {
                    Group::Generic { desc, period, rand } if period + rand <= 0.0 && desc.template.is_none() => Some((desc.name.clone(), *p)),
                    _ => None,
                })
            })
            .collect();
        let key = |x: &(String, [f32; 2])| (x.0.clone(), (x.1[0] * 100.0) as i64, (x.1[1] * 100.0) as i64);
        first.sort_by_key(key);
        want.sort_by_key(key);
        assert_eq!(first.len(), want.len(), "first quant {first:?} vs map {want:?}");
        for (a, b) in first.iter().zip(&want) {
            assert!(a.0 == b.0 && near(a.1, b.1), "{a:?} vs {b:?}");
        }
        let mut checked = 0;
        for (d, p, _) in ws.overrides.values() {
            for g in &d.groups {
                let Group::Generic { period, rand, .. } = g else { continue };
                if period + rand <= 0.0 {
                    continue;
                }
                let starts: Vec<i64> = rows.iter().filter(|r| near(pos(r), *p) && r["exe"][0] == "0x67a8ef").filter_map(|r| r["now"].as_i64()).collect();
                for w in starts.windows(2) {
                    let gap = (w[1] - w[0]) as f32 / 1000.0;
                    // One quant (<= 0.1 s) of slack: the check runs per quant.
                    assert!(gap >= *period - 0.001 && gap <= period + 0.32767 * rand + 0.1, "gap {gap} for range {period} rand {rand} at {p:?}");
                    checked += 1;
                }
            }
        }
        assert!(checked > 10, "{checked} gaps checked");
    }

    #[test]
    fn state_codes() {
        assert_eq!(code::of("building_25_live"), Some(code::LIVE_25));
        assert_eq!(code::of("BUILDING_IS_BUILDING"), Some(code::IS_BUILDING));
        assert_eq!(code::of("nope"), None);
    }
}
