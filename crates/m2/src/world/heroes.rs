//! Hero systems of the buildings and the map: loot chests (CollectLootTask,
//! LootPickup and its randomizer), the graveyard (GraveManager and
//! resurrection), tavern parties (PartsBuilder, CastingTask, Party) and
//! the Hall of Lords (lords carried between campaign levels).
//!
//! Majesty2.exe, traced with REA (docs/gameplay.md §4.3.5 and §6.20; the
//! evidence ids are listed there):
//!
//! * **Loot.** Entities with a `LootPickup` extender (chests: class `loot`)
//!   join the LootObserver's list when they appear (event 0x32df when the
//!   entity has class `loot`, 0x572520) and leave it when opened (0x6ad188).
//!   CollectLootTask's candidates (0x529880, functor 0x52a170) are the list
//!   entries without class `loot_locked` (0x572540), 2-D distance below the
//!   hero's sensor radius and not fogged; the task's OnStart (0x5295e0)
//!   gives the chest `loot_locked` and OnStop (0x529630) takes it away.
//!   Process 0x528ca0: pursue the chest; within the pickup distance (the
//!   rpg h2h distance plus the radii, 0x4f7de0) open it (0x725f70: `loot`
//!   class removed, the `open` animation, the chest vanishes `wanishtime`
//!   7.5 s later, fading for 1 s by the quant delta, 0x725e30) and voice
//!   `collect_loot`; 1.0 s later pick it up (0x726250 → the strategy,
//!   always RandomizerLootPickUpStrategy: the ctor 0x725e90 installs it and
//!   `.mi` chests name it again). The randomizer 0x414dc0 makes one synced
//!   draw `r = (s >> 8) % 100`, walks the armour (10), weapon (10), elixir
//!   (30), potion (43) and artefact (7) shares (m2RandomChest*Possibility),
//!   and when the chosen item cannot be given the hero gets
//!   `(s >> 8) % m2ChestRandomGold + 1` gold (a second draw).
//! * **Dead heroes.** UnitDeath phase 7 hands every dead hero to its
//!   kingdom's KingdomDeadUnits list (at most 32; others are deleted).
//!   Resurrect 0x5a5e40: the hero is in its own kingdom's list, the price
//!   `f32(((level - 1) * k2 + 1) * k1 * hire)` (0x5a5380,
//!   m2ResurrectCostCoefficient_1/_2) is affordable to the payer; phase 0,
//!   pay, health `max * 0.8`; GraveExtender 0x5a7650 then moves it to the
//!   graveyard's door bone.
//! * **Parties.** GatherParty (0x5b5dc0 → 0x4f62c0) starts the tavern's
//!   casting (one casting tavern per kingdom, free). Heroes outside a party
//!   evaluate CastingTask (0x50f4b0: own taverns that are casting, allure
//!   50) and register with the builder on OnStart (0x4f6de0); OnEnd
//!   (0x4f6040) takes them out. The player fills up to 4 rank slots
//!   (0x4f6710; RandomFill shuffles the registered heroes within
//!   m2PartyGatherRadius with synced draws, 0x5b6fe0) and approves
//!   (0x5b4300: pay m2PartyGatherCost from the treasury, then 0x4f70a0:
//!   party id = ++counter, the lowest rank leads, members get the party id
//!   and rank and lock safety mode, followers protect the leader with
//!   ProtectEntity(10, 12)). Every 0.8 s (m2Party_UpdatePeriod, the first
//!   poll draws once) followers 15 m or more from the leader speed up by
//!   1.5 and those within 10 m slow back. A reaction is relayed to the
//!   other members (notify 0x5b / 0x5c). A dead member leaves its slot; an
//!   empty party is disbanded.
//! * **Lords.** See `m2_game::lords`. The Hall of Lords summons an
//!   available lord of the campaign at its door at once (0x5c0400) for
//!   `f32(((level - 1) * k2 + 1) * k1 * hire)`, at most 3 lords present.
//!
//! [I] marks what the port simplifies: the facing test before a pickup,
//! the fog test of the loot candidates, the casting wait's enemy checks.

use std::collections::BTreeMap;

use m2_game::behaviour::ids::TaskKind;
use m2_game::economy::trading::{CommodityKind, CommodityType};
use m2_game::economy::treasure::{Keeper, Kind as Treasure};
use m2_game::items::Item;
use m2_game::lords::{level_price, LordRecord, LordRoster, MAX_PRESENT};
use m2_game::tasks::framework::Status;
use m2_game::tasks::movement::{WalkParams, WalkTask};
use m2_sim::loco::V2;
use m2_sim::num::st;
use serde::{Deserialize, Serialize};

use super::ai::{self, Body, Task};
use super::nav::dist;
use super::orders::{self, Order};
use super::{Ent, Event, Id, Kind, World};

/// Dead heroes a kingdom keeps (KingdomDeadUnits, 32 links).
pub const MAX_GRAVES: usize = 32;
/// Rank slots of a party (PartyData +0x18..+0x98).
pub const SLOTS: usize = 4;

/// The console settings these systems read (shipped values).
#[derive(Debug, Clone)]
pub struct Consts {
    pub chest_gold: i32,
    pub chest_armour: i32,
    pub chest_weapon: i32,
    pub chest_elixir: i32,
    pub chest_potion: i32,
    pub chest_armour_1: i32,
    pub chest_armour_2: i32,
    pub chest_weapon_1: i32,
    pub chest_weapon_2: i32,
    pub resurrect_k1: f32,
    pub resurrect_k2: f32,
    pub lord_k1: f32,
    pub lord_k2: f32,
    pub party_cost: f32,
    pub party_radius: f32,
    pub party_period: f32,
    pub party_accelerate: f32,
    pub party_tranquillity: f32,
    pub present_prize: f32,
    /// `set/caravans.set` (0x4e87e0).
    pub caravans: Vec<m2_game::behaviour::data::CaravanIncome>,
}

impl Default for Consts {
    /// `m2gameconst.con` as shipped.
    fn default() -> Self {
        Consts {
            chest_gold: 100,
            chest_armour: 10,
            chest_weapon: 10,
            chest_elixir: 30,
            chest_potion: 43,
            chest_armour_1: 50,
            chest_armour_2: 30,
            chest_weapon_1: 50,
            chest_weapon_2: 30,
            resurrect_k1: 1.0,
            resurrect_k2: 0.5,
            lord_k1: 1.0,
            lord_k2: 0.5,
            party_cost: 500.0,
            party_radius: 15.0,
            party_period: 0.8,
            party_accelerate: 15.0,
            party_tranquillity: 10.0,
            present_prize: 17.0,
            caravans: Vec::new(),
        }
    }
}

impl Consts {
    pub fn load(vfs: &m2_vfs::Vfs) -> Consts {
        let s = m2_game::consts::Settings::shipped(vfs);
        Consts {
            chest_gold: s.i32("m2ChestRandomGold"),
            chest_armour: s.i32("m2RandomChestArmourPossibility"),
            chest_weapon: s.i32("m2RandomChestWeaponPossibility"),
            chest_elixir: s.i32("m2RandomChestElixirPossibility"),
            chest_potion: s.i32("m2RandomChestPotionPossibility"),
            chest_armour_1: s.i32("m2RandomChestArmour1Possibility"),
            chest_armour_2: s.i32("m2RandomChestArmour2Possibility"),
            chest_weapon_1: s.i32("m2RandomChestWeapon1Possibility"),
            chest_weapon_2: s.i32("m2RandomChestWeapon2Possibility"),
            resurrect_k1: s.f32("m2ResurrectCostCoefficient_1"),
            resurrect_k2: s.f32("m2ResurrectCostCoefficient_2"),
            lord_k1: s.f32("m2LordCostCoefficient_1"),
            lord_k2: s.f32("m2LordCostCoefficient_2"),
            party_cost: s.f32("m2PartyGatherCost"),
            party_radius: s.f32("m2PartyGatherRadius"),
            party_period: s.f32("m2Party_UpdatePeriod"),
            party_accelerate: s.f32("m2Party_AccelerateRadius"),
            party_tranquillity: s.f32("m2Party_TranquillityRadius"),
            present_prize: s.f32("m2Radius_PresentPrize"),
            caravans: vfs.read("set/caravans.set").ok().and_then(|b| m2_game::behaviour::data::parse_caravans(&b).ok()).unwrap_or_default(),
        }
    }
}

/// A chest's LootPickup state.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Loot {
    /// +0x3c opened.
    pub opened: bool,
    /// +0x1c the vanish deadline (game ms; 0 none).
    pub vanish: i64,
    /// Opacity while fading out.
    pub opacity: f32,
    /// Heroes whose CollectLootTask holds it (class `loot_locked`).
    pub locked: u32,
}

/// `m2RandomChestGoldFX` (interface/cs/m2gameconst.con; the ctor 0x8567f0
/// default is the same `loot_chest`): spawned at the chest when the hero
/// gets gold (0x414dc0) [O].
pub const CHEST_GOLD_FX: &str = "loot_chest";
/// `m2RandomChestItemsFX` (m2gameconst.con `buy_in_blacksmith`; the ctor
/// 0x856880 default is the misspelt `buy_in_blacsmith`, which names no
/// def): spawned at the chest when the hero gets an item [O].
pub const CHEST_ITEMS_FX: &str = "buy_in_blacksmith";

/// `wanishtime` default (0x725e90 stores 0x40f00000).
pub const VANISH_TIME: f32 = 7.5;

/// One rank slot (PartyMember).
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq)]
pub struct Slot {
    /// −1 empty.
    pub rank: i32,
    pub hero: Option<Id>,
    pub leader: bool,
    /// The SpeedFactor is applied (`normal` cleared).
    pub fast: bool,
}

impl Default for Slot {
    fn default() -> Self {
        Slot { rank: -1, hero: None, leader: false, fast: false }
    }
}

/// 0x4253c0 + 0x424000: sort by rank as unsigned (empties last), the
/// first filled slot leads.
fn sort_slots(s: &mut [Slot; SLOTS]) {
    s.sort_by_key(|x| x.rank as u32);
    for (i, x) in s.iter_mut().enumerate() {
        x.leader = i == 0 && x.hero.is_some();
    }
}

/// A tavern's PartsBuilder.
#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
pub struct Builder {
    /// +0x18 has_casting.
    pub casting: bool,
    /// +0x20 the heroes whose CastingTask registered (null entries reused).
    pub heroes: Vec<Option<Id>>,
    pub slots: [Slot; SLOTS],
    /// The UI's rank counter.
    pub counter: i32,
}

impl Builder {
    pub fn members(&self) -> usize {
        self.slots.iter().filter(|s| s.hero.is_some()).count()
    }
    fn reset(&mut self) {
        self.heroes.clear();
        self.slots = Default::default();
        self.counter = 0;
    }
}

/// A party (Game::AI::Party).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Party {
    pub id: u32,
    pub kingdom: usize,
    pub slots: [Slot; SLOTS],
    pub in_building: bool,
    pub need_destroy: bool,
    pub building: Option<Id>,
    /// +0x98 the update timer's deadline (0 before the first poll).
    pub timer: i64,
}

impl Party {
    pub fn leader(&self) -> Option<Id> {
        self.slots.iter().find(|s| s.leader).and_then(|s| s.hero)
    }
    pub fn members(&self) -> impl Iterator<Item = Id> + '_ {
        self.slots.iter().filter_map(|s| s.hero)
    }
}

/// Everything these systems keep (saved with the world).
#[derive(Serialize, Deserialize, Default)]
pub struct Heroes {
    pub loot: BTreeMap<Id, Loot>,
    /// KingdomDeadUnits per kingdom, in death order.
    pub graves: BTreeMap<usize, Vec<Ent>>,
    pub builders: BTreeMap<Id, Builder>,
    pub parties: Vec<Party>,
    /// PartsObserver +0x10.
    pub party_counter: u32,
    /// The casting tavern of each kingdom (KingdomParts +0x20).
    pub casting: BTreeMap<usize, Id>,
    /// Unit +0x28 lord_id (the mission it was made a lord in).
    pub lord_ids: BTreeMap<Id, String>,
    /// NameExtender names: generated at spawn (`names`) or given in the
    /// lords window.
    pub names: BTreeMap<Id, String>,
    /// Party reactions to relay next quant: (sender, a, enemy).
    pub relays: Vec<(Id, bool, Id)>,
    /// The campaign's lords (the profile record), set by the campaign.
    pub roster: LordRoster,
    /// Next crowd time of each building with an `entityspawner` (ms).
    pub crowds: BTreeMap<Id, i64>,
    /// DelayedUnitUpgrade of each hero being upgraded (`unitup`).
    pub upgrades: BTreeMap<Id, super::unitup::PendingUpgrade>,
    /// Running shop temporary actions by building (`unitup`).
    pub temp_actions: BTreeMap<Id, super::unitup::TempAction>,
    #[serde(skip)]
    pub c: Consts,
}

impl Heroes {
    pub fn new(vfs: &m2_vfs::Vfs) -> Heroes {
        Heroes { c: Consts::load(vfs), ..Default::default() }
    }

    /// The party a hero is in.
    pub fn party_of(&self, id: Id) -> Option<usize> {
        self.parties.iter().position(|p| p.members().any(|m| m == id))
    }

    /// Hash input for the lockstep check.
    pub fn hash(&self, h: &mut m2_net::hash::StateHasher) {
        for (id, l) in &self.loot {
            h.u32(*id);
            h.u8(l.opened as u8);
            h.u32(l.locked);
        }
        for (k, g) in &self.graves {
            h.u32(*k as u32);
            for e in g {
                h.u32(e.id);
            }
        }
        for p in &self.parties {
            h.u32(p.id);
            for s in &p.slots {
                h.u32(s.hero.unwrap_or(u32::MAX));
                h.u8(s.fast as u8);
            }
        }
        for (t, b) in &self.builders {
            h.u32(*t);
            h.u8(b.casting as u8);
            h.u32(b.heroes.len() as u32);
        }
        if self.party_counter != 0 {
            h.u32(self.party_counter);
        }
        for (id, u) in &self.upgrades {
            h.u32(*id);
            h.f32(u.elapsed);
        }
        for (id, a) in &self.temp_actions {
            h.u32(*id);
            h.f32(a.elapsed);
        }
    }
}

// ---------------------------------------------------------------- loot

impl World {
    /// The LootObserver's list: chests not yet opened, in id order [I: the
    /// observer's insertion order].
    fn loot_quant(&mut self) {
        let now = self.now();
        let delta = self.clock.delta as f32;
        for (id, e) in &self.ents {
            if e.def.loot_pickup && !self.heroes.loot.contains_key(id) {
                self.heroes.loot.insert(*id, Loot { opened: false, vanish: 0, opacity: 1.0, locked: 0 });
            }
        }
        let mut gone = Vec::new();
        for (id, l) in self.heroes.loot.iter_mut() {
            if !self.ents.contains_key(id) {
                gone.push(*id);
                continue;
            }
            // 0x725e30 (notify 9): past the deadline the opacity falls by
            // the quant delta; at 0 the chest is deleted.
            if l.opened && l.vanish != 0 && l.vanish <= now {
                l.opacity = st(l.opacity as f64 - delta as f64);
                if l.opacity <= 0.0 {
                    gone.push(*id);
                }
            }
        }
        for id in gone {
            self.heroes.loot.remove(&id);
            if self.ents.remove(&id).is_some() {
                self.events.push(Event::Died(id));
            }
        }
    }

    /// CollectLootTask's candidates (0x529880 / 0x52a170).
    pub fn loot_candidates(&self, id: Id) -> Vec<Id> {
        let Some(me) = self.ents.get(&id).filter(|e| e.alive && e.has_class("hero")) else { return Vec::new() };
        let r = ai::sight(self, id);
        self.heroes
            .loot
            .iter()
            .filter(|(_, l)| !l.opened && l.locked == 0)
            .filter_map(|(c, _)| self.ents.get(c))
            .filter(|c| dist(c.pos, me.pos) < r)
            .map(|c| c.id)
            .collect()
    }

    /// The pickup distance (0x4f7de0): the hero's h2h distance plus the
    /// radii [I: 1 m for the radii].
    fn pickup_reach(&self, id: Id) -> f32 {
        self.ents.get(&id).and_then(|e| e.def.rpg.as_ref()).map_or(1.0, |r| r.distance.h2h_da) + 1.0
    }

    /// LootPickup::Open 0x725f70.
    pub fn open_loot(&mut self, loot: Id) -> bool {
        let now = self.now();
        let Some(l) = self.heroes.loot.get_mut(&loot) else { return false };
        if l.opened {
            return false;
        }
        l.opened = true;
        l.vanish = now + (VANISH_TIME as f64 * 1000.0).round() as i64;
        self.events.push(Event::LootOpened(loot));
        true
    }

    /// RandomizerLootPickUpStrategy 0x414dc0: what the hero gets. Returns
    /// the gold given (0 when an item was given).
    pub fn pick_up(&mut self, hero: Id, loot: Id) -> f32 {
        use m2_game::loot::{self as lt, Share};
        let c = self.heroes.c.clone();
        let shares = lt::Shares { armour: c.chest_armour, weapon: c.chest_weapon, elixir: c.chest_elixir, potion: c.chest_potion };
        let given = match lt::share(&mut self.rng, &shares) {
            Share::Armour => self.chest_armour(hero),
            Share::Weapon => self.chest_weapon(hero),
            Share::Elixir => self.chest_elixir(hero),
            Share::Artefact => self.chest_artefact(hero),
            Share::Potion => self.chest_potion(hero),
        };
        // The fx entity at the chest's position (eSpawn at +0x54).
        let at = self.ents.get(&loot).map(|e| [e.pos.x, e.pos.y, e.z]);
        if given {
            if let Some(at) = at {
                self.events.push(Event::LootFx { name: CHEST_ITEMS_FX, at });
            }
            return 0.0;
        }
        // GiveMoney 0x718280 (skipped by the game for one extender index
        // value, 8, [U]).
        let gold = lt::gold(&mut self.rng, c.chest_gold);
        if let Some(h) = self.ents.get_mut(&hero) {
            h.gold = st(h.gold as f64 + gold as f64);
        }
        if let Some(at) = at {
            self.events.push(Event::LootFx { name: CHEST_GOLD_FX, at });
        }
        gold
    }

    /// 0x414b00: draw a grade g (1, 2 or 3 by the Armour1/2 shares); the
    /// chest offers armour grade g + 1 of the hero's class, given only when
    /// better than the worn one and defined.
    fn chest_armour(&mut self, hero: Id) -> bool {
        let (p1, p2) = (self.heroes.c.chest_armour_1, self.heroes.c.chest_armour_2);
        let grade = m2_game::loot::armour_grade(&mut self.rng, p1, p2) + 1;
        let Some(e) = self.ents.get(&hero) else { return false };
        let Some((class, worn)) = e.fighter.items.iter().find_map(|i| match i {
            Item::Armour { class, grade } => Some((class.clone(), *grade)),
            _ => None,
        }) else {
            return false;
        };
        if grade <= worn || self.defs.decour.armour(&class, grade).is_none() {
            return false;
        }
        self.give_item(hero, Item::Armour { class, grade });
        true
    }

    /// 0x414330: draw a grade g (1, 2 or 3 by the Weapon1/2 shares) and
    /// take g + 1; the first worn weapon whose name's last character reads
    /// (as a number, `FromString`, 0 for a letter) below it is swapped for
    /// the weapon with that last character replaced by g + 1, when the
    /// decour defines it (0x711db0): the old weapon and every non-static
    /// enchant leave, the new one is added and activated.
    fn chest_weapon(&mut self, hero: Id) -> bool {
        let (p1, p2) = (self.heroes.c.chest_weapon_1, self.heroes.c.chest_weapon_2);
        let grade = m2_game::loot::armour_grade(&mut self.rng, p1, p2) + 1;
        let Some(e) = self.ents.get(&hero) else { return false };
        let Some(name) = e.fighter.items.iter().find_map(|i| match i {
            Item::Weapon(n) => Some(n.clone()),
            _ => None,
        }) else {
            return false;
        };
        let Some(last) = name.chars().last() else { return false };
        let have = last.to_digit(10).map_or(0, |d| d as i32);
        if have >= grade {
            return false;
        }
        let new = format!("{}{}", &name[..name.len() - last.len_utf8()], grade);
        let Some(w) = self.defs.decour.weapon(&new) else { return false };
        let item = Item::Weapon(w.name.clone());
        self.give_item(hero, item);
        true
    }

    /// 0x414050: the elixir needs 11..19 (not 18, antipoison) whose
    /// Purchaser level is below 3 (max, high, medium) are the candidates;
    /// none: nothing (no draw). One draw picks a need; when the Purchaser
    /// wants more of it (0x4fb180) a second draw picks one of the
    /// `unit_elixirs.xml` elixirs of that type, which goes into the
    /// inventory (not drunk).
    fn chest_elixir(&mut self, hero: Id) -> bool {
        let Some(e) = self.ents.get(&hero) else { return false };
        let Some(p) = e.def.purchaser.clone() else { return false };
        let needs: Vec<usize> = (11..20).filter(|&t| t != 18 && p.level[t] < 3).collect();
        if needs.is_empty() {
            return false;
        }
        let t = needs[((self.rng.next_raw() >> 8) % needs.len() as u32) as usize];
        let kind = (t - 11) as u8;
        let have = e.fighter.items.iter().filter(|i| matches!(i, Item::Elixir { kind: k, .. } if *k == kind)).count() as i32;
        let limit = p.limit[t];
        if limit < 1 || have >= limit {
            return false;
        }
        let list: Vec<Item> = self
            .defs
            .perk_items
            .elixirs
            .iter()
            .filter(|x| x.1 == kind)
            .map(|(n, k, pk)| Item::Elixir { name: n.clone(), kind: *k, perk: pk.clone() })
            .collect();
        if list.is_empty() {
            return false;
        }
        let item = list[((self.rng.next_raw() >> 8) % list.len() as u32) as usize].clone();
        self.give_item(hero, item);
        true
    }

    /// 0x414880: the candidates are the artefact offers of every shop
    /// (0x4159e0: shops.set order, version 0 only, at most 64); one draw
    /// picks one; a hero who already carries it gets nothing, else it is
    /// added and activated (0x47c530). No price is paid.
    fn chest_artefact(&mut self, hero: Id) -> bool {
        use m2_game::economy::trading::{CommodityKind, CommodityType, Version};
        let names: Vec<String> = self
            .shops
            .shops
            .iter()
            .flat_map(|s| s.list(CommodityType::Artefact))
            .filter(|c| c.version == Version::Original)
            .filter_map(|c| match &c.kind {
                CommodityKind::Artefact { artefact, .. } => Some(artefact.clone()),
                _ => None,
            })
            .take(64)
            .collect();
        if names.is_empty() {
            return false;
        }
        let name = names[((self.rng.next_raw() >> 8) % names.len() as u32) as usize].clone();
        let Some(e) = self.ents.get(&hero) else { return false };
        if e.fighter.items.iter().any(|i| matches!(i, Item::Artefact { name: n, .. } if n.eq_ignore_ascii_case(&name))) {
            return false;
        }
        let Some(item) = self.defs.perk_items.item(&name).filter(|i| matches!(i, Item::Artefact { .. })) else { return false };
        self.give_item(hero, item);
        true
    }

    /// 0x413d50: a health potion (or a mana potion, by a draw, for a hero
    /// with mana [I: the 0xb8 test]) when the Purchaser wants more of that
    /// kind (0x4fb180); the bottle has the default effect 0 and cost 10.
    fn chest_potion(&mut self, hero: Id) -> bool {
        use m2_game::items::BottleKind;
        let Some(e) = self.ents.get(&hero) else { return false };
        let n: u32 = if e.fighter.has_mana { 2 } else { 1 };
        let j = (self.rng.next_raw() >> 8) % n;
        let kind = if j == 0 { BottleKind::HealthPotion } else { BottleKind::ManaPotion };
        let Some(p) = e.def.purchaser.as_ref() else { return false };
        let t = if kind == BottleKind::HealthPotion { super::items::T_POTION_HEALTH } else { super::items::T_POTION_MANA };
        let limit = p.limit[t];
        let have = e.fighter.items.iter().filter(|i| matches!(i, Item::Bottle { kind: k, .. } if *k == kind)).count() as i32;
        if limit < 1 || (limit >= 0 && have >= limit) {
            return false;
        }
        // [I] the bottle's data: the cheapest shop bottle of that kind (the
        // game builds a default one with the value 10.0, 0x4b1db0).
        let Some(b) = self.defs.bottles.list.iter().filter(|b| b.kind == kind).min_by(|a, b| a.cost.total_cmp(&b.cost)) else { return false };
        let item = Item::Bottle { kind, name: b.name.clone(), effect: b.effect, cost: b.cost };
        self.give_item(hero, item);
        true
    }
}

impl World {
    /// Put a loot entity (a chest) on the map, as a `.mi` file or a
    /// script places one.
    pub fn spawn_loot(&mut self, raw: &str, pos: V2) -> Option<Id> {
        let id = self.spawn_unit_at(raw, pos, None, None)?;
        let e = self.ents.get_mut(&id)?;
        if !e.def.loot_pickup {
            self.ents.remove(&id);
            return None;
        }
        e.kind = Kind::Building;
        e.unit = None;
        self.heroes.loot.insert(id, Loot { opened: false, vanish: 0, opacity: 1.0, locked: 0 });
        Some(id)
    }
}

/// CollectLootTask OnStart (0x5295e0): lock the chest.
pub fn loot_start(w: &mut World, loot: Id) {
    if let Some(l) = w.heroes.loot.get_mut(&loot) {
        l.locked += 1;
    }
}

/// CollectLootTask OnStop (0x529630).
pub fn loot_stop(w: &mut World, loot: Id) {
    if let Some(l) = w.heroes.loot.get_mut(&loot) {
        l.locked = l.locked.saturating_sub(1);
    }
}

/// CollectLootTask Process 0x528ca0.
pub fn loot_process(w: &mut World, id: Id, loot: Id, walk: &mut Option<WalkTask>, deadline: &mut i64) -> Status {
    let now = w.now();
    let Some(l) = w.heroes.loot.get(&loot).cloned() else {
        stop(w, id, walk);
        return Status::Failed;
    };
    if *deadline == 0 {
        if l.opened {
            stop(w, id, walk);
            return Status::Failed;
        }
        let (Some(me), Some(c)) = (w.ents.get(&id), w.ents.get(&loot)) else { return Status::Failed };
        let (here, at) = (me.pos, c.pos);
        let reach = w.pickup_reach(id);
        if dist(here, at) > reach {
            if walk.is_none() {
                let mut wk = WalkTask::new(WalkParams { point: (at.x, at.y), distance: reach * 0.9, stop_at_end: true });
                ai::with_mover(w, id, |mv, _| wk.on_start(mv));
                *walk = Some(wk);
            }
            match ai::walk_status(w, id, walk.as_ref().unwrap()) {
                Status::Failed => {
                    *walk = None;
                    return Status::Failed;
                }
                Status::Working => return Status::Working,
                _ => {}
            }
        }
        stop(w, id, walk);
        // [I] the facing test against the Thief extender's angle is not run.
        if w.open_loot(loot) {
            w.events.push(Event::Ask { unit: id, event: "collect_loot" });
        }
        *deadline = now + 1000;
        return Status::Working;
    }
    if now < *deadline {
        return Status::Working;
    }
    *deadline = 0;
    w.pick_up(id, loot);
    Status::Done
}

fn stop(w: &mut World, id: Id, walk: &mut Option<WalkTask>) {
    if let Some(mut wk) = walk.take() {
        ai::stop_walk(w, id, &mut wk);
    }
}

// ---------------------------------------------------------------- graves

impl World {
    /// The hire price of a hero type (0x449670): the gold of the first
    /// CommodityUnit selling it.
    pub fn hire_price(&self, raw: &str) -> Option<f32> {
        self.shops.shops.iter().flat_map(|s| s.list(CommodityType::Units)).find_map(|c| match &c.kind {
            CommodityKind::Unit { entity, .. } if entity.eq_ignore_ascii_case(raw) => Some(c.money()),
            _ => None,
        })
    }

    /// Dead heroes of kingdom `k`, in death order.
    pub fn dead_heroes(&self, k: usize) -> &[Ent] {
        self.heroes.graves.get(&k).map_or(&[], |v| v.as_slice())
    }

    /// 0x5a5380: the resurrection price of a dead hero.
    pub fn resurrect_price(&self, e: &Ent) -> f32 {
        let base = self.hire_price(&e.def.name).unwrap_or(0.0);
        level_price(base, e.fighter.level.level, self.heroes.c.resurrect_k1, self.heroes.c.resurrect_k2)
    }

    /// UnitDeath phase 7 (0x5a61e0 → 0x5a5950): a dead hero goes to its
    /// kingdom's list (deleted when the list is full). Returns whether the
    /// entity was taken.
    pub(super) fn bury(&mut self, id: Id) -> bool {
        let Some(e) = self.ents.get(&id) else { return false };
        let (true, Some(k)) = (e.def.hero, e.kingdom) else { return false };
        let list = self.heroes.graves.entry(k).or_default();
        if list.len() >= MAX_GRAVES {
            return false;
        }
        let e = self.ents.remove(&id).unwrap();
        list.push(e);
        true
    }

    /// Bury a hero at once (panel tests).
    #[cfg(test)]
    pub fn bury_for_test(&mut self, id: Id) -> bool {
        self.bury(id)
    }

    /// RessurectHeroUserAction (0x5c98f0) → GraveExtender 0x5a7650 →
    /// GraveManager::Resurrect 0x5a5e40.
    pub fn resurrect(&mut self, graveyard: Id, hero: Id, payer: usize) -> bool {
        let Some(g) = self.ents.get(&graveyard).filter(|g| g.def.grave && g.alive) else { return false };
        let at = g.approach.or(g.door).unwrap_or(g.pos);
        let Some((k, i)) = self.heroes.graves.iter().find_map(|(k, l)| l.iter().position(|e| e.id == hero).map(|i| (*k, i))) else { return false };
        let price = self.resurrect_price(&self.heroes.graves[&k][i]);
        if self.treasury(Some(payer)) < price {
            return false;
        }
        if self.kingdoms.list[payer].add(Treasure::Money, -price).is_err() {
            return false;
        }
        let mut e = self.heroes.graves.get_mut(&k).unwrap().remove(i);
        e.alive = true;
        e.hp = st(e.max_hp as f64 * 0.8);
        e.inside = None;
        e.pos = at;
        e.z = self.ground(at);
        if let Some(u) = e.unit.as_mut() {
            u.died = None;
            u.task = None;
            u.pending = None;
            u.motion.cur = None;
            u.anim_ms = 0;
            if let Some(b) = u.behaviour.as_mut() {
                // Notify 0x4e: force an update, rejoin the party.
                b.is_force = true;
            }
        }
        self.ents.insert(hero, e);
        self.party_revived(hero);
        self.events.push(Event::Spawned(hero));
        self.events.push(Event::Ask { unit: hero, event: "resurrect" });
        true
    }

    /// The graveyard button's state (CheckGraveyardResurrectAction 0x620380:
    /// active when the player has a dead hero) and the cheapest dead hero,
    /// the panel's default sort (by cost, 0x5c8ea0).
    #[allow(dead_code)]
    pub fn cheapest_dead(&self, k: usize) -> Option<(Id, f32)> {
        let mut v: Vec<(Id, f32)> = self.dead_heroes(k).iter().map(|e| (e.id, self.resurrect_price(e))).collect();
        v.sort_by(|a, b| a.1.total_cmp(&b.1));
        v.first().copied()
    }
}

// ---------------------------------------------------------------- parties

impl World {
    fn builder_kingdom(&self, tavern: Id) -> Option<usize> {
        self.ents.get(&tavern).filter(|t| t.alive && t.def.parts_builder).and_then(|t| t.kingdom)
    }

    /// GatherPartyAction's gate (0x4f6800 → 0x4f64e0): not casting and
    /// the kingdom has no casting tavern.
    pub fn can_gather(&self, tavern: Id) -> bool {
        let Some(k) = self.builder_kingdom(tavern) else { return false };
        !self.heroes.builders.get(&tavern).is_some_and(|b| b.casting) && !self.heroes.casting.contains_key(&k)
    }

    /// GatherPartyUserAction 0x5b5dc0 → 0x4f62c0.
    pub fn gather_party(&mut self, tavern: Id) -> bool {
        let Some(k) = self.builder_kingdom(tavern) else { return false };
        let b = self.heroes.builders.entry(tavern).or_default();
        if b.casting {
            return false;
        }
        b.casting = true;
        self.heroes.casting.insert(k, tavern);
        true
    }

    pub fn builder(&self, tavern: Id) -> Option<&Builder> {
        self.heroes.builders.get(&tavern)
    }

    /// 0x4f6710: put a registered hero in a free slot with the next rank.
    pub fn add_party_member(&mut self, tavern: Id, hero: Id) -> bool {
        let Some(b) = self.heroes.builders.get_mut(&tavern).filter(|b| b.casting) else { return false };
        if !b.heroes.contains(&Some(hero)) || b.slots.iter().any(|s| s.hero == Some(hero)) {
            return false;
        }
        let Some(s) = b.slots.iter_mut().find(|s| s.hero.is_none()) else { return false };
        b.counter += 1;
        *s = Slot { rank: b.counter, hero: Some(hero), leader: false, fast: false };
        sort_slots(&mut b.slots);
        true
    }

    /// 0x4f67c0 → 0x424100.
    pub fn remove_party_member(&mut self, tavern: Id, hero: Id) -> bool {
        let Some(b) = self.heroes.builders.get_mut(&tavern) else { return false };
        let Some(s) = b.slots.iter_mut().find(|s| s.hero == Some(hero)) else { return false };
        *s = Slot::default();
        sort_slots(&mut b.slots);
        true
    }

    /// ClearPartyUserAction 0x5b5970.
    pub fn clear_party(&mut self, tavern: Id) {
        if let Some(b) = self.heroes.builders.get_mut(&tavern) {
            b.slots = Default::default();
        }
    }

    /// Heroes a party could take now (0x5b4da0): registered, not in a slot,
    /// within m2PartyGatherRadius (3-D) of the tavern.
    pub fn party_candidates(&self, tavern: Id) -> Vec<Id> {
        let (Some(b), Some(t)) = (self.heroes.builders.get(&tavern), self.ents.get(&tavern)) else { return Vec::new() };
        let r = self.heroes.c.party_radius as f64;
        b.heroes
            .iter()
            .flatten()
            .filter(|h| !b.slots.iter().any(|s| s.hero == Some(**h)))
            .filter_map(|h| self.ents.get(h))
            .filter(|e| {
                let (dx, dy, dz) = ((e.pos.x - t.pos.x) as f64, (e.pos.y - t.pos.y) as f64, (e.z - t.z) as f64);
                dx * dx + dy * dy + dz * dz <= r * r
            })
            .map(|e| e.id)
            .collect()
    }

    /// RandomFillPartyUserAction (0x5b5010 shuffle with 0x5b3d80, then
    /// 0x5b5830): the candidates shuffled with synced draws fill the free
    /// slots in that order.
    pub fn random_fill_party(&mut self, tavern: Id) -> usize {
        if !self.heroes.builders.get(&tavern).is_some_and(|b| b.casting && b.members() < SLOTS) {
            return 0;
        }
        let mut c = self.party_candidates(tavern);
        for i in 1..c.len() {
            let j = ((self.rng.next_raw() >> 8) % (i as u32 + 1)) as usize;
            c.swap(i, j);
        }
        c.into_iter().filter(|&h| self.add_party_member(tavern, h)).count()
    }

    /// ApprovePartyUserAction 0x5b4300: with `ok`, the kingdom pays
    /// m2PartyGatherCost (nothing happens when it cannot) and the party is
    /// made; without, the casting is cancelled.
    pub fn approve_party(&mut self, tavern: Id, ok: bool) -> bool {
        let Some(k) = self.builder_kingdom(tavern) else { return false };
        if !self.heroes.builders.get(&tavern).is_some_and(|b| b.casting) {
            return false;
        }
        if ok {
            let cost = self.heroes.c.party_cost;
            if self.treasury(Some(k)) < cost || self.kingdoms.list[k].add(Treasure::Money, -cost).is_err() {
                return false;
            }
        }
        self.end_casting(tavern, k, ok);
        true
    }

    /// 0x4f70a0.
    fn end_casting(&mut self, tavern: Id, k: usize, success: bool) {
        let Some(mut b) = self.heroes.builders.get(&tavern).cloned() else { return };
        b.casting = false;
        self.heroes.casting.remove(&k);
        if success {
            self.heroes.party_counter += 1;
            let id = self.heroes.party_counter;
            let p = Party { id, kingdom: k, slots: b.slots, in_building: false, need_destroy: false, building: None, timer: 0 };
            let leader = p.leader();
            // 0x4bfd10: the leader's casting ends (notify 0x5a); every
            // member locks safety mode and takes the party id and rank;
            // followers protect the leader.
            if let Some(l) = leader {
                end_casting_task(self, l);
            }
            for s in p.slots.iter().filter(|s| s.hero.is_some()) {
                let h = s.hero.unwrap();
                set_party(self, h, id as i32, s.rank, true);
                if !s.leader {
                    if let Some(l) = leader {
                        follow(self, h, l);
                    }
                }
                for e in b.heroes.iter_mut() {
                    if *e == Some(h) {
                        *e = None;
                    }
                }
            }
            self.heroes.parties.push(p);
        }
        for h in b.heroes.iter().flatten().copied().collect::<Vec<_>>() {
            end_casting_task(self, h);
        }
        b.reset();
        self.heroes.builders.insert(tavern, b);
    }

    /// DisbandPartyUserAction → 0x4f2ab0.
    pub fn disband_party(&mut self, kingdom: usize, party: u32) -> bool {
        let Some(i) = self.heroes.parties.iter().position(|p| p.id == party && p.kingdom == kingdom) else { return false };
        if self.heroes.parties[i].in_building {
            self.heroes.parties[i].need_destroy = true;
            return true;
        }
        self.disband_now(i);
        true
    }

    /// 0x4bf6c0 + erase.
    fn disband_now(&mut self, i: usize) {
        let p = self.heroes.parties.remove(i);
        for s in p.slots.iter().filter(|s| s.hero.is_some()) {
            let h = s.hero.unwrap();
            set_party(self, h, -1, -1, false);
            if !s.leader {
                ai::end_task(self, h);
            }
            if s.fast {
                // [O] the game does not restore the speed of an
                // accelerated follower on disband; neither does the port.
            }
        }
    }

    /// PartsObserver quant 0x4f2b60.
    fn party_quant(&mut self) {
        let now = self.now();
        let mut i = 0;
        while i < self.heroes.parties.len() {
            if self.heroes.parties[i].need_destroy && !self.heroes.parties[i].in_building {
                self.disband_now(i);
            } else {
                i += 1;
            }
        }
        let (acc, calm, period) = (self.heroes.c.party_accelerate, self.heroes.c.party_tranquillity, self.heroes.c.party_period);
        for i in 0..self.heroes.parties.len() {
            let mut t = m2_sim::timers::Periodic { deadline: self.heroes.parties[i].timer };
            let fire = t.poll(now, period, &mut self.rng);
            self.heroes.parties[i].timer = t.deadline;
            if !fire {
                continue;
            }
            let Some(lp) = self.heroes.parties[i].leader().and_then(|l| self.ents.get(&l)).map(|e| e.pos) else { continue };
            for j in 0..SLOTS {
                let s = self.heroes.parties[i].slots[j];
                let Some(h) = s.hero.filter(|_| !s.leader) else { continue };
                let Some(e) = self.ents.get_mut(&h) else { continue };
                let d = dist(e.pos, lp);
                let Some(u) = e.unit.as_mut() else { continue };
                // NaN takes the "< 15" branch.
                if d >= acc {
                    if !s.fast {
                        u.motion.foot.apply_speed_factor(1.5);
                        self.heroes.parties[i].slots[j].fast = true;
                    }
                } else if d <= calm && s.fast {
                    u.motion.foot.remove_speed_factor(1.5);
                    self.heroes.parties[i].slots[j].fast = false;
                }
            }
        }
    }

    /// Death or leave (0x4f2f20 → 0x4c01c0): out of its slot, a new leader
    /// if needed; an empty party is disbanded. The hero keeps its id and
    /// rank (a resurrection puts it back).
    pub(super) fn party_member_gone(&mut self, hero: Id) {
        let Some(i) = self.heroes.party_of(hero) else { return };
        let p = &mut self.heroes.parties[i];
        let old = p.leader();
        for s in p.slots.iter_mut() {
            if s.hero == Some(hero) {
                *s = Slot::default();
            }
        }
        sort_slots(&mut p.slots);
        if p.members().next().is_none() {
            self.heroes.parties.remove(i);
            return;
        }
        let new = p.leader();
        if new != old {
            self.party_refollow(i);
        }
    }

    /// Leader re-election 0x4bffc0: the new leader goes back to its own
    /// AI, the others follow it [I: all of them, not only the idle ones].
    fn party_refollow(&mut self, i: usize) {
        let p = self.heroes.parties[i].clone();
        let Some(l) = p.leader() else { return };
        ai::end_task(self, l);
        for h in p.members().filter(|&h| h != l) {
            follow(self, h, l);
        }
    }

    /// Notify 0x4e on a resurrected hero (0x4c0210): back in its party at
    /// its rank, or out of the party when it is gone.
    fn party_revived(&mut self, hero: Id) {
        let pid = self.ents.get(&hero).and_then(|e| e.unit.as_ref()).and_then(|u| u.behaviour.as_ref()).map_or(-1, |b| b.party_id());
        if pid == -1 {
            return;
        }
        let rank = self.ents[&hero].unit.as_ref().and_then(|u| u.behaviour.as_ref()).map_or(-1, |b| match &b.class {
            m2_game::behaviour::classes::ClassState::Hero(h) => h.party_rank,
            _ => -1,
        });
        match self.heroes.parties.iter().position(|p| p.id == pid as u32) {
            Some(i) => {
                let p = &mut self.heroes.parties[i];
                if let Some(s) = p.slots.iter_mut().find(|s| s.hero.is_none()) {
                    *s = Slot { rank, hero: Some(hero), leader: false, fast: false };
                }
                sort_slots(&mut p.slots);
                self.party_refollow(i);
            }
            None => set_party(self, hero, -1, -1, false),
        }
    }

    /// A party leader entered building `b` (0x4f2530 → 0x4bfaa0): the
    /// followers go into it too.
    pub(super) fn party_entered(&mut self, hero: Id, b: Id) {
        let Some(i) = self.heroes.party_of(hero) else { return };
        if self.heroes.parties[i].leader() != Some(hero) {
            return;
        }
        self.heroes.parties[i].in_building = true;
        self.heroes.parties[i].building = Some(b);
        let at = self.ents.get(&b).map(|b| b.approach.or(b.door).unwrap_or(b.pos));
        for h in self.heroes.parties[i].clone().members().filter(|&h| h != hero) {
            let walk = at.and_then(|at| {
                let mut wk = WalkTask::new(WalkParams { point: (at.x, at.y), distance: 1.0, stop_at_end: true });
                ai::with_mover(self, h, |mv, _| wk.on_start(mv))?;
                Some(wk)
            });
            let mut t = Task::scripted(TaskKind::GoSafetyBuilding, Body::Visit { purpose: ai::Purpose::Safety, walk, until: 0 });
            t.target = Some(b);
            ai::replace_task(self, h, t);
        }
    }

    /// The leader left (0x4f27b0 → 0x4bfb20): followers follow again.
    pub(super) fn party_left(&mut self, hero: Id) {
        let Some(i) = self.heroes.party_of(hero) else { return };
        if self.heroes.parties[i].leader() != Some(hero) || !self.heroes.parties[i].in_building {
            return;
        }
        self.heroes.parties[i].in_building = false;
        self.heroes.parties[i].building = None;
        for h in self.heroes.parties[i].clone().members().filter(|&h| h != hero) {
            follow(self, h, hero);
        }
    }

    /// Deliver the queued party reactions (0x4b4280: notify 0x5b when
    /// `a`, else 0x5c, to every other member). [I] the game sends them at
    /// once; the port delivers them at the start of the next quant.
    fn party_relays(&mut self, now: i64) {
        let relays = std::mem::take(&mut self.heroes.relays);
        let set = self.behaviour_set;
        let speed = self.clock.speed;
        for (from, a, e) in relays {
            let Some(i) = self.heroes.party_of(from) else { continue };
            let members: Vec<Id> = self.heroes.parties[i].members().filter(|&m| m != from).collect();
            for m in members {
                let Some(u) = self.ents.get_mut(&m).filter(|x| x.alive).and_then(|x| x.unit.as_mut()) else { continue };
                let Some(mut b) = u.behaviour.take() else { continue };
                let mut mot = u.motivator.take();
                let mods = u.modifiers.take();
                let mut rng = self.rng;
                {
                    let mut env = ai::UnitEnv { w: self, id: m };
                    let mut cx = m2_game::behaviour::behaviour::Ctx { now, speed, rng: &mut rng, set: &set, motivator: mot.as_mut(), modifiers: mods.as_ref(), env: &mut env };
                    let id = if a { m2_game::behaviour::ids::notify::PARTY_REACT } else { m2_game::behaviour::ids::notify::PARTY_REACT0 };
                    b.on_party_react(id, Some(ai::eid(e)), &mut cx);
                }
                self.rng = rng;
                if let Some(u) = self.ents.get_mut(&m).and_then(|x| x.unit.as_mut()) {
                    u.behaviour = Some(b);
                    u.motivator = mot;
                    u.modifiers = mods;
                }
            }
        }
    }

    /// CastingTask's candidates (0x50f4b0, functor 0x50f9f0): only for a
    /// hero outside a party, own taverns that are casting.
    pub fn casting_candidates(&self, id: Id) -> Vec<Id> {
        let Some(me) = self.ents.get(&id).filter(|e| e.alive && e.def.hero) else { return Vec::new() };
        let in_party = me.unit.as_ref().and_then(|u| u.behaviour.as_ref()).is_some_and(|b| b.party_id() != -1);
        if in_party || me.kingdom.is_none() {
            return Vec::new();
        }
        self.heroes
            .builders
            .iter()
            .filter(|(t, b)| b.casting && self.ents.get(t).is_some_and(|t| t.alive && t.kingdom == me.kingdom))
            .map(|(t, _)| *t)
            .collect()
    }
}

/// SetPartyId / SetPartyRank (vt+0x5c / +0x60) and the safety-mode lock
/// (+0x35) of a member.
fn set_party(w: &mut World, hero: Id, id: i32, rank: i32, lock: bool) {
    if let Some(b) = w.ents.get_mut(&hero).and_then(|e| e.unit.as_mut()).and_then(|u| u.behaviour.as_mut()) {
        b.class.set_party(id, rank);
        b.disabled = lock;
    }
}

/// 0x4bf8a0: a follower protects the leader (ProtectEntityTask(leader, 10,
/// 12, −1) after a switch to the golem strategy).
fn follow(w: &mut World, hero: Id, leader: Id) {
    orders::give(w, hero, Order::Protect { target: leader, radius: 10.0 });
}

/// Notify 0x5a: a running CastingTask ends.
fn end_casting_task(w: &mut World, hero: Id) {
    let casting = w.ents.get(&hero).and_then(|e| e.unit.as_ref()).and_then(|u| u.task.as_ref()).is_some_and(|t| t.kind == TaskKind::Casting);
    if casting {
        ai::end_task(w, hero);
    }
}

/// CastingTask OnStart 0x50f3d0 → 0x4f6de0: register with the builder
/// (first null entry, no duplicates).
pub fn casting_start(w: &mut World, hero: Id, tavern: Id) {
    let Some(b) = w.heroes.builders.get_mut(&tavern) else { return };
    if b.heroes.contains(&Some(hero)) {
        return;
    }
    match b.heroes.iter_mut().find(|e| e.is_none()) {
        Some(e) => *e = Some(hero),
        None => b.heroes.push(Some(hero)),
    }
}

/// CastingTask OnEnd 0x50f450 → 0x4f6040.
pub fn casting_stop(w: &mut World, hero: Id, tavern: Id) {
    let Some(b) = w.heroes.builders.get_mut(&tavern) else { return };
    for s in b.slots.iter_mut() {
        if s.hero == Some(hero) {
            *s = Slot::default();
        }
    }
    sort_slots(&mut b.slots);
    for e in b.heroes.iter_mut() {
        if *e == Some(hero) {
            *e = None;
        }
    }
}

/// CastingTask's ProtectEntity sub-task (params 0.9 r, r, −1; r =
/// m2Radius_PresentPrize via 0x4e3080) at its start: Activate 0x5176e0 and
/// OnStart 0x518190 draw the side and the start angle, then (the tavern is a
/// building, 0x572040) 0x5179c0 finds the hero 5 m or more from the
/// tavern's position and fixes the walk offset with 0x5177d0. The point is
/// `[0.5, 0.95) · 0.9 r` from the tavern's entity position +0x54 (not the
/// door), inside the RandomFill radius around the same point. [O] Kept in
/// the walk's params; the walk starts on the first Process.
pub fn casting_point(w: &mut World, tavern: Id) -> Option<WalkTask> {
    let centre = w.ents.get(&tavern)?.pos;
    let inner = m2_game::tasks::quests::casting_params(w.heroes.c.present_prize).inner;
    let mut ring = m2_game::tasks::quests::ProtectRing::start(&mut w.task_rng);
    let point = ring.next_point(&mut w.task_rng, (centre.x, centre.y), inner);
    Some(WalkTask::new(WalkParams { point, distance: -1.0, stop_at_end: true }))
}

/// CastingTask Process: ProtectEntity Process 0x518300 for a building
/// target: while the walk runs, wait; when it has ended, walk again to the
/// same offset point when 5 m (`m2ProtectEntityTask_DeltaDistance`) or more
/// away (0x5179c0), else wait (0x517120, 5 s waits). Ends via notify 0x5a or
/// when the tavern stops casting or is gone. [I: the enemy checks of
/// 0x5175d0/0x517280/0x5171e0 are not ported; the port re-checks the
/// distance every update instead of after each 5 s wait; a failed walk
/// fails the task, where the game walks again.]
pub fn casting_process(w: &mut World, id: Id, tavern: Id, walk: &mut Option<WalkTask>) -> Status {
    use m2_game::tasks::movement::{HANDLE_NONE, HANDLE_RELEASED};
    let casting = w.heroes.builders.get(&tavern).is_some_and(|b| b.casting) && w.ents.get(&tavern).is_some_and(|t| t.alive);
    if !casting {
        stop(w, id, walk);
        return Status::Done;
    }
    if walk.is_none() {
        *walk = casting_point(w, tavern);
    }
    let Some(wk) = walk.as_mut() else { return Status::Failed };
    let Some(me) = w.ents.get(&id) else { return Status::Failed };
    let running = wk.handle != HANDLE_NONE && wk.handle != HANDLE_RELEASED;
    if !running {
        let p = wk.params.point;
        if dist(me.pos, V2::new(p.0, p.1)) >= m2_game::tasks::consts::PROTECT_ENTITY_DELTA_DISTANCE.stock() {
            ai::with_mover(w, id, |mv, _| wk.on_start(mv));
        }
        return Status::Working;
    }
    match ai::walk_status(w, id, wk) {
        Status::Working => {}
        Status::Failed => {
            stop(w, id, walk);
            return Status::Failed;
        }
        _ => {
            ai::stop_walk(w, id, wk);
            wk.handle = HANDLE_RELEASED;
        }
    }
    Status::Working
}

// ---------------------------------------------------------------- lords

/// The lords API the campaign code calls (the profile's roster in and
/// out, the LordsTransferWindow's candidates and commit).
#[allow(dead_code)]
impl World {
    /// The level's mission name: a new lord's id.
    pub fn mission_name(&self) -> String {
        self.dir.rsplit('/').next().unwrap_or("").to_owned()
    }

    /// The campaign's lords, set by the campaign before the level runs
    /// (the profile's record for the current campaign).
    pub fn set_lords(&mut self, roster: LordRoster) {
        self.heroes.roster = roster;
    }

    pub fn lord_id(&self, id: Id) -> Option<&str> {
        self.heroes.lord_ids.get(&id).map(String::as_str).filter(|s| !s.is_empty())
    }

    /// 0x4d9b20: lords of kingdom `k` alive or in its graveyard.
    pub fn lords_present(&self, k: usize) -> usize {
        let alive = self.ents.values().filter(|e| e.alive && e.kingdom == Some(k) && self.lord_id(e.id).is_some()).count();
        let dead = self.dead_heroes(k).iter().filter(|e| self.lord_id(e.id).is_some()).count();
        alive + dead
    }

    /// 0x4da110: the campaign's lords that are neither alive nor in the
    /// graveyard of kingdom `k`, with their price (0x4d9940).
    pub fn lord_offers(&self, k: usize) -> Vec<(String, f32)> {
        let taken: Vec<&str> = self
            .ents
            .values()
            .filter(|e| e.alive && e.kingdom == Some(k))
            .chain(self.dead_heroes(k).iter())
            .filter_map(|e| self.lord_id(e.id))
            .collect();
        self.heroes
            .roster
            .lords
            .iter()
            .filter(|l| !taken.iter().any(|t| t.eq_ignore_ascii_case(&l.mission)))
            .map(|l| (l.mission.clone(), self.lord_price(l)))
            .collect()
    }

    pub fn lord_price(&self, l: &LordRecord) -> f32 {
        let base = self.hire_price(&l.unit_type).unwrap_or(0.0);
        level_price(base, l.level, self.heroes.c.lord_k1, self.heroes.c.lord_k2)
    }

    /// The Hall of Lords button (0x5c0050): a ready hall of the kingdom,
    /// fewer than 3 lords present and an affordable lord.
    pub fn can_summon(&self, hall: Id) -> bool {
        let Some(h) = self.ents.get(&hall).filter(|h| h.alive && !h.in_build && h.has_class("hall_lords")) else { return false };
        let Some(k) = h.kingdom else { return false };
        let gold = self.treasury(Some(k));
        self.lords_present(k) < MAX_PRESENT && self.lord_offers(k).iter().any(|(_, p)| *p <= gold)
    }

    /// SummonSelectedLord 0x5c0400: spawn the lord at the hall's door with
    /// its saved state, set its lord id, pay. Instant.
    pub fn summon_lord(&mut self, hall: Id, mission: &str) -> Option<Id> {
        if !self.can_summon(hall) {
            return None;
        }
        let k = self.ents[&hall].kingdom?;
        let (_, price) = self.lord_offers(k).into_iter().find(|(m, _)| m.eq_ignore_ascii_case(mission))?;
        if self.treasury(Some(k)) < price {
            return None;
        }
        let rec = self.heroes.roster.get(mission)?.clone();
        let at = {
            let h = &self.ents[&hall];
            h.approach.or(h.door).unwrap_or(h.pos)
        };
        let id = self.spawn_unit_at(&rec.unit_type, at, Some(k), None)?;
        self.apply_lord(id, &rec);
        self.heroes.lord_ids.insert(id, rec.mission.clone());
        self.kingdoms.list[k].add(Treasure::Money, -price).ok()?;
        self.events.push(Event::LordCame(id));
        Some(id)
    }

    /// LordEntry apply 0x71fe80 (only when the raw type matches).
    fn apply_lord(&mut self, id: Id, rec: &LordRecord) {
        let Some(e) = self.ents.get_mut(&id) else { return };
        if !e.def.name.eq_ignore_ascii_case(&rec.unit_type) {
            return;
        }
        if let Ok(f) = postcard::from_bytes::<super::Fighter>(&rec.rpg) {
            if f.ready.len() == e.fighter.ready.len() {
                e.fighter = f;
            }
        }
        e.fighter.level.level = rec.level.max(1);
        e.fighter.level.exp = rec.exp.max(0.0);
        e.max_hp = rec.max_health.max(1.0);
        e.hp = e.max_hp;
        e.fighter.max_mana = rec.max_mana.max(0.0);
        e.fighter.mana = e.fighter.mana.min(e.fighter.max_mana);
        e.gold = rec.gold.max(0.0);
        if !rec.name.is_empty() {
            self.heroes.names.insert(id, rec.name.clone());
        }
    }

    /// LordEntry capture 0x71f6e0 of a unit, under `mission`.
    pub fn capture_lord(&self, id: Id, mission: &str) -> Option<LordRecord> {
        let e = self.ents.get(&id).or_else(|| self.heroes.graves.values().flatten().find(|e| e.id == id))?;
        Some(LordRecord {
            mission: mission.to_owned(),
            unit_type: e.def.name.clone(),
            name: self.heroes.names.get(&id).cloned().unwrap_or_default(),
            level: e.fighter.level.level,
            exp: e.fighter.level.exp,
            max_health: e.max_hp,
            max_mana: e.fighter.max_mana,
            gold: 0.0,
            actions: e.def.actions.iter().zip(&e.fighter.active).filter(|(_, on)| **on).map(|(a, _)| a.name.clone()).take(40).collect(),
            items: e.fighter.items.iter().map(|i| format!("{i:?}")).take(80).collect(),
            rpg: postcard::to_allocvec(&e.fighter).unwrap_or_default(),
        })
    }

    /// The LordsTransferWindow's candidates (0x61b7f0): living heroes of
    /// kingdom `k` that are not lords yet.
    pub fn lord_candidates(&self, k: usize) -> Vec<Id> {
        self.ents.values().filter(|e| e.alive && e.kingdom == Some(k) && e.def.hero && self.lord_id(e.id).is_none()).map(|e| e.id).collect()
    }

    /// The LordsTransferWindow's commit 0x62e1c0, for the campaign code:
    /// every living lord of kingdom `k` is captured again into `roster`
    /// under its lord id, then `selected` (if any) becomes this mission's
    /// lord. The caller stores `roster` in the profile.
    pub fn commit_lords(&self, k: usize, selected: Option<Id>, roster: &mut LordRoster) {
        let living: Vec<(Id, String)> = self.ents.values().filter(|e| e.alive && e.kingdom == Some(k)).filter_map(|e| self.lord_id(e.id).map(|l| (e.id, l.to_owned()))).collect();
        for (id, m) in living {
            if let Some(r) = self.capture_lord(id, &m) {
                roster.commit(r);
            }
        }
        if let Some(r) = selected.and_then(|s| self.capture_lord(s, &self.mission_name())) {
            roster.commit(r);
        }
    }

    /// Rename a unit (LordsTransferWindowRename on a hero).
    pub fn rename_unit(&mut self, id: Id, name: &str) {
        self.heroes.names.insert(id, name.to_owned());
    }

    /// The quant of these systems (before the units think).
    pub(super) fn heroes_quant(&mut self, now: i64) {
        self.loot_quant();
        self.unit_upgrade_quant();
        self.temp_action_quant();
        self.party_relays(now);
        self.party_quant();
    }

    /// A unit died (before its task is dropped): its CollectLoot or
    /// casting registration ends, it leaves its party's slots.
    pub(super) fn heroes_death(&mut self, id: Id) {
        let body = self.ents.get(&id).and_then(|e| e.unit.as_ref()).and_then(|u| u.task.as_ref()).map(|t| t.body.clone());
        match body {
            Some(Body::Loot { loot, .. }) => loot_stop(self, loot),
            Some(Body::Casting { tavern, .. }) => casting_stop(self, id, tavern),
            _ => {}
        }
        self.party_member_gone(id);
        // Event 0x6ad11c (Guild::UnitsList 0x4135c0): a guild member died.
        if let Some(h) = self.ents.get(&id).filter(|e| e.has_class("hero")).and_then(|e| e.home) {
            self.jailer_member_deleted(h);
        }
    }

    /// The player's commands of this module.
    pub(super) fn hero_command(&mut self, c: &super::Command) {
        use super::Command as C;
        let ok = match c {
            C::Resurrect { graveyard, hero, kingdom } => self.resurrect(*graveyard, *hero, *kingdom as usize),
            C::GatherParty { tavern } => self.gather_party(*tavern),
            C::AddPartyMember { tavern, hero } => self.add_party_member(*tavern, *hero),
            C::RemovePartyMember { tavern, hero } => self.remove_party_member(*tavern, *hero),
            C::ClearParty { tavern } => {
                self.clear_party(*tavern);
                true
            }
            C::RandomFillParty { tavern } => self.random_fill_party(*tavern) > 0,
            C::ApproveParty { tavern, ok } => self.approve_party(*tavern, *ok),
            C::DisbandParty { kingdom, party } => self.disband_party(*kingdom as usize, *party),
            C::SummonLord { hall, mission } => self.summon_lord(*hall, mission).is_some(),
            _ => true,
        };
        if !ok {
            self.events.push(Event::Message(format!("cannot: {c:?}")));
        }
    }
}
