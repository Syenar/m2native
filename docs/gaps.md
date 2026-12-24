# What still separates m2native from Majesty 2

A read-only survey of main at `717d240` (2026-12-23) against the original
Majesty 2 Collection (base game and the three expansions). It lists what the
port does and does not do, ranked by how much a player would notice. It
updates the survey of `ac0735b` with this round's merges; "Change since last survey" at the end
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
| Loot and chests (CollectLootTask, LootPickup, RandomizerLootPickUpStrategy) | done-verified / partial | world/heroes.rs, m2_game::loot; oracle_heroes (share draw, potion draw count, 1 s open→pickup); weapon, elixir and artefact chest items done-unverified (`install_chests_give_elixirs_artefacts_and_weapons`); pickup fx and fade-out not done | S |
| Caravans (CaravanBehaviour) and trading-post income | done-unverified | world/caravan.rs; test `install_caravan_pays_its_distance_money`; gameplay.md §7.4.3; [O] 0x4e8840. record_items.js records caravan income (0x4e8d70) but no income was recorded yet | S (verify) |
| Parties (PartsBuilder, CastingTask, Party, speed factor, relays) | done-unverified | world/heroes.rs; Commands 41-47; [R] the 0.8 s update cadence and the shuffle of one Kingdom-Bot party (oracle_heroes); party window in bpanels.rs (§3) | S (verify) |
| Graveyard and resurrection | done-unverified | world/heroes.rs (graves, `resurrect`, Command 40); graveyard window in bpanels.rs (§3); no resurrection recorded | S (verify) |
| Order tasks: WaypointBold/Timid, ProtectEntity, AttackEntityInZone, GoSafetyBuilding | done-verified | world/orders.rs; [R] single_01's ogre path (216 samples, mean 2.33 m, worst 3.33 m, `install_single_01_ogre_replay`) and order times in 4 missions (missions.md §8). WaypointTimid's reaction [I] | – |
| Guard, UseBuilding, GoHome, Pursue, Rotate tasks | done-unverified | GoHome evaluated (ai.rs, ctor 0x510dd0 only in the hero and hero-monster golem groups: an order) [O]; Guard, Pursue and UseBuilding run only as sub-tasks in the game [O ev_6b6295f6…] and are modelled inside Patrol, AttackEntity and the visits (gameplay.md); where UseBuilding parks a unit inside is not traced [I] | – |
| Perks, elixirs, artefacts, enchants (hero items beyond weapon, armour and potions) | done-verified | gameplay.md §7.5.7; [R] purchase choices `oracle_perk_items` (94 actions, 37 artefacts, 15 enchants); [R] elixir drinking, artefact and enchant activation, weapon perks on hits `oracle_perk_use` (record_items.js: 7/7, 8/8, 9/9, 23/23); test `install_perk_items` | – |
| Hit splash (`.splash_hit`, 14 defs) | done-unverified | a hit fx, not area damage [O 0x5664f0 SplashHitProperty]; render/game-fx.md "Hit splash" | – |
| Hero abilities (`Ability`, `ShooterAbility`) | missing | [O] exe@0x44ebc0 | M |
| Knockback (107 defs) | partial | m2-game/src/combat.rs reads it; the physics flight is deferred [I] | S |
| Sensor lists and safety field instead of a fixed sight and 12 m danger | done-unverified | the reflexes use the safety field [O]; units on an order no longer react to sight (missions.md §8); the peasants' GoSafetyBuilding evaluate still uses 12 m [I] | S |
| Attack targets by allure order (units and buildings) | done-unverified | `ability::attack_target` (allure order, [O]); AttackEntityInZone and WaypointBold zone picks by allure (`ability::zone_target`), dropped past the external radius; [R] targets-single_02-25544: the best-scored candidate is later hit in 220 of 316 zone batches (missions.md §8.1) | – |
| Single generator for behaviour and task draws | partial | building piece draws now made; place finder 1932 = 1932 draws; missing the level-load draws (pnet BSP, grass, render), PassageCost, animation pick, fx variants (missions.md §8.2); single_03 at ~95 s: game counter 111327, port 13182 | M |
| Emotions and emoticons (EmotionsManager, `.emotiocons` 33 defs) | missing | not ported; cosmetic only, nothing in the game reads them [O 0x4ed860]; the `show_emotions` option is stored only | S |
| Jailer and sewers (rat spawns) | done-unverified / partial | jailer: world/jailer.rs, test `install_jailer_rehomes_heroes_in_the_castle` [O; I occupant order and free slots]; sewers: the world only counts them for spawns (world/spawn.rs) | S |
| Terrain regions in the path network (water, steep slopes) | partial | water is kept out of destinations; oracle_netedit recorded 37 terrain changes the world does not make | M |
| Commodity version and mission filters (0x4cf230); temple and market items in panels | partial | build.rs names the filter but does not apply it; temple and market items show greyed | M |
| Static scene after a map building is damaged, destroyed or upgraded | partial | destroyed map buildings: static draws hidden and the ruin drawn; damaged map buildings drop their static model for pieces and lose broken ones (render/game-fx.md "Damaged map buildings") [R], the castle loses fewer than in the game; upgrades of map buildings (castle) keep their model | S |
| Hall of Lords and lords: summon a lord | done-unverified | m2_game::lords (roster of 28, prices), World `commit_lords`/`set_lords`/`summon_lord` (Command 48); Lord_selection window (§3) | – |
| Kingdom bot (`m2KingdomAI`, console only) | partial | m2-game guards/kingdom_ai.rs not wired; never runs in shipped play (gameplay.md §6.16) | S |

## 2. AI opponents and monsters

| Feature | Status | Evidence | Effort |
|---|---|---|---|
| Lairs and monster spawning (lair and city executors, place finder) | done-verified | oracle_finder (21 requests, 2,998 place tests) | – |
| Monster roaming, hunting, attacking units and buildings | done-unverified | world/fight.rs, ability.rs; buildings are attacked in allure order (§1), monsters on zone orders turn to houses and the castle when no unit is in the zone [R missions.md §8.1] | – |
| Scripted rival "castles": spawn programs, `Set spawn prog` (858 uses), `Update spawner` | done-verified / partial | [R] single_02's first three attack groups at 245.05, 290.10, 335.15 s (game 245.07 and every ~45 s), sizes 4, 4, 4; the port's spawner fires every 45.05 s (f32 timer one quant late), later groups smaller (missions.md §8) | S |
| Scripted attacks on the player (`Attack entity`, 34 uses; `Waypoint`, 84) | done-verified | [R] single_01 at 135.15 s (game 135.32): Waypoint 1, Attack-zone 6; single_03 Waypoints at 450.05 (game 450.1) (missions.md §8); world/orders.rs | – |
| Scripted protection (`Protect entity`, 106 uses) | done-verified / done-unverified | [R] single_01 (45.15 s, game 45.14), 12_tradepost (101.1/151.1/201.1, game 101.18/151.21/201.26); single_02's temple guards now get their two orders (tagged map objects are entities, §4), not re-timed against the game | – |
| `Update behaviour` (everyday behaviour switch, 18 uses) | done-unverified | missions.md §5 | – |
| Monster healers, casters and summons | partial | heal and buff targets are class-independent (ability.rs); summons and AoE casts are not done (§1) | (in §1) |
| Siege rules: spawned monster levels (Level::SetLevel 0x56a820), death-to-gone times (UnitDeath phases, `corpse_ms`), destroyed buildings removed after 14 s and houses rebuilt, lair exits of door-less lairs | done-verified | [O+R] missions.md §8.1: 14 monster kinds at the game's levels; dead-to-gone medians within one quant (skeleton 30.5/30.57 s, guard 4.27/4.37, peasants 7.44/7.37 and 4.46/4.37); houses and castle gone 14.0 s after health 0; lair units within 0.3 m; `siege_replay` | – |
| City value (`building_value`), peasant and taxer safety stay and exit (PeasantExit 0x4e4cf0, TaxerExit 0x4e39f0), AttackEntity / AttackEntityInZone reactions | done-unverified | [O] missions.md §8.1; `DefData::building_value`, `ai::attack_keeps` | – |
| Mission-scale fights against the game | partial | [R] siege recordings (missions.md §8.1): the game's single_03 and single_02 castles fall at ~813 and ~833 s; the port's now stand past 15 minutes (before: 418 s). Open: the port's town units outlive the game's (11 left at 14 min, game 0), so monsters seldom reach the castle; synced draws differ (§1); late damage | M |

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
| Magic panel (kingdom spells) | done-unverified | hud.rs (GUIMagicPanel exe@0x5c45b0 not used as such) | – |
| Selection panel (name, portrait, health bar, gold box, production line) | done-verified | [R] castle panel frame, portrait, health bar, gold box, `#castle_name`, production line only while training (visual-compare.md Fixed 3) | – |
| Selection panel: castle citizens list (`LIST_sitizens`) and `+50` income; the port's stray row of six small slots | partial | citizens and `+N` income done (bpanels.rs, 0x5d6520, money line 0x5d7c30) [O], `+50` not green yet; the stray slots remain [R] (visual-compare.md) | S |
| Unit and building info card: stats, description, visitors, tenants | done-unverified | hud.md "Entity card"; panels.rs (EntityCardPanel exe@0x5d9d70, fill @0x5da300); no hero card grabbed from the game (Frida fault) | – |
| Info card: backpack, actions, merchandise, perks, tax collector page, lord marks, personal hero names | partial | backpack, actions, merchandise, perks, tax collector page done (panels.rs, hud.md "Entity card") [O]; lord/leader marks not done | S |
| Health and mana bars over units (SceneBars, `m2HpBarsMode`, Alt) | done-unverified | bars.rs (exe@0x5ab3e0, @0x5aac30) | – |
| Selection marker (`selection_unit` decal, `select_building`) | done-verified | [R] castle marker size and corners (visual-compare.md Fixed 1, matched list) | – |
| Hover highlight | not applicable | not a feature of the original: what looked like one is the selection marker [O] (hud.md) | – |
| Building marker as the game's mesh sized by `selection_area` | missing | selection.rs:15 (no `selection_area`); exe@0x476800 | S |
| Tool tips (HintWindow) and the action-button hint panel (HintPanel) | done-unverified | hud.md "Tool tips"; m2-ui hint.rs | – |
| Hint panel timing and slide, entity, perk and zone hints | partial | timing and entity hints done; the panel sizes to its text (0x5c37b0/0x5c32e0); reveal is off in the shipped skin and holdtime is for messages only [O]; perk and zone hints open | S |
| Hero list panel (all heroes) | done-unverified | panels.rs (EntityListPanel exe@0x5d19b0) | – |
| Hero list: parties, in-building and goods filters, slide animation | done-unverified | filter, parties, slide and party-member clicks done (hud.md "Hero list"); the in-building and goods filters are no-ops in the original too [O] | – |
| Quest log (`quest_log`, QuestlogWindow, J) | done-verified / partial | [R] frame, lists, title, status and counter labels, tagged-text width and 22 px description lines; two-line quest titles use 17 px lines in the port, 22 in the game [R] | S |
| Quest log counters (remaining tags/days/raws), focus button | done-unverified | questlog.rs (`quest_counter_remain`: tags, days, raws); the focus button has no handler in the game either [O] | – |
| Event log (deaths, builds, upgrades, heroes, research, quests; click to focus) | done-unverified | panels.rs (EventLogPanel exe@0x5cf630) | – |
| Event log: gold income, castle attacked, low treasury, lords, building and hero joins | done-unverified | hud.md "Event log" [O] | – |
| Flag list panel | done-unverified | bpanels.rs `FLAG_LIST` (FlagListPanel 0x728330, fill 0x728440) | – |
| Production queue display and cancel | done-unverified | bpanels.rs `LIST_production` (DeleteProductionRequestUserAction 0x636060), Command 60 CancelProduction; refund at the current price [I] | – |
| Graveyard, party, lord list and Hall of Lords panels | done-unverified | bpanels.rs: `GRAVEYARD` (0x5c9320), `panel_party_manager` (0x5b5ad0), `Lord_selection` (0x5bfc10); party drag-and-drop not done | S |
| Options window (pages, sliders, counters, presets, Accept/Cancel/Default; volumes, window mode, bar mode, shadow type applied) | done-verified / partial | [R] frame, tabs, sliders, check boxes, buttons; V-sync box greyed; slider track done [R]; no grey backdrop | S |
| Options the renderer does not use | partial | applied: gamma, vsync, texture filtering, anisotropy, glow, lights quality, texture quality; open: antialiasing, model quality (no LOD classes), FX quality (ps.dll), refraction (hud.md "Options") | M |
| Profiles window (create, delete, select) | partial | layout opened; not wired in the game's menu either (`but_profiles` hidden, window only in the game's first-run flow) [O]; the port has no first-run profile flow (hud.md) | S |
| Loading screen (`loading_scr`) | partial | loadscr.rs [O 0x407bd0]: background panels, multiplayer `#uiWaiting`; `#uiLoadCaching` not shown (the port has no cache step) | S |
| Credits / Extras (`credits`, `menu_extraz`) | partial | credits window with its scroll (CreditsWindow 0x62ae10) and `/music/credits` (menu.rs) [O]; `menu_extraz` not opened | S |
| Message boxes (`game_msg`, `msg_system`), save reminder | partial | script boxes are the modal GAME_MSG (msgbox.rs) [R]; SYSTEM_MSG asks the confirm questions (dialogs.rs, mpmenu.rs); SaveReminderDialog exe@0x6305d0 missing | S |
| Quest banners over entities (EntityQuestBanner) | done-unverified | a no-op as in the shipped data: no `fire` entity [O+I] (hud.md) | – |
| Minimap's own drawing: black unexplored, yellow explored land, building icons, camera trapezoid, signals (MinimapSignal) | done-verified / done-unverified | [R] fog, signs and the camera (hud.md "Minimap", visual-compare.md); pings, zone signs and unit dot colours [O]; the camera edges' colour is a guess | – |
| Scene dimmed under the quest log, menus and message boxes | missing | [R] the real scene is 0.50 of the port's under a message box (visual-compare.md) | S |
| Lists, scroll bars, edit boxes, progress bars, counters; 3-D portrait | partial | ui.md "Not done"; progress bar tint is `color` AND `bar_color` [O] | M |
| Keyboard focus, tab order, hot keys, WASD camera | partial | hot keys as the game's fixed set (hud.md "Hot keys"); MENU_INGAME's first button focused as in the game [R]; no general focus or tab order | S |
| Panel dragging, UI effects and fades | missing | ui.md; PanelDragAction | S |
| Runtime texts (counters, names, hint text), localized unit names (LocalizeUnitName) | partial | ui.md; `<green>`/`<red>` dropped as the game's text engine does (0x7da1a0) [O, by reading] | S |
| Cursors (GUICursor, programmable cursor, magnet cursor) | missing | no game cursor in crates/m2 (the system cursor is used); console `m2MagnetCursor*` | S |
| Game-speed switcher and pause widgets | done-unverified | +/− and Space (GameSpeedSwitcher exe@0x6247e0) | – |
| In-game chat | done-unverified | chat.rs (IngameChatPanel exe@0x5c0b80); hud.md "Multiplayer in the game" | – |
| Micropayment shop (`shop_*` layouts): the 1C online shop, a dead service | missing (deliberate) | exe@0x5fa0b0 | – |

## 4. Missions and campaign

| Feature | Status | Evidence | Effort |
|---|---|---|---|
| Triggers, quests, terms, delays, if/while/for_each | done-verified / done-unverified | [R] quest launches at 0.05 s (game 0.06) and box timings in single_01, single_02, single_03, 12_tradepost (missions.md §8); all 58 missions completable with 0 script errors (playthrough.md); not verified: polling order, per-quant loop limit, `Random` range | – |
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
| single_01 winnable in live play | done-unverified | buildings are attacked (§1, §2); `install_single_01_destroying_the_houses_wins`; the headless assist run wins, the fair bot loses at 19 game minutes (playthrough.md); no recorded win | S (verify) |
| All 58 missions played headless to a win or loss | done-unverified | playthrough.md: `--assist` wins 58/58, the fair bot 3/58 (44 losses, 11 time-outs); bot limits, not port bugs | – |
| Headless playthrough harness (`--autoplay`, `--playthrough`) with desync and save/load checks | done-unverified | autoplay.rs (`autoplay_smoke`, `playthrough_all`); 116 runs: 0 panics, hangs, desyncs, save/load mismatches, `Event::Unsupported` (playthrough.md) | – |
| Buildings on place markers (`place_tradepost` permit body) | partial | `probe_fits` takes land under a body-permitting object [I]; open: a destroyed trade post's marker put back (TradepostsObserver 0x670430), markers moved to `@` zones (0x430b90) (playthrough.md "Not done") | S |
| Script `Spawn` of building defs | partial | created as units keeping their spawner (08_exp_03's `null_spawner` runs); a full building spawn is not done (playthrough.md) | S |
| Campaign flow: map, open levels, completion, briefing | done-unverified | saves.md §5; menu.rs | – |
| Campaign medals: every won level completes with gold (result 3) | done-unverified | [O] 0x62d010 / 0x5a2d00 → CompleteLevel 0x760920; the game computes no silver or bronze | – |
| Level's starting shop | partial | the mission's `upgrades_limitations` cap upgrades [I]; `hasStartingShop` is never read by the game | S |
| Carried heroes (lords) between campaign levels, Kingmaker included | done-unverified | LORD_TRANSFER (lords.rs; LordsTransferWindow exe@0x619c90, Open 0x61c7a0, Back 0x61d5e0), `World::commit_lords`, roster in `lords/<campaign>.json` | – |
| Briefing window (`#<level>_name` / `_desc`, Start / Back) | done-unverified | dialogs.rs; test `install_briefing_keys_exist` (52 texts) | – |
| Campaign movies: intro (`s_videoINTRO`), map background (`s_video`), outros (CampaignCompleteInfo/Movies), win and lose movies | done-unverified | menu.rs, moviesound.rs: movies with sound (menu, campaign, outro, message-box clips, aftermath); intermissions have no movie [O] | – |
| Expansion campaigns: content loads under `--expansion N` (exp1 9, exp2 9, exp3 11 levels) | done-unverified | every expansion mission is won with assist (playthrough.md); no end-to-end run of an expansion campaign's flow | S (verify) |
| Monster Kingdom playable monster faction (mks_ buildings) | done-unverified | single player data loads; the MP race choice is carried but, as in the original, never applied [O] (net.md) | – |
| Saves: m2's own saves | done-unverified | saves.md §3; STATE_VERSION 16 (end-screen statistics saved), save/load round-trip tests | – |
| Reading original `.sav` files | partial | origsave.rs (`original_saves_load_and_play`): script threads, items, actions, motivators, research, upgrades, statistics, camera yaw [O, round trip R]; open: tasks and behaviour, production orders, music storer, autofog zones, game speed, threads in nested frames; home occupants not counted, so units spawn twice after a load (saves.md §7) | M |
| Writing original `.sav` files; `sshot.dds` thumbnails | done-verified | origwrite.rs, m2-origsave sshot.rs; [R] the real game loaded the port's saves, played and re-saved them (3 runs); the thumbnail is the mission image scaled; buildings built in play are written as the root only | – |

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
| Miles inner mix loop, ramps, resampler | partial | audio.md Gaps (approximated) | M |
| Theora video, bit-exact on all 37 movies | done-verified | video.md Validation | – |
| Menu movie | done-unverified | menu.rs `open_movie` | – |
| Movie sound in the front end; video inside GUI controls (0x63a570) | done-unverified | moviesound.rs: movie sound in the menu, campaign, outros, message-box clips and aftermath | – |

## 6. Rendering and effects

| Feature | Status | Evidence | Effort |
|---|---|---|---|
| Terrain, water, sky, grass, decals, shadows, bloom, camera, map fx | done-verified / done-unverified | rendering.md; [R] the start camera (target 3 cm from the game's); [R] lit colours of ground, grass and buildings within 1 % and building shadow direction (visual-compare.md round 3); sky, bloom and map fx not compared | – |
| Def scale (`{xform scale}`) on scene, units, gear, buildings and obstacles | done-verified | [R] castle size, door, start camera, selection marker (visual-compare.md Fixed 1) | – |
| Nation colours on building pieces (`*nati_*`, Kingdom+0xf4) | done-verified / partial | [R] the player's blue roofs (ev_0c472e80…); single_01's mage guild roof is blue in the game, grey in the port [R] | S |
| Skinned unit models with clips | done-unverified | models.rs | – |
| Dynamic effects: missiles, hit splash, action effects, spell gfx, level-up, building fire and smoke, fx meshes | done-unverified | visuals.rs; [R] fires and smoke at their bones on the damaged castle in both; fires growing with damage are not a feature [O 0x547320]; fx meshes in bind pose (`hero_levelup` star, heal_base); level-up glow and missiles not compared | M (verify) |
| Hero equipment on the model (ItemsAttachment) and texture modifiers (M2TexModManager) | done-unverified | render/game-fx.md; VisualPatchesManager (exe@0x722280) mesh swaps and Randomizer painters missing | M |
| Unit shadows | done-unverified | models.rs; a real shadow seen [R], no pixel comparison | – |
| Death: corpses, fades, BuildingDeath debris and ruins | done-unverified | corpse fade, ruin fade, falling pieces and `building_broken_parts` dust (render/game-fx.md); the fall is scripted, not rigid-body physics [I]; corpse fade not compared | – |
| Transient building looks: piece fade-in, scaffold fade-out | done-unverified | render/game-fx.md; scaffold materials [R] | – |
| Fog of war fades, one-second entity fade | done-unverified | render/fog.md; oracle_fog checks the explore cells | – |
| Glow post-process, local lights, animated UVs (water scroll), refraction, skeleton-shape particles | partial | glow (luminosity and glow-target sprites), local lights (simplified [I]), UV animation on map entities, units and fx meshes (19 water defs scroll) done; open: refraction, local-light shadows, building light views, fx mesh animation frames | M |
| Animation blending (`anim.inc` blend and pose), `.anm` key flags, AnimatedDoll requests | done-unverified | models.rs (render/game-fx.md) | – |
| Frame captures of the original to compare | partial | grab.js + `--shot --camera` (visual-compare.md, 3 rounds); not compared: hero card, missiles, level-up glow, corpse fade, lava | M |

## 7. Multiplayer

| Feature | Status | Evidence | Effort |
|---|---|---|---|
| Rooms on MQTT, STUN, hole punching, relay, server browser (m2online-compatible) | done-unverified | net.md; loopback tests | – |
| Lockstep session, state-hash desync detection; World implements `Simulation` | done-unverified | net.md; world tests compare hashes | – |
| Driving the world tick through a session from the game | done-unverified | game.rs, mprun.rs; mp_local.rs (3 processes, 3,600 ticks, same hashes) | – |
| Lobby, room, server-list, faction-select and wait screens | done-unverified | mpmenu.rs, waiting.rs (kick in the lobby and the waiting window); exe@0x5e8620, 0x5ee5d0, 0x5edb90, 0x5f0540; no recording of the original's MP | – |
| Multiplayer missions (12), MP rules (places, flag limit, start gold, no pause, menu and aftermath variants) | partial | world/mp.rs; kick and MP statistics on the end screen done; races are never applied and no team or alliance setting exists in the original either [O]; the flag counter is shown, not edited (net.md) | S |
| Original LAN and GameSpy states | missing (deliberate: replaced by m2-net) | exe@0x456360, @0x456ad0 | – |
| Sync-restore dialog after a desync | done-unverified | syncdlg.rs; mp_local.rs `a_desync_is_mended_by_a_sync_restore`, `a_refused_sync_restore_ends_the_game`; restored in place, not by a level reload [I]; a leaving host ends the game with `#uiServerDisconnect` as in the original | – |
| Hot-join, reconnect, host migration | not applicable | not in the original [O] (net.md) | – |
| Encrypted traffic, rate limits | missing | net.md | M |

## 8. Platform, installer, options

| Feature | Status | Evidence | Effort |
|---|---|---|---|
| Install discovery (Steam, GOG, Heroic, Wine), settings, updater, `m2native://` links | done-unverified | distribution.md; m2-launch tests | – |
| Borderless fullscreen with Alt+Enter | done-unverified | main.rs | – |
| Choosing the edition (base or expansion) from a GUI | done-unverified | launcher.rs, like the original's Launcher (Launcher.cpp 0x40e4f0) [O]; `expansion=` in m2native.ini and `--expansion` | – |
| CI and release workflows | partial | .github/workflows committed, release never run; no tag | S |
| First release, macOS `.app`, code signing, graphical launcher | missing | MILESTONES M8 | M |
| Resolution, video presets and key bindings kept in the profile | done-unverified | options.rs (`m2_options.set`, `key_bindings`); most quality options now applied (§3) | – |
| Map and mission editor (M2Editor.exe, editor GameStates) | missing (out of scope) | exe GameStateEditor* | – |

---

## Totals

There are 152 rows. A row with two statuses (such as "done-verified /
partial") counts under both (13 rows), so the statuses add up to 165.
"Not applicable" rows describe something the original does not have; they
are counted apart.

| Status | Rows |
|---|---|
| done-verified | 37 |
| done-unverified | 79 |
| partial | 35 |
| missing | 11 |
| not applicable | 3 |

## Change since last survey

Before this update (`ac0735b`, 143 rows): 31 done-verified, 47
done-unverified, 39 partial, 36 missing. Now (`717d240`, 152 rows): 37
done-verified, 79 done-unverified, 35 partial, 11 missing, 3 not
applicable (old → new: 31 → 37, 47 → 79, 39 → 35, 36 → 11).

* Newly verified against the real game: hero items (perk purchases,
  elixir drinking, artefacts, enchants, weapon perks: oracle_perk_items,
  oracle_perk_use), siege rules (monster levels, death-to-gone times,
  building removal, lair exits: missions.md §8.1), building door sounds,
  writing original saves the real game loads, the minimap's fog, signs and
  camera, the options slider track, terrain and building colours.
* Newly done: caravans, jailer, GoHome, the safety field, the hit splash,
  chest items, `Unit artefact`/`Unit elixir`; the HUD's building windows
  (graveyard, party, Hall of Lords, flag list, production cancel), the
  card's pages, castle citizens, quest counters, event-log rows, hero-list
  parties and slide, loading screen, credits, in-game chat; tutorial videos,
  movie sound, world sounds, the music driver; unit shadows, fades, glow,
  local lights, UV animation, animation blending; the sync restore; the
  edition chooser; tagged map objects as script targets; all 58 missions
  completable headless.
* Not applicable (the original lacks them): a hover highlight, event-log
  voices, hot-join/reconnect/host migration.
* 9 more rows: split (hit splash / abilities, hover highlight / building
  marker, world sounds / event-log voices, sync restore / hot-join) and new
  (siege rules ×2, playthrough harness, buildings on place markers, script
  spawn of buildings).

## Top 10 biggest gaps (by what a player notices now)

1. **Battles still run differently.** The game's castles fall to the
   monsters alone at ~813 and ~833 s (single_03, single_02); the port's
   stand past 15 minutes because its town units outlive the game's, and
   the synced random draws differ from ~95 s on. Hero abilities
   (ShooterAbility), AoE heals, summons and the knockback flight are
   missing. **Plan:** diff a whole siege run unit by unit for the deaths;
   finish the level-load draws (missions.md §8.2); port ShooterAbility
   (exe@0x44ebc0). **Effort:** L.
2. **No dimming and no game cursor.** The real game dims the scene to half
   under message boxes, menus and the quest log [R]; the port does not, and
   it shows the system cursor instead of GUICursor; no panel dragging or UI
   fades. **Effort:** S–M.
3. **Greyed temple and market items.** The commodity and mission filters
   (0x4cf230) are not applied, so temple and market items show greyed.
   **Effort:** M.
4. **Rendering leftovers.** No refraction, local-light shadows, building
   light views or fx mesh animation frames; antialiasing, model and FX
   quality are ignored; the mage guild roof is grey (blue in the game) and
   the damaged castle breaks fewer pieces. **Effort:** M.
5. **Map buildings and trade posts.** An upgraded map castle keeps its old
   model; a destroyed trade post's marker is not put back (0x670430);
   script-spawned building defs become units, not buildings. **Effort:** S–M.
6. **HUD leftovers.** Lord marks on the card, perk and zone hints, the
   options grey backdrop, party drag-and-drop, the save reminder, the
   extras menu, the game's building marker mesh (`selection_area`), the
   six stray slots and the white `+50`. **Effort:** M in total.
7. **Loading original saves.** Tasks, production orders, music, autofog
   zones and game speed are not read, and units spawn twice after a load.
   **Effort:** M.
8. **Terrain in the path network.** 37 terrain changes recorded by
   oracle_netedit (water, slopes) are not made, so units can walk where the
   game's do not. **Effort:** M.
9. **Emoticons over units.** EmotionsManager (0x4ed860) is not ported;
   cosmetic only. **Effort:** S.
10. **Multiplayer leftovers.** Traffic is tagged, not encrypted; no rate
    limits; the flag counter cannot be edited; no recording of the
    original's MP to compare. **Effort:** M.

Just below the top 10: chest pickup fx; the peasants' 12 m safety
evaluate; caravan income against a recording; the 3-D audio mix accuracy;
the first public release.
