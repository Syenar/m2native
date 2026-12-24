//! Emotions and emoticons: `Game::AI::EmotionsManager`, the `.emotiocons`
//! property of the 15 hero defs, and the mood icon the flag painter draws
//! over a hero's head.
//!
//! Majesty2.exe [O, REA exe decompile-all and MCP, docs/gameplay.md 4.3.11]:
//!
//! * EmotionsManager (ctor 0x4ed860, vt 0x8914c4): +8 the current emotion
//!   eName, +0xc the previous one, +0x10 the time (seconds) the current one
//!   was set; Store 0x4ed930 writes `{emotion "name"}` unless the current is
//!   empty, Load 0x4ed9b0 reads it back (the time stays 0).
//! * SetEmotion 0x4edc30(entity, name) -> 0x4edb80: only an entity with the
//!   property; `prev = cur` unless `cur` is empty; the time is stamped
//!   (`ToSecond(now)`) unless the name equals the current or the (new)
//!   previous emotion; then `cur = name`.
//! * The seven names (eName globals 0xac5030..0xac5048, initialisers
//!   0x85fbc0..0x8602e0): attack, search, collect, fear, quest, party,
//!   building. The callers (REA procedure callers of 0x4edc30, slots read
//!   from the task vtables): OnStart (slot 22) of AttackEntity 0x50c600
//!   `attack`, Attack/Explore/ProtectQuest 0x5066d0 / 0x504ab0 / 0x5031c0
//!   `quest`, CastingTask 0x50f3d0 `party`, CollectLoot 0x5295e0 `collect`,
//!   SearchAdventure 0x51dbd0 `search`, GoSafetyBuildingFear 0x5129f0
//!   `fear`, PayDuty 0x515df0, Purchase 0x518e60 and UndergoTreatment
//!   0x5215a0 `building`; cleared (the empty name) by those tasks' OnFinish
//!   (slot 23: 0x50c730, 0x5067e0, 0x504c00, 0x503220, 0x50f450, 0x529630,
//!   0x51d120), by the building movements' OnEnter (slot 3: GoSafetyBuilding
//!   0x513c10, PayDuty 0x428ff0, Purchase 0x4c4f00, UndergoTreatment
//!   0x429950) and by UnitDeath (slot 12, 0x553dc0).
//! * Nothing in the simulation reads it back: it only feeds the icon.
//! * The icon (0x58fc20, drawn by 0x58fdf0 from the M2FlagViewPainter
//!   paint 0x592f60 when `show_emotions` (0x9bbdcc, default 1; the shipped
//!   initialize.con sets `m2FlagShowEmote 0`, the options checkbox sets it
//!   again) is on): the index of the current name in the painter's table
//!   (0x590d60: the seven names in the order above), drawn as ff_atlas
//!   frame `0x20 + index` (texture/fx/billboards/ff_atlas.ebm frames 32..38
//!   are mood/attack.dds .. mood/building.dds) at the `head_fx_point` bone
//!   plus `m2FlagEmoteOffset` (0, 0.62) times `m2FlagSize` (64). The
//!   timing comes from the emotions DB entry of the name
//!   (/gameData/units/unit_emotions.xml, loader 0x422da0 / 0x4229c0); the
//!   shipped file has no entries, so every name gets the default entry
//!   0x422fa0 (logic 1.0 s, pause 0.0 s, success 1.0) through the lookup
//!   0x422980, which returns the first slot when the name is missing. With
//!   `t = ToSecond(now) - time` and `m = fmod(t, logic + pause)` the icon
//!   shows while `m <= logic` with alpha `min(clamp(logic - m, 0, 0.3),
//!   clamp(m, 0, 0.3)) / 0.3` (0.3 = f32 0x9bbdd0): with the default entry
//!   it shows all the time and pulses once a second.
//! * 0x58fdf0 skips fogged entities, entities whose opacity is at most 0.1
//!   and models without a `head_fx_point` bone.

use super::{Id, World};

/// The emotion names in the painter's table order (0x590d60); the icon is
/// `mood/<name>.dds`.
pub const NAMES: [&str; 7] = ["attack", "search", "collect", "fear", "quest", "party", "building"];

/// One emotion (an index into [`NAMES`]); `None` is the empty name.
pub type Emotion = Option<u8>;

pub const ATTACK: Emotion = Some(0);
pub const SEARCH: Emotion = Some(1);
pub const COLLECT: Emotion = Some(2);
pub const FEAR: Emotion = Some(3);
pub const QUEST: Emotion = Some(4);
pub const PARTY: Emotion = Some(5);
pub const BUILDING: Emotion = Some(6);

/// The alpha ramp of the icon (f32 at 0x9bbdd0).
pub const FADE: f32 = 0.3;

/// EmotionsManager's state (+8, +0xc, +0x10).
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, Default, PartialEq)]
pub struct Emotions {
    pub cur: Emotion,
    pub prev: Emotion,
    /// Seconds (`ToSecond` of the game clock) the current one was set.
    pub time: f32,
}

impl Emotions {
    /// 0x4edb80.
    pub fn set(&mut self, name: Emotion, now_ms: i64) {
        if self.cur.is_some() {
            self.prev = self.cur;
        }
        if name != self.cur && name != self.prev {
            self.time = seconds(now_ms);
        }
        self.cur = name;
    }

    /// The icon to draw now (0x58fc20): its index and alpha, with the
    /// emotions DB entry `(logic, pause)`.
    pub fn icon(&self, now_ms: i64, entry: (f32, f32)) -> Option<(u8, f32)> {
        let i = self.cur?;
        let (logic, pause) = entry;
        let t = seconds(now_ms) - self.time;
        let m = (t as f64 % (pause + logic) as f64) as f32;
        let a = (logic - m).clamp(0.0, FADE).min(m.clamp(0.0, FADE)) / FADE;
        // `!(m > logic)` with NaN failing (FCOMP, TEST AH 0x41, JNP).
        (m <= logic).then_some((i, a))
    }
}

/// `xUnits::ToSecond` of the game clock (whole ms).
fn seconds(now_ms: i64) -> f32 {
    (now_ms as f64 / 1000.0) as f32
}

/// The default DB entry (0x422fa0): logic 1.0, pause 0.0. The shipped
/// unit_emotions.xml declares none, so every name uses it.
pub const DEFAULT_ENTRY: (f32, f32) = (1.0, 0.0);

impl World {
    /// SetEmotion 0x4edc30: nothing for units without `.emotiocons`.
    pub fn set_emotion(&mut self, id: Id, name: Emotion) {
        let now = self.now();
        if let Some(e) = self.ents.get_mut(&id).and_then(|e| e.unit.as_mut()).and_then(|u| u.emotions.as_mut()) {
            e.set(name, now);
        }
    }

    /// The mood icon over `id` now: `(texture, alpha)` (0x58fc20).
    pub fn emoticon(&self, id: Id) -> Option<(&'static str, f32)> {
        let e = self.ents.get(&id)?;
        let em = e.unit.as_ref()?.emotions.as_ref()?;
        let (i, a) = em.icon(self.now(), DEFAULT_ENTRY)?;
        Some((NAMES[i as usize], a))
    }
}

/// The emotion a task's OnStart sets (slot 22, see the module docs).
pub fn on_start(kind: m2_game::behaviour::ids::TaskKind) -> Option<Emotion> {
    use m2_game::behaviour::ids::TaskKind as K;
    Some(match kind {
        K::AttackEntity => ATTACK,
        K::AttackQuest | K::ExploreQuest | K::ProtectQuest => QUEST,
        K::Casting => PARTY,
        K::CollectLoot => COLLECT,
        K::SearchAdventure => SEARCH,
        K::GoSafetyBuildingFear => FEAR,
        K::PayDuty | K::Purchase | K::UndergoTreatment => BUILDING,
        _ => return None,
    })
}

/// Tasks whose OnFinish (slot 23) clears the emotion.
pub fn clears_on_finish(kind: m2_game::behaviour::ids::TaskKind) -> bool {
    use m2_game::behaviour::ids::TaskKind as K;
    matches!(kind, K::AttackEntity | K::AttackQuest | K::ExploreQuest | K::ProtectQuest | K::Casting | K::CollectLoot | K::SearchAdventure)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_keeps_time_for_repeats() {
        let mut e = Emotions::default();
        e.set(ATTACK, 2500);
        assert_eq!((e.cur, e.prev, e.time), (ATTACK, None, 2.5));
        // Same name: the time stays.
        e.set(ATTACK, 4000);
        assert_eq!((e.cur, e.prev, e.time), (ATTACK, ATTACK, 2.5));
        // Cleared: prev keeps attack, the empty name stamps the time.
        e.set(None, 5000);
        assert_eq!((e.cur, e.prev, e.time), (None, ATTACK, 5.0));
        // Back to the previous one: no new stamp (equals the previous).
        e.set(ATTACK, 6000);
        assert_eq!((e.cur, e.prev, e.time), (ATTACK, ATTACK, 5.0));
        e.set(QUEST, 7000);
        assert_eq!((e.cur, e.prev, e.time), (QUEST, ATTACK, 7.0));
    }

    #[test]
    fn icon_pulses_with_the_default_entry() {
        let mut e = Emotions::default();
        assert_eq!(e.icon(1000, DEFAULT_ENTRY), None);
        e.set(FEAR, 10_000);
        let a = |ms| e.icon(ms, DEFAULT_ENTRY).unwrap();
        assert_eq!(a(10_000), (3, 0.0));
        assert_eq!(a(10_150).0, 3);
        assert!((a(10_150).1 - 0.5).abs() < 1e-4);
        assert_eq!(a(10_500), (3, 1.0));
        assert!((a(10_850).1 - 0.5).abs() < 1e-3);
        // fmod wraps each second.
        assert!((a(11_150).1 - 0.5).abs() < 1e-3);
        // With a pause the icon hides between shows.
        assert_eq!(e.icon(11_500, (1.0, 1.0)), None);
    }
}
