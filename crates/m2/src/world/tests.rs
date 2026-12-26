//! World tests. Those that need game data read the player's install
//! (`M2_GAME`, else the usual Steam path) and skip without one.

use std::sync::Arc;

use m2_net::lockstep::{Frame, Simulation};

use super::*;

#[test]
fn commands_survive_encoding() {
    for c in [
        Command::Pause(true),
        Command::Pause(false),
        Command::Speed(2.0),
        Command::Recruit { guild: 0x593 },
        Command::Build { seller: 7, raw: "guild_warrior".into(), x: 1.5, y: -2.0, fx: 0.0, fy: 1.0 },
        Command::Upgrade { building: 9 },
        Command::Hire { guild: 3, raw: "hero_warrior".into() },
        Command::Flag { kind: 3, x: 4.0, y: 5.0, target: None, reward: 200.0 },
        Command::Flag { kind: 0, x: 4.0, y: 5.0, target: Some(12), reward: 200.0 },
        Command::FlagCost { kind: 1, value: 250.0 },
        Command::MinMoney { collect: false, value: 50.0 },
        Command::MinMoney { collect: true, value: 1000.0 },
        Command::BotPlace { seller: 7, raw: "market".into() },
        Command::RaiseFlag { flag: 4, by: 100.0 },
        Command::DeleteFlag { flag: 4 },
        Command::Invent { building: 5, invention: "magic_lightning".into() },
        Command::Cast { kingdom: 1, spell: "magic_heal".into(), x: 3.0, y: -4.0, target: Some(77) },
        Command::Cast { kingdom: 0, spell: "magic_extortion".into(), x: 0.0, y: 0.0, target: None },
    ] {
        assert_eq!(Command::decode(&c.encode()), Some(c));
    }
    assert_eq!(Command::decode(&[]), None);
    assert_eq!(Command::decode(&[9, 1]), None);
    assert_eq!(Command::decode(&[2, 0, 0]), None);
}

fn single_01(seed: u32) -> Option<World> {
    let vfs = m2_game::install::vfs()?;
    let mut w = World::load(Arc::new(vfs), "map/single_missions/single_01", 0.0, seed).expect("single_01 loads");
    // A player who closes the script's message boxes at once.
    w.script.auto_close = true;
    Some(w)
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
    // Paid at once, out of the door after `Production time` (10 s).
    assert_eq!(w.treasury(w.player), gold - price);
    assert_eq!(w.ents[&guild].hire.len(), 1);
    assert_eq!(w.ents.values().filter(|e| e.def.name == hero).count(), before);
    let t0 = w.now();
    while w.ents[&guild].hire.len() == 1 && w.now() - t0 < 20_000 {
        w.quant(TICK_MS);
    }
    assert!((9_500..11_000).contains(&(w.now() - t0)), "{}", w.now() - t0);
    assert_eq!(w.ents.values().filter(|e| e.def.name == hero).count(), before + 1);
    let h = w.ents.values().find(|e| e.def.name == hero).unwrap();
    assert_eq!(h.home, Some(guild));
    // (rolled stamina + stamina 15 + maxHealth 12) x (level 1 + 2) x 1.2, at
    // full health: the spawn roll (0x66c840) gives stamina -5..5.
    let sta = h.fighter.rpg.as_ref().unwrap().rnd.stat[3];
    assert!((-5.0..=5.0).contains(&sta) && sta.fract() == 0.0, "{sta}");
    assert!((h.max_hp - (sta + 27.0) * 3.6).abs() < 0.01, "{} {sta}", h.max_hp);
    assert_eq!(h.hp, h.max_hp);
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
    assert!(events.iter().any(|e| matches!(e, Event::Message(m) | Event::MessageBox { message: m, .. } if m.contains("D1"))), "the opening advisor message");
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
    assert!(events.iter().any(|e| matches!(e, Event::Message(m) | Event::MessageBox { message: m, .. } if m.contains("D5"))), "the victory message");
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

/// single_01's mission-start visors (docs/render/fog.md: castle 50,
/// tower_guard 17, peasant_house1 20, guild_warrior 19.5898) explore at
/// load, units walking explore more, and the explored map only grows.
#[test]
fn install_units_reveal_the_map() {
    let Some(mut w) = single_01(3) else { return };
    let p = w.player.expect("single_01 has a human kingdom");
    let radii = |w: &World, class: &str| -> Vec<f32> {
        w.ents.values().filter(|e| e.kingdom == Some(p) && e.has_class(class)).filter_map(|e| e.visor.map(|v| v.radius)).collect()
    };
    assert_eq!(radii(&w, "castle"), vec![50.0]);
    let warrior = w.ents.values().find(|e| e.def.name.eq_ignore_ascii_case("guild_warrior")).expect("warrior guild");
    assert!((warrior.visor.unwrap().radius - 19.5898).abs() < 1e-3, "{:?}", warrior.visor);
    let castle = w.ents.values().find(|e| e.has_class("castle") && e.kingdom == Some(p)).unwrap();
    let (cx, cy) = (castle.pos.x, castle.pos.y);
    let f = w.fog.as_ref().expect("single_01 has a haze box");
    assert!(!f.fogged(p, cx, cy) && !f.fogged(p, cx + 45.0, cy));
    assert!(f.fogged(p, cx + 120.0, cy + 120.0) || f.fogged(p, cx - 120.0, cy - 120.0));
    let mut last = f.map(p).unwrap().count();
    let start = last;
    for _ in 0..40 {
        for _ in 0..100 {
            w.quant(TICK_MS);
        }
        let n = w.fog.as_ref().unwrap().map(p).unwrap().count();
        assert!(n >= last);
        last = n;
    }
    assert!(last > start + 5000, "walking units explored {} cells", last - start);
    // Every visor of the player's kingdom stands on explored ground.
    let f = w.fog.as_ref().unwrap();
    for e in w.ents.values().filter(|e| e.kingdom == Some(p) && e.visor.is_some_and(|v| !v.disabled)) {
        assert!(!f.fogged(p, e.pos.x, e.pos.y), "{} at {:?}", e.def.name, (e.pos.x, e.pos.y));
        assert!(w.seen(e));
    }
}

/// Peasants, guards and heroes carry a FogVisor (radius 15 unless the def
/// says otherwise; heroes 17).
#[test]
fn install_unit_visors() {
    let Some(vfs) = m2_game::install::vfs() else { return };
    let mut defs = defs::Defs::new(&vfs);
    for (name, r) in [("peasant_male", 15.0), ("guard", 15.0), ("hero_paladin", 17.0), ("hero_elf", 17.0), ("castle", 50.0)] {
        let d = defs.get(&vfs, name).unwrap_or_else(|| panic!("{name}"));
        assert_eq!(d.fog.visor(None, 1.0).map(|v| v.radius), Some(r), "{name}");
    }
    let d = defs.get(&vfs, "beast_rat").expect("beast_rat");
    assert_eq!(d.fog.visor(None, 1.0), None, "monsters do not explore for anyone");
}

/// Heroes next to the rogue houses (guild_hunter, kingdom bad_rough,
/// tagged rouge_house) attack them: the houses lose health and fall, the
/// heroes gain experience, and the "destroy_roug_houses" quest is won once
/// every tagged house is gone.
#[test]
fn install_heroes_destroy_rogue_houses() {
    let Some(mut w) = single_01(3) else { return };
    w.quant(TICK_MS);
    let houses: Vec<Id> = w.ents.values().filter(|e| e.tags.iter().any(|t| t == "rouge_house")).map(|e| e.id).collect();
    assert_eq!(houses.len(), 6);
    let h0 = houses[0];
    assert!(w.ents[&h0].fighter.can_attack, "a full house is attackable");
    assert_eq!(w.ents[&h0].max_hp, 450.0, "guild_hunter maxHealth");
    let mut heroes = Vec::new();
    for &h in &houses {
        let p = w.ents[&h].pos;
        let r = w.ents[&h].def.radius + 3.0;
        for k in 0..3 {
            let a = k as f32 * 2.1;
            if let Some(id) = w.spawn_unit_at("hero_warrior", V2::new(p.x + r * a.cos(), p.y + r * a.sin()), w.player, None) {
                heroes.push(id);
            }
        }
    }
    assert!(!heroes.is_empty());
    let mut damaged = false;
    for _ in 0..30_000 {
        w.quant(TICK_MS);
        damaged |= houses.iter().any(|h| w.ents.get(h).is_some_and(|e| e.hp < e.max_hp));
        if houses.iter().all(|h| w.ents.get(h).is_none_or(|e| !e.alive)) {
            break;
        }
    }
    // The quest is checked on the next quant.
    w.quant(TICK_MS);
    assert!(damaged, "nobody hit a rogue house");
    let fallen = houses.iter().filter(|h| w.ents.get(h).is_none_or(|e| !e.alive)).count();
    assert!(heroes.iter().filter_map(|h| w.ents.get(h)).any(|e| e.fighter.level.level > 1), "the heroes levelled up");
    assert_eq!(fallen, houses.len(), "{fallen} of {} houses fell", houses.len());
    let mut won = false;
    for _ in 0..40 {
        won |= w.events.iter().any(|e| matches!(e, Event::Quest { name, state: Some(true), .. } if name == "destroy_roug_houses"));
        w.events.clear();
        w.quant(TICK_MS);
    }
    assert!(won, "the quest is won");
}

/// Save and load: a world saved at tick N and loaded again runs on exactly
/// as the one it was saved from. After N + M ticks both have the same state
/// hash and the same saved state, byte for byte (docs/saves.md).
#[test]
fn install_save_and_load_continue_identically() {
    let Some(mut a) = single_01(11) else { return };
    let vfs = a.vfs.clone();
    let k = a.player.unwrap();
    let guild = a.ents.values().find(|e| e.def.name == "guild_warrior" && e.kingdom == a.player).map(|e| e.id).expect("warrior guild");
    let castle = a.ents.values().find(|e| e.has_class("castle") && e.kingdom == Some(k)).map(|e| e.id).expect("castle");
    let cpos = a.ents[&castle].pos;
    // Where the market goes is worked out on the world just before (the
    // same in every run of the script).
    let at = std::cell::Cell::new(V2::new(0.0, 0.0));
    let enemy = a.ents.values().filter(|e| e.alive && ai::at_war(&a, Some(k), e.kingdom)).map(|e| e.id).min().expect("an enemy");
    let epos = a.ents[&enemy].pos;
    // Shortly before the save: a market under construction, a hero ordered
    // at the guild and then its upgrade begun (no orders while it is being
    // built), an attack flag and an explore flag.
    let script = |t: u32| match t {
        50 | 900 => vec![Command::Recruit { guild }],
        400 => vec![Command::Speed(2.0)],
        1300 => vec![Command::Speed(1.0)],
        1500 => vec![Command::Build { seller: castle, raw: "market".into(), x: at.get().x, y: at.get().y, fx: 1.0, fy: 0.0 }],
        1595 => vec![Command::Upgrade { building: guild }],
        1560 => vec![Command::Flag { kind: 0, x: epos.x, y: epos.y, target: Some(enemy), reward: 100.0 }],
        1570 => vec![Command::Flag { kind: 3, x: cpos.x + 40.0, y: cpos.y + 40.0, target: None, reward: 50.0 }],
        1575 => vec![Command::Flag { kind: 2, x: cpos.x - 20.0, y: cpos.y, target: None, reward: 60.0 }],
        1580 => vec![Command::Flag { kind: 1, x: cpos.x, y: cpos.y, target: Some(castle), reward: 80.0 }],
        1590 => vec![Command::Hire { guild, raw: "hero_warrior".into() }],
        _ => Vec::new(),
    };
    const N: u32 = 1600;
    const M: u32 = 1600;
    for t in 0..N {
        if t == 1500 {
            at.set(free_spot(&mut a, "market", cpos).expect("room for a market"));
        }
        a.run_tick(&frame(t, &script(t)));
    }
    let hired = a.ents.values().filter(|e| e.def.name == "hero_warrior").count();
    assert!(hired >= 1, "a recruited hero is in the saved world");
    assert!(a.owned(k, "market").any(|m| m.in_build), "a market under construction is saved");
    assert!(a.ents[&guild].in_build, "the guild's upgrade is saved");
    assert!(!a.ents[&guild].hire.is_empty(), "the guild's hire queue is saved");
    assert!(a.flags.len() >= 3, "the flags are saved: {:?}", a.flags);
    let saved = a.state().expect("save");
    let mut b = World::restore(vfs.clone(), 0.0, &saved).expect("load");
    assert_eq!(b.state_hash(), a.state_hash(), "loaded world differs");
    assert_eq!(b.state().unwrap(), saved, "the loaded state saves to the same bytes");
    for t in N..N + M {
        let f = frame(t, &script(t));
        a.run_tick(&f);
        b.run_tick(&f);
        if t % 100 == 99 {
            assert_eq!(a.state_hash(), b.state_hash(), "diverged by tick {t}");
        }
    }
    assert_eq!(a.state().unwrap(), b.state().unwrap(), "states differ after {M} more ticks");
    // An uninterrupted run from the start gives the same world too.
    let mut c = single_01(11).unwrap();
    for t in 0..N + M {
        c.run_tick(&frame(t, &script(t)));
    }
    assert_eq!(c.state_hash(), b.state_hash());
    eprintln!("save: {} bytes, {} entities, hash {:016x}", saved.len(), b.ents.len(), b.state_hash());
}

/// A spot near `p` where `raw` can stand.
fn free_spot(w: &mut World, raw: &str, p: V2) -> Option<V2> {
    for ring in 3..40 {
        for k in 0..16 {
            let a = k as f32 * std::f32::consts::TAU / 16.0;
            let q = V2::new(p.x + a.cos() * ring as f32 * 2.0, p.y + a.sin() * ring as f32 * 2.0);
            if w.can_place(raw, q) {
                return Some(q);
            }
        }
    }
    None
}

/// Buying a building at the castle: the button states follow the
/// treasury, the price leaves it, the building stands at a tenth of its
/// health under construction and the castle's peasants build it up.
/// 12_tradepost's own trading settings over shops.set: its castle sells
/// no mage guild (`is_enabled {value 0}`), does sell the tavern and the
/// rogue guild (`{value}`), as the real castle's list held them [R, round
/// G], and offers the trade post only once quest supportcaravan is won
/// (`quest_helper`, 0x43d420); the warrior guild stops at level 2
/// (`max_upgrade {value 2}`).
#[test]
fn install_12_tradepost_mission_shop() {
    let Some(vfs) = m2_game::install::vfs() else { return };
    let mut w = World::load(Arc::new(vfs), "map/campaign_01/12_trade_posts", 0.0, 1).expect("12_trade_posts loads");
    w.quant(TICK_MS);
    let k = w.player.unwrap();
    let castle = w.ents.values().find(|e| e.has_class("castle") && e.kingdom == Some(k)).map(|e| e.id).expect("castle");
    w.kingdoms.list[k].add(Treasure::Money, 50000.0).unwrap();
    assert_eq!(w.build_offer(castle, "guild_mage").offer, build::Offer::Hidden);
    assert_eq!(w.build_offer(castle, "tavern").offer, build::Offer::Active);
    assert_eq!(w.build_offer(castle, "guild_rogue").offer, build::Offer::Active);
    // The map's castle carries `{"upgrades" {max_upgrade 0}}` (Upgrades
    // +0x210, 0x53bb40): no upgrade, even with the gold [R kai-tp-3824].
    assert_eq!(w.upgrade_offer(castle).offer, build::Offer::Hidden);
    let cpos = w.ents[&castle].pos;
    let at = free_spot(&mut w, "market", cpos).expect("room for a market");
    w.run_tick(&frame(1, &[Command::Build { seller: castle, raw: "market".into(), x: at.x, y: at.y, fx: 1.0, fy: 0.0 }]));
    let m = w.owned(k, "market").next().expect("the market stands").id;
    let e = w.ents.get_mut(&m).unwrap();
    e.in_build = false;
    e.site = None;
    // The market (`market_1`) is there; the quest is not won.
    assert_eq!(w.build_offer(castle, "tradepost").offer, build::Offer::Inactive);
    let q = w.mission.script.quest("supportcaravan").expect("quest supportcaravan");
    w.mission.quests[q].state = m2_game::mission::QuestState::Victory;
    assert_eq!(w.build_offer(castle, "tradepost").offer, build::Offer::Active);
    let CommodityKind::Building { max_upgrade, .. } = &w.shops.by_name("castle").unwrap().find(CommodityType::Buildings, "guild_warrior").unwrap().kind else { panic!() };
    assert_eq!(*max_upgrade, Some(2));
    // Round H (roundH-tp-24896) [R]: the trade post built at the marker
    // (41.76, -68.91) takes it (SoftDeleter 2 s, 0x430b90); killed, a
    // marker goes back at the post's position with SmartSpawn 5 s / 10 s.
    let mk = w.markers.iter().position(|m| (m.pos.x - 41.76).abs() < 0.1 && (m.pos.y + 68.91).abs() < 0.1).expect("the marker at (41.76, -68.91)");
    let id0 = w.markers[mk].map_id.unwrap();
    let n0 = w.markers.len();
    // The site is not explored at the start: no fog for this check.
    w.fog = None;
    w.run_tick(&frame(2, &[Command::Build { seller: castle, raw: "tradepost".into(), x: 41.8, y: -68.9, fx: 1.0, fy: 0.0 }]));
    let tp = w.owned(k, "tradepost").next().expect("the trade post stands").id;
    let t0 = w.markers[mk].gone_ms.expect("the marker is taken");
    let others = w.markers.iter().filter(|m| m.gone_ms.is_some()).count();
    assert_eq!(others, 1, "only the marker under the post goes");
    while w.now() < t0 + markers::MARKER_FADE_MS {
        w.quant(TICK_MS);
    }
    assert!(w.marker_draws().contains(&(id0, 0.0)));
    let pos = w.ents[&tp].pos;
    let died = w.now();
    w.kill(tp, None);
    assert_eq!(w.markers.len(), n0 + 1);
    let back = w.markers.last().unwrap().clone();
    assert_eq!((back.map_id, back.pos, back.due_ms), (None, pos, Some(died + 10_000)));
    while w.now() < died + 10_000 + markers::MARKER_SPAWN_MS {
        w.quant(TICK_MS);
    }
    assert!(w.marker_draws().contains(&(id0, 1.0)), "{:?}", w.marker_draws());
    // A save keeps them.
    let bytes = w.state().unwrap();
    let w2 = World::restore(w.vfs.clone(), 0.0, &bytes).expect("load");
    assert_eq!(w2.markers, w.markers);
}

#[test]
fn install_buy_and_build_a_market() {
    let Some(mut w) = single_01(3) else { return };
    w.quant(TICK_MS);
    let k = w.player.unwrap();
    let castle = w.ents.values().find(|e| e.has_class("castle") && e.kingdom == Some(k)).map(|e| e.id).expect("castle");
    // Not sold at the castle: hidden.
    assert_eq!(w.build_offer(castle, "hero_warrior").offer, build::Offer::Hidden);
    let st = w.build_offer(castle, "market");
    let cost = st.cost.expect("the castle sells markets");
    assert!(cost > 0.0);
    // Without the gold the button shows, greyed.
    let gold = w.treasury(Some(k));
    w.kingdoms.list[k].add(Treasure::Money, -gold).unwrap();
    assert_eq!(w.build_offer(castle, "market").offer, build::Offer::Inactive);
    w.kingdoms.list[k].add(Treasure::Money, cost + 500.0).unwrap();
    assert_eq!(w.build_offer(castle, "market").offer, build::Offer::Active);
    let cpos = w.ents[&castle].pos;
    let at = free_spot(&mut w, "market", cpos).expect("room for a market");
    w.run_tick(&frame(1, &[Command::Build { seller: castle, raw: "market".into(), x: at.x, y: at.y, fx: 1.0, fy: 0.0 }]));
    assert_eq!(w.treasury(Some(k)), 500.0);
    let m = w.owned(k, "market").next().expect("the market stands").id;
    let e = &w.ents[&m];
    assert!(e.in_build && e.spawned);
    assert!(e.hp < e.max_hp * 0.2, "{} of {}", e.hp, e.max_hp);
    // A second market costs more (m2BuildingCostChangeCoefficient).
    if let Some(c2) = w.build_offer(castle, "market").cost {
        assert!(c2 > cost, "{c2} after {cost}");
    }
    let mut built = false;
    let t0 = w.now();
    for _ in 0..(240_000 / TICK_MS) {
        w.quant(TICK_MS);
        if w.events.drain(..).any(|ev| ev == Event::Built(m)) {
            built = true;
            break;
        }
    }
    assert!(built, "peasants did not build it: {} of {}", w.ents[&m].hp, w.ents[&m].max_hp);
    let took = w.now() - t0;
    eprintln!("market {} hp built in {took} ms", w.ents[&m].max_hp);
    // 90 % of its health at 45 per second per peasant.
    assert!(took as f32 > w.ents[&m].max_hp * 0.9 / 45.0 / 8.0 * 1000.0, "{took}");
    assert!(!w.ents[&m].in_build);
}

/// A walkable spot within `r` of `p`.
fn near_spot(w: &World, p: V2, r: f32) -> V2 {
    for ring in 1..20 {
        for k in 0..16 {
            let a = k as f32 * std::f32::consts::TAU / 16.0;
            let d = (ring as f32 * 1.0).min(r);
            let q = V2::new(p.x + a.cos() * d, p.y + a.sin() * d);
            if w.walkable(q) {
                return q;
            }
        }
    }
    p
}

/// Flags: the reward leaves the treasury, a raise adds to it, and when an
/// attack flag's target dies the pooled prize is split among the enemy
/// heroes present (0x5984e0); the flag goes.
#[test]
fn install_attack_flag_pays_the_heroes_present() {
    let Some(mut w) = single_01(5) else { return };
    w.quant(TICK_MS);
    let k = w.player.unwrap();
    w.kingdoms.list[k].add(Treasure::Money, 1000.0).unwrap();
    let gold = w.treasury(Some(k));
    // single_01's monsters come from its randomizer spawner, which waits
    // on the Randomization term (off without the menu box): spawn one.
    let foe = enemy_kingdom(&w, k);
    let cpos = w.ents.values().find(|e| e.has_class("castle") && e.kingdom == Some(k)).map(|e| e.pos).expect("castle");
    let enemy = w.spawn_unit_at("beast_rat", near_spot(&w, cpos, 30.0), Some(foe), None).expect("an enemy");
    let pos = w.ents[&enemy].pos;
    w.run_tick(&frame(1, &[Command::Flag { kind: 0, x: pos.x, y: pos.y, target: Some(enemy), reward: 150.7 }]));
    assert_eq!(w.flags.len(), 1);
    assert_eq!(w.flags[0].reward, 150.0);
    assert_eq!(w.flags[0].days, i32::MAX, "attack orders never expire");
    let f = w.flags[0].id;
    w.run_tick(&frame(2, &[Command::RaiseFlag { flag: f, by: 100.0 }]));
    assert_eq!(w.treasury(Some(k)), gold - 250.0);
    // A second attack order on the same target is refused.
    w.run_tick(&frame(3, &[Command::Flag { kind: 0, x: pos.x, y: pos.y, target: Some(enemy), reward: 100.0 }]));
    assert_eq!(w.flags.len(), 1);
    let pos = w.ents[&enemy].pos;
    let a = w.spawn_unit_at("hero_warrior", near_spot(&w, pos, 5.0), Some(k), None).unwrap();
    let b = w.spawn_unit_at("hero_warrior", near_spot(&w, pos, 8.0), Some(k), None).unwrap();
    // A hero far away gets nothing.
    let far = w.spawn_unit_at("hero_warrior", near_spot(&w, V2::new(pos.x + 60.0, pos.y), 5.0), Some(k), None).unwrap();
    assert!(nav::dist(w.ents[&far].pos, pos) > w.target_set.radius_present_prize);
    let (ga, gb, gf) = (held(&w, a), held(&w, b), held(&w, far));
    w.ents.get_mut(&enemy).unwrap().gold = 0.0;
    w.kill(enemy, Some(a));
    assert!(w.flags.is_empty());
    assert!(w.events.iter().any(|e| matches!(e, Event::FlagGone(x) if *x == f)));
    assert_eq!(held(&w, a), ga + 125.0);
    assert_eq!(held(&w, b), gb + 125.0);
    assert_eq!(held(&w, far), gf);
}

/// A hero picks the attack flag over roaming: ChooseBest scores the bounty
/// (`HeroTargetManager`), the hero joins the order (AddHero), walks to the
/// target and fights it.
#[test]
fn install_heroes_take_an_attack_flag() {
    let Some(mut w) = single_01(7) else { return };
    w.quant(TICK_MS);
    let k = w.player.unwrap();
    w.kingdoms.list[k].add(Treasure::Money, 5000.0).unwrap();
    let castle = w.ents.values().find(|e| e.has_class("castle") && e.kingdom == Some(k)).map(|e| e.id).unwrap();
    let cpos = w.ents[&castle].pos;
    // The nearest enemy house.
    let target = w
        .ents
        .values()
        .filter(|e| e.alive && e.kind == Kind::Building && ai::at_war(&w, Some(k), e.kingdom) && e.fighter.can_attack)
        .min_by(|a, b| nav::dist(a.pos, cpos).total_cmp(&nav::dist(b.pos, cpos)))
        .map(|e| e.id)
        .expect("an enemy building");
    let tpos = w.ents[&target].pos;
    let guild = w.ents.values().find(|e| e.def.name == "guild_warrior" && e.kingdom == Some(k)).map(|e| e.id).unwrap();
    let hero = w.spawn_unit_at("hero_warrior", near_spot(&w, cpos, 12.0), Some(k), Some(guild)).unwrap();
    // No flag: nothing to choose but enemies in sight.
    assert!(quest::best_of(&w, hero, m2_game::behaviour::ids::TaskKind::AttackQuest).is_none());
    w.run_tick(&frame(1, &[Command::Flag { kind: 0, x: tpos.x, y: tpos.y, target: Some(target), reward: 2000.0 }]));
    let (allure, t) = quest::best_of(&w, hero, m2_game::behaviour::ids::TaskKind::AttackQuest).expect("the flag scores");
    assert_eq!(t, target);
    assert!(allure > 0.0, "{allure}");
    // The reward term divides by the heroes already on the order plus one
    // (0x4c4780): with one more hero on it the bounty is worth less.
    w.flags[0].heroes.push(9999);
    let (shared, _) = quest::best_of(&w, hero, m2_game::behaviour::ids::TaskKind::AttackQuest).expect("still scores");
    w.flags[0].heroes.clear();
    assert!(shared < allure, "{shared} {allure}");
    let mut joined = false;
    let mut hit = false;
    for _ in 0..20_000 {
        w.quant(TICK_MS);
        joined |= w.flags.iter().any(|f| f.heroes.contains(&hero));
        hit |= w.ents.get(&target).is_some_and(|e| e.hp < e.max_hp);
        if hit {
            break;
        }
    }
    assert!(joined, "the hero never joined the order");
    assert!(hit, "the hero never hit the flagged house");
}

/// No monsters and no spawning: a hero has only the flags to think about.
fn quiet(w: &mut World) {
    let k = w.player;
    for e in w.ents.values_mut() {
        e.spawner_on = false;
    }
    let others: Vec<Id> = w.ents.values().filter(|e| e.is_unit() && e.kingdom != k).map(|e| e.id).collect();
    for id in others {
        w.ents.remove(&id);
    }
}

/// Explore flags: a hero walks there, takes the whole prize, the land
/// around the flag is explored, and the flag goes.
#[test]
fn install_heroes_explore_a_flag() {
    let Some(mut w) = single_01(9) else { return };
    w.quant(TICK_MS);
    quiet(&mut w);
    let k = w.player.unwrap();
    w.kingdoms.list[k].add(Treasure::Money, 5000.0).unwrap();
    let castle = w.ents.values().find(|e| e.has_class("castle") && e.kingdom == Some(k)).map(|e| e.id).unwrap();
    let cpos = w.ents[&castle].pos;
    let guild = w.ents.values().find(|e| e.def.name == "guild_warrior" && e.kingdom == Some(k)).map(|e| e.id).unwrap();
    let hero = w.spawn_unit_at("hero_warrior", near_spot(&w, cpos, 12.0), Some(k), Some(guild)).unwrap();
    let spot = near_spot(&w, V2::new(cpos.x + 25.0, cpos.y), 3.0);
    w.run_tick(&frame(1, &[Command::Flag { kind: 3, x: spot.x, y: spot.y, target: None, reward: 500.0 }]));
    assert_eq!(w.flags.len(), 1, "explore flag placed on explored land");
    let f = w.flags[0].id;
    let before = held(&w, hero);
    let mut done = false;
    for _ in 0..30_000 {
        w.quant(TICK_MS);
        if w.flags.is_empty() {
            done = true;
            break;
        }
    }
    assert!(done, "the flag was never explored");
    assert!(w.events.iter().any(|e| matches!(e, Event::FlagGone(x) if *x == f)) || held(&w, hero) >= before + 500.0);
    let paid: Vec<Id> = w.ents.values().filter(|e| e.has_class("hero") && e.gold + e.tax_gold >= 500.0).map(|e| e.id).collect();
    assert!(!paid.is_empty(), "nobody took the prize");
}

/// Protect flags: each new day the guards near the flagged building split
/// `trunc(prize) / days` and the order counts down; after
/// `m2ProtectFlag_ActivePeriod` days it is gone.
#[test]
fn install_protect_flag_pays_by_the_day() {
    let Some(mut w) = single_01(11) else { return };
    w.quant(TICK_MS);
    let k = w.player.unwrap();
    w.kingdoms.list[k].add(Treasure::Money, 5000.0).unwrap();
    let guild = w.ents.values().find(|e| e.def.name == "guild_warrior" && e.kingdom == Some(k)).map(|e| e.id).unwrap();
    let gpos = w.ents[&guild].pos;
    w.run_tick(&frame(1, &[Command::Flag { kind: 1, x: gpos.x, y: gpos.y, target: Some(guild), reward: 500.0 }]));
    assert_eq!(w.flags.len(), 1);
    let days = w.flags[0].days;
    assert_eq!(days, w.target_set.protect_flag_active_period);
    let hero = w.spawn_unit_at("hero_warrior", near_spot(&w, gpos, 10.0), Some(k), None).unwrap();
    // Day ticks straight from the handler (the day length is minutes).
    let g0 = held(&w, hero);
    assert!(quest::present_heroes(&w, guild, 3).contains(&hero), "the hero guards the guild");
    quest::flags_new_day(&mut w);
    let per = 500 / days;
    {
        let n = quest::present_heroes(&w, guild, 3).len() as f32;
        assert!(held(&w, hero) - g0 > 0.0);
        assert_eq!(held(&w, hero), g0 + m2_sim::num::st(per as f64 / n as f64));
        assert_eq!(w.flags[0].reward, (500 - per) as f32);
    }
    assert_eq!(w.flags[0].days, days - 1);
    for _ in 1..days {
        quest::flags_new_day(&mut w);
    }
    assert!(w.flags.is_empty(), "the order ran out of days");
}

/// Fear flags count down `m2FearFlag_ActivePeriod` days and push danger
/// into their own kingdom's safety field.
#[test]
fn install_fear_flag_scares_and_expires() {
    let Some(mut w) = single_01(13) else { return };
    w.quant(TICK_MS);
    let k = w.player.unwrap();
    w.kingdoms.list[k].add(Treasure::Money, 5000.0).unwrap();
    let castle = w.ents.values().find(|e| e.has_class("castle") && e.kingdom == Some(k)).map(|e| e.id).unwrap();
    let spot = near_spot(&w, w.ents[&castle].pos, 15.0);
    w.run_tick(&frame(1, &[Command::Flag { kind: 2, x: spot.x, y: spot.y, target: None, reward: 300.0 }]));
    assert_eq!(w.flags.len(), 1);
    assert_eq!(w.flags[0].days, w.target_set.fear_flag_active_period);
    w.quant(TICK_MS);
    // Rebuild the field with and without the flag: the difference at the
    // flag is its emission, `trunc(prize) * EmissionPower * -1`.
    let mut with = w.safety.clone().unwrap();
    with.rebuild(|f| quest::emit_all(&w, f));
    let flags = std::mem::take(&mut w.flags);
    let mut without = w.safety.clone().unwrap();
    without.rebuild(|f| quest::emit_all(&w, f));
    w.flags = flags;
    let p = [spot.x, spot.y];
    let power = m2_sim::num::st(300.0 * w.target_set.fear_flag_emission_power as f64 * -1.0);
    assert!((with.value_at(k, p) - without.value_at(k, p) - power).abs() < 1e-3, "{} {} {power}", with.value_at(k, p), without.value_at(k, p));
    for _ in 0..w.target_set.fear_flag_active_period {
        quest::flags_new_day(&mut w);
    }
    assert!(w.flags.is_empty(), "the fear flag expired");
}

/// The day's income: castle money plus the kingdom's income bonus.
#[test]
fn install_income_bonus_adds_to_the_castle_income() {
    let Some(mut w) = single_01(15) else { return };
    w.quant(TICK_MS);
    let k = w.player.unwrap();
    let castle = w.ents.values().find(|e| e.has_class("castle") && e.kingdom == Some(k)).map(|e| e.id).unwrap();
    let per = w.ents[&castle].generator.map_or(0.0, |g| g.per_day[0]);
    let m0 = w.treasury(Some(k));
    w.new_day(1);
    let plain = w.treasury(Some(k)) - m0;
    w.set_income_bonus(k, 50.0, 1000.0);
    let m1 = w.treasury(Some(k));
    w.new_day(2);
    let bonus = w.treasury(Some(k)) - m1;
    if per > 0.0 {
        assert_eq!(plain, per);
        assert_eq!(bonus, m2_sim::num::st(m2_game::economy::income::income_with_bonus(per, 50.0)));
    }
}

/// Upgrading the warrior guild: the slot's cost is paid, max health rises
/// by the slot's health with the value kept, and peasants build the rest.
#[test]
fn install_upgrade_the_warrior_guild() {
    let Some(mut w) = single_01(2) else { return };
    w.quant(TICK_MS);
    let k = w.player.unwrap();
    let g = w.owned(k, "guild_warrior").next().unwrap().id;
    let st = w.upgrade_offer(g);
    assert_eq!(st.offer, build::Offer::Active);
    assert_eq!(st.cost, Some(200.0));
    let (gold, hp, max) = (w.treasury(Some(k)), w.ents[&g].hp, w.ents[&g].max_hp);
    let door0 = w.ents[&g].door.unwrap();
    w.run_tick(&frame(1, &[Command::Upgrade { building: g }]));
    let e = &w.ents[&g];
    assert_eq!(w.treasury(Some(k)), gold - 200.0);
    assert_eq!((e.hp, e.max_hp, e.upgrade, e.in_build), (hp, max + 500.0, Some(1), true));
    // The door is now `door_p_l1_` (0x5441b0 picks the bone of the current
    // upgrade), turned with the guild; guild_warrior's three door bones
    // sit at the same spot.
    let (p0, p1) = (e.def.door_at(0).unwrap(), e.def.door_at(1).unwrap());
    let d = e.door.unwrap();
    let (f, s) = (e.fwd, nav::dist(door0, e.pos) / p0[0].hypot(p0[1]));
    let want = V2::new(e.pos.x + (p1[0] * f.x - p1[1] * f.y) * s, e.pos.y + (p1[0] * f.y + p1[1] * f.x) * s);
    assert!(nav::dist(d, want) < 1e-3, "{d:?} {want:?}");
    let rogue = w.defs.get(&w.vfs.clone(), "guild_rogue").unwrap();
    // Doors named only by level (`door_p_l0_`) count as level 0, and the
    // rogue guild's level-1 door is elsewhere.
    assert!(rogue.door.is_some() && rogue.door_at(1).is_some() && rogue.door != rogue.door_at(1));
    // Not again while it is being built.
    assert_eq!(w.upgrade_offer(g).offer, build::Offer::Inactive);
    for _ in 0..(120_000 / TICK_MS) {
        w.quant(TICK_MS);
        if !w.ents[&g].in_build {
            break;
        }
    }
    assert!(!w.ents[&g].in_build, "{} of {}", w.ents[&g].hp, w.ents[&g].max_hp);
    // The second level costs 1000; guild_warrior's `Max upgrade` is 3.
    assert_eq!(w.upgrade_offer(g).cost, Some(1000.0));
}

/// The shipped spells load from every copy of spells.xml: the base spells
/// and the expansions' ones, a later copy replacing a spell of the same
/// name (the patch's cheaper roots).
#[test]
fn install_spells_load() {
    let Some(vfs) = m2_game::install::vfs() else { return };
    let db = m2_game::magic::SpellDb::load(&vfs);
    let l = db.get("magic_lightning").expect("lightning");
    assert_eq!((l.cost, l.strength, l.target), (250, -100.0, m2_game::magic::Target::Enemy));
    assert_eq!(l.dependees, vec!["magic_building".to_string()]);
    assert!(db.get("magic_heal").is_some_and(|h| h.strength == 300.0 && h.filter == vec!["unit".to_string()]));
    assert!(db.get("magic_extortion").is_some_and(|e| e.instant && e.percent == 30.0));
    assert!(db.get("magic_summon_beast").is_some_and(|s| s.spawn.as_deref() == Some("summon_bear") && s.live_time == 60.0));
    assert!(db.ranges.len() >= 7, "{:?}", db.ranges);
    // Squared bounds (0x4de320): 26 m costs x3, 210 m x10 (record_research.js) [R].
    assert_eq!(db.range_multiplier(30.0), 1.0);
    assert_eq!(db.range_multiplier(676.0), 3.0);
    assert_eq!(db.range_multiplier(44335.777), 10.0);
    let names: std::collections::HashSet<&str> = db.spells.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names.len(), db.spells.len());
    assert!(db.spells.len() <= 50, "{} spells (the game keeps 50)", db.spells.len());
}

/// Research at the warrior guild: the price is paid at once, the
/// invention is done after its time and then counts for that guild's own
/// lab (and the kingdom's record); a second warrior guild still offers it
/// (IsInvented 0x644570 on the building's lab) [O].
#[test]
fn install_research_at_a_guild() {
    let Some(mut w) = single_01(3) else { return };
    w.quant(TICK_MS);
    let k = w.player.unwrap();
    let guild = w.ents.values().find(|e| e.def.name == "guild_warrior" && e.kingdom == Some(k)).map(|e| e.id).expect("warrior guild");
    let _ = w.kingdoms.list[k].add(Treasure::Money, 5000.0);
    let st = w.invent_offer(guild, "magic_call_to_arms");
    assert_eq!(st.offer, build::Offer::Active, "{st:?}");
    assert_eq!(st.cost, Some(300.0));
    // Level 2 research needs the guild's upgrade.
    assert_eq!(w.invent_offer(guild, "warrior_imp_attack").offer, build::Offer::Inactive);
    let gold = w.treasury(Some(k));
    w.run_tick(&frame(1, &[Command::Invent { building: guild, invention: "magic_call_to_arms".into() }]));
    assert_eq!(w.treasury(Some(k)), gold - 300.0);
    assert_eq!(w.invent_offer(guild, "magic_call_to_arms").offer, build::Offer::Inactive, "in progress");
    let t0 = w.now();
    while !w.invented(k, "magic_call_to_arms") && w.now() - t0 < 30_000 {
        w.quant(TICK_MS);
    }
    assert!((14_500..16_000).contains(&(w.now() - t0)), "{}", w.now() - t0);
    assert_eq!(w.invent_offer(guild, "magic_call_to_arms").offer, build::Offer::Hidden);
    assert!(w.magic.labs.is_empty());
    assert!(w.invented_at(guild, "magic_call_to_arms"));
    let c = w.ents[&guild].pos;
    let other = w.spawn_building_at("guild_warrior", m2_sim::loco::V2::new(c.x + 25.0, c.y), m2_sim::loco::V2::new(1.0, 0.0), Some(k)).unwrap();
    assert!(!w.invented_at(other, "magic_call_to_arms"));
    assert_eq!(w.invent_offer(other, "magic_call_to_arms").offer, build::Offer::Active);
    assert!(w.invent_available(other, "magic_call_to_arms") && !w.invent_available(guild, "magic_call_to_arms"));
}

/// Research against a real-game recording (`tools/oracle/record_research.js`):
/// `M2_RESEARCH_RECORDING` names one or more `m2oracle-<pid>-research*.jsonl`
/// (`;`-separated). Each recorded order (`apply`: money before/after) is
/// given to the player's building of the same name at the same offset from
/// the first order; the price and the completion time (the lab quant that
/// pops the queue, `lab`) must match, queued research included (it starts
/// when the one before it is done). Spell cost multipliers (`mult`, nearest
/// dependee d2 and the result) are checked against `SpellDb::cost_multiplier`.
#[test]
fn install_research_replay() {
    let Ok(paths) = std::env::var("M2_RESEARCH_RECORDING") else { return };
    let Some(mut w) = single_01(3) else { return };
    let f = |v: &serde_json::Value| f32::from_bits(v.as_u64().unwrap_or(0) as u32);
    let rows: Vec<serde_json::Value> = paths.split(';').flat_map(|p| std::fs::read_to_string(p).unwrap_or_default().lines().filter_map(|l| serde_json::from_str(l).ok()).collect::<Vec<_>>()).collect();
    let t = |r: &serde_json::Value| r["t"].as_i64().unwrap_or(0);
    // Multipliers: every recorded point.
    let mut mults = 0;
    for r in rows.iter().filter(|r| r["ev"] == "mult") {
        let d2 = r["d2s"].as_array().map(|a| a.iter().map(f).fold(f32::MAX, f32::min)).filter(|d| *d < f32::MAX);
        assert_eq!(w.spells.cost_multiplier(d2), f(&r["mult"]), "{} multiplier at d2 {d2:?}", r["spell"]);
        mults += 1;
    }
    // Orders: (offset ms, building, invention, price, done at offset).
    let applies: Vec<&serde_json::Value> = rows.iter().filter(|r| r["ev"] == "apply").collect();
    let acts: Vec<&serde_json::Value> = rows.iter().filter(|r| r["ev"] == "act").collect();
    let pops: Vec<&serde_json::Value> = rows.iter().filter(|r| r["ev"] == "lab").collect();
    let Some(t0) = applies.first().map(|r| t(r)) else {
        eprintln!("{mults} multipliers, no research");
        return;
    };
    let mut orders = Vec::new();
    let mut used = vec![false; pops.len()];
    for a in &applies {
        let bld = acts.iter().find(|x| t(x) == t(a) && x["line"].as_str().is_some_and(|l| l.ends_with(a["inv"].as_str().unwrap_or("?")))).and_then(|x| x["bld"].as_str()).unwrap_or("").to_string();
        let price = f(&a["money0"]) - f(&a["money1"]);
        // This order's pop: the first unused pop of that building after it.
        let done = pops.iter().enumerate().find(|(i, p)| !used[*i] && p["n"] == bld.as_str() && t(p) > t(a)).map(|(i, p)| {
            used[i] = true;
            t(p) - t0
        });
        orders.push((t(a) - t0, bld, a["inv"].as_str().unwrap_or("").to_string(), price, done));
    }
    let k = w.player.unwrap();
    // The recording used buildings the port's single_01 player has not got
    // at the start (a guild_hunter, the map's guild_mage): build them.
    let castle = w.ents.values().find(|e| e.has_class("castle") && e.kingdom == Some(k)).map(|e| e.pos).expect("castle");
    for o in &orders {
        if w.owned(k, &o.1).next().is_none() {
            let _ = w.kingdoms.list[k].add(Treasure::Money, 20_000.0);
            if w.build_offer(w.ents.values().find(|e| e.has_class("castle") && e.kingdom == Some(k)).unwrap().id, &o.1).offer == build::Offer::Active {
                built(&mut w, &o.1, castle, k);
            }
        }
    }
    let _ = w.kingdoms.list[k].add(Treasure::Money, 100_000.0);
    let start = w.now();
    let end = orders.iter().filter_map(|o| o.4).max().unwrap_or(0) + 2_000;
    let mut tick = 0;
    let mut placed: Vec<Option<(Id, i64)>> = vec![None; orders.len()];
    let mut done_at: Vec<Option<i64>> = vec![None; orders.len()];
    while w.now() - start <= end {
        let rel = w.now() - start;
        let mut cmds = Vec::new();
        for (i, o) in orders.iter().enumerate() {
            if placed[i].is_none() && o.0 <= rel {
                let b = w.ents.values().filter(|e| e.alive && e.kingdom == Some(k) && e.def.name == o.1).map(|e| e.id).min();
                match b {
                    Some(b) => {
                        let gold = w.treasury(Some(k));
                        let st = w.invent_offer(b, &o.2);
                        eprintln!("order {} at {} ({}): offer {:?} cost {:?} (game {})", o.2, rel, o.1, st.offer, st.cost, o.3);
                        cmds.push(Command::Invent { building: b, invention: o.2.clone() });
                        placed[i] = Some((b, (gold * 100.0) as i64));
                    }
                    None => {
                        eprintln!("order {} ({}): the player has no such building", o.2, o.1);
                        placed[i] = Some((0, -1));
                    }
                }
            }
        }
        let gold0 = w.treasury(Some(k));
        w.run_tick(&frame(tick, &cmds));
        tick += 1;
        if !cmds.is_empty() {
            let paid = gold0 - w.treasury(Some(k));
            let price: f32 = orders.iter().zip(&placed).filter(|(o, p)| o.0 <= rel && p.is_some_and(|p| p.1 >= 0) && cmds.iter().any(|c| matches!(c, Command::Invent { invention, .. } if *invention == o.2))).map(|(o, _)| o.3).sum();
            assert_eq!(paid, price, "price paid at {rel}");
        }
        for ev in std::mem::take(&mut w.events) {
            if let Event::Invented { name, building } = ev {
                if let Some(i) = orders.iter().enumerate().position(|(i, o)| o.2 == name && placed[i].is_some_and(|p| p.0 == building) && done_at[i].is_none()) {
                    done_at[i] = Some(w.now() - start);
                }
            }
        }
    }
    let mut matched = 0;
    for (i, o) in orders.iter().enumerate() {
        eprintln!("{} at {}: done {:?} vs game {:?}", o.2, o.1, done_at[i], o.4);
        if placed[i].is_some_and(|p| p.1 >= 0) {
            let (Some(got), Some(want)) = (done_at[i], o.4) else { panic!("{} not done ({:?} vs {:?})", o.2, done_at[i], o.4) };
            assert!((got - want).abs() <= 2 * TICK_MS as i64, "{} done at {got}, game {want}", o.2);
            matched += 1;
        }
    }
    eprintln!("{mults} multipliers, {matched}/{} research orders matched", orders.len());
    assert!(matched > 0);
}

/// An enemy the player can see, for the spell tests.
fn visible_enemy(w: &World, k: usize) -> Option<Id> {
    w.ents.values().filter(|e| e.alive && e.is_unit() && e.inside.is_none() && ai::at_war(w, Some(k), e.kingdom) && !w.fog.as_ref().is_some_and(|f| f.fogged(k, e.pos.x, e.pos.y))).map(|e| e.id).min()
}

/// Lightning on a visible enemy: the damage through its magic defence,
/// the price times the distance multiplier, the cooldown; then the state
/// saves and loads with the research, cooldown and mana in it.
#[test]
fn install_cast_lightning_and_save() {
    let Some(mut w) = single_01(5) else { return };
    let k = w.player.unwrap();
    let mut t = 0;
    let mut enemy = None;
    while enemy.is_none() && t < 6000 {
        w.run_tick(&frame(t, &[]));
        enemy = visible_enemy(&w, k);
        t += 1;
    }
    let Some(enemy) = enemy else { panic!("no visible enemy") };
    let _ = w.kingdoms.list[k].add(Treasure::Money, 10_000.0);
    // Unknown until researched.
    let at = w.ents[&enemy].pos;
    let c = Command::Cast { kingdom: k as u8, spell: "magic_lightning".into(), x: at.x, y: at.y, target: Some(enemy) };
    w.run_tick(&frame(t, &[c.clone()]));
    t += 1;
    assert!(w.magic.cooldowns.is_empty(), "an unknown spell starts no cooldown");
    w.invent(k, "magic_lightning");
    let spell = w.spells.get("magic_lightning").unwrap().clone();
    let at = w.ents[&enemy].pos;
    let price = w.spell_price(k, &spell, at);
    let hp = w.ents[&enemy].hp;
    let def = w.ents[&enemy].fighter.rpg.as_ref().map_or(0.0, |r| r.defence(m2_sim::combat::Channel::Magic));
    let gold = w.treasury(Some(k));
    w.command(&Command::Cast { kingdom: k as u8, spell: "magic_lightning".into(), x: at.x, y: at.y, target: Some(enemy) });
    let want = m2_game::magic::health_change(-100.0, Some(def));
    let e = &w.ents[&enemy];
    assert!((e.hp - (hp + want).max(0.0)).abs() < 1e-3 || !e.alive, "hp {} -> {} (want {want})", hp, e.hp);
    assert_eq!(w.treasury(Some(k)), gold - price);
    assert!(price >= 250.0);
    assert!(w.events.iter().any(|e| matches!(e, Event::SpellCast { spell, .. } if spell == "magic_lightning")));
    // The one-second cooldown refuses a second cast at once.
    let gold = w.treasury(Some(k));
    w.command(&Command::Cast { kingdom: k as u8, spell: "magic_lightning".into(), x: at.x, y: at.y, target: Some(enemy) });
    assert_eq!(w.treasury(Some(k)), gold);
    // Save and load with the magic state, then run on identically.
    let guild = w.ents.values().find(|e| e.def.name == "guild_warrior" && e.kingdom == Some(k)).map(|e| e.id).unwrap();
    w.command(&Command::Invent { building: guild, invention: "magic_call_to_arms".into() });
    for _ in 0..50 {
        w.run_tick(&frame(t, &[]));
        t += 1;
    }
    assert!(!w.magic.labs.is_empty() && !w.magic.cooldowns.is_empty());
    let saved = w.state().expect("save");
    let mut b = World::restore(w.vfs.clone(), 0.0, &saved).expect("load");
    assert_eq!(b.state_hash(), w.state_hash());
    assert_eq!(b.state().unwrap(), saved);
    for _ in 0..800 {
        let f = frame(t, &[]);
        w.run_tick(&f);
        b.run_tick(&f);
        t += 1;
    }
    assert_eq!(b.state_hash(), w.state_hash());
    assert!(b.invented(k, "magic_call_to_arms"));
}

/// Heroes with a Mana extender get the RPG module's maximum, regain mana
/// with game time, and spend it on actions with a mana cost.
#[test]
fn install_hero_mana() {
    let Some(mut w) = single_01(2) else { return };
    w.quant(TICK_MS);
    let k = w.player.unwrap();
    let castle = w.caster_point(k);
    let id = w.spawn_unit_at("hero_mage", castle, Some(k), None).expect("a mage");
    let f = &w.ents[&id].fighter;
    assert!(f.has_mana && f.max_mana > 0.0 && f.mana == f.max_mana, "{} / {}", f.mana, f.max_mana);
    let w_id = w.spawn_unit_at("hero_warrior", castle, Some(k), None).expect("a warrior");
    assert!(!w.ents[&w_id].fighter.has_mana);
    w.ents.get_mut(&id).unwrap().fighter.mana = 0.0;
    let t0 = w.now();
    while w.now() - t0 < 2000 {
        w.quant(TICK_MS);
    }
    let m = w.ents[&id].fighter.mana;
    assert!((1.5..=2.5).contains(&m), "{m}");
    assert!(fight::mana_ok(&w.ents[&id].fighter, 1.0));
    assert!(!fight::mana_ok(&w.ents[&id].fighter, 5.0));
    assert!(fight::mana_ok(&w.ents[&w_id].fighter, 0.0));
}

/// The def inventories put the guard bonuses and the hero armour into the
/// RPG cache: a guard's halberd adds 1 melee dps, a warrior's grade-0
/// armour 20 melee defence (both match recorded hits, oracle_items).
#[test]
fn install_def_items_fill_the_cache() {
    let Some(mut w) = single_01(4) else { return };
    w.quant(TICK_MS);
    let k = w.player.unwrap();
    let castle = w.ents.values().find(|e| e.has_class("castle") && e.kingdom == Some(k)).map(|e| e.id).expect("castle");
    let pos = w.ents[&castle].pos;
    let guard = w.spawn_unit_at("guard", pos, Some(k), None).expect("a guard");
    let g = &w.ents[&guard].fighter;
    assert!(g.items.iter().any(|i| matches!(i, m2_game::items::Item::Weapon(n) if n == "sitizen_guard_halberd_01")), "{:?}", g.items);
    assert_eq!(g.rpg.as_ref().unwrap().cache.dps, [1.0, 0.0, 0.0]);
    let hero = w.spawn_unit_at("hero_warrior", pos, Some(k), None).expect("a warrior");
    assert_eq!(w.ents[&hero].fighter.rpg.as_ref().unwrap().cache.defence[0], 20.0);
}

/// A hero buys a better sword at a smithy once it is researched: the price
/// leaves its purse for the smithy's cash, the old sword is replaced and
/// the new sword's dps is in the cache. Saved and loaded intact.
#[test]
fn install_hero_buys_a_better_sword() {
    use m2_game::items::Item;
    let Some(mut w) = single_01(6) else { return };
    w.quant(TICK_MS);
    let k = w.player.unwrap();
    let castle = w.ents.values().find(|e| e.has_class("castle") && e.kingdom == Some(k)).map(|e| e.id).expect("castle");
    let cpos = w.ents[&castle].pos;
    w.kingdoms.list[k].add(Treasure::Money, 5000.0).unwrap();
    let at = free_spot(&mut w, "smithy", cpos).expect("room for a smithy");
    let s = w.build(castle, "smithy", at, V2::new(1.0, 0.0)).expect("a smithy");
    let e = w.ents.get_mut(&s).unwrap();
    e.hp = e.max_hp;
    w.construction();
    assert!(!w.ents[&s].in_build);
    let hero = w.spawn_unit_at("hero_warrior", at, Some(k), None).expect("a warrior");
    w.ents.get_mut(&hero).unwrap().gold = 1000.0;
    assert_eq!(w.purchase_offer(hero, s), None, "nothing researched yet");
    // The kingdom's record alone does not stock the smithy: its own lab
    // must have it (0x43e420 -> 0x644840 on the seller) [O].
    w.invent(k, "swords_1");
    assert_eq!(w.purchase_offer(hero, s), None, "another lab's research");
    w.invent_at(s, "swords_1");
    let (item, price) = w.purchase_offer(hero, s).expect("a sword to buy");
    assert_eq!(item, super::items::Purchase::Item(Item::Weapon("hero_warrior_sword_02".into())));
    let sword = w.defs.decour.weapon("hero_warrior_sword_02").unwrap().clone();
    assert_eq!(price, sword.cost);
    let (shop_gold, dps) = (w.ents[&s].gold, w.ents[&hero].fighter.rpg.as_ref().unwrap().cache.dps[0]);
    assert_eq!(w.buy(hero, s), Some(item));
    let h = &w.ents[&hero];
    assert_eq!(h.gold, 1000.0 - price);
    assert_eq!(w.ents[&s].gold, shop_gold + price);
    assert_eq!(h.fighter.items.iter().filter(|i| matches!(i, Item::Weapon(_))).count(), 1);
    let old = w.defs.decour.weapon(&match w.ents[&hero].def.items.iter().find(|i| matches!(i, Item::Weapon(_))) {
        Some(Item::Weapon(n)) => n.clone(),
        _ => unreachable!(),
    }).map_or(0.0, |x| x.params.dps[0]);
    assert_eq!(h.fighter.rpg.as_ref().unwrap().cache.dps[0], dps - old + sword.params.dps[0]);
    // The same sword is not dearer than the one worn: nothing more to buy.
    assert_eq!(w.purchase_offer(hero, s), None);
    let saved = w.state().expect("save");
    let b = World::restore(w.vfs.clone(), 0.0, &saved).expect("load");
    assert_eq!(b.ents[&hero].fighter.items, w.ents[&hero].fighter.items);
    assert!(b.invented(k, "swords_1") && b.invented_at(s, "swords_1"));
    assert_eq!(b.state().unwrap(), saved);
}

/// A finished tower upgrade swaps the tower's attack for the improved one
/// (`add_action` / `remove_action`), and a finished castle level raises its
/// daily money (TreasuresGenerator 0x724880).
#[test]
fn install_upgrades_add_actions_and_income() {
    let Some(mut w) = single_01(8) else { return };
    w.quant(TICK_MS);
    let k = w.player.unwrap();
    let castle = w.ents.values().find(|e| e.has_class("castle") && e.kingdom == Some(k)).map(|e| e.id).expect("castle");
    let cpos = w.ents[&castle].pos;
    w.kingdoms.list[k].add(Treasure::Money, 20000.0).unwrap();
    let at = free_spot(&mut w, "tower_guard", cpos).expect("room for a tower");
    let t = w.build(castle, "tower_guard", at, V2::new(1.0, 0.0)).expect("a tower");
    let finish = |w: &mut World, id: Id| {
        let e = w.ents.get_mut(&id).unwrap();
        e.hp = e.max_hp;
        w.construction();
    };
    finish(&mut w, t);
    let on = |w: &World, name: &str| {
        let e = &w.ents[&t];
        e.def.actions.iter().position(|a| a.name.eq_ignore_ascii_case(name)).map(|i| e.fighter.active[i])
    };
    assert_eq!((on(&w, "tower_guard_attack"), on(&w, "tower_guard_imp_attack")), (Some(true), Some(false)));
    if w.upgrade(t) {
        finish(&mut w, t);
        assert_eq!((on(&w, "tower_guard_attack"), on(&w, "tower_guard_imp_attack")), (Some(false), Some(true)));
    } else {
        eprintln!("tower upgrade not offered: {:?}", w.upgrade_offer(t));
    }
    let before = w.ents[&castle].generator.map(|g| g.per_day[0]);
    let slot = w.ents[&castle].upgrade.unwrap_or(0);
    let money = w.ents[&castle].def.upgrades.as_ref().and_then(|u| u.slots.get(slot as usize)).map(|s| s.money);
    if w.upgrade(castle) {
        finish(&mut w, castle);
        assert_eq!(w.ents[&castle].generator.map(|g| g.per_day[0]), before.zip(money).map(|(b, m)| b + m));
    } else {
        eprintln!("castle upgrade not offered: {:?}", w.upgrade_offer(castle));
    }
}

/// A bought building raises its zones as path obstacles at once (queued
/// for the next quant's rebuild); a destroyed map building drops its
/// obstacles, stands as a ruin for 6 s, and the network then lets a
/// path through where it stood.
#[test]
fn install_buildings_block_and_ruins_do_not() {
    let Some(mut w) = single_01(7) else { return };
    w.quant(TICK_MS);
    let k = w.player.unwrap();
    let castle = w.ents.values().find(|e| e.has_class("castle") && e.kingdom == Some(k)).map(|e| e.id).expect("castle");
    w.kingdoms.list[k].add(Treasure::Money, 5000.0).unwrap();
    let cpos = w.ents[&castle].pos;
    let at = free_spot(&mut w, "market", cpos).expect("room for a market");
    assert!(!w.nav.blocked(at), "the spot is open before");
    w.run_tick(&frame(1, &[Command::Build { seller: castle, raw: "market".into(), x: at.x, y: at.y, fx: 1.0, fy: 0.0 }]));
    let m = w.owned(k, "market").next().expect("the market stands").id;
    assert!(!w.ents[&m].obstacles.is_empty(), "the market's zones are obstacles");
    // The market is an actor: its obstacles carry the unit bit.
    assert!(w.ents[&m].def.actor);
    for &o in &w.ents[&m].obstacles {
        assert_eq!(w.nav.net.as_ref().unwrap().obstacles[o as usize].flags & 2, 2);
    }
    // Units never become network obstacles (no ObstacleID: class 0xFF).
    assert!(w.ents.values().filter(|e| e.kind == Kind::Unit).all(|e| e.obstacles.is_empty()));
    assert!(w.nav.edited);
    w.quant(TICK_MS);
    assert!(w.nav.net.as_ref().unwrap().pending.is_empty(), "the queue is applied at the next quant");
    assert!(w.nav.blocked(at), "the market's footprint blocks");

    // A rogue house, a map building: its obstacles go when it dies.
    let house = w.ents.values().find(|e| e.tags.iter().any(|t| t == "rouge_house") && !e.obstacles.is_empty()).map(|e| e.id).expect("a rogue house with zones");
    let hpos = w.ents[&house].pos;
    let obs = w.ents[&house].obstacles.clone();
    w.kill(house, None);
    let e = &w.ents[&house];
    assert!(e.obstacles.is_empty() && e.ruined.is_some(), "the house is a ruin without obstacles");
    let net = w.nav.net.as_ref().unwrap();
    for o in &obs {
        assert!(net.obstacle_free.contains(o), "obstacle {o} freed");
        assert!(net.blocks.iter().all(|b| !b.obstacles.contains(&(*o as usize))), "obstacle {o} left in a block");
    }
    w.quant(TICK_MS);
    assert!(!w.nav.blocked(hpos), "the ruin no longer blocks");
}

/// A hero low on mana drinks a ManaPotion: the potion leaves the
/// inventory and mana rises by the potion's percent of the maximum.
#[test]
fn install_mana_potion() {
    let Some(mut w) = single_01(2) else { return };
    w.quant(TICK_MS);
    let k = w.player.unwrap();
    let id = w.spawn_unit_at("hero_mage", w.caster_point(k), Some(k), None).expect("a mage");
    let b = w.defs.bottles.list.iter().find(|b| b.kind == m2_game::items::BottleKind::ManaPotion).cloned().expect("a mana potion");
    w.give_item(id, m2_game::items::Item::Bottle { kind: b.kind, name: b.name.clone(), effect: b.effect, cost: b.cost });
    let max = w.ents[&id].fighter.max_mana;
    w.ents.get_mut(&id).unwrap().fighter.mana = 0.0;
    assert!(w.drink_mana_potion(id));
    let want = m2_game::items::potion_health(0.0, max, b.effect).clamp(0.0, max);
    assert_eq!(w.ents[&id].fighter.mana, want);
    assert!(want > 0.0);
    assert!(!w.drink_mana_potion(id), "only one potion");
}

/// Places `raw` for kingdom `k` near `p` and finishes its construction.
fn built(w: &mut World, raw: &str, p: V2, k: usize) -> Id {
    let castle = w.ents.values().find(|e| e.has_class("castle") && e.kingdom == Some(k)).map(|e| e.id).expect("castle");
    let _ = w.kingdoms.list[k].add(Treasure::Money, 20_000.0);
    let at = free_spot(w, raw, p).expect("room");
    w.command(&Command::Build { seller: castle, raw: raw.into(), x: at.x, y: at.y, fx: 1.0, fy: 0.0 });
    let id = w.owned(k, raw).map(|e| e.id).max().expect("placed");
    let e = w.ents.get_mut(&id).unwrap();
    e.in_build = false;
    e.hp = e.max_hp;
    id
}

/// An enemy kingdom of `k`. Not taken from the map's units: single_01's
/// monsters come from its randomizer spawner, which waits on the
/// Randomization term (off without the mission menu's box, 0a8f750).
fn enemy_kingdom(w: &World, k: usize) -> usize {
    (0..w.kingdoms.list.len()).find(|&o| o != k && ai::at_war(w, Some(k), Some(o))).expect("an enemy kingdom")
}

/// Guard towers (StationaryAttack): a finished tower shoots the first
/// enemy of its sensor list within reach; the state saves and loads.
#[test]
fn install_guard_tower_fires() {
    let Some(mut w) = single_01(4) else { return };
    w.quant(TICK_MS);
    let k = w.player.unwrap();
    let foe = enemy_kingdom(&w, k);
    quiet(&mut w);
    let c = w.caster_point(k);
    let tower = built(&mut w, "tower_guard", c, k);
    assert!(w.ents[&tower].fighter.rpg.is_some(), "the tower has an RPG module");
    let (_, ranged) = w.max_reach(tower, tower);
    assert!(ranged > 5.0, "a tower shoots: {ranged}");
    let tp = w.ents[&tower].pos;
    let rat = w.spawn_unit_at("beast_rat", near_spot(&w, V2::new(tp.x + ranged * 0.5, tp.y), 3.0), Some(foe), None).expect("a rat");
    w.ents.get_mut(&rat).unwrap().unit.as_mut().unwrap().disabled = true;
    let hp0 = w.ents[&rat].hp;
    let mut aimed = false;
    for _ in 0..(20_000 / TICK_MS) {
        w.quant(TICK_MS);
        aimed |= w.ents[&tower].tower.target == Some(rat);
        if w.ents.get(&rat).is_none_or(|e| !e.alive || e.hp < hp0) {
            break;
        }
    }
    assert!(aimed, "the tower took the rat");
    assert!(w.ents.get(&rat).is_none_or(|e| !e.alive || e.hp < hp0), "the tower hit nothing");
    let saved = w.state().expect("save");
    let b = World::restore(w.vfs.clone(), 0.0, &saved).expect("load");
    assert_eq!(b.state_hash(), w.state_hash());
    assert_eq!(b.ents[&tower].tower, w.ents[&tower].tower);
}

/// HealEntity: a priest (class `healer`) heals a hurt hero of its kingdom
/// with a help action: health up, mana down.
#[test]
fn install_priest_heals_a_hurt_hero() {
    let Some(mut w) = single_01(6) else { return };
    w.quant(TICK_MS);
    let k = w.player.unwrap();
    quiet(&mut w);
    // Heroes without a home go to safety (0x4e6890): the guild is theirs.
    let guild = w.ents.values().find(|e| e.def.name == "guild_warrior" && e.kingdom == Some(k)).map(|e| e.id).expect("a guild");
    let c = w.ents[&guild].pos;
    let priest = w.spawn_unit_at("hero_priest", near_spot(&w, c, 12.0), Some(k), Some(guild)).expect("a priest");
    let warrior = w.spawn_unit_at("hero_warrior", near_spot(&w, c, 14.0), Some(k), Some(guild)).expect("a warrior");
    assert!(w.ents[&priest].def.actions.iter().any(|a| a.alignment == m2_game::combat::Alignment::Heal));
    let e = w.ents.get_mut(&warrior).unwrap();
    e.hp = e.max_hp * 0.3;
    e.unit.as_mut().unwrap().disabled = true;
    let hp0 = w.ents[&warrior].hp;
    assert_eq!(ability::heal_target(&w, priest), Some(warrior));
    let mana0 = w.ents[&priest].fighter.mana;
    let mut healed = false;
    for _ in 0..(30_000 / TICK_MS) {
        w.quant(TICK_MS);
        if w.ents[&warrior].hp > hp0 + 1.0 {
            healed = true;
            break;
        }
    }
    assert!(healed, "no heal: {} of {}", w.ents[&warrior].hp, w.ents[&warrior].max_hp);
    assert!(w.ents[&priest].fighter.mana < mana0, "the heal cost mana");
}

/// Theft: a rogue picks a corpse with gold (TheftTask allure, the
/// `unit` theft relation x7), walks to it and takes the whole purse. Next
/// to a living enemy building the same rogue attacks it instead (the
/// AttackEntity allure is the higher one there).
#[test]
fn install_rogue_steals() {
    let Some(mut w) = single_01(8) else { return };
    w.quant(TICK_MS);
    let k = w.player.unwrap();
    let foe = enemy_kingdom(&w, k);
    quiet(&mut w);
    let guild = w.ents.values().find(|e| e.def.name == "guild_warrior" && e.kingdom == Some(k)).map(|e| e.id).expect("a guild");
    let c = w.ents[&guild].pos;
    let rogue = w.spawn_unit_at("hero_rogue", near_spot(&w, c, 12.0), Some(k), Some(guild)).expect("a rogue");
    let rp = w.ents[&rogue].pos;
    // A skeleton: its grave_monster keeps 20 % on the corpse (a rat has no
    // grave and loses its whole purse to the death prize).
    let rat = w.spawn_unit_at("undead_skeleton", near_spot(&w, V2::new(rp.x + 6.0, rp.y), 3.0), Some(foe), None).expect("a skeleton");
    w.ents.get_mut(&rat).unwrap().gold = 120.0;
    let g_kill = held(&w, rogue);
    w.kill(rat, None);
    // The death prize (0x43a220): the rogue, a hero at war within 17 m,
    // takes 80 %; the corpse (grave_monster) keeps 20 %.
    assert!(w.ents[&rat].def.grave_name);
    assert!(!w.ents[&rat].alive && (w.ents[&rat].gold - 24.0).abs() < 1e-4, "corpse keeps {}", w.ents[&rat].gold);
    assert!((held(&w, rogue) - (g_kill + 96.0)).abs() < 1e-4);
    let kept = w.ents[&rat].gold;
    assert_eq!(ability::theft_target(&w, rogue), Some(rat));
    let g0 = held(&w, rogue);
    let mut stole = false;
    let mut asked = false;
    for _ in 0..(20_000 / TICK_MS) {
        w.quant(TICK_MS);
        asked |= w.events.iter().any(|e| *e == Event::Ask { unit: rogue, event: "theft" });
        if w.ents.get(&rat).is_none_or(|e| e.gold == 0.0) {
            stole = true;
            break;
        }
    }
    assert!(stole, "no theft");
    assert_eq!(held(&w, rogue), g0 + kept);
    assert!(asked, "the rogue voices the theft");
}

/// Every mission of the base game and the three expansions: its script's
/// terms and actions are all known to the world, and the mission runs
/// headless (`M2_SCRIPT_SECS` game seconds, 60 by default) without a term
/// or action going unsupported. Prints the quests launched and finished.
#[test]
fn install_every_mission_script_runs() {
    let Some(base) = m2_game::install::vfs() else { return };
    let root = base.install().to_path_buf();
    let secs: u32 = std::env::var("M2_SCRIPT_SECS").ok().and_then(|s| s.parse().ok()).unwrap_or(60);
    let only = std::env::var("M2_SCRIPT_ONLY").ok();
    let mut seen = std::collections::BTreeSet::new();
    let (mut missions, mut failed_loads) = (0, Vec::new());
    let mut unknown: std::collections::BTreeMap<String, Vec<String>> = Default::default();
    let mut unsupported: std::collections::BTreeMap<String, Vec<String>> = Default::default();
    for ed in [m2_vfs::Edition::Base, m2_vfs::Edition::Expansion(1), m2_vfs::Edition::Expansion(2), m2_vfs::Edition::Expansion(3)] {
        let Ok(vfs) = m2_vfs::Vfs::mount_install(&root, ed) else { continue };
        let vfs = Arc::new(vfs);
        let names: Vec<String> = vfs.names().into_iter().filter(|n| n.starts_with("map/") && n.ends_with(".mi")).map(str::to_owned).collect();
        for name in names {
            let dir = name.rsplit_once('/').map_or("", |d| d.0).to_owned();
            if !seen.insert(dir.clone()) || only.as_deref().is_some_and(|o| !dir.contains(o)) {
                continue;
            }
            if !mission_file(&vfs, &dir).eq_ignore_ascii_case(&name) {
                continue;
            }
            let mut w = match World::load(vfs.clone(), &dir, 0.0, 1) {
                Ok(w) => w,
                Err(e) => {
                    failed_loads.push(format!("{dir}: {e}"));
                    continue;
                }
            };
            missions += 1;
            // Static: every term and action once, on a world of its own.
            if let Ok(mut probe) = World::load(vfs.clone(), &dir, 0.0, 1) {
                for m in script::coverage(&mut probe) {
                    unknown.entry(m).or_default().push(dir.clone());
                }
            }
            // Dynamic: the mission runs.
            let mut log = Vec::new();
            for _ in 0..(secs * 1000 / TICK_MS) {
                w.quant(TICK_MS);
                // The player closes every message box at once.
                while w.mission.close_message() {}
                for ev in std::mem::take(&mut w.events) {
                    match ev {
                        Event::Unsupported(what) => unsupported.entry(what).or_default().push(dir.clone()),
                        Event::Quest { name, state, .. } => log.push(format!("{:.1}s {name} {}", w.now() as f64 / 1000.0, match state {
                            None => "launched",
                            Some(true) => "won",
                            Some(false) => "lost",
                        })),
                        Event::MissionEnd { victory } => log.push(format!("{:.1}s mission {}", w.now() as f64 / 1000.0, if victory { "won" } else { "lost" })),
                        _ => {}
                    }
                }
                if w.outcome.is_some() {
                    break;
                }
            }
            eprintln!("{dir}: {}", log.join(", "));
        }
    }
    eprintln!("{missions} missions run ({secs} s each); {} failed to load", failed_loads.len());
    for f in &failed_loads {
        eprintln!("load failed: {f}");
    }
    for (what, dirs) in &unknown {
        eprintln!("unknown {what}: {} missions ({})", dirs.len(), dirs.first().unwrap());
    }
    for (what, dirs) in &unsupported {
        eprintln!("unsupported at run time {what}: {} missions ({})", dirs.len(), dirs.first().unwrap());
    }
    assert!(only.is_some() || missions >= 70, "only {missions} missions ran");
    assert!(unknown.is_empty(), "{} script items unknown", unknown.len());
    assert!(unsupported.is_empty(), "{} script items unsupported at run time", unsupported.len());
}

/// single_01: on day 3 the script sends the giant ogre (`first_ogre`)
/// along `ogre_path` (Waypoint, aggressive); its arrival in `ogre_appear`
/// fires `ogre_near_castle`, which launches `destroy_ogre_logo`.
#[test]
fn install_single_01_ogre_walks_its_waypoints() {
    let Some(vfs) = m2_game::install::vfs() else { return };
    let vfs = Arc::new(vfs);
    let mut w = World::load(vfs, "map/single_missions/single_01", 0.0, 1).unwrap();
    let (mut ordered, mut launched) = (None, None);
    for _ in 0..(240 * 1000 / TICK_MS) {
        w.quant(TICK_MS);
        while w.mission.close_message() {}
        for ev in std::mem::take(&mut w.events) {
            if let Event::Quest { name, state: None, .. } = ev {
                eprintln!("{} ms: {name} launched", w.now());
                if name == "destroy_ogre_logo" {
                    launched = Some(w.now());
                }
            }
        }
        if ordered.is_none() {
            let ogre = w.ents.values().find(|e| e.alive && e.tags.iter().any(|t| t.eq_ignore_ascii_case("first_ogre")));
            if ogre.is_some_and(|o| o.unit.as_ref().and_then(|u| u.task.as_ref()).is_some_and(|t| t.kind == m2_game::behaviour::ids::TaskKind::WaypointBold)) {
                ordered = Some(w.now());
            }
        }
        if launched.is_some() {
            break;
        }
    }
    eprintln!("ogre on its waypoints at {ordered:?} ms, destroy_ogre_logo launched at {launched:?} ms");
    // The game gives the order at 135.3 s (oracle record_quests.js on
    // single_01, message boxes closed at once): day 3 of 45 s days.
    assert!(ordered.is_some_and(|t| (134_000..=137_000).contains(&t)), "the ogre took its waypoint order at {ordered:?}");
    assert!(launched.is_some(), "destroy_ogre_logo never launched");
}

/// mp_01 with Alice (slot 0) on the first place and Bob (slot 1) on the
/// second, seen from `local`.
fn mp_01(local: u8) -> Option<World> {
    let vfs = m2_game::install::vfs()?;
    let mut w = World::load_with(Arc::new(vfs), "map/multiplayer_missions/mp_01", 0.0, 5, Some(mp::START_GOLD)).expect("mp_01 loads");
    w.script.auto_close = true;
    w.start_mp(&[(0u8, 0u8), (1, 1)].into_iter().collect(), Some(local), 3);
    Some(w)
}

fn mp_frame(tick: u32, inputs: &[(u8, Command)], left: &[u8]) -> Frame {
    let mut by: Vec<(u8, Vec<Vec<u8>>)> = Vec::new();
    for (s, c) in inputs {
        match by.iter_mut().find(|(x, _)| x == s) {
            Some((_, v)) => v.push(c.encode()),
            None => by.push((*s, vec![c.encode()])),
        }
    }
    Frame { tick, inputs: by, left: left.iter().map(|s| (*s, "gone".to_owned())).collect() }
}

/// Each slot's commands act for its own kingdom only; pause and speed do
/// nothing; the flag limit holds; a player who left gives no more
/// commands; the state is the same on both machines and survives a save.
#[test]
fn install_mp_commands_and_limits() {
    let (Some(mut a), Some(mut b)) = (mp_01(0), mp_01(1)) else { return };
    let (ka, kb) = (a.player.unwrap(), b.player.unwrap());
    assert_ne!(ka, kb);
    assert_eq!(a.kingdoms.list[ka].name, "player");
    assert_eq!(b.kingdoms.list[kb].name, "red_player");
    // The multiplayer start gold (0x9b40e4).
    assert_eq!(a.treasury(Some(ka)), mp::START_GOLD);
    let castle = |w: &World, k: usize| w.ents.values().find(|e| e.alive && e.kingdom == Some(k) && e.has_class("castle")).map(|e| (e.id, e.pos)).unwrap();
    let (ca, pa) = castle(&a, ka);
    let (cb, _) = castle(&a, kb);
    let (up_a, up_b) = (a.ents[&ca].upgrade, a.ents[&cb].upgrade);
    let mut flags = Vec::new();
    for i in 0..5 {
        flags.push((1u8, Command::Flag { kind: 3, x: pa.x + 10.0 + i as f32 * 6.0, y: pa.y + 12.0, target: None, reward: 50.0 }));
    }
    let script = |t: u32| -> (Vec<(u8, Command)>, Vec<u8>) {
        match t {
            10 => (vec![(0, Command::Pause(true)), (0, Command::Speed(4.0))], vec![]),
            // Bob upgrades Alice's castle: refused. Alice upgrades her own.
            20 => (vec![(1, Command::Upgrade { building: ca }), (0, Command::Upgrade { building: ca })], vec![]),
            30 => (flags.clone(), vec![]),
            40 => (vec![], vec![1]),
            50 => (vec![(1, Command::Upgrade { building: cb })], vec![]),
            _ => (vec![], vec![]),
        }
    };
    let mut saved = None;
    for t in 0..120 {
        let (inp, left) = script(t);
        let f = mp_frame(t, &inp, &left);
        a.run_tick(&f);
        b.run_tick(&f);
        if t == 60 {
            saved = Some(a.state().unwrap());
        }
        assert_eq!(a.state_hash(), b.state_hash(), "tick {t}");
    }
    assert!(!a.clock.paused());
    assert_eq!(a.clock.speed, 1.0);
    assert_ne!(a.ents[&ca].upgrade, up_a, "Alice's own upgrade");
    assert_eq!(a.flags_of(kb), 3, "Bob's flags stop at the limit");
    assert_eq!(a.ents[&cb].upgrade, up_b, "Bob left before his upgrade");
    assert_eq!(a.mp.as_ref().unwrap().gone, [1u8].into_iter().collect());
    // A multiplayer world saved and loaded is the same world.
    let st = saved.unwrap();
    let mut c = World::restore(a.vfs.clone(), 0.0, &st).unwrap();
    c.set_local_slot(Some(0));
    let mut d = mp_01(0).unwrap();
    for t in 0..=60 {
        let (inp, left) = script(t);
        d.run_tick(&mp_frame(t, &inp, &left));
    }
    assert_eq!(c.state_hash(), d.state_hash());
    for t in 61..120 {
        let (inp, left) = script(t);
        let f = mp_frame(t, &inp, &left);
        c.run_tick(&f);
        d.run_tick(&f);
    }
    assert_eq!(c.state_hash(), a.state_hash());
    assert_eq!(c.mp, a.mp);
}

/// A finished building `raw` of kingdom `k` near `p`, without the shop's
/// prerequisites (the castle "sells" it).
fn raise(w: &mut World, raw: &str, p: V2, k: usize) -> Id {
    let castle = w.ents.values().find(|e| e.has_class("castle") && e.kingdom == Some(k)).map(|e| e.id).expect("castle");
    let at = free_spot(w, raw, p).expect("room");
    let req = m2_game::buildings::spawn::BuildingSpawn {
        raw,
        owner: castle,
        relation: Some(m2_game::buildings::spawn::data::Relation::Same),
        pos: [at.x, at.y, w.ground(at)],
        dir: [1.0, 0.0, 0.0],
    };
    let id = m2_game::buildings::spawn::SpawnWorld::spawn_building(&mut spawn::SpawnAdapter { w }, &req).expect("spawned");
    w.place_approach(id);
    let e = w.ents.get_mut(&id).unwrap();
    e.in_build = false;
    e.hp = e.max_hp;
    id
}

/// CollectLootTask: a hero sees a chest, walks to it, opens it (the chest
/// leaves the loot list, `collect_loot` is voiced), picks it up a second
/// later (gold or an item from the randomizer), and the chest fades out
/// 7.5 s after opening. Save and load mid-way continue identically.
#[test]
fn install_hero_opens_a_chest() {
    let Some(mut w) = single_01(24) else { return };
    w.quant(TICK_MS);
    let k = w.player.unwrap();
    quiet(&mut w);
    let guild = w.ents.values().find(|e| e.def.name == "guild_warrior" && e.kingdom == Some(k)).map(|e| e.id).expect("a guild");
    let c = w.ents[&guild].pos;
    let hero = w.spawn_unit_at("hero_warrior", near_spot(&w, c, 12.0), Some(k), Some(guild)).expect("a warrior");
    let hp = w.ents[&hero].pos;
    let chest = w.spawn_loot("chest", near_spot(&w, V2::new(hp.x + 7.0, hp.y), 3.0)).expect("a chest");
    assert!(w.ents[&chest].def.loot_pickup);
    assert_eq!(w.loot_candidates(hero), vec![chest]);
    let offer = ability::best_offer(&w, hero, m2_game::behaviour::ids::TaskKind::CollectLoot).flatten();
    assert_eq!(offer.map(|o| o.1), Some(chest), "CollectLoot offers the chest");
    let items0 = w.ents[&hero].fighter.items.len();
    let g0 = w.ents[&hero].gold;
    let mut asked = false;
    let mut fx = None;
    // What the hero holds right after the pick-up: an elixir from the
    // chest can be drunk (and leave the list) before the chest vanishes.
    let mut picked = None;
    let mut saved = None;
    for i in 0..(40_000 / TICK_MS) {
        w.quant(TICK_MS);
        asked |= w.events.iter().any(|e| *e == Event::Ask { unit: hero, event: "collect_loot" });
        if let Some(Event::LootFx { name, .. }) = w.events.iter().find(|e| matches!(e, Event::LootFx { .. })) {
            fx = Some(*name);
            picked.get_or_insert_with(|| (w.ents[&hero].gold, w.ents[&hero].fighter.items.clone()));
        }
        w.events.clear();
        if saved.is_none() && w.heroes.loot.get(&chest).is_some_and(|l| l.opened) {
            saved = Some((i, w.state().expect("save")));
        }
        if !w.ents.contains_key(&chest) {
            break;
        }
    }
    let (_, bytes) = saved.expect("the chest was opened");
    assert!(asked, "the hero voices the loot");
    assert!(!w.ents.contains_key(&chest), "the opened chest vanished");
    let (gold1, items1) = picked.expect("the pick-up fx");
    let got = gold1 - g0;
    assert!(got > 0.0 && got <= 100.0 || items1.len() > items0 || items1 != w.ents[&hero].def.items, "nothing picked up: {got} gold");
    // 0x414dc0's fx at the chest: coins for gold, the bag for an item.
    assert_eq!(fx, Some(if got > 0.0 { heroes::CHEST_GOLD_FX } else { heroes::CHEST_ITEMS_FX }));
    // The saved world opens and picks up the same way.
    let mut b = World::restore(w.vfs.clone(), 0.0, &bytes).expect("load");
    assert!(b.heroes.loot[&chest].opened);
    for _ in 0..(12_000 / TICK_MS) {
        b.quant(TICK_MS);
    }
    assert!(!b.ents.contains_key(&chest));
    assert_eq!(b.ents[&hero].gold, w.ents[&hero].gold);
}

/// The randomizer (0x414dc0): one draw picks the share; gold is
/// `draw % 100 + 1`. Over many chests every outcome is in range and the
/// same seed gives the same sequence.
#[test]
fn install_chest_randomizer() {
    let Some(mut w) = single_01(3) else { return };
    w.quant(TICK_MS);
    let k = w.player.unwrap();
    quiet(&mut w);
    let guild = w.ents.values().find(|e| e.def.name == "guild_warrior" && e.kingdom == Some(k)).map(|e| e.id).expect("a guild");
    let hero = w.spawn_unit_at("hero_warrior", near_spot(&w, w.ents[&guild].pos, 12.0), Some(k), Some(guild)).expect("a warrior");
    let mut golds = Vec::new();
    for _ in 0..200 {
        let g = w.pick_up(hero, 0);
        assert!((0.0..=100.0).contains(&g));
        golds.push(g);
    }
    // Most chests give gold (no weapons, elixirs or artefacts in the port,
    // potions only while the hero wants them).
    assert!(golds.iter().filter(|&&g| g > 0.0).count() > 100, "{golds:?}");
}

/// Dead heroes go to their kingdom's graveyard list when the corpse would
/// vanish; the graveyard button raises the cheapest one at the graveyard's
/// door with 80 % health for the resurrection price.
#[test]
fn install_dead_hero_is_resurrected() {
    let Some(mut w) = single_01(5) else { return };
    w.quant(TICK_MS);
    let k = w.player.unwrap();
    quiet(&mut w);
    let guild = w.ents.values().find(|e| e.def.name == "guild_warrior" && e.kingdom == Some(k)).map(|e| e.id).expect("a guild");
    let c = w.ents[&guild].pos;
    let gy = raise(&mut w, "graveyard", c, k);
    assert!(w.ents[&gy].def.grave);
    let hero = w.spawn_unit_at("hero_warrior", near_spot(&w, c, 12.0), Some(k), Some(guild)).expect("a warrior");
    // UnitDeath's phases with a grave (death clip, putrefaction, grave
    // alive / putrefaction / resurrection): about 30 s.
    let corpse = w.ents[&hero].def.corpse_ms;
    assert!((25_000..35_000).contains(&corpse), "hero corpse {corpse} ms");
    w.kill(hero, None);
    for _ in 0..((corpse + 1000) as u32 / TICK_MS) {
        w.quant(TICK_MS);
    }
    assert!(!w.ents.contains_key(&hero), "the corpse left the map");
    assert_eq!(w.dead_heroes(k).iter().map(|e| e.id).collect::<Vec<_>>(), vec![hero]);
    let (id, price) = w.cheapest_dead(k).expect("a dead hero");
    assert_eq!(id, hero);
    let hire = w.hire_price("hero_warrior").expect("warriors are hired");
    assert_eq!(price, hire, "a level-1 hero costs its hire price");
    // Save with the hero in the graveyard.
    let bytes = w.state().unwrap();
    let b = World::restore(w.vfs.clone(), 0.0, &bytes).unwrap();
    assert_eq!(b.state_hash(), w.state_hash());
    assert_eq!(b.dead_heroes(k).len(), 1);
    let _ = w.kingdoms.list[k].add(Treasure::Money, 10_000.0);
    let gold = w.treasury(Some(k));
    // The graveyard window's first row (sorted by price) and its button.
    let cmds: Vec<Command> = w.cheapest_dead(k).into_iter().map(|(h, _)| Command::Resurrect { graveyard: gy, hero: h, kingdom: k as u8 }).collect();
    assert_eq!(cmds, vec![Command::Resurrect { graveyard: gy, hero, kingdom: k as u8 }]);
    w.command(&cmds[0]);
    let e = &w.ents[&hero];
    assert!(e.alive && (e.hp - e.max_hp * 0.8).abs() < 1e-3, "raised with 80 %: {} of {}", e.hp, e.max_hp);
    assert_eq!(w.treasury(Some(k)), gold - price);
    assert!(w.dead_heroes(k).is_empty());
    for _ in 0..(5_000 / TICK_MS) {
        w.quant(TICK_MS);
    }
    assert!(w.ents[&hero].alive, "the raised hero lives on");
}

/// Parties: the tavern casts, heroes outside a party come (CastingTask),
/// the player fills the slots at random and approves for 500 gold; the
/// lowest rank leads, the others protect it; a dead member leaves its
/// slot; a party emptied is gone. Same seed, same party; save and load.
#[test]
fn install_tavern_party() {
    let run = |seed: u32| -> Option<(World, Id, Vec<Id>)> {
        let mut w = single_01(seed)?;
        w.quant(TICK_MS);
        let k = w.player.unwrap();
        quiet(&mut w);
        let guild = w.ents.values().find(|e| e.def.name == "guild_warrior" && e.kingdom == Some(k)).map(|e| e.id).expect("a guild");
        let c = w.ents[&guild].pos;
        let tavern = raise(&mut w, "tavern", c, k);
        assert!(w.ents[&tavern].def.parts_builder);
        let heroes: Vec<Id> = (0..3).map(|i| w.spawn_unit_at("hero_warrior", near_spot(&w, c, 10.0 + i as f32 * 2.0), Some(k), Some(guild)).expect("a warrior")).collect();
        let _ = w.kingdoms.list[k].add(Treasure::Money, 5_000.0);
        assert!(w.can_gather(tavern));
        w.command(&Command::GatherParty { tavern });
        assert!(!w.can_gather(tavern), "one casting per kingdom");
        for h in &heroes {
            assert_eq!(w.casting_candidates(*h), vec![tavern]);
        }
        // The heroes come to the tavern.
        for _ in 0..(60_000 / TICK_MS) {
            w.quant(TICK_MS);
            if w.party_candidates(tavern).len() == heroes.len() {
                break;
            }
        }
        // CastingTask's ProtectEntity ring points: [0.5, 0.95) of 0.9 r from
        // the tavern's position (0x5177d0), inside the gather radius.
        let tp = w.ents[&tavern].pos;
        let inner = 0.9 * w.heroes.c.present_prize;
        for h in &heroes {
            let t = w.ents[h].unit.as_ref().unwrap().task.as_ref().unwrap();
            let ai::Body::Casting { pe, walk, .. } = &t.body else { panic!("{:?}", t.body) };
            assert!(pe.ring.is_some() && pe.offset.is_none(), "the tavern is circled, not followed");
            if let Some(wk) = walk {
                let d = nav::dist(tp, V2::new(wk.params.point.0, wk.params.point.1));
                assert!(d >= 0.5 * inner - 0.01 && d < 0.95 * inner && d < w.heroes.c.party_radius, "{d}");
            }
        }
        Some((w, tavern, heroes))
    };
    let Some((mut w, tavern, heroes)) = run(9) else { return };
    let k = w.player.unwrap();
    let registered = w.builder(tavern).unwrap().heroes.iter().flatten().count();
    assert_eq!(registered, heroes.len(), "the heroes registered with the casting");
    assert_eq!(w.party_candidates(tavern).len(), heroes.len(), "the heroes came within the gather radius");
    let gold = w.treasury(Some(k));
    // The party window's Rnd and Ok.
    for c in [Command::RandomFillParty { tavern }, Command::ApproveParty { tavern, ok: true }] {
        w.command(&c);
    }
    assert_eq!(w.treasury(Some(k)), gold - 500.0, "the party cost m2PartyGatherCost");
    assert_eq!(w.heroes.parties.len(), 1);
    let p = w.heroes.parties[0].clone();
    assert_eq!(p.id, 1);
    assert_eq!(p.members().count(), 3);
    let leader = p.leader().unwrap();
    assert_eq!(p.slots[0].hero, Some(leader));
    for s in &p.slots[..3] {
        let b = w.ents[&s.hero.unwrap()].unit.as_ref().unwrap().behaviour.as_ref().unwrap();
        assert_eq!(b.party_id(), 1);
        assert!(b.disabled, "members lock safety mode");
    }
    assert!(!w.builder(tavern).unwrap().casting);
    // The same seed makes the same party.
    let (mut w2, t2, _) = run(9).unwrap();
    for c in [Command::RandomFillParty { tavern: t2 }, Command::ApproveParty { tavern: t2, ok: true }] {
        w2.command(&c);
    }
    assert_eq!(w2.heroes.parties[0].slots, p.slots);
    // Followers keep up with the leader.
    for _ in 0..(20_000 / TICK_MS) {
        w.quant(TICK_MS);
    }
    let lp = w.ents[&leader].pos;
    for h in p.members().filter(|&h| h != leader) {
        let d = nav::dist(w.ents[&h].pos, lp);
        assert!(d < 25.0, "follower {h} is {d} m from the leader");
    }
    let bytes = w.state().unwrap();
    let mut b = World::restore(w.vfs.clone(), 0.0, &bytes).unwrap();
    assert_eq!(b.state_hash(), w.state_hash());
    for _ in 0..(5_000 / TICK_MS) {
        w.quant(TICK_MS);
        b.quant(TICK_MS);
    }
    assert_eq!(b.state_hash(), w.state_hash());
    // The leader dies: a new leader; all die: the party is gone.
    w.kill(leader, None);
    let p = w.heroes.parties[0].clone();
    assert_eq!(p.members().count(), 2);
    assert!(p.leader().is_some_and(|l| l != leader));
    for h in heroes {
        w.kill(h, None);
    }
    assert!(w.heroes.parties.is_empty());
}

/// Lords: a hero captured under the mission name is carried in the
/// roster; on the next level the Hall of Lords summons it at its door for
/// its level price, with its level and lord id, at most 3 at a time.
#[test]
fn install_hall_of_lords() {
    let Some(mut w) = single_01(12) else { return };
    w.quant(TICK_MS);
    let k = w.player.unwrap();
    quiet(&mut w);
    let guild = w.ents.values().find(|e| e.def.name == "guild_warrior" && e.kingdom == Some(k)).map(|e| e.id).expect("a guild");
    let c = w.ents[&guild].pos;
    let hero = w.spawn_unit_at("hero_warrior", near_spot(&w, c, 12.0), Some(k), Some(guild)).expect("a warrior");
    w.ents.get_mut(&hero).unwrap().fighter.level.level = 5;
    w.rename_unit(hero, "Sir Test");
    assert_eq!(w.lord_candidates(k), vec![hero]);
    let mut roster = m2_game::lords::LordRoster::default();
    w.commit_lords(k, Some(hero), &mut roster);
    assert_eq!(roster.lords.len(), 1);
    let rec = roster.lords[0].clone();
    assert_eq!(rec.mission, "single_01");
    assert_eq!((rec.level, rec.name.as_str(), rec.gold), (5, "Sir Test", 0.0));
    // The next level.
    let Some(mut n) = single_01(13) else { return };
    n.quant(TICK_MS);
    quiet(&mut n);
    n.set_lords(roster);
    let hall = raise(&mut n, "hall_of_lords", c, k);
    let _ = n.kingdoms.list[k].add(Treasure::Money, 20_000.0);
    let offers = n.lord_offers(k);
    let hire = n.hire_price("hero_warrior").unwrap();
    assert_eq!(offers, vec![("single_01".to_owned(), hire * 3.0)], "a level-5 lord costs 3 hire prices");
    assert!(n.can_summon(hall));
    let gold = n.treasury(Some(k));
    // The lords window's first affordable row and its button.
    let cmds: Vec<Command> = n.lord_offers(k).into_iter().find(|(_, p)| *p <= gold).map(|(mission, _)| Command::SummonLord { hall, mission }).into_iter().collect();
    assert_eq!(cmds, vec![Command::SummonLord { hall, mission: "single_01".into() }]);
    n.command(&cmds[0]);
    let lord = n.ents.values().find(|e| n.lord_id(e.id) == Some("single_01")).map(|e| e.id).expect("the lord came");
    assert_eq!(n.ents[&lord].fighter.level.level, 5);
    assert_eq!(n.treasury(Some(k)), gold - hire * 3.0);
    assert!(n.lord_offers(k).is_empty(), "a present lord is not offered again");
    assert!(!n.can_summon(hall));
    let bytes = n.state().unwrap();
    let b = World::restore(n.vfs.clone(), 0.0, &bytes).unwrap();
    assert_eq!(b.lord_id(lord), Some("single_01"));
}

/// single_01's ogre against a real-game recording (`tools/oracle/record_ogre.js`
/// and `record_quests.js`, run together): `M2_OGRE_RECORDING` names the
/// `m2oracle-<pid>-ogre.jsonl`; the quests log is read from the same folder.
/// The ogre waits inside its den (GoSafetyBuildingTask, stay) until the
/// script's waypoint order, then walks its waypoints past the player's mill
/// to the mage; the "Speak with the Mage" quest starts when it arrives.
#[test]
fn install_single_01_ogre_replay() {
    let Ok(path) = std::env::var("M2_OGRE_RECORDING") else { return };
    let Some(vfs) = m2_game::install::vfs() else { return };
    let rows = |p: &str| -> Vec<serde_json::Value> { std::fs::read_to_string(p).unwrap_or_default().lines().filter_map(|l| serde_json::from_str(l).ok()).collect() };
    let ogre = rows(&path);
    let quests = rows(&path.replace("-ogre.jsonl", "-quests.jsonl"));
    let t = |r: &serde_json::Value| r["t"].as_i64().unwrap_or(0);
    // The scripted ogre is the one given the go-safety order.
    let id = ogre.iter().find(|r| r["ev"] == "order" && r["kind"] == "go_safety").map(|r| r["e"].clone()).expect("a go_safety order");
    let order = ogre.iter().find(|r| r["ev"] == "order" && r["kind"] == "waypoint").map(t).expect("a waypoint order");
    let mage = quests.iter().find(|r| r["ev"] == "quest" && r["name"] == "Speak with the Mage" && r["launched"] == 1).map(t).expect("the mage quest");
    let track: Vec<(i64, V2, bool)> = ogre
        .iter()
        .filter(|r| r["ev"] == "q" && r["e"] == id)
        .map(|r| (t(r), V2::new(r["pos"][0].as_f64().unwrap_or(0.0) as f32, r["pos"][1].as_f64().unwrap_or(0.0) as f32), r["in"][0].as_i64() == Some(1)))
        .collect();
    let den = track.iter().rev().find(|s| s.0 < order && s.2).map(|s| s.1).expect("inside the den before the order");

    let mut w = World::load(Arc::new(vfs), "map/single_missions/single_01", 0.0, 1).unwrap();
    let (mut started, mut launched, mut inside_at) = (None, None, None);
    let mut errs = Vec::new();
    let mut k = 0;
    for _ in 0..((mage + 10_000) / TICK_MS as i64) {
        w.quant(TICK_MS);
        while w.mission.close_message() {}
        for ev in std::mem::take(&mut w.events) {
            if let Event::Quest { name, state: None, .. } = ev {
                if name == "visit_mage" {
                    launched.get_or_insert(w.now());
                }
            }
        }
        let Some(o) = w.ents.values().find(|e| e.alive && e.def.name == "giant_ogre") else { continue };
        let walking = o.unit.as_ref().and_then(|u| u.task.as_ref()).is_some_and(|t| format!("{:?}", t.kind) == "WaypointBold");
        if walking && started.is_none() {
            started = Some(w.now());
        }
        if o.inside.is_some() && inside_at.is_none() {
            inside_at = Some(o.pos);
        }
        // The path between leaving the den and the mage, sample by sample.
        while k < track.len() && track[k].0 <= w.now() {
            let (rt, rp, _) = track[k];
            if rt >= order + 3_000 && rt <= mage {
                errs.push(super::nav::dist(rp, o.pos));
            }
            k += 1;
        }
    }
    let (started, launched) = (started.expect("the ogre never left"), launched.expect("visit_mage never started"));
    let worst = errs.iter().copied().fold(0.0f32, f32::max);
    let mean = errs.iter().sum::<f32>() / errs.len().max(1) as f32;
    eprintln!("den {:?} vs {:?}; leaves {started} vs order {order}; mage {launched} vs {mage}; path {} samples mean {mean:.2} m worst {worst:.2} m", inside_at, den, errs.len());
    assert!(inside_at.is_some_and(|p| super::nav::dist(p, den) < 5.0), "the ogre waits inside its den");
    assert!((started - order).abs() <= 2_000, "the ogre leaves at the waypoint order");
    assert!((launched - mage).abs() <= 2_500, "the ogre reaches the mage in time");
    assert!(errs.len() > 100 && mean < 3.0 && worst < 6.0, "the ogre's path");
}

/// Artefacts, elixirs and enchants are perk carriers (gameplay.md 7.5.7):
/// an artefact's perk is on while it is carried (Activate 0x64d380,
/// Deactivate 0x64d400), an elixir is drunk once (Use 0x64e0e0: the perk,
/// then the bottle leaves; not while its perk runs), an attack enchant on
/// the worn weapon adds its perk to harm hits (0x4a2010) and leaves with
/// the weapon. Saved and loaded intact.
#[test]
fn install_perk_items() {
    use m2_game::items::{weapon_perks, Item};
    let Some(mut w) = single_01(3) else { return };
    w.quant(TICK_MS);
    let k = w.player.unwrap();
    let castle = w.ents.values().find(|e| e.has_class("castle") && e.kingdom == Some(k)).map(|e| e.id).unwrap();
    let pos = V2::new(w.ents[&castle].pos.x + 12.0, w.ents[&castle].pos.y);
    let hero = w.spawn_unit_at("hero_warrior", pos, Some(k), None).expect("a warrior");
    let db = w.defs.perk_items.clone();
    let has = |w: &World, p: &str| w.ents[&hero].fighter.perks.list.iter().any(|a| a.name.eq_ignore_ascii_case(p));

    let art = db.item("artefact_of_protection").expect("artefact_of_protection");
    let Item::Artefact { perk, .. } = &art else { panic!("{art:?}") };
    let perk = perk.clone();
    w.give_item(hero, art);
    assert!(has(&w, &perk));
    assert!(w.remove_item_named(hero, "artefact_of_protection"));
    assert!(!has(&w, &perk));

    let (name, kind, eperk) = db.elixirs.iter().find(|e| e.1 == 1).cloned().expect("a strength elixir");
    w.give_item(hero, Item::Elixir { name: name.clone(), kind, perk: eperk.clone() });
    w.give_item(hero, Item::Elixir { name, kind, perk: eperk.clone() });
    assert!(!w.use_elixir(hero, &[0, 2]), "no elixir of those types");
    assert!(w.use_elixir(hero, &[kind]));
    assert!(has(&w, &eperk));
    assert!(!w.use_elixir(hero, &[kind]), "its perk still runs");
    assert_eq!(w.ents[&hero].fighter.items.iter().filter(|i| matches!(i, Item::Elixir { .. })).count(), 1);

    let ench = db.item("enchant_weapon_poison").expect("enchant_weapon_poison");
    w.give_item(hero, ench);
    let wp: Vec<String> = weapon_perks(&w.ents[&hero].fighter.items).into_iter().map(str::to_owned).collect();
    assert_eq!(wp, vec!["perk_enchant_weapon_poison".to_string()]);
    let stat = db.item("enchant_weapon_attack").expect("enchant_weapon_attack");
    let Item::Enchant { perk: sp, .. } = &stat else { panic!() };
    let sp = sp.clone();
    w.give_item(hero, stat);
    assert!(has(&w, &sp), "a static enchant is a carried perk");

    let saved = w.state().expect("save");
    let b = World::restore(w.vfs.clone(), 0.0, &saved).expect("load");
    assert_eq!(b.ents[&hero].fighter.items, w.ents[&hero].fighter.items);
    assert_eq!(b.state().unwrap(), saved);

    // A new weapon drops the attack enchant (0x414330 / equip), not the
    // static one.
    w.give_item(hero, Item::Weapon("hero_warrior_sword_02".into()));
    assert!(weapon_perks(&w.ents[&hero].fighter.items).is_empty());
    assert!(w.ents[&hero].fighter.items.iter().any(|i| matches!(i, Item::Enchant { name, .. } if name == "enchant_weapon_attack")));
}

/// `.splash_hit` (SplashHitProperty 0x566530): skeletons splash
/// `skeleton_splash`, ghosts nothing, others the default blood.
#[test]
fn install_hit_splash_per_def() {
    let Some(mut w) = single_01(1) else { return };
    let vfs = w.vfs.clone();
    let mut d = |n: &str| w.defs.get(&vfs, n).map(|d| d.splash.clone());
    assert_eq!(d("undead_skeleton"), Some(("skeleton_splash".into(), "chest_fx_point".into())));
    assert_eq!(d("undead_ghost").map(|s| s.0), Some(String::new()));
    assert_eq!(d("hero_warrior").map(|s| s.0), Some("blood_splash".into()));
}

/// A caravan (0x4e8d70) gets the caravans.set money for its distance to
/// the first own market, else the castle, then pays it at the door
/// (PayDuty is_die) and is gone; the castle's machine feeds the treasury.
#[test]
fn install_caravan_pays_its_distance_money() {
    let Some(mut w) = single_01(4) else { return };
    w.quant(TICK_MS);
    let k = w.player.unwrap();
    let castle = w.ents.values().find(|e| e.has_class("castle") && e.kingdom == Some(k)).map(|e| e.id).unwrap();
    let cpos = w.ents[&castle].pos;
    let at = free_spot(&mut w, "market", cpos).unwrap_or(cpos);
    let Some(c) = w.spawn_unit_at("caravan", at, Some(k), None) else { return };
    let d = {
        let p = w.ents[&c].pos;
        (((cpos.x - p.x) as f64).powi(2) + ((cpos.y - p.y) as f64).powi(2)).sqrt() as f32
    };
    let want = m2_game::behaviour::data::caravan_income(&w.heroes.c.caravans, d);
    assert!(want > 0.0, "{d}");
    let g0 = w.ents[&c].tax_gold;
    assert_eq!(w.caravan_income(c), want);
    assert_eq!(w.ents[&c].tax_gold, g0 + want);
    let before = w.treasury(Some(k));
    for _ in 0..(120_000 / TICK_MS) {
        w.quant(TICK_MS);
        if !w.ents.get(&c).is_some_and(|e| e.alive) {
            break;
        }
    }
    assert!(!w.ents.get(&c).is_some_and(|e| e.alive), "the caravan paid and left");
    assert!(w.treasury(Some(k)) >= before + g0 + want - 1e-3, "{} -> {}", before, w.treasury(Some(k)));
    // Sound events 0x11 (left, from 0x4e8d70) and 0x12 (paid, 0x428ff0).
    let sounds: Vec<bool> = w.events.iter().filter_map(|e| match e { Event::Caravan { kingdom, arrived, .. } if *kingdom == Some(k) => Some(*arrived), _ => None }).collect();
    assert_eq!(sounds, [false, true]);
}

/// Random chests (0x414dc0) now give elixirs (0x414050), artefacts
/// (0x414880) and better weapons (0x414330) besides armour and potions.
#[test]
fn install_chests_give_elixirs_artefacts_and_weapons() {
    use m2_game::items::Item;
    let Some(mut w) = single_01(5) else { return };
    w.quant(TICK_MS);
    let k = w.player.unwrap();
    let castle = w.ents.values().find(|e| e.has_class("castle") && e.kingdom == Some(k)).map(|e| e.id).unwrap();
    let pos = w.ents[&castle].pos;
    let (mut el, mut ar, mut wp) = (0, 0, 0);
    for _ in 0..60 {
        let hero = w.spawn_unit_at("hero_warrior", pos, Some(k), None).expect("a warrior");
        let items0 = w.ents[&hero].fighter.items.clone();
        w.pick_up(hero, 0);
        let items = &w.ents[&hero].fighter.items;
        el += items.iter().filter(|i| matches!(i, Item::Elixir { .. })).count();
        ar += items.iter().filter(|i| matches!(i, Item::Artefact { .. })).count();
        wp += items.iter().filter(|i| matches!(i, Item::Weapon(_)) && !items0.contains(i)).count();
        w.ents.remove(&hero);
    }
    assert!(el > 0 && ar > 0 && wp > 0, "elixirs {el}, artefacts {ar}, weapons {wp}");
}

/// The castle's jailer (0x56b3c0): a homeless hero waiting inside the
/// castle gets a guild that sells its type as home when a building is
/// finished (event 0x6ad110), and leaves.
#[test]
fn install_jailer_rehomes_heroes_in_the_castle() {
    let Some(mut w) = single_01(2) else { return };
    w.quant(TICK_MS);
    let k = w.player.unwrap();
    let castle = w.ents.values().find(|e| e.has_class("castle") && e.kingdom == Some(k)).map(|e| e.id).unwrap();
    let Some(guild) = w.ents.values().find(|e| e.kingdom == Some(k) && e.def.name == "guild_warrior" && !e.in_build).map(|e| e.id) else {
        eprintln!("no warriors guild at the start: skipping");
        return;
    };
    let pos = w.ents[&castle].pos;
    let hero = w.spawn_unit_at("hero_warrior", pos, Some(k), None).expect("a warrior");
    w.ents.get_mut(&hero).unwrap().home = None;
    w.ents.get_mut(&hero).unwrap().inside = Some(castle);
    assert_eq!(w.jailer_built(), 1);
    assert_eq!(w.ents[&hero].home, Some(guild));
    // A hero that cannot be housed stays.
    let rat = w.spawn_unit_at("hero_warrior", pos, None, None).expect("a kingdomless warrior");
    w.ents.get_mut(&rat).unwrap().inside = Some(castle);
    w.ents.get_mut(&hero).unwrap().inside = None;
    assert_eq!(w.jailer_built(), 0);
}

/// EmotionsManager: heroes (`.emotiocons`) carry one, others do not; an
/// AttackEntity start sets `attack`, its end clears it; the state survives
/// a save.
#[test]
fn install_hero_emotions() {
    let Some(mut w) = single_01(3) else { return };
    w.quant(TICK_MS);
    let k = w.player.unwrap();
    quiet(&mut w);
    let castle = w.ents.values().find(|e| e.kingdom == Some(k) && e.def.is_building()).map(|e| e.pos).unwrap();
    let hero = w.spawn_unit_at("hero_warrior", near_spot(&w, castle, 12.0), Some(k), None).unwrap();
    assert!(w.ents[&hero].def.emotions, "hero_warrior has .emotiocons");
    assert!(w.ents.values().filter(|e| e.unit.is_some() && !e.def.emotions).all(|e| e.unit.as_ref().unwrap().emotions.is_none()));
    w.set_emotion(hero, emotion::ATTACK);
    let em = w.ents[&hero].unit.as_ref().unwrap().emotions.unwrap();
    assert_eq!(em.cur, emotion::ATTACK);
    assert!(w.emoticon(hero).is_some_and(|(n, a)| n == "attack" && (0.0..=1.0).contains(&a)));
    let saved = w.state().expect("save");
    let b = World::restore(w.vfs.clone(), 0.0, &saved).expect("load");
    assert_eq!(b.ents[&hero].unit.as_ref().unwrap().emotions, Some(em));
    w.kill(hero, None);
    assert_eq!(w.ents[&hero].unit.as_ref().unwrap().emotions.unwrap().cur, None, "death clears it");
}

/// The AoE gather (0x4a3440): enemy units strictly inside the radius
/// around the target, the caster's own units only for ally groups.
#[test]
fn install_aoe_gathers_by_group_and_radius() {
    let Some(mut w) = single_01(4) else { return };
    w.quant(TICK_MS);
    let k = w.player.unwrap();
    quiet(&mut w);
    let Some(enemy) = (0..w.war.len()).find(|&o| ai::at_war(&w, Some(k), Some(o))) else { panic!("no kingdom at war") };
    let p = V2::new(0.0, 0.0);
    let base = w.ents.values().find(|e| e.kingdom == Some(k) && e.def.is_building()).map(|e| e.pos).unwrap();
    let c = near_spot(&w, V2::new(base.x + p.x, base.y + 30.0), 3.0);
    let hero = w.spawn_unit_at("hero_warrior", near_spot(&w, c, 6.0), Some(k), None).unwrap();
    let foes: Vec<Id> = (0..3).filter_map(|i| w.spawn_unit_at("hero_warrior", V2::new(c.x + i as f32 * 3.0, c.y), Some(enemy), None)).collect();
    if foes.len() < 3 || !ai::at_war(&w, Some(k), Some(enemy)) {
        return;
    }
    let mut act = w.ents[&hero].def.actions[0].clone();
    act.targets = vec!["enemy_unit".into()];
    act.location_self = false;
    let t = foes[0];
    let r = nav::dist(w.ents[&foes[1]].pos, w.ents[&t].pos) + 0.01;
    act.aoe_radius = r;
    let got = w.aoe_targets(hero, t, &act);
    assert!(got.contains(&foes[0]) && got.contains(&foes[1]) && !got.contains(&hero));
    let far = nav::dist(w.ents[&foes[2]].pos, w.ents[&t].pos);
    assert_eq!(got.contains(&foes[2]), far < r);
    act.targets = vec!["ally_unit".into()];
    act.aoe_radius = 100.0;
    let got = w.aoe_targets(hero, t, &act);
    assert!(got.contains(&hero) && !foes.iter().any(|f| got.contains(f)));
}

/// Knockback (0x4a9060 -> 0x70a9c0 ... 0x70b100): the thrown unit rises
/// 1 m, flies away from the user and lands; the hit applies at the landing.
/// A bearman (perk_imunity2specials) is not thrown.
#[test]
fn install_knockback_throws_and_lands() {
    let Some(mut w) = single_01(4) else { return };
    w.quant(TICK_MS);
    let k = w.player.unwrap();
    quiet(&mut w);
    let Some(enemy) = (0..w.war.len()).find(|&o| ai::at_war(&w, Some(k), Some(o))) else { panic!("no kingdom at war") };
    let base = w.ents.values().find(|e| e.kingdom == Some(k) && e.def.is_building()).map(|e| e.pos).unwrap();
    let c = near_spot(&w, V2::new(base.x, base.y + 30.0), 3.0);
    let hero = w.spawn_unit_at("hero_warrior", c, Some(k), None).unwrap();
    let Some(foe) = w.spawn_unit_at("hero_warrior", near_spot(&w, V2::new(c.x + 2.0, c.y), 2.0), Some(enemy), None) else { panic!("no foe") };
    assert!(w.ents[&foe].def.knockback);
    let (p0, z0, hp0) = (w.ents[&foe].pos, w.ents[&foe].z, w.ents[&foe].hp);
    let d0 = nav::dist(p0, w.ents[&hero].pos);
    let c0 = w.rng.counter;
    assert!(w.knockback(hero, foe, 0, 1.0));
    assert_eq!(w.rng.counter, c0 + 1, "one synced draw for the force");
    assert!((w.ents[&foe].z - z0 - 1.0).abs() < 1e-4);
    assert!(!w.knockback(hero, foe, 0, 1.0), "not thrown twice");
    let mut q = 0;
    while w.ents[&foe].unit.as_ref().unwrap().flight.is_some() {
        w.quant(TICK_MS);
        q += 1;
        assert!(q < 200, "lands");
    }
    let e = &w.ents[&foe];
    assert!(nav::dist(e.pos, w.ents[&hero].pos) > d0, "thrown away from the user");
    assert!((e.z - w.ground(e.pos).max(w.water - 0.6)).abs() < 1e-3);
    assert!(e.hp < hp0 || !e.alive, "the deferred hit landed");
    eprintln!("landed after {q} quants, {:.2} m away", nav::dist(e.pos, p0));
    if let Some(bear) = w.spawn_unit_at("beast_bearman", near_spot(&w, V2::new(c.x - 3.0, c.y), 2.0), Some(enemy), None) {
        assert!(w.immune(bear, "Imunity2Knockback") && w.immune(bear, "Imunity2Specials"));
        assert!(!w.knockback(hero, bear, 0, 1.0));
    }
}

/// Building force points (0x52bf90 → 0x5488b0, 0x52c020): two attackers
/// of one building take different points (the fewest holders first, then
/// the nearest); a missile at the held point draws nothing from the synced
/// randomizer; once the building's level differs from the held one, each
/// missile draws once over the points of the new level.
#[test]
fn install_attackers_take_building_force_points() {
    let Some(mut w) = single_01(3) else { return };
    w.quant(TICK_MS);
    let Some(b) = w.ents.values().filter(|e| e.kind == Kind::Building && e.alive).find(|e| e.def.attack_points.iter().filter(|p| p.0 as i64 == e.upgrade.unwrap_or(0)).count() >= 2).map(|e| e.id) else {
        panic!("no building with two force points")
    };
    let p = w.ents[&b].pos;
    let r = w.ents[&b].def.radius + 3.0;
    let a1 = w.spawn_unit_at("hero_warrior", V2::new(p.x + r, p.y), w.player, None).expect("spawn");
    let a2 = w.spawn_unit_at("hero_warrior", V2::new(p.x + r, p.y + 0.5), w.player, None).expect("spawn");
    w.take_force_point(a1, b);
    w.take_force_point(a2, b);
    let f1 = w.ents[&a1].fighter.force_point.expect("a point");
    let f2 = w.ents[&a2].fighter.force_point.expect("a point");
    assert_eq!((f1.building, f2.building), (b, b));
    assert_ne!(f1.slot, f2.slot, "the second attacker takes a free point");
    let n = w.rng.counter;
    let aim = w.missile_aim(a1, b);
    assert_eq!(w.rng.counter, n, "a held point draws nothing");
    assert!((aim[0] - p.x).abs() > 1e-3 || (aim[1] - p.y).abs() > 1e-3);
    w.ents.get_mut(&a1).unwrap().fighter.force_point = Some(super::fight::ForcePoint { level: f1.level + 1, ..f1 });
    w.missile_aim(a1, b);
    assert_eq!(w.rng.counter, n + 1, "a stale level draws once");
    assert_eq!(w.ents[&a1].fighter.force_point.unwrap().slot, f1.slot, "the held slot stays");
    // The approach (0x52c5b0 → 0x52c020(0)) takes a new point for the
    // current level without a draw and walks to it.
    let n = w.rng.counter;
    let (pt, r) = w.approach_point(a1, b, m2_game::combat::Alignment::Harm).expect("an approach point");
    assert_eq!(w.rng.counter, n, "the approach draws nothing");
    let fp = w.ents[&a1].fighter.force_point.unwrap();
    assert_eq!(fp.level, w.ents[&b].upgrade.unwrap_or(0));
    let aim = w.missile_aim(a1, b);
    assert!((aim[0] - pt.x).abs() < 1e-4 && (aim[1] - pt.y).abs() < 1e-4, "the missile aims at the approach point");
    assert!(r > 0.0);
}

/// A unit's missiles start at its `p_missile` bone (0x4a3030 / 0x4a3280):
/// the hunter's, bind pose, times its def scale 1.3.
#[test]
fn install_hunter_missile_point() {
    let Some(mut w) = single_01(3) else { return };
    let p = w.ents.values().find(|e| e.kind == Kind::Building).map(|e| e.pos).unwrap();
    let h = w.spawn_unit_at("hero_hunter", near_spot(&w, p, 12.0), w.player, None).expect("spawn");
    let b = w.ents[&h].def.missile_point.expect("hero_hunter has p_missile");
    let want = [-0.031 * 1.3, 0.725 * 1.3, 1.031 * 1.3];
    assert!(b.iter().zip(want).all(|(a, b)| (a - b).abs() < 0.01), "{b:?}");
}

/// Missiles aim at the target's `chest_fx_point` (0x52b9d0); a tower's
/// start is its best-aligned `p_missile` bone of its level (0x4a2330,
/// 0x4a3e20).
#[test]
fn install_chest_aim_and_tower_start() {
    let Some(mut w) = single_01(3) else { return };
    let p = w.ents.values().find(|e| e.kind == Kind::Building).map(|e| e.pos).unwrap();
    let h = w.spawn_unit_at("hero_warrior", near_spot(&w, p, 12.0), w.player, None).expect("spawn");
    let c = w.ents[&h].def.chest_point.expect("hero_warrior has chest_fx_point");
    assert!((c[2] - 1.38 * 1.2).abs() < 0.02, "{c:?}");
    let aim = w.missile_aim(h, h);
    assert!((aim[2] - (w.ents[&h].z + c[2])).abs() < 1e-4);
    let tower = w.defs.get(&w.vfs, "tower_guard").expect("tower_guard def");
    let l0 = tower.missile_points.iter().filter(|p| p.0 == 0).count();
    assert_eq!(l0, 8, "tower_guard has 8 level-0 missile bones");
}

/// A monster summoner (HeroMonster: BuffEntity first, 0x4e59f0): the
/// greater werewolf's self-target `greater_werewolf_summon` (buff,
/// `Summon {summon_wolf; cap 4}`) makes it its own BuffEntity target and
/// calls wolves, never more than the cap (0x4a1cc0).
#[test]
fn install_greater_werewolf_summons_wolves() {
    let Some(mut w) = single_01(3) else { return };
    w.quant(TICK_MS);
    let p = w.ents.values().find(|e| e.kind == Kind::Building).map(|e| e.pos).unwrap();
    let Some(ww) = w.spawn_unit_at("beast_greater_werewolf", near_spot(&w, V2::new(p.x + 60.0, p.y + 60.0), 3.0), None, None) else { panic!("spawn") };
    assert!(w.ents[&ww].def.actions.iter().any(|a| a.name == "greater_werewolf_summon"));
    assert_eq!(super::ability::buff_target(&w, ww), Some(ww), "itself, the only fellow with a usable buff");
    let i = w.ents[&ww].def.actions.iter().position(|a| a.name == "greater_werewolf_summon").unwrap();
    let cd = (w.ents[&ww].def.actions[i].cool_down as f64 * 1000.0) as i64;
    let mut most = 0;
    let mut stamped = 0;
    for _ in 0..(90_000 / TICK_MS) {
        w.quant(TICK_MS);
        let n = w.ents.get(&ww).map_or(0, |e| e.fighter.pets.iter().filter(|p| w.ents.get(p).is_some_and(|e| e.alive)).count());
        if n > most {
            // The cooldown runs from the summon (Execute 0x4a3820 stamps
            // +0x2c at its end) [O]; [R] run 24064: stamp = summon + 30000.
            let left = w.ents[&ww].fighter.ready[i] - w.now();
            assert!((cd - 2 * TICK_MS as i64..=cd).contains(&left), "cooldown {left} ms left at the summon, want {cd}");
            stamped += 1;
        }
        most = most.max(n);
    }
    assert!(most >= 1 && stamped >= 1, "no wolf summoned");
    assert!(most <= 4, "the cap is 4");
}

/// A building put down in play flattens the land under its `build_area`
/// to its own height (0x54e8b0) and the path network's terrain regions
/// there follow the new land; a save keeps the changed samples.
#[test]
fn install_a_new_building_flattens_its_ground() {
    let Some(mut w) = single_01(5) else { return };
    let k = w.player.unwrap();
    let c = w.ents.values().find(|e| e.has_class("castle") && e.kingdom == Some(k)).map(|e| e.pos).unwrap();
    let before = w.nav.obstacles;
    let id = raise(&mut w, "market", V2::new(c.x + 30.0, c.y), k);
    let e = &w.ents[&id];
    let [cx, cy, _, _] = e.def.build_area.expect("a build area");
    let mid = V2::new(e.pos.x + e.fwd.x * cx - e.fwd.y * cy, e.pos.y + e.fwd.y * cx + e.fwd.x * cy);
    assert!(!w.land.is_empty(), "samples changed");
    assert!((w.ground(mid) - e.z).abs() < 0.02, "ground {} under a building at {}", w.ground(mid), e.z);
    assert!(w.nav.edited && w.nav.obstacles != 0, "{before} -> {}", w.nav.obstacles);
    let bytes = w.state().unwrap();
    let mut r = single_01(5).unwrap();
    r.apply_state(&bytes).unwrap();
    assert_eq!(r.land, w.land);
    assert_eq!(r.ground(mid), w.ground(mid));
    assert_eq!(r.terrain.cells, w.terrain.cells);
}

/// The flattening edits the land mesh and the source heightmap (0x54e8b0
/// -> 0x54e440, build::LandMesh), beyond the samples the field takes: a
/// save keeps both (STATE_VERSION 34), so a building put down beside one
/// placed before the save flattens the same after a restore as without.
#[test]
fn install_flattening_beside_a_building_after_a_restore_is_exact() {
    let Some(mut w) = single_01(5) else { return };
    assert!(w.land_mesh.is_some(), "single_01 has a land mesh");
    let k = w.player.unwrap();
    let c = w.ents.values().find(|e| e.has_class("castle") && e.kingdom == Some(k)).map(|e| e.pos).unwrap();
    let first = raise(&mut w, "market", V2::new(c.x + 30.0, c.y), k);
    assert!(!w.land_mesh_z.is_empty() && !w.land_src.is_empty(), "the mesh and the source heightmap changed");
    let bytes = w.state().unwrap();
    let mut r = single_01(5).unwrap();
    r.apply_state(&bytes).unwrap();
    assert_eq!(r.land_mesh.as_ref().unwrap().pos, w.land_mesh.as_ref().unwrap().pos);
    assert_eq!(r.heightmap.cells, w.heightmap.cells);
    let p = w.ents[&first].pos;
    let at = V2::new(p.x + 12.0, p.y + 4.0);
    let a = raise(&mut w, "market", at, k);
    let b = raise(&mut r, "market", at, k);
    assert_eq!(a, b);
    assert_eq!(w.ents[&a].pos, r.ents[&b].pos);
    assert_eq!(r.land_mesh.as_ref().unwrap().pos, w.land_mesh.as_ref().unwrap().pos);
    assert_eq!(r.heightmap.cells, w.heightmap.cells);
    assert_eq!(r.terrain.cells, w.terrain.cells);
    assert_eq!(r.land, w.land);
    assert_eq!(r.land_src, w.land_src);
    assert_eq!(r.land_mesh_z, w.land_mesh_z);
}

/// 11_tutorial: the river's one ford is closed by a rock fall (the entities
/// tagged `zaval`, "rubble"); the cast_spell quest's victory reaction
/// deletes them (`Delete entity {type tag} {Tag zaval}`, then css
/// `11_zaval_razobran`), and only then does a path lead from the castle to
/// the wolf lair across the shallow water (MAP0 `shallow_water`, cost 1.5).
#[test]
fn install_tutorial_lair_is_reached_once_the_rubble_is_cleared() {
    let Some(vfs) = m2_game::install::vfs() else { return };
    let mut w = World::load(Arc::new(vfs), "map/campaign_01/11_tutorial", 0.0, 1).unwrap();
    let castle = w.ents.values().find(|e| e.alive && e.has_class("castle") && e.kingdom == w.player).unwrap();
    let from = castle.approach.unwrap_or(castle.pos);
    let lair = w.ents.values().find(|e| e.def.name == "logovo_wolf").unwrap().pos;
    let goal = V2::new(lair.x + 8.0, lair.y);
    let reach = |w: &World| w.nav.path(from, goal, 0.8).and_then(|p| p.last().copied()).is_some_and(|e| nav::dist(e, goal) < 1.0);
    assert!(!reach(&w), "the ford is open before the rubble goes");
    let rubble: Vec<Id> = w.ents.values().filter(|e| e.alive && super::script::has_tag(e, "zaval")).map(|e| e.id).collect();
    assert_eq!(rubble.len(), 13);
    for id in rubble {
        w.kill(id, None);
    }
    let mut rng = Lcg::new(1);
    w.nav.apply(&mut rng);
    assert!(reach(&w), "no path to the lair after the rubble is cleared");
}

/// The level-load synced draws of single_03 against the game's 95,847
/// [R av2-9676] (missions.md §8.2): polyhedron random points 15,900
/// (traceable 0x1000b768, ±800 with the seed in the port), grass clearing
/// 14,066, sprite phases 15 + 205 + 215, script `rand` 2, FX delays 94, the
/// networks' BSP 64,696 (scene 0x100ffb64; 64,640 over the seven builds,
/// all zones in at the build [R av2-33868]), first-quant creatures 8 and
/// Periodic starts 6, and the camera-driven timers' 636 the port does not
/// make. The port's BSP is about 3.4k short (61.0k) [I].
#[test]
fn install_load_draws_single_03() {
    let Some(vfs) = m2_game::install::vfs() else { return };
    let w = World::load(std::sync::Arc::new(vfs), "map/single_missions/single_03", 0.0, 1).unwrap();
    eprintln!("load draws {}", w.rng.counter);
    assert!((91_000..=99_000).contains(&w.rng.counter), "{}", w.rng.counter);
}

/// The single_03 entities behind the load draws that need no geometry
/// [R av2-9676]: sprite resources 15 (render 0x10012e64), sprite view
/// instances 205 (0x10012953) and with the fx starts 215 (0x10013502),
/// creatures_anim 8 (0x52de71), `start_2_rnd_anim_frame` scripts 2 (scene
/// 0x1008d99c).
#[test]
fn install_load_draw_sources_single_03() {
    let Some(vfs) = m2_game::install::vfs() else { return };
    let dir = "map/single_missions/single_03";
    let mut defs = super::defs::Defs::new(&vfs);
    let mut seen = std::collections::HashSet::new();
    let (mut loads, mut views, mut fx, mut creatures, mut scripts) = (0, 0, 0, 0, 0);
    for f in [format!("{dir}/map"), super::mission_file(&vfs, dir)] {
        let doc = m2_sdl::parse(&vfs.read(&f).unwrap()).unwrap();
        for e in m2_world::Instances::parse(&doc).entities {
            let d = defs.load_draws(&vfs, &e.def);
            if seen.insert(e.def.to_ascii_lowercase()) {
                loads += d.sprite_views;
            }
            views += d.sprite_views;
            fx += d.fx_sprites;
            creatures += d.creatures_anim as u32;
            scripts += d.script_rand as u32;
        }
    }
    assert_eq!((loads, views, views + fx, creatures, scripts), (15, 205, 215, 8, 2));
}

/// A peasant's looped `{random}` idle_default (fsm.inc: idle ×2, idle_rand01,
/// idle_rand02, blended in over pose_to_idle_default's 0.25 s): standing,
/// it draws once as the state starts and again at each clip end (0x4c8930
/// / 0x4c87b0, §5.6) [O].
#[test]
fn install_idle_loop_draws() {
    let Some(vfs) = m2_game::install::vfs() else { return };
    let vfs = std::sync::Arc::new(vfs);
    let mut w = World::load(vfs.clone(), "map/single_missions/single_01", 0.0, 1).unwrap();
    let d = w.defs.get(&vfs, "peasant_male").unwrap();
    let idle = d.idle.clone().expect("peasant idle loop");
    assert_eq!(idle.pose, 0.25);
    assert_eq!(idle.clips.iter().map(|c| c.count).collect::<Vec<_>>(), vec![2.0, 1.0, 1.0]);
    let c = w.ents[&w.player_castle().unwrap()].pos;
    let id = w.spawn_unit_at("peasant_male", m2_sim::loco::V2::new(c.x + 30.0, c.y + 30.0), None, None).unwrap();
    // Hold it still: no behaviour, nothing to walk to.
    w.ents.get_mut(&id).unwrap().unit.as_mut().unwrap().behaviour = None;
    let c0 = w.rng.counter;
    w.idle_anims(id, 0.05);
    assert_eq!(w.rng.counter, c0, "the blend starts first");
    for _ in 0..5 {
        w.idle_anims(id, 0.05);
    }
    assert_eq!(w.rng.counter, c0 + 1, "idle_default started after the 0.25 s blend");
    let st = w.ents[&id].unit.as_ref().unwrap().idle.clone().unwrap();
    let clip = &idle.clips[st.clip.unwrap() as usize];
    let ticks = ((clip.last as f64) / (clip.fps as f64 * 0.05 * clip.speed as f64)).floor() as u32 + 1;
    for _ in 0..ticks {
        w.idle_anims(id, 0.05);
    }
    assert_eq!(w.rng.counter, c0 + 2, "picked again at the clip's end");
}

/// The map entities' late-starting FXAttachments draw their delay at load
/// (0x71c000 notify 7, site 0x71c086): 94 on single_03 in the game [R
/// rng-single_03-54328, roundG-34128].
#[test]
fn install_fx_delay_draws_single_03() {
    let Some(vfs) = m2_game::install::vfs() else { return };
    let w = World::load(std::sync::Arc::new(vfs), "map/single_missions/single_03", 0.0, 1).unwrap();
    let mut by: std::collections::BTreeMap<String, usize> = Default::default();
    for e in w.ents.values() {
        if !e.def.fx_delays.is_empty() {
            *by.entry(e.def.name.clone()).or_default() += e.def.fx_delays.len();
        }
    }
    let n: usize = by.values().sum();
    eprintln!("fx delay draws {n}: {by:?}");
    assert_eq!(n, 94);
}


/// The play draws of single_03 by port source line over 221 game seconds
/// (compare missions.md §8.2: PassageCost 5,122 in the game).
#[test]
fn install_play_draws_single_03() {
    let Some(vfs) = m2_game::install::vfs() else { return };
    let vfs = std::sync::Arc::new(vfs);
    let dir = "map/single_missions/single_03";
    let water = crate::mprun::water(&vfs, dir).unwrap();
    let mut w = World::load(vfs, dir, water, 1).unwrap();
    m2_sim::num::draw_sites::enable(true);
    let c0 = w.rng.counter;
    while w.now() < 221_000 {
        if w.mission.messages_open() > 0 || !w.script.boxes.is_empty() {
            w.command(&crate::world::Command::CloseMessage);
        }
        w.quant(TICK_MS);
    }
    m2_sim::num::draw_sites::enable(false);
    let mut sites = m2_sim::num::draw_sites::take();
    sites.sort_by(|a, b| b.1.cmp(&a.1));
    let passage: u64 = sites.iter().filter(|(k, _)| k.contains("cost.rs")).map(|s| s.1).sum();
    eprintln!("play draws {} (synced {}), passage {passage}", sites.iter().map(|s| s.1).sum::<u64>(), w.rng.counter - c0);
    for (k, n) in sites.iter().take(20) {
        eprintln!("  {n:>8} {k}");
    }
    assert!(passage > 0);
}

/// Wall time of 221 game seconds of single_03 (sim speed check).
#[test]
fn install_sim_speed_single_03() {
    let Some(vfs) = m2_game::install::vfs() else { return };
    let vfs = std::sync::Arc::new(vfs);
    let dir = "map/single_missions/single_03";
    let water = crate::mprun::water(&vfs, dir).unwrap();
    let mut w = World::load(vfs, dir, water, 1).unwrap();
    let t = std::time::Instant::now();
    let mut n = 0u64;
    while w.now() < 221_000 {
        if w.mission.messages_open() > 0 || !w.script.boxes.is_empty() {
            w.command(&crate::world::Command::CloseMessage);
        }
        w.quant(TICK_MS);
        n += 1;
    }
    let s = t.elapsed().as_secs_f64();
    eprintln!("SPEED {n} quants in {s:.2} s: {:.0} quants/s", n as f64 / s);
}

/// RandomizeALL (world::randomize): 12_trade_posts' randomizable lairs move
/// 30..60 from where they stood, its super_randomizable ones get 0..5
/// copies within 200, with their tags; off, nothing changes.
#[test]
fn randomize_all_moves_and_copies() {
    let Some(vfs) = m2_game::install::vfs() else { return };
    let vfs = Arc::new(vfs);
    let dir = "map/campaign_01/12_trade_posts";
    let mut off = World::load(vfs.clone(), dir, 0.0, 1).unwrap();
    let n0 = off.ents.len();
    let before: Vec<(Id, u8, V2)> = off.rnd_flags.iter().map(|(i, f)| (*i, *f, off.ents[i].pos)).collect();
    assert!(before.iter().any(|b| b.1 & super::randomize::FLAG_MOVE != 0) && before.iter().any(|b| b.1 & super::randomize::FLAG_COPY != 0), "{before:?}");
    off.randomize_all();
    assert_eq!(off.ents.len(), n0);
    assert!(before.iter().all(|(i, _, p)| off.ents[i].pos == *p));

    let mut w = World::load(vfs, dir, 0.0, 1).unwrap();
    w.randomization = true;
    let c0 = w.rng.counter;
    w.randomize_all();
    assert!(w.rng.counter > c0);
    for (i, f, p) in &before {
        let e = &w.ents[i];
        let d = super::nav::dist(e.pos, *p);
        if f & super::randomize::FLAG_MOVE != 0 {
            // The place finder may shift the ring point by up to its table's
            // reach; it never stays put.
            assert!(d > 0.0 && e.spawned, "{i}: moved {d}");
        } else {
            assert_eq!(d, 0.0, "{i}");
        }
    }
    let copies: Vec<&Ent> = w.ents.values().filter(|e| e.spawned && !before.iter().any(|b| b.0 == e.id)).collect();
    let supers = before.iter().filter(|b| b.1 & super::randomize::FLAG_COPY != 0).count();
    assert!(copies.len() <= 5 * supers, "{} copies of {supers}", copies.len());
    assert_eq!(w.ents.len(), n0 + copies.len());
    eprintln!("randomize: {} moved, {} copies of {supers}", before.iter().filter(|b| b.1 & 1 != 0).count(), copies.len());
}

/// single_01 with the opening box closed late. mission_start waits on the
/// box, then `delay_days 1` and `delay_days 2` before the ogre's
/// Waypoint. SC_DaysDelay (0x6eb5f0) starts its own days counter when it is
/// reached (vt+0x10 = 0x7074a0: on, current 0) and the counter adds one on
/// each new-day event 0x6ad085 (0x707460), so a delay counts day
/// boundaries, not 45 s spans [O, REA Frida disassembly]. A box closed
/// before the first boundary (45 s) gives the order at day 3 (135 s), as in
/// the rendering run, whose OK went in about 38 s (exec.js `okbox` 150
/// frames of ~65 ms before its 47.7 s clock) [R]; closed at 47 s it comes
/// a day later.
#[test]
fn install_single_01_ogre_order_after_a_late_box() {
    let Some(vfs) = m2_game::install::vfs() else { return };
    let vfs = Arc::new(vfs);
    for (close_at, from, to) in [(38_000, 134_000, 137_000), (47_000, 179_000, 182_500)] {
        let mut w = World::load(vfs.clone(), "map/single_missions/single_01", 0.0, 1).unwrap();
        let mut ordered = None;
        for _ in 0..(200 * 1000 / TICK_MS) {
            w.quant(TICK_MS);
            if w.now() >= close_at {
                while w.mission.close_message() {}
            }
            let ogre = w.ents.values().find(|e| e.alive && e.tags.iter().any(|t| t.eq_ignore_ascii_case("first_ogre")));
            if ordered.is_none() && ogre.is_some_and(|o| o.unit.as_ref().and_then(|u| u.task.as_ref()).is_some_and(|t| t.kind == m2_game::behaviour::ids::TaskKind::WaypointBold)) {
                ordered = Some(w.now());
                break;
            }
        }
        eprintln!("box closed at {close_at} ms: ogre ordered at {ordered:?} ms");
        assert!(ordered.is_some_and(|t| (from..=to).contains(&t)), "box at {close_at}: order at {ordered:?}");
    }
}

/// single_01 with the mission menu's randomizer box off (the Randomization
/// term false, 0a8f750): its `randomizer` trigger spawns no null_spawner,
/// so no day-5 attackers (bearman / earth / fire); the game's single_01 runs
/// 44092 (1,766 s) and 43700 (4,795 s) show none either, while the ogre lair
/// works from the start (giant_ogre within 6 s in run 44092) [R].
#[test]
fn install_single_01_monsters_without_randomizer() {
    let Some(mut w) = single_01(5) else { return };
    for _ in 0..(1_000 / TICK_MS) {
        w.quant(TICK_MS);
    }
    assert!(!w.ents.values().any(|e| e.def.name == "null_spawner"));
    assert!(w.ents.values().any(|e| e.alive && e.def.name == "giant_ogre"), "the ogre lair spawns");
}

/// The zone randomizer (0x41c110) on 05_exp_03: only `@` zones outside the
/// `prohibited_zone` list move (temples away from the castle), the listed
/// ones stay, and the mode and the moves come back with a save (v29).
#[test]
fn randomize_zones_and_save() {
    let Some(vfs) = m2_game::install::vfs() else { return };
    let vfs = Arc::new(vfs);
    let dir = "map/campaign_exp_03/05_exp_03";
    // A generator state for which a zone moves (none moves for some).
    let (mut w, before) = (1u32..)
        .map(|seed| {
            let mut w = World::load(vfs.clone(), dir, 0.0, 1).unwrap();
            let before = w.zones.clone();
            assert!(w.rnd_prohibited.iter().any(|z| z == "2@temple") && !w.no_build_polys.is_empty(), "{:?}", w.rnd_prohibited);
            w.rng.state = w.rng.state.wrapping_add(seed - 1);
            w.randomization = true;
            w.randomize_all();
            (w, before)
        })
        .take(8)
        .find(|(w, _)| !w.rnd_zone_moves.is_empty())
        .expect("no zone moved for 8 states");
    for p in &w.rnd_prohibited {
        assert_eq!(w.zones[p].center, before[p].center, "{p} is prohibited");
    }
    assert!(!w.rnd_zone_moves.is_empty());
    for m in &w.rnd_zone_moves {
        assert!(!w.rnd_prohibited.contains(&m.id) && m.id.contains('@'));
        let c = w.zones[&m.id].center;
        assert_eq!([c.x, c.y], [m.to[0], m.to[1]]);
        if m.id.ends_with("@temple") {
            let castle = w.ents.values().find(|e| e.kingdom == w.player && e.has_class("castle")).unwrap();
            assert!(super::nav::dist(castle.pos, c) >= super::randomize::TEMPLE_TO_CASTLE - 10.0, "{}", m.id);
        }
    }
    eprintln!("zone moves: {:?}", w.rnd_zone_moves.iter().map(|m| (&m.id, m.from, m.to)).collect::<Vec<_>>());
    let bytes = w.state().unwrap();
    let r = World::restore(vfs, 0.0, &bytes).unwrap();
    assert!(r.randomization);
    assert_eq!(r.rnd_zone_moves, w.rnd_zone_moves);
    for (id, z) in &w.zones {
        assert_eq!(r.zones[id].center, z.center, "{id}");
    }
    assert_eq!(r.permits, w.permits);
}

/// RandomizeALL on 05_exp_03 from the synced generator's state the game had
/// when it started the passes (round rnd-3120: state 65312081, counter
/// 196091), against what the game did then [R record_randomizer.js].
#[test]
fn install_randomize_all_replays_05_exp_03() {
    let Some(vfs) = m2_game::install::vfs() else { return };
    let mut w = World::load(Arc::new(vfs), "map/campaign_exp_03/05_exp_03", 0.0, 1).unwrap();
    w.randomization = true;
    let before: std::collections::BTreeMap<Id, (String, [f32; 3])> = w.ents.iter().map(|(i, e)| (*i, (e.def.name.clone(), [e.pos.x, e.pos.y, e.z]))).collect();
    let flagged: Vec<(Id, u8)> = w.rnd_flags.iter().map(|(i, f)| (*i, *f)).collect();
    // Each pass starts from the game's generator at its entry (rnd-3120:
    // copies 196,091, moves 200,402, zones 236,695).
    w.rng.state = 65312081;
    w.rng.counter = 196091;
    let supers: Vec<Id> = flagged.iter().filter(|(_, f)| f & super::randomize::FLAG_COPY != 0).map(|(i, _)| *i).collect();
    w.randomize_copies(supers[0]);
    // The game's two logovo_serpent copies at its two picks (146.559,
    // -46.236) and (119.908, 40.89); the second pick starts at the game's
    // counter (198,168) only with the copy's creation draws (render 2, FX
    // 2, pieces 3; copyspawn run 18252). The second copy fells a tree whose
    // physics start draws in the game between 0x65d98a and 0x65da74 and not
    // in the port (open), so the next super's count draw differs: the game
    // made no logovo_wolf copy and the port does not run it here.
    let copies: Vec<(String, [f32; 2])> = w.ents.iter().filter(|(i, _)| !before.contains_key(i)).map(|(_, e)| (e.def.name.clone(), [e.pos.x, e.pos.y])).collect();
    assert_eq!(copies.len(), 2, "{copies:?}");
    for (c, p) in copies.iter().zip([[146.559f32, -46.236], [119.908, 40.89]]) {
        assert!(c.0 == "logovo_serpent" && (c.1[0] - p[0]).abs() < 0.01 && (c.1[1] - p[1]).abs() < 0.01, "{copies:?}");
    }
    // The moves: the 16 lairs of the game's moves, with the draws each
    // move makes after its pick (the game's counter from one pick's end to
    // the next pick) when the lair is put at the game's place. The port's
    // own picks part from the game's at the first move (the place finder
    // keeps another cell; also seen on the first copy of run 18252), open.
    let game_moves: [([f32; 2], [f32; 2], u32); 16] = [
        ([128.06, -107.13], [104.164, -101.966], 424),
        ([101.48, -10.95], [136.849, 14.449], 236),
        ([162.71, -23.11], [127.722, -37.376], 273),
        ([108.12, 24.57], [115.959, 80.554], 128),
        ([52.5, 4.35], [25.753, -62.173], 282),
        ([41.11, -35.45], [105.786, -14.105], 149),
        ([-79.68, 87.92], [-115.811, 134.688], 302),
        ([-104.8, 121.88], [-60.891, 147.441], 273),
        ([-164.24, 131.83], [-171.045, 38.477], 254),
        ([-4.91, 32.83], [16.601, 19.922], 590),
        ([170.98, 77.33], [137.717, 55.555], 576),
        ([18.75, -138.95], [48.416, -137.528], 562),
        ([49.8, -168.54], [76.453, -125.625], 422),
        // 117 of them the two felled trees' physics start (their trunk
        // cylinders' random points, between 0x65d98a and 0x65da74).
        ([156.84, 160.44], [146.354, 75.768], 352),
        ([38.33, 147.35], [97.383, 157.969], 236),
        ([-110.92, 172.67], [-148.633, 152.414], 282),
    ];
    let mut names = Vec::new();
    for (from, to, draws) in game_moves {
        let id = *before.iter().find(|(_, b)| (b.1[0] - from[0]).abs() < 0.02 && (b.1[1] - from[1]).abs() < 0.02).map(|(i, _)| i).unwrap();
        assert_ne!(w.rnd_flags.iter().find(|(i, _)| *i == id).map_or(0, |(_, f)| *f) & super::randomize::FLAG_MOVE, 0);
        names.push(w.ents[&id].def.name.clone());
        w.ents.get_mut(&id).unwrap().pos = V2::new(to[0], to[1]);
        let c = w.rng.counter;
        w.put_down_again(id);
        assert_eq!(w.rng.counter - c, draws, "{} at {to:?}", names.last().unwrap());
    }
    assert_eq!(flagged.iter().filter(|(_, f)| f & super::randomize::FLAG_MOVE != 0).count(), 16);
    // The move pass walks the lairs in the game's order: the observer
    // list's, which is load order (imps 1789, then the `.mi`'s 32790, then
    // 1806; obs-40308) [R].
    let order: Vec<[f32; 2]> = flagged.iter().filter(|(_, f)| f & super::randomize::FLAG_MOVE != 0).map(|(i, _)| [before[i].1[0], before[i].1[1]]).collect();
    for (o, (from, _, _)) in order.iter().zip(game_moves) {
        assert!((o[0] - from[0]).abs() < 0.02 && (o[1] - from[1]).abs() < 0.02, "{order:?}");
    }
    names.sort();
    let mut want = vec!["logovo_elemental_fire"];
    want.extend(["logovo_imp"; 3]);
    want.extend(["logovo_serpent"; 8]);
    want.extend(["logovo_wolf"; 4]);
    assert_eq!(names, want);
}

/// One repairing peasant adds f32(delta * m2Repair_Speed) = 2.25 on every
/// second quant (the behaviour's 0.1 s update drives the task): 22.5 health
/// a second, as the game's recording (castle 600 -> 1339 in about 36 s,
/// adds two quants apart) [R].
#[test]
fn repair_adds_22_5_health_a_second() {
    let Some(vfs) = m2_game::install::vfs() else { return };
    let mut w = World::load(Arc::new(vfs), "map/campaign_01/12_trade_posts", 0.0, 1).expect("12_trade_posts loads");
    w.quant(TICK_MS);
    let k = w.player.unwrap();
    let castle = w.ents.values().find(|e| e.has_class("castle") && e.kingdom == Some(k)).map(|e| e.id).unwrap();
    w.ents.get_mut(&castle).unwrap().hp = 500.0;
    let repairers = |w: &World| {
        w.ents
            .values()
            .filter(|e| e.unit.as_ref().and_then(|u| u.task.as_ref()).is_some_and(|t| t.target == Some(castle) && matches!(t.body, ai::Body::Repair { walk: None, .. })))
            .count()
    };
    let mut checked = 0;
    for _ in 0..30 {
        let (n0, hp0) = (repairers(&w), w.ents[&castle].hp);
        for _ in 0..20 {
            w.quant(TICK_MS);
        }
        if n0 == 1 && repairers(&w) == 1 {
            assert_eq!(w.ents[&castle].hp - hp0, 22.5);
            checked += 1;
        }
    }
    assert!(checked >= 10, "one peasant repaired for {checked} s");
}

#[test]
/// Each of the 16 lair moves of rnd-3120 (05_exp_03), started from the
/// game's generator state at its place pick and with the lairs before it
/// at the game's places, picks the game's place (the finder's tests:
/// build area boxes, prohibited zones by centre, no walkability, chests
/// not blocking) [R]. The first copy of cs-18252 too.
fn install_randomize_moves_pick_game_places() {
    let Some(vfs) = m2_game::install::vfs() else { return };
    let mut w = World::load(Arc::new(vfs), "map/campaign_exp_03/05_exp_03", 0.0, 1).unwrap();
    let flagged: Vec<(Id, u8)> = w.rnd_flags.iter().map(|(i, f)| (*i, *f)).collect();
    let supers: Vec<Id> = flagged.iter().filter(|(_, f)| f & super::randomize::FLAG_COPY != 0).map(|(i, _)| *i).collect();
    // cs-18252's first copy: game pick out (157.271, 44.934).
    let before: std::collections::BTreeSet<Id> = w.ents.keys().copied().collect();
    w.rng.state = 3557707744;
    w.rng.counter = 196294;
    w.randomize_copies(supers[0]);
    let first = w.ents.iter().filter(|(i, _)| !before.contains(i)).map(|(i, e)| (*i, e.pos)).min_by_key(|(i, _)| *i).unwrap().1;
    assert!((first.x - 157.271).abs() < 0.01 && (first.y - 44.934).abs() < 0.01, "{first:?}");
    let mut w = World::load(w.vfs.clone(), "map/campaign_exp_03/05_exp_03", 0.0, 1).unwrap();
    w.rng.state = 65312081;
    w.rng.counter = 196091;
    w.randomize_copies(supers[0]);
    let game: [(u32, [f32; 2], [f32; 2]); 16] = [
        (200402, [128.06, -107.13], [104.164, -101.966]),
        (202764, [101.48, -10.95], [136.849, 14.449]),
        (204934, [162.71, -23.11], [127.722, -37.376]),
        (207141, [108.12, 24.57], [115.959, 80.554]),
        (209207, [52.5, 4.35], [25.753, -62.173]),
        (211423, [41.11, -35.45], [105.786, -14.105]),
        (213506, [-79.68, 87.92], [-115.811, 134.688]),
        (215742, [-104.8, 121.88], [-60.891, 147.441]),
        (217949, [-164.24, 131.83], [-171.045, 38.477]),
        (220137, [-4.91, 32.83], [16.601, 19.922]),
        (222661, [170.98, 77.33], [137.717, 55.555]),
        (225171, [18.75, -138.95], [48.416, -137.528]),
        (227667, [49.8, -168.54], [76.453, -125.625]),
        (230023, [156.84, 160.44], [146.354, 75.768]),
        (232309, [38.33, 147.35], [97.383, 157.969]),
        (234479, [-110.92, 172.67], [-148.633, 152.414]),
    ];
    let mut ok = 0;
    for (c0, from, to) in game {
        let id = *w.ents.iter().find(|(_, e)| (e.pos.x - from[0]).abs() < 0.02 && (e.pos.y - from[1]).abs() < 0.02 && e.def.name.starts_with("logovo")).map(|(i, _)| i).unwrap();
        w.rng.state = 3334511848;
        w.rng.counter = 200402;
        while w.rng.counter < c0 { w.rng.next_raw(); }
        w.randomize_move(id);
        let p = w.ents[&id].pos;
        let good = (p.x - to[0]).abs() < 0.01 && (p.y - to[1]).abs() < 0.01;
        ok += good as u32;
        eprintln!("MV {} {:?} -> port ({:.3},{:.3}) game {:?} {}", w.ents[&id].def.name, from, p.x, p.y, to, if good { "OK" } else { "DIFF" });
        w.ents.get_mut(&id).unwrap().pos = V2::new(to[0], to[1]);
    }
    assert_eq!(ok, 16);
}

/// GiveMoney 0x718280 halves between a hero's two cards; a rest in its
/// guild (GoSafetyBuilding slot 5 0x514340 -> 0x4291d0) leaves the tax card
/// in the guild's tax account (the guild accepts `hero_warrior`), a taxer's
/// card goes into the castle's machine and so the treasury, and a building
/// that does not accept the card's class (the castle for a hero) takes
/// nothing.
#[test]
fn install_rest_pays_the_tax_card() {
    let Some(mut w) = single_01(3) else { return };
    w.quant(TICK_MS);
    let k = w.player.unwrap();
    let guild = w.ents.values().find(|e| e.def.name == "guild_warrior" && e.kingdom == Some(k)).map(|e| e.id).expect("a guild");
    let castle = w.ents.values().find(|e| e.has_class("castle") && e.kingdom == Some(k)).map(|e| e.id).unwrap();
    let gp = w.ents[&guild].pos;
    let hero = w.spawn_unit_at("hero_warrior", near_spot(&w, gp, 8.0), Some(k), Some(guild)).unwrap();
    let (g0, t0) = (w.ents[&hero].gold, w.ents[&hero].tax_gold);
    assert!(w.give_money(hero, 101.0));
    assert_eq!((w.ents[&hero].gold, w.ents[&hero].tax_gold), (g0 + 50.5, t0 + 50.5));
    assert_eq!(super::ai::pay_tax_card(&mut w, hero, castle), 0.0, "the castle takes no hero card");
    let b0 = w.ents[&guild].gold;
    let paid = super::ai::pay_tax_card(&mut w, hero, guild);
    assert_eq!(paid, t0 + 50.5);
    assert_eq!(w.ents[&hero].tax_gold, 0.0);
    assert_eq!(w.ents[&guild].gold, b0 + paid);
    assert_eq!(w.ents[&hero].gold, g0 + 50.5, "the personal card stays");
    let tx = w.spawn_unit_at("taxer", near_spot(&w, w.ents[&castle].pos, 8.0), Some(k), None).unwrap();
    w.ents.get_mut(&tx).unwrap().tax_gold = 40.0;
    let before = w.treasury(Some(k));
    assert_eq!(super::ai::pay_tax_card(&mut w, tx, castle), 40.0);
    assert_eq!(w.treasury(Some(k)), before + 40.0);
}

/// Both cash cards of a unit (tax + personal): what GiveMoney fills.
fn held(w: &World, id: Id) -> f32 {
    w.ents[&id].gold + w.ents[&id].tax_gold
}

/// The death prize 0x43a220: heroes at war within `m2Radius_PresentPrize`
/// share 80 % of a skeleton's purse, the corpse keeps 20 % (grave_monster);
/// a hero further away gets nothing, and with no hero near nothing is
/// taken.
#[test]
fn death_prize_shares_80_percent_among_near_heroes() {
    let Some(mut w) = single_01(9) else { return };
    w.quant(TICK_MS);
    let k = w.player.unwrap();
    let foe = enemy_kingdom(&w, k);
    quiet(&mut w);
    let c = w.ents.values().find(|e| e.has_class("castle") && e.kingdom == Some(k)).map(|e| e.pos).unwrap();
    let rat = w.spawn_unit_at("undead_skeleton", near_spot(&w, c, 30.0), Some(foe), None).unwrap();
    let pos = w.ents[&rat].pos;
    let a = w.spawn_unit_at("hero_warrior", near_spot(&w, pos, 4.0), Some(k), None).unwrap();
    let b = w.spawn_unit_at("hero_warrior", near_spot(&w, pos, 6.0), Some(k), None).unwrap();
    let far = w.spawn_unit_at("hero_warrior", near_spot(&w, V2::new(pos.x + 60.0, pos.y), 5.0), Some(k), None).unwrap();
    assert!(nav::dist(w.ents[&far].pos, pos) > w.target_set.radius_present_prize);
    let (ga, gb, gf) = (held(&w, a), held(&w, b), held(&w, far));
    w.ents.get_mut(&rat).unwrap().gold = 100.0;
    w.kill(rat, Some(a));
    assert!((w.ents[&rat].gold - 20.0).abs() < 1e-4, "corpse keeps {}", w.ents[&rat].gold);
    assert!((held(&w, a) - (ga + 40.0)).abs() < 1e-4);
    assert!((held(&w, b) - (gb + 40.0)).abs() < 1e-4);
    assert_eq!(held(&w, far), gf);
    // A rat has no grave: the heroes take the whole purse.
    let rat2 = w.spawn_unit_at("beast_rat", near_spot(&w, pos, 3.0), Some(foe), None).unwrap();
    assert!(!w.ents[&rat2].def.grave_name);
    w.ents.get_mut(&rat2).unwrap().gold = 100.0;
    let ga = held(&w, a);
    w.kill(rat2, None);
    assert_eq!(w.ents[&rat2].gold, 0.0);
    assert!(held(&w, a) > ga);
    // Nobody near: the purse stays whole.
    let lone = w.spawn_unit_at("beast_rat", near_spot(&w, V2::new(pos.x + 120.0, pos.y), 5.0), Some(foe), None).unwrap();
    assert!(quest::present_heroes(&w, lone, 1).is_empty());
    w.ents.get_mut(&lone).unwrap().gold = 100.0;
    w.kill(lone, None);
    assert_eq!(w.ents[&lone].gold, 100.0);
}

/// The lair's count (0x68bbf0) drops only units whose UnitDeath reached
/// state 7 (0x552c80): a corpse still counts until it goes, so a lair at
/// its cap does not refill as soon as its spawn dies.
#[test]
fn install_lair_counts_corpses_until_they_go() {
    use m2_game::buildings::spawn::SpawnWorld;
    let Some(mut w) = single_01(11) else { return };
    w.quant(TICK_MS);
    let k = w.player.unwrap();
    let foe = enemy_kingdom(&w, k);
    quiet(&mut w);
    let c = w.ents.values().find(|e| e.has_class("castle") && e.kingdom == Some(k)).map(|e| e.pos).unwrap();
    let bear = w.spawn_unit_at("beast_bear", near_spot(&w, c, 30.0), Some(foe), None).unwrap();
    assert_eq!(super::spawn::SpawnAdapter { w: &mut w }.death_state(bear), Some(0));
    w.kill(bear, None);
    let corpse = w.ents[&bear].def.corpse_ms;
    assert!(corpse > 0);
    assert_eq!(super::spawn::SpawnAdapter { w: &mut w }.death_state(bear), Some(2), "a corpse still counts");
    let until = w.now() + corpse + 2 * TICK_MS as i64;
    let mut seen_gone = false;
    while w.now() < until {
        w.quant(TICK_MS);
        let a = super::spawn::SpawnAdapter { w: &mut w };
        match (a.exists(bear), a.death_state(bear)) {
            (false, _) | (true, Some(7)) => seen_gone = true,
            (true, s) => assert_eq!(s, Some(2)),
        }
    }
    assert!(seen_gone, "the corpse goes after {corpse} ms");
}

/// FindPath (0x4bc0c0) from a blocked spot runs the escape search
/// (0x4bb910): a unit standing inside a building's footprint still walks
/// out, starting with a straight leg to a free point near it.
#[test]
fn install_walk_escapes_a_footprint() {
    use m2_game::tasks::movement::{bits, Mover};
    let Some(mut w) = single_01(7) else { return };
    w.quant(TICK_MS);
    let k = w.player.unwrap();
    let castle = w.ents.values().find(|e| e.has_class("castle") && e.kingdom == Some(k)).map(|e| e.id).expect("castle");
    w.kingdoms.list[k].add(Treasure::Money, 5000.0).unwrap();
    let cpos = w.ents[&castle].pos;
    let at = free_spot(&mut w, "market", cpos).expect("room for a market");
    w.run_tick(&frame(1, &[Command::Build { seller: castle, raw: "market".into(), x: at.x, y: at.y, fx: 1.0, fy: 0.0 }]));
    w.quant(TICK_MS);
    let m = w.owned(k, "market").next().expect("the market stands").id;
    let inside = w.ents[&m].pos;
    assert!(w.nav.blocked(inside));
    let u = w.spawn_unit_at("hero_warrior", near_spot(&w, cpos, 15.0), Some(k), None).unwrap();
    let dest = near_spot(&w, cpos, 25.0);
    w.ents.get_mut(&u).unwrap().pos = inside;
    let draws = w.rng.counter;
    let status = super::ai::with_mover(&mut w, u, |mv, _| {
        let h = mv.walk((dest.x, dest.y), 0.5);
        mv.status(h)
    })
    .unwrap();
    assert!(status & bits::FOUND != 0 && status & bits::NOT_FOUND == 0, "status {status:#x}");
    assert!(w.rng.counter >= draws + 2, "the escape point draws twice per try");
}

/// A hero's GoSafetyBuilding {0, 0} candidates (GoSafetyBuildingTestFunctor
/// 0x522090): own buildings whose machine takes the hero's personal card
/// and that sell rest below the hero's money; none when broke.
#[test]
fn install_hero_go_safety_needs_card_and_rest() {
    use m2_game::behaviour::ids::TaskKind;
    use m2_game::behaviour::ports::TaskParams;
    let Some(mut w) = single_01(5) else { return };
    w.quant(TICK_MS);
    let k = w.player.unwrap();
    quiet(&mut w);
    let c = w.ents.values().find(|e| e.has_class("castle") && e.kingdom == Some(k)).map(|e| e.pos).unwrap();
    let spot = free_spot(&mut w, "guild_hunter", c).expect("room for a guild");
    let g = w.spawn_building_at("guild_hunter", spot, V2::new(1.0, 0.0), Some(k)).expect("guild");
    w.ents.get_mut(&g).unwrap().in_build = false;
    assert!(w.ents[&g].def.accepts_personal.iter().any(|s| s == "hero_hunter"));
    let h = w.spawn_unit_at("hero_hunter", near_spot(&w, spot, 6.0), Some(k), None).unwrap();
    assert_eq!(w.ents[&h].def.card_classes, vec!["hero_hunter".to_string()]);
    let p = TaskParams::GoSafety { homeless: false, b5: false };
    w.ents.get_mut(&h).unwrap().gold = 1000.0;
    let got = super::ai::evaluate(&w, h, TaskKind::GoSafetyBuilding, &p).flatten();
    let b = got.expect("a building that takes the hunter's card");
    assert!(w.ents[&b].def.accepts_personal.iter().any(|s| s == "hero_hunter"), "{}", w.ents[&b].def.name);
    // A warrior's card is not taken by the hunters' guild.
    let wr = w.spawn_unit_at("hero_warrior", near_spot(&w, spot, 6.0), Some(k), None).unwrap();
    w.ents.get_mut(&wr).unwrap().gold = 1000.0;
    assert_ne!(super::ai::evaluate(&w, wr, TaskKind::GoSafetyBuilding, &p).flatten(), Some(g));
    // Price <= money (0x5221f2, equality accepted): the shipped rest
    // commodities cost 0 ("count money" 0), so a hero with no gold still
    // gets the guild.
    let price = |w: &World| {
        w.shops.by_entity("guild_hunter").unwrap().list(m2_game::economy::trading::CommodityType::Rest).iter().filter(|c| c.enabled).map(|c| c.cost.as_ref().map_or(0.0, |t| t.value[0])).fold(f32::INFINITY, f32::min)
    };
    assert_eq!(price(&w), 0.0);
    w.ents.get_mut(&h).unwrap().gold = 0.0;
    assert_eq!(super::ai::evaluate(&w, h, TaskKind::GoSafetyBuilding, &p).flatten(), Some(b), "money == price");
}

/// ProtectEntityTask from an order (0x518300): around a building the
/// protector walks to 0x5177d0 ring points ([0.5, 0.95) of the radius from
/// the target), waits 5 s after each walk, and the angle steps on; beside a
/// unit it keeps one offset point. The task's state survives a save
/// (STATE_VERSION 30).
#[test]
fn install_protect_order_circles_and_saves() {
    let Some(mut w) = single_01(4) else { return };
    let vfs = w.vfs.clone();
    w.quant(TICK_MS);
    let k = w.player.unwrap();
    quiet(&mut w);
    let t = w.ents.values().find(|e| e.def.name == "guild_warrior" && e.kingdom == Some(k)).map(|e| e.id).expect("a guild");
    let gp = w.ents[&t].pos;
    let p = w.spawn_unit_at("hero_warrior", near_spot(&w, gp, 20.0), Some(k), None).unwrap();
    assert!(orders::give(&mut w, p, orders::Order::Protect { target: t, radius: 10.0 }));
    let state = |w: &World| -> Option<(orders::ProtectState, Option<(f32, f32)>)> {
        let task = w.ents[&p].unit.as_ref()?.task.as_ref()?;
        match &task.body {
            ai::Body::Scripted(orders::Run::Protect { pe, walk, .. }) => Some((pe.clone(), walk.as_ref().map(|wk| wk.params.point))),
            _ => None,
        }
    };
    let (mut angles, mut waits, mut points) = (Vec::new(), 0, 0);
    let mut last_point = None;
    for _ in 0..(60_000 / TICK_MS) {
        w.quant(TICK_MS);
        let Some((pe, point)) = state(&w) else { continue };
        if let Some(r) = pe.ring {
            if angles.last() != Some(&r.angle) {
                angles.push(r.angle);
            }
        }
        if pe.wait_until > 0 {
            waits += 1;
        }
        if point.is_some() && point != last_point {
            let q = point.unwrap();
            let d = nav::dist(w.ents[&t].pos, V2::new(q.0, q.1));
            assert!(d >= 5.0 - 0.5 && d < 9.5 + 0.5, "ring point {d} from the target");
            points += 1;
        }
        last_point = point;
    }
    assert!(points >= 2 && angles.len() >= 3, "circles: {points} points, {} angles", angles.len());
    assert!(waits > 0, "waits after a walk");
    // Beside a unit: one offset point, followed.
    let u = w.spawn_unit_at("hero_warrior", near_spot(&w, gp, 25.0), Some(k), None).unwrap();
    let q = w.spawn_unit_at("hero_warrior", near_spot(&w, gp, 30.0), Some(k), None).unwrap();
    assert!(orders::give(&mut w, q, orders::Order::Protect { target: u, radius: 10.0 }));
    for _ in 0..(5_000 / TICK_MS) {
        w.quant(TICK_MS);
    }
    let task = w.ents[&q].unit.as_ref().unwrap().task.as_ref().unwrap();
    let ai::Body::Scripted(orders::Run::Protect { pe, .. }) = &task.body else { panic!("{:?}", task.body) };
    let off = pe.offset.expect("an offset beside a unit");
    let d = (off.0 * off.0 + off.1 * off.1).sqrt();
    assert!((5.0..9.5).contains(&d), "{d}");
    let before = state(&w).unwrap().0;
    let bytes = w.state().unwrap();
    let r = World::restore(vfs, 0.0, &bytes).unwrap();
    let task = r.ents[&p].unit.as_ref().unwrap().task.as_ref().unwrap();
    let ai::Body::Scripted(orders::Run::Protect { pe, .. }) = &task.body else { panic!("{:?}", task.body) };
    assert_eq!((pe.ring, pe.offset, pe.wait_until), (before.ring, before.offset, before.wait_until));
    assert_eq!(r.state().unwrap(), bytes, "the saved state reads back byte for byte");
}

/// Runs 7804 and caps-tp-42012 (12_trade_posts) [R]: the player kingdom's
/// duty / collect minimums are the `.mi`'s 100 / 100 until the first
/// cut-scene (12_port_place_show) starts, then the HUD tax counters'
/// default captions 25 / 10 (StartCSS's GUI hide refreshes the entity
/// card); the `great_caravan` visitport spawns walks `caravan_path` on
/// the script's pacific Waypoint order (WaypointTimidTask after 1-2 s of
/// PayDuty in the game).
#[test]
fn install_12_tradepost_cutscene_start_syncs_tax_caps() {
    let Some(vfs) = m2_game::install::vfs() else { return };
    let mut w = World::load(Arc::new(vfs), "map/campaign_01/12_trade_posts", 0.0, 1).expect("12_trade_posts loads");
    w.quant(TICK_MS);
    let k = w.player.unwrap();
    let caps = |w: &World| (w.kingdoms.list[k].min_duty_money, w.kingdoms.list[k].min_collect_money);
    for _ in 0..400 {
        if w.script.cinematic.is_some() {
            break;
        }
        assert_eq!(caps(&w), (100.0, 100.0));
        while !w.script.boxes.is_empty() {
            w.command(&Command::CloseMessage);
        }
        w.quant(TICK_MS);
    }
    eprintln!("opening cut-scene at {}", w.now());
    assert!(w.script.cinematic.is_some(), "the opening cut-scene");
    assert_eq!(caps(&w), (25.0, 10.0));
    let mut t = 0;
    while w.script.cinematic.is_some() && t < 400 {
        w.quant(TICK_MS);
        t += 1;
    }
    assert!(w.script.cinematic.is_none());
    assert_eq!(caps(&w), (25.0, 10.0));
    while !w.script.boxes.is_empty() {
        w.command(&Command::CloseMessage);
        w.quant(TICK_MS);
    }
    w.spawn_unit_at("hero_warrior", V2::new(75.88, -72.61), Some(k), None).unwrap();
    let mut caravan = None;
    for _ in 0..400 {
        w.quant(TICK_MS);
        caravan = w.ents.values().find(|e| e.def.name == "caravan" && e.kingdom == Some(k)).map(|e| e.id);
        if caravan.is_some() {
            break;
        }
    }
    let caravan = caravan.expect("great_caravan");
    let mut kinds = Vec::new();
    for s in 0..60 {
        for _ in 0..20 {
            w.quant(TICK_MS);
            if w.script.cinematic.is_some() {
                w.command(&Command::SkipCinematic);
            }
            while !w.script.boxes.is_empty() {
                w.command(&Command::CloseMessage);
            }
        }
        let Some(e) = w.ents.get(&caravan) else { break };
        let kind = e.unit.as_ref().and_then(|u| u.task.as_ref()).map(|t| format!("{:?}", t.kind));
        eprintln!("{s} {:?} {:?} hp {}", e.pos, kind, e.hp);
        kinds.push(kind);
    }
    assert!(kinds.iter().any(|k| k.as_deref() == Some("WaypointTimid")), "{kinds:?}");
    // A later cut-scene keeps the player's own choice.
    w.command(&Command::MinMoney { collect: false, value: 50.0 });
    w.sync_hud_caps();
    assert_eq!(caps(&w), (50.0, 10.0));
}

/// Resurrection prices at the levels run 7804 recorded (12_trade_posts,
/// 0x5a5380 with the Level extender +0x1c) [R]: hunter 150 / 225 / 375 at
/// levels 1 / 2 / 4, rogue 100 at 1, warrior 300 at 2.
#[test]
fn install_12_tradepost_resurrect_prices_match_7804() {
    let Some(vfs) = m2_game::install::vfs() else { return };
    let mut w = World::load(Arc::new(vfs), "map/campaign_01/12_trade_posts", 0.0, 1).expect("12_trade_posts loads");
    w.quant(TICK_MS);
    let k = w.player.unwrap();
    let castle = w.ents.values().find(|e| e.has_class("castle") && e.kingdom == Some(k)).map(|e| e.id).unwrap();
    let at = w.ents[&castle].pos;
    for (raw, level, price) in [("hero_hunter", 1, 150.0), ("hero_hunter", 2, 225.0), ("hero_hunter", 4, 375.0), ("hero_rogue", 1, 100.0), ("hero_warrior", 2, 300.0)] {
        let id = w.spawn_unit_at(raw, V2::new(at.x + 10.0, at.y), Some(k), None).unwrap();
        w.ents.get_mut(&id).unwrap().fighter.level.level = level;
        assert_eq!(w.resurrect_price(&w.ents[&id]), price, "{raw} level {level}");
    }
}

/// `Unit::FindHome` (0x7172c0) from the hero's home check (0x4e6890): a
/// homeless warrior of the player is taken in by the warriors guild at its
/// next StartWork; when the guild no longer offers the type, the hero
/// takes the home of the guild's lowest-level hero below its own level,
/// who loses it.
#[test]
fn install_homeless_hero_finds_a_guild() {
    let Some(mut w) = single_01(3) else { return };
    w.quant(TICK_MS);
    let k = w.player.unwrap();
    let Some(guild) = w.ents.values().find(|e| e.kingdom == Some(k) && e.def.name == "guild_warrior" && !e.in_build).map(|e| e.id) else {
        eprintln!("no warriors guild at the start: skipping");
        return;
    };
    let pos = w.ents[&guild].pos;
    let hero = w.spawn_unit_at("hero_warrior", m2_sim::loco::V2::new(pos.x + 10.0, pos.y), Some(k), None).expect("a warrior");
    w.ents.get_mut(&hero).unwrap().home = None;
    for _ in 0..40 {
        w.quant(TICK_MS);
    }
    assert_eq!(w.ents[&hero].home, Some(guild), "taken in by the guild");
    // The guild stops offering warriors: a level-5 homeless warrior pushes
    // out the level-1 one.
    for sh in &mut w.shops.shops {
        if sh.entity_id == "guild_warrior" {
            for c in &mut sh.lists[m2_game::economy::trading::CommodityType::Units as usize] {
                c.enabled = false;
            }
        }
    }
    assert!(!w.sells_unit(guild, "hero_warrior"));
    let lord = w.spawn_unit_at("hero_warrior", m2_sim::loco::V2::new(pos.x + 12.0, pos.y), Some(k), None).expect("a warrior");
    w.set_level(lord, 5);
    w.ents.get_mut(&lord).unwrap().home = None;
    let low: Vec<Id> = w.ents.values().filter(|e| e.alive && e.home == Some(guild) && e.has_class("hero") && e.level < 5).map(|e| e.id).collect();
    assert!(w.find_home(lord));
    assert_eq!(w.ents[&lord].home, Some(guild));
    let out: Vec<Id> = low.iter().copied().filter(|m| w.ents[m].home.is_none()).collect();
    assert_eq!(out.len(), 1, "one hero below level 5 gave up its home: {low:?}");
    // No one below level 1: a new level-1 warrior finds nothing.
    let pup = w.spawn_unit_at("hero_warrior", m2_sim::loco::V2::new(pos.x + 14.0, pos.y), Some(k), None).expect("a warrior");
    let below: bool = w.ents.values().any(|e| e.alive && e.id != pup && e.home == Some(guild) && e.has_class("hero") && e.level < w.ents[&pup].level);
    assert_eq!(w.find_home(pup), below);
}

/// The port's trigger timeline of one mission, to diff against
/// tools/oracle/record_triggers.js (run with `M2_TRACE_TRIGGERS=1`, which
/// prints `TRIGGER <ms> <index> <on> <name>`). `M2_TRIGMAP=map/<dir>`,
/// `M2_TRIGSECS` game seconds (default 900); message boxes are closed at
/// once, as record_quests.js `CLOSE_BOXES` does in the game. Skips without
/// `M2_TRIGMAP`.
#[test]
fn trigger_trace() {
    let Ok(map) = std::env::var("M2_TRIGMAP") else { return };
    let Some(vfs) = m2_game::install::vfs() else { return };
    let secs: i64 = std::env::var("M2_TRIGSECS").ok().and_then(|s| s.parse().ok()).unwrap_or(900);
    let mut w = World::load(Arc::new(vfs), &map, 0.0, 1).expect("the mission loads");
    // `M2_TRIGBOT=1`: 50,000 gold and the Kingdom Bot (exec.js
    // `m2SetPlayerGold 50000`, `m2KingdomAI 1`, delay 0.5); `M2_TRIGKEEP=1`:
    // the castle back to full health every second (exec.js `castlehp`).
    let bot = std::env::var("M2_TRIGBOT").is_ok();
    let keep = std::env::var("M2_TRIGKEEP").is_ok();
    let k = w.player.unwrap();
    let mut kb = bot.then(|| {
        use m2_game::economy::treasure::Keeper;
        let have = w.treasury(Some(k));
        let _ = w.kingdoms.list[k].add(m2_game::economy::treasure::Kind::Money, 50000.0 - have);
        crate::kingdom_bot::KingdomBot::new(0.5, 1)
    });
    while w.now() < secs * 1000 {
        while !w.script.boxes.is_empty() {
            w.command(&Command::CloseMessage);
        }
        if let Some(b) = kb.as_mut() {
            for c in b.quant(&mut w) {
                w.command(&c);
            }
        }
        if keep && w.now() % 1000 < TICK_MS as i64 {
            let castle = w.ents.values().find(|e| e.kind == Kind::Building && e.alive && e.kingdom == Some(k) && e.has_class("castle")).map(|e| e.id);
            if let Some(e) = castle.and_then(|c| w.ents.get_mut(&c)) {
                e.hp = e.max_hp;
            }
        }
        w.quant(TICK_MS);
    }
    eprintln!("TRIGGER_END {}", w.now());
}
