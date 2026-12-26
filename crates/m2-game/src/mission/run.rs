//! Running a [`MissionScript`]: trigger and quest polling, and the threads
//! that play action lists with their delays.
//!
//! Traced behaviour (docs/missions.md):
//!
//! * Triggers (`xHelper::eTrigger::Quant`, scene.dll 0x100d4d90) are checked
//!   every 0.25 s of game time while the game runs. A disabled trigger is
//!   skipped. A plain trigger turns on once, the first time its condition
//!   holds; an `autoreset` trigger is set on or off by its condition at every
//!   check. Turning on starts the action list (`eTrigger::On` 0x100d4bb0,
//!   action vt+0xc); turning off resets the condition (vt+0x10).
//! * Quests (`Game::SC_Quest` quant 0x669310, every 0.25 s from 0x6675b0):
//!   an Active, enabled quest launches when its launch condition holds
//!   (event 0x6ad19e, banners); a launched quest wins when its victory
//!   condition holds (victory reaction, state Victory, event 0x6ad1a0),
//!   else fails when its defeat condition holds (defeat reaction, state
//!   Defeat). Victory is checked before defeat.
//! * `Win mission` (`eAtom_Win_Mission` 0x6e0a70): with no `Kingdoms` the
//!   local player wins; otherwise the listed kingdoms win and the others
//!   lose. `Lose mission` mirrors it.

use std::sync::Arc;

use m2_sdl::Node;

use super::{compare, Action, Cmd, Cond, MissionScript, QuestState, Term};

/// Trigger and quest check period (0.25 s, the `0.25` passed to the timer in
/// 0x100d4d90 and the `0x3e800000` in 0x6675b0).
pub const POLL_MS: i64 = 250;

/// The world as the mission script sees it.
pub trait MissionWorld {
    /// Evaluate a world term (`Arrival`, `Annihilation`, `Building exist`
    /// ...). `subject` is the entity of an enclosing `entity.for_each`.
    /// `None` when the term is not supported (counts as false).
    fn term(&mut self, t: &Term, subject: Option<u32>) -> Option<bool>;
    /// Carry out a world action. Returns false when it is not supported.
    fn action(&mut self, a: &Action, subject: Option<u32>) -> bool;
    /// RandomizationManager +0x3c (getter 0x41b0d0), read by
    /// eAtom_is_randomization_started (eval 0x418630) [O]. The game sets it
    /// on 0x3304 (0x4094b0 → setter 0x41b0b0, "Randomizer::
    /// EnableRandomization"): in multiplayer the server's randomizer mode,
    /// in a single or campaign mission the mission menu's `but_random`
    /// box (profile +0xaaccd, 0x607b60; campaign +0xaaccc, 0x6035e0). m2
    /// has no such box, so it is off, as in every game save read [S].
    fn randomization(&self) -> bool {
        false
    }
    /// Entities an `entity.for_each` selector picks.
    fn select(&mut self, selector: &Node) -> Vec<u32>;
    /// A uniform draw in `0..n` (n > 0).
    fn random(&mut self, n: u32) -> u32;
    /// Length of a game day in seconds (`m2LongDay`).
    fn day_seconds(&self) -> f64;
    /// The current game day (for `Counter {type days}`).
    fn day(&self) -> i64;
    /// Game time (ms) of the next new-day event (0x6ad085) after `now`.
    /// By default the next multiple of the day length.
    fn next_day_ms(&self, now: i64) -> i64 {
        let day = (self.day_seconds() * 1000.0) as i64;
        (now.div_euclid(day.max(1)) + 1) * day.max(1)
    }
    /// Is this kingdom name the local player's (`player`, or its descriptor)?
    fn is_player_kingdom(&self, name: &str) -> bool;
    /// The commands of cut-scene `name` (`entity/css/NAME.def`, its `{css
    /// ...}` block), which `css.play` runs as a script of their own
    /// (SC_PlayCSS 0x6937e0 spawns the CSS entity; the CSS manager plays
    /// it). None when there is no such cut-scene.
    fn css_commands(&mut self, _name: &str) -> Option<Vec<Cmd>> {
        None
    }
    /// Not yet: the action runs on a later quant (a Message box while a
    /// cut-scene plays, 0x6ea810 suspends without showing it).
    fn holds(&mut self, _a: &Action) -> bool {
        false
    }
    /// After running the action the thread waits until the player closes
    /// what it showed ([`Mission::close_message`]): a single-player
    /// Message box (eStack::Suspend in 0x6ea810 until CloseM2MsgBox).
    fn waits_for_player(&mut self, _a: &Action) -> bool {
        false
    }
}

/// What the script reports to the presentation.
#[derive(Debug, Clone, PartialEq)]
pub enum MissionEvent {
    TriggerOn(String),
    QuestLaunched(String),
    QuestDone {
        name: String,
        state: QuestState,
    },
    /// The local player won (`true`) or lost.
    End {
        victory: bool,
    },
    Console(String),
    /// A term or action the world does not support (reported once each).
    Unsupported(String),
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TriggerState {
    pub on: bool,
    pub disabled: bool,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuestRun {
    pub state: QuestState,
    pub launched: bool,
    /// `Update quest {enabled off}` (SC_Quest +9).
    pub disabled: bool,
    pub launched_ms: Option<i64>,
}

enum Frame {
    Block {
        cmds: Arc<Vec<Cmd>>,
        pc: usize,
    },
    While {
        cond: Arc<Cond>,
        body: Arc<Vec<Cmd>>,
    },
    ForEach {
        body: Arc<Vec<Cmd>>,
        items: Vec<u32>,
        next: usize,
    },
}

/// One running action list.
pub struct Thread {
    frames: Vec<Frame>,
    /// Game ms before which the thread waits.
    wait_until: i64,
    /// The quant it last ran in (a thread runs once per quant).
    last: Option<i64>,
    /// The `script` entity of the innermost `entity.for_each`.
    subject: Option<u32>,
    /// Who started it (trigger or quest name), for debugging.
    pub owner: String,
    /// Waits for the player to close a message box.
    pub waiting: bool,
}

/// Commands run per thread per quant before it is forced to yield (a
/// `while` without a delay would otherwise never return).
const STEP_BUDGET: usize = 256;

pub struct Mission {
    pub script: Arc<MissionScript>,
    pub triggers: Vec<TriggerState>,
    pub quests: Vec<QuestRun>,
    pub threads: Vec<Thread>,
    next_poll: i64,
    /// Day each `Counter {type days}` term started counting, by the term's
    /// [`Term::uid`](super::Term::uid).
    counters: Vec<(usize, i64)>,
    pub ended: Option<bool>,
    pub events: Vec<MissionEvent>,
    reported: Vec<String>,
}

impl Mission {
    pub fn new(script: MissionScript) -> Mission {
        let triggers = script
            .triggers
            .iter()
            .map(|t| TriggerState {
                on: false,
                disabled: t.disabled,
            })
            .collect();
        let quests = script
            .quests
            .iter()
            .map(|q| QuestRun {
                state: q.state,
                launched: false,
                disabled: q.disabled,
                launched_ms: None,
            })
            .collect();
        Mission {
            script: Arc::new(script),
            triggers,
            quests,
            threads: Vec::new(),
            next_poll: 0,
            counters: Vec::new(),
            ended: None,
            events: Vec::new(),
            reported: Vec::new(),
        }
    }

    pub fn trigger_on(&self, name: &str) -> bool {
        self.script
            .trigger(name)
            .is_some_and(|i| self.triggers[i].on)
    }

    pub fn quest_state(&self, name: &str) -> Option<QuestState> {
        self.script.quest(name).map(|i| self.quests[i].state)
    }

    fn unsupported(&mut self, what: &str) {
        if !self.reported.iter().any(|r| r == what) {
            self.reported.push(what.to_owned());
            self.events.push(MissionEvent::Unsupported(what.to_owned()));
        }
    }

    /// One game quant at game time `now` (ms): checks triggers and quests when
    /// their 0.25 s period is due, then runs the threads.
    pub fn quant(&mut self, w: &mut dyn MissionWorld, now: i64) {
        if self.ended.is_some() {
            return;
        }
        if now >= self.next_poll {
            self.next_poll = now - now.rem_euclid(POLL_MS) + POLL_MS;
            self.poll_triggers(w, now);
            self.poll_quests(w, now);
        }
        self.run_threads(w, now);
    }

    fn poll_triggers(&mut self, w: &mut dyn MissionWorld, now: i64) {
        for i in 0..self.script.triggers.len() {
            if self.triggers[i].disabled {
                continue;
            }
            let s = self.script.clone();
            let cond = &s.triggers[i].cond;
            if s.triggers[i].autoreset {
                let v = self.eval(w, cond, None);
                self.set_on(w, i, v, now);
            } else if !self.triggers[i].on && self.eval(w, cond, None) {
                self.set_on(w, i, true, now);
            }
        }
    }

    /// `eTrigger::On`: start the actions when turned on, reset the
    /// condition's counters when turned off.
    fn set_on(&mut self, w: &mut dyn MissionWorld, i: usize, on: bool, now: i64) {
        if self.triggers[i].on == on {
            return;
        }
        self.triggers[i].on = on;
        let s = self.script.clone();
        let t = &s.triggers[i];
        // `M2_TRACE_TRIGGERS=1`: one line a state change, to diff against
        // tools/oracle/record_triggers.js (index = file order, as the
        // game's trigger vector).
        static TRACE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        if *TRACE.get_or_init(|| std::env::var_os("M2_TRACE_TRIGGERS").is_some()) {
            eprintln!("TRIGGER {now} {i} {} {}", on as u8, t.name);
        }
        if on {
            self.events.push(MissionEvent::TriggerOn(t.name.clone()));
            let (cmds, owner) = (Arc::new(t.actions.clone()), t.name.clone());
            self.start(w, cmds, owner, now);
        } else {
            let mut keys = Vec::new();
            term_keys(&t.cond, &mut keys);
            self.counters.retain(|(k, _)| !keys.contains(k));
        }
    }

    fn poll_quests(&mut self, w: &mut dyn MissionWorld, now: i64) {
        for i in 0..self.script.quests.len() {
            let q = self.quests[i];
            if q.state != QuestState::Active || q.disabled {
                continue;
            }
            let s = self.script.clone();
            if !q.launched && self.eval(w, &s.quests[i].launch, None) {
                self.quests[i].launched = true;
                self.quests[i].launched_ms = Some(now);
                self.events
                    .push(MissionEvent::QuestLaunched(s.quests[i].name.clone()));
            }
            if self.quests[i].launched {
                let state = if self.eval(w, &s.quests[i].victory, None) {
                    QuestState::Victory
                } else if self.eval(w, &s.quests[i].defeat, None) {
                    QuestState::Defeat
                } else {
                    continue;
                };
                self.quests[i].state = state;
                let q = &s.quests[i];
                let cmds = Arc::new(if state == QuestState::Victory {
                    q.on_victory.clone()
                } else {
                    q.on_defeat.clone()
                });
                let name = q.name.clone();
                self.events.push(MissionEvent::QuestDone {
                    name: name.clone(),
                    state,
                });
                self.start(w, cmds, name, now);
            }
        }
    }

    /// Start an action list; it runs at once up to its first wait.
    pub fn start(
        &mut self,
        w: &mut dyn MissionWorld,
        cmds: Arc<Vec<Cmd>>,
        owner: String,
        now: i64,
    ) {
        let mut t = Thread {
            frames: vec![Frame::Block { cmds, pc: 0 }],
            wait_until: now,
            last: None,
            subject: None,
            owner,
            waiting: false,
        };
        self.step(w, &mut t, now);
        if !t.frames.is_empty() {
            self.threads.push(t);
        }
    }

    /// Put back a thread that was running when a save of the original game
    /// was made: the action list `cmds` goes on at its command `pc`, after
    /// `wait_until`, or once the player closes a message box (`waiting`).
    pub fn resume(&mut self, cmds: Arc<Vec<Cmd>>, owner: String, pc: usize, wait_until: i64, waiting: bool) {
        self.threads.push(Thread { frames: vec![Frame::Block { cmds, pc }], wait_until, last: None, subject: None, owner, waiting });
    }

    /// Start a thread inside nested `if` / `while` bodies: `path` is the
    /// command index at each level (the last the command it waits on, the
    /// others the `if` or `while` holding the next level).
    pub fn resume_path(&mut self, cmds: Arc<Vec<Cmd>>, owner: String, path: &[usize], wait_until: i64, waiting: bool) -> bool {
        let Some((&last, outer)) = path.split_last() else { return false };
        let mut frames = Vec::new();
        let mut list = cmds;
        for &i in outer {
            let next = match list.get(i) {
                Some(Cmd::If { body, .. }) => {
                    frames.push(Frame::Block { cmds: list.clone(), pc: i + 1 });
                    Arc::new(body.clone())
                }
                Some(Cmd::While { cond, body }) => {
                    frames.push(Frame::Block { cmds: list.clone(), pc: i + 1 });
                    let body = Arc::new(body.clone());
                    frames.push(Frame::While { cond: Arc::new(cond.clone()), body: body.clone() });
                    body
                }
                _ => return false,
            };
            list = next;
        }
        if last >= list.len() {
            return false;
        }
        frames.push(Frame::Block { cmds: list, pc: last + 1 });
        self.threads.push(Thread { frames, wait_until, last: None, subject: None, owner, waiting });
        true
    }

    /// The running threads as (owner, the index path of the last command
    /// run through nested `if` / `while` bodies, waiting on a box, wait
    /// end). `None` inside an `entity.for_each`.
    pub fn thread_paths(&self) -> Vec<(String, Option<Vec<usize>>, bool, i64)> {
        self.threads
            .iter()
            .map(|t| {
                let mut path = Vec::new();
                let mut ok = true;
                let mut k = 0;
                while k < t.frames.len() {
                    match &t.frames[k] {
                        Frame::Block { cmds, pc } => {
                            let i = pc.saturating_sub(1);
                            path.push(i);
                            k += 1;
                            if k < t.frames.len() {
                                // The next frame must be this command's body.
                                match (cmds.get(i), &t.frames[k]) {
                                    (Some(Cmd::If { .. }), Frame::Block { .. }) => {}
                                    (Some(Cmd::While { .. }), Frame::While { .. }) if matches!(t.frames.get(k + 1), Some(Frame::Block { .. })) => k += 1,
                                    _ => ok = false,
                                }
                            }
                        }
                        _ => {
                            ok = false;
                            k += 1;
                        }
                    }
                    if !ok {
                        break;
                    }
                }
                (t.owner.clone(), (ok && !path.is_empty()).then_some(path), t.waiting, t.wait_until)
            })
            .collect()
    }

    /// The running threads as (owner, top-level command index of the last
    /// command run, waiting on a box, wait end), for writing a save the
    /// original game reads. `None` for a thread inside a nested block.
    pub fn thread_positions(&self) -> Vec<(String, Option<usize>, bool, i64)> {
        self.threads
            .iter()
            .map(|t| {
                let pc = match t.frames.as_slice() {
                    [Frame::Block { pc, .. }] => Some(pc.saturating_sub(1)),
                    _ => None,
                };
                (t.owner.clone(), pc, t.waiting, t.wait_until)
            })
            .collect()
    }

    fn run_threads(&mut self, w: &mut dyn MissionWorld, now: i64) {
        let mut threads = std::mem::take(&mut self.threads);
        for t in &mut threads {
            if self.ended.is_some() {
                break;
            }
            self.step(w, t, now);
        }
        threads.retain(|t| !t.frames.is_empty());
        // Threads started while these ran were pushed to `self.threads`.
        threads.append(&mut self.threads);
        self.threads = threads;
    }

    /// Run a thread until it waits or ends.
    fn step(&mut self, w: &mut dyn MissionWorld, t: &mut Thread, now: i64) {
        if now < t.wait_until || t.last == Some(now) || t.waiting {
            return;
        }
        t.last = Some(now);
        let mut budget = STEP_BUDGET;
        while let Some(frame) = t.frames.last_mut() {
            if self.ended.is_some() {
                t.frames.clear();
                return;
            }
            if budget == 0 {
                return;
            }
            budget -= 1;
            // The list the command came from: an `If` condition is evaluated
            // in place, so its `Counter days` terms keep one address (the key
            // of their counters, which a save maps to the list's terms).
            let (cmd, from): (Cmd, Option<(Arc<Vec<Cmd>>, usize)>) = match frame {
                Frame::Block { cmds, pc } => {
                    if *pc >= cmds.len() {
                        t.frames.pop();
                        continue;
                    }
                    *pc += 1;
                    (cmds[*pc - 1].clone(), Some((cmds.clone(), *pc - 1)))
                }
                Frame::While { cond, body } => {
                    let (cond, body) = (cond.clone(), body.clone());
                    if self.eval(w, &cond, t.subject) {
                        t.frames.push(Frame::Block { cmds: body, pc: 0 });
                        // One pass of a loop per quant at most.
                        budget = budget.min(body_len_budget(&t.frames));
                    } else {
                        t.frames.pop();
                    }
                    continue;
                }
                Frame::ForEach { body, items, next } => {
                    if *next >= items.len() {
                        t.frames.pop();
                        t.subject = outer_subject(&t.frames);
                        continue;
                    }
                    t.subject = Some(items[*next]);
                    *next += 1;
                    let body = body.clone();
                    t.frames.push(Frame::Block { cmds: body, pc: 0 });
                    continue;
                }
            };
            match cmd {
                Cmd::Delay(s) => {
                    t.wait_until = now + (s * 1000.0).max(0.0) as i64;
                    if t.wait_until > now {
                        return;
                    }
                }
                // SC_DaysDelay (0x6eb5f0) starts a days counter of its own
                // when reached (0x7074a0: on, current 0); the counter adds one
                // on each new-day event 0x6ad085 (0x707460) and the delay
                // ends when it reaches `d` [O]. So it waits for `ceil(d)`
                // new-day events (the next one, then a day length apart
                // [I: the restart quant is left out]), not `d` whole days: a box closed at 38 s and one closed at once
                // both give day 3 (135 s) after `delay_days 1` +
                // `delay_days 2`.
                Cmd::DelayDays(d) => {
                    let day = (w.day_seconds() * 1000.0) as i64;
                    t.wait_until = if d <= 0.0 { now } else { w.next_day_ms(now) + (d.ceil() as i64 - 1) * day };
                    if t.wait_until > now {
                        return;
                    }
                }
                Cmd::If { cond, body } => {
                    let held = match &from {
                        Some((list, i)) => match &list[*i] {
                            Cmd::If { cond, .. } => self.eval(w, cond, t.subject),
                            _ => self.eval(w, &cond, t.subject),
                        },
                        None => self.eval(w, &cond, t.subject),
                    };
                    if held {
                        t.frames.push(Frame::Block {
                            cmds: Arc::new(body),
                            pc: 0,
                        });
                    }
                }
                Cmd::While { cond, body } => {
                    t.frames.push(Frame::While {
                        cond: Arc::new(cond),
                        body: Arc::new(body),
                    });
                }
                Cmd::ForEach { selector, body } => {
                    let items = w.select(&selector);
                    t.frames.push(Frame::ForEach {
                        body: Arc::new(body),
                        items,
                        next: 0,
                    });
                }
                Cmd::Rnd(list) => {
                    if !list.is_empty() {
                        let k = w.random(list.len() as u32) as usize;
                        t.frames.push(Frame::Block {
                            cmds: Arc::new(vec![list[k.min(list.len() - 1)].clone()]),
                            pc: 0,
                        });
                    }
                }
                Cmd::Con(s) => self.events.push(MissionEvent::Console(s)),
                Cmd::Action(a) => {
                    if w.holds(&a) {
                        if let Some(Frame::Block { pc, .. }) = t.frames.last_mut() {
                            *pc -= 1;
                        }
                        return;
                    }
                    self.act(w, &a, t.subject, now);
                    if w.waits_for_player(&a) {
                        t.waiting = true;
                        return;
                    }
                }
            }
        }
    }

    fn act(&mut self, w: &mut dyn MissionWorld, a: &Action, subject: Option<u32>, now: i64) {
        match a.name.as_str() {
            "update trigger" => {
                let Some(name) = a.props.str("trigger") else {
                    return;
                };
                let on = a.props.on("enabled", true);
                match self.script.trigger(&name) {
                    Some(i) => self.triggers[i].disabled = !on,
                    None => self.unsupported(&format!("Update trigger: no trigger {name}")),
                }
            }
            "update quest" => {
                let Some(name) = a.props.str("quest") else {
                    return;
                };
                let on = a.props.on("enabled", true);
                match self.script.quest(&name) {
                    Some(i) => self.quests[i].disabled = !on,
                    None => self.unsupported(&format!("Update quest: no quest {name}")),
                }
            }
            // SC_PlayCSS (0x6937e0): the cut-scene's own commands run as a
            // separate script; the caller does not wait for them [O].
            "css.play" => {
                let ok = w.action(a, subject);
                let name = a.props.str("css").or_else(|| a.args.first().and_then(|v| v.as_str()).map(str::to_owned));
                match name.and_then(|n| w.css_commands(&n).map(|c| (n, c))) {
                    Some((n, cmds)) => self.start(w, Arc::new(cmds), format!("css {n}"), now),
                    None if !ok => self.unsupported(&a.name),
                    None => {}
                }
            }
            "win mission" | "lose mission" => {
                let win = a.name == "win mission";
                let ks = a.props.list("kingdoms");
                let player_listed = ks.is_empty() || ks.iter().any(|k| w.is_player_kingdom(k));
                // Listed kingdoms win (lose); the rest lose (win) — the local
                // player's result is what the presentation shows.
                let victory = if win { player_listed } else { !player_listed };
                self.ended = Some(victory);
                self.events.push(MissionEvent::End { victory });
                let _ = now;
            }
            _ => {
                if !w.action(a, subject) {
                    self.unsupported(&a.name);
                }
            }
        }
    }

    /// Evaluate a condition.
    pub fn eval(&mut self, w: &mut dyn MissionWorld, c: &Cond, subject: Option<u32>) -> bool {
        match c {
            Cond::True => true,
            Cond::False => false,
            Cond::And(v) => v.iter().all(|c| self.eval(w, c, subject)),
            Cond::Or(v) => v.iter().any(|c| self.eval(w, c, subject)),
            Cond::Not(c) => !self.eval(w, c, subject),
            Cond::Term(t) => {
                let v = self.term(w, t, subject);
                v != t.inverse
            }
        }
    }

    fn term(&mut self, w: &mut dyn MissionWorld, t: &Term, subject: Option<u32>) -> bool {
        match t.name.as_str() {
            // eAtom_is_mission_started: the mission has started (0x331e sent).
            "mission start" | "autolaunch" => true,
            // eAtom_is_randomization_started: the randomizer mode is on.
            "randomization" => w.randomization(),
            "trigger complete" => t.props.str("trigger").is_some_and(|n| self.trigger_on(&n)),
            // eAtom_SC_QuestComplete (0x704710): the quest's state equals the
            // wanted one (default Victory, SC_QuestComplete +0x34 = 1).
            "quest complete" => {
                let want = t
                    .props
                    .str("state")
                    .and_then(|s| QuestState::parse(&s))
                    .unwrap_or(QuestState::Victory);
                t.props.str("quest").and_then(|n| self.quest_state(&n)) == Some(want)
            }
            // ST_Random: a draw in 1..=MaxRndValue compared with Value [I: range].
            "random" => {
                let max = t.props.num("maxrndvalue").unwrap_or(1.0).max(1.0) as u32;
                let v = w.random(max) as f64 + 1.0;
                compare(
                    &t.props.str("operation").unwrap_or_else(|| "==".into()),
                    v,
                    t.props.num("value").unwrap_or(0.0),
                )
            }
            // SC_Counter {type days}: days since the term was first checked
            // reach `count` (`current` is the starting value).
            "counter"
                if t.props
                    .str("type")
                    .is_some_and(|s| s.eq_ignore_ascii_case("days")) =>
            {
                let key = t.uid as usize;
                let day = w.day();
                let start = match self.counters.iter().find(|(k, _)| *k == key) {
                    Some((_, d)) => *d,
                    None => {
                        self.counters.push((key, day));
                        day
                    }
                };
                (day - start) as f64 + t.props.num("current").unwrap_or(0.0)
                    >= t.props.num("count").unwrap_or(0.0)
            }
            _ => match w.term(t, subject) {
                Some(v) => v,
                None => {
                    self.unsupported(&t.name);
                    false
                }
            },
        }
    }
}

/// A while loop's body gets at most one pass per quant: the remaining
/// budget is cut to the commands of the body just pushed.
fn body_len_budget(frames: &[Frame]) -> usize {
    match frames.last() {
        Some(Frame::Block { cmds, .. }) => cmds.len() + 1,
        _ => 1,
    }
}

/// Numbers of a condition's terms (the keys of their counters).
fn term_keys(c: &Cond, out: &mut Vec<usize>) {
    match c {
        Cond::And(v) | Cond::Or(v) => v.iter().for_each(|c| term_keys(c, out)),
        Cond::Not(c) => term_keys(c, out),
        Cond::Term(t) => out.push(t.uid as usize),
        Cond::True | Cond::False => {}
    }
}

fn outer_subject(frames: &[Frame]) -> Option<u32> {
    frames.iter().rev().find_map(|f| match f {
        Frame::ForEach { items, next, .. } if *next > 0 => items.get(*next - 1).copied(),
        _ => None,
    })
}

/// A running mission's state as a save game holds it: trigger and quest
/// progress, the running action lists with their program counters and
/// waits, the poll clock and the day counters. The script itself is not
/// stored; it is read again from the map. Action lists shared by several
/// frames are stored once, so they stay shared after a load.
#[derive(serde::Serialize, serde::Deserialize)]
pub struct MissionSave {
    triggers: Vec<TriggerState>,
    quests: Vec<QuestRun>,
    threads: Vec<ThreadSave>,
    next_poll: i64,
    /// Day counters by [`Term::uid`](super::Term::uid).
    counters: Vec<(usize, i64)>,
    ended: Option<bool>,
    reported: Vec<String>,
    lists: Vec<Vec<Cmd>>,
    conds: Vec<Cond>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct ThreadSave {
    frames: Vec<FrameSave>,
    wait_until: i64,
    last: Option<i64>,
    subject: Option<u32>,
    owner: String,
    waiting: bool,
}

#[derive(serde::Serialize, serde::Deserialize)]
enum FrameSave {
    Block { cmds: usize, pc: usize },
    While { cond: usize, body: usize },
    ForEach { body: usize, items: Vec<u32>, next: usize },
}

impl Mission {
    /// The player closed the oldest message box a script waits on: its
    /// thread goes on (CloseM2MsgBox sets the atom's +0x2d) [O; one box per
    /// close, oldest first: I].
    pub fn close_message(&mut self) -> bool {
        match self.threads.iter_mut().find(|t| t.waiting) {
            Some(t) => {
                t.waiting = false;
                true
            }
            None => false,
        }
    }

    /// Scripts waiting on a message box.
    pub fn messages_open(&self) -> usize {
        self.threads.iter().filter(|t| t.waiting).count()
    }

    /// The state a save game stores.
    pub fn save(&self) -> MissionSave {
        let mut lists: Vec<Arc<Vec<Cmd>>> = Vec::new();
        let mut conds: Vec<Arc<Cond>> = Vec::new();
        fn idx<T>(v: &mut Vec<Arc<T>>, a: &Arc<T>) -> usize {
            match v.iter().position(|x| Arc::ptr_eq(x, a)) {
                Some(i) => i,
                None => {
                    v.push(a.clone());
                    v.len() - 1
                }
            }
        }
        let threads = self
            .threads
            .iter()
            .map(|t| ThreadSave {
                frames: t
                    .frames
                    .iter()
                    .map(|f| match f {
                        Frame::Block { cmds, pc } => FrameSave::Block { cmds: idx(&mut lists, cmds), pc: *pc },
                        Frame::While { cond, body } => FrameSave::While { cond: idx(&mut conds, cond), body: idx(&mut lists, body) },
                        Frame::ForEach { body, items, next } => FrameSave::ForEach { body: idx(&mut lists, body), items: items.clone(), next: *next },
                    })
                    .collect(),
                wait_until: t.wait_until,
                last: t.last,
                subject: t.subject,
                owner: t.owner.clone(),
                waiting: t.waiting,
            })
            .collect();
        let counters = self.counters.clone();
        MissionSave {
            triggers: self.triggers.clone(),
            quests: self.quests.clone(),
            threads,
            next_poll: self.next_poll,
            counters,
            ended: self.ended,
            reported: self.reported.clone(),
            lists: lists.iter().map(|a| a.as_ref().clone()).collect(),
            conds: conds.iter().map(|a| a.as_ref().clone()).collect(),
        }
    }

    /// Put a saved state back on this mission (made from the same script).
    pub fn restore(&mut self, s: MissionSave) -> Result<(), String> {
        if s.triggers.len() != self.triggers.len() || s.quests.len() != self.quests.len() {
            return Err("the save does not match this mission's script".into());
        }
        let lists: Vec<Arc<Vec<Cmd>>> = s.lists.into_iter().map(Arc::new).collect();
        let conds: Vec<Arc<Cond>> = s.conds.into_iter().map(Arc::new).collect();
        let get = |v: &[Arc<Vec<Cmd>>], i: usize| v.get(i).cloned().ok_or_else(|| "bad action list".to_string());
        let mut threads = Vec::new();
        for t in s.threads {
            let mut frames = Vec::new();
            for f in t.frames {
                frames.push(match f {
                    FrameSave::Block { cmds, pc } => Frame::Block { cmds: get(&lists, cmds)?, pc },
                    FrameSave::While { cond, body } => Frame::While { cond: conds.get(cond).cloned().ok_or("bad condition")?, body: get(&lists, body)? },
                    FrameSave::ForEach { body, items, next } => Frame::ForEach { body: get(&lists, body)?, items, next },
                });
            }
            threads.push(Thread { frames, wait_until: t.wait_until, last: t.last, subject: t.subject, owner: t.owner, waiting: t.waiting });
        }
        self.counters = s.counters;
        self.triggers = s.triggers;
        self.quests = s.quests;
        self.threads = threads;
        self.next_poll = s.next_poll;
        self.ended = s.ended;
        self.reported = s.reported;
        self.events.clear();
        Ok(())
    }
}
