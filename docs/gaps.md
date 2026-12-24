# What still separates m2native from Majesty 2

A read-only survey of main at `2d44edb` (2026-12-23) against the original
Majesty 2 Collection (base game and the three expansions). It lists what the
port does and does not do, ranked by how much a player would notice. It
updates the survey of `e1ff816` with this round's merges; "Change since last survey" at the end
gives the old and new counts.

## How this was made

* **The original's features.** The inventory comes from REA's `decompile-all`
  output of `Majesty2.exe`: 1,851 RTTI-named vftables, 174 `xConsole::eAtom_*`
  console commands, and 321 `Game::TriggerSystem` classes. It also uses the
  game data: 7,371 `.def` files (97 node types, from `m2tool extenders`), 103 UI
  layouts, and the trigger scripts of all 58 `.mi` missions.
* **Evidence ids.** `exe@0xADDR` means the function in the REA decompile-all
  output of Majesty2.exe (evidence id
  `ev_9aafb6b411f7bd09c1e4f4b31e51c855a5c83c6e4214b91b5f92cf9f66ac2f97`, 0
  failed functions). The other modules have their own evidence ids:

  | Module | Evidence id |
  |---|---|
  | ui.dll | `ev_91d084dc…71cb` |
  | scene.dll | `ev_8570f4d5…4196` |
  | audio.dll | `ev_f5a05236…b9f9db` |
  | video.dll | `ev_30eab760…26cb` |

  This survey re-read four procedures live in REA to settle rows that
  depend on what the original does (batch decompile
  `ev_c6673e062f667260a0825eedb71be5f1c46f5497f2476abf68d6d4ec5e2db8b5`,
  4 of 4 decompiled): 0x407bd0 opens `LOADING_SCR` (the loading screen);
  0x4e8840 is built from `.\AI\Behaviours\CaravanBehaviour.cpp` (caravans);
  0x4ed860 (EmotionsManager) and 0x5664f0 (SplashHitProperty) install their
  vftables. Doc labels: [O] REA static, [R] matches a recording of the
  running game, [I] inferred.
* **The port.** Read in the code, not only the docs: the task evaluator
  `crates/m2/src/world/ai.rs::evaluate` (23 of the 33 `TaskKind`s), the
  order tasks in `world/orders.rs`, the HUD's building windows
  (`bpanels.rs`: `GRAVEYARD`, `FLAG_LIST`, `panel_party_manager`,
  `Lord_selection`, `LIST_production`, `LIST_sitizens`), the layouts the
  crate names, `Event::Unsupported` sites and each doc's "Not done" list
  (audio.md Gaps, net.md, rendering.md, render/game-fx.md, ui.md, hud.md,
  video.md, visual-compare.md "Remaining", missions.md §8, playthrough.md).
* **Recordings.** The oracle runs are listed in tools/oracle/README.md; their
  results are in gameplay.md §8.0, simulation.md, missions.md §8 and
  visual-compare.md. Recordings stay in `target/oracle-recordings`.
* **Status.**
  * **missing:** nothing in the port does it.
  * **partial:** some of it works, or it is ported in `m2-game` but the running
    world (`crates/m2`) does not use it, or a recording shows a difference.
  * **done-unverified:** ported from the static trace only.
  * **done-verified:** checked against recordings or frames of the running
    game (bit for bit for the simulation, by time or pixel position for
    scripts and the HUD), or against the original decoder.
  * **not applicable:** the original does not have it; counted apart.
* **Effort.** Focused agent-days including the REA trace: S ≤ 1, M 2–4,
  L 5–10, XL > 10.

---

## 1. Gameplay (world rules)

The world evaluates 23 of the 33 `TaskKind`s (`world/ai.rs::evaluate`):
RandomWalk, Waiting, Hunting, SearchAdventure, Sleep, Patrol, GoHome,
AttackEntity, HealEntity, BuffEntity, Theft, CollectLoot, Casting,
GoSafetyBuilding(Fear), Purchase, UndergoTreatment, CollectDuty, PayDuty,
the three flag quests and RepairBuilding. StationaryAttack runs on the
tower side (`world/ability.rs`); WaypointBold/Timid, ProtectEntity and
AttackEntityInZone run as orders (`world/orders.rs`). Guard, Pursue and
UseBuilding are in no group list in the game either: they run only as
sub-tasks (Patrol, AttackEntity's chase, the visits), which the port models
inside those tasks [O, gameplay.md]; Rotate and Walk are movement sub-tasks.

| Feature | Status | Evidence | Effort |
|---|---|---|---|
| Clock, quant, path network, A*, curves, avoidance, obstacles (in-game buildings included), terrain cost | done-verified | simulation.md; m2-sim oracle_tick/movement/avoid/curve/follow/pnet; oracle_netedit (1,442 obstacle inserts, 992 removals) | – |
| Behaviour cadence, motivation, task choice, target allure | done-verified | gameplay.md §8.0 (57,421 cadence draws, 2,242 sorts, 834 hero scores) | – |
| Combat: ComputeHit/ApplyHit, levels, experience, item bonuses, the hero spawn stat roll | done-verified | oracle_combat (956 hits bit for bit), oracle_items (1,873 of 1,895; the rest lack a recorded random block); spawn roll 61 of 61 (simulation.md §4.12), wired in `world/mod.rs` `roll_spawn_stats` | – |
| Economy: duty, taxes, days, income, prices, hiring, repairs, fires, upgrades | done-verified | gameplay.md §8.0 (oracle_duty, oracle_hire, oracle_repair, oracle_economy); the repair choice is gated by brownie mood (row below): a building is chosen when its mood is below 100 or it is on the Home list | – |
| Brownie mood gating repairs | done-verified | [O+R] 0x51c1f0, 0x4e4cf0, 0x51ba60, 0x51bac0, 0x4c9120 (playthrough.md) | – |
| Castle repair rate | done-verified | [R] the castle is repaired every 2nd quant at 45·dt, as in the game (playthrough.md, round 5) | – |
| Bounty flags: attack, protect and explore scores and payouts | done-verified | oracle_targets (1,021 quest scores), oracle_flags (11 protect days, 7 explore rewards) | – |
| Heroes taking flag quests in the world (Attack/Protect/ExploreQuest tasks) | done-unverified | ai.rs `evaluate`, world/quest.rs `best_of`; which quest a hero starts was not recorded (gameplay.md §8.0 "Not reached") | S (verify) |
| Fear flag effect (scare emission, active period) | done-unverified | world/quest.rs `FearFlag`; test `install_fear_flag_scares_and_expires` | – |
| Construction by peasants, building pieces as health rises | done-verified | oracle_repair (6,849 peasant repair amounts), oracle_buildings (19,337 piece calls); the peasant's choice of building is not recorded | – |
| Kingdom spells (magic panel), research, hero mana | done-verified | gameplay.md §6.19; oracle_spells, oracle_mana; `install_research_replay` (4/4 research prices and completions, 840 cost multipliers); `BldMoneyPercentMulti` still `Event::Unsupported` (world/magic.rs:319), regalia not granted | – |
| Hero shopping, potions, weapon and armour upgrades | done-verified | oracle_shop: 289 potions, 43 armour, 41 weapons bought bit for bit with purse and shop account, 12,433 needs orders, 29 drinks (gameplay.md §8.0) | – |
| Guard towers shooting (StationaryAttackTask) | done-verified | world/ability.rs `World::towers`; oracle_abilities (5,035 tower targets, 2,714 retries) | – |
| Heals (HealEntityTask) and buffs (BuffEntityTask), mana spent per action | done-verified | world/ability.rs; oracle_abilities (202 heal hand-overs ≤ 90 %, 18 buffs, 134 mana spends bit for bit) | – |
| AoE heals, summon actions, heal amounts | done-unverified / partial | AoE gather (0x4a3440), up to 30 hits, per-hit missiles, taunt, theft, removePerk, addPerkSelf, summons with their pet cap (0x4a94e0, 0x4a1cc0) and the knockback throw are ported (world/fight.rs) [O]; [R] run 31532: 34 AoE hits inside the 2-D radius with one damage per Execute, 31 taunts (bearman immune); run 58476: 2804 SetEmotion calls match; run 4112 (Monster Kingdom, campaign_exp_03 mission 10, enemy casters with guild homes): 9 self-target summons (ratman summon_rat, beastmaster summon_wolf / summon_bear) put the pet on the summoner's spot (default vector (0, 0, 1), now ported), beastmaster_heal_beast (aoe 10) and enrage (aoe 5) send one missile per pet and add their perk on arrival, the same hit value for every target; casters spawned by `m2SpawnCrowd` without a home never leave their safety building (run 58476); run 44092 (single_01, player temples spawned with `m2SpawnCrowd`, Kingdom Bot): the hits of a ranged AoE execute land together at the target's landing time (pestilence: 4 hunters within 3.8 m of the target, one damage 78.26 each; beastmaster in 4112 the same), now ported (the port flew one missile per hit by its own distance); 2 priest_mass_heal casts healed only their target (−495.04, −449.54; no other ally within 5 m); missile flight per quant ported (0x7234d0: velocity = the action's `missile_velocity`, default 13, step = delta · velocity towards the re-aimed target, lands when a step passes the aim; the mass heal had no velocity, so 13 m/s); missiles start at the shooter's `p_missile` bone (bind pose; 147 standing-unit shots in runs 4112 / 44092: 50 % in the recorded quant, 91 % within one, against 31 % / 81 % for the old 1 m offset) [O, R]; towers start at their best-aligned missile bone (0x4a2330/0x4a3e20; 127 tower shots 48 % / 92 %, was 39 % / 87 %) and missiles aim at chest_fx_point (0x52b9d0; unit shots 40 % / 91 %, the 1 m aim gave 50 % / 91 %) [O, R]; bind poses stand in for the animated ones [I]; building force points ported (0x52bf90/0x5488b0 pick, 0x52c020 aim with its synced draw on a level change, the 0x52c5b0 approach to the point; lich shots at a temple in run 4112 fit velocity 13 to the nearest force point, 0.7 m rms) [O, R]; [R] run 43508: two player dark priests summoned three skeletons each (cap 3, cooldown 20 s: 23.6–23.8 s apart), on their own spot, none past the cap while the pets lived [R]; Execute (0x4a3820) spends the mana and stamps the cooldown at the ATTACK frame [O], now ported (the port armed both at the swing start); [R] run 43700: 9 dark priest skeleton / lich summons, each stamp = summon + 20000 ms, 3.5 s casts, one lich per priest after level 10 (cap 1); run 24064: greater werewolf stamp = summon + 30000 ms [R]; heal = −ComputeHit's raw (hit test 0x4a1c80: `fld [hit+0xbc]; fchs; fstp [hit+0xb8]`, no defence) [O], now taken from the same raw as damage (the port had recomputed dps·skill without the ff / timeDiff step); the pet's facing (0x421ac0: normalize(spot − target), or for every self-target summon a random one from two randomizer draws) is ported [O]; the position goes to the engine's SetPlacement unchanged, so the lich placed 4.68 m away in run 43700 was moved by the engine, not by game code [O, R]; heal amounts against recorded stats still open (gameplay.md §8.0) | S |
| Theft (rogues stealing, TheftTask) | done-verified | `theft_target`, `World::steal`; oracle_abilities (14 steals from corpses). Building thefts not recorded; whether a hero-killed corpse keeps its purse is open | S |
| Loot and chests (CollectLootTask, LootPickup, RandomizerLootPickUpStrategy) | done-verified / done-unverified | world/heroes.rs, m2_game::loot; oracle_heroes (share draw, potion draw count, 1 s open→pickup); weapon, elixir and artefact chest items done-unverified (`install_chests_give_elixirs_artefacts_and_weapons`); pickup fx (0x414dc0 spawns `m2RandomChestGoldFX` `loot_chest` for gold, `m2RandomChestItemsFX` `buy_in_blacksmith` for an item, at the chest; m2gameconst.con) and the 1 s fade-out (0x725e30) drawn [O] | – |
| Caravans (CaravanBehaviour) and trading-post income | done-unverified | world/caravan.rs; test `install_caravan_pays_its_distance_money`; gameplay.md §7.4.3; [O] 0x4e8840. record_items.js records caravan income (0x4e8d70) but no income was recorded yet | S (verify) |
| Parties (PartsBuilder, CastingTask, Party, speed factor, relays) | done-unverified | world/heroes.rs; Commands 41-47; [R] the 0.8 s update cadence and the shuffle of one Kingdom-Bot party (oracle_heroes); party window in bpanels.rs (§3) | S (verify) |
| Graveyard and resurrection | done-unverified | world/heroes.rs (graves, `resurrect`, Command 40); graveyard window in bpanels.rs (§3); no resurrection recorded | S (verify) |
| Order tasks: WaypointBold/Timid, ProtectEntity, AttackEntityInZone, GoSafetyBuilding | done-verified | world/orders.rs; [R] single_01's ogre path (216 samples, mean 2.33 m, worst 3.33 m, `install_single_01_ogre_replay`) and order times in 4 missions (missions.md §8). WaypointTimid's reaction [I] | – |
| Guard, UseBuilding, GoHome, Pursue, Rotate tasks | done-unverified | GoHome evaluated (ai.rs, ctor 0x510dd0 only in the hero and hero-monster golem groups: an order) [O]; Guard, Pursue and UseBuilding run only as sub-tasks in the game [O ev_6b6295f6…] and are modelled inside Patrol, AttackEntity and the visits (gameplay.md); where UseBuilding parks a unit inside is not traced [I] | – |
| Perks, elixirs, artefacts, enchants (hero items beyond weapon, armour and potions) | done-verified | gameplay.md §7.5.7; [R] purchase choices `oracle_perk_items` (94 actions, 37 artefacts, 15 enchants); [R] elixir drinking, artefact and enchant activation, weapon perks on hits `oracle_perk_use` (record_items.js: 7/7, 8/8, 9/9, 23/23); test `install_perk_items` | – |
| Hit splash (`.splash_hit`, 14 defs) | done-unverified | a hit fx, not area damage [O 0x5664f0 SplashHitProperty]; render/game-fx.md "Hit splash" | – |
| Hero abilities (`Ability`, `ShooterAbility`) | not applicable | dead code in the shipped exe [O]: 0x44ebc0 is ShooterAbility's destructor; both ctors (0x44ed10, 0x44f2f0) have no callers or xrefs and their addresses occur nowhere as data (REA search_bytes, all segments), the vftable 0x886b84 is referenced only by ctor/dtor, the Ability base ctor 0x450050 only by those ctors, and no .def has an ability extender. The heroes' abilities are UnitActions (ActionManager, Execute 0x4a3820), see the AoE row | - |
| Knockback (107 defs) | done-unverified | the throw (0x4a9060 force from one synced draw [O], fitted ballistic flight: 1 m lift, v = F/50, g 9.6, a wall stops it [R]), deferred hit at landing [O][R], `Imunity2Knockback` perks [I]; landing points not compared with the game's physics | S |
| Sensor lists and safety field instead of a fixed sight and 12 m danger | done-unverified | the reflexes use the safety field [O]; units on an order no longer react to sight (missions.md §8); sleeping monsters wake only when hit [O+R] (row in §2); GoSafety candidates have no enemy test [O 0x512bc0]; only the homeless peasant's stay uses 12 m [I 0x514050] | – |
| Attack targets by allure order (units and buildings) | done-unverified | `ability::attack_target` (allure order, [O]); AttackEntityInZone and WaypointBold zone picks by allure (`ability::zone_target`), dropped past the external radius; [R] targets-single_02-25544: the best-scored candidate is later hit in 220 of 316 zone batches (missions.md §8.1) | – |
| Attack pursuit limit | done-unverified | PursueTask OnStart 0x507f10 arms `m2PursueTask_LimitTime` (10 s) unless PursueStaticParams +0xc, which AttackEntity Process 0x50c790 copies from its static params +5 (task +0x18d, set only by SetParams 0x50bb80) [O, assembly]; at the limit Process 0x5080e0 returns 0 and AttackEntity waits the attacker's `.black_out` time (getter 0x50d420, timer +0x180 via 0x420760; 24 monster defs, 5 s: bears, werewolves, minotaurs, elementals, liches, ghosts, bosses incl. the ogre) and ends with 2, or ends at once without one [O]; a pursuit lost on a failed walk (2) does not end AttackEntity: it notifies the target and starts a new approach [O]. Who sets +5 (0x4282d0's first argument, every caller read): 1 = unlimited for the crazy hero draw 0x4e64b0 (1, 1, 0), the order executor 0x4b4e40 and AttackQuest 0x505c90 / 0x505d50 (1, 0, 1); 0 for the React attacks of Hero 0x4e5ee0, Peasant 0x4e4610, Taxer 0x4e3390, Guard 0x4e8280; no params (ctor default 0) for AttackEntityInZone 0x50ac70, WaypointBold 0x524db0, RepairBuilding 0x51b270 and the quest / hunting / search / protect reactions [O]. Ported in `ai::fight`: the limit for every fight but the unlimited ones (`ai::UNLIMITED`) and quest chases, zone fights included; the `.black_out` wait (`DefData::black_out_ms`). [R] roundE-single02-13060: zone pursuits are lost on the walk (median 3.0 s), not timed out, and the zone re-picks a median 2.0 s later (the port re-picks at once [I]). Unchecked: single_02's castle fall with zone fights limited (an earlier port, before the walk-loss re-pick, fell at 1211 s against the game's 902 s) | S |
| Single generator for behaviour and task draws | partial | building piece draws now made; place finder 1932 = 1932 draws; level load now from the synced generator: the grass clearing under each building (0x545980 from 0x54e8b0, one draw per grass cell in the build_area box's margin ring [O, assembly]; `build::clear_grass`, also for buildings put down in play) 14,037 against the game's 14,066 on single_03, and the BSP of all 7 networks of pp_profiles.set in name order (radii as recorded [R m2oracle-pnet]; paths are searched in "medium" only; the other six are kept as shadows that take every obstacle insert, removal and landscape change and rebuild their queued blocks from the synced generator, holding obstacles and block edges only (a block's BSP draws depend on its segments alone: no tree, node or portal is made or saved), their obstacles inserted on threads and their builds drawn in name order; saved with the network once it is edited (STATE_VERSION 27; a mid-game save of 12_trade_posts after 5 minutes of building and three destroys is 6.4 MB, 3.6 MB of it the shadows; test `install_kingdom_bot_save_keeps_the_network_draws`: the restored world draws as the one that ran on and its shadows are the same) [I: their rebuilds run with "medium"'s, in name order, where the game rebuilds each network at its own next query]); PassageCost now drawn by the curve passability check of every walk (scene 0x10106030 over 0x100ef890 [O, REA pseudocode]; 7,547 draws on single_03 in 221 s against the game's 5,122 at its longer quants, `install_play_draws_single_03`; areas met are the obstacle outlines [I]); the remaining load draws are identified (render sprite animation phases, 17,076; scene periodic timers' random start, 636 [O]) but not made; the probe on a single_03 load (record_loaddraws.js) shows the render functions draw only 205 + 216, so most of the 16,871 charged to render in the rng recording is unprobed code that record_rng.js mischarged [R] 61,192 against 64,768 (test `install_load_draws_single_03`; load takes about 1 s more); still missing: the render-side load draws (render 0x100134f0 / 0x10014db0, scene 0x10013300), PassageCost, the FXAttachment start delay (0x71c000 on notify 7: one draw in [+0x38, +0x34) when +0x34 > 1.2e-7 and an effect is set [O]; FXAttachment is render-only in the port) (missions.md §8.2); the animation pick is `m2_sim::anim::pick` (0x4c87b0: one draw when the state's random flag +0x11 is set, `(s>>8)%100 * 0.01` against the entries' cumulative weights at +0xc, none past the last [O]; StartAnim 0x4c8930, callers 0x4c8b90 / 0x4c8c30), but the port picks animations on the render side, so the world makes none of these 298 draws; single_03 at ~95 s: game counter 111327, port 13182 | M |
| Emotions and emoticons (EmotionsManager, `.emotiocons` 33 defs) | done-unverified | world/emotion.rs: state +8/+0xc/+0x10, SetEmotion 0x4edb80, set and cleared by the task starts/ends, building movements and death [O]; the icon (0x58fc20, ff_atlas frames 32..38 = mood/*.dds) over `head_fx_point` when `show_emotions` is on, pulsing with the default emotions-DB entry [O]; on-screen size and offset [I]; original-save `emotion` read and written (Store 0x4ed930, quick save of run 31532 round-trips) [O][R]; [R] all 27741 SetEmotion calls on emotion units of run 31532 match the port's rule (0 mismatches; 535 more on units without the manager are no-ops) | - |
| Jailer and sewers (rat spawns) | done-unverified | jailer: world/jailer.rs, test `install_jailer_rehomes_heroes_in_the_castle` [O; I occupant order]; 0x449ef0's refusal while Building +0xb0 (size of the unit set at +0xa8, [I] the visitors) is non-zero at upgrade < 1 ported; the set at +0xa8 is not the visitors: the part refresh 0x546400 fills it with the building's linked part entities of its current level whose part flag +0x3b is clear (+0x9c all parts of the level, +0xb4 later levels, +0x84 / +0x90 by flags +0x39 / +0x3a) [O]; [R] run 31792: 71 `objectNNN_l1_dust_` / `l1_base_` parts on a warrior guild just upgraded to index 1 (test passed the level check), run 27872: empty on a guild at index 0; the world does not track parts, so the visitors rule was removed and the set counts as empty, like the spawner gate 0x68a740 [I]; sewers: the spawn place finder's count (0x53cdd0: every `Sewers` extender, graveyards included, 3-D distance with the entry's own height undifferenced) [O] (world/spawn.rs); the level chain (GotoNextUpgrade 0x53d420) has one caller, the DDA inspector 0x53d8c0 (REA xrefs: 0x53d937), so it never runs in play and is left out [O] | S |
| Terrain regions in the path network (water, steep slopes) | partial | the map's regions are inserted after the entity obstacles (m2_sim::terrain: pass-ability types by name, `BuildNormals` 0x100b41f0 slope levels, quadtree 0x100faca0/0x100f9b90, boxes 0x100f9ad0; the last sample column and row stay empty as eHeightmap::Include 0x100b5e70 leaves them) [O]. Against single_01's recorded network [R]: with the map's buildings flattened, 5534 regions to the game's 5520, the 5442 with the same rectangle bit for bit the same box, 111 of 482804 samples (128 without the flattening) with another cost (each within 0.2 of a slope-level boundary; cause not found, perhaps height patches of scene objects, eLand::UpdateHeightmap 0x100a4560). Buildings put down in play flatten their ground (World::flatten_ground: the 0x54e8b0 rule on the heightfield samples, slopes rebuilt, the owned regions there taken out and inserted again, the changed samples saved, STATE_VERSION 25) and the map's buildings at load (which brings single_01 closer to the recorded network). On 11_tutorial the river's one ford is closed by rubble, the 13 entities tagged `zaval` (jungle_rock_03 and stones of the .mi), until the cast_spell quest's reaction deletes them (`Delete entity {Tag zaval}`, css `11_zaval_razobran`); the port now keeps the lair out of reach until then, as the map intends (`install_tutorial_lair_is_reached_once_the_rubble_is_cleared`). The chain had stalled at the quest "flag": `Flag exist {type raw}` with no raw counts any flag of the type (0x700060 -> entity walk 0x700ad0 with an invalid raw id, prize functor 0x700a50 [O]), fixed in script.rs [I: the game changes the land-mesh vertices and re-reads the heightmap; the drawn land is not changed; 0x100fa1c0's order and cut of the new regions are not traced]; not compared with oracle_netedit's 37 terrain changes yet. The source [O]: a building extender's notify 7 (0x54f030 → 0x54e8b0, also called from 0x53d190 and 0x546e00) sets the land-mesh vertices inside the building's `build_area` zone to the building's height (0x54f2a0, 0x54e440 per triangle), updates the heightmap over the zone box (half sizes × 1.5, widened by 3 cells of 0x9b92f0), calls `xPather::xNetwork::OnLandscapeChanged` with that box (scene 0x100f8000: queued on every network's landscape queue +0xf4, re-inserted by 0x100fa1c0 at the next query), sends event 0x32fb and re-places entities within (1.5 · half-diagonal)² + 150 | M |
| Commodity version and mission filters (0x4cf230); temple and market items in panels | done-unverified | version and enabled-flag filter done; temple and trade-post sites work; castle-menu temples are greyed by their prerequisites, as in the game; the table 0x484ae0 reads is the micropayment content list (0x484c60 hard-codes type 3 = `guild_ice_mage`, `guild_death_knight`; type 4 = castles and packs), a building in it shows only when its shop state is 0x1013 or 0x9b7a (0x7f56a0, filled from `resource/gameData/smp/majesty2.ks`, 0x46ff00) [O]; the states come from the install's encrypted licence store (majesty2.ks; licence-key checks 0x7f6770 / 0x7f9040), which m2 does not decode: it reads the states the player's own game computed, recorded by `tools/oracle/record_hud.js` into `micropayment.txt` (`NAME STATE SHOWN`, next to m2's config or `$M2NATIVE_MICROPAYMENT`); without the file the listed buildings stay hidden, as with nothing bought [I]; this install's record: ice mage guild 0x9b7a shown, death knight guild 0xfffe hidden [R] (world/build.rs `micropayment_shown`); prerequisite visibility 0x43e660 done (a prerequisite invention whose commodity in the same shop is hidden hides the building) [O] | – |
| Static scene after a map building is damaged, destroyed or upgraded | done-verified / done-unverified | destroyed map buildings: static draws hidden and the ruin drawn; damaged map buildings drop their static model for pieces and lose broken ones (render/game-fx.md "Damaged map buildings"), castle pieces match 14/14 [R] (record_pieces.js); an upgraded map castle swaps its model | – |
| Hall of Lords and lords: summon a lord | done-unverified | m2_game::lords (roster of 28, prices), World `commit_lords`/`set_lords`/`summon_lord` (Command 48); Lord_selection window (§3) | – |
| Kingdom bot (`m2KingdomAI`, console only) | partial | never runs in shipped play (gameplay.md §6.16); wired for the headless autoplay (`M2_KINGDOM_AI=<delay>`, crates/m2/src/kingdom_bot.rs): m2-game's quant, case table, build pick, flag pick and reward, random map point and party steps with their own std generator [O], bound to the player's commands; [I]: the scene list and entity registry orders (id order here), the place finder's search (rings from the castle), the special-place test (a free visible `@` site), the kingdom's flag reward slot (starts at 100), resurrection not bound. `install_kingdom_bot_builds_on_12_tradepost`: with 50000 gold and a 0.5 s delay the port's bot buys 21 buildings in 10 minutes, two trade posts among them, where the game's bot found a site 33 times in 9 minutes and built nothing (row 208): the stock bot's special branch never fills its placer (row 208) [O]; the port's bot does the same (it places the last normal pick at a found site, nothing before one), and `M2_KINGDOM_AI_PLACER=fixed` mirrors exec.js `kaifix`; the test runs the fixed placer | S |

## 2. AI opponents and monsters

| Feature | Status | Evidence | Effort |
|---|---|---|---|
| Lairs and monster spawning (lair and city executors, place finder) | done-verified | oracle_finder (21 requests, 2,998 place tests) | – |
| Monster roaming, hunting, attacking units and buildings | done-unverified | world/fight.rs, ability.rs; buildings are attacked in allure order (§1), monsters on zone orders turn to houses and the castle when no unit is in the zone [R missions.md §8.1] | – |
| Scripted rival "castles": spawn programs, `Set spawn prog` (858 uses), `Update spawner` | done-verified / partial | [R] single_02's first three attack groups at 245.05, 290.10, 335.15 s (game 245.07 and every ~45 s), sizes 4, 4, 4; the port's spawner fires every 45.05 s (f32 timer one quant late), later groups smaller (missions.md §8) | S |
| Scripted attacks on the player (`Attack entity`, 34 uses; `Waypoint`, 84) | done-verified | [R] single_01 at 135.15 s (game 135.32): Waypoint 1, Attack-zone 6; single_03 Waypoints at 450.05 (game 450.1) (missions.md §8); world/orders.rs | – |
| Scripted protection (`Protect entity`, 106 uses) | done-verified / done-unverified | [R] single_01 (45.15 s, game 45.14), 12_tradepost (101.1/151.1/201.1, game 101.18/151.21/201.26); single_02's temple guards now get their two orders (tagged map objects are entities, §4), not re-timed against the game | – |
| `Update behaviour` (everyday behaviour switch, 18 uses) | done-unverified | missions.md §5 | – |
| Monster healers, casters and summons | done-unverified | heal and buff targets are class-independent (ability.rs); AoE casts, summons and the knockback throw are done (fight.rs `release`, `knockback`); [R] run 4112: Monster Kingdom heroes (ratman, lich) and enemy beastmasters summon with the same rule; the monster summoner beast_greater_werewolf (HeroMonsterBehaviour: BuffEntity first, 0x4e59f0) has its self-target `greater_werewolf_summon` (buff, `Summon {summon_wolf; cap 4}`) and `greater_werewolf_buff` in its ActionManager; the fellow list holds itself, so it buffs and summons through the same path [O data, def]; test `install_greater_werewolf_summons_wolves`; [R] run 24064 (campaign_exp_03 mission 10, a player greater werewolf spawned by console): four `summon_wolf` on its own spot, then CanUse's cap check refused (cap 4), 30 s cooldown from each summon; the test checks the cap and the stamp | (in §1) |
| Siege rules: spawned monster levels (Level::SetLevel 0x56a820), death-to-gone times (UnitDeath phases, `corpse_ms`), destroyed buildings removed after 14 s and houses rebuilt, lair exits of door-less lairs | done-verified | [O+R] missions.md §8.1: 14 monster kinds at the game's levels; dead-to-gone medians within one quant (skeleton 30.5/30.57 s, guard 4.27/4.37, peasants 7.44/7.37 and 4.46/4.37); houses and castle gone 14.0 s after health 0; lair units within 0.3 m; `siege_replay` | – |
| City value (`building_value`), peasant and taxer safety stay and exit (PeasantExit 0x4e4cf0, TaxerExit 0x4e39f0), AttackEntity / AttackEntityInZone reactions | done-unverified | [O] missions.md §8.1; `DefData::building_value`, `ai::attack_keeps` | – |
| Mission-scale fights against the game | partial | [R] castle falls: single_03 at 802 s (game 774 s, +3.6 %); single_02 at 1032 s (game 902 s over 4 game runs, +14.5 %, inside tolerance). Castle repairs every 2nd quant [R]; attack swings chain at the clip end [R]; the repair mood cap follows the Home list [O]; sleeping monsters wake only on hits [O+R]; pursuit of plain attacks ends after 10 s [O 0x507f10, 0x5080e0, 0x50c790]; the wolves' target pick and wave pattern match the trace [R]; AttackEntity's keep-or-switch (0x50c4d0, +0x32 flag included) confirmed [R]; the zone reaction radius r [O] (playthrough.md, rounds 5 to 8). Open: single_02's later average fall (rechecked on 8cbd5ff: 1026 s over 12 seeds, +13.8 %); zone fights now have the pursuit limit and `.black_out` [O] (an earlier port with the limit fell at 1211 s): the fall needs rechecking | M |
| Guards fight only in their patrol zone | done-verified | [O+R] guards attack only through PatrolTask's AttackEntityInZone [O 0x526a90, 0x527120; R recording 36960], not through the sight reaction; the patrol zone takes the post's def GuardPoint radii (castles 15 / 20, guard towers 12 / 18, lairs and guilds 20 / 25) [O] (playthrough.md, rounds 7 and 8; missions.md §8.1.1) | – |
| HeroMonster sleep and wake | done-verified | [O+R] sleeping monsters wake only when hit; recording 39156 (single_03 in the real game) (playthrough.md, round 5) | – |

## 3. UI / HUD

Layouts the port opens: `aftermath`, `briefing`, `game_window` (with
`ENTITY_CARD`, `EVENT_LOG_LIST`, `PANEL_hint`, `SCENE_BARS`, `GRAVEYARD`,
`FLAG_LIST`, `panel_party_manager`, `Lord_selection`), `game_msg`,
`msg_system`, `hint`, `profiles`, `campaign_map`, `campaign_select`,
`menu_campaign`, `menu_ingame`, `menu_main`, `menu_single`,
`mission_single`, `save_game`, `load_game`, `quest_log`, `options`,
`lord_transfer`, `loading_scr`, `credits`, `menu_multiplayer`,
`mplayer_lobby_new`, `server_name_popup`, `mult_fraction_new`, plus row
templates (`tmp_ingame_healthbar`/`manabar`, `tmp_list_fraction`, …).
visual-compare.md compares the HUD with frames of the real game (rows
marked [R] below).

| Feature | Status | Evidence | Effort |
|---|---|---|---|
| Main, single-mission and campaign menus; save and load; aftermath | done-unverified | menu.rs, dialogs.rs | – |
| In-game menu (`menu_ingame`) | done-verified | [R] frame, buttons, captions at equal pixel positions (visual-compare.md) | – |
| Build, upgrade, hire and flag panels | done-verified | [R] action panel (castle build buttons, costs), top bar; prices and hires oracle_economy, oracle_hire | – |
| Magic panel (kingdom spells) | done-unverified | hud.rs (GUIMagicPanel exe@0x5c45b0 not used as such); backdrop `spellpanel` width 0x5be220(n) and hidden with no spell (fill 0x5beeb0) [O] | – |
| Selection panel (name, portrait, health bar, gold box, production line) | done-verified | [R] castle panel frame, portrait, health bar, gold box, `#castle_name`, production line only while training (visual-compare.md Fixed 3) | – |
| Selection panel: castle citizens list (`LIST_sitizens`) and `+50` income; the port's stray row of six small slots | done-unverified | citizens and `+N` income done (bpanels.rs, 0x5d6520, money line 0x5d7c30) [O], `+50` green; the six slots were the magic panel backdrop `spellpanel` at its layout width with no spell; the game hides it then (0x5beeb0) [O], gone in the port shot | – |
| Unit and building info card: stats, description, visitors, tenants | done-unverified | hud.md "Entity card"; panels.rs (EntityCardPanel exe@0x5d9d70, fill @0x5da300); no hero card grabbed from the game (Frida fault) | – |
| Info card: backpack, actions, merchandise, perks, tax collector page, lord marks, personal hero names | done-unverified | backpack, actions, merchandise, perks, tax collector page, lord and leader marks done (panels.rs, hud.md "Entity card") [O] | – |
| Building state actions: CheckUpgradeUnitAction, CheckBuildSpellAction, CheckActivateMTowerAction | done-unverified | upgrade-unit action done (Command 61); build-spell and activate-magic-tower buttons and purchase done (Command 62); the warrior guild's `magic_call_to_arms` casts its self summon `Pets cast count` (4) times: three `warrior_student` (cap 3), removed with the action after 30 s (removePets, 0x5657f0 / 0x70d6f0 / 0x4a1d30) [O]; the bought action joins the ActionManager for its `Work time` (0x5657f0 → 0x70d110, removed by 0x5658b0 → 0x70c900): the magic tower shoots `magic_tower_guard_attack` for 225 s, and the `FXName` fx (0x5654b0, no casts) stands at the building meanwhile [O]; test hud `install_spell_and_tower_actions` | S |
| Health and mana bars over units (SceneBars, `m2HpBarsMode`, Alt) | done-unverified | bars.rs (exe@0x5ab3e0, @0x5aac30) | – |
| Selection marker (`selection_unit` decal, `select_building`) | done-verified | [R] castle marker size and corners (visual-compare.md Fixed 1, matched list) | – |
| Hover highlight | not applicable | not a feature of the original: what looked like one is the selection marker [O] (hud.md) | – |
| Building marker as the game's mesh sized by `selection_area` | done-unverified | building marker sized by `selection_area` [O exe@0x476800] | – |
| Tool tips (HintWindow) and the action-button hint panel (HintPanel) | done-unverified | hud.md "Tool tips"; m2-ui hint.rs | – |
| Hint panel timing and slide, entity, perk and zone hints | done-unverified | timing and entity hints done; the panel sizes to its text (0x5c37b0/0x5c32e0); reveal is off in the shipped skin and holdtime is for messages only [O]; tag hints (0x5c4ad0), the perk hint with its `defence_LIST` rows (GUIPerkHint 0x5c8990 -> 0x5c5300) and the zone hint (ZoneName 0x5c6870) [O]; not compared with frames (hud.md) | – |
| Hero list panel (all heroes) | done-unverified | panels.rs (EntityListPanel exe@0x5d19b0) | – |
| Hero list: parties, in-building and goods filters, slide animation | done-unverified | filter, parties, slide and party-member clicks done (hud.md "Hero list"); the in-building and goods filters are no-ops in the original too [O] | – |
| Quest log (`quest_log`, QuestlogWindow, J) | done-verified | [R] frame, lists, title, status and counter labels, tagged-text width and 22 px description lines; two-line quest titles now step by the font's tallest glyph, 23 px (Font+0x28, 0x7c6b80, 0x7e1c00) [O]; rechecked: the wrapped main-quest title in single_01 steps 23 px at 3840x2160 (cap tops 884/907, baselines 896/919) [R, run 57044] | S |
| Quest log counters (remaining tags/days/raws), focus button | done-unverified | questlog.rs (`quest_counter_remain`: tags, days, raws); the focus button has no handler in the game either [O] | – |
| Event log (deaths, builds, upgrades, heroes, research, quests; click to focus) | done-unverified | panels.rs (EventLogPanel exe@0x5cf630) | – |
| Event log: gold income, castle attacked, low treasury, lords, building and hero joins | done-unverified | hud.md "Event log" [O] | – |
| Flag list panel | done-unverified | bpanels.rs `FLAG_LIST` (FlagListPanel 0x728330, fill 0x728440) | – |
| Production queue display and cancel | done-unverified | bpanels.rs `LIST_production` (DeleteProductionRequestUserAction 0x636060), Command 60 CancelProduction; refund at the current price [I] | – |
| Graveyard, party, lord list and Hall of Lords panels | done-unverified | bpanels.rs: `GRAVEYARD` (0x5c9320), `panel_party_manager` (0x5b5ad0), `Lord_selection` (0x5bfc10); the game has no party drag and drop (only item clicks and the no-op PanelDragAction) [O] | – |
| Options window (pages, sliders, counters, presets, Accept/Cancel/Default; volumes, window mode, bar mode, shadow type applied) | done-verified / partial | [R] frame, tabs, sliders, check boxes, buttons; V-sync box greyed; slider track done [R]; backdrop: on opening in game the scene is darkened uniformly to ~0.5 in all channels (half-black veil, as the port) [R, run 57044]; a later frame showed the scene gone (dark gradient), cause not found | S |
| Options the renderer does not use | done-unverified | applied: gamma, vsync, texture filtering, anisotropy, glow, lights quality, texture quality, antialiasing (4× MSAA), refraction; model quality has nothing to act on (no shipped def uses `lod_class`) [O]; FX quality acts only on ps.dll particle_system emitters, which the port does not run [O] (hud.md "Options") | – |
| Profiles window (create, delete, select) | not applicable | the game never shows it: `but_profiles` is hidden and "PROFILES" is referenced only by the window's registration and singleton; there is no first-run flow [O] (hud.md) | – |
| Loading screen (`loading_scr`) | done-unverified | loadscr.rs [O 0x407bd0]: background panels, multiplayer `#uiWaiting`; `#uiLoadCaching` is the wait for xIo's cache thread (0x407e20, event 0x32f1), which the port, reading its paks synchronously, does not have [O] | – |
| Credits (`credits`) | done-unverified | credits window with its scroll (CreditsWindow 0x62ae10) and `/music/credits` (menu.rs) [O] | – |
| Extras menu (`menu_extraz`) | not applicable | the game never opens it [O] | – |
| Message boxes (`game_msg`, `msg_system`), save reminder | done-verified / done-unverified | script boxes are the modal GAME_MSG (msgbox.rs) [R]; SYSTEM_MSG asks the confirm questions (dialogs.rs, mpmenu.rs); save reminder (SaveReminderDialog exe@0x6305d0) done [O] | – |
| Quest banners over entities (EntityQuestBanner) | done-unverified | a no-op as in the shipped data: no `fire` entity [O+I] (hud.md) | – |
| Minimap's own drawing: black unexplored, yellow explored land, building icons, camera trapezoid, signals (MinimapSignal) | done-verified / done-unverified | [R] fog, signs and the camera (hud.md "Minimap", visual-compare.md); pings, zone signs and unit dot colours [O]; the map 10 px inside the panel and the click through it (0x5e0880, 0x5e1270) [O]; the camera edges' colour is a guess | – |
| Scene dimmed under the quest log, menus and message boxes | done-verified | [R] under a message box the port dims to 0.498, the game to 0.50 (visual-compare.md); menus dim through their own layouts | – |
| Lists, scroll bars, edit boxes, progress bars, counters; 3-D portrait | partial | ui.md "Not done"; no 3-D portrait exists in the game's GUI classes or layouts, portraits are textures (hud.md) [O]; progress bar tint is `color` AND `bar_color` [O]; edit boxes: the keys of 0x7cf0f0 and each box's `max_text_length` (chat 140, save name 64, game name and password 16, were 200/60/60) [O], cursor keys, select-all on focus, caret (blink 0.6 s) and selection drawn as 0x7cd2f0 [O]; sideways scroll of a long text (0x7cded0, 0x7ce0a0, 0x7ccae0) and pasting the clipboard (Ctrl+V / Shift+Insert, controls and `#` dropped, 0x7ccb00; the game has no copy) [O] (ui.md "Edit boxes"); ScrollText: the bar drawn and the text narrowed by it (0x795d10, 0x7df3f0), a wheel notch one step of max(step_size, size × step_size / 100) (0x7e0330, 0x7e0120, 0x7dfb20), buttons (press one step toward the end, click size × step_size / 100, no repeat: ScrollSubscriber 0x8d1054, 0x7dfd80, 0x7dff10) and their highlight texture under the mouse, track press and slider drag (0x7dfd80, 0x7e00b0), chats follow new lines (0x795ae0), card tab back to top (0x7959b0) [O, unverified in game; press/click slot order I] (ui.md "ScrollText"); a password box shows a `*` per character (0x7cd2f0, 0x7e2210, 0x7e1ae0) [O]; counters and sliders act on a click of their buttons or track, a counter's label does nothing, counter and slider buttons show their highlight textures under the mouse (0x7b4390, 0x7b3f50, 0x7b4270, 0x7e6b00, 0x7e5600, 0x7e3cc0) [O, slot I] (ui.md "Link aliases, progress bars, sliders and hints", "Edit boxes"); ControlsList (ui.md "Lists"): orientation strategies (0x7aad30), the SYSTEM_SCROLL list's ScrollBar beside it with size items − columns × rows and step `scroll_speed`, moving the rows a line per step (0x7a70c0, 0x7a4e20, 0x7a45c0, 0x7a25a0, 0x7a9320, 0x7a8c60), per-row selection template and the `color_selected` / `color_not_selected` AND on rows (0x7a9c40, 0x7a82d0, 0x7a62a0) [O, unverified in game]; dealing to columns (round `size_columns` columns, or columns of `size_rows` for HORIZONTAL) and the placement that shows all `size_rows` × `size_columns` (0x7ac7a0, 0x7ac320, 0x7ab3d0, 0x640280, 0x7a27a0), line steps with CYCLIC (one column only), `inversed`, `autoscroll` and `autosize` (0x7a2440, 0x8cd7c8, 0x8cd7dc, 0x7a8c60, 0x7a9710, 0x7ad190), `program_selection_only` (0x7a9220) [O, unverified in game; I the wheel over a list's rows reaches its bar]; the wheel over a SYSTEM_SCROLL list in the HUD, dialogs, options and multiplayer menu; the slider truck follows a drag and drops on the nearest option (0x8d1590: 0x7e88f0, 0x7e51a0, 0x7e4e20, 0x7e8910 → 0x7e6540) and an inactive slider shows `sb_button_*_disabled_texture` (0x7e6b00) [O; I drop slot, disabled only while inactive]; left: the prev/next buttons of VERTICAL/HORIZONTAL lists and their wheel | M |
| Keyboard focus, tab order, hot keys, WASD camera | done-unverified | hot keys from GAME_WINDOW's handler 0x626b30: B selects the castle without the camera move, L opens the Hall of Lords list (0x6233f0), R (not a game key) unbound; V and ~ only in the help text [O] (hud.md "Hot keys"); key scroll as M2CameraControl 0x4cb950: arrows with `cam_enableArrows`, WASD with `cam_enableWASD` and GAME_WINDOW on top (0x61f7f0), delay / acceleration / max speed ramp [O]; MENU_INGAME's first button focused as in the game [R]; focus rules traced: the `wants_focus` list in tree order (0x7c0dd0), a press focuses, Tab moves to the next visible and active one, wrapping (0x7942d0 → 0x793e10), `tabOrder` unused [O]; `Window::focus_next` for Tab in the in-game windows; Tab is blocked (+0x84) only while the shop login waits (0x5fdc00) [O] (ui.md "Keyboard focus") | S |
| Panel dragging, UI effects and fades | partial | dragging done as the GUI manager's (0x7942d0, 0x7c04e0; PanelDragAction's execute 0x5b3890 is empty) [O] (ui.md "Dragging"); screen fades are cinema.rs's ScreenFader; GUI component effects are started on every show/hide of a component with `effect_enabled` (0x7bd220 → vt+0x60, a virtual call the xrefs missed) [O]; FADE done on the interface clock, instant in shots and tests; SCROLL_* read (0x7b9500 start, 0x7b8e10 step: `left`/`right`/`top`/`bottom` = k × −size, `align` cleared and put back) [O] but not done: the literal reading moves a shown panel out, so it waits for a real-game check (ui.md "Effects") | S |
| Runtime texts (counters, names, hint text), localized unit names (LocalizeUnitName) | done-unverified | ui.md; `<green>`/`<red>` dropped as the game's text engine does (0x7da1a0) [O, by reading]; hero and tavern personal names with their synced draws (0x568240; hud.md "Personal names"; draw counts consistent with the recorded roll gaps [R]); not yet seen on a real card | S |
| Cursors (GUICursor, programmable cursor, magnet cursor) | done-unverified | the game's bitmap cursor done; magnet cursor done (magnet.rs: box 0x574bb0, tests 0x576a80/0x577cd0/0x577000, filter 0x43add0, order 0x43ad00, sites 0x43af20) [O]; pieces' volumes not tested (the game sends a piece on to its building, 0x5753f0); not compared with a recording (hud.md) | – |
| Game-speed switcher and pause widgets | done-unverified | +/− and Space (GameSpeedSwitcher exe@0x6247e0) | – |
| In-game chat | done-unverified | chat.rs (IngameChatPanel exe@0x5c0b80); hud.md "Multiplayer in the game" | – |
| Micropayment shop (`shop_*` layouts): the 1C online shop, a dead service | missing (deliberate) | exe@0x5fa0b0 | – |

## 4. Missions and campaign

| Feature | Status | Evidence | Effort |
|---|---|---|---|
| Triggers, quests, terms, delays, if/while/for_each | done-verified / done-unverified | [R] quest launches at 0.05 s (game 0.06) and box timings in single_01, single_02, single_03, 12_tradepost (missions.md §8); all 58 missions completable with 0 script errors (playthrough.md); `delay_days` now waits for new-day events (SC_DaysDelay 0x6eb5f0 starts its own counter when reached, 0x7074a0; the counter adds one per event 0x6ad085, 0x707460 [O]), not whole days from the start: single_01's ogre order after a box closed at 38 s is at 135.1 s (game 135.3 s with a box closed at once; the rendering run's OK went in at about 38 s and showed D2 by 183 s [R]), `install_single_01_ogre_order_after_a_late_box`; not verified: polling order, per-quant loop limit, `Random` range | – |
| Spawn (364), Set spawn prog, advisor and message (251+152), music and ambient, gold, diplomacy, fraction, delete | done-unverified | world/script.rs; script-spawned spawners run (08_exp_03, playthrough.md) | – |
| Fog of war script command (reveal) and autofog zones | done-unverified | missions.md §5; world/mstate.rs | – |
| Cut-scenes (`css.play`, 44 css defs) and `camera.linked_trajectory` on screen (cinema.rs: trajectories, HUD hidden, shutter, fader, input lock, skip) | done-unverified | missions.md §5.1; 12_tradepost's cut-scene runs 0.2-9.6 s in the port, not timed in the game; shutter look [I] | – |
| `Waypoint`, `Protect entity`, `Attack entity`, `Go safety building`, spawn programs' AI tasks | done-verified | [R] order times in 4 missions; the ogre's den, leave time and path (missions.md §8) | – |
| `Message box` and `Show Advisor {pause_script}` stop the script until closed | done-verified | [R] 12_tradepost, single_01 (missions.md §8) | – |
| `Experience`, `Unit action`, `Unit perk`, `Health lock`, `Pocket`, `player.regal_artefact`, `Cast spell`, `Link zone`, `Link fx`, `entity.spawn`, `gui.lock_item` | done-unverified | missions.md §5 | – |
| `Unit artefact`, `Unit elixir` | done-unverified | artefact and elixir items exist in the world now (§1 perks row) | – |
| Terms `Check level`, `AI task active`, `Flag exist`, `Invention exist`, `Player spell casted`, tags counter | done-unverified | every script item of every mission is known (`install_every_mission_script_runs`) | – |
| Message box with tutorial video (`{Video …}`, 5 uses) | done-unverified | msgbox.rs plays the clip with its sound (m2-video) | – |
| Map objects as script targets (single_02's `place_temple` tags) | done-unverified | tagged map objects are kept as world entities (`World::load`, world/mod.rs; playthrough.md "Port fixes"; missions.md §8) | – |
| Trees felled under a new building (`BuildingSpawnEffect_WoodCutter`) | done-unverified | exe@0x42f8f0 on event 0x6ad10f (0x54e8b0, spawn path 0x546e00 from notify 7): map trees in the `build_area` box grown by half fall (0x65d850: 3 synced draws for the direction, a 4th for the spin) and fade out over FadeTime 9 s (SoftDeleter 0x744ca0) [O]; ported with the same draws, the felled set saved (STATE_VERSION 26), the fall and fade drawn (gameplay.md §6.8.1); the topple's motion (physics.dll), the hit order and the trunk-point hit are [I]; not compared with the game (single_01's spawned east house stands where the port kept a tree) | S |
| single_01 winnable in live play | done-unverified | buildings are attacked (§1, §2); `install_single_01_destroying_the_houses_wins`; the headless assist run wins, the fair bot loses at 19 game minutes (playthrough.md); no recorded win | S (verify) |
| All 58 missions played headless to a win or loss | done-unverified | playthrough.md (`2d44edb`): `--assist` wins 58/58 (every mission script completable), the fair bot 4/58 (48 losses, 6 time-outs); assist keeps the quest buildings the castle does not sell (03_exp02's towers); bot limits, not port bugs | – |
| Headless playthrough harness (`--autoplay`, `--playthrough`) with desync and save/load checks | done-unverified | autoplay.rs (`autoplay_smoke`, `playthrough_all`); 116 runs (fair 4/58, assist 58/58, `2d44edb`): 0 panics, hangs, desyncs, save/load mismatches, script errors, `Event::Unsupported` (playthrough.md) | – |
| Buildings on place markers (`place_tradepost` permit body) | partial | `probe_fits` takes land under a body-permitting object [I]; a destroyed trade post keeps its site and marker, so it can be rebuilt; open: the game's respawn (TradepostsObserver 0x670430, on entity-deleted 0x32e7 for a tradepost-tagged entity, spawns place_tradepost at its position with SmartSpawn 5 / 10 [O]; what removes the marker when a post is built is not found, so a respawn would double it; the Kingdom Bot's site search 0x672a50 looks for map zones whose id ends in `@<kind>`, not for the marker entity [O]; `tools/oracle/record_tradepost.js` (Delete / Destroy / DoSpawn with backtraces, SmartSpawn arguments) and exec.js `bldhp` are ready for a Kingdom Bot run on 12_trade_posts, not yet run), markers moved to `@` zones (0x430b90) (playthrough.md "Not done"); round E run (12_trade_posts, pid 58312, roundE-tp): with 50000 gold and `m2KingdomAI 1` the Kingdom Bot's site search 0x672a50 returned a site 33 times in 9 game minutes but no trade post or marker was spawned or deleted, so the respawn is still not recorded. Why [O, REA 0x673e00 assembly, 0x4a0af0, 0x4a0b30]: the bot's special-site branch calls its placer callback (KingdomAI+0x18, vt 0x88bc44 slot 1 = 0x4a0b30) without the fill 0x4a0af0 that the normal branch does, so the callback places the last normal pick or, before any, reads through a null kingdom descriptor (+8). Round F run (pid 12956, recordings tradepost-12_trade_posts-12956*): Frida cannot hook the 2-byte `CALL EAX` at 0x674016, so `kaifix` now hooks the MOV at 0x67400b just before it (same ESP and ECX [O, REA instructions]); with 50000 gold, `m2KingdomAI 1` and game speed 16 (speed 4 ran at about 0.2x real time hidden), about 60 game minutes passed with the hook on, but the special branch was never reached (no site search 0x672a50, no fill) and no trade post or marker appeared, so the respawn is still not recorded; why the bot took the branch in round E and not here is open. Next: exec.js `buildat RAW X Y [K]` builds without the bot, through the BuildingUserAction ctor 0x464270 and Game::ApplyUserAction as the placer callback 0x4a0b30 does [O, REA instructions of 0x4a0b30, 0x464270, 0x4b16a0; import names from REA PE imports], so a GO turn can build a trade post on a marker, then `bldhp tradepost 0`, and record build, destroy and respawn with record_tradepost.js. Round G run (pid 49028, `roundG-tp-49028`): the first argument is an eTag, not an xRaw::eId, and the seller is the castle (BuildInZoneAction 0x602120 does the same: player kingdom, 0x4b16a0, castle 0x63e810, zone place 0x43cd20, 0x464270, ApplyUserAction [O, Frida disassembly]); `buildat market -70 60` built a market [R]; `buildat tradepost` at the marker (41.8, -68.9; `places` lists the four place_tradepost markers, two of them 1 m apart at (46.2, 48.8) / (46.7, 47.8)) threw ECommodityNotFound from EntitySeller 0x58a9f0 even 24 game minutes later: the castle's building list (seller +0xe8, commodities by tag at +0x2c) left the trade post out, its prerequisite is `market_1` (shops.set); so the respawn is still not recorded; next: meet `market_1` (or find what it means) and run again; round H (static, REA decompile-all): `market_1` is the market as bought, not upgraded (`name_N` is level N, N - 1 upgrades: the castle has 2 upgrade slots and `castle_3` is used); what hid the trade post is the mission: 12_tradepost.mi's own castle `tradepost` commodity has `quest_helper {quest_id supportcaravan}`, and CommodityQuestHelper::IsAllowed (0x43d420, one of the checks of 0x4ce5c0) passes only when that quest's state +0xc is 1 (Victory) [O]; supportcaravan launches when visitport is won (a player unit in zone `nearport`, circle (75.88, -72.61) r 20) and is won when the `great_caravan` spawned at `c1` reaches `nearcastle`; plan for the next GO turn: exec.js `spawnat hero_warrior player_kingdom 1 75.88 -72.61`, wait for the caravan (protect it with `unithp caravan 1`), then `buildat tradepost 41.8 -68.9`, `bldinfo tradepost`, `bldhp tradepost 0` with record_tradepost.js; exec.js also has `upgrade NAME` (MakeUpgradeAction 0x635a70) and `bldinfo NAME` | S |
| Script `Spawn` of building defs | done-unverified | spawned as buildings keeping their spawner (08_exp_03's `null_spawner` runs) (playthrough.md) | – |
| Campaign flow: map, open levels, completion, briefing | done-unverified | saves.md §5; menu.rs | – |
| Campaign medals: every won level completes with gold (result 3) | done-unverified | [O] 0x62d010 / 0x5a2d00 → CompleteLevel 0x760920; the game computes no silver or bronze | – |
| Level's starting shop | done-unverified | the mission's `upgrades_limitations` `max_up_level` is read by the prerequisite check 0x486aa0 and the upgrade count 0x53bb40 (through 0x53cad0; 0x539b50's two readers) [O]: `World::prereq_reachable` ports 0x486aa0 whole for buildings and heroes — prerequisites no shop sells checked against the buildings' upgrade cap (+0x210), sold ones against the commodity showing (vt+0x38 [I: as m2's building offer]), its max upgrade (+0x408) and the limit, then the recursion into the level's upgrade prerequisites (0x53c6d0 → 0x53ac50, vtable 0x88aaf0 slot 0x1c) and the early return there [O, assembly]; the upgrade button caps by the def's `max_upgrade` when set, else by the limit − 1 (0x53bb40) [O]; `hasStartingShop` is never read by the game | S |
| Carried heroes (lords) between campaign levels, Kingmaker included | done-unverified | LORD_TRANSFER (lords.rs; LordsTransferWindow exe@0x619c90, Open 0x61c7a0, Back 0x61d5e0), `World::commit_lords`, roster in `lords/<campaign>.json` | – |
| Briefing window (`#<level>_name` / `_desc`, Start / Back) | done-unverified | dialogs.rs; test `install_briefing_keys_exist` (52 texts) | – |
| Campaign movies: intro (`s_videoINTRO`), map background (`s_video`), outros (CampaignCompleteInfo/Movies), win and lose movies | done-unverified | menu.rs, moviesound.rs: movies with sound (menu, campaign, outro, message-box clips, aftermath); intermissions have no movie [O] | – |
| Expansion campaigns: content loads under `--expansion N` (exp1 9, exp2 9, exp3 11 levels) | done-unverified | every expansion mission is won with assist (playthrough.md); no end-to-end run of an expansion campaign's flow | S (verify) |
| Monster Kingdom playable monster faction (mks_ buildings) | done-unverified | single player data loads; the MP race choice is carried but, as in the original, never applied [O] (net.md) | – |
| Saves: m2's own saves | done-unverified | saves.md §3; STATE_VERSION 16 (end-screen statistics saved), save/load round-trip tests | – |
| Reading original `.sav` files | partial | origsave.rs (`original_saves_load_and_play`): script threads (nested frames too), items, actions, motivators, research, upgrades, statistics, camera yaw, unit tasks and behaviour (all 20 task kinds in the saves map to port tasks; their parameters beyond the target restart [I]), recruit, invent and rest orders, autofog, music (read and written back), game speed [O, round trip R]; duplicate spawns fixed; `skeleton_base` is bone poses m2 does not draw (not applicable [O]); threads with no template thread at their command (randomizer, message-box waits) written from the script's atom numbers (orignodes.rs, test `orignodes_match_single_01`: every frame of the saves' mission_start, 4houses and 5houses threads [S]; randomizer and 2houses box numbers predicted [I]), outer `delay_days` counters advanced by the days since the load (DaysScriptCounter 0x707570 / 0x707420 / 0x707460 [O]), rest progress advanced by the time since the load (0x442bd0 [O / I]) (saves.md §7.6); open: the predicted numbers checked against a game save, threads inside nested blocks | M |
| Writing original `.sav` files; `sshot.dds` thumbnails | done-verified | origwrite.rs, m2-origsave sshot.rs; behaviour, orders (rest orders of heroes gone out dropped), spawner lists, autofog, speed, music, nested threads, buildings built in play (all parts) and a rendered thumbnail written; [R] the real game loaded 2 port saves, played 2 days and re-saved them | – |

## 5. Audio and video

| Feature | Status | Evidence | Effort |
|---|---|---|---|
| Sound defs, decoders (WAV bit-exact), Miles 3-D falloff, mixer, music playlists | done-verified / done-unverified | audio.md Validation (decode verified, mix not) | – |
| Menu and UI sounds, menu music, mission music and ambient from script | done-unverified | crates/m2/src/audio.rs | – |
| 3-D world sounds: hits, hit cries, frame sounds, building sounds, timed entity sounds, map emitters, player spell sounds | done-verified / done-unverified | [R] map emitters and their timers (`oracle_sound_emitters`, record_sound.js); the rest not in the recorded view (audio.md "World sound") | M (verify) |
| Unit voices (`ask.xml` through the ask manager) | done-unverified | sound.rs; exe@0x680390, @0x67d810 | – |
| Advisor speech for `#id` messages | done-unverified | exe@0x49cdc0 | – |
| World sounds once left out: building doors, chest opening, caravan events, briefing voice, hero skill sounds (`snd_effect.xml`) | done-verified / done-unverified | building doors [R] 40 of 42 (record_sound.js); chest opening, caravan sounds, briefing voice and effect sounds from the trace, placement [I] (audio.md) | – |
| Event-log voices (VoiceNotifier) | not applicable | the original does not voice the event log [O] (audio.md) | – |
| Music driver per frame (action and fallback music) | done-unverified | audio.rs [O] | – |
| Miles inner mix loop, ramps, resampler | done-unverified | audio.md Gaps (read in Round E); [R] sample +0x72c is mss32 0x2114ec63 in every mixer call (12,025 of 12,025), a dispatcher into 96 per-format kernels (table 0x2114ea2b); [O] kernel 0x2114c358 (format 0x23, read through REA seeds) is a plain `acc += s * gain` per side; the gain ramp is 0x2112fe90's 32 frames in 16.16 steps, now ported (test gain_ramps_like_0x2112fe90); [O] the final pass (MIXER_copy 0x2114edff: `>> 11`, saturate) and the filtered resampler (0x2114df8d: interpolation from the frame before, box average when downsampling, step rounded and snapped within 0x83) are ported (tests steps_round_and_snap_to_unity, downsampling_averages_like_0x2114df8d); stereo-source kernels not read, no recorded output compared | M |
| Theora video, bit-exact on all 37 movies | done-verified | video.md Validation | – |
| Menu movie | done-unverified | menu.rs `open_movie` | – |
| Movie sound in the front end; video inside GUI controls (0x63a570) | done-unverified | moviesound.rs: movie sound in the menu, campaign, outros, message-box clips and aftermath | – |

## 6. Rendering and effects

| Feature | Status | Evidence | Effort |
|---|---|---|---|
| Terrain, water, sky, grass, decals, shadows, bloom, camera, map fx | done-verified / done-unverified | rendering.md; [R] the start camera (target 3 cm from the game's); [R] lit colours of ground, grass and buildings within 1 % and building shadow direction (visual-compare.md round 3); sky, bloom and map fx not compared | – |
| Def scale (`{xform scale}`) on scene, units, gear, buildings and obstacles | done-verified | [R] castle size, door, start camera, selection marker (visual-compare.md Fixed 1) | – |
| Nation colours on building pieces (`*nati_*`, Kingdom+0xf4) | done-verified | [R] the player's blue roofs (ev_0c472e80…); simple materials coloured, within 3 % of the game [R] | – |
| Skinned unit models with clips | done-unverified | models.rs | – |
| Dynamic effects: missiles, hit splash, action effects, spell gfx, level-up, building fire and smoke, fx meshes | done-verified / done-unverified | visuals.rs; [R] fires and smoke at their bones on the damaged castle in both; fires growing with damage are not a feature [O 0x547320]; fx mesh colour fixed and the level-up star compared [R]; fx mesh animation [I]; missiles fly the game's ballistic arc [R: 23 flights, within ~1 cm] and stop on their last whole step short of the chest, a track under one step not drawn [O 0x7234d0]; spell gfx traced (`player_spell_gfx` at the cast point, 10 s cap [O 0x5ad350]; `target_gfx` on each target's root [O 0x47f400]) but not compared with real frames | S |
| Hero equipment on the model (ItemsAttachment) and texture modifiers (M2TexModManager) | done-unverified | render/game-fx.md; VisualPatchesManager (exe@0x722280) mesh swaps and Randomizer painters missing | M |
| Unit shadows | done-unverified | models.rs; a real shadow seen [R], no pixel comparison | – |
| Death: corpses, fades, BuildingDeath debris and ruins | done-unverified | corpse fade, ruin fade, falling pieces and `building_broken_parts` dust (render/game-fx.md); the fall is scripted, not rigid-body physics [I]; corpse fade not compared | – |
| Transient building looks: piece fade-in, scaffold fade-out | done-unverified | render/game-fx.md; scaffold materials [R] | – |
| Fog of war fades, one-second entity fade | done-unverified | render/fog.md; oracle_fog checks the explore cells | – |
| Glow post-process, local lights, animated UVs (water scroll), refraction, skeleton-shape particles | done-unverified | glow (luminosity and glow-target sprites), local lights (simplified [I]), UV animation on map entities, units and fx meshes (19 water defs scroll), fx mesh animation frames, fog on fx meshes, the refraction layer (scale 0.05) and building state effects done; local-light shadows not needed (the original has none); not compared with frames | – |
| Animation blending (`anim.inc` blend and pose), `.anm` key flags, AnimatedDoll requests | done-unverified | models.rs (render/game-fx.md) | – |
| Frame captures of the original to compare | done-verified / partial | grab.js + `--shot --camera` (visual-compare.md); [R] level-up, missiles, corpse timing matched, lava scroll roughly matched (lava sits under fog); chimney smoke [R: peasants enter houses from 3.5 s, PEOPLE_INSIDE from the first entry; the port's houses smoke too]; refraction on/off pair in the port (the layer bends the scene behind `lunord_temple_aura`); castle door torches [R: same flames, same place, from the same start camera]; hero card and castle panel not compared yet: 0x6287a0 only fills the selection list; the click (0x576220) then sends 0x6ad0e2, on which the interface (0x625060) opens the card through 0x623b10 [O]; exec.js `select`/`selcastle`/`card` now send it; tried in a real run, the event was sent with 1 item but no card showed [O]. The handler's gates (REA procedure_assembly 0x6256ee..0x6257ae) [O]: 0x5747b0 on DAT_00a12960 with the mode (true drops it: GameWorkspace DAT_00acfc34 +0xd1, or a mode count with 0x628860()+100 ≤ 0); state 4 of GameWindow+0x48 active → 0x4619c0 (no-op); state 2 active or item type 0x100 → dropped; else 0x623b10(item, type, mode==2, entity≠+0xb0, 1), which fills the panel (0x5d8690) when the item's +0xc or entity changed. tools/oracle/record_card.js logs each gate for the next run | S |

## 7. Multiplayer

| Feature | Status | Evidence | Effort |
|---|---|---|---|
| Rooms on MQTT, STUN, hole punching, relay, server browser (m2online-compatible) | done-unverified | net.md; loopback tests | – |
| Lockstep session, state-hash desync detection; World implements `Simulation` | done-unverified | net.md; world tests compare hashes | – |
| Driving the world tick through a session from the game | done-unverified | game.rs, mprun.rs; mp_local.rs (3 processes, 3,600 ticks, same hashes) | – |
| Lobby, room, server-list, faction-select and wait screens | done-unverified | mpmenu.rs, waiting.rs (kick in the lobby and the waiting window); exe@0x5e8620, 0x5ee5d0, 0x5edb90, 0x5f0540; no recording of the original's MP | – |
| Multiplayer missions (12), MP rules (places, flag limit, start gold, no pause, menu and aftermath variants) | done-unverified | world/mp.rs; kick and MP statistics on the end screen done; races are never applied and no team or alliance setting exists in the original either [O]; the host steps the flag-limit counter (15..30, value handler 0x5eaf70 parses its text into 0x9b40e0 [O]) and the clients follow the shared setup (test `install_two_players_through_the_windows`) | S |
| Original LAN and GameSpy states | missing (deliberate: replaced by m2-net) | exe@0x456360, @0x456ad0 | – |
| Sync-restore dialog after a desync | done-unverified | syncdlg.rs; mp_local.rs `a_desync_is_mended_by_a_sync_restore`, `a_refused_sync_restore_ends_the_game`; restored in place, not by a level reload [I]; a leaving host ends the game with `#uiServerDisconnect` as in the original | – |
| Hot-join, reconnect, host migration | not applicable | not in the original [O] (net.md) | – |
| Encrypted traffic, rate limits | done-unverified | net.md "Security": Noise NNpsk0 per link (snow) + Ed25519 ids, ChaCha20-Poly1305 with a replay window, signed announces and lobby notes, rate/flood/size limits in endpoint, relay and lockstep host (limit.rs); m2-net loopback tests (meddling relay, impersonation and flood by a room member, sync restore over encrypted links); mp_local.rs not rerun; not tried over the internet | – |

## 8. Platform, installer, options

| Feature | Status | Evidence | Effort |
|---|---|---|---|
| Install discovery (Steam, GOG, Heroic, Wine), settings, updater, `m2native://` links | done-unverified | distribution.md; m2-launch tests | – |
| Borderless fullscreen with Alt+Enter | done-unverified | main.rs | – |
| Choosing the edition (base or expansion) from a GUI | done-unverified | launcher.rs, like the original's Launcher (Launcher.cpp 0x40e4f0) [O]; `expansion=` in m2native.ini and `--expansion` | – |
| CI and release workflows | done-unverified | ci.yml builds and runs the in-process tests on Windows, Linux (now with libasound2-dev for cpal) and macOS, clippy reported only; release.yml packages m2launch, m2 (added), m2tool, m2view, m2net, m2relay per target with the manifest and SHA256SUMS and uploads them only to a draft pre-release (by hand with `draft`, or on a `v*` tag), never publishing (distribution.md "The workflows"); neither has run yet, no tag | S |
| First release, macOS `.app`, code signing, graphical launcher | missing | MILESTONES M8 | M |
| Resolution, video presets and key bindings kept in the profile | done-unverified | options.rs (`m2_options.set`, `key_bindings`); most quality options now applied (§3) | – |
| Map and mission editor (M2Editor.exe, editor GameStates) | missing (out of scope) | exe GameStateEditor* | – |

---

## Totals

There are 160 rows. A row with two statuses (such as "done-verified /
partial") counts under both (15 rows), so the statuses add up to 175.
"Not applicable" rows describe something the original does not have; they
are counted apart.

| Status | Rows |
|---|---|
| done-verified | 46 |
| done-unverified | 107 |
| partial | 12 |
| missing | 4 |
| not applicable | 6 |

## Change since last survey

Before this update (`e1ff816`, 158 rows): 45 done-verified, 86
done-unverified, 31 partial, 8 missing, 4 not applicable. Now (`2d44edb`,
159 rows): 46 done-verified, 86 done-unverified, 31 partial, 8 missing, 4
not applicable (old → new: 45 → 46, 86 → 86, 31 → 31, 8 → 8, 4 → 4).

* Newly verified against the real game: guards fight only through
  PatrolTask's AttackEntityInZone (0x526a90, 0x527120; recording 36960),
  not on sight, in a patrol zone with their post's def GuardPoint radii
  (castles 15 / 20, guard towers 12 / 18, lairs and guilds 20 / 25).
* Castle falls: single_02 at 1032 s (game 902 s over 4 game runs,
  +14.5 %, inside tolerance; still open), single_03 at 802 s (game 774 s,
  +3.6 %). The wolves' target pick and wave pattern match the trace, and
  AttackEntity's keep-or-switch (0x50c4d0, +0x32 flag included) is
  confirmed [R]; the zone reaction radius is read from the exe [O].
* Playthrough rerun: fair bot 4/58, assist 58/58; 0 panics, hangs,
  desyncs, save/load mismatches and script errors over 116 runs. Assist
  now keeps the quest buildings the castle does not sell (03_exp02).
* 1 more row: guards fight only in their patrol zone (done-verified).

## Top 10 biggest gaps (by what a player notices now)

1. **Battles still run differently.** single_02's castle falls at 1032 s
   (game 902 s over 4 game runs, +14.5 %, inside tolerance, its later
   average fall open); single_03's at 802 s (game 774 s, +3.6 %). Zone
   fights chase without a time limit [I]. The synced random draws
   differ from ~95 s on. AoE actions, summons, taunt, theft and the
   knockback throw are ported (the throw's flight is a fitted model;
   ShooterAbility is dead code in the exe). **Plan:** diff a whole siege run unit by unit for the deaths;
   finish the level-load draws (missions.md §8.2). **Effort:** L.
2. **Magnet cursor.** Done as the game's hover pick (0x575c80); building
   pieces' volumes are not tested and the pick is not compared with a
   recording. **Effort:** S.
3. **Commodity filters.** The version and enabled-flag filter (0x4cf230)
   works; the micropayment list 0x484ae0 uses the states recorded from
   the player's own game (`micropayment.txt` from record_hud.js; ice mage
   guild shown, death knight guild hidden here [R]; hidden without the file); prerequisite visibility (0x43e660) is done. **Effort:** S.
4. **Rendering leftovers.** Missiles end at the chest, the game's one step
   short; the hero card is not compared with the game; the refraction layer
   and building state effects are not compared with frames; FX quality has
   no ps.dll particles to act on. **Effort:** S–M.
5. **Trade posts.** A destroyed trade post can be rebuilt, but the game's
   respawn (0x670430: 10 s delay, 5 s fade [I]) and markers moved to `@`
   zones (0x430b90) are not done. **Effort:** S.
6. **HUD leftovers.** The options grey backdrop and the effect of a
   bought building action (perk and zone hints are done). **Effort:** M in
   total.
7. **Loading original saves.** Other order types, task kinds without a port
   task, threads with no earlier template thread, outer `delay_days` and
   `skeleton_base` are not read; music is not written back. **Effort:** M.
8. **Terrain in the path network.** The map's water and slope regions are
   in (they match the game's but for 0.03 % of the samples), and buildings
   put down in play flatten their `build_area` (0x54e8b0) and re-insert
   the regions there. Left: comparing that with oracle_netedit's 37
   recorded terrain changes, and the drawn land. **Effort:** S.
9. **Emoticons over units.** Done (world/emotion.rs); the icon's
   on-screen size is [I]. **Effort:** -.
10. **Multiplayer leftovers.** Traffic is tagged, not encrypted; no rate
    limits; no recording of the original's MP to compare. **Effort:** M.

Just below the top 10: chest pickup fx; the Miles mix against recorded
output (the loops are ported, not compared); caravan income against a recording; the 3-D audio mix accuracy;
the first public release.
