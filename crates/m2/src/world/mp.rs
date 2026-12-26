//! Multiplayer in the world: which lockstep slot commands which kingdom,
//! the players gone, and the rules the original applies only in a
//! multiplayer game (docs/net.md "Playing from the game").
//!
//! * The places of a map are its kingdoms with `humanplayer 1`, in the
//!   order of the `.mi`'s `kingdoms` block: place N of MULT_FRACTION_NEW is
//!   the Nth human kingdom, at most four (0x5edb90 `fraction%i_visible`,
//!   "%i players only available in multiplayer game!" with 4) [O]. A place
//!   nobody took stays in the game without a player: it "won't develop and
//!   offer any resistance" (`#uiBotMissionStart`, asked by 0x5f0540 when
//!   fewer players than places start) [O].
//! * A command runs as the kingdom of the slot that gave it, and only on
//!   that kingdom's own buildings and flags [I: the original sends user
//!   actions of the local player only].
//! * Pause and game speed are not player commands in a multiplayer game:
//!   the pause button is hidden (0x627f40 sets `BUT_pause_big` visible to
//!   !Multiplayer::Initialized) and the pause hot keys do nothing (0x5cb380,
//!   0x5cb3c0, 0x5cb440 test !Initialized) [O].
//! * A kingdom holds at most `flag_limit` flags at once (0x6560e0: in a
//!   multiplayer game a flag can be placed only while the kingdom's count
//!   +0x40554 is below its limit +0x40558, set from the game option
//!   0x9b40e0 at load 0x6545b0; shipped default 20, `COUNTER_flag_count` of
//!   MULT_FRACTION_NEW) [O; REA read_bytes ev_29cb95e8...].
//! * A player who leaves or drops is removed at the same tick everywhere
//!   (`Frame::left`); the kingdom stays, idle, as an empty place [I].

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::{Command, Id, World};

/// `DAT_009b40e0`, the multiplayer flag limit's default [O].
pub const DEFAULT_FLAG_LIMIT: u32 = 20;
/// `DAT_009b40e4`, the multiplayer start gold (10000.0) [O; same read].
pub const START_GOLD: f32 = 10000.0;
/// Places of a multiplayer map (MULT_FRACTION_NEW has four rows) [O].
pub const MAX_PLACES: usize = 4;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct MpState {
    /// Lockstep slot -> the kingdom (index in `kingdoms.list`) it commands.
    pub places: BTreeMap<u8, usize>,
    /// Slots gone from the game (left or dropped).
    pub gone: BTreeSet<u8>,
    /// Flags a kingdom may hold at once.
    pub flag_limit: u32,
}

impl World {
    /// The map's places: its human kingdoms in `kingdoms` order, at most
    /// [`MAX_PLACES`].
    pub fn places(&self) -> Vec<usize> {
        self.kingdoms.list.iter().enumerate().filter(|(_, k)| k.human).map(|(i, _)| i).take(MAX_PLACES).collect()
    }

    /// Make this a multiplayer game: `places` maps slots to place numbers
    /// (0-based, see [`World::places`]); `local` is this machine's slot,
    /// whose kingdom becomes [`World::player`] (what the screen shows).
    pub fn start_mp(&mut self, places: &BTreeMap<u8, u8>, local: Option<u8>, flag_limit: u32) {
        let all = self.places();
        let map: BTreeMap<u8, usize> = places.iter().filter_map(|(s, p)| all.get(*p as usize).map(|k| (*s, *k))).collect();
        self.mp = Some(MpState { places: map, gone: BTreeSet::new(), flag_limit });
        self.script.multiplayer = true;
        self.set_local_slot(local);
    }

    /// The kingdom shown on this machine: the one of slot `local` (None:
    /// a spectator sees the first place).
    pub fn set_local_slot(&mut self, local: Option<u8>) {
        let Some(mp) = &self.mp else { return };
        self.player = local.and_then(|s| mp.places.get(&s).copied()).or_else(|| self.places().first().copied());
    }

    /// The kingdom a mission script means by `player` (and its default
    /// kingdom): the local player in single play; in a multiplayer game
    /// the kingdom named `player`, the same on every machine.
    pub fn script_player(&self) -> Option<usize> {
        if self.mp.is_some() {
            self.kingdoms.find("player").or_else(|| self.places().first().copied())
        } else {
            self.player
        }
    }

    /// Flags kingdom `k` holds now.
    pub fn flags_of(&self, k: usize) -> usize {
        self.flags.iter().filter(|f| f.kingdom == k).count()
    }

    /// May kingdom `k` place another flag (0x6560e0)?
    pub fn flag_room(&self, k: usize) -> bool {
        match &self.mp {
            Some(mp) => (self.flags_of(k) as u32) < mp.flag_limit,
            None => true,
        }
    }

    /// Run a multiplayer frame's commands: each as the kingdom of the slot
    /// that gave it.
    pub(super) fn mp_frame(&mut self, frame: &m2_net::lockstep::Frame) {
        let Some(mp) = &mut self.mp else { return };
        for (slot, _) in &frame.left {
            mp.gone.insert(*slot);
        }
        for (slot, _) in &frame.left {
            if let Some(k) = self.mp.as_ref().and_then(|m| m.places.get(slot)).copied() {
                self.events.push(super::Event::PlayerLeft { slot: *slot, kingdom: k });
            }
        }
        for (slot, inputs) in &frame.inputs {
            let Some(k) = self.mp.as_ref().filter(|m| !m.gone.contains(slot)).and_then(|m| m.places.get(slot)).copied() else { continue };
            for b in inputs {
                if let Some(c) = Command::decode(b) {
                    self.command_as(k, &c);
                }
            }
        }
    }

    /// Apply `c` as kingdom `k`: commands on another kingdom's buildings or
    /// flags, pause and speed are dropped.
    pub fn command_as(&mut self, k: usize, c: &Command) {
        let owns = |w: &World, id: &Id| w.ents.get(id).is_some_and(|e| e.kingdom == Some(k));
        let ok = match c {
            Command::Pause(_) | Command::Speed(_) | Command::CloseMessage | Command::SkipCinematic => false,
            Command::Recruit { guild } | Command::Hire { guild, .. } => owns(self, guild),
            Command::Build { seller, .. } => owns(self, seller),
            Command::Upgrade { building } | Command::Invent { building, .. } => owns(self, building),
            Command::Flag { .. } => self.flag_room(k),
            Command::RaiseFlag { flag, .. } | Command::DeleteFlag { flag } => self.flags.iter().any(|f| f.id == *flag && f.kingdom == k),
            Command::Cast { kingdom, .. } | Command::DisbandParty { kingdom, .. } => *kingdom as usize == k,
            Command::Resurrect { graveyard, kingdom, .. } => owns(self, graveyard) && *kingdom as usize == k,
            Command::GatherParty { tavern }
            | Command::AddPartyMember { tavern, .. }
            | Command::RemovePartyMember { tavern, .. }
            | Command::ClearParty { tavern }
            | Command::RandomFillParty { tavern }
            | Command::ApproveParty { tavern, .. } => owns(self, tavern),
            Command::SummonLord { hall, .. } => owns(self, hall),
            Command::CancelProduction { building, .. } => owns(self, building),
            Command::UpgradeUnit { hero, .. } => owns(self, hero),
            Command::TempAction { building } => owns(self, building),
            Command::FlagCost { .. } | Command::MinMoney { .. } => true,
            Command::BotPlace { seller, .. } => owns(self, seller),
        };
        if !ok {
            return;
        }
        let local = std::mem::replace(&mut self.player, Some(k));
        let from = self.events.len();
        self.command(c);
        self.player = local;
        // "Cannot build there" and the like are for the player who asked.
        if local != Some(k) {
            let mut i = from;
            while i < self.events.len() {
                if matches!(self.events[i], super::Event::Message(_)) {
                    self.events.remove(i);
                } else {
                    i += 1;
                }
            }
        }
    }
}
