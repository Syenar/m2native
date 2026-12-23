//! World tests. Those that need game data read the player's install
//! (`M2_GAME`, else the usual Steam path) and skip without one.

use std::sync::Arc;

use m2_net::lockstep::{Frame, Simulation};

use super::*;

#[test]
fn commands_survive_encoding() {
    for c in [Command::Pause(true), Command::Pause(false), Command::Speed(2.0), Command::Recruit { guild: 0x593 }] {
        assert_eq!(Command::decode(&c.encode()), Some(c));
    }
    assert_eq!(Command::decode(&[]), None);
    assert_eq!(Command::decode(&[9, 1]), None);
    assert_eq!(Command::decode(&[2, 0, 0]), None);
}

fn single_01(seed: u32) -> Option<World> {
    let vfs = m2_game::install::vfs()?;
    Some(World::load(Arc::new(vfs), "map/single_missions/single_01", 0.0, seed).expect("single_01 loads"))
}

fn frame(tick: u32, cmds: &[Command]) -> Frame {
    let inputs = if cmds.is_empty() { Vec::new() } else { vec![(0, cmds.iter().map(Command::encode).collect())] };
    Frame { tick, inputs, left: Vec::new() }
}

/// The world is a lockstep simulation: the same seed and the same inputs
/// give the same state, tick for tick.
#[test]
fn install_same_inputs_same_world() {
    let (Some(mut a), Some(mut b)) = (single_01(7), single_01(7)) else { return };
    let script = |t: u32| match t {
        100 => vec![Command::Speed(2.0)],
        300 => vec![Command::Pause(true)],
        320 => vec![Command::Pause(false), Command::Speed(1.0)],
        _ => Vec::new(),
    };
    for t in 0..1200 {
        let f = frame(t, &script(t));
        a.run_tick(&f);
        b.run_tick(&f);
        if t % 100 == 99 {
            assert_eq!(a.state_hash(), b.state_hash(), "diverged by tick {t}");
        }
    }
    // A paused tick changes nothing.
    let before = a.state_hash();
    a.run_tick(&frame(1200, &[Command::Pause(true)]));
    a.run_tick(&frame(1201, &[]));
    assert_eq!(a.state_hash(), before);
}

/// single_01's opening: the castle's people walk about, the script brings
/// the ogre in, days pass and the castle's income reaches the treasury.
#[test]
fn install_single_01_comes_alive() {
    let Some(mut w) = single_01(1) else { return };
    // The castle's people and the guards come out on the first quant.
    w.quant(TICK_MS);
    let start: Vec<(Id, V2)> = w.ents.values().filter(|e| e.is_unit()).map(|e| (e.id, e.pos)).collect();
    assert!(!start.is_empty(), "nobody came out");
    let gold = w.treasury(w.player);
    for _ in 0..2000 {
        w.quant(TICK_MS);
    }
    let moved = start.iter().filter(|(id, p)| w.ents.get(id).is_some_and(|e| nav::dist(e.pos, *p) > 2.0)).count();
    assert!(moved > 0, "nobody moved");
    assert!(w.ents.values().any(|e| e.def.name == "giant_ogre"), "the opening script spawns the ogre");
    assert!(w.days.day >= 2, "day {}", w.days.day);
    assert!(w.treasury(w.player) > gold, "the castle pays into the treasury");
    let peasants = w.ents.values().filter(|e| e.alive && e.def.name.starts_with("peasant_")).count();
    assert!(peasants > 0);
    // Everyone stands on the map.
    for e in w.ents.values().filter(|e| e.is_unit()) {
        assert!(e.pos.x.is_finite() && e.pos.y.is_finite() && e.z.is_finite(), "{} at {:?}", e.def.name, e.pos);
    }
}

/// Recruiting at the player's warrior guild: the hero comes out of the
/// guild and the price leaves the treasury.
#[test]
fn install_recruit_a_warrior() {
    let Some(mut w) = single_01(1) else { return };
    w.quant(TICK_MS);
    let guild = w.ents.values().find(|e| e.def.name == "guild_warrior" && e.kingdom == w.player).map(|e| e.id).expect("the player's warrior guild");
    let (hero, price) = w.guild_hero(guild).expect("the guild sells a hero");
    assert_eq!(hero, "hero_warrior");
    assert!(price > 0.0);
    let gold = w.treasury(w.player);
    let before = w.ents.values().filter(|e| e.def.name == hero).count();
    let f = Frame { tick: 1, inputs: vec![(0, vec![Command::Recruit { guild }.encode()])], left: Vec::new() };
    w.run_tick(&f);
    assert_eq!(w.ents.values().filter(|e| e.def.name == hero).count(), before + 1);
    assert_eq!(w.treasury(w.player), gold - price);
    let h = w.ents.values().find(|e| e.def.name == hero).unwrap();
    assert_eq!(h.home, Some(guild));
    // (stamina 15 + maxHealth 12) x (level 1 + 2) x 1.2
    assert!((h.max_hp - 97.2).abs() < 0.01, "{}", h.max_hp);
}

/// single_01's objectives: the main quest launches at the start, and once
/// every `rouge_house` is gone the quest is won, the advisor speaks and,
/// five seconds later, the mission is won.
#[test]
fn install_single_01_destroying_the_houses_wins() {
    let Some(mut w) = single_01(1) else { return };
    let mut events = Vec::new();
    for _ in 0..40 {
        w.quant(TICK_MS);
        events.append(&mut w.events);
    }
    assert!(events.iter().any(|e| matches!(e, Event::Quest { name, state: None, .. } if name == "destroy_roug_houses")), "the main quest launches");
    assert!(events.iter().any(|e| matches!(e, Event::Message(m) if m.contains("D1"))), "the opening advisor message");
    assert_eq!(w.outcome, None);
    let houses: Vec<Id> = w.ents.values().filter(|e| e.tags.iter().any(|t| t == "rouge_house")).map(|e| e.id).collect();
    assert!(!houses.is_empty(), "single_01 tags the rogue houses");
    for id in houses {
        w.kill(id, None);
    }
    events.clear();
    let mut ticks = 0;
    while w.outcome.is_none() && ticks < 400 {
        w.quant(TICK_MS);
        events.append(&mut w.events);
        ticks += 1;
    }
    assert!(events.iter().any(|e| matches!(e, Event::Quest { name, state: Some(true), .. } if name == "destroy_roug_houses")));
    assert!(events.iter().any(|e| matches!(e, Event::Message(m) if m.contains("D5"))), "the victory message");
    assert_eq!(w.outcome, Some(true));
    assert!(events.contains(&Event::MissionEnd { victory: true }));
    // The reaction waits 5 s after the quest is won.
    assert!(ticks * TICK_MS as i32 >= 5000, "won after {ticks} ticks");
}

/// Losing the castle loses single_01 (`destroy_player_castle`).
#[test]
fn install_single_01_losing_the_castle_loses() {
    let Some(mut w) = single_01(1) else { return };
    w.quant(TICK_MS);
    let castle: Vec<Id> = w.ents.values().filter(|e| e.tags.iter().any(|t| t == "player_castle")).map(|e| e.id).collect();
    assert!(!castle.is_empty());
    for id in castle {
        w.kill(id, None);
    }
    for _ in 0..200 {
        w.quant(TICK_MS);
        if w.outcome.is_some() {
            break;
        }
    }
    assert_eq!(w.outcome, Some(false));
}
