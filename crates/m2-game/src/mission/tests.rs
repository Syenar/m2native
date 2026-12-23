use super::run::{Mission, MissionEvent, MissionWorld, POLL_MS};
use super::*;

fn script(src: &str) -> MissionScript {
    let doc = m2_sdl::parse(src.as_bytes()).expect("sdl");
    MissionScript::from_document(&doc).expect("script")
}

/// A world of named flags: a term `{"Flag" {properties {name X}}}` is true
/// when X is set; `{"Set" {properties {name X}}}` sets it.
#[derive(Default)]
struct Flags {
    set: Vec<String>,
    log: Vec<String>,
    day: i64,
    draws: Vec<u32>,
}

impl MissionWorld for Flags {
    fn term(&mut self, t: &Term, _: Option<u32>) -> Option<bool> {
        (t.name == "flag").then(|| self.set.contains(&t.props.str("name").unwrap()))
    }
    fn action(&mut self, a: &Action, subject: Option<u32>) -> bool {
        match a.name.as_str() {
            "set" => self.set.push(a.props.str("name").unwrap()),
            "log" => self.log.push(format!(
                "{}{}",
                a.props.str("text").unwrap(),
                subject.map(|s| format!("@{s}")).unwrap_or_default()
            )),
            _ => return false,
        }
        true
    }
    fn select(&mut self, _: &Node) -> Vec<u32> {
        vec![7, 9]
    }
    fn random(&mut self, n: u32) -> u32 {
        self.draws.pop().unwrap_or(0) % n
    }
    fn day_seconds(&self) -> f64 {
        45.0
    }
    fn day(&self) -> i64 {
        self.day
    }
    fn is_player_kingdom(&self, name: &str) -> bool {
        name == "player"
    }
}

fn run(m: &mut Mission, w: &mut Flags, from: i64, to: i64) {
    let mut t = from;
    while t <= to {
        m.quant(w, t);
        t += 50;
    }
}

#[test]
fn parses_conditions_and_commands() {
    let s = script(
        r##"{"helper/triggers"
            {"a" {condition {"or" {"Flag" {properties {name x}}} {"not" {"Flag" {properties {name y}}}}}}
                 {actions {"delay" 2} {"if" {condition {"true"}} {"Log" {properties {text t}}}} {"delay_days" 1}}}
            {"b" {disabled} {condition} {actions {"con" "hi"}}}
            {## "c" {condition {"Mission start"}} {actions}}
            {"d" {autoreset} {condition {"Flag" {properties {name z} {inverse}}}} {actions}}
        }"##,
    );
    assert_eq!(s.triggers.len(), 4);
    let a = &s.triggers[0];
    assert!(matches!(&a.cond, Cond::Or(v) if v.len() == 2 && matches!(v[1], Cond::Not(_))));
    assert_eq!(a.actions.len(), 3);
    assert_eq!(a.actions[0], Cmd::Delay(2.0));
    assert!(matches!(&a.actions[1], Cmd::If { cond: Cond::True, body } if body.len() == 1));
    assert_eq!(a.actions[2], Cmd::DelayDays(1.0));
    assert!(s.triggers[1].disabled);
    assert_eq!(s.triggers[1].cond, Cond::True, "an empty condition is true");
    assert!(
        s.triggers[2].disabled && s.triggers[2].name == "c",
        "{{## name}} is a commented-out item"
    );
    assert!(s.triggers[3].autoreset);
    assert!(matches!(&s.triggers[3].cond, Cond::Term(t) if t.inverse));
}

#[test]
fn condition_keeps_first_enabled_child() {
    let s = script(
        r##"{"helper/triggers" {"a" {condition {## "Flag" {properties {name x}}} {"false"} {"true"}} {actions}}}"##,
    );
    assert_eq!(s.triggers[0].cond, Cond::False);
}

#[test]
fn compare_operations() {
    assert!(compare("==", 2.0, 2.0) && !compare("==", 2.0, 3.0));
    assert!(compare("<<", 1.0, 2.0) && !compare("<<", 2.0, 2.0));
    assert!(compare("<<=", 2.0, 2.0) && compare(">=", 2.0, 2.0) && compare("!=", 1.0, 2.0));
    assert!(!compare("??", 1.0, 1.0));
}

#[test]
fn triggers_fire_once_with_delays() {
    let s = script(
        r##"{"helper/triggers"
            {"start" {condition {"Mission start"}} {actions {"Log" {properties {text a}}} {"delay" 1} {"Log" {properties {text b}}} {"delay_days" 1} {"Log" {properties {text c}}}}}
            {"later" {condition {"Flag" {properties {name go}}}} {actions {"Log" {properties {text d}}}}}
            {"after" {condition {"Trigger complete" {properties {trigger later}}}} {actions {"Log" {properties {text e}}}}}
        }"##,
    );
    let (mut m, mut w) = (Mission::new(s), Flags::default());
    m.quant(&mut w, 0);
    assert_eq!(w.log, ["a"]);
    run(&mut m, &mut w, 50, 950);
    assert_eq!(w.log, ["a"], "the delay holds the thread");
    run(&mut m, &mut w, 1000, 1000);
    assert_eq!(w.log, ["a", "b"]);
    run(&mut m, &mut w, 1050, 1000 + 45_000 - 50);
    assert_eq!(w.log, ["a", "b"]);
    run(&mut m, &mut w, 46_000, 46_000);
    assert_eq!(w.log, ["a", "b", "c"]);
    // A plain trigger fires once.
    w.set.push("go".into());
    run(&mut m, &mut w, 46_050, 47_000);
    assert_eq!(
        w.log,
        ["a", "b", "c", "d", "e"],
        "Trigger complete follows the other trigger"
    );
    assert!(m.trigger_on("later") && m.trigger_on("after"));
}

#[test]
fn triggers_are_polled_every_quarter_second() {
    let s = script(
        r##"{"helper/triggers" {"t" {condition {"Flag" {properties {name go}}}} {actions {"Log" {properties {text x}}}}}}"##,
    );
    let (mut m, mut w) = (Mission::new(s), Flags::default());
    m.quant(&mut w, 0);
    w.set.push("go".into());
    m.quant(&mut w, 50);
    m.quant(&mut w, 200);
    assert!(w.log.is_empty());
    m.quant(&mut w, POLL_MS);
    assert_eq!(w.log, ["x"]);
}

#[test]
fn autoreset_and_update_trigger() {
    let s = script(
        r##"{"helper/triggers"
            {"auto" {autoreset} {condition {"Flag" {properties {name on}}}} {actions {"Log" {properties {text on}}}}}
            {"off" {disabled} {condition} {actions {"Log" {properties {text enabled}}}}}
            {"enabler" {condition {"Flag" {properties {name enable}}}} {actions {"Update trigger" {properties {trigger off} {enabled on}}}}}
        }"##,
    );
    let (mut m, mut w) = (Mission::new(s), Flags::default());
    w.set.push("on".into());
    run(&mut m, &mut w, 0, 500);
    assert_eq!(w.log, ["on"]);
    w.set.clear();
    run(&mut m, &mut w, 550, 1000);
    assert!(
        !m.trigger_on("auto"),
        "autoreset follows its condition down"
    );
    w.set.push("on".into());
    run(&mut m, &mut w, 1050, 1500);
    assert_eq!(w.log, ["on", "on"], "and fires again on the way up");
    w.set.push("enable".into());
    run(&mut m, &mut w, 1550, 2000);
    assert_eq!(w.log, ["on", "on", "enabled"]);
}

#[test]
fn quest_launches_wins_and_ends_mission() {
    let s = script(
        r##"{"helper/quests"
            {"main" {state Active}
                {launch_condition {"Mission start"}}
                {victory_condition {"Flag" {properties {name won}}}}
                {victory_reaction {"Log" {properties {text bravo}}} {"delay" 5} {"Win mission" {properties}}}
                {quest_data {Name "#q"} {Quest_type Main} {Counter_type none}}}
            {"side" {state Active}
                {launch_condition {"Quest complete" {properties {quest main} {state Victory}}}}
                {victory_condition {"true"}}
                {victory_reaction {"Log" {properties {text side}}}}}
        }"##,
    );
    let (mut m, mut w) = (Mission::new(s), Flags::default());
    run(&mut m, &mut w, 0, 1000);
    assert!(m
        .events
        .contains(&MissionEvent::QuestLaunched("main".into())));
    assert_eq!(m.quest_state("main"), Some(QuestState::Active));
    assert!(m.script.quests[0].data.main);
    w.set.push("won".into());
    run(&mut m, &mut w, 1050, 1250);
    assert_eq!(m.quest_state("main"), Some(QuestState::Victory));
    // Quests are checked in list order: the side quest sees the main one won in the same check.
    assert_eq!(w.log, ["bravo", "side"]);
    assert_eq!(
        m.quest_state("side"),
        Some(QuestState::Victory),
        "Quest complete sees the state"
    );
    assert_eq!(m.ended, None);
    run(&mut m, &mut w, 1550, 6500);
    assert_eq!(m.ended, Some(true));
    assert!(m.events.contains(&MissionEvent::End { victory: true }));
}

#[test]
fn quest_defeat_and_lose_mission() {
    let s = script(
        r##"{"helper/quests"
            {"q" {state Active} {launch_condition} {victory_condition {"false"}}
                {defeat_condition {"Flag" {properties {name lost}}}}
                {defeat_reaction {"Lose mission" {properties {Kingdoms player}}}}}
            {"off" {state Active} {launch_condition} {victory_condition}}
        }"##,
    );
    let (mut m, mut w) = (Mission::new(s), Flags::default());
    m.quests[1].disabled = true;
    run(&mut m, &mut w, 0, 500);
    assert_eq!(
        m.quest_state("off"),
        Some(QuestState::Active),
        "a disabled quest waits"
    );
    w.set.push("lost".into());
    run(&mut m, &mut w, 550, 800);
    assert_eq!(m.quest_state("q"), Some(QuestState::Defeat));
    assert_eq!(m.ended, Some(false));
}

#[test]
fn win_mission_for_other_kingdoms_is_a_defeat() {
    let s = script(
        r##"{"helper/triggers" {"t" {condition} {actions {"Win mission" {properties {Kingdoms "enemy other"}}}}}}"##,
    );
    let (mut m, mut w) = (Mission::new(s), Flags::default());
    m.quant(&mut w, 0);
    assert_eq!(m.ended, Some(false));
}

#[test]
fn loops_branches_and_for_each() {
    let s = script(
        r##"{"helper/triggers"
            {"t" {condition} {actions
                {"while" {condition {"not" {"Flag" {properties {name stop}}}}}
                    {"Log" {properties {text tick}}} {"delay" 1}}
                {"entity.for_each" {selector {source step_select}} {"Log" {properties {text e}}}}
                {"Rnd_command" {"Log" {properties {text r0}}} {"Log" {properties {text r1}}}}
                {"Unknown thing" {properties}}
            }}
        }"##,
    );
    let (mut m, mut w) = (Mission::new(s), Flags::default());
    w.draws = vec![1];
    run(&mut m, &mut w, 0, 2500);
    assert_eq!(w.log, ["tick", "tick", "tick"]);
    w.set.push("stop".into());
    run(&mut m, &mut w, 2550, 3500);
    assert_eq!(w.log, ["tick", "tick", "tick", "e@7", "e@9", "r1"]);
    assert!(m
        .events
        .contains(&MissionEvent::Unsupported("unknown thing".into())));
    assert!(m.threads.is_empty());
}

#[test]
fn a_loop_without_delay_yields_each_quant() {
    let s = script(
        r##"{"helper/triggers" {"t" {condition} {actions {"while" {condition {"true"}} {"Log" {properties {text x}}}}}}}"##,
    );
    let (mut m, mut w) = (Mission::new(s), Flags::default());
    m.quant(&mut w, 0);
    m.quant(&mut w, 50);
    assert_eq!(w.log.len(), 2);
}

#[test]
fn day_counter_counts_from_first_check() {
    let s = script(
        r##"{"helper/triggers" {"t" {condition {"Counter" {properties {type days} {count 2} {current 0}}}} {actions {"Log" {properties {text d}}}}}}"##,
    );
    let (mut m, mut w) = (Mission::new(s), Flags::default());
    w.day = 3;
    run(&mut m, &mut w, 0, 500);
    w.day = 4;
    run(&mut m, &mut w, 550, 1000);
    assert!(w.log.is_empty());
    w.day = 5;
    run(&mut m, &mut w, 1050, 1500);
    assert_eq!(w.log, ["d"]);
}

/// A `Counter days` term in an `If` inside a loop counts from its first
/// check, and the count goes through a save and a restore.
#[test]
fn day_counter_in_if_counts_and_saves() {
    let src = r##"{"helper/triggers" {"t" {condition {"true"}} {actions
        {"while" {condition {"not" {"Flag" {properties {name done}}}}}
            {"if" {condition {"Counter" {properties {type days} {count 2} {current 0}}}}
                {"Log" {properties {text d}}} {"Set" {properties {name done}}}}
            {"delay" 1}}}}}"##;
    let (mut m, mut w) = (Mission::new(script(src)), Flags::default());
    w.day = 3;
    run(&mut m, &mut w, 0, 3000);
    w.day = 4;
    run(&mut m, &mut w, 3050, 6000);
    assert!(w.log.is_empty());
    // Save on day 4 and go on in a fresh mission.
    let saved = m.save();
    let mut m2 = Mission::new(script(src));
    m2.restore(saved).unwrap();
    w.day = 5;
    run(&mut m2, &mut w, 6050, 9000);
    assert_eq!(w.log, ["d"], "counted from day 3 across the save");
}

/// A `Counter days` term in an `If` nested inside another `If` in a loop
/// (the outer `If` runs a new copy of its body every pass) keeps counting
/// from its first check, also through a save, and the same for a counter
/// in the condition of a `while` inside a loop.
#[test]
fn day_counter_in_nested_if_counts_and_saves() {
    for src in [
        r##"{"helper/triggers" {"t" {condition {"true"}} {actions
        {"while" {condition {"not" {"Flag" {properties {name done}}}}}
            {"if" {condition {"true"}}
                {"if" {condition {"Counter" {properties {type days} {count 2} {current 0}}}}
                    {"Log" {properties {text d}}} {"Set" {properties {name done}}}}}
            {"delay" 1}}}}}"##,
        r##"{"helper/triggers" {"t" {condition {"true"}} {actions
        {"while" {condition {"not" {"Flag" {properties {name done}}}}}
            {"while" {condition {"not" {"Counter" {properties {type days} {count 2} {current 0}}}}}
                {"delay" 1}}
            {"Log" {properties {text d}}} {"Set" {properties {name done}}}
            {"delay" 1}}}}}"##,
    ] {
        let (mut m, mut w) = (Mission::new(script(src)), Flags::default());
        w.day = 3;
        run(&mut m, &mut w, 0, 3000);
        w.day = 4;
        run(&mut m, &mut w, 3050, 6000);
        assert!(w.log.is_empty(), "{src}");
        let saved = m.save();
        let mut m2 = Mission::new(script(src));
        m2.restore(saved).unwrap();
        w.day = 5;
        run(&mut m2, &mut w, 6050, 9000);
        assert_eq!(w.log, ["d"], "counted from day 3 across the save: {src}");
    }
}

/// Every mission of the installed game (base, the three expansions)
/// parses: triggers, quests, conditions and commands.
#[test]
fn install_every_mission_parses() {
    let Some(base) = crate::install::vfs() else {
        return;
    };
    let root = base.install().to_path_buf();
    let mut seen = std::collections::BTreeSet::new();
    let (mut missions, mut triggers, mut quests) = (0, 0, 0);
    let mut refs = (0usize, Vec::new());
    for ed in [
        m2_vfs::Edition::Base,
        m2_vfs::Edition::Expansion(1),
        m2_vfs::Edition::Expansion(2),
        m2_vfs::Edition::Expansion(3),
    ] {
        let Ok(vfs) = m2_vfs::Vfs::mount_install(&root, ed) else {
            continue;
        };
        for name in vfs.names() {
            if !name.starts_with("map/") || !name.ends_with(".mi") || !seen.insert(name.to_owned())
            {
                continue;
            }
            let doc =
                m2_sdl::parse(&vfs.read(name).unwrap()).unwrap_or_else(|e| panic!("{name}: {e:?}"));
            let s = MissionScript::from_document(&doc).unwrap_or_else(|e| panic!("{name}: {e}"));
            missions += 1;
            triggers += s.triggers.len();
            quests += s.quests.len();
            // Delays are times; trigger and quest references are counted.
            fn check(cmds: &[Cmd], s: &MissionScript, name: &str, refs: &mut (usize, Vec<String>)) {
                for c in cmds {
                    match c {
                        Cmd::If { body, .. }
                        | Cmd::While { body, .. }
                        | Cmd::ForEach { body, .. }
                        | Cmd::Rnd(body) => check(body, s, name, refs),
                        Cmd::Delay(t) | Cmd::DelayDays(t) => {
                            assert!(t.is_finite() && *t >= 0.0, "{name}: delay {t}")
                        }
                        Cmd::Action(a) => {
                            let target = match a.name.as_str() {
                                "update trigger" => a
                                    .props
                                    .str("trigger")
                                    .map(|t| (t.clone(), s.trigger(&t).is_some())),
                                "update quest" => a
                                    .props
                                    .str("quest")
                                    .map(|q| (q.clone(), s.quest(&q).is_some())),
                                _ => None,
                            };
                            if let Some((t, ok)) = target {
                                refs.0 += 1;
                                if !ok {
                                    refs.1.push(format!("{name}: {} {t}", a.name));
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
            for t in &s.triggers {
                check(&t.actions, &s, name, &mut refs);
            }
            for q in &s.quests {
                check(&q.on_victory, &s, name, &mut refs);
                check(&q.on_defeat, &s, name, &mut refs);
            }
        }
    }
    eprintln!(
        "{missions} missions, {triggers} triggers, {quests} quests, {} trigger/quest updates",
        refs.0
    );
    for r in &refs.1 {
        eprintln!("dangling: {r}");
    }
    assert!(missions >= 70, "only {missions} missions found");
    assert!(triggers > 800 && quests > 300);
    // The shipped data has a handful of updates naming items that do not exist.
    assert!(
        refs.1.len() * 20 < refs.0,
        "{} of {} updates dangle",
        refs.1.len(),
        refs.0
    );
}

#[test]
#[ignore]
fn inventory_terms_and_commands() {
    let Some(base) = crate::install::vfs() else { return };
    let root = base.install().to_path_buf();
    let mut seen = std::collections::BTreeSet::new();
    let mut terms: std::collections::BTreeMap<String, (usize, std::collections::BTreeMap<String, usize>)> = Default::default();
    let mut acts: std::collections::BTreeMap<String, (usize, std::collections::BTreeMap<String, usize>)> = Default::default();
    fn cond(c: &Cond, terms: &mut std::collections::BTreeMap<String, (usize, std::collections::BTreeMap<String, usize>)>) {
        match c {
            Cond::And(v) | Cond::Or(v) => v.iter().for_each(|c| cond(c, terms)),
            Cond::Not(c) => cond(c, terms),
            Cond::Term(t) => {
                let e = terms.entry(t.name.clone()).or_default();
                e.0 += 1;
                for (k, v) in &t.props.0 {
                    *e.1.entry(format!("{k}={}", v.as_ref().map(|v| format!("{v:?}")).unwrap_or_default().chars().take(30).collect::<String>())).or_default() += 1;
                }
            }
            _ => {}
        }
    }
    fn cmds(cs: &[Cmd], terms: &mut std::collections::BTreeMap<String, (usize, std::collections::BTreeMap<String, usize>)>, acts: &mut std::collections::BTreeMap<String, (usize, std::collections::BTreeMap<String, usize>)>) {
        for c in cs {
            match c {
                Cmd::If { cond: k, body } | Cmd::While { cond: k, body } => {
                    cond(k, terms);
                    cmds(body, terms, acts)
                }
                Cmd::ForEach { body, .. } | Cmd::Rnd(body) => cmds(body, terms, acts),
                Cmd::Action(a) => {
                    let e = acts.entry(a.name.clone()).or_default();
                    e.0 += 1;
                    for (k, v) in &a.props.0 {
                        *e.1.entry(format!("{k}={}", v.as_ref().map(|v| format!("{v:?}")).unwrap_or_default().chars().take(30).collect::<String>())).or_default() += 1;
                    }
                    if !a.args.is_empty() {
                        *e.1.entry(format!("ARGS={:?}", a.args).chars().take(60).collect()).or_default() += 1;
                    }
                }
                _ => {}
            }
        }
    }
    for ed in [m2_vfs::Edition::Base, m2_vfs::Edition::Expansion(1), m2_vfs::Edition::Expansion(2), m2_vfs::Edition::Expansion(3)] {
        let Ok(vfs) = m2_vfs::Vfs::mount_install(&root, ed) else { continue };
        for name in vfs.names() {
            if !name.starts_with("map/") || !name.ends_with(".mi") || !seen.insert(name.to_owned()) {
                continue;
            }
            let doc = m2_sdl::parse(&vfs.read(name).unwrap()).unwrap();
            let s = MissionScript::from_document(&doc).unwrap();
            for t in &s.triggers {
                cond(&t.cond, &mut terms);
                cmds(&t.actions, &mut terms, &mut acts);
            }
            for q in &s.quests {
                cond(&q.launch, &mut terms);
                cond(&q.victory, &mut terms);
                cond(&q.defeat, &mut terms);
                cmds(&q.on_victory, &mut terms, &mut acts);
                cmds(&q.on_defeat, &mut terms, &mut acts);
            }
        }
    }
    for (title, m) in [("TERMS", &terms), ("ACTIONS", &acts)] {
        println!("== {title}");
        for (k, (n, props)) in m {
            println!("{n:5} {k}");
            for (p, c) in props.iter().take(25) {
                println!("        {c:4} {p}");
            }
        }
    }
}
