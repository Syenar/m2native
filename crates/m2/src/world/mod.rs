//! The world: every live entity of a mission and one deterministic tick.
//!
//! The tick (`World::quant`) runs the game's per-quant order on m2-sim's
//! clock: the day counter and its income, the mission's start script,
//! spawners (m2-game `SpawnerExtender` with the lair and city executors and
//! the place finder), then every unit's behaviour (m2-game `Behaviour`, its
//! Motivator and reflexes) and tasks, then movement (path handles on the
//! map's network, `curve::follow_step`). Everything it reads is the map,
//! the definitions and the commands it is given, and every random draw
//! comes from the world's synced generators, so two worlds fed the same
//! commands stay identical: `m2_net::Simulation` drives it in lockstep.
//!
//! Engine services m2-game asks for through traits are implemented here:
//! `SpawnWorld`/`PlaceWorld` in [`spawn`], the behaviour `Env` (tasks,
//! unit, party ports) in [`ai`].

pub mod ability;
pub mod areas;
pub mod build;
pub mod caravan;
pub mod ai;
pub mod defs;
pub mod emotion;
pub mod fog;
pub mod fight;
pub mod heroes;
pub mod jailer;
pub mod items;
pub mod magic;
pub mod markers;
pub mod mp;
pub mod mstate;
pub mod names;
pub mod nav;
pub mod navsave;
pub mod orders;
pub mod orignodes;
pub mod piecebody;
pub mod creatures;
pub mod death;
pub mod pose;
pub mod origsave;
pub mod origwrite;
pub mod quest;
pub mod randomize;
pub mod save;
pub mod script;
pub mod spawn;
pub mod unitup;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;

use anyhow::{Context, Result};
use m2_game::behaviour::behaviour::{Behaviour, Ctx};
use m2_game::behaviour::modifiers::{ModifierExtender, ReflexGate, ReflexQuery};
use m2_game::behaviour::ports::UnitPort;
use m2_game::behaviour::motivator::Motivator;
use m2_game::behaviour::settings::Settings;
use m2_game::buildings::spawn::data::ProgramDb;
use m2_game::buildings::spawn::exec::{ExecRef, SpawnCtx, SpawnerExtender};
use m2_game::buildings::spawn::finder::{FinderSettings, PlaceFinder};
use m2_game::economy::income::{DaysCounter, TreasuresGenerator};
use m2_game::economy::kingdom::{Kingdoms, LoadContext};
use m2_game::economy::trading::{CommodityKind, CommodityType, Shops};
use m2_game::economy::treasure::{Keeper, Kind as Treasure};
use m2_game::tasks::framework::BehaviourClass as TaskClass;
use m2_sdl::{Node, Value};
use m2_sim::clock::QuantControl;
use m2_sim::avoid::Neighbour;
use m2_sim::loco::{FootMover, V2};
use m2_sim::num::Lcg;
use m2_vfs::Vfs;

use defs::{DefData, Defs};
pub use fight::Fighter;
use nav::{Motion, Nav, Outline};

pub type Id = u32;

thread_local! {
    /// The last map load on this thread: the generator's counter after the
    /// entities' loading draws and before the first path network, its state
    /// then, and its counter and state after the networks' builds (for
    /// tests against a recording).
    pub static LOAD_DRAWS: std::cell::Cell<(u32, u32, u32, u32, u32)> = const { std::cell::Cell::new((0, 0, 0, 0, 0)) };
}

/// The mission file of a map folder: `NAME.mi` after the folder, else the
/// folder's only `.mi` (campaign folders such as `12_trade_posts` hold
/// `12_tradepost.mi`, named after the level).
pub fn mission_file(vfs: &Vfs, dir: &str) -> String {
    let mission = dir.rsplit('/').next().unwrap_or("");
    let f = format!("{dir}/{mission}.mi");
    if vfs.exists(&f) {
        return f;
    }
    let prefix = format!("{dir}/");
    vfs.names().into_iter().find(|n| n.starts_with(&prefix) && n.ends_with(".mi") && !n[prefix.len()..].contains('/')).map(str::to_owned).unwrap_or(f)
}

/// `m2LongDay`, shipped 45 s.
pub const LONG_DAY: f32 = 45.0;

/// `/set/ui_event_log_panel.set` `min_catle_money` and `treasure_day`: a
/// treasury at or under 400 gets the event log's row at most every 5 days.
pub const LOG_MIN_CASTLE_MONEY: f32 = 400.0;
pub const LOG_TREASURE_DAYS: i32 = 5;
/// Fixed tick of a lockstep session (m2-net's default 50 ms).
pub const TICK_MS: u32 = 50;
/// A destroyed building leaves the world this long after its health
/// reached 0: the destroyed handler 0x547eb0 [O] hands it to the
/// SoftDeleter (0x745080) with 6 s; [R] single_03 houses and the castle
/// left the scene 14.0 s after their health hit 0. A city spawner counts
/// it until then (0x68fd30 drops gone entries).
pub const BUILDING_GONE_MS: i64 = 14_000;
/// How long a destroyed building's ruin stays: BuildingDeath's destroyed
/// handler 0x547eb0 hands it to the SoftDeleter (0x744ff0) with 6 s
/// (0x40c00000).
pub const RUIN_MS: i64 = 6000;

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Building,
    Unit,
}

/// One unit's brain and legs.
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Unit {
    pub behaviour: Option<Behaviour>,
    pub motivator: Option<Motivator>,
    pub modifiers: Option<ModifierExtender>,
    pub class: Option<TaskClass>,
    pub task: Option<ai::Task>,
    /// A task initialised but not yet current (TryStart/Init before SetCurrentTask).
    pub pending: Option<ai::Task>,
    /// Notify 0x4f: the behaviour stopped (a homeless unit with nowhere to go).
    pub disabled: bool,
    pub guard_point: m2_game::tasks::misc::GuardPoint,
    pub motion: Motion,
    /// The spawn program's `AI task` (none, attack_in_zone, protect, ...).
    pub ai_task: String,
    pub ai_zone: Option<String>,
    /// A target picked by ChooseBest, handed to the task's Init.
    pub chosen: Option<Id>,
    /// ExploreQuest's failed-pursuit count (kept on the task object in the game, never reset).
    pub explore_tries: u32,
    /// Game ms when the unit died.
    pub died: Option<i64>,
    /// Animation clock (ms of the current clip).
    pub anim_ms: u32,
    pub anim_moving: bool,
    /// EmotionsManager (`.emotiocons`, heroes): see `emotion`.
    pub emotions: Option<emotion::Emotions>,
    /// A knockback throw in progress (`fight::Flight`).
    pub flight: Option<fight::Flight>,
    /// The idle animation state while the unit stands (`World::idle_anims`).
    pub idle: Option<IdleAnim>,
    /// AnimationsFSM has not quanted yet: a unit standing at its first
    /// quant starts `idle_default` at once, without the pose blend (run L:
    /// the map 13 heroes and ogre pick a clip, 0x4c87b8, at their first
    /// quant, the castle's new units at theirs) [R]. Saves before
    /// STATE_VERSION 39 have none.
    #[serde(default)]
    pub fsm_new: bool,
}

/// AnimationsFSM in its idle states, for a def with a looped `{random}`
/// `idle_default` (`DefData::idle`): first the `pose_to_idle_default`
/// blend, then the picked clip playing as `eStateAnimator` does (§5.3).
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub struct IdleAnim {
    /// Seconds of the pose blend played so far; `None` once in
    /// `idle_default`.
    pub pose: Option<f32>,
    /// The picked clip (`IdleAnims::clips`), `None` when the pick found
    /// none (nothing plays, the state never restarts).
    pub clip: Option<u8>,
    /// The clip's frame.
    pub frame: f32,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Ent {
    pub id: Id,
    #[serde(with = "save::def_ref")]
    pub def: Rc<DefData>,
    pub kind: Kind,
    /// Index into `World::kingdoms`.
    pub kingdom: Option<usize>,
    pub pos: V2,
    pub z: f32,
    /// Facing (unit length, z up).
    pub fwd: V2,
    pub alive: bool,
    pub hp: f32,
    pub max_hp: f32,
    /// RPG blocks, level, perks and action cooldowns.
    pub fighter: Fighter,
    /// Gold held in the building's accounts, or a unit's personal card
    /// (`PersonalCashCard`, Unit+0x48: what shops charge, 0x718260).
    pub gold: f32,
    /// A unit's tax card (`TaxCashCard`, Unit+0x44): half of every
    /// GiveMoney for a unit with both cards, a taxer's collected taxes, a
    /// caravan's income. Paid into a building's machine by PayDuty and by
    /// every GoSafetyBuilding / UndergoTreatment visit (0x4291d0) [O].
    #[serde(default)]
    pub tax_gold: f32,
    pub tags: Vec<String>,
    pub level: i64,
    pub upgrade: Option<i64>,
    /// Home building (units).
    pub home: Option<Id>,
    /// Door point and a free spot in front of it (buildings).
    pub door: Option<V2>,
    pub approach: Option<V2>,
    pub spawner: Option<SpawnerExtender>,
    pub spawner_on: bool,
    pub generator: Option<TreasuresGenerator>,
    pub unit: Option<Box<Unit>>,
    /// The building a unit is inside (hidden).
    pub inside: Option<Id>,
    /// World matrix of a placed building (rows, pos), for spawned buildings' models.
    pub spawned: bool,
    /// Its FogVisor (def, then the `.mi` entity's inline extenders).
    pub visor: Option<m2_render::fog::VisorDef>,
    /// Under construction or being upgraded (`in_build`, cleared by the
    /// building quant 0x546400 at 100 %): peasants raise its health.
    pub in_build: bool,
    /// Health percent the current construction or upgrade started at
    /// (None: the building was never built in this session).
    pub site: Option<f32>,
    /// Heroes ordered at this guild, front first (the seller's unit list).
    pub hire: Vec<m2_game::buildings::hire::production::TradeOrder>,
    /// Its obstacles in the path network (buildings).
    pub obstacles: Vec<u32>,
    /// When a building was destroyed: its obstacles went at once, its ruin
    /// stays [`RUIN_MS`] (the SoftDeleter of 0x547eb0), then it is gone.
    pub ruined: Option<i64>,
    /// A guard tower's StationaryAttack / Waiting state (`ability`).
    pub tower: ability::Tower,
    /// A guard tower's Game::AI::Behaviour (GuardTowerBehaviour), quanted
    /// like a unit's: run L's magic towers make its first-update, elixir,
    /// cadence and everyday draws at every quant [R]. Made at its first
    /// quant (`World::tower_think`); saves before STATE_VERSION 39 have
    /// none and start a new one.
    #[serde(default)]
    pub beh: Option<Behaviour>,
    /// It has had its first quant, the one that starts its zone timer,
    /// picks its first idle clip and runs its behaviour's first update at
    /// its place in the list (`World::first_quant`); a new entity's comes
    /// in the quant after the one that made it [R q15-13-33936]. Saves made
    /// before it have only quanted entities.
    #[serde(default = "yes")]
    pub quanted: bool,
    /// Building +0xc0, the health percent the last health update stored
    /// (`building::HpTracker`); NaN until the first building quant.
    pub hp_last: f32,
    /// Building +0x2c, the brownie mood (Game::Utils::Brownie, ctor
    /// 0x4c8f00: 80) and +0x40 its repair factor (1.0); docs/gameplay.md 6.9.
    pub mood: f32,
    pub mood_factor: f32,
    /// A peasant's claimed repair target: PeasantExit 0x4e4cf0 adopts the
    /// building it found as home, so the next RepairBuilding offer takes it
    /// whatever its mood.
    pub repair_claim: Option<Id>,
}

impl Ent {
    pub fn is_unit(&self) -> bool {
        self.kind == Kind::Unit
    }
    pub fn has_class(&self, c: &str) -> bool {
        self.def.has_class(c)
    }
    pub fn visible(&self) -> bool {
        self.inside.is_none()
    }
}

/// What the player (or a remote peer) asks the world to do. Commands are
/// the only inputs of the tick; `encode`/`decode` carry them in lockstep
/// frames.
#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    Pause(bool),
    /// Game speed factor (1.0 normal).
    Speed(f32),
    /// Recruit the first hero a guild sells, paid from its kingdom's treasury.
    Recruit { guild: Id },
    /// Buy building `raw` from `seller` and lay it out at (x, y) facing (fx, fy).
    Build { seller: Id, raw: String, x: f32, y: f32, fx: f32, fy: f32 },
    /// Start a building's next upgrade.
    Upgrade { building: Id },
    /// Order hero `raw` at a guild.
    Hire { guild: Id, raw: String },
    /// Place a flag (kind code of `FlagKind`) on a target or a spot.
    Flag { kind: u8, x: f32, y: f32, target: Option<Id>, reward: f32 },
    RaiseFlag { flag: Id, by: f32 },
    DeleteFlag { flag: Id },
    /// Research invention `invention` at `building` (InventAction).
    Invent { building: Id, invention: String },
    /// Kingdom `kingdom` casts `spell` at (x, y) on `target` (the entity
    /// under the cursor), SpellCastUserAction.
    Cast { kingdom: u8, spell: String, x: f32, y: f32, target: Option<Id> },
    /// The local player closed a script's message box (CloseM2MsgBox).
    CloseMessage,
    /// The local player skipped the cut-scene (Escape, Enter or Space).
    SkipCinematic,
    /// RessurectHeroUserAction: `kingdom` pays to raise dead `hero` at
    /// `graveyard` (`heroes`).
    Resurrect { graveyard: Id, hero: Id, kingdom: u8 },
    /// GatherPartyUserAction: the tavern starts casting a party.
    GatherParty { tavern: Id },
    /// AddPartyMemberUserAction / RemovePartyMemberUserAction.
    AddPartyMember { tavern: Id, hero: Id },
    RemovePartyMember { tavern: Id, hero: Id },
    /// ClearPartyUserAction.
    ClearParty { tavern: Id },
    /// RandomFillPartyUserAction (the shuffle uses the synced generator).
    RandomFillParty { tavern: Id },
    /// ApprovePartyUserAction: make the party (`ok`) or cancel the casting.
    ApproveParty { tavern: Id, ok: bool },
    /// DisbandPartyUserAction.
    DisbandParty { kingdom: u8, party: u32 },
    /// SummonSelectedLord: the lord of `mission` comes out of `hall`.
    SummonLord { hall: Id, mission: String },
    /// DeleteProductionRequestUserAction (ctor 0x636060): drop entry
    /// `index` of `building`'s production list (the hires, then the
    /// research) and refund what was paid for it.
    CancelProduction { building: Id, index: u8 },
    /// UpgradeUnitActionUserAction (0x636c40): hero class upgrade
    /// `upgrade` (a `unit_upgrade` commodity) for `hero` (`unitup`).
    UpgradeUnit { hero: Id, upgrade: String },
    /// ActivateBuildSpellAction / ActivateMTowerAction: buy the building's
    /// temporary action (`unitup`).
    TempAction { building: Id },
    /// ChangeFlagDefCostUserAction (execute 0x6572c0): the kingdom's
    /// default reward for flags of `kind` (`defflagcosts[kind]`, kingdom
    /// +0x4053c + 4 * kind) becomes `value`.
    FlagCost { kind: u8, value: f32 },
    /// The Kingdom Bot's normal build pick: a place search for `raw` around
    /// `seller` whose result builds it (0x673e00 → 0x6852a0 → 0x4a0b30).
    BotPlace { seller: Id, raw: String },
    /// The HUD's tax counters (listener 0x5d9430): ChangeMinDutyMoneyUserAction
    /// (`collect` false, execute 0x657370: kingdom +0x4055c) or
    /// ChangeMinCollectMoneyUserAction (true, 0x6573a0: +0x40560) of the
    /// local kingdom becomes `value`.
    MinMoney { collect: bool, value: f32 },
}

/// Little-endian reader of a command's bytes.
struct Rd<'a>(&'a [u8]);

impl Rd<'_> {
    fn take(&mut self, n: usize) -> Option<&[u8]> {
        if self.0.len() < n {
            return None;
        }
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        Some(a)
    }
    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }
    fn f32(&mut self) -> Option<f32> {
        Some(f32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }
    fn u8(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }
    fn str(&mut self) -> Option<String> {
        let n = self.u8()? as usize;
        String::from_utf8(self.take(n)?.to_vec()).ok()
    }
    fn end<T>(&self, v: T) -> Option<T> {
        self.0.is_empty().then_some(v)
    }
}

impl Command {
    pub fn encode(&self) -> Vec<u8> {
        let mut v = Vec::new();
        let s = |v: &mut Vec<u8>, s: &str| {
            let b = &s.as_bytes()[..s.len().min(255)];
            v.push(b.len() as u8);
            v.extend_from_slice(b);
        };
        match self {
            Command::Pause(p) => v.extend([1, *p as u8]),
            Command::Speed(x) => {
                v.push(2);
                v.extend_from_slice(&x.to_le_bytes());
            }
            Command::Recruit { guild } => {
                v.push(3);
                v.extend_from_slice(&guild.to_le_bytes());
            }
            Command::Build { seller, raw, x, y, fx, fy } => {
                v.push(4);
                v.extend_from_slice(&seller.to_le_bytes());
                s(&mut v, raw);
                for f in [x, y, fx, fy] {
                    v.extend_from_slice(&f.to_le_bytes());
                }
            }
            Command::Upgrade { building } => {
                v.push(5);
                v.extend_from_slice(&building.to_le_bytes());
            }
            Command::Hire { guild, raw } => {
                v.push(6);
                v.extend_from_slice(&guild.to_le_bytes());
                s(&mut v, raw);
            }
            Command::Flag { kind, x, y, target, reward } => {
                v.extend([7, *kind]);
                for f in [x, y] {
                    v.extend_from_slice(&f.to_le_bytes());
                }
                v.extend_from_slice(&target.unwrap_or(u32::MAX).to_le_bytes());
                v.extend_from_slice(&reward.to_le_bytes());
            }
            Command::RaiseFlag { flag, by } => {
                v.push(8);
                v.extend_from_slice(&flag.to_le_bytes());
                v.extend_from_slice(&by.to_le_bytes());
            }
            Command::DeleteFlag { flag } => {
                v.push(9);
                v.extend_from_slice(&flag.to_le_bytes());
            }
            Command::Invent { building, invention } => {
                v.push(10);
                v.extend_from_slice(&building.to_le_bytes());
                s(&mut v, invention);
            }
            Command::Cast { kingdom, spell, x, y, target } => {
                v.extend([11, *kingdom]);
                s(&mut v, spell);
                for f in [x, y] {
                    v.extend_from_slice(&f.to_le_bytes());
                }
                v.extend_from_slice(&target.unwrap_or(u32::MAX).to_le_bytes());
            }
            Command::CloseMessage => v.push(30),
            Command::SkipCinematic => v.push(31),
            Command::Resurrect { graveyard, hero, kingdom } => {
                v.push(40);
                v.extend_from_slice(&graveyard.to_le_bytes());
                v.extend_from_slice(&hero.to_le_bytes());
                v.push(*kingdom);
            }
            Command::GatherParty { tavern } => {
                v.push(41);
                v.extend_from_slice(&tavern.to_le_bytes());
            }
            Command::AddPartyMember { tavern, hero } | Command::RemovePartyMember { tavern, hero } => {
                v.push(if matches!(self, Command::AddPartyMember { .. }) { 42 } else { 43 });
                v.extend_from_slice(&tavern.to_le_bytes());
                v.extend_from_slice(&hero.to_le_bytes());
            }
            Command::ClearParty { tavern } => {
                v.push(44);
                v.extend_from_slice(&tavern.to_le_bytes());
            }
            Command::RandomFillParty { tavern } => {
                v.push(45);
                v.extend_from_slice(&tavern.to_le_bytes());
            }
            Command::ApproveParty { tavern, ok } => {
                v.push(46);
                v.extend_from_slice(&tavern.to_le_bytes());
                v.push(*ok as u8);
            }
            Command::DisbandParty { kingdom, party } => {
                v.extend([47, *kingdom]);
                v.extend_from_slice(&party.to_le_bytes());
            }
            Command::SummonLord { hall, mission } => {
                v.push(48);
                v.extend_from_slice(&hall.to_le_bytes());
                s(&mut v, mission);
            }
            Command::CancelProduction { building, index } => {
                v.push(60);
                v.extend_from_slice(&building.to_le_bytes());
                v.push(*index);
            }
            Command::UpgradeUnit { hero, upgrade } => {
                v.push(61);
                v.extend_from_slice(&hero.to_le_bytes());
                s(&mut v, upgrade);
            }
            Command::TempAction { building } => {
                v.push(62);
                v.extend_from_slice(&building.to_le_bytes());
            }
            Command::FlagCost { kind, value } => {
                v.extend([63, *kind]);
                v.extend_from_slice(&value.to_le_bytes());
            }
            Command::BotPlace { seller, raw } => {
                v.push(64);
                v.extend_from_slice(&seller.to_le_bytes());
                s(&mut v, raw);
            }
            Command::MinMoney { collect, value } => {
                v.extend([65, *collect as u8]);
                v.extend_from_slice(&value.to_le_bytes());
            }
        }
        v
    }
    pub fn decode(b: &[u8]) -> Option<Command> {
        let (&op, rest) = b.split_first()?;
        let mut r = Rd(rest);
        let c = match op {
            1 => Command::Pause(r.u8()? != 0),
            2 => Command::Speed(r.f32()?),
            3 => Command::Recruit { guild: r.u32()? },
            4 => Command::Build { seller: r.u32()?, raw: r.str()?, x: r.f32()?, y: r.f32()?, fx: r.f32()?, fy: r.f32()? },
            5 => Command::Upgrade { building: r.u32()? },
            6 => Command::Hire { guild: r.u32()?, raw: r.str()? },
            7 => Command::Flag { kind: r.u8()?, x: r.f32()?, y: r.f32()?, target: Some(r.u32()?).filter(|&t| t != u32::MAX), reward: r.f32()? },
            8 => Command::RaiseFlag { flag: r.u32()?, by: r.f32()? },
            9 => Command::DeleteFlag { flag: r.u32()? },
            10 => Command::Invent { building: r.u32()?, invention: r.str()? },
            11 => Command::Cast { kingdom: r.u8()?, spell: r.str()?, x: r.f32()?, y: r.f32()?, target: Some(r.u32()?).filter(|&t| t != u32::MAX) },
            30 => Command::CloseMessage,
            31 => Command::SkipCinematic,
            40 => Command::Resurrect { graveyard: r.u32()?, hero: r.u32()?, kingdom: r.u8()? },
            41 => Command::GatherParty { tavern: r.u32()? },
            42 => Command::AddPartyMember { tavern: r.u32()?, hero: r.u32()? },
            43 => Command::RemovePartyMember { tavern: r.u32()?, hero: r.u32()? },
            44 => Command::ClearParty { tavern: r.u32()? },
            45 => Command::RandomFillParty { tavern: r.u32()? },
            46 => Command::ApproveParty { tavern: r.u32()?, ok: r.u8()? != 0 },
            47 => Command::DisbandParty { kingdom: r.u8()?, party: r.u32()? },
            48 => Command::SummonLord { hall: r.u32()?, mission: r.str()? },
            60 => Command::CancelProduction { building: r.u32()?, index: r.u8()? },
            61 => Command::UpgradeUnit { hero: r.u32()?, upgrade: r.str()? },
            62 => Command::TempAction { building: r.u32()? },
            63 => Command::FlagCost { kind: r.u8()?, value: r.f32()? },
            64 => Command::BotPlace { seller: r.u32()?, raw: r.str()? },
            65 => Command::MinMoney { collect: r.u8()? != 0, value: r.f32()? },
            _ => return None,
        };
        r.end(c)
    }
}

/// A script `Message box` with a `Video` names the clip in its picture
/// slot, after this prefix (SC_MessageBox 0x6ea810 passes the video name as
/// the picture with an is-video flag to 0x5de410); the saved box keeps it.
pub const VIDEO_PICTURE: &str = "video:";

/// Things the presentation reacts to (sounds, music, messages).
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Music { tracks: Vec<String>, pause_min: f32, pause_max: f32 },
    /// `Play music` of type `action` (eAtom_sc_play_action_music, 0x6e8120):
    /// one track with its fades, then the playlist again.
    MusicAction { track: String, fade_in: f32, fade_out: f32 },
    Ambient(String),
    Spawned(Id),
    Died(Id),
    /// A unit went up to this level.
    LevelUp(Id, u32),
    NewDay(i32),
    /// The event log's low-treasury row (0x5cc510) for the local player's
    /// castle, with the advisor line its `xRnd::std` draw picked.
    TreasuryLow { castle: Id, advisor: &'static str },
    Message(String),
    /// A script's `Message box` (GAME_MSG): `waits` when the script stays
    /// suspended until the player closes it (Command::CloseMessage).
    MessageBox { title: String, message: String, picture: String, waits: bool },
    /// A quest launched (`state` None) or ended (true: won).
    Quest { name: String, title: String, state: Option<bool> },
    /// The mission is over for the local player.
    MissionEnd { victory: bool },
    /// A script term or action the port does not carry out (once each).
    Unsupported(String),
    /// A building under construction (or an upgrade) is complete.
    Built(Id),
    /// A bounty flag was removed by the game (paid out, expired, or its
    /// entity died).
    FlagGone(Id),
    /// Research of `name` finished at `building` (event 0x6ad168).
    Invented { name: String, building: Id },
    /// A kingdom cast a spell (event 0x6ddd29).
    SpellCast { kingdom: usize, spell: String },
    /// A presentation command of the mission script (camera, cut-scene,
    /// effects, interface locks).
    Script(mstate::ScriptFx),
    /// Presentation only: where a spell went off and what it touched (its
    /// `player_spell_gfx` and `target_gfx` are shown there).
    SpellFx { spell: String, at: V2, targets: Vec<Id> },
    /// A broken building piece came to rest and raises its dust
    /// (`building_broken_parts`, 0x540f60) at this place.
    PieceDust([f32; 3]),
    /// A player spell went off at a point (its `player_spell_gfx` effect
    /// and that effect's sound play there).
    CastAt { spell: String, at: V2 },
    /// ApplyHit (0x4d2d80) hurt `target`: it raises sound event 8
    /// (MATERIAL_HIT) through 0x679830 for the weapon x armour sound.
    Hit { target: Id, attacker: Id },
    /// A unit voices an `ask.xml` event (Ask 0x680820), e.g. `level_up`.
    Ask { unit: Id, event: &'static str },
    /// A multiplayer player left or dropped (`#uiMultDisconected`).
    PlayerLeft { slot: u8, kingdom: usize },
    /// The script gave a kingdom gold (0x69b030 raises 0x6ad082; the event
    /// log shows `#ui_Log_gold %d` for the player's, 0x5ccca0).
    Gold { kingdom: usize, amount: f32 },
    /// An entity was killed, by `killer` if known (0x6ad00b for a unit,
    /// 0x6ad00c for a building: data killer, victim), for the statistics
    /// (KingdomStatistic 0x676090).
    Killed { victim: Id, killer: Option<Id> },
    /// The script's "change fraction" moved an entity to `kingdom`
    /// (0x6988b0 raises 0x6ad0c3 per entity).
    KingdomChanged { id: Id, kingdom: usize },
    /// A lord's unit was made from the roster: the game's 0x6ad13f (the
    /// lord row's event), raised only by 0x61a3f0, which the lords
    /// transfer window's lists (0x61aa50 from Open 0x61c7a0, 0x61b110 on
    /// `selected_lord`) and the cursor entering a row whose lord is not on
    /// the map (EntityListPanel_EntityMouseEnter 0x5d01b0, by its RTTI COL
    /// 0x8ed868, which the skin binds on select_lord_LIST, greveyard_LIST
    /// and the party lists, not on the event log) call [O, REA
    /// decompile-all, read_bytes]. The Hall of Lords summon (SummonSelectedLord
    /// 0x5c0690 → 0x5c0400 → 0x4da040) does not [O], and raised no row
    /// [R run lords13-6436], so the port raises it nowhere yet.
    #[allow(dead_code)]
    LordCame(Id),
    /// LootPickup::Open (0x725f70) opened a chest: sound event 0xd
    /// (chest_opening) through 0x679e30.
    LootOpened(Id),
    /// RandomizerLootPickUpStrategy 0x414dc0 spawns an fx entity at the
    /// chest: `m2RandomChestItemsFX` for an item, `m2RandomChestGoldFX`
    /// for gold.
    LootFx { name: &'static str, at: [f32; 3] },
    /// A caravan left its trading post (CaravanBehaviour 0x4e8d70, sound
    /// event 0x11) or paid at its market or castle (the PayDuty task's
    /// finish 0x428ff0, vtable 0x883af0 slot 3, sound event 0x12). The
    /// caravan's kingdom and position, as it may be gone already.
    Caravan { kingdom: Option<usize>, at: [f32; 3], arrived: bool },
}

/// A circle zone of the mission (`helper/zones`).
#[derive(Debug, Clone, Copy)]
pub struct Zone {
    pub center: V2,
    pub radius: f32,
}

pub struct World {
    pub vfs: std::sync::Arc<Vfs>,
    pub dir: String,
    /// The seed the world was loaded with (the path network's build draws from it).
    pub seed: u32,
    pub clock: QuantControl,
    /// Synced generator of behaviours, spawners and the place finder.
    pub rng: Lcg,
    /// The grass grid the buildings' clearing draws over (not saved: the map's).
    pub grass: Option<build::GrassGrid>,
    /// `xRnd::std`.
    pub rng_std: Lcg,
    /// Task internals (destinations); see `ai`.
    pub task_rng: Lcg,
    /// The first quant's entity draws still due after its script run;
    /// empty after it and in a restored world.
    pub load_tail: LoadTail,
    /// The map's tagged entities in the order of their first `tags` line,
    /// the order of scene.dll's tagged-entity list (`eTaggedEntities`: an
    /// entity is appended when it gets its first tag, 0x10064570, and
    /// erased in place when it has none left, 0x10064250; read in order by
    /// `GetEntitiesByTag` 0x10063f60 [O, REA decompile]). Made again by
    /// every load, so not saved; entities tagged later follow in id order
    /// [I].
    pub tag_rank: HashMap<Id, u32>,
    pub ents: BTreeMap<Id, Ent>,
    next_id: Id,
    pub kingdoms: Kingdoms,
    /// The kingdom the local player runs.
    pub player: Option<usize>,
    pub days: DaysCounter,
    pub defs: Defs,
    pub globals: ProgramDb,
    pub locals: ProgramDb,
    pub finder: PlaceFinder<ExecRef>,
    pub finder_settings: FinderSettings,
    pub nav: Nav,
    pub heightmap: m2_terrain::Heightmap,
    /// The heightfield the path network's terrain regions come from
    /// (world::nav::field), with the buildings' flattening.
    pub terrain: m2_sim::terrain::Field,
    /// The land mesh the buildings' flattening edits (build::LandMesh).
    /// A save keeps the play-time edits (`land_src`, `land_mesh_z`).
    pub land_mesh: Option<build::LandMesh>,
    /// Source heightmap samples the flattening of buildings put down in
    /// play wrote (index, height cm) and the land-mesh vertices it moved
    /// (index, z), saved (v34).
    pub land_src: BTreeMap<u32, i16>,
    pub land_mesh_z: BTreeMap<u32, f32>,
    /// Samples the buildings' flattening changed: index, height (cm).
    pub land: BTreeMap<u32, i16>,
    /// The network's profile (world::nav::default_profile).
    pub nav_profile: m2_sim::pather::Profile,
    /// `terrain` as the passage cost walks read it (kept in step with it).
    pub cost_grid: m2_sim::cost::CostGrid,
    pub water: f32,
    /// World clipper (min x, min y, max x, max y).
    pub clip_world: [f32; 4],
    pub zones: HashMap<String, Zone>,
    /// The upgrade level each map building was placed at: the static scene
    /// draws that level (not saved: rebuilt from the map on a restore).
    pub map_upgrade: HashMap<Id, i64>,
    /// A map building's own upgrade cap (`{"upgrades" {max_upgrade N}}`,
    /// Upgrades +0x210) where the map sets one (not saved: rebuilt from
    /// the map on a restore, as map_upgrade).
    pub map_upgrade_cap: HashMap<Id, i64>,
    pub shops: Shops,
    /// Personal name keys and upgrade bases (`names`; not saved).
    pub name_table: std::rc::Rc<names::NameTable>,
    pub behaviour_set: Settings,
    pub task_set: m2_game::tasks::consts::Settings,
    /// Diplomacy: `war[a][b]` (relation 1 in the mission's table).
    pub war: Vec<Vec<bool>>,
    /// Hits of this quant, delivered to the target's behaviour next quant:
    /// (target, attacker, damage).
    pub hits: Vec<(Id, Id, f32)>,
    pub mission: m2_game::mission::run::Mission,
    /// A multiplayer game's places and players (None: single play).
    pub mp: Option<mp::MpState>,
    /// The randomizer mode (RandomizationManager +0x3c): the `Randomization`
    /// term and RandomizeALL read it. Set before the mission starts from
    /// the menu's `but_random` box ([`crate::saves::SaveStore::random`])
    /// or the multiplayer setup. A load does not set it again (0x4094b0
    /// skips the setter while loading) [O], so m2's state saves it (v29).
    pub randomization: bool,
    /// The map entities' randomizer flags (entity flags +0x28, tags
    /// 0xa0ebb0 / 0xa0ebb4 registered at 0x856310) [O]; read at load, used
    /// once by [`World::randomize_all`]. In load order: the copy and move
    /// passes walk the building observer list (0xacad98 +0x38), which the
    /// buildings join as they load (0x547850 → 0x6ad106 push_back) [O], in
    /// the map and `.mi` files' entity order [R obs-40308].
    pub rnd_flags: Vec<(Id, u8)>,
    /// The helper zones' ids in the `.mi` order (the zone randomizer walks
    /// them so).
    pub zone_order: Vec<String>,
    /// `{"randomization_manager" {prohibited_zone "..."}}`: zones the zone
    /// randomizer never moves (0x41b6d0's list at manager +0x44).
    pub rnd_prohibited: Vec<String>,
    /// The map's kept entities in the order they loaded (the order they
    /// joined the building_observer 0xacad98, which the building extender
    /// joins as it is placed, 0x41b1c0 -> 0x547850) [R obs-40308]. Not
    /// saved: only the level start's randomizer reads it.
    pub load_order: Vec<Id>,
    /// `prohibited_buildings_zones` polygons (world space).
    pub no_build_polys: Vec<Vec<V2>>,
    /// The zone moves RandomizeALL made (saved; a load puts them back on
    /// the zones and place markers the map reload rebuilt).
    pub rnd_zone_moves: Vec<randomize::ZoneMove>,
    /// The end screen's statistics (saved like the original's
    /// `game_statistic` section; filled by the game after each quant).
    pub stats: crate::stats::Stats,
    /// The day of the last low-treasury row (EventLogPanel +0x4c; saved
    /// from STATE_VERSION 46, 0 in an older save, as in a new game).
    pub treasury_row_day: i32,
    /// The mission's result for the local player (true: victory).
    pub outcome: Option<bool>,
    /// Missiles in flight.
    pub missiles: Vec<fight::Missile>,
    pub events: Vec<Event>,
    /// Quants run.
    pub quants: u64,
    /// Explored maps and visors; None without a haze box.
    pub fog: Option<fog::WorldFog>,
    /// Bounty flags.
    pub flags: Vec<build::Flag>,
    /// Every invention a kingdom has researched in any of its labs, and
    /// the global ones (none shipped): what the kingdom's SpellBook gains
    /// on the research event (0x6ad168 -> 0x4dd4a0) and what the planner
    /// asks [I]. Shop and research checks use [`World::lab_inventions`].
    pub inventions: BTreeMap<usize, BTreeSet<String>>,
    /// Each building's Laboratory (building +0xa0 extender, index
    /// 0x54bae0): its invented list (+0x24..+0x28, `laboratory
    /// {inventedinvention X}` in a save) in research order. A non-global
    /// invention counts only for the building that researched it
    /// (IsInvented 0x644570 -> 0x641f70 on that lab) [O].
    pub lab_inventions: BTreeMap<Id, Vec<String>>,
    /// The researched part of each kingdom's SpellBook (kingdom +0x20) in
    /// the order the spells came in: the research event (0x6ad168 ->
    /// 0x654d10 -> 0x4dd4a0) adds every table spell of the invention, a
    /// building's removal (0x6ad10c -> 0x4dd5f0) drops the ones no
    /// building of the invention's own DB building keeps
    /// ([`World::prune_spell_book`]). Saved from STATE_VERSION 49.
    pub spell_books: BTreeMap<usize, Vec<String>>,
    /// Global hero allure factors (`/set/ai_hero_allure_factors.set`).
    pub hero_factors: m2_game::targets::allure::HeroAllureFactors,
    /// Global monster allure factors (`/set/ai_hero_monster_allure_factors.set`).
    pub monster_factors: m2_game::targets::allure::HeroMonsterAllureFactors,
    /// Target scoring and flag settings (`m2gameconst.con`).
    pub target_set: m2_game::targets::consts::Settings,
    /// Diplomacy codes between kingdoms (0 neutral, 1 enemy, 2 ally, 3 the
    /// same kingdom on the diagonal).
    pub relation: Vec<Vec<u8>>,
    /// The safety field (`quest`), None before the first quant of a world
    /// without kingdoms.
    pub safety: Option<m2_game::targets::safety::SafetyField<usize>>,
    /// The safety field was rebuilt this quant (event 0x6ad096); not saved
    /// (cleared at the start of the next quant's field poll).
    pub safety_updated: bool,
    /// The spells (`gamedata/magic/spells.xml`).
    pub spells: Rc<m2_game::magic::SpellDb>,
    /// The inventions DB (`gamedata/inventions/inventions.graphml`).
    pub invention_db: Rc<m2_game::buildings::hire::research::InventionDb>,
    /// Research queues, spell cooldowns and summons.
    pub magic: magic::MagicState,
    /// Script orders, locks, links, autofog and cut-scenes (`mstate`).
    pub script: mstate::ScriptState,
    /// Loot chests, the dead, parties and lords (`heroes`).
    pub heroes: heroes::Heroes,
    /// PopulationManager (SE 0xa0f13c) by kingdom index: max from finished
    /// buildings' `population_points`, reserved hires, members. Saved
    /// in STATE_VERSION 51.
    pub population: m2_game::buildings::hire::residents::PopulationManager,
    /// Map objects whose zones permit a building body (`place_tradepost`,
    /// `place_temple`): centre and radius. Their obstacles do not stop a
    /// building being put there (map data, not saved).
    pub permits: Vec<(V2, f32)>,
    /// Map entities of class `tree`: id and trunk position (map data, not
    /// saved).
    pub trees: Vec<(i64, V2)>,
    /// The map's entities' own areas in the scene storage, units left out
    /// (`areas::static_areas`; map data, not saved).
    pub static_areas: Vec<areas::StaticArea>,
    /// The map's creatures (`creatures_anim`) as the map places them: def
    /// and matrix by map id (map data, not saved; a save below version 42
    /// starts them afresh from it).
    pub map_creatures: BTreeMap<Id, (String, [f32; 12])>,
    /// The trees' map heights (0x41b6d0 measures in 3-D; not saved).
    pub tree_z: HashMap<i64, f32>,
    /// Map scenery (not kept as entities) of the raws the zone randomizer
    /// carries (`randomize::DRAGGED`): id and map position (not saved;
    /// `carried_props` replays the zone moves on them).
    pub drag_props: Vec<(i64, [f32; 3])>,
    /// A map tree's def and its model's trunk cylinder (map data, not
    /// saved), for the physics start of its fall.
    pub tree_kind: BTreeMap<i64, (String, [f32; 2])>,
    /// Trees a building's WoodCutter spawn effect felled (0x42f8f0, see
    /// m2_game::buildings::spawn::effects), by map id (saved).
    pub felled: BTreeMap<i64, Fall>,
    /// The building defs' pieces as their damage breaks them (def data,
    /// not saved; `build::PieceSite`).
    pub piece_sites: HashMap<String, Option<Rc<build::PieceSite>>>,
    /// Standing pieces' volumes by def and scale bits, as contact
    /// partners (model data, not saved; `piecebody`).
    pub piece_static: HashMap<(String, u32), Option<piecebody::PieceMass>>,
    /// The closed loop's units, from a recording's volume matrices in
    /// place of the poses (tests only).
    #[cfg(test)]
    pub(in crate::world) unit_partners_rec: Option<Vec<piecebody::UnitPartner>>,
    /// Whether two standing pieces of a building overlap, by building and
    /// the pieces' indices, lower first (model data, not saved;
    /// `piecebody`).
    pub piece_overlap: HashMap<(u64, u32, u32), bool>,
    /// The piece pairs whose contacts are refused: BuildingPieces that
    /// overlapped while both were unbroken, by building and indices, lower
    /// first (`piecebody`). Saved in STATE_VERSION 51 so a restore replays
    /// the falls exactly, though the game's lists are not saved; an older
    /// save rebuilds them at the next fall.
    pub piece_ignore: BTreeSet<(u64, u32, u32)>,
    /// Piece defs whose volumes have taken their random points (saved).
    pub pieces_sampled: BTreeSet<String>,
    /// Buildings' pieces since their first fall (saved).
    pub piece_memo: BTreeMap<Id, build::PieceMemo>,
    /// Broken pieces whose zone timer polls first in the next quant, by the
    /// quant they broke in (saved).
    pub piece_zone_draws: Vec<i64>,
    /// Broken pieces and their rigid bodies (saved; `piecebody`).
    pub piece_bodies: Vec<piecebody::PieceBody>,
    /// Piece defs' body inputs, their random points drawn the first time
    /// one simulates (saved).
    pub piece_mass: BTreeMap<String, piecebody::PieceMass>,
    /// The dead units' death animations (saved).
    pub death_poses: BTreeMap<Id, pose::DeathAnim>,
    /// The dead units' UnitDeath phases (saved; [`death::Death`]).
    pub deaths: BTreeMap<Id, death::Death>,
    /// The units that carry the grave's volume (added at the tombstone's
    /// spawn and never taken off, `World::grave_volume`; saved from
    /// STATE_VERSION 50).
    pub graves: std::collections::BTreeSet<Id>,
    /// The units whose AnimationsFSM has quanted in this quant (not saved:
    /// empty between quants).
    pub(crate) fsm_quanted: std::collections::BTreeSet<Id>,
    /// The units whose swing clip stopped in this quant after its hit (not
    /// saved: empty between quants): their Attacker is still busy to this
    /// quant's behaviour (`fight_step`).
    pub(crate) swing_stops: std::collections::BTreeSet<Id>,
    /// Units killed in this quant after their FSM's quant: their death
    /// request waits for the next (not saved: empty between quants).
    pub(crate) late_deaths: std::collections::BTreeSet<Id>,
    /// The units' AnimationsFSM subsets, once one left its `WorkSubset`
    /// (saved; [`pose::AnimRun`]).
    pub anim_runs: BTreeMap<Id, pose::AnimRun>,
    /// Units fading at a building's door, going in or out ([`ai::Fade`]).
    pub fades: BTreeMap<Id, ai::Fade>,
    /// The m2sensors' InfrequentQuantManager game-time sections
    /// ([`SensorSection`], saved from STATE_VERSION 41).
    pub sensors: Vec<SensorSection>,
    /// The units' poses and boundary boxes ([`pose::PoseState`], saved
    /// from STATE_VERSION 42).
    pub poses: BTreeMap<Id, pose::PoseState>,
    /// The `creatures_anim` extenders' states ([`creatures::Creature`],
    /// saved from STATE_VERSION 42).
    pub creatures: BTreeMap<Id, creatures::Creature>,
    /// Trade-post markers (`place_tradepost`): taken by a building put on
    /// one (0x430b90), put back when a trade post dies (0x670430) (saved).
    pub markers: Vec<markers::Marker>,
}

/// One of `Game::InfrequentQuantManager`'s game-time sections the
/// m2sensors (Game::AI::Vision::Sensor) share (0.5 s, the only game-time
/// subscribers on map 13 to 15 s [R probe13-27064]): its subscribers in
/// subscription order, and whether its Periodic (+8) has had its first
/// poll, the random start (0x48f6d0, site 0x48f6da) a new section draws
/// at its first tick (0x48f190) [O, R probe13-27064: the wave's fifth
/// peasant opens a second section at 5061 and it draws at 5131].
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Default, PartialEq)]
pub struct SensorSection {
    pub subs: Vec<Id>,
    pub started: bool,
}

/// A unit the AnimationsFSM idles: alive, on the ground, legs idle (300
/// ms after a move ended, FootAnimFoot 0x420320/0x420540 [O]), not
/// swinging or repairing. The legs' request does not ask the mover: the
/// quant that reaches the 300 ms sends 'idle' (notify 0x36) unless the
/// legs' FSM is in its move state, current and pending (0x531020 and
/// 0x531060) [O], so a unit turning on the spot for its next walk idles
/// until its MoveStep asks for 'move' again [R anim13-13568: the boss
/// ogre's `pose_to_idle` at 4864 and 11906 ms, `pose_to_walk` a quant
/// later]. A unit inside a building idles on [R
/// anim13-13568: peasant_female 0x42d01e80, in the guild from 3.2 s, plays
/// its idle clip on and starts it again at 8229 ms].
fn idle_standing(e: &Ent, u: &Unit, repairing: bool) -> bool {
    e.alive && u.flight.is_none() && !u.motion.moving && u.motion.legs_idle() && e.fighter.swing.is_none() && e.fighter.in_attack.is_none() && !repairing
}

/// Subscribe (0x48f450) joins a section of the same interval with
/// `0 < count < 16` [O].
pub const SENSOR_SECTION_MAX: usize = 16;

/// eZones::Quant's timer period, seconds (0x10097d88) [O].
pub const ZONE_PERIOD: f32 = 0.15;

/// A felled map tree (0x65d850): when, and the spin its body got.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Fall {
    /// Game ms of the felling; its SoftDeleter ends TREE_FADE_MS later.
    pub at_ms: i64,
    /// Angular velocity about a horizontal axis (x, y), rad/s.
    pub spin: [f32; 2],
}

fn floats(n: &Node) -> Vec<f32> {
    n.values().filter_map(Value::as_f64).map(|v| v as f32).collect()
}

fn rect_of(n: Option<&Node>) -> Option<[f32; 4]> {
    let f = floats(n?);
    (f.len() >= 4).then(|| [f[0], f[1], f[2], f[3]])
}

/// Per-entity data of the mission file that `m2_world::Instances` leaves out.
#[derive(Default, Clone)]
struct Extra {
    nationality: Option<String>,
    /// `{"zones" {areadisable "obstacle_l1_1"} ...}`: obstacles of other upgrade levels.
    disabled: Vec<String>,
    generator: Option<TreasuresGenerator>,
    tags: Vec<String>,
    /// The `.mi` entity node when it carries an inline `{"fogvisor" ...}`.
    node: Option<Node>,
    /// `{flags "randomizable"}` / `"super_randomizable"` as
    /// [`randomize::FLAG_MOVE`] / [`randomize::FLAG_COPY`] bits.
    rnd: u8,
}

impl World {
    /// Load the mission in map folder `dir` (`map/single_missions/single_01`).
    /// `water` is the map's water altitude.
    pub fn load(vfs: std::sync::Arc<Vfs>, dir: &str, water: f32, seed: u32) -> Result<World> {
        Self::load_with(vfs, dir, water, seed, None)
    }

    /// [`World::load`] for a new multiplayer game: every kingdom's treasury
    /// starts with `mp_start_gold` (Kingdom::Load 0x6568b0 sets the game
    /// option 0x9b40e4 when `Multiplayer::CanSetupMultiplayerOptions`) [O].
    pub fn load_with(vfs: std::sync::Arc<Vfs>, dir: &str, water: f32, seed: u32, mp_start_gold: Option<f32>) -> Result<World> {
        let dir = m2_vfs::normalize(dir).trim_end_matches('/').to_owned();
        let mi = mission_file(&vfs, &dir);
        let mut docs = Vec::new();
        for f in [format!("{dir}/map"), mi] {
            if vfs.exists(&f) {
                docs.push(m2_sdl::parse(&vfs.read(&f)?).map_err(|e| anyhow::anyhow!("{f}: {e:?}"))?);
            }
        }
        World::load_docs_with(vfs, &dir, &docs, water, seed, mp_start_gold)
    }

    /// Load a mission from its map and mission documents: the map folder's
    /// `map` and `.mi`, or an original save's `map.sav` and `mission.sav`,
    /// which have the same form (docs/saves.md §7). The terrain comes from
    /// the map folder `dir`.
    pub fn load_docs(vfs: std::sync::Arc<Vfs>, dir: &str, docs: &[m2_sdl::Document], water: f32, seed: u32) -> Result<World> {
        Self::load_docs_with(vfs, dir, docs, water, seed, None)
    }

    fn load_docs_with(vfs: std::sync::Arc<Vfs>, dir: &str, docs: &[m2_sdl::Document], water: f32, seed: u32, mp_start_gold: Option<f32>) -> Result<World> {
        let dir = m2_vfs::normalize(dir).trim_end_matches('/').to_owned();
        let mut heightmap = m2_terrain::parse_heightmap(&vfs.read(&format!("{dir}/.heightmap"))?).context("heightmap")?;
        let (mut clip_world, mut clip_pather, mut clip_haze) = (None, None, None);
        let mut kingdoms = Kingdoms::default();
        let mut extra: HashMap<i64, Extra> = HashMap::new();
        let mut tag_order: Vec<i64> = Vec::new();
        let mut zones = HashMap::new();
        let mut zone_order = Vec::new();
        let mut rnd_prohibited = Vec::new();
        let mut no_build_polys = Vec::new();
        let mut locals = ProgramDb::default();
        let (mut trigger_node, mut quest_node): (Option<Node>, Option<Node>) = (None, None);
        let mut days = DaysCounter::default();
        let mut diplomacy: Option<(Vec<String>, Vec<i64>)> = None;
        for doc in docs {
            for n in doc.nodes() {
                let name = n.name.to_ascii_lowercase();
                match name.as_str() {
                    "clippers" => {
                        if let Some(a) = n.child("[auto]") {
                            clip_world = clip_world.or(rect_of(a.child("world")));
                            clip_pather = clip_pather.or(rect_of(a.child("pather")));
                            clip_haze = clip_haze.or(rect_of(a.child("haze")));
                        }
                    }
                    "kingdoms" if kingdoms.list.is_empty() => {
                        kingdoms = Kingdoms::load(n, &LoadContext { mp_start_gold, ..LoadContext::default() }).map_err(|e| anyhow::anyhow!("kingdoms: {e:?}"))?;
                    }
                    "days_counter" => days.load(n, 0),
                    "diplomacy" => {
                        let names = n
                            .children()
                            .filter(|c| c.name.eq_ignore_ascii_case("kingdom"))
                            .filter_map(|c| c.child("kingdomdescriptor").and_then(|d| d.value(0)).and_then(Value::as_str).map(str::to_owned))
                            .collect();
                        let rel = n
                            .child("relations")
                            .map(|r| r.children().filter_map(|c| c.value(0).and_then(Value::as_i64)).collect())
                            .unwrap_or_default();
                        diplomacy = Some((names, rel));
                    }
                    "tags" => {
                        let vals: Vec<&Value> = n.values().collect();
                        if let Some(id) = vals.last().and_then(|v| v.as_i64()) {
                            if !tag_order.contains(&id) {
                                tag_order.push(id);
                            }
                            let e = extra.entry(id).or_default();
                            e.tags.extend(vals[..vals.len() - 1].iter().filter_map(|v| v.as_str()).map(str::to_owned));
                        }
                    }
                    "entity" => {
                        let Some(id) = n.value(1).and_then(Value::as_i64) else { continue };
                        let e = extra.entry(id).or_default();
                        if n.children().any(|c| c.quoted_name && c.name.eq_ignore_ascii_case("fogvisor")) {
                            e.node = Some(n.clone());
                        }
                        if let Some(k) = n
                            .child("entitynationality")
                            .and_then(|c| c.child("fatherland"))
                            .and_then(|c| c.child("kingdomdescriptor"))
                            .and_then(|c| c.value(0))
                            .and_then(Value::as_str)
                        {
                            e.nationality = Some(k.to_owned());
                        }
                        if let Some(f) = n.child("flags") {
                            e.rnd |= randomize::flag_bits(f.values().filter_map(Value::as_str));
                        }
                        if let Some(z) = n.child("zones") {
                            e.disabled.extend(
                                z.children()
                                    .filter(|c| c.name.eq_ignore_ascii_case("areadisable"))
                                    .filter_map(|c| c.value(0).and_then(Value::as_str))
                                    .map(|s| s.to_ascii_lowercase()),
                            );
                        }
                        if let Some(g) = n.child("treasuresgenerator") {
                            let mut t = TreasuresGenerator::default();
                            t.load(g);
                            e.generator = Some(t);
                        }
                    }
                    "helper/zones" => {
                        for z in n.children().filter(|c| c.name.eq_ignore_ascii_case("circle")) {
                            let p = z.child("position").map(floats).unwrap_or_default();
                            let id = z.child("id").and_then(|c| c.value(0)).and_then(Value::as_str);
                            let r = z.child("radius").and_then(|c| c.value(0)).and_then(Value::as_f64);
                            if let (Some(id), Some(r), true) = (id, r, p.len() >= 2) {
                                zones.insert(id.trim().to_owned(), Zone { center: V2::new(p[0], p[1]), radius: r as f32 });
                                zone_order.push(id.trim().to_owned());
                            }
                        }
                    }
                    // RandomizationManager's `prohibited_zone` names (0x41cb40).
                    "randomization_manager" => {
                        rnd_prohibited.extend(n.children().filter(|c| c.name.eq_ignore_ascii_case("prohibited_zone")).filter_map(|c| c.value(0).and_then(Value::as_str)).map(|s| s.trim().to_owned()));
                    }
                    // ProhibitedBuildingsZones (static info 0xacad80): `poly`
                    // zones, points relative to `position`.
                    "prohibited_buildings_zones" => {
                        for z in n.child("zones").into_iter().flat_map(|z| z.children()).filter(|c| c.name.eq_ignore_ascii_case("poly")) {
                            let p = z.child("position").map(floats).unwrap_or_default();
                            let count = z.child("count").and_then(|c| c.value(0)).and_then(Value::as_i64).unwrap_or(0);
                            let pts: Vec<V2> = (0..count)
                                .filter_map(|i| z.child(&format!("point{i}")).map(floats))
                                .filter(|q| q.len() >= 2 && p.len() >= 2)
                                .map(|q| V2::new(p[0] + q[0], p[1] + q[1]))
                                .collect();
                            if pts.len() >= 3 {
                                no_build_polys.push(pts);
                            }
                        }
                    }
                    "helper/spawn_program_collection" => {
                        locals.programs.extend(n.children().map(m2_game::buildings::spawn::data::SpawnProgram::parse));
                    }
                    "helper/triggers" => trigger_node = trigger_node.or_else(|| Some(n.clone())),
                    "helper/quests" => quest_node = quest_node.or_else(|| Some(n.clone())),
                    _ => {}
                }
            }
        }
        let clip_world = clip_world.unwrap_or([-150.0, -150.0, 150.0, 150.0]);
        let clip_pather = clip_pather.unwrap_or(clip_world);
        let mut defs = Defs::new(&vfs);
        let mut all = m2_world::Instances::default();
        for doc in docs {
            let i = m2_world::Instances::parse(doc);
            all.entities.extend(i.entities);
            all.links.extend(i.links);
        }
        let linked: std::collections::HashSet<i64> = all.links.iter().map(|l| l.child).collect();
        let mut ents = BTreeMap::new();
        let mut load_order = Vec::new();
        let mut map_upgrade = HashMap::new();
        let mut map_upgrade_cap = HashMap::new();
        let mut outlines = Vec::new();
        let mut owner_of: Vec<i64> = Vec::new();
        let mut actors: Vec<bool> = Vec::new();
        let mut max_id = 0i64;
        let mut permits = Vec::new();
        let mut trees = Vec::new();
        let mut tree_z = HashMap::new();
        let mut drag_props = Vec::new();
        let mut tree_kind = BTreeMap::new();
        let mut tp_markers = Vec::new();
        // The map's entities in the order they load: the first of a type
        // loads its resources (polyhedron volumes, sprites), each instance
        // its sprite views and spawn script [I: the order].
        let mut spawn_order: Vec<(bool, Option<std::rc::Rc<DefData>>, defs::LoadDraws)> = Vec::new();
        let mut model_seen = std::collections::HashSet::new();
        for e in &all.entities {
            max_id = max_id.max(e.id.unwrap_or(0));
            let first = model_seen.insert(e.def.to_ascii_lowercase());
            let poly = if first { defs.get(&vfs, &e.def).filter(|d| !d.polyhedra.is_empty()) } else { None };
            spawn_order.push((first, poly, defs.load_draws(&vfs, &e.def)));
            let (Some(id), Some([x, y])) = (e.id, e.xy) else { continue };
            if linked.contains(&id) {
                continue;
            }
            let Some(d) = defs.get(&vfs, &e.def) else { continue };
            let ground = heightmap.ground(x, y);
            // The def's obstacles and door already carry its scale; a map
            // `scale` replaces the def's (eEntity::LoadIt 0x10002730).
            let mut e = e.clone();
            let full_scale = if e.scale_given { e.scale } else { d.scale };
            e.scale = if e.scale_given { e.scale / d.scale.max(1e-6) } else { 1.0 };
            let m = e.matrix(if e.constrain.as_deref() == Some("water") { water } else { ground });
            let x0 = extra.get(&id).cloned().unwrap_or_default();
            // The obstacle zones go through the entity's matrix, which
            // carries the whole scale (Compose, m2_world::compose), from
            // the model's own vertices, each coordinate a sum kept in x87
            // precision and stored once [O; R obst13-39748: all 454 polygon
            // zones 13_giant_ogre inserts are these bits]. A load for a
            // save before STATE_VERSION 37 (nav::legacy) keeps the f32
            // matrix and the def-scaled vertices the port used then.
            let legacy = nav::legacy();
            let (r, ml) = (m2_world::compose(e.angles, full_scale), e.matrix_f32(m.pos[2]));
            for (oi, o) in d.obstacles.iter().enumerate().filter(|(_, o)| !x0.disabled.contains(&o.name.to_ascii_lowercase())) {
                let verts: Vec<V2> = if legacy {
                    o.verts.iter().map(|v| ml.transform([v.x, v.y, 0.0])).map(|p| V2::new(p[0], p[1])).collect()
                } else {
                    d.obstacles_raw[oi]
                        .iter()
                        .map(|v| {
                            let c = |k: usize| (m.pos[k] as f64 + v.x as f64 * r[0][k] as f64 + v.y as f64 * r[1][k] as f64) as f32;
                            V2::new(c(0), c(1))
                        })
                        .collect()
                };
                outlines.push(Outline { name: o.name.clone(), radius: o.radius, verts, class: o.class });
                owner_of.push(id);
                actors.push(d.actor);
            }
            if d.permit_body && !d.obstacles.is_empty() {
                permits.push((V2::new(x, y), d.radius * e.scale.max(1e-3)));
            }
            if markers::is_marker(&e.def) {
                tp_markers.push(markers::Marker { map_id: Some(id), pos: V2::new(x, y), gone_ms: None, due_ms: None });
            }
            if d.classes.iter().any(|c| c.eq_ignore_ascii_case("tree")) {
                trees.push((id, V2::new(x, y)));
                tree_z.insert(id, m.pos[2]);
                if let Some(c) = d.fall_cylinder {
                    tree_kind.insert(id, (d.name.to_ascii_lowercase(), c));
                }
            }
            let gameplay = d.is_building() && (d.spawner.is_some() || x0.nationality.is_some() || d.generator.is_some()) || d.loot_pickup;
            // A tagged map object stays too: scripts name it (34_skeleton_king's
            // `Protect entity {Protected_tag temple1}` on a `place_temple`; without
            // it the temple guards had nothing to protect and marched on the castle).
            let tagged = !x0.tags.is_empty() && !d.is_unit();
            if !(gameplay || tagged || d.is_unit() && d.behaviour.is_some()) {
                if randomize::DRAGGED.iter().any(|r| d.name.eq_ignore_ascii_case(r)) {
                    drag_props.push((id, [x, y, m.pos[2]]));
                }
                continue;
            }
            let kingdom = x0.nationality.as_deref().and_then(|k| kingdoms.find(k));
            let fwd = {
                let r = m.rows[0];
                let l = (r[0] * r[0] + r[1] * r[1]).sqrt().max(1e-6);
                V2::new(r[0] / l, r[1] / l)
            };
            let door = d.door_at(e.upgrade.unwrap_or(0)).map(|p| {
                let w = m.transform(p);
                V2::new(w[0], w[1])
            });
            let mut ent = Ent {
                id: id as Id,
                def: d.clone(),
                kind: if d.is_unit() { Kind::Unit } else { Kind::Building },
                kingdom,
                pos: V2::new(x, y),
                z: m.pos[2],
                fwd,
                alive: true,
                hp: d.max_health,
                max_hp: d.max_health,
                fighter: Fighter::new(&d),
                gold: 0.0,
                tax_gold: 0.0,
                tags: x0.tags.clone(),
                level: 1,
                upgrade: e.upgrade,
                home: None,
                door,
                approach: None,
                spawner: d.spawner.as_ref().map(|(l, g)| SpawnerExtender::new(l, g)),
                spawner_on: true,
                generator: x0.generator.or(d.generator),
                unit: None,
                inside: None,
                spawned: false,
                visor: d.fog.visor(x0.node.as_ref(), e.scale),
                in_build: false,
                site: None,
                hire: Vec::new(),
            obstacles: Vec::new(),
            ruined: None,
            tower: Default::default(),
            beh: None,
            quanted: true,
            hp_last: f32::NAN,
            mood: 80.0,
            mood_factor: 1.0,
            repair_claim: None,
            };
            if ent.is_unit() {
                ent.unit = Some(Box::new(new_unit(&d, None)));
            }
            if ent.kind == Kind::Building {
                map_upgrade.insert(id as Id, ent.upgrade.unwrap_or(0));
                if let Some(m) = e.max_upgrade.filter(|&m| m >= 0) {
                    map_upgrade_cap.insert(id as Id, m);
                }
            }
            load_order.push(id as Id);
            ents.insert(id as Id, ent);
        }
        let map_ground = |x: f32, y: f32, c: Option<&str>| match c.map(str::to_ascii_lowercase).as_deref() {
            Some("water") => water,
            Some("zero") => 0.0,
            _ => heightmap.ground(x, y),
        };
        // The map's creatures (`creatures_anim`): their defs and matrices.
        let mut map_creatures = BTreeMap::new();
        for e in &all.entities {
            let Some(d) = defs.get(&vfs, &e.def).filter(|d| d.creature.is_some()) else { continue };
            if let (Some(id), Some(m)) = (e.id, areas::placed(e, &d, &map_ground)) {
                map_creatures.insert(id as Id, (e.def.clone(), creatures::to12(&m)));
            }
        }
        // The synced generator: the level-load draws come first, from a
        // counter of 0 (missions.md §8.2): the grass clearing of the map's
        // buildings and the path network's BSP [O]; their order here [I].
        let mut rng = Lcg::new(seed);
        // As each entity loads [R av2-9676, single_03]: a new type's
        // polyhedron volumes take 16 random inside points each (traceable
        // 0x1000b768, 15,900) and its animated sprites their phase (render
        // 0x10012e64, 15); each instance draws twice per sprite view
        // (0x10012953, 205; 0x10013502, 215 with the fx starts) and once
        // for a `start_2_rnd_anim_frame` script (scene 0x1008d99c, 2).
        // In the game the fx sprites' starts (0x10013502) come after the
        // last entity's views, and the script draws with the entity's
        // notify 7 below [R loadsteps13g-30768: 13_giant_ogre's 71 fx starts
        // follow every view and polyhedron]. A load for a save before
        // STATE_VERSION 38 (nav::legacy_grass_on) draws them with each
        // entity as the port did then.
        let old_order = nav::legacy_grass_on();
        let mut fx_starts = 0u32;
        for (first, poly, ld) in &spawn_order {
            let views = ld.sprite_views;
            if let Some(d) = poly {
                // ePolyhedron::Load 0x10008410 then moves the vertices by
                // the points' mean and keeps it as the shape's Offset
                // (+0x7c, ePolyhedron::Offset) [O]; the static areas stay
                // where the model put them [R storage13b: 2,235 of 2,236
                // boxes with the vertices unmoved, 2,169 moved]; why they
                // do not follow is [I] (the volumes' world matrices carry no
                // Offset [R av2k], and the bodies' shapes keep the moved
                // vertices, as Intersecting gets them [R av2j]).
                for p in &d.polyhedra {
                    m2_game::buildings::spawn::effects::polyhedron_points(p, 100_000, || rng.next_raw());
                }
            }
            let mut n = if *first { views } else { 0 } + 2 * views;
            if old_order {
                n += ld.fx_sprites + ld.script_rand as u32;
            } else {
                fx_starts += ld.fx_sprites;
            }
            for _ in 0..n {
                rng.next_raw();
            }
        }
        for _ in 0..fx_starts {
            rng.next_raw();
        }
        // The map's static areas, from the boundaries.
        let mut static_areas = areas::static_areas(&all, &mut defs, &vfs, &map_ground);
        for a in &mut static_areas {
            a.ent = ents.contains_key(&(a.id as Id));
        }
        let entities = LoadTail::entities(&all, &spawn_order, &defs, &vfs);
        let poly_draws = rng.counter;
        let grass = build::GrassGrid::load(&vfs, &dir);
        let mut terrain = nav::field(&heightmap);
        let mut land_mesh = build::LandMesh::load(&vfs, &dir);
        // The map's buildings flatten their ground as they are put down
        // (0x53d190 on notify 7), before the network is built.
        // The map's ground was flattened in the editor by "buildground"
        // dummies (m2dummy entities with their own build_area, one at each
        // building), which flatten again as they load, through the
        // extender's notify 7 (0x54f030 -> 0x54e8b0); the map's buildings
        // do not [R flat-36804: single_01's 27 flattens are its 27 dummies,
        // in .mi order, each from 0x54f065; the area in the dummy's own frame,
        // times its `scale` as the defs' areas are]. Each is placed on the land as
        // it loads (its z = LandAltitude) and the buildings near it are
        // placed again after its flattening (build::place_around); a
        // building is placed on the land as it loads [I].
        // Then each entity's notify 7 in load order: a dummy flattens and
        // clears its grass, an entity's late FXAttachments draw their start
        // delay (0x71c000, site 0x71c086) and a `start_2_rnd_anim_frame`
        // script its frame [R loadsteps13g-30768: grass 147, delays 112,
        // grass 10,829, script 2, grass 690 on 13_giant_ogre; I: the order
        // within one entity].
        for (mi, me) in all.entities.iter().enumerate() {
            let Some(mid) = me.id else { continue };
            if let (Some(g), Some([x, y])) = (me.build_ground, me.xy) {
                let r = me.matrix(0.0).rows[0];
                let l = (r[0] * r[0] + r[1] * r[1]).sqrt().max(1e-6);
                let k = if me.scale_given { me.scale } else { 1.0 };
                let (pos, area) = (V2::new(x, y), [g[0] * k, g[1] * k, g[2] * k, g[3] * k]);
                let fwd = V2::new(r[0] / l, r[1] / l);
                build::flatten_site(&mut terrain, &mut heightmap, land_mesh.as_mut(), pos, fwd, area, [g[4], g[5]], true);
                build::place_around(&mut ents, &terrain, pos, area);
                // 0x54e8b0 ends with the grass clearing of the dummy's zone
                // (0x545980); the map's buildings clear none at load.
                if !nav::legacy_grass_on() {
                    build::clear_grass_at(grass.as_ref(), pos, fwd, area, [g[4], g[5]], &mut rng);
                }
            } else if let Some(e) = ents.get_mut(&(mid as Id)).filter(|e| e.kind == Kind::Building) {
                e.z = build::dummy_z(&terrain, e.pos);
            }
            if !old_order {
                let n = ents.get(&(mid as Id)).map_or(0, |e| e.def.fx_delays.len()) + spawn_order[mi].2.script_rand as usize;
                for _ in 0..n {
                    rng.next_raw();
                }
            }
        }
        // Saves before STATE_VERSION 38 were made with the map's buildings
        // clearing the grass after the flattening (nav::legacy_grass).
        if nav::legacy_grass_on() {
            for e in ents.values().filter(|e| e.kind == Kind::Building) {
                build::clear_grass(grass.as_ref(), e, &mut rng);
            }
        }
        // Event 0x331d: BuildLODData over the whole working map, heights
        // only (the slope levels stay as Include built them) [O, R
        // obs-29344; see nav::lod_height].
        for c in &mut terrain.cells {
            c.height_cm = nav::lod_height(c.height_cm);
        }
        // Before STATE_VERSION 38 the map entities' late FXAttachments drew
        // their start delays here, by id (0x71c086: 94 on a single_03 load
        // [R rng-single_03-54328]).
        if old_order {
            for e in ents.values() {
                for _ in &e.def.fx_delays {
                    rng.next_raw();
                }
            }
        }
        let grass_draws = rng.counter;
        LOAD_DRAWS.with(|c| c.set((poly_draws, grass_draws, rng.state, 0, 0)));
        let t0 = std::time::Instant::now();
        // A network builds as it is made (ctor 0x100fb190 -> Build
        // 0x100faee0), from the zones already in the path storage
        // (0x100fad50) [O]. On a single_03 load every zone is in by then:
        // the seven builds make all the network draws (31,367 -> 96,007,
        // 64,640 BSP steps) and no InsertObstacle runs until game time
        // 35,080 ms (`eZones::OnPnetInside` at t=185 finds the zones in
        // already) [R av2-33868]. The port's BSP gives 64,683 from the same
        // zones since its grid has Build's block count (31x31 here; it was
        // 30x30 and 3.4k short) [O].
        let (mut nav, idx) = Nav::build(clip_world, clip_pather, &outlines, &actors, Some(&terrain), &mut rng);
        LOAD_DRAWS.with(|c| c.set((poly_draws, grass_draws, c.get().2, rng.counter, rng.state)));
        nav.edited = false;
        // The first quant's draws [R av2-9676; I: their order]: each
        // creatures_anim (frogs, rabbits) starts in state 4 and draws its
        // idle time (0x52de71, 8); the Periodic random starts (0x48f6d0,
        // site 0x48f6da). At t=62 the game's first ticks are, in order, the
        // InfrequentQuantManager's game-time section (0x48f190), each
        // kingdom's fogmap (0x4d2170, 2), SafetyField (0x501160, drawn by
        // the port with the safety fields), EntityOpacityHelper (0x6776c0)
        // and Quests (0x6675b0), 6 in all [R av2-33868].
        // Runs H, I and J on 13 give the load quant's order [R
        // loadsteps13h-22716, 13i-30440, 13j-44792]: the 6 Periodic starts,
        // one scene periodic-timer start (0x1001330a; which timer is [I]),
        // then the triggers (mission_started's spawns and orders), and only
        // then the creatures' idle draws among the other timer starts; the
        // creatures' draws are in `load_tail` (with the trigger and zone
        // timer starts, see `LoadTail`), made after the first quant's
        // script run.
        let first_quant = 3 + kingdoms.list.len() as u32 + 1;
        for _ in 0..first_quant {
            rng.next_raw();
        }
        for (owner, i) in owner_of.iter().zip(idx) {
            if let (Some(e), Some(i)) = (ents.get_mut(&(*owner as Id)), i) {
                let e: &mut Ent = e;
                if e.kind == Kind::Building {
                    e.obstacles.push(i);
                }
            }
        }
        eprintln!(
            "world: {} entities ({} with gameplay), {} obstacles in the path network ({:.1} s); load draws: loading {}, grass {}, network and first quant {} (kingdoms {})",
            all.entities.len(),
            ents.len(),
            nav.obstacles,
            t0.elapsed().as_secs_f32(),
            poly_draws,
            grass_draws - poly_draws,
            rng.counter - grass_draws,
            kingdoms.list.len()
        );
        // Relations are the lower triangle row by row, (1,0), (2,0), (2,1), ...
        // (Majesty2.exe 0x557310, m2_render::fog::Diplomacy); 1 is Enemy.
        let nk = kingdoms.list.len();
        let mut war = vec![vec![false; nk]; nk];
        if let Some((names, rel)) = &diplomacy {
            let idx: Vec<Option<usize>> = names.iter().map(|n| kingdoms.find(n)).collect();
            for row in 1..names.len() {
                for col in 0..row {
                    let v = rel.get(row * (row - 1) / 2 + col).copied().unwrap_or(0);
                    if let (Some(a), Some(b)) = (idx[row], idx[col]) {
                        war[a][b] = v == 1;
                        war[b][a] = v == 1;
                    }
                }
            }
        }
        // The fog of war (GameStateForOfWarInitHelper 0x452c20 turns it on for
        // every mission) over the haze box, eFog's bounds.
        let fog = clip_haze.and_then(|r| m2_render::fog::Rect::new([r[0], r[1]], [r[2], r[3]])).map(|rect| {
            let (names, rel) = diplomacy.clone().unwrap_or_default();
            fog::WorldFog::new(rect, fog::relations(nk, &names, &rel, |n| kingdoms.find(n)))
        });
        let mut relation = {
            let (names, rel) = diplomacy.clone().unwrap_or_default();
            fog::relations(nk, &names, &rel, |n| kingdoms.find(n))
        };
        for (i, r) in relation.iter_mut().enumerate() {
            r[i] = 3;
        }
        // The map's safety field grid (.mi `safety_field`, else the ctor's
        // 32 x 32), sized to the world clipper (0x501110).
        let sf_def = docs.iter().flat_map(|d| d.nodes()).find_map(|n| m2_game::targets::data::map_targets(std::slice::from_ref(n)).safety_field).unwrap_or_default();
        let safety = {
            let mut f = m2_game::targets::safety::SafetyField::new(sf_def);
            f.init(clip_world, &(0..nk).collect::<Vec<_>>());
            Some(f)
        };
        let target_set = m2_game::targets::data::load_settings(&vfs).unwrap_or(m2_game::targets::consts::Settings::SHIPPED);
        let hero_factors = m2_game::targets::data::load_hero_factors(&vfs).unwrap_or_default();
        let monster_factors = m2_game::targets::data::load_monster_factors(&vfs).unwrap_or_default();
        let globals = ProgramDb::load(&vfs).map_err(|e| anyhow::anyhow!("spawn programs: {e:?}"))?;
        let mut shops = Shops::load(&vfs).unwrap_or_default();
        // The mission's own trading settings over shops.set (0x44c410).
        for n in docs.iter().flat_map(|d| d.nodes()).filter(|n| n.name.eq_ignore_ascii_case("shops")) {
            shops.apply_mission(n);
        }
        let name_table = std::rc::Rc::new(names::NameTable::load(&vfs, &shops));
        let player = kingdoms.list.iter().position(|k| k.human);
        let script = m2_game::mission::MissionScript::parse(trigger_node.as_ref(), quest_node.as_ref()).map_err(|e| anyhow::anyhow!("mission script: {e}"))?;
        let vfs_spells = vfs.clone();
        let rnd_flags = all.entities.iter().filter_map(|e| e.id).filter_map(|id| extra.get(&id).filter(|x| x.rnd != 0 && ents.contains_key(&(id as Id))).map(|x| (id as Id, x.rnd))).collect();
        let mut w = World {
            vfs,
            dir,
            seed,
            clock: QuantControl::default(),
            rng,
            grass,
            rng_std: Lcg::new(seed.rotate_left(13) ^ 0x9e37_79b9),
            task_rng: Lcg::new(seed.rotate_left(7) ^ 0x7f4a_7c15),
            load_tail: LoadTail {
                triggers: trigger_node.as_ref().map_or(0, |n| n.children().filter(|c| c.name != "##").count() as u32),
                creatures: map_creatures.clone(),
                entities,
                units_from: (max_id as Id).saturating_add(1),
            },
            tag_rank: tag_order.iter().enumerate().map(|(i, id)| (*id as Id, i as u32)).collect(),
            ents,
            // Behaviour ports carry 16-bit object ids, as the game's do.
            next_id: (max_id as Id).saturating_add(1),
            kingdoms,
            player,
            days,
            defs,
            globals,
            locals,
            finder: PlaceFinder::new(),
            finder_settings: FinderSettings::default(),
            nav,
            heightmap,
            cost_grid: terrain.cost_grid(),
            terrain,
            land: BTreeMap::new(),
            land_mesh,
            land_src: BTreeMap::new(),
            land_mesh_z: BTreeMap::new(),
            nav_profile: nav::default_profile(),
            water,
            clip_world,
            zones,
            map_upgrade,
            map_upgrade_cap,
            shops,
            name_table,
            behaviour_set: Settings::shipped(),
            task_set: m2_game::tasks::consts::Settings::shipped(),
            war,
            hits: Vec::new(),
            mission: m2_game::mission::run::Mission::new(script),
            outcome: None,
            mp: None,
            randomization: false,
            rnd_flags,
            zone_order,
            rnd_prohibited,
            load_order,
            no_build_polys,
            rnd_zone_moves: Vec::new(),
            stats: Default::default(),
            treasury_row_day: 0,
            missiles: Vec::new(),
            events: Vec::new(),
            quants: 0,
            fog,
            flags: Vec::new(),
            inventions: BTreeMap::new(),
            lab_inventions: BTreeMap::new(),
            spell_books: BTreeMap::new(),
            hero_factors,
            monster_factors,
            target_set,
            relation,
            safety,
            safety_updated: false,
            spells: Rc::new(m2_game::magic::SpellDb::load(&vfs_spells)),
            invention_db: Rc::new(m2_game::buildings::hire::data::load_inventions(&vfs_spells).unwrap_or_default()),
            magic: magic::MagicState::default(),
            script: mstate::ScriptState::load(&vfs_spells, docs),
            heroes: heroes::Heroes::new(&vfs_spells),
            population: Default::default(),
            permits,
            trees,
            static_areas,
            map_creatures: map_creatures.clone(),
            tree_z,
            drag_props,
            tree_kind,
            felled: Default::default(),
            piece_sites: HashMap::new(),
            piece_static: HashMap::new(),
            #[cfg(test)]
            unit_partners_rec: None,
            piece_overlap: HashMap::new(),
            piece_ignore: BTreeSet::new(),
            pieces_sampled: BTreeSet::new(),
            piece_zone_draws: Vec::new(),
            piece_bodies: Vec::new(),
            piece_mass: BTreeMap::new(),
            death_poses: BTreeMap::new(),
            deaths: BTreeMap::new(),
            fsm_quanted: Default::default(),
            swing_stops: Default::default(),
            late_deaths: Default::default(),
            graves: Default::default(),
            anim_runs: BTreeMap::new(),
            piece_memo: BTreeMap::new(),
            fades: BTreeMap::new(),
            sensors: Vec::new(),
            poses: BTreeMap::new(),
            creatures: BTreeMap::new(),
            markers: tp_markers,
        };
        // Each map building ran WoodCutter as it entered the world (notify 7).
        let ids: Vec<Id> = w.ents.keys().copied().collect();
        for id in ids {
            w.fell(id);
        }
        let ids: Vec<Id> = w.ents.keys().copied().collect();
        for id in ids {
            w.place_approach(id);
        }
        // The visors' first explore (their first NC_Quant).
        w.update_fog();
        // The map's m2sensors joined the infrequent quant manager as they
        // entered the world (notify 7) [R probe13-27064: 5 on 13 at load];
        // the first section's first tick is among the first quant's draws
        // above [I: a map with more than 16 needs a second].
        w.sensor_sync();
        for s in &mut w.sensors {
            s.started = true;
        }
        // What a save's network changes are made against.
        w.nav.keep_base();
        Ok(w)
    }

    /// After a building's upgrade level changed from `old`: its door is the
    /// new level's bone (0x5441b0 reads Upgrades +0x208 on every lookup
    /// [O]), turned with the building, at the scale its old door was placed
    /// with (1 when the old level had none), and a new approach in front of
    /// it.
    pub(crate) fn refresh_door(&mut self, id: Id, old: i64) {
        let Some(e) = self.ents.get(&id) else { return };
        let new = e.upgrade.unwrap_or(0);
        if e.is_unit() || new == old {
            return;
        }
        let (pos, f) = (e.pos, e.fwd);
        let s = match (e.def.door_at(old), e.door) {
            (Some(p), Some(d)) if libm::hypotf(p[0], p[1]) > 1e-4 => nav::dist(d, pos) / libm::hypotf(p[0], p[1]),
            _ => 1.0,
        };
        // A level without a door bone (unique_tower_guard upgraded: the game
        // raises "Door point door_p not found" and exits, RepairBuildingTask
        // 0x51b080 [R run 23864]) keeps the old door here.
        let Some(p) = e.def.door_at(new) else { return };
        let door = V2::new(pos.x + (p[0] * f.x - p[1] * f.y) * s, pos.y + (p[0] * f.y + p[1] * f.x) * s);
        self.ents.get_mut(&id).unwrap().door = Some(door);
        self.place_approach(id);
    }

    /// A walkable spot in front of a building's door.
    fn place_approach(&mut self, id: Id) {
        let Some(e) = self.ents.get(&id) else { return };
        if e.is_unit() {
            return;
        }
        let door = e.door.unwrap_or(e.pos);
        let mut dir = V2::new(door.x - e.pos.x, door.y - e.pos.y);
        let l = (dir.x * dir.x + dir.y * dir.y).sqrt();
        // Without a door bone the game puts the units out on the model's
        // side axis (rows[1]: fwd turned +90 degrees), at least the
        // obstacles' bounding radius out [R: single_02's wolf, skeleton,
        // vampire, ogre and dragon lairs and single_03's lairs spawned
        // there, within 0.3 m].
        dir = if l > 1e-3 { V2::new(dir.x / l, dir.y / l) } else { V2::new(-e.fwd.y, e.fwd.x) };
        let min = if l > 1e-3 { 0.0 } else { e.def.radius };
        let mut p = door;
        for k in 0..40 {
            p = V2::new(door.x + dir.x * k as f32 * 0.5, door.y + dir.y * k as f32 * 0.5);
            if !self.blocked(p) {
                break;
            }
        }
        if min > 0.0 && nav::dist(p, door) < min {
            p = V2::new(door.x + dir.x * min, door.y + dir.y * min);
        }
        self.ents.get_mut(&id).unwrap().approach = Some(p);
    }

    /// Inside an obstacle of the path network: an entity's, or a terrain
    /// region of impassable cost (the sample under the point, which the
    /// regions follow).
    pub fn blocked(&self, p: V2) -> bool {
        self.nav.blocked(p) || (self.nav.net.is_some() && self.terrain.impassable(p, &self.nav_profile))
    }

    pub fn now(&self) -> i64 {
        self.clock.time_ms as i64
    }

    pub fn ground(&self, p: V2) -> f32 {
        self.heightmap.ground(p.x, p.y)
    }

    /// The land normal's x, y under a point (central differences).
    pub fn normal(&self, p: V2) -> (f32, f32) {
        let e = 0.5;
        let dx = self.ground(V2::new(p.x + e, p.y)) - self.ground(V2::new(p.x - e, p.y));
        let dy = self.ground(V2::new(p.x, p.y + e)) - self.ground(V2::new(p.x, p.y - e));
        let n = glam::Vec3::new(-dx, -dy, 2.0 * e).normalize();
        (n.x, n.y)
    }

    /// Dry land inside the pather clipper and outside obstacles.
    pub fn walkable(&self, p: V2) -> bool {
        let r = self.nav.rect;
        p.x > r[0] + 1.0 && p.y > r[1] + 1.0 && p.x < r[2] - 1.0 && p.y < r[3] - 1.0 && self.ground(p) > self.water - 0.25 && !self.blocked(p)
    }

    /// WoodCutter (0x42f8f0) of building `id`: every map tree standing in
    /// its `build_area` grown by half is knocked over (0x65d850), four synced
    /// draws each. A tree still fading is hit again (it is an entity until
    /// its SoftDeleter ends) and gets a new spin; its fade keeps running.
    pub fn fell(&mut self, id: Id) {
        use m2_game::buildings::spawn::effects::{fall_spin, fells, TREE_FADE_MS};
        let Some(e) = self.ents.get(&id).filter(|e| e.kind == Kind::Building) else { return };
        let Some(area) = e.def.build_area else { return };
        let (pos, fwd) = ([e.pos.x, e.pos.y], [e.fwd.x, e.fwd.y]);
        let now = self.now();
        for k in 0..self.trees.len() {
            let (t, p) = self.trees[k];
            if !fells(pos, fwd, area, [p.x, p.y]) {
                continue;
            }
            let at_ms = match self.felled.get(&t) {
                Some(f) if now - f.at_ms >= TREE_FADE_MS => continue,
                Some(f) => f.at_ms,
                None => now,
            };
            let r3 = [self.rng.next_raw(), self.rng.next_raw(), self.rng.next_raw()];
            // xPhysics::SimulationTry(tree, 1, "FallDown") between draws 3
            // and 4 (0x65d98a .. 0x65da74): the tree's trunk cylinder gets
            // its 16 random points once; the points stay with the model's
            // traceable object, so a later fall of a tree of the same kind
            // draws none [R tf-13292: every draw inside SimulationTry is
            // CalculateRandomPoints' (traceable.dll 0x1000b768, 3 a try,
            // 17..22 tries), and later falls draw none]. Shared per def
            // here, and known from the saved falls (a real fall's spin is
            // never 0) [I: per model resource].
            if let Some((kind, [cr, ch])) = self.tree_kind.get(&t).cloned() {
                let done = self.felled.iter().any(|(o, f)| f.spin != [0.0, 0.0] && self.tree_kind.get(o).is_some_and(|k| k.0 == kind));
                if !done {
                    let rng = &mut self.rng;
                    m2_game::buildings::spawn::effects::cylinder_random_points(cr, ch, || rng.next_raw());
                }
            }
            let r = [r3[0], r3[1], r3[2], self.rng.next_raw()];
            self.felled.insert(t, Fall { at_ms, spin: fall_spin(r) });
        }
    }

    pub fn alloc_id(&mut self) -> Id {
        let id = self.next_id;
        self.next_id = (self.next_id + 1).min(0xfffe);
        id
    }

    /// Placement 0x421ac0(unit, `p`, `origin`) [O, REA decompile]: the
    /// facing is the unit vector from `origin` to `p` (two draws for a
    /// random one when they are within 0.01), then the push-out 0x421a40:
    /// while the spot is blocked in the unit's network (0x421570), up to 21
    /// steps of facing x the network's radius (the profile's +4), doubled
    /// from the 11th.
    pub fn place_unit(&mut self, id: Id, p: V2, origin: V2) {
        use m2_game::buildings::hire::production::place;
        let Some(net) = self.ents.get(&id).filter(|e| e.unit.is_some()).map(|e| e.def.path_net) else { return };
        let size = nav::Nav::radius(net);
        let nav = &self.nav;
        let Some(pl) = place([p.x, p.y, 0.0], [origin.x, origin.y, 0.0], Some(Some(size)), &mut self.rng, |q| nav.blocked_in(net, V2::new(q[0], q[1]))) else { return };
        let q = V2::new(pl.pos[0], pl.pos[1]);
        let z = self.ground(q);
        if let Some(e) = self.ents.get_mut(&id) {
            e.pos = q;
            e.z = z;
            let l = (pl.dir[0] * pl.dir[0] + pl.dir[1] * pl.dir[1]).sqrt();
            if l > 0.0 {
                e.fwd = V2::new(pl.dir[0] / l, pl.dir[1] / l);
            }
        }
    }

    /// Create a unit of def `raw` at `pos` for `kingdom`.
    pub fn spawn_unit_at(&mut self, raw: &str, pos: V2, kingdom: Option<usize>, home: Option<Id>) -> Option<Id> {
        let vfs = self.vfs.clone();
        let d = self.defs.get(&vfs, raw)?;
        let id = self.alloc_id();
        let mut pos = pos;
        if self.blocked(pos) {
            if let Some(a) = home.and_then(|h| self.ents.get(&h)).and_then(|h| h.approach) {
                pos = a;
            }
        }
        let fwd = home
            .and_then(|h| self.ents.get(&h))
            .map(|h| V2::new(pos.x - h.pos.x, pos.y - h.pos.y))
            .filter(|v| v.x * v.x + v.y * v.y > 1e-4)
            .map(|v| {
                let l = (v.x * v.x + v.y * v.y).sqrt();
                V2::new(v.x / l, v.y / l)
            })
            .unwrap_or(V2::new(1.0, 0.0));
        let unit = new_unit(&d, None);
        let e = Ent {
            id,
            def: d.clone(),
            kind: Kind::Unit,
            kingdom,
            pos,
            z: self.ground(pos),
            fwd,
            alive: true,
            hp: d.max_health,
            max_hp: d.max_health,
            fighter: Fighter::new(&d),
            gold: 0.0,
            tax_gold: 0.0,
            tags: Vec::new(),
            level: d.level.level as i64,
            upgrade: None,
            home,
            door: None,
            approach: None,
            spawner: None,
            spawner_on: false,
            generator: None,
            unit: Some(Box::new(unit)),
            inside: None,
            spawned: true,
            visor: d.fog.visor(None, 1.0),
            in_build: false,
            site: None,
            hire: Vec::new(),
            obstacles: Vec::new(),
            ruined: None,
            tower: Default::default(),
            beh: None,
            quanted: false,
            hp_last: f32::NAN,
            mood: 80.0,
            mood_factor: 1.0,
            repair_claim: None,
        };
        let mut e = e;
        self.name_spawned(&e);
        roll_spawn_stats(&mut e, &mut self.rng);
        self.ents.insert(id, e);
        self.fx_start_draws(id);
        self.events.push(Event::Spawned(id));
        Some(id)
    }

    /// Notify 7 of the entity's FXAttachments (0x71c000): one synced draw
    /// for each that starts late (`DefData::fx_delays`) [O]. The delay only
    /// times the effect, which the renderer draws.
    pub(super) fn fx_start_draws(&mut self, id: Id) {
        let n = self.ents.get(&id).map_or(0, |e| e.def.fx_delays.len());
        for _ in 0..n {
            self.rng.next_raw();
        }
    }

    /// Apply one command.
    pub fn command(&mut self, c: &Command) {
        match c {
            Command::Pause(true) => self.clock.begin_pause(1),
            Command::Pause(false) => self.clock.end_pause(1),
            Command::Speed(s) => {
                // The speed counter's range (`0.2x` .. `5x`).
                let s = s.clamp(0.2, 5.0);
                self.clock.stack.clear();
                self.clock.speed = s;
            }
            Command::Recruit { guild } => {
                self.recruit(*guild);
            }
            Command::Build { seller, raw, x, y, fx, fy } => {
                if self.build(*seller, raw, V2::new(*x, *y), V2::new(*fx, *fy)).is_none() {
                    self.events.push(Event::Message(format!("cannot build {raw} there")));
                }
            }
            Command::Upgrade { building } => {
                self.upgrade(*building);
            }
            Command::Hire { guild, raw } => {
                self.order_hero(*guild, raw);
            }
            Command::Flag { kind, x, y, target, reward } => {
                if let Some(k) = m2_game::targets::flags::FlagKind::from_code(*kind as i32) {
                    self.place_flag(k, V2::new(*x, *y), *target, *reward);
                }
            }
            Command::RaiseFlag { flag, by } => {
                self.raise_flag(*flag, *by);
            }
            Command::DeleteFlag { flag } => {
                self.delete_flag(*flag);
            }
            Command::Invent { building, invention } => {
                if !self.order_research(*building, invention) {
                    self.events.push(Event::Message(format!("cannot research {invention}")));
                }
            }
            Command::Cast { kingdom, spell, x, y, target } => {
                match self.cast(*kingdom as usize, spell, V2::new(*x, *y), *target) {
                    Ok(()) => self.events.push(Event::CastAt { spell: spell.clone(), at: V2::new(*x, *y) }),
                    Err(e) => self.events.push(Event::Message(format!("cannot cast {spell}: {e:?}"))),
                }
            }
            Command::CloseMessage => {
                if self.mission.close_message() && !self.script.boxes.is_empty() {
                    self.script.boxes.remove(0);
                }
            }
            Command::SkipCinematic => self.skip_cinematic(),
            Command::CancelProduction { building, index } => {
                self.cancel_production(*building, *index as usize);
            }
            Command::UpgradeUnit { hero, upgrade } => {
                self.upgrade_unit(*hero, upgrade);
            }
            Command::TempAction { building } => {
                self.buy_temp_action(*building);
            }
            Command::FlagCost { kind, value } => {
                if let Some(k) = self.player.and_then(|k| self.kingdoms.list.get_mut(k)) {
                    if let Some(slot) = k.flag_costs.get_mut(*kind as usize) {
                        *slot = *value;
                    }
                }
            }
            Command::BotPlace { seller, raw } => {
                self.bot_place(*seller, raw);
            }
            Command::MinMoney { collect, value } => {
                if let Some(k) = self.player.and_then(|k| self.kingdoms.list.get_mut(k)) {
                    if *collect {
                        k.min_collect_money = *value;
                    } else {
                        k.min_duty_money = *value;
                    }
                    // The counter shows what it sent: no later sync.
                    k.caps_synced = true;
                }
            }
            c => self.hero_command(c),
        }
    }

    /// The HUD tax counters' first sync for the local kingdom
    /// ([`m2_game::economy::kingdom::Kingdom::sync_hud_caps`]).
    pub(crate) fn sync_hud_caps(&mut self) {
        if let Some(k) = self.player.and_then(|k| self.kingdoms.list.get_mut(k)) {
            k.sync_hud_caps();
        }
    }

    /// The hero a guild sells and its price.
    pub fn guild_hero(&self, guild: Id) -> Option<(String, f32)> {
        let g = self.ents.get(&guild)?;
        let shop = self.shops.by_entity(&g.def.name)?;
        shop.list(CommodityType::Units).iter().find_map(|c| match &c.kind {
            CommodityKind::Unit { entity, .. } => Some((entity.clone(), c.money())),
            _ => None,
        })
    }

    /// Recruit the guild's first hero: the kingdom pays the shop price now
    /// and the hero steps out of the door with the guild as home once its
    /// production time has run (see `build::order_hero`).
    pub fn recruit(&mut self, guild: Id) -> bool {
        let Some((raw, price)) = self.guild_hero(guild) else { return false };
        let ok = self.order_hero(guild, &raw);
        if !ok && self.ents.get(&guild).is_some_and(|g| self.treasury(g.kingdom) < price) {
            self.events.push(Event::Message(format!("not enough gold for {raw} ({price})")));
        }
        ok
    }

    /// Kingdom money (the HUD's treasury).
    pub fn treasury(&self, k: Option<usize>) -> f32 {
        k.and_then(|k| self.kingdoms.list.get(k)).map_or(0.0, |k| k.money())
    }

    /// Run one quant of `real_ms` (clamped as the game clamps a frame).
    pub fn quant(&mut self, real_ms: u32) {
        let adv = self.clock.frame(real_ms as f64);
        if self.clock.paused() || adv == 0 {
            return;
        }
        self.quants += 1;
        let now = self.now();
        let delta = self.clock.delta;
        let new_from = self.next_id;
        // The infrequent quant manager ticks first (event 0x3308) [R
        // probe13-27064: section 2's start opens the 5131 quant].
        self.sensor_sync();
        self.sensor_tick();
        // Blocks queued by buildings raised or destroyed and landscape
        // changes are run by each network's next path query (0x100faa90,
        // drawing from the synced randomizer; `nav::Nav::with_net`).
        if let Some(day) = self.days.quant(now, true, LONG_DAY) {
            self.new_day(day);
        }
        self.script_quant(now);
        script::run(self, now);
        let (tail, early) = self.load_tail_draws(now, delta);
        if self.script.auto_close {
            while self.mission.close_message() {}
            self.script.boxes.clear();
        }
        if !tail {
            quest::quant(self, now);
        }
        self.spawners(delta);
        self.crowds(now);
        self.production(delta);
        self.research(delta);
        self.combat_quant(now, delta);
        self.summons(now);
        self.heroes_quant(now);
        self.units(now, delta, new_from, &early);
        self.unattended_swings(now);
        self.death_animations(delta);
        self.towers();
        self.building_pieces();
        self.construction();
        self.reap(now);
        // The sensors this quant made subscribed as they started (notify 7)
        // and those it removed left, so a save between quants holds them.
        self.sensor_sync();
        self.update_fog();
        self.nav.settle();
    }

    /// The m2sensors' subscriptions brought up to date with the entities:
    /// those gone leave their section (0x48f100 from the sensor's dtor
    /// 0x52a4a0), new ones subscribe in id (spawn) order (0x48f450 on
    /// notify 7, 0x52a9b0) [O; I: made in the quant after the one that
    /// spawned them, before the manager's tick, as the game's come before
    /// its next tick].
    pub(crate) fn sensor_sync(&mut self) {
        let mut had: std::collections::BTreeSet<Id> = std::collections::BTreeSet::new();
        for s in &mut self.sensors {
            s.subs.retain(|id| self.ents.get(id).is_some_and(|e| e.def.sensor));
            had.extend(s.subs.iter().copied());
        }
        let new: Vec<Id> = self.ents.iter().filter(|(i, e)| e.def.sensor && !had.contains(i)).map(|(i, _)| *i).collect();
        for id in new {
            match self.sensors.iter_mut().find(|s| !s.subs.is_empty() && s.subs.len() < SENSOR_SECTION_MAX) {
                Some(s) => s.subs.push(id),
                None => self.sensors.push(SensorSection { subs: vec![id], started: false }),
            }
        }
    }

    /// The manager's game-time tick (0x48f190): empty sections go, and a
    /// section's first tick draws its Periodic's random start (0x48f6da)
    /// [O]. The sensors' updates draw nothing [I].
    fn sensor_tick(&mut self) {
        self.sensors.retain(|s| !s.subs.is_empty());
        let now = self.now();
        for s in &mut self.sensors {
            if !s.started {
                s.started = true;
                m2_sim::timers::random_start(now, 0.5, &mut self.rng);
            }
        }
    }

    /// The FogVisors of entities that appeared or moved explore.
    pub fn update_fog(&mut self) {
        if let Some(f) = &mut self.fog {
            f.update(&self.ents);
        }
    }

    /// VisibleByUser (Majesty2.exe 0x59ba70) of a world entity for the local
    /// player: false where its position is unexplored for the player's
    /// kingdom. True without a player or a fog of war.
    pub fn seen(&self, e: &Ent) -> bool {
        match (&self.fog, self.player) {
            (Some(f), Some(p)) => !f.fogged(p, e.pos.x, e.pos.y),
            _ => true,
        }
    }

    fn new_day(&mut self, day: i32) {
        self.events.push(Event::NewDay(day));
        let now = self.now();
        // TreasuresGenerator new day (0x724dd0 -> Pay 0x724c00): a living,
        // finished building earns `per_day` money plus its kingdom's income
        // bonus (0x724ab0); the castle's lands in its kingdom's treasury,
        // other buildings fill their own account (collected by taxers).
        let ids: Vec<Id> = self.ents.keys().copied().collect();
        for id in ids {
            let e = &self.ents[&id];
            let (Some(g), true, false) = (e.generator, e.alive, e.in_build) else { continue };
            let castle = e.has_class("castle");
            let bonus = e.kingdom.and_then(|k| self.kingdoms.list.get_mut(k)).map_or(0.0, |k| k.income_bonus(now));
            let money = m2_sim::num::st(m2_game::economy::income::income_with_bonus(g.per_day[0], bonus));
            let e = &self.ents[&id];
            if money <= 0.0 {
                continue;
            }
            if castle {
                if let Some(k) = e.kingdom.and_then(|k| self.kingdoms.list.get_mut(k)) {
                    let _ = k.add(Treasure::Money, money);
                }
            } else {
                self.ents.get_mut(&id).unwrap().gold += money;
            }
        }
        // The flags' day ticks (Flag OnEvent 0x4d08a0 on the new-day event).
        quest::flags_new_day(self);
        self.treasury_row(day);
    }

    /// The event log's low-treasury row (EventLogPanel 0x5cc510 on a new
    /// day): more than `treasure_day` days since the last, the local
    /// player's treasury at or under `min_catle_money` and a castle of its
    /// own; then one `xRnd::std` draw picks the advisor line,
    /// `#TreasuryEmplty_Adviser_ask` when bit 8 of the new state is set,
    /// else `#MoreTaxes_Adviser_ask` [O, REA kai-decomp 0x5cc510; run
    /// r60-40840 drew the first, R]. The game's draw is on `std_exref`,
    /// the stream 0x680390 draws as xRnd::std, the world's `rng_std` [O],
    /// so it is made here, where every mode (windowed, headless, network)
    /// runs it, and the panel only shows the row. Checked after the day's
    /// pay [I: where the panel's handler runs in the game's new-day
    /// dispatch].
    pub fn treasury_row(&mut self, day: i32) {
        if day <= self.treasury_row_day + LOG_TREASURE_DAYS || self.treasury(self.player) > LOG_MIN_CASTLE_MONEY {
            return;
        }
        let Some(castle) = self.ents.values().find(|e| e.alive && e.kingdom.is_some() && e.kingdom == self.player && e.has_class("castle")).map(|e| e.id) else { return };
        self.treasury_row_day = day;
        let advisor = if self.rng_std.next_raw() & 0x100 != 0 { "#TreasuryEmplty_Adviser_ask" } else { "#MoreTaxes_Adviser_ask" };
        self.events.push(Event::TreasuryLow { castle, advisor });
    }

    /// Give kingdom `k` an income bonus of `percent` for `secs` seconds
    /// (Kingdom +0x40564 / +0x40568, set by the `moneypercent` script
    /// atom 0x7250b0 and the bonus spell 0x47f400).
    #[allow(dead_code)] // for the bonus spell and the console (not wired yet)
    pub fn set_income_bonus(&mut self, k: usize, percent: f32, secs: f32) {
        let now = self.now();
        if let Some(k) = self.kingdoms.list.get_mut(k) {
            k.set_income_bonus(percent, secs, now);
        }
    }

    fn spawners(&mut self, delta: f32) {
        let ids: Vec<Id> = self.ents.iter().filter(|(_, e)| e.spawner.is_some() && e.spawner_on && e.alive).map(|(i, _)| *i).collect();
        let globals = std::mem::take(&mut self.globals);
        let locals = std::mem::take(&mut self.locals);
        let mut finder = std::mem::replace(&mut self.finder, PlaceFinder::new());
        let (mut rng, mut rng_std) = (self.rng, self.rng_std);
        let fs = self.finder_settings;
        for id in &ids {
            let Some(mut sp) = self.ents.get_mut(id).and_then(|e| e.spawner.take()) else { continue };
            {
                let mut sw = spawn::SpawnAdapter { w: self };
                let mut ctx = SpawnCtx { world: &mut sw, globals: &globals, locals: &locals, rng: &mut rng, rng_std: &mut rng_std, finder: &mut finder, finder_settings: fs, delta };
                sp.tick(*id, &mut ctx);
            }
            if let Some(e) = self.ents.get_mut(id) {
                e.spawner = Some(sp);
            }
        }
        // The place finder delivers at most one found place a quant.
        let delivery = {
            let mut sw = spawn::SpawnAdapter { w: self };
            finder.quant(&fs, &mut sw)
        };
        if let Some(d) = delivery.as_ref().filter(|d| d.callback.index == build::BOT_PLACER) {
            let (owner, raw, pos) = (d.callback.owner as Id, d.raw.clone(), d.pos);
            self.rng = rng;
            self.rng_std = rng_std;
            self.finder = finder;
            self.globals = globals;
            self.locals = locals;
            self.bot_place_found(owner, &raw, pos);
            return;
        }
        if let Some(d) = delivery {
            let owner = d.callback.owner;
            if let Some(mut sp) = self.ents.get_mut(&owner).and_then(|e| e.spawner.take()) {
                {
                    let mut sw = spawn::SpawnAdapter { w: self };
                    let mut ctx = SpawnCtx { world: &mut sw, globals: &globals, locals: &locals, rng: &mut rng, rng_std: &mut rng_std, finder: &mut finder, finder_settings: fs, delta };
                    sp.on_place_found(&d, &mut ctx);
                }
                if let Some(e) = self.ents.get_mut(&owner) {
                    e.spawner = Some(sp);
                }
            }
        }
        self.rng = rng;
        self.rng_std = rng_std;
        self.finder = finder;
        self.globals = globals;
        self.locals = locals;
    }

    fn units(&mut self, now: i64, delta: f32, new_from: Id, early: &[Id]) {
        let mut ids: Vec<Id> = self.ents.iter().filter(|(_, e)| e.unit.is_some() && e.alive).map(|(i, _)| *i).collect();
        let hits = std::mem::take(&mut self.hits);
        self.swing_stops.clear();
        // Units made during this quant first quant in the next (run L: the
        // castle's taxer, guard and peasant, spawned in the first quant,
        // take their first behaviour update in the second) [R]; those the
        // first quant ran at their place in the quant list are done, and
        // their FootMover quants with them [R walkpos13b-42268: the boss
        // ogre and the three elves made at 61 ms have mover ticks then].
        ids.retain(|id| *id < new_from || early.contains(id));
        let think: Vec<Id> = ids.iter().copied().filter(|id| !early.contains(id)).collect();
        // Guard towers' behaviours quant with them, in id (load) order [I];
        // so do the first quants of entities made since the last quant.
        // So do the creatures (`creatures_anim`), in the quant list's order.
        let towers: Vec<Id> = self.ents.iter().filter(|(i, e)| **i < new_from && e.alive && (e.quanted && tower_behaviour(&e.def).is_some() || !e.quanted && e.unit.is_none()) && !early.contains(i)).map(|(i, _)| *i).collect();
        // A corpse stays in the quant list until UnitDeath's phase 7 takes
        // it, its zones extender remaking the box on its timer as the death
        // animation moves the bones [R fight13-38644: the four dead units'
        // boxes are remade every 0.12-0.19 s from the death quant until
        // `pose_from_death` ends, then not until the grave volume].
        let corpses: Vec<Id> = self.ents.iter().filter(|(i, e)| **i < new_from && !e.alive && e.quanted && e.unit.is_some() && self.deaths.contains_key(i)).map(|(i, _)| *i).collect();
        let mut all: Vec<Id> = think.iter().chain(&towers).chain(self.creatures.keys().filter(|i| !early.contains(i))).chain(&corpses).copied().collect();
        all.sort_unstable();
        let ends = self.idle_clip_ends(&all, delta);
        let mut firsts = Vec::new();
        let mut moved = Vec::new();
        for id in all {
            if let Some(mut c) = self.creatures.remove(&id) {
                // A map creature (no entity of the port's).
                if let Some(d) = self.defs.get(&self.vfs, &c.def).and_then(|d| d.creature.clone()) {
                    let mut rng = std::mem::replace(&mut self.rng, Lcg::new(0));
                    creatures::quant(&d, &mut c, &CreatureGround(self), &mut rng, delta);
                    self.rng = rng;
                }
                self.creatures.insert(id, c);
                continue;
            }
            let Some(e) = self.ents.get(&id) else { continue };
            if !e.alive && corpses.contains(&id) {
                self.zone_quant(id, now);
                continue;
            }
            if !e.quanted {
                self.first_quant(id, now, delta, &hits);
                firsts.push(id);
            } else if e.unit.is_some() {
                // Its AnimationsFSM quants before its behaviour (the def's
                // extender order, as in `first_quant`), on the legs the last
                // quant left [R storage13b-29400: the taxer's idle pick at
                // 5114 ms comes before the spawned peasants' first quants].
                // The animation system has quanted the bones before the
                // entity's extenders; a zones extender ahead of the FSM
                // makes its box before the FSM's requests (`PoseState::pre`)
                // [R anim13-13568: 'aq' comes before 'an', and the 'bn'
                // boxes at a request are those of the poses before it].
                // Its Attacker quant starts a strike first, and the FSM
                // steps the swing: a clip that ends this quant frees the
                // Attacker only in the next [R fight13-38644: the ogre's
                // blow ends at 33203 ms, the next starts at 33268].
                ai::attacker_quant(self, id);
                self.swing_anim(id, now, delta);
                let was = match ends.get(&id) {
                    Some(old) => self.idle_after_end(id, old.clone()),
                    None => self.idle_anims(id, delta),
                };
                self.pose_animate(id, delta, was.as_ref());
                self.fsm_quanted.insert(id);
                self.zone_quant(id, now);
                ai::walk_timer(self, id);
                self.unit_think(id, now, &hits);
                self.anim_subset(id);
                // The game quants each entity whole, its behaviour and then
                // its FootMover (0x4ebb90), whose handle update (0x4bd150)
                // runs a requested FindPath: a repath's draws come right
                // after the unit's own behaviour draws [R walkpos13b-42268:
                // the taxer's escape draws between its 0x4b68c5/0x4b63fe
                // pair and the guard's].
                self.repath_if_due(id);
                // Then its FootMover's step (0x4ebb90), before the next
                // entity's behaviour: what a later unit's behaviour does
                // (going into a building, 0x716a60 from UseBuildingTask
                // Process 0x522e40 [O]) is not yet seen by this unit's
                // avoidance [R anim13-13568: the 6875 ms peasant still
                // avoids the woman reaching the door, whose 'tk' stop
                // comes after his 'mv'; the counters order each unit's
                // behaviour draws right before its mover's].
                self.move_unit(id, delta);
                moved.push(id);
            } else {
                self.tower_think(id, now);
            }
        }
        // The units that had their first quant this quant, or were made
        // early in it, move after the rest.
        for &id in &ids {
            if !moved.contains(&id) {
                self.move_unit(id, delta);
            }
        }
        // The legs' idle requests, after the legs moved.
        for &id in &think {
            if !firsts.contains(&id) {
                self.idle_request(id);
            }
        }
    }

    /// One unit's FootMover quant (0x4ebb90): its step and avoidance.
    fn move_unit(&mut self, id: Id, delta: f32) {
        let Some(e) = self.ents.get(&id) else { return };
        if e.inside.is_some() || !e.alive {
            return;
        }
        if e.unit.as_ref().is_some_and(|u| u.flight.is_some()) {
            self.fly(id, delta);
            return;
        }
        let (pos, fwd, net) = (e.pos, e.fwd, e.def.path_net);
        self.repath_if_due(id);
        let normal = self.normal(pos);
        let (p, f, moving, radius, offset) = {
            let nav = &self.nav;
            let u = self.ents.get_mut(&id).and_then(|e| e.unit.as_mut()).unwrap();
            let can = self.anim_runs.get(&id).map(|r| self.poses.get(&id).is_some_and(|st| pose::can_move(r, st)));
            let (p, f) = u.motion.step(pos, fwd, delta, normal, can, |q| nav.blocked_in(net, q));
            if u.motion.requested {
                if let Some(r) = self.anim_runs.get_mut(&id) {
                    r.move_req = true;
                }
            }
            let moving = u.motion.moving;
            if moving != u.anim_moving {
                u.anim_moving = moving;
                u.anim_ms = 0;
            } else {
                u.anim_ms = u.anim_ms.wrapping_add((delta * 1000.0) as u32);
            }
            (p, f, moving, u.motion.radius, u.motion.offset)
        };
        let z = self.heightmap.ground(p.x, p.y).max(self.water - 0.6);
        let e = self.ents.get_mut(&id).unwrap();
        e.pos = p;
        e.fwd = f;
        e.z = z;
        if moving {
            self.avoid(id, radius, pos, p, offset, delta);
        }
    }

    /// The FindPath a blocked step requested (repathRequest +0x81).
    fn repath_if_due(&mut self, id: Id) {
        let Some(e) = self.ents.get(&id) else { return };
        if e.inside.is_some() || !e.unit.as_ref().and_then(|u| u.motion.cur.as_ref()).is_some_and(|m| m.repath_due) {
            return;
        }
        let (pos, fwd, net) = (e.pos, e.fwd, e.def.path_net);
        let World { nav, ents, rng, cost_grid, nav_profile, .. } = self;
        let mut pass = nav::Passage { grid: cost_grid, tabs: nav::Passage::tables(nav_profile), rng, net };
        if let Some(u) = ents.get_mut(&id).and_then(|e| e.unit.as_mut()) {
            u.motion.repath(nav, pos, fwd, &mut pass);
        }
    }

    /// A guard tower's Behaviour quant (OnNotify 9). Its tasks are the
    /// `towers` stand-in's, so the task port sees none [I].
    pub(crate) fn tower_think(&mut self, id: Id, now: i64) {
        let Some(e) = self.ents.get_mut(&id) else { return };
        let Some(mut b) = e.beh.take().or_else(|| tower_behaviour(&e.def).map(Behaviour::new)) else { return };
        let set = self.behaviour_set;
        let speed = self.clock.speed_target();
        {
            let mut env = ai::UnitEnv { w: self, id };
            let mut cx = Ctx { now, speed, set: &set, motivator: None, modifiers: None, env: &mut env };
            b.on_quant(&mut cx);
        }
        if let Some(e) = self.ents.get_mut(&id) {
            e.beh = Some(b);
        }
    }

    /// One unit's behaviour, motivator and reflexes for this quant (the
    /// Behaviour extender's place in the unit's quant).
    fn unit_think(&mut self, id: Id, now: i64, hits: &[(Id, Id, f32)]) {
        let set = self.behaviour_set;
        let speed = self.clock.speed_target();
        // A homeless unit's castle stay is over (0x513fa0): it goes.
        if ai::retire_due(self, id) {
            ai::retire(self, id);
            return;
        }
        let Some(u) = self.ents.get_mut(&id).and_then(|e| e.unit.as_mut()) else { return };
        // Thrown: the Knockback extender holds the behaviour (0x70a9c0
        // -> 0x4b4dc0) until the flight ends [I: nothing is decided in
        // the air].
        if u.disabled || u.flight.is_some() {
            return;
        }
        let mut b = u.behaviour.take();
        let mut mot = u.motivator.take();
        let mods = u.modifiers.take();
        if let Some(m) = mot.as_mut() {
            m.check();
        }
        if let Some(b) = b.as_mut() {
            // What the unit's sensor and the safety field would report.
            let sense = self.sensor_due(id, now);
            // The sensor's enemy list scored by the unit's target manager
            // (AttackEntity Evaluate 0x50ceb0, allure order 5.1), not the
            // nearest enemy.
            let enemy = if sense { ability::attack_target(self, id, false) } else { None };
            // SafetyReflex reads the field (0x4ee060), on its update event.
            let safe = self.is_safe(id);
            let field_event = self.safety_updated;
            let fights = matches!(
                self.ents[&id].unit.as_ref().and_then(|u| u.class),
                Some(TaskClass::Hero | TaskClass::HeroMonster | TaskClass::SecurityGuardMonster)
            );
            // Guards look only through PatrolTask's zone (ai.rs, Patrol) [O][R].
            let busy = self.ents[&id].unit.as_ref().and_then(|u| u.task.as_ref()).is_some_and(|t| t.fight.is_some() || t.kind == m2_game::behaviour::ids::TaskKind::AttackEntity);
            // A sleeper does not look around: it wakes only when hit
            // (HeroMonster React 0x4e56b0 from notify 0x47). single_03's
            // ogres sleep next to the castle among guards and wake only
            // on their hits (record_ogre.js, town-single_03-39156) [R].
            let sleeping = self.ents[&id].unit.as_ref().and_then(|u| u.task.as_ref()).is_some_and(|t| t.kind == m2_game::behaviour::ids::TaskKind::Sleep);
            // Event 0x6ad121 (mana lowered) for the mana reflex.
            let mana_ev = self.ents.get_mut(&id).is_some_and(|e| std::mem::take(&mut e.fighter.mana_dropped));
            {
                let mut env = ai::UnitEnv { w: self, id };
                let mut cx = Ctx { now, speed, set: &set, motivator: mot.as_mut(), modifiers: mods.as_ref(), env: &mut env };
                let gate = |b: &Behaviour, cx: &Ctx<ai::UnitEnv>| ReflexGate {
                    game_mode: true,
                    in_safety_mode: b.is_safety_mode,
                    alive: cx.env.alive(),
                    in_building: cx.env.in_building(),
                    no_party: b.party_id() == -1,
                };
                for &(t, a, dmg) in hits {
                    if t == id {
                        let pct = dmg / cx.env.health().1.max(1.0) * 100.0;
                        b.on_hit(Some(ai::eid(a)), pct, &mut cx);
                        // Event 0x6ad122 for the owner: HealthReflex.
                        let (c, m) = cx.env.health();
                        let q = Reflex { hp: c as f64 / m.max(1.0) as f64 * 100.0, safe };
                        if mods.as_ref().is_some_and(|mm| mm.on_health_event(true, &q, gate(b, &cx))) {
                            b.enter_safety(&mut cx);
                        }
                    }
                }
                let mut entered = false;
                if field_event {
                    // Event 0x6ad096 (the safety field was updated): SafetyReflex.
                    let (c, m) = cx.env.health();
                    let q = Reflex { hp: c as f64 / m.max(1.0) as f64 * 100.0, safe };
                    if mods.as_ref().is_some_and(|mm| mm.on_safety_event(&q, gate(b, &cx))) {
                        b.enter_safety(&mut cx);
                        entered = true;
                    }
                }
                if sense && !entered {
                    if let (true, false, Some(e), false) = (fights, busy || sleeping, enemy, b.current_strategy == m2_game::behaviour::ids::Strategy::Golem) {
                        // An enemy in sight starts a fight [I]. In the game
                        // notify 0x4a has one sender, Death's hit handler
                        // 0x43a420 (it tells an OrderFlag's protectors),
                        // not the sensor [O]; so a unit on an order (golem)
                        // fights only through its task (zone checks, hit
                        // reactions): single_01's ogre walks past the
                        // player's mill (record_ogre.js) [R].
                        b.on_react(Some(ai::eid(e)), &mut cx);
                    }
                }
                if mana_ev {
                    b.on_mana_event(&mut cx);
                }
                b.on_quant(&mut cx);
            }
        }
        if let Some(u) = self.ents.get_mut(&id).and_then(|e| e.unit.as_mut()) {
            u.behaviour = b;
            u.motivator = mot;
            u.modifiers = mods;
        }
    }

    /// The idle states of AnimationsFSM for a def with a looped `{random}`
    /// `idle_default` (§5.6): a unit that stands (alive, outside, not
    /// walking, not swinging, not thrown, not repairing) blends in through
    /// `pose_to_idle_default`, then enters `idle_default`, whose StartAnim
    /// (0x4c8930) picks a clip with one synced draw (0x4c87b0); at the
    /// clip's end (`eStateAnimator::Quant` 0x1001f190: the frame before
    /// advancing past the last) the looped state starts again in the same
    /// quant and picks again; START runs the clip's first quant at once
    /// [O]. When the unit moves on, the state is left. Which actions
    /// leave idle, and that a new unit enters through the blend, are the
    /// port's reading of the FSM's requests [I].
    /// The legs' 'idle' request reaching the AnimationsFSM after the mover's
    /// quant (FootAnimFoot 0x420540): a standing unit with no idle state
    /// starts the pose blend, which its next FSM quant advances [R
    /// storage13b-29400: the taxer, standing since its escape, picks its
    /// clip at 5114 ms, first in its own entity's quant].
    fn idle_request(&mut self, id: Id) {
        let Some(e) = self.ents.get_mut(&id) else { return };
        let Some(u) = e.unit.as_ref() else { return };
        if e.def.idle.is_none() || u.idle.is_some() || u.fsm_new {
            return;
        }
        let repairing = u.task.as_ref().is_some_and(|t| t.kind == m2_game::behaviour::ids::TaskKind::RepairBuilding);
        if idle_standing(e, u, repairing) {
            e.unit.as_mut().unwrap().idle = Some(IdleAnim { pose: Some(0.0), clip: None, frame: 0.0 });
        }
    }

    /// The idle clips that ran past their last frame end in the animation
    /// system's pass, ahead of every entity's quant: the animator's quant
    /// (scene 0x1001f190) stops a clip past its last frame (ANM_STOP), and
    /// the FSM's random idle state starts its next clip with its pick
    /// (StartAnim 0x4c87b0, one synced draw) right then [O]. The pick is the
    /// quant's first draw [R fight13-38644: the taxer's idle_rand_03 at
    /// 14615 ms and idle_rand_02 at 21272 ms come before the first elf's
    /// behaviour draws; the pick that ends a pose_to_idle blend, at 5290 ms,
    /// stays at the taxer's place]. Returns the states the clips ended
    /// from, by unit. [I: the pass runs in id order, at the start of the
    /// units' quant.]
    fn idle_clip_ends(&mut self, ids: &[Id], delta: f32) -> std::collections::HashMap<Id, IdleAnim> {
        let mut out = std::collections::HashMap::new();
        for &id in ids {
            let Some(e) = self.ents.get(&id) else { continue };
            let (Some(anims), Some(u)) = (self.idle_set(id), e.unit.as_ref()) else { continue };
            let Some(st) = u.idle.clone() else { continue };
            if !e.quanted || u.fsm_new || st.pose.is_some() {
                continue;
            }
            let Some(c) = st.clip.and_then(|i| anims.clips.get(i as usize)) else { continue };
            if !(st.frame < 0.0 || st.frame > c.last as f32) {
                continue;
            }
            let repairing = u.task.as_ref().is_some_and(|t| t.kind == m2_game::behaviour::ids::TaskKind::RepairBuilding);
            if !idle_standing(e, u, repairing) {
                continue;
            }
            let anims = anims.clone();
            let mut new = st.clone();
            new.clip = anims.pick(&mut self.rng).map(|i| i as u8);
            new.frame = 0.0;
            if let Some(c) = new.clip.and_then(|i| anims.clips.get(i as usize)) {
                new.frame = m2_sim::num::st(c.fps as f64 * delta as f64 * c.speed as f64);
            }
            if let Some(u) = self.ents.get_mut(&id).and_then(|e| e.unit.as_mut()) {
                u.idle = Some(new);
            }
            out.insert(id, st);
        }
        out
    }

    /// A unit's idle quant after its clip ended in the animation pass: the
    /// new clip is not stepped again; the unit leaving its idle (a walk
    /// its behaviour started) drops it as [`Self::idle_anims`] does.
    fn idle_after_end(&mut self, id: Id, was: IdleAnim) -> Option<IdleAnim> {
        let e = self.ents.get(&id)?;
        let u = e.unit.as_ref()?;
        let repairing = u.task.as_ref().is_some_and(|t| t.kind == m2_game::behaviour::ids::TaskKind::RepairBuilding);
        let standing = idle_standing(e, u, repairing);
        let u = self.ents.get_mut(&id).and_then(|e| e.unit.as_mut())?;
        u.fsm_new = false;
        if !standing {
            u.idle = None;
        }
        Some(was)
    }

    /// Returns the idle state the quant began with.
    pub(crate) fn idle_anims(&mut self, id: Id, delta: f32) -> Option<IdleAnim> {
        let Some(e) = self.ents.get(&id) else { return None };
        // The legs' idle request at an idle start takes the subset's
        // family: through the path's `{pose}` states when the family the
        // unit is in was disabled (`pose::idle_path`), else at once. A unit
        // already idling stays in its state, enabled or not: SwitchSubset
        // changes no state (scene 0x100846e0) and nothing asks again [O].
        let standing = e.unit.as_ref().is_some_and(|u| idle_standing(e, u, u.task.as_ref().is_some_and(|t| t.kind == m2_game::behaviour::ids::TaskKind::RepairBuilding)));
        let idling = e.unit.as_ref().is_some_and(|u| u.idle.is_some());
        if standing && !idling {
            let m = e.def.pose.clone();
            if let (Some(r), Some(m)) = (self.anim_runs.get_mut(&id).filter(|r| r.fam != r.subset && r.transit.is_none()), m) {
                let st = self.poses.entry(id).or_default();
                if !pose::idle_path(&m, st, r) {
                    r.fam = r.subset;
                }
            }
        }
        let Some(e) = self.ents.get(&id) else { return None };
        let Some(anims) = self.idle_set(id) else { return None };
        let Some(u) = e.unit.as_ref() else { return None };
        let was = u.idle.clone();
        let repairing = u.task.as_ref().is_some_and(|t| t.kind == m2_game::behaviour::ids::TaskKind::RepairBuilding);
        // The legs' 'idle' request comes 300 ms after a walk ends
        // (FootAnimFoot 0x420320/0x420540) [O]; the FSM blends in from then
        // [R walkpos13b-42268: the taxer, at its escape point at 4455 ms,
        // picks its idle clip at 5072 ms, not 300 ms earlier].
        // An idle path the attack's end asked for plays first.
        let standing = idle_standing(e, u, repairing) && !self.anim_runs.get(&id).is_some_and(|r| r.transit.as_ref().is_some_and(|t| t.idle));
        let fresh = u.fsm_new;
        let u = self.ents.get_mut(&id).and_then(|e| e.unit.as_mut()).unwrap();
        u.fsm_new = false;
        if !standing {
            u.idle = None;
            return was;
        }
        let mut st = u.idle.clone().unwrap_or(IdleAnim { pose: Some(-1.0), clip: None, frame: 0.0 });
        let step = |c: &m2_game::combat::IdleClip, frame: f32| m2_sim::num::st(frame as f64 + c.fps as f64 * delta as f64 * c.speed as f64);
        let mut start = false;
        if fresh {
            st.pose = Some(anims.pose);
        }
        match st.pose {
            // The blend's START (the time starts at 0 and its first quant
            // comes with the next tick).
            Some(t) if t < 0.0 => st.pose = Some(0.0),
            Some(t) => {
                let t = m2_sim::num::st(t as f64 + delta as f64);
                if t >= anims.pose {
                    st.pose = None;
                    start = true;
                } else {
                    st.pose = Some(t);
                }
            }
            None => {
                if let Some(c) = st.clip.and_then(|i| anims.clips.get(i as usize)) {
                    if st.frame < 0.0 || st.frame > c.last as f32 {
                        start = true;
                    } else {
                        st.frame = step(c, st.frame);
                    }
                }
            }
        }
        if start {
            st.clip = anims.pick(&mut self.rng).map(|i| i as u8);
            st.frame = 0.0;
            if let Some(c) = st.clip.and_then(|i| anims.clips.get(i as usize)) {
                st.frame = step(c, 0.0);
            }
        }
        if let Some(u) = self.ents.get_mut(&id).and_then(|e| e.unit.as_mut()) {
            u.idle = Some(st);
        }
        was
    }

    /// Unit avoidance after a step (m2-sim `avoid`, Majesty2.exe 0x41f760):
    /// the movers within 2 m push the unit's path offset aside, and standing
    /// ones it walks into step out of the way.
    /// A unit's area box (areas.rs): its model's bind-pose boundary points
    /// through its place and facing [I: the game's follow the animation].
    fn unit_area(&self, o: &Ent) -> [f32; 4] {
        let f = o.fwd;
        let m = m2_world::Matrix34 { rows: [[f.x, f.y, 0.0], [-f.y, f.x, 0.0], [0.0, 0.0, 1.0]], pos: [o.pos.x, o.pos.y, o.z] };
        match self.poses.get(&o.id).and_then(|p| p.local) {
            Some(b) => areas::bounds(&[[b[0], b[1], b[2]], [b[3], b[4], b[5]]], &m),
            None => areas::bounds(&o.def.boundary.borrow(), &m),
        }
    }

    /// One quant of the unit's eZones timer (0x10097d70): when it fires and
    /// the bones changed, the box is made again [O].
    fn zone_quant(&mut self, id: Id, now: i64) {
        let Some(st) = self.poses.get_mut(&id) else { return };
        let pre = st.pre.take();
        if st.zone.deadline == 0 || !st.zone.poll(now, ZONE_PERIOD, &mut self.rng) || !st.dirty {
            return;
        }
        // A corpse's bones are the death animation's (`death_animations`,
        // the animation pass ahead of the entity), boxed as they stand.
        let Some(m) = self.ents.get(&id).filter(|e| e.alive).and_then(|e| e.def.pose.clone().filter(|_| e.def.zones_first)) else {
            self.zone_rebuild(id);
            return;
        };
        let grave = self.grave_volume(id);
        if let (Some(pre), Some(st)) = (pre, self.poses.get_mut(&id)) {
            st.local = Some(m.local_box_with(&pre, grave));
            st.zoned = Some(pre.clone());
            // The FSM's change of this quant shows at the next fire.
            st.dirty = st.pose.as_ref() != Some(&pre);
        }
    }

    fn zone_rebuild(&mut self, id: Id) {
        let Some(m) = self.ents.get(&id).and_then(|e| e.def.pose.clone()) else { return };
        let grave = self.grave_volume(id);
        let Some(st) = self.poses.get_mut(&id) else { return };
        let pose = st.pose.clone().unwrap_or_else(|| m.bind());
        st.local = Some(m.local_box_with(&pose, grave));
        st.zoned = Some(pose);
        st.dirty = false;
    }

    /// The unit carries the grave's volume from the tombstone's spawn
    /// (0x552d10 from 0x553730, UnitDeath phase 6) to its end: taking the
    /// tombstone away (0x552ef0, 0x552d10 with CL 0) only changes the
    /// volume's selection bits and keeps it [O, Majesty2.exe assembly
    /// 0x552efa `XOR CL,CL`], so a unit raised from its grave keeps it in
    /// its box.
    fn grave_volume(&self, id: Id) -> bool {
        self.graves.contains(&id)
    }

    /// The dead units' death animations ([`pose::animate_death`]), in id
    /// order, a unit killed this quant starting its own [I: after every
    /// unit's quant; the requests make no draws].
    /// The dead units' AnimationsFSM quants. The death request (UnitDeath's
    /// phase 0, notify 0x36) waits for the FSM's next quant, at the
    /// entity's place in the quant list: a unit killed before its entity's
    /// quant starts its death in that quant, one killed after it (or
    /// between quants) in the next [R av2e-30656: of 7 undead_skeletons
    /// killed in fights 4 start `death` in the death quant and 3 in the
    /// next; heroes killed between quants start `pose_to_death_2` in the
    /// next quant; with that start all 11 phase-0 ends replay to the game's
    /// quant].
    fn death_animations(&mut self, delta: f32) {
        let late = std::mem::take(&mut self.late_deaths);
        self.fsm_quanted.clear();
        let ids: Vec<Id> = self.ents.values().filter(|e| !e.alive && !late.contains(&e.id) && e.unit.as_ref().is_some_and(|u| u.died.is_some()) && e.def.pose.as_ref().is_some_and(|m| m.death.is_some())).map(|e| e.id).collect();
        self.death_poses.retain(|id, _| self.ents.contains_key(id));
        self.anim_runs.retain(|id, _| self.ents.get(id).is_some_and(|e| e.alive));
        for id in ids {
            let Some(m) = self.ents.get(&id).and_then(|e| e.def.pose.clone()) else { continue };
            let was = self.death_poses.get(&id).cloned();
            let st = self.poses.entry(id).or_default();
            if let Some(next) = pose::animate_death(&m, st, was.clone(), delta) {
                // `pose_from_death` starts with FINAL_DEATH (notify 0x37):
                // UnitDeath phase 2.
                let fin = matches!(next, pose::DeathAnim::From { .. }) && !matches!(was, Some(pose::DeathAnim::From { .. }));
                self.death_poses.insert(id, next);
                if fin {
                    let now = self.now();
                    self.final_death(id, now);
                }
            }
        }
    }

    /// The idle state of the family the unit plays (`Def::idle_sets`).
    fn idle_set(&self, id: Id) -> Option<m2_game::combat::IdleAnims> {
        let e = self.ents.get(&id)?;
        match self.anim_runs.get(&id) {
            Some(r) if !e.def.idle_sets.is_empty() => e.def.idle_sets.get(r.fam as usize).cloned().flatten(),
            _ => e.def.idle.clone(),
        }
    }

    /// One quant of the unit's animation ([`pose::transit`], then
    /// [`pose::animate`] in the family it plays).
    fn pose_animate(&mut self, id: Id, delta: f32, was: Option<&IdleAnim>) {
        let Some(e) = self.ents.get(&id) else { return };
        let Some(m) = e.def.pose.clone() else { return };
        let idles = self.idle_set(id);
        let mut idle = e.unit.as_ref().and_then(|u| u.idle.clone());
        // The attack state (`pose::swing_pose`): a swing the Attacker
        // started, or the state it left that no request ended yet.
        let swing = e.fighter.swing.as_ref().and_then(|s| s.fsm.map(|f| (f, Self::swing_tag(e, s.action))));
        let held = e.fighter.in_attack.is_some() && e.unit.as_ref().is_some_and(|u| !u.motion.moving);
        if swing.is_some() && !self.anim_runs.contains_key(&id) {
            if let Some(ws) = m.fsm.as_ref().and_then(|g| g.work_subset) {
                self.anim_runs.insert(id, pose::AnimRun { subset: ws, fam: ws, ..Default::default() });
            }
        }
        let st = self.poses.entry(id).or_default();
        let fam = match self.anim_runs.get_mut(&id) {
            Some(run) => {
                match &swing {
                    Some((f, tag)) => {
                        if pose::swing_pose(&m, st, run, tag, Some(*f), delta) {
                            return;
                        }
                    }
                    None if run.blow.is_some() => {
                        if held && pose::swing_pose(&m, st, run, "", None, delta) {
                            return;
                        }
                        pose::leave_attack(&m, st, run);
                    }
                    None => {}
                }
                let walking = match (&idle, &idles) {
                    (Some(i), Some(_)) => i.pose.is_some_and(|t| t <= 0.0) && st.moving.is_some(),
                    _ => true,
                };
                let idle_path = run.transit.as_ref().is_some_and(|t| t.idle);
                if pose::transit(&m, st, run, walking, delta) {
                    return;
                }
                if idle_path && run.transit.is_none() && st.moving.is_none() {
                    // The path's last `{pose}` state reached its time: the
                    // family's idle blend starts in the same quant.
                    let i = IdleAnim { pose: Some(delta), clip: None, frame: 0.0 };
                    if let Some(u) = self.ents.get_mut(&id).and_then(|e| e.unit.as_mut()) {
                        u.idle = Some(i.clone());
                    }
                    idle = Some(i);
                }
                let st = self.poses.get_mut(&id).unwrap();
                let fam = m.family(self.anim_runs[&id].fam);
                pose::animate(&m, st, idle.as_ref(), was, idles.as_ref(), delta, &fam);
                return;
            }
            None => m.family(m.fsm.as_ref().and_then(|g| g.work_subset).unwrap_or(0)),
        };
        pose::animate(&m, st, idle.as_ref(), was, idles.as_ref(), delta, &fam);
    }

    /// A swing's clip picked (`pose::blow_start`).
    pub(super) fn blow_start(&mut self, id: Id, clip: &str, rate: f32) {
        let Some(e) = self.ents.get(&id) else { return };
        let Some(m) = e.def.pose.clone() else { return };
        let tag = e.fighter.swing.as_ref().map_or_else(|| "attack".to_owned(), |s| Self::swing_tag(e, s.action));
        let Some(ws) = m.fsm.as_ref().and_then(|g| g.work_subset) else { return };
        let run = self.anim_runs.entry(id).or_insert(pose::AnimRun { subset: ws, fam: ws, ..Default::default() });
        pose::blow_start(&m, self.poses.entry(id).or_default(), run, clip, rate, &tag);
    }

    /// The behaviour's mode switches that reach the AnimationsFSM as notify
    /// 0x39 (Behaviour 0x4b3d00, 0x4b3e30, 0x4b6290, 0x4b3410) [O]: the
    /// attack mode while the unit fights (AttackEntityTask's start 0x50c600
    /// and stop 0x50c730, here its task's fight), "fight"; its end,
    /// "default" (the everyday tag); fear (safety mode), "panic", and its
    /// end "default" unless it fights. [I: the task's fight stands for the
    /// AttackEntityTask's life.]
    fn anim_subset(&mut self, id: Id) {
        let Some(e) = self.ents.get(&id) else { return };
        let (Some(g), Some(u)) = (e.def.pose.as_ref().and_then(|m| m.fsm.clone()), e.unit.as_ref()) else { return };
        let Some(ws) = g.work_subset else { return };
        let attack = e.alive && u.task.as_ref().is_some_and(|t| t.fight.is_some() || t.kind == m2_game::behaviour::ids::TaskKind::AttackEntity);
        let fear = e.alive && u.behaviour.as_ref().is_some_and(|b| b.is_safety_mode);
        let run = self.anim_runs.get(&id).cloned().unwrap_or(pose::AnimRun { subset: ws, fam: ws, ..Default::default() });
        // An AttackEntityTask stopped and started again in one quant (its
        // OnFinish 0x50c730 → 0x4b3e30: "default" and the legs' idle
        // request; its OnStart 0x50c600 → 0x4b3d00: "fight") [O], here the
        // fight's target changing under the attack state [I]: the unit
        // leaves its attack state for the fight family's idle blend,
        // `pose_to_idle_fight`, shown from the next quant [R fight13-38644:
        // the guard 0x460452b8 at 119744 ms, `pose_to_ag_idle` 0.25 at
        // 119806 at that quant's time; the guard 0x4dc05c08 at 156305 ms,
        // `ag_idle` after it, so the path ends in "fight"'s idle state].
        let target = u.task.as_ref().and_then(|t| t.fight.as_ref()).map(|f| f.target);
        if attack && run.attack && run.blow.is_some() && e.fighter.in_attack.is_some_and(|t| Some(t) != target) && !u.motion.moving {
            let m = e.def.pose.clone();
            let mut r = run.clone();
            if let Some(m) = m {
                pose::leave_attack(&m, self.poses.entry(id).or_default(), &mut r);
            }
            self.anim_runs.insert(id, r);
            if let Some(e) = self.ents.get_mut(&id) {
                e.fighter.in_attack = None;
                if let Some(u) = e.unit.as_mut() {
                    u.idle = Some(IdleAnim { pose: Some(0.0), clip: None, frame: 0.0 });
                }
            }
            return;
        }
        if run.attack == attack && run.fear == fear {
            return;
        }
        let mut r = run;
        let mut ended = None;
        if r.attack != attack {
            r.attack = attack;
            if !attack {
                ended = Some(r.subset);
            }
            r.subset = if attack { g.subset("fight") } else { Some(ws) }.unwrap_or(r.subset);
        }
        if r.fear != fear {
            r.fear = fear;
            if fear {
                r.subset = g.subset("panic").unwrap_or(r.subset);
            } else if !r.attack {
                r.subset = ws;
            }
        }
        // The attack mode's end asks the legs' FSM for 'idle' at once
        // (0x4b3e30 → 0x5315f0) [O]: a unit in its attack state leaves it.
        if let (Some(fight), Some(m)) = (ended, e.def.pose.clone()) {
            if r.blow.is_some() && e.alive {
                let st = self.poses.entry(id).or_default();
                pose::attack_end_idle(&m, st, &mut r, "attack", fight);
                if let Some(e) = self.ents.get_mut(&id) {
                    e.fighter.in_attack = None;
                }
            }
        }
        self.anim_runs.insert(id, r);
    }

    /// The main storage's leaf boxes: the map's static areas and the units'
    /// (alive and outside buildings [I]).
    /// A map entity's area as it stands: a creature's moves as it hops.
    fn static_area(&self, a: &areas::StaticArea) -> [f32; 4] {
        match self.creatures.get(&(a.id as Id)) {
            Some(c) => self.defs.peek(&c.def).map_or(a.b, |d| areas::bounds(&d.boundary.borrow(), &creatures::of12(&c.m))),
            None => a.b,
        }
    }

    fn storage_leaves(&self) -> m2_sim::storage::Leaves {
        let mut l = m2_sim::storage::Leaves::new(self.clip_world);
        // Map entities kept as world entities (buildings) are taken from
        // the world below; a piece leaves with its building.
        for a in &self.static_areas {
            // A building's obb2 areas stay while it lives; its volumes'
            // area is taken from the world below.
            if a.obb && a.ent {
                if self.ents.get(&(a.id as Id)).is_some_and(|e| e.alive) {
                    l.add(a.b);
                }
                continue;
            }
            if self.ents.contains_key(&(a.id as Id)) {
                continue;
            }
            if a.owner.is_some_and(|o| !self.ents.get(&(o as Id)).is_some_and(|e| e.alive)) {
                continue;
            }
            l.add(self.static_area(a));
        }
        let map_box: HashMap<i64, [f32; 4]> = self.static_areas.iter().filter(|a| !a.obb).map(|a| (a.id, a.b)).collect();
        for o in self.ents.values().filter(|o| o.alive && o.unit.is_none() && o.def.has_zones) {
            let b = map_box.get(&(o.id as i64)).copied().unwrap_or_else(|| areas::bounds(&o.def.boundary.borrow(), &Self::placed_matrix(o)));
            l.add(b);
        }
        for (_, b) in self.placed_obb_areas() {
            l.add(b);
        }
        // A unit inside a building keeps its area where it went in, and its
        // box follows its idle pose: entering (0x716a60 -> 0x4215e0) does
        // not remove it [O], and in anim13-13568 the peasant woman who went
        // into the castle at 2.0 s keeps her area, rebuilt as she idles, to
        // the recording's end at 39.9 s ('su', no 'gone') [R].
        // A corpse keeps its area to the end: only `DeleteAreas` (scene
        // 0x10098000, with the entity) takes it, and each box rebuild
        // updates it (`UpdateArea`) [O].
        for o in self.ents.values().filter(|o| o.unit.is_some() && (o.alive || self.deaths.contains_key(&o.id))) {
            l.add(self.unit_area(o));
        }
        l
    }

    /// The world matrix of an entity placed during play (no map matrix).
    fn placed_matrix(o: &Ent) -> m2_world::Matrix34 {
        let f = o.fwd;
        m2_world::Matrix34 { rows: [[f.x, f.y, 0.0], [-f.y, f.x, 0.0], [0.0, 0.0, 1.0]], pos: [o.pos.x, o.pos.y, o.z] }
    }

    /// The obb2 zone areas (category 0, [`areas::obb_box`]) of the living
    /// entities put down during play, which the map's static areas do not
    /// hold. The entity's spawn puts them in the scene storage
    /// (`eZones::Spawn` scene 0x100981c0 -> `UpdateAreas` -> `UpdateArea`
    /// 0x10096af0 -> `eArea::Insert` for each enabled zone), so a building
    /// has them from the start of its construction; nothing in
    /// Majesty2.exe enables or disables areas (it imports neither
    /// `EnableAreas` nor `ActivateAreas`; scene.dll's own tag calls are
    /// the land's, 0x100b1e00 / 0x100b2610), and they leave with the
    /// entity (`DeleteAreas` 0x10098000) [O, REA decompiles]. [I] An
    /// upgrade keeps the zones of the def's model.
    fn placed_obb_areas(&self) -> Vec<(Id, [f32; 4])> {
        let mapped: std::collections::HashSet<i64> = self.static_areas.iter().map(|a| a.id).collect();
        let mut out = Vec::new();
        for o in self.ents.values().filter(|o| o.alive && o.unit.is_none() && !o.def.zone_obbs.is_empty() && !mapped.contains(&(o.id as i64))) {
            let m = Self::placed_matrix(o);
            for z in &o.def.zone_obbs {
                out.push((o.id, areas::obb_box(z, &m)));
            }
        }
        out
    }

    fn avoid(&mut self, id: Id, radius: f32, old: V2, new: V2, offset: V2, delta: f32) {
        let leaves = self.storage_leaves();
        let near: Vec<(Id, Neighbour)> = self
            .ents
            .values()
            .filter(|o| o.id != id && o.alive && o.inside.is_none())
            // Entering a building (0x716a60, called by UseBuildingTask
            // Process 0x522e40 at the walk's end when the movement fades)
            // clears the mover extender's +0x20 through 0x4215e0, and
            // 0x41f760 skips neighbours with it clear until leaving
            // (0x716c90, then 0x4215a0) sets it again [O] [R walkpos13b-42268:
            // the peasant at the door is in no neighbour list from 2042].
            .filter(|o| !self.fades.contains_key(&o.id))
            // The query (radius 2) returns every area of each storage leaf
            // whose box meets its square (m2_sim::storage) [O; R
            // avareas13-47088, storage13-22816].
            .filter(|o| o.unit.is_some() && leaves.returns((new.x, new.y), 2.0, self.unit_area(o)))
            .filter_map(|o| o.unit.as_ref().map(|u| (o.id, Neighbour { pos: o.pos, radius: u.motion.radius, moving: u.motion.is_moving() })))
            .collect();
        let ns: Vec<Neighbour> = near.iter().map(|n| n.1).collect();
        let r = m2_sim::avoid::avoid(radius, old, new, offset, &ns, delta, |q| !self.walkable(q));
        if let Some(u) = self.ents.get_mut(&id).and_then(|e| e.unit.as_mut()) {
            u.motion.offset = r.offset;
        }
        for (i, p) in r.pushed {
            let z = self.heightmap.ground(p.x, p.y).max(self.water - 0.6);
            if let Some(o) = self.ents.get_mut(&near[i].0) {
                o.pos = p;
                o.z = z;
            }
        }
    }

    /// The unit's sensor and the safety field report every half second,
    /// staggered by id.
    fn sensor_due(&self, id: Id, now: i64) -> bool {
        let period = 500;
        let phase = (id as i64 * 37) % period;
        let prev = now - (self.clock.delta * 1000.0) as i64;
        (now - phase).div_euclid(period) != (prev - phase).div_euclid(period)
    }

    /// The death prize 0x43a220 [O, gameplay.md 7.4.5]: nothing for a
    /// guard tower or without a recipient (0x5975e0: living heroes at war
    /// with the dead, outside buildings, within `m2Radius_PresentPrize`);
    /// else the dead loses `(100 - pct)%` of its gold (pct 20 for a unit
    /// with a `grave_name`, else 0; 0x4e30b0, 0x597000 / 0x5970f0) and
    /// each recipient gets `f32(total / n)` (0x597280). The rest stays on
    /// the corpse, where a rogue's Theft finds it. [R quest-tp-27504: 54
    /// game Theft picks, all on corpses; the port had given the killer the
    /// whole purse and offered none.]
    pub(crate) fn death_prize(&mut self, id: Id) {
        use m2_game::economy::rewards as rw;
        let Some(e) = self.ents.get(&id) else { return };
        let building = e.kind == Kind::Building;
        if building && e.has_class("tower_guard") {
            return;
        }
        let recipients = quest::present_heroes(self, id, 1);
        if recipients.is_empty() {
            return;
        }
        let pct = rw::percent_kept_on_death(building, e.def.grave_name, self.target_set.percent_treasures_for_die);
        // 0x597000: each card, tax then personal (0x5970f0 for a building).
        let (total, d) = m2_game::targets::flags::gold_taken(self.purse(id), pct);
        self.debit_purse(id, d);
        if !(total > 0.0) {
            return;
        }
        let share = m2_sim::num::st(total as f64 / recipients.len() as f64);
        for h in recipients {
            self.give_money(h, share);
        }
    }

    /// `Unit::GiveMoney` 0x718280 [O]: both cards → each gets
    /// `f32(amount * 0.5)`, tax card first; one card → it gets all; none →
    /// nothing (false). Buildings take it into their account.
    pub fn give_money(&mut self, id: Id, amount: f32) -> bool {
        let Some(e) = self.ents.get_mut(&id) else { return false };
        let add = |v: &mut f32, a: f32| *v = m2_sim::num::st(*v as f64 + a as f64);
        if e.kind == Kind::Building {
            add(&mut e.gold, amount);
            return true;
        }
        match (e.def.has_tax_card, e.def.has_personal_card) {
            (true, true) => {
                let half = m2_sim::num::st(amount as f64 * 0.5);
                add(&mut e.tax_gold, half);
                add(&mut e.gold, half);
            }
            (true, false) => add(&mut e.tax_gold, amount),
            (false, true) => add(&mut e.gold, amount),
            (false, false) => return false,
        }
        true
    }

    /// The money containers the death takes (0x597000 / 0x5970f0) and the
    /// steal (0x4d2fd0) read, in their order: a unit's tax card then its
    /// personal card (absent cards `None`); a building's accounts (one sum
    /// in the port).
    pub(crate) fn purse(&self, id: Id) -> [Option<f32>; 2] {
        let Some(e) = self.ents.get(&id) else { return [None, None] };
        if e.kind == Kind::Building {
            return [Some(e.gold), None];
        }
        if !e.def.has_tax_card && !e.def.has_personal_card {
            // [I] a unit without cards keeps whatever the port gave it.
            return [None, Some(e.gold)];
        }
        [e.def.has_tax_card.then_some(e.tax_gold), e.def.has_personal_card.then_some(e.gold)]
    }

    /// Adds `d` (the negative takes of [`World::purse`]'s order) to the
    /// containers.
    pub(crate) fn debit_purse(&mut self, id: Id, d: [f32; 2]) {
        let building = self.ents.get(&id).is_some_and(|e| e.kind == Kind::Building);
        let Some(e) = self.ents.get_mut(&id) else { return };
        if building {
            e.gold = m2_sim::num::st(e.gold as f64 + d[0] as f64);
        } else {
            e.tax_gold = m2_sim::num::st(e.tax_gold as f64 + d[0] as f64);
            e.gold = m2_sim::num::st(e.gold as f64 + d[1] as f64);
        }
    }

    /// `xEntity::Delete(e, 0)` (scene.dll 0x1005d260) [O]: the entity is
    /// marked deleting (+0xb4 bit 15), event 0x32e7 and notify 0xc go out,
    /// and it leaves the scene; no health change, so no death task, corpse,
    /// ruin, death prize or kill (the script atoms Delete entity 0x6d66c0 /
    /// 0x6d64a0 call it) [O]. What the port's notify-0xc listeners do: the
    /// party slot, loot or casting registration and guild list (as a death,
    /// `heroes_death`), the flags' hero lists, the building it is in; a
    /// building's obstacles leave the path network, its occupants come out
    /// and its owner's SpellBook is pruned (0x542db0, notify 0xc) [I: the
    /// order of these listeners is not read].
    pub fn delete_entity(&mut self, id: Id) {
        let Some(e) = self.ents.get(&id) else { return };
        let building = e.kind == Kind::Building;
        let kingdom = e.kingdom;
        if e.alive {
            self.heroes_death(id);
        }
        ai::leave(self, id);
        quest::remove_hero(self, id);
        if building {
            let obs = self.ents.get_mut(&id).map(|e| std::mem::take(&mut e.obstacles)).unwrap_or_default();
            self.nav.remove(&obs);
            let inside: Vec<Id> = self.ents.values().filter(|u| u.inside == Some(id)).map(|u| u.id).collect();
            for u in inside {
                ai::leave(self, u);
            }
        }
        self.ents.remove(&id);
        self.fades.remove(&id);
        self.poses.remove(&id);
        self.death_poses.remove(&id);
        self.graves.remove(&id);
        if building {
            if let Some(k) = kingdom {
                self.prune_spell_book(k);
            }
        }
        self.events.push(Event::Died(id));
    }

    /// Kill an entity (health reached 0).
    pub fn kill(&mut self, id: Id, killer: Option<Id>) {
        let now = self.now();
        if !self.ents.get(&id).is_some_and(|e| e.alive) {
            return;
        }
        if self.fsm_quanted.contains(&id) {
            self.late_deaths.insert(id);
        }
        // Death notifies 0x4d / 0x50: a running CollectLoot or casting
        // ends, the hero leaves its party's slots.
        self.heroes_death(id);
        ai::repair_death(self, id);
        // UnitDeath notify (slot 12, 0x553dc0) clears the emotion.
        self.set_emotion(id, None);
        // TradepostsObserver (0x670430): a marker goes back at a dead trade
        // post (only trade posts; see world::markers).
        self.put_back_marker(id);
        let Some(e) = self.ents.get_mut(&id) else { return };
        e.alive = false;
        e.hp = 0.0;
        if let Some(u) = e.unit.as_mut() {
            u.died = Some(now);
            u.task = None;
            u.motion.cur = None;
            u.anim_ms = 0;
        }
        let building = e.kind == Kind::Building;
        self.death_start(id, now);
        let Some(e) = self.ents.get_mut(&id) else { return };
        if building {
            e.ruined = Some(now);
        }

        let obs = std::mem::take(&mut e.obstacles);
        self.events.push(Event::Died(id));
        self.events.push(Event::Killed { victim: id, killer });
        // Building death notify 0xc (0x542db0) sets the Building's +0x4c
        // and raises 0x6ad10c: the owner's SpellBook is pruned (0x654d10
        // -> 0x4dd5f0) [O].
        if building {
            if let Some(k) = self.ents.get(&id).and_then(|e| e.kingdom) {
                self.prune_spell_book(k);
            }
        }
        // Prize 0x43a220 (after the inventory drop): an attack flag with
        // entries pays instead (0x5984e0, `flag_target_died`), else the
        // death prize below.
        let flagged = self.flags.iter().any(|f| f.target == Some(id) && f.kind == m2_game::targets::flags::FlagKind::Attack);
        self.flag_target_died(id);
        for f in &mut self.flags {
            f.heroes.retain(|&h| h != id);
        }
        if !flagged {
            self.death_prize(id);
        }
        if building {
            // Destroyed (BuildingDeath vt 0x8988d0, handler 0x547eb0): its
            // obstacle zones are switched off and taken out of the path
            // network at once (UpdatePnet -> RemoveObstacle); the ruin is
            // deleted after RUIN_MS.
            self.nav.remove(&obs);
            // The units inside come out.
            let inside: Vec<Id> = self.ents.values().filter(|u| u.inside == Some(id)).map(|u| u.id).collect();
            for u in inside {
                ai::leave(self, u);
            }
        }
    }

    fn reap(&mut self, now: i64) {
        let mut gone = self.death_quant(now);
        gone.extend(self.ents.iter().filter(|(_, e)| e.unit.is_none() && e.ruined.is_some_and(|t| now - t > BUILDING_GONE_MS)).map(|(i, _)| *i));
        for id in gone {
            // UnitDeath phase 7: a dead hero goes to its kingdom's list of
            // the dead (the graveyard), other corpses are deleted.
            self.fades.remove(&id);
            if !self.bury(id) {
                self.ents.remove(&id);
            }
        }
        // A corpse keeps its bones and box until phase 7: the death
        // animation blends from them and its zones extender boxes them.
        let (ents, deaths) = (&self.ents, &self.deaths);
        self.poses.retain(|id, _| ents.get(id).is_some_and(|e| e.alive || deaths.contains_key(id)));
        self.graves.retain(|id| ents.contains_key(id));
    }

    /// Hash of everything the tick owns, for the lockstep desync check.
    pub fn hash(&self) -> u64 {
        let mut h = m2_net::hash::StateHasher::new();
        h.u32(self.clock.time_ms);
        h.u32(self.rng.state);
        h.u32(self.task_rng.state);
        for k in &self.kingdoms.list {
            h.u32(k.money().to_bits());
        }
        for c in self.fog.iter().flat_map(|f| f.counts()) {
            h.u32(c);
        }
        for f in &self.flags {
            h.u32(f.id);
            h.u32(f.reward.to_bits());
            h.u32(f.days as u32);
            h.u32(f.heroes.len() as u32);
        }
        for (id, e) in &self.ents {
            h.u32(*id);
            h.u32(e.pos.x.to_bits());
            h.u32(e.pos.y.to_bits());
            h.u32(e.fwd.x.to_bits());
            h.u32(e.hp.to_bits());
            h.u32(e.gold.to_bits());
            h.u32(e.tax_gold.to_bits());
            h.u8(e.alive as u8);
            h.u32(e.fighter.mana.to_bits());
        }
        for (k, l) in &self.inventions {
            h.u32(*k as u32);
            h.u32(l.len() as u32);
        }
        for (b, l) in &self.lab_inventions {
            h.u32(*b);
            h.u32(l.len() as u32);
        }
        for (b, q) in &self.magic.labs {
            h.u32(*b);
            for r in q {
                h.u32(r.progress.to_bits());
            }
        }
        for c in &self.magic.cooldowns {
            for r in &c.spells {
                h.u32(r.1.to_bits() as u32);
            }
            h.u32(c.special.0.to_bits() as u32);
        }
        for (id, until) in &self.magic.summons {
            h.u32(*id);
            h.u32(*until as u32);
        }
        self.heroes.hash(&mut h);
        if let Some(mp) = &self.mp {
            for (s, k) in &mp.places {
                h.u8(*s);
                h.u32(*k as u32);
            }
            for s in &mp.gone {
                h.u8(*s);
            }
            for k in 0..self.kingdoms.list.len() {
                h.u32(self.flags_of(k) as u32);
            }
        }
        if let Some(net) = &self.nav.net {
            h.u32(net.obstacles.len() as u32);
            h.u32(net.obstacle_free.len() as u32);
            h.u32(net.nodes.len() as u32);
            h.u32(net.pending.len() as u32);
        }
        h.finish()
    }
}

/// What a reflex reads: health percent and the safety field's verdict.
struct Reflex {
    hp: f64,
    safe: bool,
}

impl ReflexQuery for Reflex {
    fn health_percent(&self) -> f64 {
        self.hp
    }
    fn is_safe(&self) -> bool {
        self.safe
    }
}

/// A unit's behaviour, motivator, reflexes and mover from its def.
/// A hero's random stat block, rolled when it is created (RPGModule notify 7
/// -> 0x66d5a0 -> 0x66c840: four synced draws, `m2_sim::combat::roll_random_stats`;
/// [R] 57 recorded rolls). The game then sends notify 0x35, so Health and Mana
/// take the new maxima keeping their ratio (SetMax 0x56d5b0; a new unit is full).
/// Only heroes roll (the class test 0x572060 [I: tag 0xacb734 read as "hero"; R:
/// every recorded roll was a hero_* unit]). Where the four draws fall among the
/// other draws of a hire is [I].
fn roll_spawn_stats(e: &mut Ent, rng: &mut Lcg) {
    if !e.def.hero {
        return;
    }
    let Some(r) = e.fighter.rpg.as_mut() else { return };
    r.rnd.stat = m2_sim::combat::roll_random_stats(r.base.stat, rng);
    let mut hp = m2_sim::combat::Health { value: e.hp, min: 0.0, max: e.max_hp, locked: false };
    hp.set_max(r.max_health());
    e.hp = hp.value;
    e.max_hp = hp.max;
    if e.fighter.has_mana {
        let m = r.max_mana();
        let ratio = if e.fighter.max_mana > 0.0 { m2_sim::num::st(e.fighter.mana as f64 / e.fighter.max_mana as f64) } else { 1.0 };
        e.fighter.max_mana = m;
        e.fighter.mana = m2_sim::num::st(ratio as f64 * m as f64);
    }
}

fn new_unit(d: &DefData, _home: Option<Id>) -> Unit {
    let b = d.behaviour.as_ref();
    let foot = d.mover.map_or_else(FootMover::default, |m| FootMover::new(m.speed, m.angle_speed, m.step_length, true));
    let class = b.and_then(|b| b.behaviour.as_ref()).and_then(|bd| TaskClass::from_component(bd.class.component()));
    Unit {
        behaviour: b.and_then(|b| b.behaviour.as_ref()).map(Behaviour::new),
        motivator: b.and_then(|b| b.motivator.as_ref()).map(Motivator::from_def),
        modifiers: b.and_then(|b| b.modifiers.as_ref()).map(ModifierExtender::from_def),
        class,
        task: None,
        pending: None,
        disabled: false,
        guard_point: ai::guard_point(),
        motion: Motion::new(foot),
        ai_task: String::new(),
        ai_zone: None,
        chosen: None,
        explore_tries: 0,
        died: None,
        anim_ms: 0,
        idle: None,
        fsm_new: true,
        anim_moving: false,
        emotions: d.emotions.then(emotion::Emotions::default),
        flight: None,
    }
}

/// `m2_net::Simulation`: a lockstep frame is the commands of every player
/// for one tick, applied in slot order, then one quant of [`TICK_MS`].
impl m2_net::lockstep::Simulation for World {
    fn run_tick(&mut self, frame: &m2_net::lockstep::Frame) {
        if self.mp.is_some() {
            self.mp_frame(frame);
            self.quant(TICK_MS);
            return;
        }
        for (_, inputs) in &frame.inputs {
            for b in inputs {
                if let Some(c) = Command::decode(b) {
                    self.command(&c);
                }
            }
        }
        self.quant(TICK_MS);
    }
    fn state_hash(&self) -> u64 {
        self.hash()
    }
}

/// The first quant's draws of the map's quanted entities, made after its
/// script run [R flatplay13-45840, loadsteps13k-31476: 13_giant_ogre's
/// first quant]: one `eTrigger::Quant` timer start (scene 0x100d4da5,
/// 0.25 s) per mission trigger but those the editor commented out
/// (`{## name}`: 13 of 13_giant_ogre's 14) [I: a `{disabled}` one], one Periodic start (0x48f6da) [I: whose],
/// then the quant list in order, each entity's extenders in turn: a
/// `creatures_anim` draws its idle time (0x52e0b0 state 4 -> 0x52de70) and
/// a `zones` its 0.15 s `eZones::Quant` timer (scene 0x10097d88, through
/// 0x1001330a). The quant list is the order the entities became quanted
/// (`eEntity::UpdateQuantUsage` 0x10003db0 sends 0x32e8 [O]): the map's
/// entities as they load, each building's linked pieces right after it in
/// its `structure`'s place order, then the units the triggers spawned
/// (1,047 zone starts in the recording's order, all matched).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LoadTail {
    /// Mission triggers.
    pub triggers: u32,
    /// Per quanted map entity in quant order (its id, then bit 0 an
    /// idle-time draw, bit 1 a zone timer start, bit 2 a guard tower's
    /// behaviour after them).
    pub entities: Vec<(Id, u8)>,
    /// The def of each map entity with a `creatures_anim` (the port keeps
    /// no entity for them; [`creatures`]).
    pub creatures: BTreeMap<Id, (String, [f32; 12])>,
    /// Entities from this id on were spawned after the load.
    pub units_from: Id,
}

fn yes() -> bool {
    true
}

/// A guard tower's behaviour def (the only building Behaviour the port
/// quants, `World::tower_think`).
pub fn tower_behaviour(d: &DefData) -> Option<&m2_game::behaviour::data::BehaviourDef> {
    d.behaviour.as_ref()?.behaviour.as_ref().filter(|b| b.class == m2_game::behaviour::data::BehaviourClass::GuardTower)
}

impl LoadTail {
    pub const ANIM: u8 = 1;
    pub const ZONES: u8 = 2;
    pub const TOWER: u8 = 4;

    fn flags(ld: &defs::LoadDraws) -> u8 {
        (ld.creatures_anim as u8 * Self::ANIM) | ((ld.zones && ld.quanted) as u8 * Self::ZONES)
    }

    fn entry(e: &m2_world::Entity, so: &(bool, Option<std::rc::Rc<DefData>>, defs::LoadDraws), defs: &Defs) -> (Id, u8) {
        let tower = defs.peek(&e.def).is_some_and(|d| tower_behaviour(&d).is_some());
        (e.id.unwrap_or(0) as Id, Self::flags(&so.2) | tower as u8 * Self::TOWER)
    }

    /// The quant list of the map's entities (see the type).
    fn entities(all: &m2_world::Instances, spawn_order: &[(bool, Option<std::rc::Rc<DefData>>, defs::LoadDraws)], defs: &Defs, vfs: &Vfs) -> Vec<(Id, u8)> {
        let index: HashMap<i64, usize> = all.entities.iter().enumerate().filter_map(|(i, e)| Some((e.id?, i))).collect();
        let mut pieces: HashMap<i64, Vec<(&str, usize)>> = HashMap::new();
        for l in &all.links {
            if let Some(&i) = index.get(&l.child) {
                pieces.entry(l.parent).or_default().push((l.bone.as_str(), i));
            }
        }
        let mut out = Vec::new();
        for (i, e) in all.entities.iter().enumerate() {
            if e.id.is_some_and(|id| all.links.iter().any(|l| l.child == id)) {
                continue;
            }
            out.push(Self::entry(e, &spawn_order[i], defs));
            if let Some(ps) = e.id.and_then(|id| pieces.get(&id)) {
                let bones = defs.structure_bones(vfs, &e.def);
                let mut ps = ps.clone();
                ps.sort_by_key(|(b, _)| bones.iter().position(|x| x.eq_ignore_ascii_case(b)).unwrap_or(usize::MAX));
                out.extend(ps.iter().map(|&(_, j)| Self::entry(&all.entities[j], &spawn_order[j], defs)));
            }
        }
        out.retain(|&(_, f)| f != 0);
        out
    }
}

/// The land and the world's clipper as a hopping creature meets them.
struct CreatureGround<'a>(&'a World);

impl creatures::Ground for CreatureGround<'_> {
    fn altitude(&self, x: f32, y: f32) -> f32 {
        self.0.heightmap.ground(x, y)
    }

    fn ends_hop(&self, p: [f32; 3], hydrophobia: bool) -> bool {
        let r = self.0.clip_world;
        p[0] < r[0] || p[1] < r[1] || p[0] > r[2] || p[1] > r[3] || hydrophobia && p[2] < self.0.water
    }
}

impl World {
    /// The first quant's draws left after the triggers (see [`LoadTail`]);
    /// the units the triggers spawned quant whole at their place in the
    /// list, their extenders in their def's order (zones, AnimationsFSM,
    /// Behaviour: hero_elf's zones, clip pick 0x4c87b8, behaviour; boss_ogre's
    /// pick, zones, behaviour) [R run L]. The one Periodic first poll
    /// between the trigger starts and the list (0x48f6da) is taken to be
    /// the safety field's (`quest::quant`, the port's only other Periodic
    /// at a first quant) [I]. Returns whether it ran, and the units done.
    fn load_tail_draws(&mut self, now: i64, delta: f32) -> (bool, Vec<Id>) {
        let t = std::mem::take(&mut self.load_tail);
        if t.triggers == 0 && t.entities.is_empty() {
            return (false, Vec::new());
        }
        for _ in 0..t.triggers {
            self.rng.next_raw();
        }
        quest::quant(self, now);
        let mut done = Vec::new();
        for (id, f) in t.entities {
            // A creature's extender quant from state 4 (its idle time).
            let creature = t.creatures.get(&id).and_then(|n| self.defs.get(&self.vfs, &n.0)).and_then(|d| d.creature.clone()).filter(|_| f & LoadTail::ANIM != 0);
            if let Some(d) = &creature {
                let (name, m) = &t.creatures[&id];
                let mut c = creatures::Creature::new(name, *m);
                let mut rng = std::mem::replace(&mut self.rng, Lcg::new(0));
                creatures::quant(d, &mut c, &CreatureGround(self), &mut rng, delta);
                self.rng = rng;
                self.creatures.insert(id, c);
                done.push(id);
            }
            for _ in 0..(f & !LoadTail::TOWER & if creature.is_some() { !LoadTail::ANIM } else { !0 }).count_ones() {
                self.rng.next_raw();
            }
            // tower_magic: its zones, then its behaviour, then its pieces [R].
            if f & LoadTail::TOWER != 0 {
                self.tower_think(id, now);
                done.push(id);
            }
        }
        let vfs = self.vfs.clone();
        let hits = self.hits.clone();
        let _ = vfs;
        let spawned: Vec<Id> = self.ents.range(t.units_from..).filter(|(_, e)| e.unit.is_some() && !e.quanted).map(|(i, _)| *i).collect();
        for id in spawned {
            self.first_quant(id, now, delta, &hits);
            done.push(id);
        }
        (true, done)
    }

    /// An entity's first quant at its place in the list: its extenders in
    /// its def's order, each as it starts (a `creatures_anim` idle time,
    /// the zone timer's start, the first idle clip, the behaviour's first
    /// update) [R run L, q15-13-33936].
    fn first_quant(&mut self, id: Id, now: i64, delta: f32, hits: &[(Id, Id, f32)]) {
        let Some(e) = self.ents.get_mut(&id) else { return };
        e.quanted = true;
        let name = e.def.name.clone();
        let unit = e.unit.is_some();
        let vfs = self.vfs.clone();
        let f = LoadTail::flags(&self.defs.load_draws(&vfs, &name));
        if f & LoadTail::ANIM != 0 {
            self.rng.next_raw();
        }
        for slot in self.defs.quant_slots(&vfs, &name) {
            match slot {
                // The timer's start draws its random phase and fires: the
                // first box (0x10097d70) [O].
                defs::QuantSlot::Zones if f & LoadTail::ZONES != 0 && unit => {
                    let st = self.poses.entry(id).or_default();
                    st.zone.poll(now, ZONE_PERIOD, &mut self.rng);
                    st.dirty = true;
                    self.zone_rebuild(id);
                }
                defs::QuantSlot::Zones if f & LoadTail::ZONES != 0 => {
                    self.rng.next_raw();
                }
                defs::QuantSlot::Zones => {}
                defs::QuantSlot::Anims if unit => {
                    let was = self.idle_anims(id, delta);
                    self.pose_animate(id, delta, was.as_ref());
                    self.fsm_quanted.insert(id);
                }
                defs::QuantSlot::Behaviour if unit => self.unit_think(id, now, hits),
                defs::QuantSlot::Behaviour if tower_behaviour(&self.ents[&id].def).is_some() => self.tower_think(id, now),
                _ => {}
            }
        }
    }
}
