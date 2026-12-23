# What still separates m2native from Majesty 2

A read-only survey of main at `50e0a14` (2026-12-23) against the original
Majesty 2 Collection (base game and the three expansions). It lists what the
port does and does not do, ranked by how much a player would notice. It
replaces the survey of `ceaaa72`; "Change since last survey" at the end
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
  `crates/m2/src/world/ai.rs::evaluate` (22 of the 33 `TaskKind`s), the
  order tasks in `world/orders.rs`, the HUD's hidden panels
  (`hud.rs` `HIDDEN`: `ENTITY_CARD` until opened, `PANEL_hint`, `GRAVEYARD`,
  `FLAG_LIST`, `panel_party_manager`, `Lord_selection`), the layouts the
  crate names, `Event::Unsupported` sites and each doc's "Not done" list
  (audio.md Gaps, net.md, rendering.md, render/game-fx.md, ui.md, hud.md,
  video.md, visual-compare.md "Remaining", missions.md §8).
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
* **Effort.** Focused agent-days including the REA trace: S ≤ 1, M 2–4,
  L 5–10, XL > 10.

---

## 1. Gameplay (world rules)

The world evaluates 22 of the 33 `TaskKind`s (`world/ai.rs::evaluate`):
RandomWalk, Waiting, Hunting, SearchAdventure, Sleep, Patrol, AttackEntity,
HealEntity, BuffEntity, Theft, CollectLoot, Casting, GoSafetyBuilding(Fear),
Purchase, UndergoTreatment, CollectDuty, PayDuty, the three flag quests and
RepairBuilding. StationaryAttack runs on the tower side (`world/ability.rs`);
WaypointBold/Timid, ProtectEntity and AttackEntityInZone run as orders
(`world/orders.rs`). Guard, GoHome, Pursue, Rotate, UseBuilding and Walk are
not evaluated.

| Feature | Status | Evidence | Effort |
|---|---|---|---|
| Clock, quant, path network, A*, curves, avoidance, obstacles (in-game buildings included), terrain cost | done-verified | simulation.md; m2-sim oracle_tick/movement/avoid/curve/follow/pnet; oracle_netedit (1,442 obstacle inserts, 992 removals) | – |
| Behaviour cadence, motivation, task choice, target allure | done-verified | gameplay.md §8.0 (57,421 cadence draws, 2,242 sorts, 834 hero scores) | – |
| Combat: ComputeHit/ApplyHit, levels, experience, item bonuses, the hero spawn stat roll | done-verified | oracle_combat (956 hits bit for bit), oracle_items (1,873 of 1,895; the rest lack a recorded random block); spawn roll 61 of 61 (simulation.md §4.12), wired in `world/mod.rs` `roll_spawn_stats` | – |
| Economy: duty, taxes, days, income, prices, hiring, repairs, fires, upgrades | done-verified | gameplay.md §8.0 (oracle_duty, oracle_hire, oracle_repair, oracle_economy) | – |
| Bounty flags: attack, protect and explore scores and payouts | done-verified | oracle_targets (1,021 quest scores), oracle_flags (11 protect days, 7 explore rewards) | – |
| Heroes taking flag quests in the world (Attack/Protect/ExploreQuest tasks) | done-unverified | ai.rs `evaluate`, world/quest.rs `best_of`; which quest a hero starts was not recorded (gameplay.md §8.0 "Not reached") | S (verify) |
| Fear flag effect (scare emission, active period) | done-unverified | world/quest.rs `FearFlag`; test `install_fear_flag_scares_and_expires` | – |
| Construction by peasants, building pieces as health rises | done-verified | oracle_repair (6,849 peasant repair amounts), oracle_buildings (19,337 piece calls); the peasant's choice of building is not recorded | – |
| Kingdom spells (magic panel), research, hero mana | done-verified | gameplay.md §6.19; oracle_spells, oracle_mana; `install_research_replay` (4/4 research prices and completions, 840 cost multipliers); `BldMoneyPercentMulti` still `Event::Unsupported` (world/magic.rs:319), regalia not granted | – |
| Hero shopping, potions, weapon and armour upgrades | done-verified | oracle_shop: 289 potions, 43 armour, 41 weapons bought bit for bit with purse and shop account, 12,433 needs orders, 29 drinks (gameplay.md §8.0) | – |
| Guard towers shooting (StationaryAttackTask) | done-verified | world/ability.rs `World::towers`; oracle_abilities (5,035 tower targets, 2,714 retries) | – |
| Heals (HealEntityTask) and buffs (BuffEntityTask), mana spent per action | done-verified | world/ability.rs; oracle_abilities (202 heal hand-overs ≤ 90 %, 18 buffs, 134 mana spends bit for bit) | – |
| AoE heals, summon actions, heal amounts | partial | AoE heals cast single-target, summons never cast, heal amounts not recorded (gameplay.md §8.0) | S |
| Theft (rogues stealing, TheftTask) | done-verified | `theft_target`, `World::steal`; oracle_abilities (14 steals from corpses). Building thefts not recorded; whether a hero-killed corpse keeps its purse is open | S |
| Loot and chests (CollectLootTask, LootPickup, RandomizerLootPickUpStrategy) | done-verified / partial | world/heroes.rs, m2_game::loot; oracle_heroes (share draw, potion draw count, 1 s open→pickup). Weapon, elixir and artefact chest items, pickup fx and fade-out not done | M |
| **Caravans (CaravanBehaviour) and trading-post income** | missing | [O] 0x4e8840 built from `CaravanBehaviour.cpp` (ev_c6673e06…); gameplay.md §7.4.3; `crates/m2` names caravans only as sound event ids (sound.rs:48) | M |
| Parties (PartsBuilder, CastingTask, Party, speed factor, relays) | done-unverified | world/heroes.rs; Commands 41-47; [R] the 0.8 s update cadence and the shuffle of one Kingdom-Bot party (oracle_heroes); the Gather button casts, then fills at random and approves (hud.rs:746, no party window) | S (verify) |
| Graveyard and resurrection | done-unverified | world/heroes.rs (graves, `resurrect`, Command 40); the button and G raise the cheapest dead hero; no resurrection recorded | S (verify) |
| Order tasks: WaypointBold/Timid, ProtectEntity, AttackEntityInZone, GoSafetyBuilding | done-verified | world/orders.rs; [R] single_01's ogre path (216 samples, mean 2.33 m, worst 3.33 m, `install_single_01_ogre_replay`) and order times in 4 missions (missions.md §8). WaypointTimid's reaction [I] | – |
| Guard, UseBuilding, GoHome, Pursue, Rotate tasks | missing | exe@0x517330, @0x50a3e0, @0x527b50, @0x522550; `_ => None` in ai.rs `evaluate`; where UseBuilding parks a unit is not traced (missions.md §8) | M |
| Perks, elixirs, artefacts, enchants (hero items beyond weapon, armour and potions) | partial | perks fold into the cache (world/items.rs `items_changed`, `Unit perk`); actions, artefacts, enchants and elixirs bought are "not modelled" (items.rs:84) though oracle_shop records 94 actions, 37 artefacts, 15 enchants; exe@0x66baf0 PerksStorage | L |
| Hero abilities (`Ability`, `ShooterAbility`) and splash damage (`.splash_hit`, 14 defs) | missing | [O] exe@0x44ebc0; 0x5664f0 SplashHitProperty (ev_c6673e06…); the port draws the `blood_splash` fx only (visuals.rs:54), no area damage | M |
| Knockback (107 defs) | partial | m2-game/src/combat.rs reads it; no knockback in `crates/m2` | S |
| Sensor lists and safety field instead of a fixed sight and 12 m danger | partial | ai.rs:33 "no Sensor extender yet" (m2-game targets/sensor.rs not wired); the safety field is built and rebuilt on its timer (world/quest.rs `quant`, `emit_all`) but only flag-quest scores read it, hiding uses a fixed 12 m (ai.rs:41); units on an order no longer react to sight (missions.md §8) | M |
| Attack targets by allure order (units and buildings) | done-unverified | `ability::attack_target` (par/abilities); the allure scores are verified (oracle_targets), the world's pick is not | – |
| Single generator for behaviour and task draws | partial | the port still draws task internals from `World::task_rng` (19 uses in world/) | M |
| Emotions and emoticons (EmotionsManager, `.emotiocons` 33 defs) | missing | [O] 0x4ed860 (ev_c6673e06…); the `show_emotions` option is stored only (optionswin.rs:85) | S |
| Jailer and sewers (rat spawns) | partial | m2-game guards/jailer.rs, sewers.rs; the world only counts sewers for spawns (world/spawn.rs:68) | S |
| Terrain regions in the path network (water, steep slopes) | partial | water is kept out of destinations; oracle_netedit recorded 37 terrain changes the world does not make | M |
| Commodity version and mission filters (0x4cf230); temple and market items in panels | partial | build.rs:10 names the filter but does not apply it; temple and market items show greyed | M |
| Static scene after a map building is destroyed or upgraded | partial | destroyed map buildings: static draws hidden and the ruin drawn (game.rs `hide_ruins`, models.rs:113); upgrades of map buildings (castle) keep their model | S |
| Hall of Lords and lords: summon a lord | done-unverified | m2_game::lords (roster of 28, prices), World `commit_lords`/`set_lords`/`summon_lord` (Command 48); no lord list window (§3) | – |
| Kingdom bot (`m2KingdomAI`, console only) | partial | m2-game guards/kingdom_ai.rs not wired; never runs in shipped play (gameplay.md §6.16) | S |

## 2. AI opponents and monsters

| Feature | Status | Evidence | Effort |
|---|---|---|---|
| Lairs and monster spawning (lair and city executors, place finder) | done-verified | oracle_finder (21 requests, 2,998 place tests) | – |
| Monster roaming, hunting, attacking units and buildings | done-unverified | world/fight.rs, ability.rs | – |
| Scripted rival "castles": spawn programs, `Set spawn prog` (858 uses), `Update spawner` | done-verified / partial | [R] single_02's first three attack groups at 245.05, 290.10, 335.15 s (game 245.07 and every ~45 s), sizes 4, 4, 4; the port's spawner fires every 45.05 s (f32 timer one quant late), later groups smaller (missions.md §8) | S |
| Scripted attacks on the player (`Attack entity`, 34 uses; `Waypoint`, 84) | done-verified | [R] single_01 at 135.15 s (game 135.32): Waypoint 1, Attack-zone 6; single_03 Waypoints at 450.05 (game 450.1) (missions.md §8); world/orders.rs | – |
| Scripted protection (`Protect entity`, 106 uses) | done-verified / partial | [R] single_01 (45.15 s, game 45.14), 12_tradepost (101.1/151.1/201.1, game 101.18/151.21/201.26); single_02's temple guards get no order: their targets are `place_temple` map objects the port does not make entities | S |
| `Update behaviour` (everyday behaviour switch, 18 uses) | done-unverified | missions.md §5 | – |
| Monster healers, casters and summons | partial | heal and buff targets are class-independent (ability.rs); summons and AoE casts are not done (§1) | (in §1) |
| Mission-scale fights against the game | partial | [R] single_03's castle falls at 418 s in the port, 747.6 s in the game; single_02's later groups are smaller (missions.md §8) | M |

## 3. UI / HUD

Layouts the port opens: `aftermath`, `briefing`, `game_window` (with
`ENTITY_CARD`, `EVENT_LOG_LIST`, `PANEL_hint`, `SCENE_BARS`), `game_msg`,
`msg_system`, `hint`, `profiles`, `campaign_map`, `campaign_select`,
`menu_campaign`, `menu_ingame`, `menu_main`, `menu_single`,
`mission_single`, `save_game`, `load_game`, `quest_log`, `options`,
`lord_transfer`, `menu_multiplayer`, `mplayer_lobby_new`,
`server_name_popup`, `mult_fraction_new`, plus row templates
(`tmp_ingame_healthbar`/`manabar`, `tmp_list_fraction`, …).
visual-compare.md compared 7 scenes with the real game: 6 differences
fixed, 14 elements matched, 12 left (rows marked [R] below).

| Feature | Status | Evidence | Effort |
|---|---|---|---|
| Main, single-mission and campaign menus; save and load; aftermath | done-unverified | menu.rs, dialogs.rs | – |
| In-game menu (`menu_ingame`) | done-verified | [R] frame, buttons, captions at equal pixel positions (visual-compare.md) | – |
| Build, upgrade, hire and flag panels | done-verified | [R] action panel (castle build buttons, costs), top bar; prices and hires oracle_economy, oracle_hire | – |
| Magic panel (kingdom spells) | done-unverified | hud.rs (GUIMagicPanel exe@0x5c45b0 not used as such) | – |
| Selection panel (name, portrait, health bar, gold box, production line) | done-verified | [R] castle panel frame, portrait, health bar, gold box, `#castle_name`, production line only while training (visual-compare.md Fixed 3) | – |
| Selection panel: castle citizens list (`LIST_sitizens`) and `+50` income; the port's stray row of six small slots | missing | [R] visual-compare.md "Remaining" | S |
| Unit and building info card: stats, description, visitors, tenants | done-unverified | hud.md "Entity card"; panels.rs (EntityCardPanel exe@0x5d9d70, fill @0x5da300); no hero card grabbed from the game (Frida fault) | – |
| Info card: backpack, actions, merchandise, perks, tax collector page, lord marks, personal hero names | missing | hud.md "Entity card" Not done; exe@0x5da300 | M |
| Health and mana bars over units (SceneBars, `m2HpBarsMode`, Alt) | done-unverified | bars.rs (exe@0x5ab3e0, @0x5aac30) | – |
| Selection marker (`selection_unit` decal, `select_building`) | done-verified | [R] castle marker size and corners (visual-compare.md Fixed 1, matched list) | – |
| Hover highlight; building marker as the game's mesh sized by `selection_area` | missing | selection.rs:15 (no `selection_area`); exe@0x476800 | S |
| Tool tips (HintWindow) and the action-button hint panel (HintPanel) | done-unverified | hud.md "Tool tips"; m2-ui hint.rs | – |
| Hint panel timing and slide, entity, perk and zone hints | missing | hud.md; exe@0x5c4dd0, @0x5c45b0, @0x5c5e80 | S |
| Hero list panel (all heroes) | done-unverified | panels.rs (EntityListPanel exe@0x5d19b0) | – |
| Hero list: parties, in-building and goods filters, slide animation | missing | hud.md "Hero list"; exe@0x5d1300 | S |
| Quest log (`quest_log`, QuestlogWindow, J) | done-verified / partial | [R] frame, lists, title, status and counter labels, tagged-text width and 22 px description lines; two-line quest titles use 17 px lines in the port, 22 in the game [R] | S |
| Quest log counters (remaining tags/days/raws), focus button | missing | questlog.rs:117 leaves `quest_counter_remain` empty | S |
| Event log (deaths, builds, upgrades, heroes, research, quests; click to focus) | done-unverified | panels.rs (EventLogPanel exe@0x5cf630) | – |
| Event log: gold income, castle attacked, low treasury, lords | missing | hud.md "Event log" | S |
| Flag list panel | missing | `FLAG_LIST` hidden (hud.rs:21); exe@0x728330 | S |
| Production queue display and cancel | partial | the queue shows while training (hud.rs:706); no DeleteProductionRequestUserAction (exe@0x5b06b0) | S |
| Graveyard, party, lord list and Hall of Lords panels | missing | `GRAVEYARD`, `panel_party_manager`, `Lord_selection` hidden (hud.rs:21); exe@0x5c9320, @0x4619e0; buttons act without a window | M |
| Options window (pages, sliders, counters, presets, Accept/Cancel/Default; volumes, window mode, bar mode, shadow type applied) | done-verified / partial | [R] frame, tabs, sliders, check boxes, buttons; [R] differences: V-sync box not greyed, no dark slider track, no grey backdrop | S |
| Options the renderer does not use: gamma, texture quality/filtering, anisotropy, antialiasing, lights, FX/model quality, glow, refraction, vsync; startup videos, emotions, auto pause | missing | hud.md "Options" | M |
| Profiles window (create, delete, select) | partial | layout opened; ProfileWindow exe@0x60be70 actions not handled | S |
| Loading screen (`loading_scr`) | missing | [O] 0x407bd0 opens `LOADING_SCR` (ev_c6673e06…); the port keeps the menu up while loading (main.rs `Screen::Loading`) | S |
| Credits / Extras (`credits`, `menu_extraz`) | missing | exe@0x62ab60; not named in crates/m2 | S |
| Message boxes (`game_msg`, `msg_system`), save reminder | partial | script boxes are the modal GAME_MSG (msgbox.rs) [R]; SYSTEM_MSG asks the confirm questions (dialogs.rs:330, mpmenu.rs:224); SaveReminderDialog exe@0x6305d0 missing | S |
| Quest banners over entities (EntityQuestBanner) | missing | exe@0x489720 | S |
| Minimap's own drawing: black unexplored, yellow explored land, building icons, camera trapezoid, signals (MinimapSignal) | partial | [R] the port draws the terrain image with dots (visual-compare.md); frame and four buttons matched [R]; exe@0x4d9040 | S |
| Scene dimmed under the quest log and menus | missing | [R] visual-compare.md | S |
| Lists, scroll bars, edit boxes, progress bars, counters; 3-D portrait | partial | ui.md "Not done" | M |
| Keyboard focus, tab order, hot keys, WASD camera | partial | hot keys as the game's fixed set (hud.md "Hot keys"); no keyboard focus: the game highlights MENU_INGAME's first button [R] | S |
| Panel dragging, UI effects and fades | missing | ui.md; PanelDragAction | S |
| Runtime texts (counters, names, hint text), localized unit names (LocalizeUnitName) | partial | ui.md; the card shows the class name | S |
| Cursors (GUICursor, programmable cursor, magnet cursor) | missing | no game cursor in crates/m2 (the system cursor is used); console `m2MagnetCursor*` | S |
| Game-speed switcher and pause widgets | done-unverified | +/− and Space (GameSpeedSwitcher exe@0x6247e0) | – |
| In-game chat | missing | net.md "Not done yet" (the lobby has its room chat); exe@0x5c0b80 IngameChatPanel | S |
| Micropayment shop (`shop_*` layouts): the 1C online shop, a dead service | missing (deliberate) | exe@0x5fa0b0 | – |

## 4. Missions and campaign

| Feature | Status | Evidence | Effort |
|---|---|---|---|
| Triggers, quests, terms, delays, if/while/for_each | done-verified / done-unverified | [R] quest launches at 0.05 s (game 0.06) and box timings in single_01, single_02, single_03, 12_tradepost (missions.md §8); not verified: polling order, per-quant loop limit, `Random` range | – |
| Spawn (364), Set spawn prog, advisor and message (251+152), music and ambient, gold, diplomacy, fraction, delete | done-unverified | world/script.rs | – |
| Fog of war script command (reveal) and autofog zones | done-unverified | missions.md §5; world/mstate.rs | – |
| Cut-scenes (`css.play`, 44 css defs) and `camera.linked_trajectory` on screen (cinema.rs: trajectories, HUD hidden, shutter, fader, input lock, skip) | done-unverified | missions.md §5.1; 12_tradepost's cut-scene runs 0.2-9.6 s in the port, not timed in the game; shutter look [I] | – |
| `Waypoint`, `Protect entity`, `Attack entity`, `Go safety building`, spawn programs' AI tasks | done-verified | [R] order times in 4 missions; the ogre's den, leave time and path (missions.md §8) | – |
| `Message box` and `Show Advisor {pause_script}` stop the script until closed | done-verified | [R] 12_tradepost, single_01 (missions.md §8) | – |
| `Experience`, `Unit action`, `Unit perk`, `Health lock`, `Pocket`, `player.regal_artefact`, `Cast spell`, `Link zone`, `Link fx`, `entity.spawn`, `gui.lock_item` | done-unverified | missions.md §5 | – |
| `Unit artefact`, `Unit elixir` | partial | kept per entity; no artefact or elixir items in the world | S |
| Terms `Check level`, `AI task active`, `Flag exist`, `Invention exist`, `Player spell casted`, tags counter | done-unverified | every script item of every mission is known (`install_every_mission_script_runs`) | – |
| Message box with tutorial video (`{Video …}`, 5 uses) | missing | msgbox.rs plays none; m2-video can decode them | S |
| Map objects as script targets (single_02's `place_temple` tags) | missing | [R] missions.md §8: the port makes only gameplay buildings and units entities | S |
| single_01 winnable in live play | done-unverified | buildings are attackable (play.md "Fights"); no recorded win; missions.md §8's last bullet still says otherwise | S (verify) |
| All 58 missions played headless to a win or loss | missing | no regression run; only script coverage (`install_every_mission_script_runs`) | M |
| Campaign flow: map, open levels, completion, briefing | done-unverified | saves.md §5; menu.rs | – |
| Campaign medals: every won level completes with gold (result 3) | done-unverified | [O] 0x62d010 / 0x5a2d00 → CompleteLevel 0x760920; the game computes no silver or bronze | – |
| Level's starting shop | partial | the mission's `upgrades_limitations` cap upgrades [I]; `hasStartingShop` is never read by the game | S |
| Carried heroes (lords) between campaign levels, Kingmaker included | done-unverified | LORD_TRANSFER (lords.rs; LordsTransferWindow exe@0x619c90, Open 0x61c7a0, Back 0x61d5e0), `World::commit_lords`, roster in `lords/<campaign>.json` | – |
| Briefing window (`#<level>_name` / `_desc`, Start / Back) | done-unverified | dialogs.rs; test `install_briefing_keys_exist` (52 texts) | – |
| Campaign movies: intro (`s_videoINTRO`), map background (`s_video`), outros (CampaignCompleteInfo/Movies) | partial | menu.rs; when the game plays the outro is [I]; movie sound is not played (menu.rs never feeds m2-video's audio to the mixer) | S |
| Expansion campaigns: content loads under `--expansion N` (exp1 9, exp2 9, exp3 11 levels) | done-unverified | no end-to-end run of an expansion campaign | M (verify) |
| Monster Kingdom playable monster faction (mks_ buildings) | done-unverified / missing | single player data loads; the MP race select (SelectRaceMonster) is carried in the lobby but not applied (net.md) | M |
| Saves: m2's own saves | done-unverified | saves.md §3; STATE_VERSION 13, save/load round-trip tests | – |
| Reading original `.sav` files | partial | saves.md §7.5: script threads, tasks, orders, items, spells and stats are not read | M |
| Writing original `.sav` files; `sshot.dds` thumbnails | missing | saves.md §6 | M |

## 5. Audio and video

| Feature | Status | Evidence | Effort |
|---|---|---|---|
| Sound defs, decoders (WAV bit-exact), Miles 3-D falloff, mixer, music playlists | done-verified / done-unverified | audio.md Validation (decode verified, mix not) | – |
| Menu and UI sounds, menu music, mission music and ambient from script | done-unverified | crates/m2/src/audio.rs | – |
| 3-D world sounds: hits, hit cries, frame sounds, building sounds, timed entity sounds, map emitters, player spell sounds | done-verified / done-unverified | [R] map emitters and their timers (`oracle_sound_emitters`, record_sound.js); the rest not in the recorded view (audio.md "World sound") | M (verify) |
| Unit voices (`ask.xml` through the ask manager) | done-unverified | sound.rs; exe@0x680390, @0x67d810 | – |
| Advisor speech for `#id` messages | done-unverified | exe@0x49cdc0 | – |
| World sound left out: building doors, chest opening, caravan events, event-log voices (VoiceNotifier), hero skill sounds (`snd_effect.xml`) | missing | audio.md Gaps | M |
| Music driver per frame (action and fallback music) | partial | audio.md Gaps | S |
| Miles inner mix loop, ramps, resampler | partial | audio.md Gaps (approximated) | M |
| Theora video, bit-exact on all 37 movies | done-verified | video.md Validation | – |
| Menu movie | done-unverified | menu.rs `open_movie` | – |
| Movie sound in the front end; video inside GUI controls (0x63a570) | missing | menu.rs plays pictures only; video.md "Not done" | S |

## 6. Rendering and effects

| Feature | Status | Evidence | Effort |
|---|---|---|---|
| Terrain, water, sky, grass, decals, shadows, bloom, camera, map fx | done-unverified | rendering.md; [R] the start camera (target 3 cm from the game's) but no colour comparison | M (verify) |
| Def scale (`{xform scale}`) on scene, units, gear, buildings and obstacles | done-verified | [R] castle size, door, start camera, selection marker (visual-compare.md Fixed 1) | – |
| Nation colours on building pieces (`*nati_*`, Kingdom+0xf4) | done-verified / partial | [R] the player's blue roofs (ev_0c472e80…); single_01's mage guild roof is blue in the game, the map kingdom's colour in the port [R] | S |
| Skinned unit models with clips | done-unverified | models.rs | – |
| Dynamic effects: missiles, hit splash, action effects, spell gfx, level-up, building fire and smoke | done-unverified | visuals.rs; [R] fires and smoke appear at their bones, but the real castle at 20-30 % burns larger (not compared at equal health); no missile frames grabbed | M (verify) |
| Hero equipment on the model (ItemsAttachment) and texture modifiers (M2TexModManager) | done-unverified | render/game-fx.md; VisualPatchesManager (exe@0x722280) mesh swaps and Randomizer painters missing | M |
| Unit shadows | missing | models are handed over as dynamic geometry without a shadow pass (models.rs) | S |
| Death: corpses, fades, BuildingDeath debris and ruins | partial | ruins drawn (models.rs:113); `building_broken_parts` debris not played (render/game-fx.md) | M |
| Transient building looks: piece fade-in, scaffold fade-out | partial | rendering.md "Not done yet" | S |
| Fog of war fades, one-second entity fade | partial | render/fog.md; oracle_fog checks the explore cells | S |
| Glow post-process, local lights, animated UVs (water scroll), refraction, skeleton-shape particles | missing | rendering.md "Not done yet" | M |
| Animation blending (`anim.inc` blend and pose), `.anm` key flags, AnimatedDoll requests | partial | MILESTONES M2; exe@0x42b9b0 | M |
| Frame captures of the original to compare | partial | grab.js + `--shot --camera` (visual-compare.md: 7 scenes); no hero card, missile, terrain colour or filtering comparison | M |

## 7. Multiplayer

| Feature | Status | Evidence | Effort |
|---|---|---|---|
| Rooms on MQTT, STUN, hole punching, relay, server browser (m2online-compatible) | done-unverified | net.md; loopback tests | – |
| Lockstep session, state-hash desync detection; World implements `Simulation` | done-unverified | net.md; world tests compare hashes | – |
| Driving the world tick through a session from the game | done-unverified | game.rs, mprun.rs; mp_local.rs (3 processes, 3,600 ticks, same hashes) | – |
| Lobby, room, server-list, faction-select and wait screens | done-unverified | mpmenu.rs; exe@0x5e8620, 0x5ee5d0, 0x5edb90, 0x5f0540; no recording of the original's MP | – |
| Multiplayer missions (12), MP rules (places, flag limit, start gold, no pause, menu and aftermath variants) | partial | world/mp.rs; races and teams carried but not applied, no kick, flag counter not editable, MP statistics not filled (net.md) | M |
| Original LAN and GameSpy states | missing (deliberate: replaced by m2-net) | exe@0x456360, @0x456ad0 | – |
| Hot-join, reconnect, host migration, sync-restore dialog | missing | net.md | L |
| Encrypted traffic, rate limits | missing | net.md | M |

## 8. Platform, installer, options

| Feature | Status | Evidence | Effort |
|---|---|---|---|
| Install discovery (Steam, GOG, Heroic, Wine), settings, updater, `m2native://` links | done-unverified | distribution.md; m2-launch tests | – |
| Borderless fullscreen with Alt+Enter | done-unverified | main.rs | – |
| Choosing the edition (base or expansion) from a GUI | partial | `expansion=` in m2native.ini and `--expansion`; no GUI | S |
| CI and release workflows | partial | .github/workflows committed, release never run; no tag | S |
| First release, macOS `.app`, code signing, graphical launcher | missing | MILESTONES M8 | M |
| Resolution, video presets and key bindings kept in the profile | done-unverified | options.rs (`m2_options.set`, `key_bindings`); gamma and the quality options are stored, not applied (§3) | – |
| Map and mission editor (M2Editor.exe, editor GameStates) | missing (out of scope) | exe GameStateEditor* | – |

---

## Totals

There are 143 rows. A row with two statuses (such as "done-verified /
partial") counts under both, so the statuses add up to 153.

| Status | Rows |
|---|---|
| done-verified | 31 |
| done-unverified | 47 |
| partial | 39 |
| missing | 36 |

## Change since last survey

The last survey (`ceaaa72`) had 122 rows: 8 done-verified, 24
done-unverified, 30 partial, 63 missing. Now (`50e0a14`, 143 rows): 31
done-verified, 47 done-unverified, 39 partial, 36 missing (old → new:
8 → 31, 24 → 47, 30 → 39, 63 → 36). The old counts are those of the
first survey; later merges edited its rows but not its totals or top 10.

* Newly verified against the real game: hero shopping and potions
  (oracle_shop), spells, mana and research (oracle_spells, oracle_mana,
  research replay), towers, heals, buffs and theft (oracle_abilities), loot
  draws (oracle_heroes), construction (oracle_repair), script order and
  quest timings in four missions and the ogre's path (missions.md §8), and
  seven HUD scenes (visual-compare.md: in-game menu, options, quest log,
  selection panel and marker, action panel, def scale, nation colours).
* Newly done: abilities, towers, heal, buff, theft, loot, parties,
  graveyard, lords and Hall of Lords (logic), scripted orders, cut-scenes on
  screen, modal message boxes, campaign briefing, medals and lord transfer,
  campaign movies (pictures), effects and equipment visuals, world sound,
  HUD panels and bars, the options window, multiplayer from the game.
* 21 more rows net (old rows were split or merged: the two lord-transfer
  rows are one, the order tasks are split from the idle ones), many
  from the recordings: heroes taking flag quests, AoE heals and summons,
  mission-scale fights, the in-game
  menu, the selection panel, castle citizens and stray slots, scene
  dimming, map objects as script targets, an all-missions regression, def
  scale, nation colours, movie sound.

## Top 10 biggest gaps (by what a player notices now)

1. **Panels behind greyed-out buttons.** The graveyard, party, Hall of
   Lords lord list and flag list buttons act without a window (`hud.rs`
   `HIDDEN`); the hero card has no backpack, actions, perks or personal
   names; the production queue cannot be cancelled. The logic underneath
   (parties, resurrection, lords) works.
   * **Plan:** trace GraveyardPanel (exe@0x5c9320), the party manager
     (exe@0x4619e0), Lord_selection and the flag list (exe@0x728330); fill
     the card pages from exe@0x5da300; add DeleteProductionRequestUserAction
     (exe@0x5b06b0). **Effort:** M.
2. **Battles play out differently.** single_03's castle falls at 418 s in
   the port and 747.6 s in the game; single_02's later attack groups are
   smaller (missions.md §8). Splash damage, knockback, hero abilities, AoE
   heals and summons are missing, and units see by a fixed radius instead
   of the Sensor lists and the safety field.
   * **Plan:** record a whole single_03 run with record_combat.js and
     record_tasks.js and diff unit by unit; port SplashHitProperty
     (0x5664f0), ShooterAbility (exe@0x44ebc0), knockback and the sensor.
     **Effort:** L.
3. **The minimap and screen dressing.** The real minimap is black where
   unexplored with yellow explored land, building icons and a camera
   trapezoid; the port shows the terrain image with dots. The game dims the
   scene under menus and the quest log, shows a loading screen
   (`LOADING_SCR`, 0x407bd0) and its own cursor; the port does none of
   these (visual-compare.md). **Effort:** M.
4. **Hero items beyond weapon, armour and potions.** Heroes buy actions,
   artefacts and enchants in the game (oracle_shop: 94, 37, 15), but the
   world does not model them; elixirs, chest items, `Unit artefact` and
   `Unit elixir` too. **Plan:** PerksStorage (exe@0x66baf0) and the item
   blocks of gameplay.md §7.5.7; extend oracle_items to them. **Effort:** L.
5. **Caravans and the trading post.** CaravanBehaviour (0x4e8840) is not
   ported, so trading posts earn nothing from caravans and their sounds
   never play. **Effort:** M.
6. **Missing rendering features.** No unit shadows, no glow or local lights,
   no animated water UVs, no building debris, no fades of fog, pieces or
   scaffolds; the renderer ignores gamma and the quality options.
   **Effort:** M–L.
7. **Movie sound and tutorial videos.** Campaign intros and outros play
   silent; message boxes with `{Video …}` and videos inside GUI controls do
   not play. **Effort:** S–M.
8. **World sound left out.** Building doors, chest opening, caravan events,
   event-log voices and hero skill sounds; only map emitters are checked
   against the game. **Effort:** M.
9. **Multiplayer: what is left.** Races and teams are not applied, no kick,
   no in-game chat, no MP statistics, no hot-join or host migration, and no
   recording of the original's MP to compare. **Effort:** M–L.
10. **Smaller HUD behaviour.** Quest log counters and focus button, event
    log gold/castle-attacked/low-treasury entries, hint panel timing and
    entity hints, hero list parties and filters, keyboard focus, quest
    banners, emoticons, hover highlight, the profiles window, credits.
    **Effort:** M in total.

Just below the top 10: writing original saves; a headless run of all 58
missions and the expansion campaigns to a result; the single generator
for task draws; the 3-D audio mix accuracy; the first public release.
