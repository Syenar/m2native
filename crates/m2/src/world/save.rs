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
use std::collections::BTreeMap;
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
pub const STATE_VERSION: u32 = 34;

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
    #[derive(Deserialize)]
    struct Head {
        version: u32,
        dir: String,
        seed: u32,
    }
    let h: Head = postcard::from_bytes(bytes).map_err(|e| anyhow!("save state: {e}"))?;
    if h.version != STATE_VERSION {
        return Err(anyhow!("save state version {} (this program reads {STATE_VERSION})", h.version));
    }
    Ok((h.dir, h.seed))
}

impl World {
    /// The world's state as save bytes.
    pub fn state(&self) -> Result<Vec<u8>> {
        let out = StateOut {
            version: STATE_VERSION,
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
            nav: if self.nav.edited { self.nav.net.as_ref() } else { None },
            nav_shadow: if self.nav.edited { &self.nav.shadow } else { &[] },
            nav_areas: if self.nav.edited { Some(&self.nav.areas) } else { None },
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
        postcard::to_allocvec(&out).map_err(|e| anyhow!("save state: {e}"))
    }

    /// Load the mission a state was saved in, with the seed it was loaded
    /// with (the path network's build draws from it), and put the state
    /// back. `water` is the map's water altitude.
    pub fn restore(vfs: Arc<Vfs>, water: f32, bytes: &[u8]) -> Result<World> {
        let (dir, seed) = state_head(bytes)?;
        let mut w = World::load(vfs, &dir, water, seed)?;
        w.apply_state(bytes)?;
        Ok(w)
    }

    /// Put a saved state on a world loaded from the same mission.
    pub fn apply_state(&mut self, bytes: &[u8]) -> Result<()> {
        let defs = std::mem::replace(&mut self.defs, Defs::new(&self.vfs));
        DEFS.with(|c| *c.borrow_mut() = Some((self.vfs.clone(), defs)));
        let r: Result<StateIn, _> = postcard::from_bytes(bytes);
        let (_, defs) = DEFS.with(|c| c.borrow_mut().take()).expect("definitions");
        self.defs = defs;
        let s = r.map_err(|e| anyhow!("save state: {e}"))?;
        if s.version != STATE_VERSION {
            return Err(anyhow!("save state version {} (this program reads {STATE_VERSION})", s.version));
        }
        if !s.dir.eq_ignore_ascii_case(&self.dir) || s.seed != self.seed {
            return Err(anyhow!("the save is of {} (seed {}), not {} (seed {})", s.dir, s.seed, self.dir, self.seed));
        }
        self.mission.restore(s.mission).map_err(|e| anyhow!(e))?;
        self.clock = s.clock;
        self.rng = s.rng;
        self.rng_std = s.rng_std;
        self.task_rng = s.task_rng;
        self.ents = s.ents;
        self.felled = s.felled;
        self.markers = s.markers;
        self.randomization = s.randomization;
        for m in &s.rnd_zone_moves {
            self.apply_zone_move(m, false);
        }
        self.rnd_zone_moves = s.rnd_zone_moves;
        self.next_id = s.next_id;
        self.kingdoms = s.kingdoms;
        self.player = s.player;
        self.days = s.days;
        self.locals = s.locals;
        self.finder = s.finder;
        self.war = s.war;
        self.hits = s.hits;
        self.outcome = s.outcome;
        self.missiles = s.missiles;
        self.quants = s.quants;
        self.fog = s.fog;
        self.flags = s.flags;
        self.inventions = s.inventions;
        self.lab_inventions = s.lab_inventions;
        if let Some(net) = s.nav {
            self.nav.obstacles = net.obstacles.iter().filter(|o| !o.verts.is_empty()).count();
            self.nav.net = Some(net);
            self.nav.edited = true;
            if s.nav_shadow.len() == self.nav.shadow.len() {
                self.nav.shadow = s.nav_shadow;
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
                    let (_, bits) = super::build::updated_cell(&self.heightmap, &pp, i as usize, drawn);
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
        let c = std::mem::take(&mut self.heroes.c);
        self.heroes = s.heroes;
        self.heroes.c = c;
        self.mp = s.mp;
        self.stats = s.stats;
        self.events.clear();
        Ok(())
    }
}
