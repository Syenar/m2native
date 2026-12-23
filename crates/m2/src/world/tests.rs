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
    assert!(!a.flags.is_empty(), "the flags are saved");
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

/// Flags: the reward leaves the treasury, a raise adds to it, and the
/// hero who kills an attack flag's target takes the prize.
#[test]
fn install_attack_flag_pays_the_killer() {
    let Some(mut w) = single_01(5) else { return };
    w.quant(TICK_MS);
    let k = w.player.unwrap();
    w.kingdoms.list[k].add(Treasure::Money, 1000.0).unwrap();
    let gold = w.treasury(Some(k));
    let enemy = w.ents.values().find(|e| e.alive && ai::at_war(&w, Some(k), e.kingdom)).map(|e| e.id).expect("an enemy");
    let pos = w.ents[&enemy].pos;
    w.run_tick(&frame(1, &[Command::Flag { kind: 0, x: pos.x, y: pos.y, target: Some(enemy), reward: 150.7 }]));
    assert_eq!(w.flags.len(), 1);
    assert_eq!(w.flags[0].reward, 150.0);
    let f = w.flags[0].id;
    w.run_tick(&frame(2, &[Command::RaiseFlag { flag: f, by: 100.0 }]));
    assert_eq!(w.treasury(Some(k)), gold - 250.0);
    // A second attack order on the same target is refused.
    w.run_tick(&frame(3, &[Command::Flag { kind: 0, x: pos.x, y: pos.y, target: Some(enemy), reward: 100.0 }]));
    assert_eq!(w.flags.len(), 1);
    let guild = w.ents.values().find(|e| e.def.name == "guild_warrior" && e.kingdom == Some(k)).map(|e| e.id).unwrap();
    let hero = w.spawn_unit_at("hero_warrior", pos, Some(k), Some(guild)).unwrap();
    let before = w.ents[&hero].gold;
    w.kill(enemy, Some(hero));
    assert!(w.flags.is_empty());
    assert!(w.ents[&hero].gold >= before + 250.0);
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
    w.run_tick(&frame(1, &[Command::Upgrade { building: g }]));
    let e = &w.ents[&g];
    assert_eq!(w.treasury(Some(k)), gold - 200.0);
    assert_eq!((e.hp, e.max_hp, e.upgrade, e.in_build), (hp, max + 500.0, Some(1), true));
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
    assert_eq!(db.range_multiplier(10.0), 1.0);
    assert_eq!(db.range_multiplier(30.0), 3.0);
    let names: std::collections::HashSet<&str> = db.spells.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names.len(), db.spells.len());
    assert!(db.spells.len() <= 50, "{} spells (the game keeps 50)", db.spells.len());
}

/// Research at the warrior guild: the price is paid at once, the
/// invention is done after its time and then counts for the kingdom.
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
    w.invent(k, "swords_1");
    let (item, price) = w.purchase_offer(hero, s).expect("a sword to buy");
    assert_eq!(item, Item::Weapon("hero_warrior_sword_02".into()));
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
    assert!(b.invented(k, "swords_1"));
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
