//! `Game::AI::Behaviour`, the base extender (vt 0x88d554, ctor 0x4b4c10,
//! OnNotify 0x4b6980): per-quant gating, the strategy switch, the update
//! cadence, the everyday (motivation) and golem (orders) updates,
//! reactions, elixirs and safety mode. Class-specific slots live in
//! [`super::classes`].
//!
//! Synced RNG draws, in the order a quant can make them:
//! 1. first quant only: the first update delay (0x4b6ab3);
//! 2. every quant: the elixir timer's first poll (random start 0x48f6d0 via 0x48f760);
//! 3. when an update is due or forced: the update-frequency draw (0x4b68c7);
//! 4. inside the update, everyday strategy: the ask-period draw (0x4b63ff),
//!    then the ask timer's first poll, then the safety-exit timer's first
//!    poll (only in safety mode past the safety timer), then whatever the
//!    task's Process and the class StartWork/StartRelaxation draw (the
//!    hero's crazy draw 0x4e64c9 is the only one in behaviour code);
//! 5. outside the quant: the building-SOS draw (0x4b6e6d) on notify 0x48.

use super::classes::{self, ClassState};
use super::data::BehaviourDef;
use super::ids::{
    notify, Ask, EntityId, ModeTag, Motive, Strategy, TaskKind, TaskStatus, ELIXIRS_MAGIC_THREAT, ELIXIRS_ON_HIT,
    ELIXIRS_PERIODIC,
};
use super::modifiers::{ModifierExtender, ReflexQuery};
use super::motivator::{motive_of, Motivator};
use super::num::{self, draw24, unit_of};
use super::ports::{Env, TaskParams};
use super::settings::{Settings, HIT_ASK_HEALTH_PERCENT, SAFETY_EXIT_CHECK_PERIOD};
use m2_sim::num::Lcg;
use m2_sim::timers::{set as timer_set, Periodic};

/// Everything a behaviour call reads or changes besides the behaviour itself.
pub struct Ctx<'a, E: Env> {
    /// `eQuantImpl::current`, game ms.
    pub now: i64,
    /// `xScene::eQuantControl::Speed()` (read only when `m2AIFix1` is on).
    pub speed: f32,
    /// The synced generator (`xRnd::randomizer` inside quants).
    pub rng: &'a mut Lcg,
    /// Console settings.
    pub set: &'a Settings,
    /// The owner's Motivator, if it has one (0x4b8cf0).
    pub motivator: Option<&'a mut Motivator>,
    /// The owner's MotivationModifierExtender, if any (0x4b9ad0).
    pub modifiers: Option<&'a ModifierExtender>,
    /// Engine, task, party and targets services.
    pub env: &'a mut E,
}

impl<'a, E: Env> Ctx<'a, E> {
    /// 0x4f0ff0: the owner's motive, work without a Motivator.
    pub fn motive(&self) -> Motive {
        motive_of(self.motivator.as_deref())
    }
}

struct EnvQuery<'b, E: Env>(&'b E);
impl<E: Env> ReflexQuery for EnvQuery<'_, E> {
    fn health_percent(&self) -> f64 {
        let (c, m) = self.0.health();
        num::percent(c, m)
    }
    fn is_safe(&self) -> bool {
        self.0.is_safe()
    }
}

/// The base extender's state. Offsets are in the extender object.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub struct Behaviour {
    /// Subclass state and identity.
    pub class: ClassState,
    /// +0x2c lock: while non-zero nothing runs; bit 0 clears once `lock_ready`.
    pub lock: i32,
    /// +0x30 is_start: the first quant ran.
    pub is_start: bool,
    /// +0x31 is_force: run the next update without waiting for the deadline.
    pub is_force: bool,
    /// +0x32 is_dummy.
    pub is_dummy: bool,
    /// +0x33 is_attack_mode (AttackEntityTask, 0x4b3d00/0x4b3e30).
    pub is_attack_mode: bool,
    /// +0x34 is_safety_mode (fleeing to a safe building).
    pub is_safety_mode: bool,
    /// +0x35 is_lock_safety_mode: set while disabled (0x4b3620) and blocks safety changes.
    pub disabled: bool,
    /// +0x36 use_speed_elixir (read by task code [U]).
    pub use_speed_elixir: bool,
    /// +0x38 attack_target.
    pub attack_target: Option<EntityId>,
    /// +0x40 safety_timer deadline (0 = none).
    pub safety_timer: i64,
    /// +0x44 updatetimer deadline (0 = none).
    pub update_timer: i64,
    /// +0x48 elixir check timer (period m2Behaviour_UseElixirPeriod).
    pub elixir_timer: Periodic,
    /// +0x4c safety-exit check timer (period 0.8 s).
    pub safety_exit_timer: Periodic,
    /// +0x50 hero ask timer (jittered m2Behaviour_HeroAskPeriod).
    pub ask_timer: Periodic,
    /// +0x60 new_strategy (requested).
    pub new_strategy: Strategy,
    /// +0x64 current_strategy.
    pub current_strategy: Strategy,
    /// +0x68 fighter: who to react to, kept while a task holds the reaction.
    pub fighter: Option<EntityId>,
    /// +0x28 pending golem order (the order object lives with the task code).
    pub has_order: bool,
    /// +0x74 last task label sent to the panel.
    pub label: String,
}

impl Behaviour {
    /// Ctor 0x4b4c10 plus the def readers.
    pub fn new(def: &BehaviourDef) -> Self {
        Behaviour {
            class: ClassState::new(def),
            lock: def.lock as i32,
            is_start: false,
            is_force: false,
            is_dummy: def.is_dummy,
            is_attack_mode: false,
            is_safety_mode: false,
            disabled: false,
            use_speed_elixir: def.use_speed_elixir,
            attack_target: None,
            safety_timer: 0,
            update_timer: 0,
            elixir_timer: Periodic::default(),
            safety_exit_timer: Periodic::default(),
            ask_timer: Periodic::default(),
            new_strategy: Strategy::None,
            current_strategy: Strategy::None,
            fighter: None,
            has_order: false,
            label: String::new(),
        }
    }

    /// vt+0x30 GetPartyId (-1 for every class but the hero).
    pub fn party_id(&self) -> i32 {
        self.class.party_id()
    }

    // ---- notify handlers (OnNotify 0x4b6980) ----

    /// Notify 9, the quant: the base handler (0x4b69e6), then the
    /// subclass's own OnNotify part (only the guard tower's 0x4e7d80 has
    /// one), which runs even when the base part returned early.
    pub fn on_quant<E: Env>(&mut self, cx: &mut Ctx<E>) {
        self.base_quant(cx);
        classes::after_quant(self, cx);
    }

    /// 0x4b69e6: gating, lock release, first-quant setup, elixirs, cadence.
    fn base_quant<E: Env>(&mut self, cx: &mut Ctx<E>) {
        if !cx.env.alive() || !cx.env.game_mode() {
            return;
        }
        if self.lock != 0 {
            if self.lock & 1 == 0 || !cx.env.lock_ready() {
                return;
            }
            self.lock &= !1;
            if self.lock == 0 {
                self.enable(cx);
            }
            cx.env.unlocked();
        }
        if !self.is_start {
            if self.new_strategy != Strategy::None {
                if cx.env.current().is_some() {
                    cx.env.stop();
                }
                self.switch_strategy(cx);
            } else if self.current_strategy == Strategy::None {
                self.request_strategy(Strategy::Everyday, cx);
            }
            self.is_start = true;
            let r = draw24(cx.rng);
            self.update_timer = timer_set(cx.now, num::first_update_secs(cx.set.update_period, r));
        }
        if self.elixir_timer.poll(cx.now, cx.set.use_elixir_period, cx.rng) && cx.motive() == Motive::Work {
            cx.env.use_elixir(&ELIXIRS_PERIODIC);
        }
        self.cadence(cx);
    }

    /// 0x4b68a0: run the update when due (or forced) and a draw passes the
    /// update frequency, then schedule the next one.
    fn cadence<E: Env>(&mut self, cx: &mut Ctx<E>) {
        if !self.is_force && (self.update_timer == 0 || cx.now < self.update_timer) {
            return;
        }
        let r = draw24(cx.rng);
        // fcomp [freq]; test ah,0x41; jp: pass when u <= freq.
        if !(unit_of(r) <= cx.set.update_frequency as f64) {
            return;
        }
        self.is_force = false;
        self.update(cx);
        let speed = cx.set.ai_fix1.then_some(cx.speed);
        self.update_timer = cx.now + num::update_delay_ms(cx.set.update_period, speed);
    }

    /// Notify 7 (0x4b6b56): refresh the GoSafetyBuilding dynamic params
    /// while in safety mode (0x4b5b40), then the class hook (vt+0x4c).
    pub fn on_spawn<E: Env>(&mut self, cx: &mut Ctx<E>) {
        if self.is_safety_mode {
            if let Some(d) = self.class.go_safety_dynamic() {
                cx.env.set_dynamic(TaskKind::GoSafetyBuilding, d);
            }
        }
        classes::on_spawn(self, cx);
    }

    /// Notify 0x7ffffff1 (once, after creation): class PostInit (vt+0x50).
    /// The tag lookup and Task::Init of every task (0x4b40d0) are task code.
    pub fn on_init<E: Env>(&mut self, cx: &mut Ctx<E>) {
        classes::post_init(self, cx);
    }

    /// Notify 0x30 (0x4b7116).
    pub fn on_force<E: Env>(&mut self, cx: &mut Ctx<E>) {
        if self.lock == 0 && cx.env.alive() {
            self.is_force = true;
        }
    }

    /// Notify 0x32 (0x4b714a): stop, force an update, leave the party.
    pub fn on_party_leave<E: Env>(&mut self, cx: &mut Ctx<E>) {
        if cx.env.current().is_some() {
            cx.env.stop();
        }
        self.is_force = true;
        let p = self.party_id();
        if p != -1 {
            cx.env.leave(p);
        }
        self.class.set_party(-1, -1);
    }

    /// Notify 0x45 (0x4b7083): an ally calls for help against `e`.
    pub fn on_help<E: Env>(&mut self, e: Option<EntityId>, cx: &mut Ctx<E>) -> bool {
        if self.lock != 0 || !cx.env.alive() {
            return false;
        }
        self.react(false, false, 1, e, cx)
    }

    /// Notify 0x46 (0x4b6ff2): drink a magic-protection elixir. No lock or alive check.
    pub fn on_magic_threat<E: Env>(&mut self, cx: &mut Ctx<E>) -> bool {
        cx.env.use_elixir(&ELIXIRS_MAGIC_THREAT)
    }

    /// Notify 0x47 (0x4b6b79): hit by `attacker` (payload +8) with `pct`
    /// (payload +0xc, f32).
    pub fn on_hit<E: Env>(&mut self, attacker: Option<EntityId>, pct: f32, cx: &mut Ctx<E>) -> bool {
        if self.lock != 0 || !cx.env.alive() {
            return false;
        }
        if cx.env.is_hero() && !cx.env.is_healer() {
            let (c, m) = cx.env.health();
            // fcomp [60.0]; test ah,0x41; jp: ask when hp% <= 60.
            if num::percent(c, m) <= HIT_ASK_HEALTH_PERCENT as f64 && !cx.env.has_health_potion() {
                cx.env.ask(Ask::Help);
            }
        }
        // fldz; fcomp [pct]: continue when 0 <= pct.
        if !(0.0 <= pct) {
            return false;
        }
        if attacker.is_some() {
            cx.env.use_elixir(&ELIXIRS_ON_HIT);
        }
        self.react(true, false, 1, attacker, cx)
    }

    /// Notify 0x48 (0x4b6d47): `building` (payload +8) asks for help
    /// against `enemy` (+0xc). The owner's own guild is always answered;
    /// another building only when a synced draw `u <= sos` (Unit +0x24).
    /// `sos_chance` is `None` when the owner has no Unit extender (no draw).
    pub fn on_building_sos<E: Env>(&mut self, building: EntityId, enemy: Option<EntityId>, cx: &mut Ctx<E>) -> bool {
        if self.lock != 0 || !cx.env.alive() {
            return false;
        }
        let Some(enemy) = enemy else { return false };
        let Some(chance) = cx.env.sos_chance() else { return false };
        if cx.env.home() == Some(building) {
            return self.react(true, false, 3, Some(enemy), cx);
        }
        let r = draw24(cx.rng);
        if unit_of(r) <= chance as f64 {
            return self.react(true, false, 3, Some(enemy), cx);
        }
        false
    }

    /// Notify 0x4a (0x4b6fdb): react to the payload entity when non-null.
    pub fn on_react<E: Env>(&mut self, e: Option<EntityId>, cx: &mut Ctx<E>) -> bool {
        match e {
            Some(_) => self.react(true, false, 1, e, cx),
            None => false,
        }
    }

    /// Notify 0x4b (0x4b6b6b): class hook vt+0x54 (caravan arrival).
    pub fn on_arrived<E: Env>(&mut self, cx: &mut Ctx<E>) -> Option<classes::CaravanArrival> {
        classes::on_arrived(self, cx)
    }

    /// Notifies 0x4d and 0x50 (0x4b740f): death.
    pub fn on_death<E: Env>(&mut self, cx: &mut Ctx<E>) {
        if cx.env.current().is_some() {
            cx.env.stop();
        }
        if self.is_safety_mode {
            self.leave_safety(cx);
        }
        let p = self.party_id();
        if p != -1 {
            cx.env.leave(p);
        }
    }

    /// Notify 0x4e (0x4b7609): revived.
    pub fn on_revive<E: Env>(&mut self, cx: &mut Ctx<E>) {
        self.is_force = true;
        cx.env.revived(self.party_id());
    }

    /// Notify 0x4f (0x4b713e → 0x4b3620): disable.
    pub fn on_disable<E: Env>(&mut self, cx: &mut Ctx<E>) {
        if cx.env.current().is_some() {
            cx.env.stop();
        }
        self.disabled = true;
        cx.env.quant_enabled(false);
        cx.env.mover_reset();
        let p = self.party_id();
        if p != -1 {
            cx.env.disabled(p);
        }
    }

    /// Notify 0x5b (0x4b70ca, gated) and 0x5c (0x4b70f1, not gated): a
    /// party member's reaction is relayed, without broadcasting again.
    pub fn on_party_react<E: Env>(&mut self, id: u32, e: Option<EntityId>, cx: &mut Ctx<E>) -> bool {
        if id == notify::PARTY_REACT {
            if self.lock != 0 || !cx.env.alive() {
                return false;
            }
            self.react(true, true, 1, e, cx)
        } else {
            self.react(false, true, 1, e, cx)
        }
    }

    /// Event 0x6ad122 for heroes (0x4e5d70 → 0x56d110): drink a health
    /// potion when the own health percent is below m2Health_MinPercent.
    pub fn on_health_event<E: Env>(&mut self, cx: &mut Ctx<E>) -> bool {
        if !matches!(self.class, ClassState::Hero(_)) {
            return false;
        }
        let (c, m) = cx.env.health();
        // fcomp; test ah,5; jp: strictly below.
        num::percent(c, m) < cx.set.health_min_percent as f64 && cx.env.drink_potion(true)
    }

    /// Event 0x6ad121 for heroes (0x569360): the same for mana.
    pub fn on_mana_event<E: Env>(&mut self, cx: &mut Ctx<E>) -> bool {
        if !matches!(self.class, ClassState::Hero(_)) {
            return false;
        }
        let (c, m) = cx.env.mana();
        num::percent(c, m) < cx.set.mana_min_percent as f64 && cx.env.drink_potion(false)
    }

    // ---- strategy ----

    /// 0x4b6100: ask for a strategy; switch now when the task allows it.
    pub fn request_strategy<E: Env>(&mut self, s: Strategy, cx: &mut Ctx<E>) {
        if !cx.env.has_group(s) {
            return; // logs "Strategy %1% not found"
        }
        if self.current_strategy == s {
            return;
        }
        self.new_strategy = s;
        if cx.env.current().is_none() || cx.env.can_stop() {
            if cx.env.current().is_some() {
                cx.env.stop();
            }
            self.switch_strategy(cx);
        }
    }

    /// 0x4b5870: make the requested strategy current.
    fn switch_strategy<E: Env>(&mut self, cx: &mut Ctx<E>) {
        self.current_strategy = self.new_strategy;
        match self.new_strategy {
            Strategy::Everyday => {
                if let Some(m) = cx.motivator.as_deref_mut() {
                    m.set_refresh(true);
                }
            }
            Strategy::Golem => {
                if let Some(m) = cx.motivator.as_deref_mut() {
                    m.set_refresh(false);
                }
                if self.has_order {
                    cx.env.execute_order();
                    self.has_order = false;
                }
            }
            Strategy::None => {}
        }
        self.new_strategy = Strategy::None;
    }

    /// 0x4b6780: one behaviour update.
    fn update<E: Env>(&mut self, cx: &mut Ctx<E>) {
        if self.new_strategy != Strategy::None && (cx.env.current().is_none() || cx.env.can_stop()) {
            if cx.env.current().is_some() {
                cx.env.stop();
            }
            self.switch_strategy(cx);
        }
        if !self.everyday(cx) && self.golem(cx) {
            if cx.env.current().is_some() {
                cx.env.stop();
            }
            self.request_strategy(Strategy::Everyday, cx);
        }
        let label = cx.env.label();
        if label != self.label {
            self.label = label;
            cx.env.task_label_changed();
        }
    }

    /// 0x4b5950: golem update; true when the order is done (back to everyday).
    fn golem<E: Env>(&mut self, cx: &mut Ctx<E>) -> bool {
        if self.current_strategy != Strategy::Golem {
            return true;
        }
        if self.is_safety_mode {
            self.leave_safety(cx);
        }
        if cx.env.current().is_none() {
            return true;
        }
        if cx.env.process() == TaskStatus::Working {
            return false;
        }
        if !self.has_order {
            return true;
        }
        cx.env.stop();
        cx.env.execute_order();
        self.has_order = false;
        false
    }

    /// 0x4b63f0: everyday update; false when the strategy is not everyday.
    fn everyday<E: Env>(&mut self, cx: &mut Ctx<E>) -> bool {
        if self.current_strategy != Strategy::Everyday {
            return false;
        }
        let r = draw24(cx.rng);
        let period = num::ask_period(cx.set.hero_ask_period, r);
        if self.ask_timer.poll(cx.now, period, cx.rng)
            && cx.env.is_hero()
            && cx.env.current() == Some(TaskKind::SearchAdventure)
            && !self.is_attack_mode
        {
            cx.env.ask(Ask::Bored);
        }
        if self.is_safety_mode
            && self.safety_timer != 0
            && cx.now >= self.safety_timer
            && self.safety_exit_timer.poll(cx.now, SAFETY_EXIT_CHECK_PERIOD, cx.rng)
            && cx.modifiers.is_some_and(|mm| mm.leave_ok(&EnvQuery(&*cx.env)))
        {
            if cx.env.current().is_some() && cx.env.can_stop() {
                cx.env.stop();
            }
            self.leave_safety(cx);
        }
        if cx.env.current().is_none() {
            let m = cx.motive();
            self.restart_motive(m, cx);
        }
        let Some(_) = cx.env.current() else { return true };
        if cx.env.process() == TaskStatus::Working {
            return true;
        }
        if cx.env.succeeded() {
            let name = cx.env.current();
            if !(name == Some(TaskKind::AttackEntity) && cx.motive() == Motive::Relaxation) {
                if let Some(m) = cx.motivator.as_deref_mut() {
                    m.task_done();
                }
            }
        } else if cx.env.current() == Some(TaskKind::Sleep) && self.fighter.is_some() {
            cx.env.stop();
            let f = self.fighter;
            self.react(false, false, 1, f, cx);
            return true;
        }
        let prev = cx.env.current();
        cx.env.stop();
        let m = cx.motive();
        self.start_motive(m, prev, cx);
        true
    }

    /// 0x4b4080 via 0x4b3540 / 0x4b35b0: Mover vt+0x68(0), then the class's
    /// StartWork (vt+0x40) or StartRelaxation (vt+0x44) with the previous task.
    fn start_motive<E: Env>(&mut self, m: Motive, prev: Option<TaskKind>, cx: &mut Ctx<E>) {
        cx.env.mover_mode(false);
        match m {
            Motive::Work => classes::start_work(self, prev, cx),
            Motive::Relaxation => classes::start_relaxation(self, prev, cx),
        }
    }

    /// 0x4b59c0 (only called without a task): restart by motive.
    fn restart_motive<E: Env>(&mut self, m: Motive, cx: &mut Ctx<E>) {
        if cx.env.current().is_some() && cx.env.can_stop() {
            return;
        }
        let prev = cx.env.current();
        if prev.is_some() {
            cx.env.stop();
        }
        cx.env.send_mode(ModeTag::Everyday);
        self.start_motive(m, prev, cx);
    }

    // ---- reactions, safety, attack mode ----

    /// 0x4b5b90(a, no_broadcast, reason, e): remember `e` as the fighter and
    /// tell the party (unless `no_broadcast`), let the current task take the
    /// reaction (vt+0x3c), else clear the fighter and call the class React
    /// (vt+0x58). Returns the class's answer (false when the task took it).
    pub fn react<E: Env>(&mut self, a: bool, no_broadcast: bool, reason: u32, e: Option<EntityId>, cx: &mut Ctx<E>) -> bool {
        if let Some(t) = e {
            self.fighter = Some(t);
            if !no_broadcast {
                let p = self.party_id();
                if p != -1 {
                    cx.env.broadcast_react(p, a, t);
                }
            }
        }
        if cx.env.current().is_some() && cx.env.handles_react(e) {
            return false;
        }
        self.fighter = None;
        classes::react(self, reason, e, cx)
    }

    /// 0x4b6290: enter safety mode (from HealthReflex / SafetyReflex).
    pub fn enter_safety<E: Env>(&mut self, cx: &mut Ctx<E>) {
        if self.disabled || self.current_strategy == Strategy::Golem {
            return;
        }
        if cx.env.fearless() {
            return;
        }
        if cx.env.alive() {
            if cx.env.current().is_some() {
                cx.env.stop();
            }
            cx.env.send_mode(ModeTag::Fear);
            cx.env.mover_reset();
            cx.env.mover_mode(true);
            self.start_fear_task(cx);
        }
        self.is_safety_mode = true;
        self.safety_timer = timer_set(cx.now, cx.set.safety_timer);
    }

    /// 0x4b5a90: try GoSafetyBuildingFearTask {0, 0}, give it the class's
    /// dynamic params (vt+0x48), make it current.
    fn start_fear_task<E: Env>(&mut self, cx: &mut Ctx<E>) -> bool {
        let k = TaskKind::GoSafetyBuildingFear;
        if !cx.env.try_start(k, &TaskParams::GoSafety { homeless: false, b5: false }) {
            return false;
        }
        if let Some(d) = self.class.go_safety_dynamic() {
            cx.env.set_dynamic(k, d);
        }
        cx.env.set_current(k);
        true
    }

    /// 0x4b3410: leave safety mode (callers 0x4b5950, 0x4b63f0, death, and
    /// the building SOS 0x54b080 which makes hiding heroes fearless).
    pub fn leave_safety<E: Env>(&mut self, cx: &mut Ctx<E>) {
        if self.disabled {
            return;
        }
        if cx.env.alive() && !self.is_attack_mode {
            cx.env.send_mode(ModeTag::Everyday);
        }
        self.safety_timer = 0;
        self.is_safety_mode = false;
    }

    /// 0x4b3d00 (called by AttackEntityTask 0x50c600): enter attack mode.
    /// The Mover vt+0x68 argument is not recovered [U]; `true` is passed.
    pub fn enter_attack_mode<E: Env>(&mut self, e: EntityId, cx: &mut Ctx<E>) {
        if cx.env.alive() {
            cx.env.send_mode(ModeTag::Attack);
            cx.env.mover_reset();
            cx.env.mover_mode(true);
        }
        self.attack_target = Some(e);
        self.is_attack_mode = true;
    }

    /// 0x4b3e30 (called by AttackEntityTask 0x50c730): leave attack mode,
    /// back to the everyday tag, then notify 0x36. Mover argument [U].
    pub fn leave_attack_mode<E: Env>(&mut self, cx: &mut Ctx<E>) {
        if cx.env.alive() {
            cx.env.send_mode(ModeTag::Everyday);
            cx.env.mover_reset();
            cx.env.mover_mode(false);
            cx.env.notify_owner(0x36);
        }
        self.attack_target = None;
        self.is_attack_mode = false;
    }

    /// 0x4b38b0: enable after the lock clears.
    fn enable<E: Env>(&mut self, cx: &mut Ctx<E>) {
        self.disabled = false;
        cx.env.quant_enabled(true);
        let p = self.party_id();
        if p != -1 {
            cx.env.rejoin(p);
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use super::super::data::BehaviourClass;
    use super::super::ids::ElixirType;
    use super::super::ports::{DynamicParams, PartyPort, TaskPort, UnitPort};

    /// A scripted environment that records calls.
    #[derive(Default)]
    pub struct Mock {
        pub task: Option<TaskKind>,
        pub status: Option<TaskStatus>,
        pub succeeded: bool,
        pub can_stop: bool,
        pub handles: bool,
        pub alive: bool,
        pub hero: bool,
        pub health: (f32, f32),
        pub potion: bool,
        pub home: Option<EntityId>,
        pub sos: Option<f32>,
        pub startable: Vec<TaskKind>,
        pub attackable: bool,
        pub log: Vec<String>,
    }

    impl Mock {
        pub fn new() -> Self {
            Mock { alive: true, can_stop: true, health: (100.0, 100.0), sos: Some(0.5), attackable: true, ..Default::default() }
        }
    }

    impl TaskPort for Mock {
        fn has_group(&self, _s: Strategy) -> bool {
            true
        }
        fn current(&self) -> Option<TaskKind> {
            self.task
        }
        fn can_stop(&mut self) -> bool {
            self.can_stop
        }
        fn process(&mut self) -> TaskStatus {
            self.log.push("process".into());
            self.status.unwrap_or(TaskStatus::Working)
        }
        fn succeeded(&mut self) -> bool {
            self.succeeded
        }
        fn handles_react(&mut self, _e: Option<EntityId>) -> bool {
            self.handles
        }
        fn label(&self) -> String {
            self.task.map_or(String::new(), |t| t.name().to_string())
        }
        fn stop(&mut self) {
            self.log.push(format!("stop {:?}", self.task));
            self.task = None;
        }
        fn try_start(&mut self, kind: TaskKind, params: &TaskParams) -> bool {
            self.log.push(format!("try {kind:?} {params:?}"));
            self.startable.contains(&kind)
        }
        fn init(&mut self, kind: TaskKind, params: &TaskParams) {
            self.log.push(format!("init {kind:?} {params:?}"));
        }
        fn set_current(&mut self, kind: TaskKind) {
            self.log.push(format!("current {kind:?}"));
            self.task = Some(kind);
            self.status = Some(TaskStatus::Working);
        }
        fn set_dynamic(&mut self, kind: TaskKind, params: DynamicParams) {
            self.log.push(format!("dynamic {kind:?} {params:?}"));
        }
        fn choose_best(&mut self, list: &[TaskKind]) -> Option<TaskKind> {
            list.iter().copied().find(|k| self.startable.contains(k))
        }
        fn evaluate(&mut self, kind: TaskKind, _p: &TaskParams) -> Option<Option<EntityId>> {
            self.startable.contains(&kind).then_some(Some(EntityId(7)))
        }
        fn execute_order(&mut self) {
            self.log.push("order".into());
        }
    }

    impl UnitPort for Mock {
        fn alive(&self) -> bool {
            self.alive
        }
        fn game_mode(&self) -> bool {
            true
        }
        fn lock_ready(&self) -> bool {
            true
        }
        fn unlocked(&mut self) {}
        fn is_hero(&self) -> bool {
            self.hero
        }
        fn is_healer(&self) -> bool {
            false
        }
        fn health(&self) -> (f32, f32) {
            self.health
        }
        fn mana(&self) -> (f32, f32) {
            (100.0, 100.0)
        }
        fn has_health_potion(&self) -> bool {
            self.potion
        }
        fn use_elixir(&mut self, types: &[ElixirType]) -> bool {
            self.log.push(format!("elixir {types:?}"));
            false
        }
        fn drink_potion(&mut self, health: bool) -> bool {
            self.log.push(format!("potion {health}"));
            true
        }
        fn ask(&mut self, ask: Ask) {
            self.log.push(format!("ask {ask:?}"));
        }
        fn home(&self) -> Option<EntityId> {
            self.home
        }
        fn is_dead(&self, _e: EntityId) -> bool {
            false
        }
        fn home_override(&mut self) -> bool {
            false
        }
        fn sos_chance(&self) -> Option<f32> {
            self.sos
        }
        fn in_building(&self) -> bool {
            false
        }
        fn fearless(&self) -> bool {
            false
        }
        fn is_safe(&self) -> bool {
            true
        }
        fn send_mode(&mut self, tag: ModeTag) {
            self.log.push(format!("mode {tag:?}"));
        }
        fn notify_owner(&mut self, id: u32) {
            self.log.push(format!("notify {id:#x}"));
        }
        fn mover_reset(&mut self) {}
        fn mover_mode(&mut self, _arg: bool) {}
        fn quant_enabled(&mut self, _on: bool) {}
        fn can_attack(&mut self, _e: EntityId) -> bool {
            self.attackable
        }
        fn task_label_changed(&mut self) {}
        fn adopt_home(&mut self, _t: EntityId) {}
        fn claim_repair(&mut self, _t: EntityId) {}
        fn tower_active(&self) -> bool {
            true
        }
        fn tower_sensor_setup(&mut self) {}
    }

    impl PartyPort for Mock {
        fn broadcast_react(&mut self, party: i32, a: bool, e: EntityId) {
            self.log.push(format!("broadcast {party} {a} {e:?}"));
        }
        fn leave(&mut self, _p: i32) {}
        fn rejoin(&mut self, _p: i32) {}
        fn disabled(&mut self, _p: i32) {}
        fn revived(&mut self, _p: i32) {}
    }

    pub fn def(class: BehaviourClass) -> BehaviourDef {
        BehaviourDef {
            class,
            use_speed_elixir: false,
            is_dummy: false,
            lock: 0,
            crazy_factor: None,
            party_id: None,
            party_rank: None,
            smart: true,
            target_manager: None,
            purchase_manager: None,
            unknown: vec![],
        }
    }

    #[test]
    fn first_quant_draw_order() {
        let set = Settings::default();
        let mut rng = Lcg::new(12345);
        let mut env = Mock::new();
        env.hero = true;
        env.startable = vec![TaskKind::SearchAdventure];
        let mut b = Behaviour::new(&def(BehaviourClass::Guard));
        let mut mot = Motivator::default();
        let mut cx = Ctx { now: 1000, speed: 1.0, rng: &mut rng, set: &set, motivator: Some(&mut mot), modifiers: None, env: &mut env };
        b.on_quant(&mut cx);
        // Draw 1: first update delay; draw 2: elixir timer random start.
        assert_eq!(cx.rng.counter, 2);
        assert_eq!(b.current_strategy, Strategy::Everyday);
        let mut r = Lcg::new(12345);
        let r1 = draw24(&mut r);
        assert_eq!(b.update_timer, 1000 + (num::first_update_secs(0.1, r1) as f64 * 1000.0).trunc() as i64);
        let r2 = draw24(&mut r) as f64;
        assert_eq!(b.elixir_timer.deadline, 1000 + (r2 * 10.0 * num::TWO_POW_M24 * 1000.0).trunc() as i64);
        assert!(env.log.iter().any(|l| l.starts_with("elixir")));
        // Not due: no more draws.
        let mut cx = Ctx { now: 1001, speed: 1.0, rng: &mut rng, set: &set, motivator: Some(&mut mot), modifiers: None, env: &mut env };
        b.on_quant(&mut cx);
        assert_eq!(cx.rng.counter, 2);
        // Due: cadence draw, then ask-period draw and ask random start, then the guard's StartWork.
        let due = b.update_timer;
        let mut cx = Ctx { now: due, speed: 1.0, rng: &mut rng, set: &set, motivator: Some(&mut mot), modifiers: None, env: &mut env };
        b.on_quant(&mut cx);
        assert_eq!(cx.rng.counter, 5);
        assert_eq!(b.update_timer, due + 100);
    }

    #[test]
    fn sos_draws_only_for_other_buildings() {
        let set = Settings::default();
        let mut rng = Lcg::new(1);
        let mut env = Mock::new();
        env.home = Some(EntityId(3));
        let mut b = Behaviour::new(&def(BehaviourClass::Guard));
        let mut cx = Ctx { now: 0, speed: 1.0, rng: &mut rng, set: &set, motivator: None, modifiers: None, env: &mut env };
        assert!(b.on_building_sos(EntityId(3), Some(EntityId(9)), &mut cx));
        assert_eq!(cx.rng.counter, 0);
        b.on_building_sos(EntityId(4), Some(EntityId(9)), &mut cx);
        assert_eq!(cx.rng.counter, 1);
        b.on_building_sos(EntityId(4), None, &mut cx);
        assert_eq!(cx.rng.counter, 1);
    }

    #[test]
    fn hit_asks_and_reacts() {
        let set = Settings::default();
        let mut rng = Lcg::new(1);
        let mut env = Mock::new();
        env.hero = true;
        env.health = (60.0, 100.0);
        let mut b = Behaviour::new(&def(BehaviourClass::Hero));
        let mut cx = Ctx { now: 0, speed: 1.0, rng: &mut rng, set: &set, motivator: None, modifiers: None, env: &mut env };
        assert!(b.on_hit(Some(EntityId(5)), 0.1, &mut cx));
        assert!(!b.on_hit(Some(EntityId(5)), -0.1, &mut cx));
        assert_eq!(env.log.iter().filter(|l| *l == "ask Help").count(), 2);
        assert!(env.log.iter().any(|l| l.starts_with("init AttackEntity ReactAttack { reason: 1")));
        assert_eq!(rng.counter, 0);
    }

    #[test]
    fn safety_enter_and_leave() {
        let set = Settings::default();
        let mut rng = Lcg::new(1);
        let mut env = Mock::new();
        env.startable = vec![TaskKind::GoSafetyBuildingFear];
        let mut b = Behaviour::new(&def(BehaviourClass::Peasant));
        b.current_strategy = Strategy::Everyday;
        let mut cx = Ctx { now: 500, speed: 1.0, rng: &mut rng, set: &set, motivator: None, modifiers: None, env: &mut env };
        b.enter_safety(&mut cx);
        assert!(b.is_safety_mode);
        assert_eq!(b.safety_timer, 5500);
        assert_eq!(cx.env.task, Some(TaskKind::GoSafetyBuildingFear));
        assert!(cx.env.log.iter().any(|l| l.starts_with("dynamic GoSafetyBuildingFear")));
        b.leave_safety(&mut cx);
        assert!(!b.is_safety_mode && b.safety_timer == 0);
        // Golem strategy blocks entering.
        b.current_strategy = Strategy::Golem;
        b.enter_safety(&mut cx);
        assert!(!b.is_safety_mode);
    }

    #[test]
    fn everyday_counts_finished_tasks() {
        let set = Settings::default();
        let mut rng = Lcg::new(1);
        let mut env = Mock::new();
        env.task = Some(TaskKind::Patrol);
        env.status = Some(TaskStatus::Done);
        env.succeeded = true;
        env.home = Some(EntityId(2));
        let mut b = Behaviour::new(&def(BehaviourClass::Guard));
        b.current_strategy = Strategy::Everyday;
        let mut mot = Motivator { max_tasks: [4, 2], ..Motivator::default() };
        let mut cx = Ctx { now: 100, speed: 1.0, rng: &mut rng, set: &set, motivator: Some(&mut mot), modifiers: None, env: &mut env };
        assert!(b.everyday(&mut cx));
        assert_eq!(mot.counters[0], 1);
        assert_eq!(mot.values[0].value, 25.0);
        assert_eq!(env.task, Some(TaskKind::Patrol));
        assert_eq!(rng.counter, 2); // ask-period jitter + ask timer start
    }
}
