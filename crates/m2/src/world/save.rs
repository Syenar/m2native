//! A running mission's state, as a save game stores it (docs/saves.md).
//!
//! The shipped game writes a save as the scene's storeable entities and
//! their extenders in three layers (`map.sav`, `mission.sav`, `state.sav`,
//! `xScene::eManager::Store`), plus the kingdoms' explored fog maps
//! (`kingdoms.fogmap.tga`) and a header (`info.sav`). The port keeps the same
//! information in its own format: everything the world tick changes is
//! stored here, and what it only reads (the map, the definitions, the
//! mission script) is read again from the install on load. The path network
//! is rebuilt from the map too, unless buildings were raised or destroyed:
//! then it is stored whole (obstacles, free lists, queued rebuilds).
//!
//! [`World::state`] gives the bytes (postcard, so every float keeps its
//! exact bits), [`World::restore`] loads the mission and puts them back.
//! A world restored at tick N runs on exactly as the one it was saved from:
//! the state hash after N + M ticks is the same (`world::tests`).

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::sync::Arc;

use anyhow::{anyhow, Result};
use m2_game::buildings::spawn::data::ProgramDb;
use m2_game::buildings::spawn::exec::ExecRef;
use m2_game::buildings::spawn::finder::PlaceFinder;
use m2_game::economy::income::DaysCounter;
use m2_game::economy::kingdom::Kingdoms;
use m2_game::mission::run::MissionSave;
use m2_sim::clock::QuantControl;
use m2_sim::num::Lcg;
use m2_vfs::Vfs;
use serde::{Deserialize, Serialize};

use super::defs::{DefData, Defs};
use super::{fight, fog, Ent, Id, World};

/// Version of the state layout; a save of another version is refused.
/// 35: the path networks follow the state as their changes since the map
/// load ([`super::navsave`]) instead of whole in `nav` / `nav_shadow`.
/// 36: then the units fading at a building's door ([`super::ai::Fade`]).
/// 37: the same layout, the networks on Build's grid (ftol(side / S + 1)
/// blocks); a save below 37 is restored on the grid it was made on
/// ([`super::nav::legacy_grid`]), and a world restored from one keeps that
/// grid and saves as 36.
/// 38: the same layout, the level load's grass clearing made by the map's
/// buildground dummies; a save below 38 is restored with the buildings'
/// clearing it was made with ([`super::nav::legacy_grass`]) and a world
/// restored from one saves as 37 (36 on the old grid).
/// 39: then the guard towers' behaviours (`Ent::beh`) and the units'
/// AnimationsFSM first-quant flag (`Unit::fsm_new`), and whether each
/// entity had its first quant (`Ent::quanted`); a save below 39 has none of
/// them: its towers start new behaviours at their next quant, and its
/// entities are past their first.
/// 40: then the movers' legs (`Motion::idle`: the time since the last move
/// ended) and each move's legs wait, destination and blocked-step repath
/// state (`Move::wait`, `dest`, `repaths`, `repath_due`); a save below 40
/// has idle legs and moves without them.
/// 41: then the m2sensors' infrequent quant sections
/// ([`super::SensorSection`]); a save below 41 rebuilds them from the
/// sensors it has, started unless all its members are new (`Ent::quanted`
/// clear).
/// 42: then the units' poses ([`super::pose::PoseState`]: the eZones
/// timer, the boundary box, the bones and the legs animation) and the
/// creatures' states ([`super::creatures::Creature`]); a save below 42 has
/// none: its units keep their bind boxes until their zone timers, started
/// then, first fire, and its creatures start afresh from the map in state
/// 4 [I].
/// 43: then each move's obstacle lookahead (`Move::look`: the polyline and
/// the interval tables of 0x41f720); a move restored without it tests the
/// curve's point instead of the polyline's until its next path.
/// 44: then each script thread's `delay_days` target (the new-day count it
/// waits for, [`m2_game::mission::run::Mission::day_waits`]); a save below
/// 44 stored that wait as a time, converted to the day count it stood for.
/// 45: then each kingdom's `caps_synced` (the HUD tax counters' first sync,
/// [`m2_game::economy::kingdom::Kingdom::sync_hud_caps`]), so a loaded game
/// keeps the player's minimums; a save below 45 counts a kingdom as synced
/// when its minimums differ from the mission's.
/// 46: then the day of the event log's last low-treasury row
/// (`World::treasury_row_day`, whose check draws `xRnd::std`); a save
/// below 46 starts it at 0, as a new game does (the panel, which kept it
/// before, started at 0 on every load).
/// 47: then the fights' RotateTasks and elixir Periodics
/// ([`super::ai::FightExtra`], by unit); a save below 47 has none: a
/// unit that was turning to strike decides again at its next update, and
/// its elixir timer starts afresh. After them the swings' blends and
/// attack states, the entities a `Health lock` unlock freed from a
/// cut-scene's global lock, and the buildings' pieces (their built and
/// broken parts since a fall, the piece defs whose volumes took their
/// random points, the zone timers due, the falls still to rest) and the
/// dead units' death animations, then the units' AnimationsFSM subsets
/// ([`super::pose::AnimRun`]), each read as empty when absent.
/// 48: then the dead units' UnitDeath phases ([`super::death::Death`])
/// and the perks' tick residue by unit
/// ([`m2_game::combat::Perks::tick_residue`]); a save below 48 lays each
/// dead unit's phase timers end to end from its death time and has no
/// residue.
/// 49: then the researched part of the SpellBooks.
/// 50: then the units that carry the grave's volume (`World::graves`); a
/// save below 50 gives it to the dead units in phases 3 to 6.
/// 51: then the broken pieces' rigid bodies (`World::piece_bodies`) and
/// the piece defs' body inputs (`World::piece_mass`); the pieces' list of
/// straight-fall rests is written empty. A save below 51 rests each of
/// those falls when it lands, with no body. Then each network's landscape
/// queue (`nav::Nav::landscape`), which a save below 51 has empty (its
/// changes were run at once). Then the PopulationManager by kingdom (max,
/// reserved, member slots), which a save below 51 has empty. Then the pose
/// each unit's zones last boxed (`pose::PoseState::zoned`, its volumes'
/// matrices); a save below 51 (or an early 51 without it) has none, the
/// volumes then taking the unit's pose until its next rebuild. Then the
/// refused piece pairs (`World::piece_ignore`), so a restore replays the
/// falls as the unbroken world does; a save without them (below 51, or an
/// early 51) rebuilds them from the pieces standing at the next fall.
pub const STATE_VERSION: u32 = 51;
/// The oldest layout still read: 34, the networks whole.
pub const OLDEST_STATE_VERSION: u32 = 34;

/// PopulationManager records by kingdom: (max, reserved, member slots).
type PopulationState = BTreeMap<u32, (i64, i64, Vec<Option<Id>>)>;

thread_local! {
    /// The definitions a load resolves entity defs against.
    static DEFS: RefCell<Option<(Arc<Vfs>, Defs)>> = const { RefCell::new(None) };
}

/// `Ent::def` is stored as the def's name and looked up again on load.
pub mod def_ref {
    use super::*;

    pub fn serialize<S: serde::Serializer>(d: &Rc<DefData>, s: S) -> Result<S::Ok, S::Error> {
        d.name.serialize(s)
    }

    pub fn deserialize<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Rc<DefData>, D::Error> {
        let name = String::deserialize(d)?;
        DEFS.with(|c| {
            let mut c = c.borrow_mut();
            let (vfs, defs) = c.as_mut().ok_or_else(|| serde::de::Error::custom("no definitions to load against"))?;
            defs.get(vfs, &name).ok_or_else(|| serde::de::Error::custom(format!("unknown definition {name}")))
        })
    }
}

/// What a save stores (field order is the format; [`StateIn`] mirrors it).
#[derive(Serialize)]
struct StateOut<'a> {
    version: u32,
    dir: &'a str,
    seed: u32,
    clock: &'a QuantControl,
    rng: &'a Lcg,
    rng_std: &'a Lcg,
    task_rng: &'a Lcg,
    ents: &'a BTreeMap<Id, Ent>,
    next_id: Id,
    kingdoms: &'a Kingdoms,
    player: Option<usize>,
    days: &'a DaysCounter,
    locals: &'a ProgramDb,
    finder: &'a PlaceFinder<ExecRef>,
    war: &'a Vec<Vec<bool>>,
    hits: &'a Vec<(Id, Id, f32)>,
    mission: MissionSave,
    outcome: Option<bool>,
    missiles: &'a Vec<fight::Missile>,
    quants: u64,
    fog: &'a Option<fog::WorldFog>,
    flags: &'a Vec<super::build::Flag>,
    inventions: &'a BTreeMap<usize, std::collections::BTreeSet<String>>,
    lab_inventions: &'a BTreeMap<Id, Vec<String>>,
    /// The path network once buildings were raised or destroyed in play
    /// (None: as the map load builds it).
    nav: Option<&'a m2_sim::pnet::Network>,
    /// The other networks, with `nav` (empty while it is None).
    nav_shadow: &'a [super::nav::Shadow],
    /// The entity areas, with `nav`.
    nav_areas: Option<&'a BTreeMap<u32, Vec<m2_sim::loco::V2>>>,
    safety: &'a Option<m2_game::targets::safety::SafetyField<usize>>,
    magic: &'a super::magic::MagicState,
    script: &'a super::mstate::ScriptState,
    heroes: &'a super::heroes::Heroes,
    mp: &'a Option<super::mp::MpState>,
    stats: &'a crate::stats::Stats,
    /// The heightfield samples the buildings' flattening changed.
    land: &'a BTreeMap<u32, i16>,
    /// The play-time flattening's source samples and land-mesh vertex
    /// heights (v34).
    land_src: &'a BTreeMap<u32, i16>,
    land_mesh_z: &'a BTreeMap<u32, f32>,
    felled: &'a BTreeMap<i64, super::Fall>,
    markers: &'a Vec<super::markers::Marker>,
    /// The randomizer mode (RandomizationManager +0x3c) and the zones
    /// RandomizeALL moved (v29).
    randomization: bool,
    rnd_zone_moves: &'a Vec<super::randomize::ZoneMove>,
}

#[derive(Deserialize)]
struct StateIn {
    version: u32,
    dir: String,
    seed: u32,
    clock: QuantControl,
    rng: Lcg,
    rng_std: Lcg,
    task_rng: Lcg,
    ents: BTreeMap<Id, Ent>,
    next_id: Id,
    kingdoms: Kingdoms,
    player: Option<usize>,
    days: DaysCounter,
    locals: ProgramDb,
    finder: PlaceFinder<ExecRef>,
    war: Vec<Vec<bool>>,
    hits: Vec<(Id, Id, f32)>,
    mission: MissionSave,
    outcome: Option<bool>,
    missiles: Vec<fight::Missile>,
    quants: u64,
    fog: Option<fog::WorldFog>,
    flags: Vec<super::build::Flag>,
    inventions: BTreeMap<usize, std::collections::BTreeSet<String>>,
    lab_inventions: BTreeMap<Id, Vec<String>>,
    nav: Option<m2_sim::pnet::Network>,
    nav_shadow: Vec<super::nav::Shadow>,
    nav_areas: Option<BTreeMap<u32, Vec<m2_sim::loco::V2>>>,
    safety: Option<m2_game::targets::safety::SafetyField<usize>>,
    magic: super::magic::MagicState,
    script: super::mstate::ScriptState,
    heroes: super::heroes::Heroes,
    mp: Option<super::mp::MpState>,
    stats: crate::stats::Stats,
    land: BTreeMap<u32, i16>,
    land_src: BTreeMap<u32, i16>,
    land_mesh_z: BTreeMap<u32, f32>,
    felled: BTreeMap<i64, super::Fall>,
    markers: Vec<super::markers::Marker>,
    randomization: bool,
    rnd_zone_moves: Vec<super::randomize::ZoneMove>,
}

/// The map folder and seed a state was saved with, without loading it.
pub fn state_head(bytes: &[u8]) -> Result<(String, u32)> {
    state_head_version(bytes).map(|(d, s, _)| (d, s))
}

/// [`state_head`] and the state's version.
pub fn state_head_version(bytes: &[u8]) -> Result<(String, u32, u32)> {
    #[derive(Deserialize)]
    struct Head {
        version: u32,
        dir: String,
        seed: u32,
    }
    let h: Head = postcard::from_bytes(bytes).map_err(|e| anyhow!("save state: {e}"))?;
    if !(OLDEST_STATE_VERSION..=STATE_VERSION).contains(&h.version) {
        return Err(anyhow!("save state version {} (this program reads {OLDEST_STATE_VERSION} to {STATE_VERSION})", h.version));
    }
    Ok((h.dir, h.seed, h.version))
}

impl World {
    /// The world's state as save bytes.
    pub fn state(&self) -> Result<Vec<u8>> {
        self.state_as(None, true, STATE_VERSION)
    }

    /// A STATE_VERSION 34 save, the networks whole; with `strip` the shadows
    /// as saves before 2026-12-26 kept them (obstacles and block edges, no
    /// trees, nodes or portals).
    #[cfg(test)]
    pub fn state_v34(&self, strip: bool) -> Result<Vec<u8>> {
        let mut shadow = self.nav.shadow.clone();
        if strip {
            for sh in &mut shadow {
                let n = &mut sh.net;
                n.nodes.clear();
                n.portals.clear();
                n.node_free.clear();
                n.portal_free.clear();
                for b in &mut n.blocks {
                    b.tree.clear();
                    b.nodes.clear();
                }
            }
        }
        self.state_as(Some(&shadow), false, STATE_VERSION)
    }

    /// A STATE_VERSION 35 save: no door fades.
    #[cfg(test)]
    pub fn state_v35(&self) -> Result<Vec<u8>> {
        self.state_as(None, false, STATE_VERSION)
    }

    /// A STATE_VERSION 50 save: the pieces as straight falls resting where
    /// and when their bodies are (in a second), no bodies.
    #[cfg(test)]
    pub fn state_v50(&self) -> Result<Vec<u8>> {
        self.state_as(None, true, 50)
    }

    /// A STATE_VERSION 45 save: the trailer ends after the HUD caps sync
    /// (no treasury-row day or anything after it).
    #[cfg(test)]
    pub fn state_v45(&self) -> Result<Vec<u8>> {
        self.state_as(None, true, 45)
    }

    /// With `v34` the version 34 layout and these shadows; without `fades`
    /// version 35; `stop` below STATE_VERSION writes that older layout (45
    /// or 50).
    fn state_as(&self, v34: Option<&[super::nav::Shadow]>, fades: bool, stop: u32) -> Result<Vec<u8>> {
        let v50 = stop == 50;
        let whole = v34.is_some() && self.nav.edited;
        let out = StateOut {
            version: if v34.is_some() {
                OLDEST_STATE_VERSION
            } else if !fades {
                35
            } else if self.nav.legacy_grid {
                36
            } else if self.nav.legacy_grass {
                37
            } else if stop < STATE_VERSION {
                stop
            } else {
                STATE_VERSION
            },
            dir: &self.dir,
            seed: self.seed,
            clock: &self.clock,
            rng: &self.rng,
            rng_std: &self.rng_std,
            task_rng: &self.task_rng,
            ents: &self.ents,
            next_id: self.next_id,
            kingdoms: &self.kingdoms,
            player: self.player,
            days: &self.days,
            locals: &self.locals,
            finder: &self.finder,
            war: &self.war,
            hits: &self.hits,
            mission: self.mission.save(),
            outcome: self.outcome,
            missiles: &self.missiles,
            quants: self.quants,
            fog: &self.fog,
            flags: &self.flags,
            inventions: &self.inventions,
            lab_inventions: &self.lab_inventions,
            nav: if whole { self.nav.net.as_ref() } else { None },
            nav_shadow: if whole { v34.unwrap_or(&[]) } else { &[] },
            nav_areas: if whole { Some(&self.nav.areas) } else { None },
            safety: &self.safety,
            magic: &self.magic,
            script: &self.script,
            heroes: &self.heroes,
            mp: &self.mp,
            stats: &self.stats,
            land: &self.land,
            land_src: &self.land_src,
            land_mesh_z: &self.land_mesh_z,
            felled: &self.felled,
            markers: &self.markers,
            randomization: self.randomization,
            rnd_zone_moves: &self.rnd_zone_moves,
        };
        let bytes = postcard::to_allocvec(&out).map_err(|e| anyhow!("save state: {e}"))?;
        if v34.is_some() {
            return Ok(bytes);
        }
        // The networks' changes follow (STATE_VERSION 35), then the door
        // fades (36), then the sensor sections (41), then the poses (42).
        let bytes = postcard::to_extend(&self.nav.delta(), bytes).map_err(|e| anyhow!("save state: {e}"))?;
        if !fades {
            return Ok(bytes);
        }
        let bytes = postcard::to_extend(&self.fades, bytes).map_err(|e| anyhow!("save state: {e}"))?;
        let bytes = postcard::to_extend(&self.sensors, bytes).map_err(|e| anyhow!("save state: {e}"))?;
        let bytes = postcard::to_extend(&self.poses, bytes).map_err(|e| anyhow!("save state: {e}"))?;
        let bytes = postcard::to_extend(&self.creatures, bytes).map_err(|e| anyhow!("save state: {e}"))?;
        let bytes = postcard::to_extend(&self.mission.day_waits(), bytes).map_err(|e| anyhow!("save state: {e}"))?;
        let caps: Vec<bool> = self.kingdoms.list.iter().map(|k| k.caps_synced).collect();
        let bytes = postcard::to_extend(&caps, bytes).map_err(|e| anyhow!("save state: {e}"))?;
        if stop == 45 {
            return Ok(bytes);
        }
        let bytes = postcard::to_extend(&self.treasury_row_day, bytes).map_err(|e| anyhow!("save state: {e}"))?;
        let bytes = postcard::to_extend(&self.fight_extras(), bytes).map_err(|e| anyhow!("save state: {e}"))?;
        let bytes = postcard::to_extend(&self.swing_extras(), bytes).map_err(|e| anyhow!("save state: {e}"))?;
        let bytes = postcard::to_extend(&self.script.global_unlocked, bytes).map_err(|e| anyhow!("save state: {e}"))?;
        // Only the pieces of buildings still there.
        let memo: BTreeMap<Id, super::build::PieceMemo> = self.piece_memo.iter().filter(|(id, _)| self.ents.contains_key(id)).map(|(k, v)| (*k, v.clone())).collect();
        let no_rests: Vec<(i64, [f32; 3])> = if v50 { self.piece_bodies.iter().map(|p| (p.rest_at.unwrap_or(self.now() + 1000), p.at)).collect() } else { Vec::new() };
        let bytes = postcard::to_extend(&(memo, &self.pieces_sampled, &self.piece_zone_draws, &no_rests, &self.death_poses), bytes).map_err(|e| anyhow!("save state: {e}"))?;
        let bytes = postcard::to_extend(&self.anim_runs, bytes).map_err(|e| anyhow!("save state: {e}"))?;
        // STATE_VERSION 48: the dead units' UnitDeath phases, then the
        // perks' tick residue by unit.
        let residue: BTreeMap<Id, ([f32; 3], [f32; 3])> = self.ents.values().filter(|e| e.fighter.perks.residue != Default::default()).map(|e| (e.id, e.fighter.perks.residue)).collect();
        let bytes = postcard::to_extend(&(&self.deaths, residue), bytes).map_err(|e| anyhow!("save state: {e}"))?;
        // STATE_VERSION 49: the researched part of the SpellBooks.
        let bytes = postcard::to_extend(&self.spell_books, bytes).map_err(|e| anyhow!("save state: {e}"))?;
        // STATE_VERSION 50: the units that carry the grave's volume.
        let bytes = postcard::to_extend(&self.graves, bytes).map_err(|e| anyhow!("save state: {e}"))?;
        if v50 {
            return Ok(bytes);
        }
        // STATE_VERSION 51: the pieces' bodies and the piece defs' inputs.
        let bytes = postcard::to_extend(&(&self.piece_bodies, &self.piece_mass), bytes).map_err(|e| anyhow!("save state: {e}"))?;
        let bytes = postcard::to_extend(&self.nav.landscape, bytes).map_err(|e| anyhow!("save state: {e}"))?;
        let bytes = postcard::to_extend(&self.population_state(), bytes).map_err(|e| anyhow!("save state: {e}"))?;
        // Then the poses the units' zones last boxed, which their volumes
        // follow (`PoseState::zoned`).
        let zoned: BTreeMap<Id, &super::pose::Pose> = self.poses.iter().filter_map(|(id, p)| Some((*id, p.zoned.as_ref()?))).collect();
        let bytes = postcard::to_extend(&zoned, bytes).map_err(|e| anyhow!("save state: {e}"))?;
        // Then the refused piece pairs (`World::piece_ignore`).
        postcard::to_extend(&self.piece_ignore, bytes).map_err(|e| anyhow!("save state: {e}"))
    }

    /// The PopulationManager as saved (STATE_VERSION 51): by kingdom, max,
    /// reserved and the member slots (an empty slot is a deleted member).
    fn population_state(&self) -> PopulationState {
        self.population.kingdoms.iter().map(|(k, p)| (*k, (p.max, p.reserved, p.members.iter().map(|m| m.map(|e| e.0)).collect()))).collect()
    }

    fn set_population_state(&mut self, s: PopulationState) {
        use m2_game::buildings::hire::{residents::KingdomPopulation, EntityId};
        self.population.kingdoms = s.into_iter().map(|(k, (max, reserved, members))| (k, KingdomPopulation { max, reserved, members: members.into_iter().map(|m| m.map(EntityId)).collect() })).collect();
    }

    /// Load the mission a state was saved in, with the seed it was loaded
    /// with (the path network's build draws from it), and put the state
    /// back. `water` is the map's water altitude.
    pub fn restore(vfs: Arc<Vfs>, water: f32, bytes: &[u8]) -> Result<World> {
        let (dir, seed, version) = state_head_version(bytes)?;
        let mut w = super::nav::legacy_grid(version < 37, || super::nav::legacy_grass(version < 38, || World::load(vfs, &dir, water, seed)))?;
        w.apply_state(bytes)?;
        Ok(w)
    }

    /// Put a saved state on a world loaded from the same mission.
    pub fn apply_state(&mut self, bytes: &[u8]) -> Result<()> {
        let defs = std::mem::replace(&mut self.defs, Defs::new(&self.vfs));
        DEFS.with(|c| *c.borrow_mut() = Some((self.vfs.clone(), defs)));
        let r: Result<(StateIn, &[u8]), _> = postcard::take_from_bytes(bytes);
        let (_, defs) = DEFS.with(|c| c.borrow_mut().take()).expect("definitions");
        self.defs = defs;
        let (s, rest) = r.map_err(|e| anyhow!("save state: {e}"))?;
        if !(OLDEST_STATE_VERSION..=STATE_VERSION).contains(&s.version) {
            return Err(anyhow!("save state version {} (this program reads {OLDEST_STATE_VERSION} to {STATE_VERSION})", s.version));
        }
        let (nav_delta, rest): (Option<super::navsave::NavIn>, &[u8]) = if s.version >= 35 { postcard::take_from_bytes(rest).map_err(|e| anyhow!("save state networks: {e}"))? } else { (None, rest) };
        let (fades, rest): (BTreeMap<Id, super::ai::Fade>, &[u8]) = if s.version >= 36 { postcard::take_from_bytes(rest).map_err(|e| anyhow!("save state fades: {e}"))? } else { (BTreeMap::new(), rest) };
        self.fades = fades;
        // A world on an older grid saves under that grid's version with this
        // program's whole trailer (sensors, poses, creatures): a version
        // below 41 skips the sensors, and the poses and creatures are read
        // when they are there.
        let (sensors, rest): (Option<Vec<super::SensorSection>>, &[u8]) = if s.version >= 41 {
            let (v, rest) = postcard::take_from_bytes(rest).map_err(|e| anyhow!("save state sensors: {e}"))?;
            (Some(v), rest)
        } else if s.version >= 36 && !rest.is_empty() {
            let (_, rest): (Vec<super::SensorSection>, &[u8]) = postcard::take_from_bytes(rest).map_err(|e| anyhow!("save state sensors: {e}"))?;
            (None, rest)
        } else {
            (None, rest)
        };
        let (poses, creatures, rest): (Option<BTreeMap<Id, super::pose::PoseState>>, Option<BTreeMap<Id, super::creatures::Creature>>, &[u8]) = if s.version >= 42 || s.version >= 36 && !rest.is_empty() {
            let (p, rest) = postcard::take_from_bytes(rest).map_err(|e| anyhow!("save state poses: {e}"))?;
            let (c, rest) = postcard::take_from_bytes(rest).map_err(|e| anyhow!("save state creatures: {e}"))?;
            (Some(p), Some(c), rest)
        } else {
            (None, None, rest)
        };
        // The script threads' day waits (44; a world on an older grid
        // writes them under its grid's version too).
        let (day_waits, rest): (Option<Vec<Option<i64>>>, &[u8]) = if s.version >= 44 || s.version >= 36 && !rest.is_empty() {
            let (d, rest) = postcard::take_from_bytes(rest).map_err(|e| anyhow!("save state day waits: {e}"))?;
            (Some(d), rest)
        } else {
            (None, rest)
        };
        // The kingdoms' HUD caps syncs (45; likewise under an older grid's
        // version).
        let (caps, rest): (Option<Vec<bool>>, &[u8]) = if s.version >= 45 || s.version >= 36 && !rest.is_empty() {
            let (c, rest) = postcard::take_from_bytes(rest).map_err(|e| anyhow!("save state caps: {e}"))?;
            (Some(c), rest)
        } else {
            (None, rest)
        };
        // The last low-treasury row's day (46; likewise under an older
        // grid's version). Older saves start it at 0.
        let (treasury_row_day, rest): (i32, &[u8]) = if s.version >= 46 || s.version >= 36 && !rest.is_empty() {
            postcard::take_from_bytes(rest).map_err(|e| anyhow!("save state treasury day: {e}"))?
        } else {
            (0, rest)
        };
        // The fights' rotates and elixir timers (47; likewise under an older grid's version).
        let (rotates, rest): (BTreeMap<Id, super::ai::FightExtra>, &[u8]) = if s.version >= 47 || s.version >= 36 && !rest.is_empty() {
            postcard::take_from_bytes(rest).map_err(|e| anyhow!("save state rotates: {e}"))?
        } else {
            (BTreeMap::new(), rest)
        };
        // The swings' blends and attack states (47, after the rotates).
        let (swings, rest): (BTreeMap<Id, super::fight::SwingExtra>, &[u8]) = if rest.is_empty() { (BTreeMap::new(), rest) } else { postcard::take_from_bytes(rest).map_err(|e| anyhow!("save state swings: {e}"))? };
        // The entities a `Health lock` unlock freed from the cut-scene's
        // global lock (after the swings).
        let (global_unlocked, rest): (std::collections::BTreeSet<Id>, &[u8]) = if rest.is_empty() { (Default::default(), rest) } else { postcard::take_from_bytes(rest).map_err(|e| anyhow!("save state unlocked: {e}"))? };
        // The buildings' pieces (after the freed healths).
        type Pieces = (BTreeMap<Id, super::build::PieceMemo>, std::collections::BTreeSet<String>, Vec<i64>, Vec<(i64, [f32; 3])>, BTreeMap<Id, super::pose::DeathAnim>);
        let (pieces, rest): (Pieces, &[u8]) = if rest.is_empty() { (Default::default(), rest) } else { postcard::take_from_bytes(rest).map_err(|e| anyhow!("save state pieces: {e}"))? };
        // The units' AnimationsFSM subsets (after the pieces).
        let (anim_runs, rest): (BTreeMap<Id, super::pose::AnimRun>, &[u8]) = if rest.is_empty() { (Default::default(), rest) } else { postcard::take_from_bytes(rest).map_err(|e| anyhow!("save state anim runs: {e}"))? };
        // The UnitDeath phases and the perks' tick residue (48).
        type Deaths = (BTreeMap<Id, super::death::Death>, BTreeMap<Id, ([f32; 3], [f32; 3])>);
        let (deaths, rest): (Option<Deaths>, &[u8]) = if s.version >= 48 {
            let (d, rest) = postcard::take_from_bytes(rest).map_err(|e| anyhow!("save state deaths: {e}"))?;
            (Some(d), rest)
        } else {
            (None, rest)
        };
        // The researched SpellBooks (49).
        let (spell_books, rest): (Option<BTreeMap<usize, Vec<String>>>, &[u8]) = if s.version >= 49 {
            let (b, rest) = postcard::take_from_bytes(rest).map_err(|e| anyhow!("save state spell books: {e}"))?;
            (Some(b), rest)
        } else {
            (None, rest)
        };
        // The units that carry the grave's volume (50).
        let (graves, rest): (Option<std::collections::BTreeSet<Id>>, &[u8]) = if s.version >= 50 {
            let (g, rest) = postcard::take_from_bytes(rest).map_err(|e| anyhow!("save state graves: {e}"))?;
            (Some(g), rest)
        } else {
            (None, rest)
        };
        // The pieces' bodies (51).
        type Bodies = (Vec<super::piecebody::PieceBody>, BTreeMap<String, super::piecebody::PieceMass>);
        type Ignore = Option<BTreeSet<(u64, u32, u32)>>;
        let (bodies, landscape, population, zoned, ignore): (Option<Bodies>, Vec<Vec<[f32; 4]>>, PopulationState, BTreeMap<Id, super::pose::Pose>, Ignore) = if s.version >= 51 {
            let (b, rest) = postcard::take_from_bytes(rest).map_err(|e| anyhow!("save state piece bodies: {e}"))?;
            let (l, rest) = postcard::take_from_bytes(rest).map_err(|e| anyhow!("save state landscape queues: {e}"))?;
            let (p, rest) = postcard::take_from_bytes(rest).map_err(|e| anyhow!("save state population: {e}"))?;
            let (z, rest) = if rest.is_empty() { (BTreeMap::new(), rest) } else { postcard::take_from_bytes(rest).map_err(|e| anyhow!("save state zoned poses: {e}"))? };
            let i = if rest.is_empty() { None } else { Some(postcard::from_bytes(rest).map_err(|e| anyhow!("save state refused piece pairs: {e}"))?) };
            (Some(b), l, p, z, i)
        } else {
            (None, Vec::new(), PopulationState::new(), BTreeMap::new(), None)
        };
        if !s.dir.eq_ignore_ascii_case(&self.dir) || s.seed != self.seed {
            return Err(anyhow!("the save is of {} (seed {}), not {} (seed {})", s.dir, s.seed, self.dir, self.seed));
        }
        self.mission.restore(s.mission).map_err(|e| anyhow!(e))?;
        match &day_waits {
            Some(d) => self.mission.set_day_waits(d),
            None => self.mission.convert_legacy_day_waits(s.clock.time_ms as i64, s.days.day as i64, s.days.deadline, (super::LONG_DAY as f64 * 1000.0) as i64),
        }
        self.clock = s.clock;
        self.rng = s.rng;
        self.rng_std = s.rng_std;
        self.task_rng = s.task_rng;
        self.ents = s.ents;
        self.set_fight_extras(rotates);
        self.set_swing_extras(swings);
        self.felled = s.felled;
        self.markers = s.markers;
        self.randomization = s.randomization;
        for m in &s.rnd_zone_moves {
            self.apply_zone_move(m, false);
        }
        self.rnd_zone_moves = s.rnd_zone_moves;
        self.next_id = s.next_id;
        let mission_mins: Vec<(f32, f32)> = self.kingdoms.list.iter().map(|k| (k.min_duty_money, k.min_collect_money)).collect();
        self.kingdoms = s.kingdoms;
        for (i, k) in self.kingdoms.list.iter_mut().enumerate() {
            k.caps_synced = match &caps {
                Some(c) => c.get(i).copied().unwrap_or(false),
                None => mission_mins.get(i).is_some_and(|&m| m != (k.min_duty_money, k.min_collect_money)),
            };
        }
        self.player = s.player;
        self.days = s.days;
        self.treasury_row_day = treasury_row_day;
        self.locals = s.locals;
        self.finder = s.finder;
        self.war = s.war;
        self.hits = s.hits;
        self.outcome = s.outcome;
        self.missiles = s.missiles;
        self.quants = s.quants;
        // The first quant's load tail is made by then unless the save is
        // from before it (not saved; the load made it again) [I].
        if self.quants > 0 {
            self.load_tail = Default::default();
        }
        self.fog = s.fog;
        self.flags = s.flags;
        self.inventions = s.inventions;
        self.lab_inventions = s.lab_inventions;
        // An older save keeps no book: every table spell of a researched
        // invention, in the table's order (what the panel listed then).
        self.spell_books = match spell_books {
            Some(b) => b,
            None => self.inventions.iter().map(|(k, inv)| (*k, self.spells.spells.iter().filter(|s| s.invention.as_ref().is_some_and(|i| inv.contains(&i.to_ascii_lowercase()))).map(|s| s.name.clone()).collect())).collect(),
        };
        if let Some(d) = nav_delta {
            self.nav.apply_delta(d)?;
        } else if let Some(net) = s.nav {
            // STATE_VERSION 34: the networks whole.
            self.nav.obstacles = net.obstacles.iter().filter(|o| !o.verts.is_empty()).count();
            self.nav.net = Some(net);
            self.nav.edited = true;
            if s.nav_shadow.len() == self.nav.shadow.len() {
                self.nav.shadow = s.nav_shadow;
                self.nav.complete();
            }
            if let Some(a) = s.nav_areas {
                self.nav.areas = a;
            }
        }
        self.safety = s.safety;
        // The source heightmap as play left it (before the field, whose
        // types are read from it).
        for (&i, &h) in &s.land_src {
            if let Some(c) = self.heightmap.cells.get_mut(i as usize) {
                c.height = h;
            }
            if let Some(m) = &mut self.land_mesh {
                m.drawn.insert(i as usize);
            }
        }
        if !s.land.is_empty() {
            let (mut lo, mut hi) = ((i64::MAX, i64::MAX), (i64::MIN, i64::MIN));
            let w = self.terrain.w;
            let pp = super::nav::pp_table(&self.heightmap);
            for (&i, &h) in &s.land {
                // Without a land mesh the stand-in flattening wrote both
                // maps alike; with one, the source is in `land_src`.
                if self.land_mesh.is_none() {
                    if let Some(c) = self.heightmap.cells.get_mut(i as usize) {
                        c.height = h;
                    }
                }
                if let Some(c) = self.terrain.cells.get_mut(i as usize) {
                    c.height_cm = h;
                }
                // The type `eLand::UpdateHeightmap` gave the sample.
                if self.land_mesh.is_some() && (i as usize) < self.terrain.cells.len() {
                    let drawn = self.land_mesh.as_ref().is_some_and(|m| m.drawn.contains(&(i as usize)));
                    let (_, bits) = super::build::updated_cell(&self.heightmap, &pp, i as usize, drawn, false);
                    let c = &mut self.terrain.cells[i as usize];
                    c.bits = (c.bits & !0xf) | bits;
                }
                let (x, y) = ((i as usize % w) as i64, (i as usize / w) as i64);
                lo = (lo.0.min(x), lo.1.min(y));
                hi = (hi.0.max(x), hi.1.max(y));
            }
            self.terrain.build_normals(lo, hi);
            self.cost_grid = self.terrain.cost_grid();
        }
        self.land = s.land;
        // The land mesh as play left them.
        if let Some(mesh) = &mut self.land_mesh {
            for (&v, &z) in &s.land_mesh_z {
                if let Some(p) = mesh.pos.get_mut(v as usize) {
                    p[2] = z;
                }
            }
        }
        self.land_src = s.land_src;
        self.land_mesh_z = s.land_mesh_z;
        self.magic = s.magic;
        self.script.restore(s.script);
        self.script.global_unlocked = global_unlocked;
        let rests;
        (self.piece_memo, self.pieces_sampled, self.piece_zone_draws, rests, self.death_poses) = pieces;
        // A save below 51: its falls rest when they land, bodiless.
        (self.piece_bodies, self.piece_mass) = bodies.unwrap_or_else(|| (rests.into_iter().map(|(t, at)| super::piecebody::PieceBody::legacy(t, at)).collect(), BTreeMap::new()));
        self.set_population_state(population);
        // The networks' landscape queues (51) read the land as restored.
        if self.nav.net.is_some() {
            self.nav.landscape = landscape;
            self.nav.landscape.resize(self.nav.shadow.len() + 1, Vec::new());
            self.nav.land = Some(std::rc::Rc::new((self.terrain.clone(), self.nav_profile.clone())));
        }
        self.anim_runs = anim_runs;
        // A save below 48: the dead units' phases from their death times,
        // no tick residue [I].
        let (deaths, residue) = deaths.unwrap_or_default();
        self.deaths = deaths;
        for (id, r) in residue {
            if let Some(e) = self.ents.get_mut(&id) {
                e.fighter.perks.residue = r;
            }
        }
        self.derive_deaths();
        // A save below 50: the dead units past the tombstone's spawn.
        self.graves = graves.unwrap_or_else(|| self.deaths.iter().filter(|(_, d)| matches!(d.phase, 3..=6)).map(|(i, _)| *i).collect());
        let c = std::mem::take(&mut self.heroes.c);
        self.heroes = s.heroes;
        self.heroes.c = c;
        self.mp = s.mp;
        self.stats = s.stats;
        self.events.clear();
        match sensors {
            Some(v) => self.sensors = v,
            None => {
                // Rebuilt from the sensors there are; a section of units
                // made in the save's last quant only (none has had its first
                // quant) is new and draws at the next tick [I].
                self.sensors.clear();
                self.sensor_sync();
                for x in &mut self.sensors {
                    x.started = !x.subs.iter().all(|id| self.ents.get(id).is_some_and(|e| !e.quanted));
                }
            }
        }
        // A save below 42 holds no creatures: they start afresh from the map,
        // in state 4 as on its first quant (their idle time drawn at the
        // next quant) [I].
        self.creatures = creatures.unwrap_or_else(|| self.map_creatures.iter().map(|(id, (d, m))| (*id, super::creatures::Creature::new(d, *m))).collect());
        match poses {
            Some(v) => self.poses = v,
            None => {
                // The units past their first quant get zone timers due now,
                // without a draw, and their bind boxes until then [I].
                let now = self.now();
                self.poses = self
                    .ents
                    .values()
                    .filter(|e| e.alive && e.quanted && e.def.pose.is_some() && e.def.has_zones)
                    .map(|e| (e.id, super::pose::PoseState { zone: m2_sim::timers::Periodic { deadline: now.max(1) }, ..Default::default() }))
                    .collect();
            }
        }
        for (id, z) in zoned {
            if let Some(st) = self.poses.get_mut(&id) {
                st.zoned = Some(z);
            }
        }
        // A save without the refused pairs rebuilds them at the next fall.
        self.piece_ignore = ignore.unwrap_or_default();
        Ok(())
    }
}
