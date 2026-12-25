//! Running a multiplayer game: the mission loaded the same on every
//! machine, the lockstep ticks fed to the world, state hashes for the
//! desync check; and `m2 --headless --mp host|join`, a player without a
//! screen that goes through the same lobby and plays with a simple bot
//! (tests, servers).

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use m2_game::economy::trading::{CommodityKind, CommodityType};
use m2_game::economy::treasure::Keeper;
use m2_net::lockstep::Simulation;
use m2_vfs::Vfs;

use crate::mpnet::{MpNet, Note, Phase, Setup, HASH_EVERY};
use crate::world::{self, Command, Id, World};

/// The map's water altitude without the renderer (as the headless world).
pub fn water(vfs: &Arc<Vfs>, dir: &str) -> Result<f32> {
    Ok(m2_render::load(vfs, dir, None, &m2_render::LoadOptions { sky: false, real_reflection: false, fog: false, grass: false, ..Default::default() })?.water_altitude)
}

/// The world of a multiplayer game: the setup's mission with `seed`, the
/// start gold, the places of the seated players, `local` the slot shown.
pub fn load_world(vfs: Arc<Vfs>, setup: &Setup, seed: u64, local: Option<u8>, water: f32) -> Result<World> {
    let mut w = World::load_with(vfs, &setup.map, water, seed as u32, Some(world::mp::START_GOLD))?;
    w.start_mp(&setup.assignment(), local, setup.flag_limit);
    // 0x4094b0 on 0x3304: the session's randomizer mode [O].
    w.randomization = setup.random;
    w.randomize_all();
    Ok(w)
}

/// Run the sealed ticks that are ready (at most up to tick `until`);
/// returns the frames run. `last` is the last tick run.
pub fn step(net: &mut MpNet, w: &mut World, last: &mut Option<u32>, until: Option<u32>) -> Vec<m2_net::lockstep::Frame> {
    let mut n = Vec::new();
    loop {
        if let (Some(u), Some(l)) = (until, *last) {
            if l >= u {
                break;
            }
        }
        let Some(f) = net.next_frame() else { break };
        w.run_tick(&f);
        if f.tick % HASH_EVERY == 0 {
            let h = w.state_hash();
            net.report_hash(f.tick, h);
            net.hashes.push((f.tick, h));
        }
        *last = Some(f.tick);
        n.push(f);
    }
    n
}

/// A player's simple plan, the same rules on every machine but run only
/// by the player it plays for: recruit at its guilds, buy the buildings
/// its castle sells, upgrade the castle, put out explore flags.
pub struct Bot {
    turn: u32,
}

impl Bot {
    pub fn new() -> Bot {
        Bot { turn: 0 }
    }

    /// The command for this turn of the local kingdom, if any.
    pub fn think(&mut self, w: &mut World) -> Option<Command> {
        let k = w.player?;
        self.turn += 1;
        let castle = w.ents.values().find(|e| e.alive && e.kingdom == Some(k) && e.has_class("castle")).map(|e| (e.id, e.pos, e.def.name.clone()))?;
        match self.turn % 4 {
            0 => {
                let guilds: Vec<Id> = w.ents.values().filter(|e| e.alive && !e.in_build && e.kingdom == Some(k) && e.kind == world::Kind::Building).map(|e| e.id).collect();
                guilds.into_iter().find(|g| w.guild_hero(*g).is_some_and(|(_, price)| w.treasury(Some(k)) >= price)).map(|guild| Command::Recruit { guild })
            }
            1 => {
                let shop = w.shops.by_entity(&castle.2)?;
                let raws: Vec<String> = shop
                    .list(CommodityType::Buildings)
                    .iter()
                    .filter_map(|c| match &c.kind {
                        CommodityKind::Building { entity, .. } => Some(entity.clone()),
                        _ => None,
                    })
                    .collect();
                let n = raws.len().max(1);
                for i in 0..raws.len() {
                    let raw = &raws[(self.turn as usize / 4 + i) % n];
                    if w.build_offer(castle.0, raw).offer != world::build::Offer::Active {
                        continue;
                    }
                    for ring in [22.0f32, 30.0, 38.0, 46.0] {
                        for a in 0..12 {
                            let ang = (a as f32 + self.turn as f32 * 0.37) * std::f32::consts::TAU / 12.0;
                            let p = m2_sim::loco::V2::new(castle.1.x + ring * ang.cos(), castle.1.y + ring * ang.sin());
                            if w.can_place(raw, p) {
                                return Some(Command::Build { seller: castle.0, raw: raw.clone(), x: p.x, y: p.y, fx: -ang.cos(), fy: -ang.sin() });
                            }
                        }
                    }
                }
                None
            }
            2 => (w.upgrade_offer(castle.0).offer == world::build::Offer::Active).then_some(Command::Upgrade { building: castle.0 }),
            _ => {
                let ang = self.turn as f32 * 0.9;
                let p = m2_sim::loco::V2::new(castle.1.x + 30.0 * ang.cos(), castle.1.y + 30.0 * ang.sin());
                (w.treasury(Some(k)) > 600.0 && w.flag_room(k)).then_some(Command::Flag { kind: 3, x: p.x, y: p.y, target: None, reward: 100.0 })
            }
        }
    }
}

impl Default for Bot {
    fn default() -> Self {
        Bot::new()
    }
}

/// What `--headless --mp` does.
#[derive(Debug, Clone)]
pub struct HeadlessMp {
    pub host: bool,
    /// Host: the mission, and how many players to wait for.
    pub map: String,
    pub players: usize,
    /// Game seconds to play (ticks of 50 ms); a client without it plays
    /// until the host ends the game.
    pub seconds: Option<u32>,
    /// Leave the game at this tick (BYE); `crash`: just stop.
    pub leave_at: Option<u32>,
    pub crash: bool,
    /// Save the world at this tick, load it into a second world and check
    /// both go on identically.
    pub save_at: Option<u32>,
    /// The bot gives a command every this many ticks.
    pub bot_every: u32,
    pub seed: u64,
    /// Tests: change this machine's state outside the lockstep at this
    /// tick (a gold coin), to see the desync found.
    pub desync_at: Option<u32>,
    /// Host: on a desync hold the game and answer the sync-restore question
    /// (true: Yes, restore everyone from the host's state; false: No, end the
    /// game). None: carry on out of step.
    pub sync_restore: Option<bool>,
}

/// How long a player waits for the host's state before giving up
/// (ConfirmSyncRestore 0x7276f0: 60 s for a client).
pub const SYNC_WAIT_CLIENT: Duration = Duration::from_secs(60);

/// A multiplayer world from a restored state, shown for `local`.
pub fn restore_world(vfs: Arc<Vfs>, water: f32, local: Option<u8>, state: &[u8]) -> Result<World> {
    let mut w = World::restore(vfs, water, state)?;
    w.set_local_slot(local);
    Ok(w)
}

fn log(s: &str) {
    println!("mp: {s}");
    use std::io::Write;
    let _ = std::io::stdout().flush();
}

/// Play a multiplayer game without a screen.
pub fn headless(vfs: Arc<Vfs>, mut net: MpNet, o: &HeadlessMp) -> Result<()> {
    let t0 = Instant::now();
    let deadline = |secs: u64| Instant::now() + Duration::from_secs(secs);
    // The lobby.
    if o.host {
        let dir = crate::game::map_dir(&vfs, &o.map)?;
        let places = crate::missions::mp_places(&vfs, &world::mission_file(&vfs, &dir)).len() as u8;
        if (o.players as u8) > places || places == 0 {
            bail!("{dir} has {places} places");
        }
        net.host(&dir, places, &format!("{} game", net.ep.name()), "");
        log(&format!("hosting {dir} ({places} places), waiting for {} players", o.players));
        let end = deadline(90);
        loop {
            net.poll(Instant::now());
            if net.setup.seats.len() >= o.players && net.setup.all_ready() {
                break;
            }
            if Instant::now() > end {
                bail!("players did not come: {:?}", net.setup.seats);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        net.say("glhf", false);
        net.launch(o.seed);
    } else {
        let end = deadline(90);
        let host = loop {
            net.poll(Instant::now());
            if let Some((p, g, _)) = net.games().into_iter().find(|(_, g, _)| g.players < g.max_players) {
                log(&format!("joining {} on {} ({}/{})", g.name, g.map, g.players, g.max_players));
                break p;
            }
            if Instant::now() > end {
                bail!("no game found in room {}", net.opts.room);
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        net.join(host, "");
        let end = deadline(60);
        let mut ready = false;
        loop {
            net.poll(Instant::now());
            match net.phase {
                Phase::Room => bail!("rejected: {:?}", net.notes),
                Phase::Load(_) => break,
                _ => {}
            }
            if !ready && net.my_seat().is_some_and(|s| s.place.is_some()) {
                net.set_ready(true);
                ready = true;
            }
            if Instant::now() > end {
                bail!("the game did not start");
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    let Phase::Load(seed) = net.phase else { bail!("not loading: {:?}", net.phase) };
    let setup = net.setup.clone();
    let me = net.my_slot();
    log(&format!("slot {:?} place {:?}; loading {} seed {seed}; seats {:?}", me, net.my_seat().and_then(|s| s.place), setup.map, setup.assignment()));
    let water = water(&vfs, &setup.map)?;
    let mut w = MpNet::polling_while(&mut [&mut net], || load_world(vfs.clone(), &setup, seed, me, water))?;
    w.script.auto_close = true;
    log(&format!("loaded; my kingdom {:?}", w.player.map(|k| w.kingdoms.list[k].name.clone())));
    // Keep the network going while the others load.
    net.loaded();
    let end = deadline(120);
    while net.phase != Phase::Running {
        net.poll(Instant::now());
        if let Phase::Over(why) = &net.phase {
            bail!("game over before the start: {why}");
        }
        if Instant::now() > end {
            bail!("the session did not start");
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    log("running");
    let target = o.seconds.map_or(u32::MAX, |s| s * 1000 / world::TICK_MS);
    let mut last: Option<u32> = None;
    let mut bot = Bot::new();
    let mut next_bot = 0u32;
    let mut copy: Option<World> = None;
    let mut sent = 0usize;
    let end = deadline(o.seconds.map_or(24 * 3600, |s| s as u64 * 4 + 600));
    // A sync restore: the tick the host holds at; a player's wait since.
    let mut held: Option<u32> = None;
    let mut sync_wait: Option<Instant> = None;
    let mut restores = 0usize;
    loop {
        net.poll(Instant::now());
        for n in std::mem::take(&mut net.notes) {
            match n {
                Note::Desync { tick, slots } => {
                    log(&format!("DESYNC at tick {tick}: slots {slots:?}"));
                    if net.is_host() && o.sync_restore.is_some() && held.is_none() {
                        held = net.hold_for_restore();
                        if let Some(h) = held {
                            log(&format!("holding at tick {h} for a sync restore"));
                        }
                    }
                }
                Note::SyncWait { tick } => {
                    log(&format!("waiting for the host's state (tick {tick})"));
                    sync_wait = Some(Instant::now());
                }
                Note::Restore { tick, state } => {
                    w = restore_world(vfs.clone(), water, me, &state).context("restore")?;
                    w.script.auto_close = true;
                    last = Some(tick);
                    copy = None;
                    sync_wait = None;
                    restores += 1;
                    net.restored(tick);
                    log(&format!("restored the host's state at tick {tick}: {} bytes, hash {:016x}", state.len(), w.state_hash()));
                }
                Note::Resumed { tick } => log(&format!("everyone restored at tick {tick}; going on")),
                Note::Ended(why) => log(&format!("ended: {why}")),
                Note::Left(n) => log(&format!("{n} left")),
                Note::Chat { name, text } => log(&format!("chat {name}: {text}")),
                _ => {}
            }
        }
        if let Phase::Over(_) = net.phase {
            break;
        }
        if sync_wait.is_some_and(|t| t.elapsed() > SYNC_WAIT_CLIENT) {
            // ConfirmSyncRestoreClientCancel: give up waiting.
            log("no state from the host: leaving");
            net.close();
            return Ok(());
        }
        if let (Some(h), Some(yes)) = (held, o.sync_restore) {
            // Run to the held tick, then answer.
            step(&mut net, &mut w, &mut last, Some(h));
            w.events.clear();
            if last == Some(h) {
                held = None;
                if !yes {
                    log(&format!("sync restore refused at tick {h}: ending the game"));
                    net.close();
                    return Ok(());
                }
                let st = w.state().context("save")?;
                net.send_restore(&st);
                // Everyone loads the same bytes, the host too (the original
                // reloads every machine).
                w = restore_world(vfs.clone(), water, me, &st).context("restore")?;
                w.script.auto_close = true;
                copy = None;
                restores += 1;
                log(&format!("restored the host's state at tick {h}: {} bytes, hash {:016x}", st.len(), w.state_hash()));
            }
            std::thread::sleep(Duration::from_millis(1));
            continue;
        }
        let before = last;
        // Stop at the ticks something is to happen at.
        let next = last.map_or(0, |l| l + 1);
        let until = [Some(target), o.save_at, o.desync_at, o.leave_at].into_iter().flatten().filter(|t| *t >= next).min().unwrap_or(target);
        let frames = step(&mut net, &mut w, &mut last, Some(until));
        if let Some(c) = &mut copy {
            // The loaded copy runs the same frames.
            for f in &frames {
                c.run_tick(f);
            }
            c.events.clear();
        }
        w.events.clear();
        if last != before {
            let t = last.unwrap_or(0);
            if t >= next_bot && t < target {
                next_bot = t + o.bot_every.max(1);
                if let Some(c) = bot.think(&mut w) {
                    net.submit(c.encode());
                    sent += 1;
                }
            }
            for (ht, h) in net.hashes.drain(..) {
                if ht % 200 == 0 && ht > 0 {
                    log(&format!("tick {ht} hash {h:016x} units {} treasury {}", w.ents.values().filter(|e| e.is_unit() && e.alive).count(), w.treasury(w.player) as i64));
                }
            }
            if o.save_at == Some(t) {
                let st = w.state().context("save")?;
                let mut c = World::restore(vfs.clone(), water, &st).context("load")?;
                c.set_local_slot(me);
                if c.state_hash() != w.state_hash() {
                    bail!("the loaded multiplayer save differs: {:016x} != {:016x}", c.state_hash(), w.state_hash());
                }
                log(&format!("saved and loaded at tick {t}: {} bytes, hash {:016x}", st.len(), c.state_hash()));
                copy = Some(c);
            }
            if o.desync_at == Some(t) {
                if let Some(k) = w.player {
                    let _ = w.kingdoms.list[k].add(m2_game::economy::treasure::Kind::Money, 1.0);
                    log(&format!("changed the state at tick {t}"));
                }
            }
            if o.leave_at == Some(t) {
                if o.crash {
                    log(&format!("crashing at tick {t}"));
                    std::process::exit(0);
                }
                log(&format!("leaving at tick {t}"));
                net.close();
                return Ok(());
            }
            if t >= target {
                break;
            }
        }
        if Instant::now() > end {
            bail!("too slow: tick {last:?} of {target}; waiting for {:?}", net.waiting_for());
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    let t = last.unwrap_or(0);
    let units = w.ents.values().filter(|e| e.is_unit() && e.alive).count();
    let buildings = w.ents.values().filter(|e| e.kind == world::Kind::Building && e.alive && e.kingdom.is_some_and(|k| w.kingdoms.list[k].human)).count();
    log(&format!("final tick {t} hash {:016x} units {units} player-buildings {buildings} commands-sent {sent} desyncs {} restores {restores} in {:.1} s", w.state_hash(), net.desyncs.len(), t0.elapsed().as_secs_f32()));
    if let Some(c) = copy {
        let same = c.state_hash() == w.state_hash();
        log(&format!("loaded copy at tick {t}: hash {:016x} ({})", c.state_hash(), if same { "same" } else { "DIFFERS" }));
        if !same {
            bail!("the multiplayer game loaded from the save went its own way");
        }
    }
    let gone: BTreeMap<u8, usize> = w.mp.as_ref().map(|m| m.places.iter().filter(|(s, _)| m.gone.contains(s)).map(|(s, k)| (*s, *k)).collect()).unwrap_or_default();
    log(&format!("gone {:?}", gone.keys().collect::<Vec<_>>()));
    // Let the frames reach the others, then end (host) or wait for the end.
    let end = deadline(if net.is_host() { 3 } else { 30 });
    while Instant::now() < end && !matches!(net.phase, Phase::Over(_)) {
        net.poll(Instant::now());
        std::thread::sleep(Duration::from_millis(2));
    }
    net.close();
    Ok(())
}
