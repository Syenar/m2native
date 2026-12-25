//! The Kingdom Bot (`Game::KingdomAI`, quant 0x674a00) driving a port
//! world through the player's commands: the game's console-only bot
//! (`m2KingdomAI 1`), which never runs in shipped play. Its decisions and
//! draws are m2-game's `buildings::guards::kingdom_ai` (the non-synced
//! `xRnd::std` generator [O]); this file binds them to the world. The bot
//! lives outside the world, as the game keeps it outside the saved state
//! [I: the scene extender is not saved], so it changes no saved layout.
//!
//! Used by the headless autoplay when `M2_KINGDOM_AI` is set (its value,
//! if a number, is `m2KingdomAIDelay`; default 2 s), to rehearse a real
//! game run driven with `m2KingdomAI 1` (tools/oracle exec.js).

use m2_game::buildings::guards::kingdom_ai::{self as kai, BuildItemKind, KingdomAi, KingdomAiSettings, KingdomAiWorld, OwnBuildingCounts, PartyStep};
use m2_game::buildings::guards::EntityId;
use m2_game::economy::trading::{CommodityKind, CommodityType};
use m2_game::magic::Target;
use m2_sim::loco::V2;
use m2_sim::num::Lcg;

use crate::world::build::Offer;
use crate::world::{Command, Id, Kind, World};

/// The bot and its generator (`xRnd::std`, own state).
pub struct KingdomBot {
    ai: KingdomAi,
    rng: Lcg,
    settings: KingdomAiSettings,
    /// The placer callback's last fill (KingdomAI +0x18, filled by
    /// 0x4a0af0 on the normal branch only): the building it places.
    placer: Option<String>,
    /// `kaifix` (tools/oracle exec.js): the special branch fills the
    /// placer with its own pick first.
    pub fixed_placer: bool,
}

impl KingdomBot {
    pub fn new(delay: f32, seed: u32) -> Self {
        KingdomBot { ai: KingdomAi::new(), rng: Lcg::new(seed), settings: KingdomAiSettings { enabled: true, delay, camera_move: false }, placer: None, fixed_placer: false }
    }

    /// From `M2_KINGDOM_AI`, when set.
    pub fn from_env() -> Option<Self> {
        let v = std::env::var("M2_KINGDOM_AI").ok()?;
        let delay = v.trim().parse::<f32>().ok().filter(|d| *d > 0.0).unwrap_or(kai::KINGDOM_AI_DELAY_DEFAULT);
        let mut b = KingdomBot::new(delay, 1);
        b.fixed_placer = std::env::var("M2_KINGDOM_AI_PLACER").is_ok_and(|v| v == "fixed");
        Some(b)
    }

    /// One scene quant: the commands the bot's action gave (at most one
    /// decision per call).
    pub fn quant(&mut self, w: &mut World) -> Vec<Command> {
        let now = w.now();
        // Message boxes and cut-scenes are closed as record_quests.js
        // (CLOSE_BOXES) closes them in a real run.
        let mut out = Vec::new();
        if w.mission.messages_open() > 0 || !w.script.boxes.is_empty() {
            out.push(Command::CloseMessage);
        }
        if w.script.cinematic.as_ref().is_some_and(|c| !c.skipping) {
            out.push(Command::SkipCinematic);
        }
        let mut a = Bind { w, out, placer: &mut self.placer, fixed: self.fixed_placer };
        self.ai.quant(now, &self.settings, &mut self.rng, &mut a);
        a.out
    }
}

struct Bind<'a> {
    w: &'a mut World,
    out: Vec<Command>,
    placer: &'a mut Option<String>,
    fixed: bool,
}

fn tagged(w: &World, id: Id, tag: &str) -> bool {
    w.ents.get(&id).is_some_and(|e| e.has_class(tag) || e.def.name.to_ascii_lowercase().contains(tag))
}

impl Bind<'_> {
    fn k(&self) -> Option<usize> {
        self.w.player
    }

    fn counts(&self, k: usize) -> OwnBuildingCounts {
        let mut c = OwnBuildingCounts::default();
        for e in self.w.ents.values().filter(|e| e.alive && e.kind == Kind::Building && e.kingdom == Some(k)) {
            let id = e.id;
            c.markets += tagged(self.w, id, "market") as u32;
            c.taverns += tagged(self.w, id, "tavern") as u32;
            c.smithies += (tagged(self.w, id, "smithy") || tagged(self.w, id, "blacksmith")) as u32;
            c.guilds += tagged(self.w, id, "guild") as u32;
            c.towers += (tagged(self.w, id, "tower_guard") || tagged(self.w, id, "tower_magic")) as u32;
        }
        c
    }

    /// A free site for `raw` the kingdom sees (0x672a50 searches the map
    /// zones whose id ends in `@<kind>` [O]; free and visible are [I]).
    /// 0x672a50 [O, REA CLI instructions ev_f6b980b6…, exe-decomp]: the
    /// first zone of the zone manager (the port's sites, by name [I])
    /// whose centre passes the fog test and whose id has an `@`; the part
    /// after the last `@` matches when it equals the building's raw name,
    /// when the entity has no extender of index 0x43a780, or when that
    /// extender's tag set holds it (0x571e00; the classes here [I]). The
    /// result is the zone's centre. Whether a building already stands
    /// there is not tested.
    fn site_for(&self, k: usize, raw: &str, classes: &[String]) -> Option<V2> {
        self.w.sites().into_iter().find_map(|(n, z)| {
            let kind = n.rsplit('@').next().unwrap_or("");
            let fits = raw.eq_ignore_ascii_case(kind) || classes.iter().any(|c| c.eq_ignore_ascii_case(kind));
            let seen = !self.w.fog.as_ref().is_some_and(|f| f.fogged(k, z.center.x, z.center.y));
            (fits && seen).then_some(z.center)
        })
    }

    fn rand_point(&self, rng: &mut Lcg) -> V2 {
        let c = self.w.clip_world;
        let p = kai::random_map_position(c, rng);
        V2::new(p[0], p[1])
    }
}

impl KingdomAiWorld for Bind<'_> {
    type Building = Id;

    fn game_mode(&self) -> bool {
        true
    }

    fn multiplayer_without_service(&self) -> bool {
        false
    }

    fn bind_local_kingdom(&mut self) -> bool {
        self.k().is_some()
    }

    /// The scene building list in order; the port's id order stands in
    /// for it [I].
    fn own_buildings(&self) -> Vec<Id> {
        let Some(k) = self.k() else { return Vec::new() };
        self.w.ents.values().filter(|e| e.alive && e.kind == Kind::Building && e.kingdom == Some(k)).map(|e| e.id).collect()
    }

    fn place_building(&mut self, b: Id, rng: &mut Lcg) -> bool {
        let Some(k) = self.k() else { return false };
        let Some(castle) = self.w.ents.get(&b).filter(|e| e.has_class("castle")).map(|e| (e.id, e.pos)) else { return false };
        let Some(shop) = self.w.shops.by_entity(&self.w.ents[&b].def.name) else { return false };
        let raws: Vec<String> = shop
            .list(CommodityType::Buildings)
            .iter()
            .filter_map(|c| match &c.kind {
                CommodityKind::Building { entity, .. } => Some(entity.clone()),
                _ => None,
            })
            .collect();
        let vfs = self.w.vfs.clone();
        // 0x673e00 tests the building entity's flag mask (+0x28) for the
        // eTag 0xabf2e0 (0x4c9270), registered as `need_special_zone`
        // by the static initialiser at 0x85e610 [O]; the defs carry it
        // as `{Flags "need_special_zone"}` (the temple guilds, trade
        // posts, temple_arch_hero, unique_fatherfrost_temple) [O].
        let defs: Vec<_> = raws.iter().map(|r| self.w.defs.get(&vfs, r)).collect();
        let specials: Vec<bool> = defs.iter().map(|d| d.as_ref().is_some_and(|d| d.has_flag("need_special_zone"))).collect();
        let classes: Vec<Vec<String>> = defs.iter().map(|d| d.as_ref().map(|d| d.classes.clone()).unwrap_or_default()).collect();
        let item = |r: &str, special: bool| {
            let r = r.to_ascii_lowercase();
            BuildItemKind {
                needs_special_place: special,
                market: r.contains("market"),
                tavern: r.contains("tavern"),
                smithy: r.contains("smithy") || r.contains("blacksmith"),
                guild: r.starts_with("guild"),
                tower: r.contains("tower_guard") || r.contains("tower_magic"),
            }
        };
        let items: Vec<BuildItemKind> = raws.iter().zip(&specials).map(|(r, &sp)| item(r, sp)).collect();
        let counts = self.counts(k);
        let Some(i) = kai::pick_build_item(&items, &counts, rng, |i| self.site_for(k, &raws[i], &classes[i]).is_some()) else { return false };
        let raw = raws[i].clone();
        // The build check 0x603330 == 2: the castle offers it now.
        if std::env::var_os("M2_SIEGE_DEBUG").is_some() {
            eprintln!("  pick {raw} of {raws:?} counts {counts:?} offer {:?}", self.w.build_offer(castle.0, &raw));
        }
        if self.w.build_offer(castle.0, &raw).offer != Offer::Active {
            return false;
        }
        if items[i].needs_special_place {
            // 0x673e00's special branch: 0x672a50 finds the site, then the
            // placer callback (vt 0x88bc44 slot 1, 0x4a0b30) runs WITHOUT
            // the 0x4a0af0 fill [O]. Its fields are the last normal pick's:
            // that building (+0x10), its cost (+0xc) and kingdom; before
            // any normal pick its descriptor (+8) is null and the callback
            // reads through it [O] (the game's fault handling there [I]).
            // It returns 1 either way.
            let Some(p) = self.site_for(k, &raw, &classes[i]) else { return true };
            if self.fixed {
                *self.placer = Some(raw.clone());
            }
            let Some(placed) = self.placer.clone() else { return true };
            if self.w.build_offer(castle.0, &placed).offer != Offer::Active {
                return true;
            }
            let (fx, fy) = unit(castle.1.x - p.x, castle.1.y - p.y);
            self.out.push(Command::Build { seller: castle.0, raw: placed, x: p.x, y: p.y, fx, fy });
            return true;
        }
        *self.placer = Some(raw.clone());
        // The place finder 0x6852a0 from the castle (remoutness 5, queue B,
        // no turn [O, exe-decomp 0x673e00 / 0x6859b0 / 0x684e00]): the
        // shuffled spiral table, 25 cells a quant, then the placer builds.
        self.out.push(Command::BotPlace { seller: castle.0, raw });
        true
    }

    /// Research step 0x673120 [O]: the building's invention list as
    /// 0x58bfe0(3, 1) rebuilds it (0x58a000: only commodities whose vt+0x30
    /// 0x444ef0 passes with flag 1, i.e. inventable but for the money,
    /// `World::invent_available`), one draw, then vt+0x30 with flag 0 (the
    /// full check) before InventAction. The port drew over the whole shop
    /// list, invented and level-locked entries included, so most draws
    /// missed: 16 researches in 886 s on 12_trade_posts against the
    /// game's 45 (tr-32476) [R].
    fn research(&mut self, b: Id, rng: &mut Lcg) -> bool {
        let Some(shop) = self.w.ents.get(&b).and_then(|e| self.w.shops.by_entity(&e.def.name)) else { return false };
        let list: Vec<String> = shop.list(CommodityType::Inventions).iter().map(|c| c.name.clone()).filter(|n| self.w.invent_available(b, n)).collect();
        let Some(i) = kai::pick_index(list.len(), rng) else { return false };
        if self.w.invent_offer(b, &list[i]).offer != Offer::Active {
            return false;
        }
        self.out.push(Command::Invent { building: b, invention: list[i].clone() });
        true
    }

    /// 0x672de0 [O, exe-decomp]: own graveyards (a GraveExtender) in the
    /// scene's list order (id order here [I]); for each, its kingdom's dead
    /// heroes in list order (GraveManager 0x5a4870); the first whose price
    /// is below the gold (strict) and whose type an own building still
    /// takes (0x5a51f0) is raised by RessurectHeroUserAction.
    fn resurrect(&mut self) -> bool {
        let Some(k) = self.k() else { return false };
        let gold = self.w.treasury(Some(k));
        let graves: Vec<Id> = self.w.ents.values().filter(|e| e.alive && e.def.grave && e.kingdom == Some(k)).map(|e| e.id).collect();
        let dead: Vec<(Id, String, f32)> = self.w.dead_heroes(k).iter().map(|e| (e.id, e.def.name.clone(), self.w.resurrect_price(e))).collect();
        let homes: Vec<Id> = self.w.ents.values().filter(|e| e.alive && e.kind == Kind::Building && e.kingdom == Some(k)).map(|e| e.id).collect();
        let pick = kai::pick_resurrection(
            &graves,
            |_| (0..dead.len()).collect(),
            |i| dead[i].2,
            gold,
            |i| homes.iter().any(|&b| self.w.sells_unit(b, &dead[i].1)),
        );
        let Some((graveyard, i)) = pick else { return false };
        self.out.push(Command::Resurrect { graveyard, hero: dead[i].0, kingdom: k as u8 });
        true
    }

    fn recruit(&mut self, b: Id, rng: &mut Lcg) -> bool {
        let Some(shop) = self.w.ents.get(&b).and_then(|e| self.w.shops.by_entity(&e.def.name)) else { return false };
        let list: Vec<String> = shop
            .list(CommodityType::Units)
            .iter()
            .filter_map(|c| match &c.kind {
                CommodityKind::Unit { .. } => Some(c.name.clone()),
                _ => None,
            })
            .collect();
        let Some(i) = kai::pick_index(list.len(), rng) else { return false };
        if self.w.hire_offer(b, &list[i]).offer != Offer::Active {
            return false;
        }
        self.out.push(Command::Hire { guild: b, raw: list[i].clone() });
        true
    }

    fn upgrade(&mut self, b: Id) -> bool {
        if self.w.upgrade_offer(b).offer != Offer::Active {
            return false;
        }
        self.out.push(Command::Upgrade { building: b });
        true
    }

    fn flag(&mut self, rng: &mut Lcg) -> bool {
        let Some(k) = self.k() else { return false };
        let gold = self.w.treasury(Some(k));
        let Some(kind) = kai::pick_flag(gold, rng) else { return false };
        // The reward slot is the kingdom's `defflagcosts[type]` (+0x4053c +
        // 4 * type); a change goes out as ChangeFlagDefCostUserAction
        // (0x656410 → execute 0x6572c0) before the flag, and the flag
        // takes the slot [O, exe-decomp 0x674060 / 0x674320 / 0x6726d0].
        let ty = kind.type_id() as usize;
        let slot = self.w.kingdoms.list.get(k).map_or(0.0, |kd| kd.flag_costs[ty]);
        let reward = match kai::flag_reward_update(slot, gold) {
            Some(r) => {
                self.out.push(Command::FlagCost { kind: ty as u8, value: r });
                r
            }
            None => slot,
        };
        let ents = unit_observer(self.w);
        let target = match kind {
            kai::FlagKind::Attack => kai::attack_flag_target(&ents, |e| if crate::world::ai::at_war(self.w, Some(k), self.w.ents[&e].kingdom) { 1 } else { 0 }, |e| !self.w.fog.as_ref().is_some_and(|f| f.fogged(k, self.w.ents[&e].pos.x, self.w.ents[&e].pos.y))),
            kai::FlagKind::Defence => kai::defence_flag_target(&ents, |e| if self.w.ents[&e].kingdom == Some(k) { 3 } else { 0 }),
            kai::FlagKind::Explore => None,
        };
        if kind != kai::FlagKind::Explore && target.is_none() {
            return false;
        }
        let p = self.rand_point(rng);
        let at = target.and_then(|t| self.w.ents.get(&t)).map_or(p, |e| e.pos);
        self.out.push(Command::Flag { kind: kind.type_id() as u8, x: at.x, y: at.y, target, reward });
        true
    }

    /// Spell step 0x6745c0 [O]: one draw over the kingdom's SpellBook
    /// (kingdom +0x20, a StackArray of 50 tags: count +0x24, items +0x28),
    /// then the spell of that tag (0x4dd320); see [`World::spell_book`].
    /// Adders: 0x4dd3d0 (the `player.regal_artefact` atom 0x6dd0c0, the
    /// mission `spellbook` reader 0x4dd6c0, the level start 0x4556d0) and
    /// 0x4dd4a0 (research: the spells of the invention). It is not every
    /// spell without an invention: the port drew over all of them and cast
    /// the shipped monster spells (magic_black_wizard_spell on its own
    /// tavern ring killed 30 heroes at once). The book starts with the
    /// ctor's default entries (only magic_black_wizard_spell in the base
    /// game, s1-28984 and s2-28620 [R]); the game draws it too but never
    /// casts it, as it has no icon. The mission `spellbook` and the
    /// level-start part are not modelled.
    fn cast_spell(&mut self, rng: &mut Lcg) -> bool {
        let Some(k) = self.k() else { return false };
        let list = self.w.spell_book(k);
        let Some(i) = kai::pick_index(list.len(), rng) else { return false };
        let Some(s) = self.w.spells.spells.iter().find(|s| s.name.eq_ignore_ascii_case(&list[i])) else { return false };
        // 0x6745c0 casts only a spell whose `icon` (+0x24) is set; the
        // book's default magic_black_wizard_spell has none, so drawing it
        // ends the step without a cast (return 0) [O].
        if s.icon.is_empty() {
            return false;
        }
        if !self.w.spell_known(k, s) {
            return false;
        }
        let (name, target, area) = (s.name.clone(), s.target, s.area);
        let (at, t) = if area > 0.0 {
            (self.rand_point(rng), None)
        } else {
            let want_enemy = matches!(target, Target::Enemy);
            let s = &self.w.spells.spells.iter().find(|s| s.name == name).cloned();
            let Some(s) = s else { return false };
            let Some(e) = self.w.ents.values().filter(|e| e.alive && e.is_unit()).find(|e| self.w.spell_target_ok(k, s, e.id) && (want_enemy != (e.kingdom == Some(k)))) else { return false };
            (e.pos, Some(e.id))
        };
        self.out.push(Command::Cast { kingdom: k as u8, spell: name, x: at.x, y: at.y, target: t });
        true
    }

    fn party_start(&mut self, b: Id) -> Option<EntityId> {
        if !tagged(self.w, b, "tavern") {
            return None;
        }
        self.out.push(Command::GatherParty { tavern: b });
        Some(b as EntityId)
    }

    /// 0x673550 [O]: while the tavern still gathers (0x4f5e10: casting on
    /// and a rank slot empty) "Added heroes to party": RandomFill
    /// (0x5b5010) and keep the tavern; otherwise "Party is full": approve
    /// (0x5b46d0 applies the approve action with ok 1) and forget it. The
    /// port used to fill and approve at every step, so most approvals were
    /// of empty parties at 500 gold each: the 12_trade_posts treasury was
    /// gone by 245 s and the casting tavern then stayed on with its heroes
    /// waiting in CastingTask; in the game (run tt-2604) the castings end
    /// every ~25 s for all registered heroes at once [R].
    fn party_step(&mut self, tavern: EntityId) -> PartyStep {
        let id = tavern as Id;
        if !self.w.ents.get(&id).is_some_and(|e| e.alive) {
            return PartyStep::TavernGone;
        }
        let gathering = self.w.builder(id).is_some_and(|b| b.casting && b.members() < crate::world::heroes::SLOTS);
        if gathering {
            self.out.push(Command::RandomFillParty { tavern: id });
            return PartyStep::Continued;
        }
        // 0x5b46d0 applies the approve action with ok 1 (0x5b4270(id, 1)),
        // then 0x5b4610 applies it again with ok 0 (0x5b4270(id, 0)): when
        // the treasury is below m2PartyGatherCost the first returns early
        // (0x5b4300) and the second ends the casting without a party
        // (0x4f70a0(0)), so the registered heroes are let go [O]. The port
        // sent only the first, and its 12_trade_posts heroes stayed in
        // CastingTask for minutes with ~26,000 gold unspent (no shopping, so
        // little to tax); the game's castings end every ~25 s (tt-2604) [R].
        self.out.push(Command::ApproveParty { tavern: id, ok: true });
        self.out.push(Command::ApproveParty { tavern: id, ok: false });
        PartyStep::Finished
    }
}

/// The unit_observer (scene extender 0xb41cfc) as the flag cases walk it:
/// a map from the kingdom's name string (0x466320 compares names) to that
/// kingdom's units (vector +0xc..+0x10); 0x674060 / 0x674320 walk the map
/// in key order and each list in turn. Buildings are in the separate
/// building_observer (0xacad98), so they are never flag targets, nor is
/// anything without a nationality [O, gameplay.md 4.3 sensor visors]. Each
/// list's order is unit id order [I]. The game's first attack flag went on
/// an undead_skeleton and its first protect flag on a taxer, where the
/// port's had gone on a lair and a peasant house (quest-tp-27504) [R].
pub fn unit_observer(w: &World) -> Vec<Id> {
    let name = |k: usize| w.kingdoms.list.get(k).map_or("", |kd| kd.name.as_str());
    let mut ents: Vec<(&str, Id)> = w.ents.values().filter(|e| e.alive && e.is_unit()).filter_map(|e| e.kingdom.map(|k| (name(k), e.id))).collect();
    ents.sort_unstable();
    ents.into_iter().map(|(_, id)| id).collect()
}

fn unit(x: f32, y: f32) -> (f32, f32) {
    let l = (x * x + y * y).sqrt().max(1e-3);
    (x / l, y / l)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    /// 12_tradepost with 50000 gold (exec.js `m2SetPlayerGold 50000`) and
    /// the bot every 0.5 s and the placer fixed (`kaifix`): it buys
    /// buildings but no trade post in ten game minutes, as the mission's
    /// own tradepost commodity waits for quest supportcaravan (`quest_helper`,
    /// 0x43d420); once that is won, trade posts within ten more.
    #[test]
    fn install_kingdom_bot_builds_on_12_tradepost() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let mut w = World::load(Arc::new(vfs), "map/campaign_01/12_trade_posts", 0.0, 1).unwrap();
        let k = w.player.unwrap();
        let have = w.treasury(Some(k));
        {
            use m2_game::economy::treasure::Keeper;
            let _ = w.kingdoms.list[k].add(m2_game::economy::treasure::Kind::Money, 50000.0 - have);
        }
        let own = |w: &World| w.ents.values().filter(|e| e.alive && e.kind == Kind::Building && e.kingdom == w.player).count();
        let own0 = own(&w);
        let mut bot = KingdomBot::new(0.5, 1);
        bot.fixed_placer = true;
        let mut built = Vec::new();
        let mut run = |w: &mut World, built: &mut Vec<String>| {
            for _ in 0..(10 * 60 * 1000 / crate::world::TICK_MS) {
                for c in bot.quant(w) {
                    if let Command::Build { raw, .. } | Command::BotPlace { raw, .. } = &c {
                        // The trade post's quest_helper: never before
                        // supportcaravan is won (the port's own heroes can
                        // win it: a hunter reached nearport at 170 s).
                        let won = w.mission.script.quest("supportcaravan").is_some_and(|q| w.mission.quests[q].state == m2_game::mission::QuestState::Victory);
                        assert!(won || !raw.starts_with("tradepost"), "trade post picked at {} ms before supportcaravan", w.now());
                        built.push(raw.clone());
                    }
                    w.command(&c);
                }
                w.quant(crate::world::TICK_MS);
            }
        };
        run(&mut w, &mut built);
        eprintln!("kingdom bot built {built:?}");
        // The finder's deliveries became buildings of the bot's kingdom.
        eprintln!("own buildings {own0} -> {}", own(&w));
        assert!(own(&w) > own0);
        assert!(!built.is_empty());
        let q = w.mission.script.quest("supportcaravan").unwrap();
        w.mission.quests[q].state = m2_game::mission::QuestState::Victory;
        built.clear();
        run(&mut w, &mut built);
        eprintln!("after supportcaravan: {built:?}");
        assert!(built.iter().any(|r| r.starts_with("tradepost")));
    }

    /// The flag cases' entity walk (0x674060 / 0x674320 over 0xb41cfc):
    /// units only, kingdoms by name.
    #[test]
    fn install_kingdom_bot_flags_walk_units_by_kingdom_name() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let mut w = World::load(Arc::new(vfs), "map/campaign_01/12_trade_posts", 0.0, 1).unwrap();
        for _ in 0..(30 * 1000 / crate::world::TICK_MS) {
            w.quant(crate::world::TICK_MS);
        }
        let ents = unit_observer(&w);
        assert!(!ents.is_empty());
        assert!(ents.iter().all(|id| w.ents[id].is_unit() && w.ents[id].kingdom.is_some()));
        let names: Vec<&str> = ents.iter().map(|id| w.kingdoms.list[w.ents[id].kingdom.unwrap()].name.as_str()).collect();
        assert!(names.windows(2).all(|p| p[0] <= p[1]), "{names:?}");
        // The game's first protect flag went on a unit (a taxer), not the castle.
        let k = w.player.unwrap();
        let first_own = ents.iter().find(|id| w.ents[id].kingdom == Some(k)).unwrap();
        assert!(w.ents[first_own].is_unit());
    }

    /// 300 s of the bot on 12_trade_posts with 50,000 gold: the finder's
    /// deliveries become guilds, hunter guilds among them (they used
    /// to be refused by the port's own footprint test: no hunter or rogue
    /// guild, 12 heroes at most), and the spell step casts only the
    /// researched spells while the RegalList is empty (it drew the monster
    /// spells, then after 4b36988 nothing at all).
    #[test]
    fn install_kingdom_bot_builds_guilds_and_casts_researched_spells() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let mut w = World::load(Arc::new(vfs), "map/campaign_01/12_trade_posts", 0.0, 1).unwrap();
        for _ in 0..(60_000 / crate::world::TICK_MS) {
            w.quant(crate::world::TICK_MS);
        }
        let k = w.player.unwrap();
        let have = w.treasury(Some(k));
        {
            use m2_game::economy::treasure::Keeper;
            let _ = w.kingdoms.list[k].add(m2_game::economy::treasure::Kind::Money, 50000.0 - have);
        }
        assert!(w.script.regal.get(&k).is_none_or(|l| l.is_empty()));
        let mut bot = KingdomBot::new(0.5, 1);
        bot.fixed_placer = true;
        let mut casts = Vec::new();
        for _ in 0..(886_000 / crate::world::TICK_MS) {
            for c in bot.quant(&mut w) {
                if let Command::Cast { spell, .. } = &c {
                    casts.push(spell.clone());
                }
                w.command(&c);
            }
            w.quant(crate::world::TICK_MS);
        }
        let own = |raw: &str| w.ents.values().filter(|e| e.alive && e.kind == Kind::Building && e.kingdom == Some(k) && e.def.name.eq_ignore_ascii_case(raw)).count();
        let heroes = w.ents.values().filter(|e| e.alive && e.kingdom == Some(k) && e.has_class("hero")).count();
        eprintln!("hunter {} rogue {} warrior {} cleric {} heroes {heroes} casts {casts:?}", own("guild_hunter"), own("guild_rogue"), own("guild_warrior"), own("guild_cleric"));
        assert!(own("guild_hunter") > 0);
        assert!(heroes > 12);
        assert!(!casts.is_empty());
        assert!(casts.iter().all(|c| w.spells.get(c).is_some_and(|s| s.invention.is_some())));
    }

    /// The SpellBook ctor's default entries (0x4dd2b0 -> 0x4dd1d0 [O]): in
    /// the base game only magic_black_wizard_spell, as the game's books held
    /// in s1-28984 and s2-28620 [R]; the bot never casts it (no icon).
    #[test]
    fn install_spell_book_starts_with_black_wizard() {
        let Some(v) = m2_game::install::vfs() else { return };
        let base = m2_vfs::Vfs::mount_install(v.install(), m2_vfs::Edition::Base).unwrap();
        let mut w = World::load(Arc::new(base), "map/single_missions/single_01", 0.0, 1).unwrap();
        assert_eq!(w.spells.spells.len(), 25);
        let k = w.player.unwrap();
        assert_eq!(w.spell_book(k), ["magic_black_wizard_spell"]);
        let (mut placer, mut rng) = (None, Lcg::new(7));
        let mut b = Bind { w: &mut w, out: Vec::new(), placer: &mut placer, fixed: true };
        for _ in 0..20 {
            assert!(!b.cast_spell(&mut rng));
        }
        assert!(b.out.is_empty());
    }
}

#[cfg(test)]
mod save_tests {
    use super::*;
    use std::sync::Arc;

    /// A mid-game save after the bot built for five minutes and two of its
    /// buildings were destroyed: the networks (with the six shadows) are
    /// stored, and after one more destroyed in both, the restored world
    /// draws as the one that ran on.
    #[test]
    fn install_kingdom_bot_save_keeps_the_network_draws() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let vfs = Arc::new(vfs);
        let mut w = World::load(vfs.clone(), "map/campaign_01/12_trade_posts", 0.0, 1).unwrap();
        let k = w.player.unwrap();
        let have = w.treasury(Some(k));
        {
            use m2_game::economy::treasure::Keeper;
            let _ = w.kingdoms.list[k].add(m2_game::economy::treasure::Kind::Money, 50000.0 - have);
        }
        let mut bot = KingdomBot::new(0.5, 1);
        bot.fixed_placer = true;
        for _ in 0..(5 * 60 * 1000 / crate::world::TICK_MS) {
            for c in bot.quant(&mut w) {
                w.command(&c);
            }
            w.quant(crate::world::TICK_MS);
        }
        // Two of its buildings destroyed before the save, one after.
        let built: Vec<Id> = w.ents.values().filter(|e| e.alive && e.kind == crate::world::Kind::Building && e.spawned && e.kingdom == Some(k) && !e.has_class("castle") && !e.obstacles.is_empty()).map(|e| e.id).collect();
        assert!(built.len() >= 3, "the bot built {}", built.len());
        for &b in &built[..2] {
            w.kill(b, None);
        }
        for _ in 0..(10 * 1000 / crate::world::TICK_MS) {
            w.quant(crate::world::TICK_MS);
        }
        assert!(w.nav.edited);
        let bytes = w.state().unwrap();
        let t = std::time::Instant::now();
        let mut r = World::restore(vfs.clone(), 0.0, &bytes).unwrap();
        let shadow = postcard::to_allocvec(&w.nav.shadow).unwrap().len();
        eprintln!("mid-game save {} bytes ({} of them the six shadow networks), restore {:.2} s", bytes.len(), shadow, t.elapsed().as_secs_f32());
        w.kill(built[2], None);
        r.kill(built[2], None);
        for _ in 0..(60 * 1000 / crate::world::TICK_MS) {
            w.quant(crate::world::TICK_MS);
            r.quant(crate::world::TICK_MS);
        }
        assert_eq!(w.rng, r.rng);
        // A block's BSP draws only from eight segments up, so the draws
        // alone can miss a shadow that went astray: the shadows must be
        // the same too.
        let sh = |x: &World| postcard::to_allocvec(&x.nav.shadow).unwrap();
        assert!(sh(&w) == sh(&r), "the shadow networks differ");
    }
}
