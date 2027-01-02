//! Research and kingdom spells in the world (docs/gameplay.md §6.18-6.19).
//!
//! * Research: `InventAction` at a building queues an invention (price and
//!   time from `inventions.graphml`); the front of each building's queue
//!   steps by Inventor 0x478300 every quant and, when done, the invention
//!   counts for the whole kingdom [I].
//! * Spells: [`Command::Cast`](super::Command::Cast) runs what the local
//!   sender (0x5ada50: cooldown, cost multiplier) and SpellCastUserAction
//!   apply (0x5ad550: treasury check, cast 0x47f400, payment) do. The cast
//!   picks its targets with the filter 0x481ef0 and applies extortion
//!   (0x47f2f0), summons (0x47ef20 [U]), perks (0x66dfc0) and the health
//!   change 0x47ed40.

use std::collections::BTreeMap;

use m2_game::buildings::hire::research::inventor_step;
use m2_game::economy::trading::{CommodityKind, CommodityType};
use m2_game::economy::treasure::{Keeper, Kind as Treasure};
use m2_game::magic::{cast_price, game_seconds, health_change, Cooldowns, Spell, Target};
use m2_sim::combat::Health;
use m2_sim::loco::V2;
use serde::{Deserialize, Serialize};

use super::build::{Offer, OfferState};
use super::{Event, Id, Kind, World};

/// An invention being researched at a building.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Research {
    pub invention: String,
    /// Inventor progress 0..1 (+0x10).
    pub progress: f32,
}

/// The magic and research state the tick owns (saved). The inventions
/// done are `World::inventions`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MagicState {
    /// Research queues by building; only the front progresses.
    pub labs: BTreeMap<Id, Vec<Research>>,
    /// Spell cooldowns per kingdom (the CulldownManager is per scene, run
    /// by the local player; here each kingdom has its own [I]).
    pub cooldowns: Vec<Cooldowns>,
    /// Summoned units and the game ms they go away (UnitSpawn `liveTime`).
    pub summons: Vec<(Id, i64)>,
}

/// Why a cast did nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CastError {
    NoSpell,
    NotKnown,
    Cooldown,
    NoTarget,
    Gold,
}

/// Squared 2-D distance (0x4de4e0 compares squares).
/// 0x4de4e0's squared 2-D distance: the f32 coordinates subtracted and
/// squared in x87 registers (53-bit), not rounded [O].
fn d2_x87(a: V2, b: V2) -> f64 {
    let (dx, dy) = (a.x as f64 - b.x as f64, a.y as f64 - b.y as f64);
    dx * dx + dy * dy
}

fn d2(a: V2, b: V2) -> f32 {
    let (dx, dy) = (a.x - b.x, a.y - b.y);
    dx * dx + dy * dy
}

impl World {
    // ------------------------------------------------------------ research

    /// In research (0x644200) [O]: a global invention in any lab of the
    /// kingdom's (the Inventions SE queue), any other in `building`'s own
    /// queue (0x641e20 on its lab).
    fn in_research_at(&self, building: Id, name: &str) -> bool {
        let queued = |b: &Id| self.magic.labs.get(b).is_some_and(|q| q.iter().any(|r| r.invention.eq_ignore_ascii_case(name)));
        if self.invention_global(name) {
            let k = self.ents.get(&building).and_then(|e| e.kingdom);
            return self.magic.labs.keys().any(|b| self.ents.get(b).is_some_and(|e| e.kingdom == k) && queued(b));
        }
        queued(&building)
    }

    /// CheckInventionAction for `name` at `building`: hidden unless the
    /// building's shop sells the invention; hidden once invented [I];
    /// active when CanInvent 0x642170 passes (not invented, not in
    /// progress, the price in the treasury, every parent invented, the
    /// invention's building level at most the building's level).
    pub fn invent_offer(&self, building: Id, name: &str) -> OfferState {
        let Some(b) = self.ents.get(&building).filter(|b| b.alive) else { return OfferState::HIDDEN };
        let Some(k) = b.kingdom else { return OfferState::HIDDEN };
        let sold = self.seller_commodity(building, CommodityType::Inventions, |c| matches!(&c.kind, CommodityKind::Invention { invention, .. } if invention.eq_ignore_ascii_case(name)));
        let Some(i) = self.invention_db.find(name) else { return OfferState::HIDDEN };
        if sold.is_none() || self.invented_at(building, name) {
            return OfferState::HIDDEN;
        }
        let info = &self.invention_db.items[i];
        let parents = self.invention_db.parents[i].iter().all(|&p| self.invented_at(building, &self.invention_db.items[p].name));
        let level = info.building_level as i64 <= b.upgrade.unwrap_or(0) + 1;
        // The button check 0x602310 stops only a building under
        // construction (+0x74 set and 0x544400 false); an upgrading one
        // still researches [O; R r87-28336: Lightning Bolt active while
        // the guild upgraded].
        let constructing = b.in_build && b.upgrade.unwrap_or(0) == 0;
        let ok = !constructing && !self.in_research_at(building, name) && self.treasury(Some(k)) >= info.price && parents && level;
        OfferState { offer: if ok { Offer::Active } else { Offer::Inactive }, cost: Some(info.price) }
    }

    /// The research button's state action (0x6225a0 -> 0x602310): the
    /// seller's invention commodity looked up by 0x6019d0(3) must pass its
    /// vt+0x38 with the strict flag (0x444c50: the store filter of the
    /// table's type 1, then 0x58c8b0) [O], then [`Self::invent_offer`].
    /// Only the button asks the store: the Kingdom Bot's research step
    /// (0x673120: vt+0x30, then InventUserAction 0x634d20, which looks the
    /// commodity up by 0x58a8f0 and does not call vt+0x38) does not [O].
    pub fn invent_check(&self, building: Id, name: &str) -> OfferState {
        let shown = self
            .seller_commodity(building, CommodityType::Inventions, |c| matches!(&c.kind, CommodityKind::Invention { invention, .. } if invention.eq_ignore_ascii_case(name)))
            .is_some_and(|c| self.invention_commodity_shown(c));
        if !shown {
            return OfferState::HIDDEN;
        }
        self.invent_offer(building, name)
    }

    /// The invention could be researched at `building` but for the money:
    /// 0x644990 (CanInvent 0x642170 without the treasury: not invented, not
    /// in research, every parent invented, the building level). The shop's
    /// invention list (0x58bfe0(3, 1) -> 0x58a000) keeps only the
    /// commodities whose CommodityInvention vt+0x30 (0x444ef0) passes this,
    /// and the Kingdom Bot's research step draws from that list [O].
    /// Unlike CanInvent, an invention of the building's current level
    /// (`level == upgrade + 1`) waits while the building is upgrading
    /// (0x544400: in_build with an upgrade index above 0; 0x644a8e) [O,
    /// REA instructions ev_53590bfd…].
    pub fn invent_available(&self, building: Id, name: &str) -> bool {
        let Some(b) = self.ents.get(&building).filter(|b| b.alive) else { return false };
        if b.kingdom.is_none() {
            return false;
        }
        let Some(i) = self.invention_db.find(name) else { return false };
        if self.invented_at(building, name) || self.in_research_at(building, name) {
            return false;
        }
        let info = &self.invention_db.items[i];
        if !self.invention_db.parents[i].iter().all(|&p| self.invented_at(building, &self.invention_db.items[p].name)) {
            return false;
        }
        let (level, next) = (info.building_level as i64, b.upgrade.unwrap_or(0) + 1);
        let upgrading = b.in_build && b.upgrade.unwrap_or(0) > 0;
        level < next || level == next && !upgrading
    }

    /// InventAction: pay the price and queue the research at the building.
    pub fn order_research(&mut self, building: Id, name: &str) -> bool {
        let st = self.invent_offer(building, name);
        if st.offer != Offer::Active {
            return false;
        }
        let k = self.ents[&building].kingdom.unwrap();
        if self.kingdoms.list[k].add(Treasure::Money, -st.cost.unwrap_or(0.0)).is_err() {
            return false;
        }
        let i = self.invention_db.find(name).unwrap();
        let name = self.invention_db.items[i].name.clone();
        self.magic.labs.entry(building).or_default().push(Research { invention: name, progress: 0.0 });
        true
    }

    /// The research quant (Laboratory 0x642b50): the front of every queue
    /// steps; a done invention goes to the building's own lab list and the
    /// kingdom's record. A queue or lab list of a destroyed building is
    /// dropped [I].
    pub(super) fn research(&mut self, delta: f32) {
        if !self.lab_inventions.is_empty() {
            let ents = &self.ents;
            self.lab_inventions.retain(|b, _| ents.get(b).is_some_and(|e| e.alive));
        }
        let ids: Vec<Id> = self.magic.labs.keys().copied().collect();
        for b in ids {
            let k = match self.ents.get(&b) {
                Some(e) if e.alive => e.kingdom,
                _ => {
                    self.magic.labs.remove(&b);
                    continue;
                }
            };
            let q = self.magic.labs.get_mut(&b).unwrap();
            let Some(f) = q.first_mut() else {
                self.magic.labs.remove(&b);
                continue;
            };
            let time = self.invention_db.find(&f.invention).map_or(0.0, |i| self.invention_db.items[i].time);
            f.progress = inventor_step(f.progress, delta, time);
            if f.progress < 1.0 {
                continue;
            }
            let done = q.remove(0);
            if q.is_empty() {
                self.magic.labs.remove(&b);
            }
            if k.is_some() {
                self.invent_at(b, &done.invention);
            }
            self.events.push(Event::Invented { name: done.invention, building: b });
        }
    }

    // -------------------------------------------------------------- spells

    /// A spell the kingdom can cast: its invention researched, and the
    /// `BuildingCount` met by finished buildings [I].
    pub fn spell_known(&self, k: usize, s: &Spell) -> bool {
        s.invention.as_ref().is_none_or(|i| self.invented(k, i)) && s.building_count.as_ref().is_none_or(|(b, n)| self.owned(k, b).filter(|e| !e.in_build).count() as i32 >= *n)
    }

    /// The spells of the magic panel: the kingdom's SpellBook in its order
    /// (0x5bf3c0 passes kingdom +0x20 to the fill 0x5beeb0), rows for the
    /// spells with an `icon` that are not `special` (those go to 0x5bdd10)
    /// [O]; still known as [`World::spell_known`] has it [I].
    pub fn spell_list(&self, k: usize) -> Vec<&Spell> {
        self.spell_book(k).iter().filter_map(|n| self.spells.get(n)).filter(|s| !s.icon.is_empty() && !s.special && self.spell_known(k, s)).collect()
    }

    /// Event 0x6ad10c (a building of `k` gone: death notify 0xc, 0x542db0)
    /// -> 0x654d10 -> 0x4dd5f0 [O, REA kai-decomp / rest-b]: each spell of
    /// the researched part of the book stays when the table has no such
    /// spell or it has no invention, or when 0x4dcdc0 finds a building
    /// keeping it: the invention's DB record (0x4793c0 over
    /// inventions.graphml) names the building (+0x20), and 0x4dcc10 wants a
    /// building of that raw, not removed (+0xb4 bit 8) and without the
    /// Building's +0x4c (set by the death notify), whose laboratory has it
    /// invented (IsInvented 0x644570). An invention the DB lacks drops the
    /// spell. No kingdom test: any kingdom's building keeps it. A
    /// cleric's magic_ressurect (DB building guild_priest) goes at the
    /// first building loss [R run r62-23120].
    pub fn prune_spell_book(&mut self, k: usize) {
        let Some(book) = self.spell_books.get(&k) else { return };
        let keep: Vec<String> = book
            .iter()
            .filter(|n| {
                let Some(inv) = self.spells.get(n).and_then(|s| s.invention.clone()) else { return true };
                let Some(i) = self.invention_db.find(&inv) else { return false };
                let raw = &self.invention_db.items[i].building;
                self.ents.values().any(|b| b.alive && b.kind == super::Kind::Building && b.def.name.eq_ignore_ascii_case(raw) && self.invented_at(b.id, &inv))
            })
            .cloned()
            .collect();
        self.spell_books.insert(k, keep);
    }

    /// The kingdom's SpellBook (kingdom +0x20, StackArray<tag,50>) that the
    /// bot's spell step 0x6745c0 draws from [O]: the regalia
    /// (`player.regal_artefact`, 0x6dd0c0 -> 0x4dd3d0) and, from the
    /// research event 0x6ad168 (handler 0x654d10 -> 0x4dd4a0), every spell
    /// whose `invention` is the researched one; 0x4dd5f0 drops spells again
    /// on the 0x6ad10c event. The game bot's casts in tr-32476 cost 250
    /// (lightning/heal/roots/recon) or 0, so researched spells are in the
    /// list [R]. The SpellBook ctor 0x4dd2b0 -> 0x4dd1d0 first adds every
    /// table spell whose `icon` (+0x24; the loader 0x480b00 reads the
    /// string at 0x888b5c, "icon", ev_f47a980c...) is empty or that has no
    /// `invention` (+0x40), unless it is `special` (+0x130) [O]: in the base
    /// table that is only `magic_black_wizard_spell`, the one entry of the
    /// game bot's book before any research [R s2-28620]. The list keeps the
    /// order of addition; the port takes those, then the regalia, then the
    /// researched spells in the table's order [I].
    pub fn spell_book(&self, k: usize) -> Vec<String> {
        let mut v: Vec<String> = self
            .spells
            .spells
            .iter()
            .filter(|s| (s.icon.is_empty() || s.invention.is_none()) && !s.special)
            .map(|s| s.name.clone())
            .collect();
        for r in self.script.regal.get(&k).into_iter().flatten() {
            if !v.iter().any(|x| x.eq_ignore_ascii_case(r)) {
                v.push(r.clone());
            }
        }
        for s in self.spell_books.get(&k).into_iter().flatten() {
            if !v.iter().any(|x| x.eq_ignore_ascii_case(s)) {
                v.push(s.clone());
            }
        }
        v
    }

    /// The kingdom's cooldowns.
    pub fn cooldowns(&self, k: usize) -> Option<&Cooldowns> {
        self.magic.cooldowns.get(k)
    }

    /// The cooldown clock: f32 seconds ([`game_seconds`]).
    pub fn now_s(&self) -> f32 {
        game_seconds(self.now())
    }

    /// The relation code 0x42a650 gives: 3 own kingdom, 1 at war, else 0
    /// ([I] the codes of allies and neutrals).
    fn relation(&self, k: usize, other: Option<usize>) -> u8 {
        match other {
            Some(o) if o == k => 3,
            Some(o) if self.war.get(k).and_then(|r| r.get(o)).copied().unwrap_or(false) => 1,
            _ => 0,
        }
    }

    /// The target filter 0x481ef0 [O]: the `fliter` classes, alive (for
    /// `grave` a dead unit whose UnitDeath names a grave and stands in
    /// phase 4, 5 or 6, 0x481d60), not in the caster's fog, not inside a
    /// building, then the relation the target kind needs.
    pub fn spell_target_ok(&self, k: usize, s: &Spell, id: Id) -> bool {
        let Some(e) = self.ents.get(&id) else { return false };
        if !s.filter.is_empty() && !s.filter.iter().any(|c| e.has_class(c)) {
            return false;
        }
        if s.target == Target::Grave {
            if e.alive || !e.def.death.grave || !matches!(self.death_phase(id), Some(4..=6)) {
                return false;
            }
        } else if !e.alive {
            return false;
        }
        if self.fog.as_ref().is_some_and(|f| f.fogged(k, e.pos.x, e.pos.y)) || e.inside.is_some() {
            return false;
        }
        if s.target == Target::Any {
            return true;
        }
        if e.kingdom.is_none() {
            return false;
        }
        let r = self.relation(k, e.kingdom);
        match s.target {
            Target::Enemy => r == 1,
            Target::Friend | Target::Grave => r == 2 || r == 3,
            Target::Caster => r == 3,
            Target::Any => true,
        }
    }

    /// The targets: with an area, everything passing the filter within
    /// `area` of the point (0x482050; [U] 2-D distance, inclusive); else
    /// the entity under the cursor when it passes (PointSpellWand 0x6582a0).
    pub fn spell_targets(&self, k: usize, s: &Spell, at: V2, picked: Option<Id>) -> Vec<Id> {
        if s.area > f32::EPSILON {
            let r2 = s.area * s.area;
            self.ents.values().filter(|e| d2(e.pos, at) <= r2).map(|e| e.id).filter(|&id| self.spell_target_ok(k, s, id)).collect()
        } else {
            picked.filter(|&id| self.spell_target_ok(k, s, id)).into_iter().collect()
        }
    }

    /// 0x4de790: the cost multiplier at a point, from the nearest finished
    /// building of the kingdom with a `cost_dependees` class (CostCache
    /// 0x4de800) at its squared distance [O].
    pub fn spell_multiplier(&self, k: usize, s: &Spell, at: V2) -> f32 {
        if s.dependees.is_empty() {
            return 1.0;
        }
        let near = self
            .ents
            .values()
            .filter(|e| e.kind == Kind::Building && e.alive && !e.in_build && e.kingdom == Some(k) && s.dependees.iter().any(|c| e.has_class(c)))
            .map(|e| d2_x87(e.pos, at))
            .fold(None, |m: Option<f64>, d| Some(m.map_or(d, |m| if d < m { d } else { m })));
        // The nearest's distance stays unrounded until it is passed on as
        // an f32 (0x4de4e0 returns ST0; 0x4de790 stores it as a float) [O].
        self.spells.cost_multiplier(near.map(|d| d as f32))
    }

    /// The price a cast at `at` would cost now.
    pub fn spell_price(&self, k: usize, s: &Spell, at: V2) -> f32 {
        cast_price(s, self.spell_multiplier(k, s, at))
    }

    /// The point an instant spell is cast at: the kingdom's castle [I].
    pub fn caster_point(&self, k: usize) -> V2 {
        self.ents.values().find(|e| e.alive && e.kingdom == Some(k) && e.has_class("castle")).map_or(V2::new(0.0, 0.0), |e| e.pos)
    }

    /// Cast `name` for kingdom `k` at `at`, on `picked` (the entity under
    /// the cursor).
    pub fn cast(&mut self, k: usize, name: &str, at: V2, picked: Option<Id>) -> Result<(), CastError> {
        let s = self.spells.get(name).cloned().ok_or(CastError::NoSpell)?;
        if k >= self.kingdoms.list.len() {
            return Err(CastError::NoSpell);
        }
        if !self.spell_known(k, &s) || s.invention.is_some() && !self.spell_book(k).iter().any(|n| n.eq_ignore_ascii_case(name)) {
            return Err(CastError::NotKnown);
        }
        let now_s = self.now_s();
        if self.magic.cooldowns.len() <= k {
            self.magic.cooldowns.resize(k + 1, Cooldowns::default());
        }
        // The wand is usable only with the cooldown run out (0x65bc90).
        if !self.magic.cooldowns[k].ready(&s, now_s) {
            return Err(CastError::Cooldown);
        }
        let at = if s.instant { self.caster_point(k) } else { at };
        // A point spell snaps to its target (0x6582a0).
        let at = if s.area <= f32::EPSILON && s.target != Target::Any { picked.and_then(|p| self.ents.get(&p)).map_or(at, |e| e.pos) } else { at };
        let targets = if s.target == Target::Any && s.area <= f32::EPSILON { Vec::new() } else { self.spell_targets(k, &s, at, picked) };
        // Can-cast 0x480a00 [O].
        let can = if s.spawn.is_some() {
            self.walkable(at)
        } else if s.target == Target::Any {
            true
        } else {
            !targets.is_empty() && self.treasury(Some(k)) >= s.cost as f32
        };
        if !can {
            return Err(if s.spawn.is_none() && targets.is_empty() { CastError::NoTarget } else { CastError::Gold });
        }
        // The sender (0x5ada50): cooldown, then the multiplier.
        self.magic.cooldowns[k].start(&s, now_s);
        let price = self.spell_price(k, &s, at);
        // Apply 0x5ad550: refused when the treasury is below the price.
        if self.treasury(Some(k)) < price {
            return Err(CastError::Gold);
        }
        self.cast_effects(k, &s, at, &targets);
        let _ = self.kingdoms.list[k].add(Treasure::Money, -price);
        self.events.push(Event::SpellCast { kingdom: k, spell: s.name.clone() });
        self.script.last_spell = Some(s.name.clone());
        self.events.push(Event::SpellFx { spell: s.name.clone(), at, targets: targets.clone() });
        Ok(())
    }

    /// 0x47f400: extortion, summon, then per target the perk and the
    /// health change.
    pub(super) fn cast_effects(&mut self, k: usize, s: &Spell, at: V2, targets: &[Id]) {
        if let Some(f) = m2_game::economy::duty::extortion_fraction(s.percent) {
            self.extort(k, f, targets);
        }
        if let Some(raw) = &s.spawn {
            if let Some(id) = self.spawn_unit_at(raw, at, Some(k), None) {
                let until = self.now() + (s.live_time as f64 * 1000.0) as i64;
                self.magic.summons.push((id, until));
            }
        }
        if s.bld_money_percent > f32::EPSILON && s.cooldown > f32::EPSILON {
            // 0x656860 (building income boost for the cooldown) [U].
            self.events.push(Event::Unsupported("BldMoneyPercentMulti spell block".into()));
        }
        let now = self.now();
        let mut dead = Vec::new();
        for &t in targets {
            let Some(e) = self.ents.get_mut(&t) else { continue };
            if let Some(p) = &s.perk {
                if e.fighter.rpg.is_some() {
                    self.add_perk(t, p, now);
                }
            }
            let Some(e) = self.ents.get_mut(&t) else { continue };
            if s.strength.abs() > f32::EPSILON && e.alive && e.inside.is_none() {
                // Buildings carry an RPG module in the game; without one
                // here their defence is 0 [I].
                let def = Some(e.fighter.rpg.as_ref().map_or(0.0, |r| r.defence(s.channel)));
                let d = health_change(s.strength, def);
                let old = e.hp;
                if ((d + old) - old).abs() >= 1e-5 {
                    let mut h = Health { value: e.hp, min: 0.0, max: e.max_hp, locked: false };
                    h.add(d);
                    e.hp = h.value;
                    if e.hp <= 0.0 {
                        dead.push(t);
                    }
                }
            }
        }
        if s.perk.is_some() {
            for &t in targets {
                self.perk_locks(t, now);
            }
        }
        for t in dead {
            self.kill(t, None);
        }
    }

    /// Extortion (0x47f2f0): the tax accounts (gold) of the kingdom's
    /// buildings among the targets, castles excepted, are taken; when the
    /// castle is among them, `m - fraction * m` reaches the treasury
    /// ([I] own buildings only, the account is `Ent::gold`).
    fn extort(&mut self, k: usize, fraction: f32, targets: &[Id]) {
        let mut sum = 0.0f32;
        let mut castle = false;
        for &t in targets {
            let Some(e) = self.ents.get_mut(&t) else { continue };
            if e.kind != Kind::Building || e.kingdom != Some(k) || !e.alive {
                continue;
            }
            if e.has_class("castle") {
                castle = true;
                continue;
            }
            sum = (sum as f64 + e.gold as f64) as f32;
            e.gold = 0.0;
        }
        if castle && sum > 0.0 {
            let pay = (sum as f64 - (fraction as f64 * sum as f64) as f32 as f64) as f32;
            let _ = self.kingdoms.list[k].add(Treasure::Money, pay);
        }
    }

    /// Summons whose `liveTime` ran out go away [I].
    pub(super) fn summons(&mut self, now: i64) {
        let (gone, keep): (Vec<_>, Vec<_>) = std::mem::take(&mut self.magic.summons).into_iter().partition(|&(id, until)| now >= until || !self.ents.get(&id).is_some_and(|e| e.alive));
        self.magic.summons = keep;
        for (id, _) in gone {
            self.kill(id, None);
        }
    }
}
