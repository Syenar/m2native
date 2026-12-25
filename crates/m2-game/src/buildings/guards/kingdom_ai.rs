//! `Game::KingdomAI` (scene extender vt 0x8b0c64, ctor 0x6729e0, quant
//! 0x674a00): the "Kingdom Bot", a console/debug feature that plays the
//! LOCAL player's kingdom. It is off unless `m2KingdomAI` is set (compiled
//! default 0, not in the shipped m2gameconst.con, no data file reads it),
//! so it never runs in a normal game. All its draws use the non-synced
//! `xRnd::std` generator (IAT 0x87d07c; same LCG as the synced one, own
//! state), never the synced `xRnd::randomizer`.
//!
//! Every `delay` seconds it draws one of ten cases and tries one action;
//! the actions end in UI user actions (hire, research, upgrade, flags,
//! spells, party) that other areas own, so they are behind
//! [`KingdomAiWorld`]. The pure decisions it makes on the way (timer, case
//! table, build pick, flag pick and reward, random map point, resurrect
//! test) are implemented here with their draws.

use m2_sim::num::{st, trunc0, Lcg};

use super::EntityId;

/// `m2KingdomAI` (bool, value 0xad07a0, compiled default 0; not in the
/// shipped .con): the bot runs only when set (read at 0x674a33).
pub const KINGDOM_AI_DEFAULT: bool = false;
/// `m2KingdomAIDelay` (float, value 0xad0770, compiled default 2.0; not in
/// the shipped .con): seconds between decisions (read at 0x672993).
pub const KINGDOM_AI_DELAY_DEFAULT: f32 = 2.0;
/// `m2KingdomAICameraMove` (bool, value 0xad07d0, compiled default 1; not
/// in the shipped .con): move the camera to each action (0x672580).
pub const KINGDOM_AI_CAMERA_MOVE_DEFAULT: bool = true;
/// Gold below which no flag is placed (0x674981 compares with 100.0).
pub const FLAG_MIN_GOLD: f64 = 100.0;
/// Place-finder radius around the castle for a new building (0x673e00
/// passes 0x40a00000 to 0x6852a0).
pub const BUILD_SEARCH_RADIUS: f32 = 5.0;
/// Tries of the build pick before it gives up and keeps the last draw
/// (0x673700).
pub const BUILD_PICK_TRIES: u32 = 10;

/// Effective console settings; `Default` = the shipped game (= compiled
/// defaults, the .con file sets none of them).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct KingdomAiSettings {
    /// `m2KingdomAI`.
    pub enabled: bool,
    /// `m2KingdomAIDelay`, seconds.
    pub delay: f32,
    /// `m2KingdomAICameraMove`.
    pub camera_move: bool,
}

impl Default for KingdomAiSettings {
    fn default() -> Self {
        KingdomAiSettings { enabled: KINGDOM_AI_DEFAULT, delay: KINGDOM_AI_DELAY_DEFAULT, camera_move: KINGDOM_AI_CAMERA_MOVE_DEFAULT }
    }
}

/// Deadline of the next decision (0x672990): `current - trunc(delay *
/// -1000.0)` with x87 chop, i.e. `current + trunc(delay * 1000)`.
pub fn deadline_after(current: i64, delay: f32) -> i64 {
    current - trunc0(delay as f64 * -1000.0)
}

/// The ten cases of the decision draw (jump table 0x674e18).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    /// Cases 0 and 1: a new building from a castle (0x673e00).
    PlaceBuilding,
    /// Case 2: start a research (0x673120).
    Research,
    /// Cases 3, 4 and 5: resurrect a dead hero (0x672de0), else hire (0x673c10).
    RecruitOrResurrect,
    /// Case 6: upgrade a building (0x6732f0).
    Upgrade,
    /// Case 7: place a flag (0x674970).
    Flag,
    /// Case 8: cast a spell (0x6745c0).
    Spell,
    /// Case 9: gather or grow a party at a tavern (0x673440 / 0x673550).
    Party,
}

/// Case for `r24 % 10` (0x674ad2..0x674af1).
pub fn category_for(k: u32) -> Category {
    match k {
        0 | 1 => Category::PlaceBuilding,
        2 => Category::Research,
        3..=5 => Category::RecruitOrResurrect,
        6 => Category::Upgrade,
        7 => Category::Flag,
        8 => Category::Spell,
        _ => Category::Party,
    }
}

/// One draw `r24 % n` as the bot's list picks do (0x673120, 0x673700,
/// 0x673c10, 0x6745c0); no draw and `None` when the list is empty.
pub fn pick_index(n: usize, rng: &mut Lcg) -> Option<usize> {
    if n == 0 {
        return None;
    }
    Some(((rng.next_raw() >> 8) % n as u32) as usize)
}

/// Party step at the remembered tavern (0x673550).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartyStep {
    /// The tavern entity is gone: forget it, nothing done.
    TavernGone,
    /// The tavern has no PartsBuilder: nothing done, tavern kept.
    NoPartsBuilder,
    /// Not gathering any more or all ranks filled ([`super::parts_builder::still_gathering`]
    /// false): the party is sent off (0x5b41b0, 0x5b46d0) and the tavern forgotten.
    Finished,
    /// Still gathering: heroes are added (0x5b41b0, 0x5b5010).
    Continued,
}

/// Engine side of the bot's actions. Each action gets the std RNG and
/// returns whether it acted (stops the building loop).
pub trait KingdomAiWorld {
    /// A building entity.
    type Building: Copy;
    /// Scene GameMode byte (eScene +0x504).
    fn game_mode(&self) -> bool;
    /// Multiplayer initialised but service 4 missing (0x674a40): skip.
    fn multiplayer_without_service(&self) -> bool;
    /// Bind the local player's kingdom (Kingdoms extender 0xacfeec: +0x24
    /// index >= 0 into +0x18); false when there is none yet.
    fn bind_local_kingdom(&mut self) -> bool;
    /// Scene building list (0xacad98 +0x38..+0x3c) in order, only entries
    /// that are non-null and own (0x557550 relation code 3).
    fn own_buildings(&self) -> Vec<Self::Building>;
    /// 0x673e00: castles only (0x5721c0). Build list (kind 1) -> [`pick_build_item`]
    /// (1..10 draws); acted when an item was picked and the build check
    /// 0x603330 gives 2: then either the place finder 0x6852a0 is started
    /// at the castle with radius [`BUILD_SEARCH_RADIUS`] or, for special-place
    /// buildings, the special zone search 0x672a50 is used.
    fn place_building(&mut self, b: Self::Building, rng: &mut Lcg) -> bool;
    /// 0x673120: Building with a production extender (0x44a060); research
    /// list (kind 3) -> [`pick_index`] (one draw when non-empty); acted when
    /// that item can start (item vt+0x30): research user action 0x634d20.
    fn research(&mut self, b: Self::Building, rng: &mut Lcg) -> bool;
    /// 0x672de0, no draws: see [`pick_resurrection`]; user action
    /// RessurectHeroUserAction (graveyard id, hero id).
    fn resurrect(&mut self) -> bool;
    /// 0x673c10: hire list (kind 0) -> [`pick_index`] (one draw when
    /// non-empty); acted when the hire check 0x602860 gives 2: hire user
    /// action 0x636300.
    fn recruit(&mut self, b: Self::Building, rng: &mut Lcg) -> bool;
    /// 0x6732f0, no draws: Upgrades extender present and 0x53bc70(0) == 0:
    /// upgrade user action 0x635a70.
    fn upgrade(&mut self, b: Self::Building) -> bool;
    /// 0x674970: [`pick_flag`] (one draw unless gold < 100), then the flag
    /// action ([`flag_reward_update`], target search, 2 draws of
    /// [`random_map_position`] when a target is found or always for explore).
    fn flag(&mut self, rng: &mut Lcg) -> bool;
    /// 0x6745c0: [`pick_index`] over the local kingdom's spells (one draw),
    /// then a unit target, or 2 draws of [`random_map_position`] for an
    /// area spell (+0xc0 != 0).
    fn cast_spell(&mut self, rng: &mut Lcg) -> bool;
    /// 0x673440, no draws: a tavern (0x572340) starts gathering (user action
    /// 0x5b5d30); returns its id to remember (+0x30).
    fn party_start(&mut self, b: Self::Building) -> Option<EntityId>;
    /// 0x673550 at the remembered tavern.
    fn party_step(&mut self, tavern: EntityId) -> PartyStep;
}

/// Bot state (layout of ctor 0x6729e0).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct KingdomAi {
    /// +0x10 kingdom bound (the game keeps the kingdom pointer).
    pub kingdom_bound: bool,
    /// +0x14 next decision time, game ms; 0 = not armed.
    pub deadline: i64,
    /// +0x30 tavern whose party is being gathered (0xffff = none).
    pub party_tavern: Option<EntityId>,
}

impl KingdomAi {
    /// A fresh bot (ctor 0x6729e0).
    pub fn new() -> Self {
        KingdomAi::default()
    }

    /// One scene quant (0x674a00). Returns the case drawn, or `None` when
    /// nothing was decided. Order: settings/game checks, bind kingdom, arm
    /// the deadline when unarmed, fire when `current >= deadline` (and the
    /// deadline is not 0), disarm, one std draw `r24 % 10`, act. The
    /// deadline is re-armed on the NEXT quant, so the real period is the
    /// delay plus up to one quant.
    pub fn quant<W: KingdomAiWorld>(&mut self, current: i64, settings: &KingdomAiSettings, rng: &mut Lcg, w: &mut W) -> Option<Category> {
        if !w.game_mode() || !settings.enabled || w.multiplayer_without_service() {
            return None;
        }
        if !self.kingdom_bound {
            self.kingdom_bound = w.bind_local_kingdom();
        }
        if self.deadline == 0 {
            self.deadline = deadline_after(current, settings.delay);
        }
        if self.deadline == 0 || current < self.deadline {
            return None;
        }
        self.deadline = 0;
        let cat = category_for((rng.next_raw() >> 8) % 10);
        match cat {
            Category::PlaceBuilding => {
                for b in w.own_buildings() {
                    if w.place_building(b, rng) {
                        break;
                    }
                }
            }
            Category::Research => {
                for b in w.own_buildings() {
                    if w.research(b, rng) {
                        break;
                    }
                }
            }
            Category::RecruitOrResurrect => {
                if !w.resurrect() {
                    for b in w.own_buildings() {
                        if w.recruit(b, rng) {
                            break;
                        }
                    }
                }
            }
            Category::Upgrade => {
                for b in w.own_buildings() {
                    if w.upgrade(b) {
                        break;
                    }
                }
            }
            Category::Flag => {
                w.flag(rng);
            }
            Category::Spell => {
                w.cast_spell(rng);
            }
            Category::Party => match self.party_tavern {
                Some(t) => match w.party_step(t) {
                    PartyStep::TavernGone | PartyStep::Finished => self.party_tavern = None,
                    PartyStep::NoPartsBuilder | PartyStep::Continued => {}
                },
                None => {
                    for b in w.own_buildings() {
                        if let Some(id) = w.party_start(b) {
                            self.party_tavern = Some(id);
                            break;
                        }
                    }
                }
            },
        }
        Some(cat)
    }
}

/// Own buildings counted before a build pick (0x673700; relation 3 only).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct OwnBuildingCounts {
    /// Tag "market" (0x5723a0).
    pub markets: u32,
    /// Tag "tavern" (0x572340).
    pub taverns: u32,
    /// Tag "smithy" (0x5722e0).
    pub smithies: u32,
    /// Tag "guild" (0x571fe0).
    pub guilds: u32,
    /// "tower_guard" (0x572280) or tag "tower_magic".
    pub towers: u32,
}

/// What the pick needs to know about one buildable item's def.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BuildItemKind {
    /// The entity's flag mask (+0x28) has the eTag 0xabf2e0 (0x4c9270),
    /// `need_special_zone` (static initialiser 0x85e610) [O]: the defs
    /// with `{Flags "need_special_zone"}` (temple guilds, trade posts).
    pub needs_special_place: bool,
    /// Tag "market".
    pub market: bool,
    /// Tag "tavern".
    pub tavern: bool,
    /// Tag "smithy".
    pub smithy: bool,
    /// Tag "guild".
    pub guild: bool,
    /// "tower_guard" or "tower_magic".
    pub tower: bool,
}

/// Normal-building acceptance of the pick (0x673700): no market yet ->
/// only a market; fewer than 2 guilds -> only a guild; else no second
/// tavern or smithy, and a tower only while towers < guilds.
pub fn accept_build_item(item: &BuildItemKind, c: &OwnBuildingCounts) -> bool {
    if c.markets == 0 {
        return item.market;
    }
    if c.guilds < 2 {
        return item.guild;
    }
    if (c.taverns >= 1 && item.tavern) || (c.smithies >= 1 && item.smithy) {
        return false;
    }
    c.towers < c.guilds || !item.tower
}

/// Build pick (0x673700): up to 10 tries, each one std draw over the whole
/// list; special-place items are accepted when `special_place_found(i)`
/// (0x672a50), others by [`accept_build_item`]. After 10 refusals the LAST
/// drawn item is returned anyway. `None` (no draw) for an empty list.
pub fn pick_build_item(items: &[BuildItemKind], counts: &OwnBuildingCounts, rng: &mut Lcg, mut special_place_found: impl FnMut(usize) -> bool) -> Option<usize> {
    let mut last = None;
    for _ in 0..BUILD_PICK_TRIES {
        let i = pick_index(items.len(), rng)?;
        last = Some(i);
        let ok = if items[i].needs_special_place { special_place_found(i) } else { accept_build_item(&items[i], counts) };
        if ok {
            return Some(i);
        }
    }
    last
}

/// Flag kinds of the bot with their reward slot (kingdom +0x4053c + 4 *
/// type, set by 0x656410).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlagKind {
    /// Draw 0: attack flag (type 0, 0x674060).
    Attack,
    /// Draw 1: defence flag (type 1, 0x674320).
    Defence,
    /// Draw 2: explore flag (type 3, 0x6726d0).
    Explore,
}

impl FlagKind {
    /// Flag type id passed to 0x656410 / the flag user actions.
    pub fn type_id(self) -> u32 {
        match self {
            FlagKind::Attack => 0,
            FlagKind::Defence => 1,
            FlagKind::Explore => 3,
        }
    }
}

/// Flag case (0x674970): gold (kingdom resource 0, f32 at kingdom +4)
/// below 100 -> nothing and no draw; else (NaN included) one draw `r24 % 3`.
pub fn pick_flag(gold: f32, rng: &mut Lcg) -> Option<FlagKind> {
    if (gold as f64) < FLAG_MIN_GOLD {
        return None;
    }
    Some(match (rng.next_raw() >> 8) % 3 {
        0 => FlagKind::Attack,
        1 => FlagKind::Defence,
        _ => FlagKind::Explore,
    })
}

/// Reward update before each flag (0x674081..0x67411c, same in all three):
/// reward below 100 -> 100; reward kept when `2r <= gold <= 5r`; else
/// `gold * 0.5` when gold <= 4000, otherwise 2000 (stored f32). `None` =
/// unchanged.
pub fn flag_reward_update(reward: f32, gold: f32) -> Option<f32> {
    let r = reward as f64;
    let g = gold as f64;
    if r < 100.0 {
        return Some(100.0);
    }
    if !(r + r > g) && !(r * 5.0 < g) {
        return None;
    }
    Some(if g > 4000.0 { 2000.0 } else { st(g * 0.5) })
}

/// Attack flag target (0x674060): the first entity of the per-kingdom
/// entity registry (scene extender 0xb41cfc, tree order) whose relation
/// code is 1, or for which the fog test (eFog vt+0x68) fails.
pub fn attack_flag_target<E: Copy>(entities: &[E], relation: impl Fn(E) -> u32, fog_test: impl Fn(E) -> bool) -> Option<E> {
    entities.iter().copied().find(|&e| relation(e) == 1 || !fog_test(e))
}

/// Defence flag target (0x674320): the first own entity (relation 3).
pub fn defence_flag_target<E: Copy>(entities: &[E], relation: impl Fn(E) -> u32) -> Option<E> {
    entities.iter().copied().find(|&e| relation(e) == 3)
}

/// Random map point (0x6725f0) from the scene clipper `[min_x, min_y,
/// max_x, max_y]`: two std draws first, then `x = trunc((u1 - 0.5) *
/// trunc(max_x - min_x))`, `y` likewise with u2 (u = r24 * 2^-24, _ftol2
/// truncation). The point is centred on 0, not on the clipper's middle.
pub fn random_map_position(clip: [f32; 4], rng: &mut Lcg) -> [f32; 2] {
    let w = clip[2] as f64 - clip[0] as f64;
    let h = clip[3] as f64 - clip[1] as f64;
    let u1 = (rng.next_raw() >> 8) as f64 * (1.0 / 16_777_216.0);
    let u2 = (rng.next_raw() >> 8) as f64 * (1.0 / 16_777_216.0);
    let x = trunc0((u1 - 0.5) * trunc0(w) as i32 as f64) as i32;
    let y = trunc0((u2 - 0.5) * trunc0(h) as i32 as f64) as i32;
    [x as f32, y as f32]
}

/// Resurrect choice (0x672de0, no draws): graveyards in scene sewers-list
/// order (own, with a GraveExtender), their kingdom's dead heroes in list
/// order; the first hero whose price is strictly below the gold (0x672ef3)
/// and whose type some own building still takes (0x5a51f0 via 0x449c10).
pub fn pick_resurrection<G: Copy, U: Copy>(graveyards: &[G], dead_of: impl Fn(G) -> Vec<U>, price_of: impl Fn(U) -> f32, gold: f32, has_home: impl Fn(U) -> bool) -> Option<(G, U)> {
    for &g in graveyards {
        for u in dead_of(g) {
            if resurrect_affordable(price_of(u), gold) && has_home(u) {
                return Some((g, u));
            }
        }
    }
    None
}

/// Gold test of the bot's resurrection: `price < gold` (NaN fails).
pub fn resurrect_affordable(price: f32, gold: f32) -> bool {
    (price as f64) < gold as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timer() {
        assert_eq!(deadline_after(5000, 2.0), 7000);
        assert_eq!(deadline_after(5000, 0.0015), 5001);
        assert_eq!(deadline_after(0, 0.0), 0);
    }

    struct W {
        log: Vec<String>,
        place_ok: bool,
    }

    impl KingdomAiWorld for W {
        type Building = u16;
        fn game_mode(&self) -> bool {
            true
        }
        fn multiplayer_without_service(&self) -> bool {
            false
        }
        fn bind_local_kingdom(&mut self) -> bool {
            true
        }
        fn own_buildings(&self) -> Vec<u16> {
            vec![1, 2, 3]
        }
        fn place_building(&mut self, b: u16, _r: &mut Lcg) -> bool {
            self.log.push(format!("place {b}"));
            self.place_ok && b == 2
        }
        fn research(&mut self, b: u16, r: &mut Lcg) -> bool {
            pick_index(2, r);
            self.log.push(format!("research {b}"));
            false
        }
        fn resurrect(&mut self) -> bool {
            self.log.push("resurrect".into());
            false
        }
        fn recruit(&mut self, b: u16, _r: &mut Lcg) -> bool {
            self.log.push(format!("recruit {b}"));
            true
        }
        fn upgrade(&mut self, b: u16) -> bool {
            self.log.push(format!("upgrade {b}"));
            false
        }
        fn flag(&mut self, _r: &mut Lcg) -> bool {
            self.log.push("flag".into());
            true
        }
        fn cast_spell(&mut self, _r: &mut Lcg) -> bool {
            self.log.push("spell".into());
            true
        }
        fn party_start(&mut self, b: u16) -> Option<EntityId> {
            self.log.push(format!("party {b}"));
            (b == 3).then_some(77)
        }
        fn party_step(&mut self, t: EntityId) -> PartyStep {
            self.log.push(format!("step {t}"));
            PartyStep::Finished
        }
    }

    // Seed whose first draw gives case k (searched by hand from the LCG).
    fn seed_for(k: u32) -> u32 {
        (0u32..).find(|&s| (Lcg::new(s).next_raw() >> 8) % 10 == k).unwrap()
    }

    #[test]
    fn quant_order_and_cases() {
        let s = KingdomAiSettings { enabled: true, ..Default::default() };
        let mut ai = KingdomAi::new();
        let mut w = W { log: vec![], place_ok: true };
        let mut rng = Lcg::new(seed_for(0));
        // first quant arms the timer (t + 2000) and does nothing
        assert_eq!(ai.quant(1000, &s, &mut rng, &mut w), None);
        assert_eq!(ai.deadline, 3000);
        assert_eq!(ai.quant(2999, &s, &mut rng, &mut w), None);
        assert_eq!(rng.counter, 0);
        assert_eq!(ai.quant(3000, &s, &mut rng, &mut w), Some(Category::PlaceBuilding));
        assert_eq!(w.log, vec!["place 1", "place 2"]);
        assert_eq!(ai.deadline, 0);
        // disabled bot: no draw, no arming
        let mut off = KingdomAi::new();
        assert_eq!(off.quant(0, &KingdomAiSettings::default(), &mut rng, &mut w), None);
        assert_eq!(off.deadline, 0);

        let mut w = W { log: vec![], place_ok: false };
        let mut ai = KingdomAi { deadline: 10, ..Default::default() };
        let mut rng = Lcg::new(seed_for(3));
        assert_eq!(ai.quant(10, &s, &mut rng, &mut w), Some(Category::RecruitOrResurrect));
        assert_eq!(w.log, vec!["resurrect", "recruit 1"]);

        let mut w = W { log: vec![], place_ok: false };
        let mut ai = KingdomAi { deadline: 10, ..Default::default() };
        let mut rng = Lcg::new(seed_for(9));
        ai.quant(10, &s, &mut rng, &mut w);
        assert_eq!(ai.party_tavern, Some(77));
        ai.deadline = 10;
        let mut rng = Lcg::new(seed_for(9));
        ai.quant(10, &s, &mut rng, &mut w);
        assert_eq!(ai.party_tavern, None);
        assert_eq!(w.log, vec!["party 1", "party 2", "party 3", "step 77"]);

        let mut w = W { log: vec![], place_ok: false };
        let mut ai = KingdomAi { deadline: 10, ..Default::default() };
        let mut rng = Lcg::new(seed_for(2));
        ai.quant(10, &s, &mut rng, &mut w);
        assert_eq!(rng.counter, 4); // case draw + one per building tried
    }

    #[test]
    fn case_table() {
        let cats: Vec<Category> = (0..10).map(category_for).collect();
        use Category::*;
        assert_eq!(cats, vec![PlaceBuilding, PlaceBuilding, Research, RecruitOrResurrect, RecruitOrResurrect, RecruitOrResurrect, Upgrade, Flag, Spell, Party]);
    }

    #[test]
    fn build_pick_rules() {
        let market = BuildItemKind { market: true, ..Default::default() };
        let guild = BuildItemKind { guild: true, ..Default::default() };
        let tower = BuildItemKind { tower: true, ..Default::default() };
        let tavern = BuildItemKind { tavern: true, ..Default::default() };
        let mut c = OwnBuildingCounts::default();
        assert!(accept_build_item(&market, &c) && !accept_build_item(&guild, &c));
        c.markets = 1;
        assert!(accept_build_item(&guild, &c) && !accept_build_item(&tower, &c));
        c.guilds = 2;
        assert!(accept_build_item(&tower, &c) && accept_build_item(&tavern, &c));
        c.towers = 2;
        assert!(!accept_build_item(&tower, &c) && accept_build_item(&market, &c));
        c.taverns = 1;
        assert!(!accept_build_item(&tavern, &c));
        // nothing acceptable: 10 draws, last one kept
        let items = [guild, tower];
        let c = OwnBuildingCounts::default();
        let mut rng = Lcg::new(42);
        let mut probe = rng;
        let last = (0..10).map(|_| ((probe.next_raw() >> 8) % 2) as usize).last();
        assert_eq!(pick_build_item(&items, &c, &mut rng, |_| false), last);
        assert_eq!(rng.counter, 10);
        assert_eq!(pick_build_item(&[], &c, &mut rng, |_| true), None);
        assert_eq!(rng.counter, 10);
        // first acceptable draw wins
        let mut rng = Lcg::new(42);
        assert_eq!(pick_build_item(&[market, market], &c, &mut rng, |_| false).map(|_| rng.counter), Some(1));
    }

    #[test]
    fn flags() {
        let mut rng = Lcg::new(1);
        assert_eq!(pick_flag(99.9, &mut rng), None);
        assert_eq!(rng.counter, 0);
        // seed 1: r24 = 0xaa98c1 = 11180225, % 3 = 2
        assert_eq!(pick_flag(100.0, &mut rng), Some(FlagKind::Explore));
        assert_eq!(FlagKind::Explore.type_id(), 3);
        assert_eq!(flag_reward_update(50.0, 1000.0), Some(100.0));
        assert_eq!(flag_reward_update(200.0, 400.0), None);
        assert_eq!(flag_reward_update(200.0, 1000.0), None);
        assert_eq!(flag_reward_update(200.0, 399.0), Some(199.5));
        assert_eq!(flag_reward_update(200.0, 1001.0), Some(500.5));
        assert_eq!(flag_reward_update(500.0, 5000.0), Some(2000.0)); // 2r < g... 1000 <= 5000 <= 2500? no -> new
        assert_eq!(flag_reward_update(1000.0, 4000.0), None);
        assert_eq!(attack_flag_target(&[1u16, 2, 3], |e| if e == 3 { 1 } else { 0 }, |e| e != 2), Some(2));
        assert_eq!(defence_flag_target(&[1u16, 2, 3], |e| if e >= 2 { 3 } else { 0 }), Some(2));
    }

    // Expected values from an independent model of the asm at 0x6725f0
    // (sub_guards/tools/check_patrol.py).
    #[test]
    fn random_position() {
        let mut rng = Lcg::new(1);
        assert_eq!(random_map_position([-256.0, -256.0, 256.0, 256.0], &mut rng), [85.0, -87.0]);
        assert_eq!(rng.counter, 2);
        assert_eq!(rng.state, 0x5410_fff7);
        let mut rng = Lcg::new(0xdead_beef);
        assert_eq!(random_map_position([0.0, 0.0, 300.5, 200.25], &mut rng), [-6.0, -1.0]);
    }

    #[test]
    fn resurrection_pick() {
        let dead = |g: u16| if g == 1 { vec![10u16, 11] } else { vec![20] };
        let price = |u: u16| if u == 10 { 500.0 } else { 100.0 };
        assert_eq!(pick_resurrection(&[1u16, 2], dead, price, 400.0, |_| true), Some((1, 11)));
        assert_eq!(pick_resurrection(&[1u16, 2], dead, price, 100.0, |_| true), None);
        assert_eq!(pick_resurrection(&[1u16, 2], dead, price, 400.0, |u| u == 20), Some((2, 20)));
    }
}
