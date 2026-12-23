# What still separates m2native from Majesty 2

A read-only survey of main at `ceaaa72` (2026-12-23) against the original
Majesty 2 Collection (base game and the three expansions). It lists what the
port does not do yet, ranked by how much a player would notice. Nothing here
was run in the original game.

## How this was made

* **The original's features.** The inventory comes from REA's `decompile-all`
  output of `Majesty2.exe`: 1,851 RTTI-named vftables, 174 `xConsole::eAtom_*`
  console commands, and 321 `Game::TriggerSystem` classes. It also uses the
  game data: 7,371 `.def` files (97 node types, from `m2tool extenders`), 103 UI
  layouts, and the trigger scripts of all 58 `.mi` missions. The script commands
  were counted over every mission of the base game and the three expansions.
* **Evidence ids.** `exe@0xADDR` means the function in the REA decompile-all
  output of Majesty2.exe that installs that class's vftable. That output has
  evidence id `ev_9aafb6b411f7bd09c1e4f4b31e51c855a5c83c6e4214b91b5f92cf9f66ac2f97`,
  and the decompile reported 0 failed functions. The other modules have their own
  evidence ids:

  | Module | Evidence id |
  |---|---|
  | ui.dll | `ev_91d084dc…71cb` |
  | scene.dll | `ev_8570f4d5…4196` |
  | audio.dll | `ev_f5a05236…b9f9db` |
  | video.dll | `ev_30eab760…26cb` |

  File paths point to the port.
* **The port.** Sources checked: `crates/*`, the docs' "Not done" sections,
  `Event::Unsupported` sites, the task evaluator in
  `crates/m2/src/world/ai.rs::evaluate`, the menu dispatcher in
  `crates/m2/src/menu.rs::action`, and which layouts or classes the code names.
  `docs/play.md` is partly out of date: later merges added building obstacles,
  spells, research, items and flag quests. The commits were taken over that page
  where they disagree.
* **Status.**
  * **missing:** nothing in the port does it.
  * **partial:** some of it works, or it is ported in `m2-game` but the running
    world (`crates/m2`) does not use it.
  * **done-unverified:** ported from the static trace only.
  * **done-verified:** checked bit for bit against recordings of the running
    game (`docs/gameplay.md` §8.0, `docs/simulation.md`), or against the
    original decoder.
* **Effort.** The estimate is in focused agent-days and includes the REA trace:
  S ≤ 1, M 2–4, L 5–10, XL > 10.

Some branches were still running when this survey was taken: `par/blocking`,
`par/combat2`, `par/confirm`, `par/shop-oracle` and `par/spells-oracle`. Their
results are not counted here.

---

## 1. Gameplay (world rules)

The 33 `TaskKind`s are in `crates/m2-game/src/tasks/framework.rs`. The running
world evaluates 20 of them (`world/ai.rs::evaluate`, `_ => None`; HealEntity,
BuffEntity and Theft added by par/abilities, StationaryAttack runs on the tower
side in `world/ability.rs`). Target choice follows the allure order (5.1).

| Feature | Status | Evidence | Effort |
|---|---|---|---|
| Clock, quant, path network, A*, curves, avoidance, obstacles, terrain cost | done-verified | docs/simulation.md; m2-sim oracle tests | – |
| Behaviour cadence, motivation, task choice, target allure | done-verified | gameplay.md §8.0 (57k cadence draws, 2,242 sorts, 834 hero scores) | – |
| Combat: ComputeHit/ApplyHit, levels, experience, item bonuses | done-verified | m2-game tests/oracle_combat.rs, oracle_items.rs (1,873 hits) | – |
| Economy: duty, taxes, days, income, prices, hiring, repairs, fires, upgrades | done-verified | gameplay.md §8.0 (oracle_duty, oracle_hire, oracle_repair) | – |
| Bounty flags: attack, protect and explore scores and payouts | done-verified | gameplay.md §8.0 (1,021 quest scores) | – |
| Fear flag effect | partial | play.md: only its cost is charged | S |
| Construction by peasants, building pieces as health rises | done-unverified | world/build.rs; m2-game building | – |
| Kingdom spells (magic panel), research, hero mana | done; research and cost multipliers verified | gameplay.md §6.19; world/magic.rs (BldMoneyPercentMulti → Unsupported); `install_research_replay`: 4/4 research prices and completions within a quant, 840 recorded cost multipliers | – |
| Hero shopping, potions, weapon and armour upgrades | done-unverified | gameplay.md §7.5.3–7.5.5 (no purchase recording) | M (verify) |
| Guard towers shooting (StationaryAttackTask) | done-verified | world/ability.rs `World::towers`; gameplay.md 4.3.5; oracle_abilities (5,035 tower targets = first living enemy of the gather, 2,714 retries ≥ 0.8 s) | – |
| Heals (HealEntityTask) and buffs (BuffEntityTask) with help/buff UnitActions, mana spent per action | done-verified (rules) | world/ability.rs, ai.rs `Body::Cast`; oracle_abilities (202 heal hand-overs ≤ 90 %, 18 buffs, 134 mana spends bit-exact); AoE heals cast single-target, summons not cast. CastingTask is the tavern party casting (needs parties, below) | S (AoE, summons) |
| Theft (rogues stealing, TheftTask) | done-verified (rules) | world/ability.rs `theft_target`, `World::steal`; oracle_abilities: 14 recorded steals, all from corpses, one GiveMoney each. Whether a corpse killed by a hero keeps its purse is open (the port empties it into the killer) | S |
| Loot and chests (CollectLootTask, LootPickup, RandomizerLootPickUpStrategy) | done-verified (rules), partial (items) | world/heroes.rs, m2_game::loot; gameplay.md §6.20; oracle_heroes (share draw, potion draw count, 1 s open→pickup matched). Weapon, elixir and artefact chest items, the pickup fx draws, the facing test and the fade-out visuals are not carried out | M |
| **Caravans (CaravanBehaviour) and trading-post income** | missing | exe@0x4e8840; 5 defs; gameplay.md §7.4.3; no `caravan` in crates/m2 | M |
| Parties (PartsBuilder, CastingTask, Party, speed factor, relays) | done-unverified | world/heroes.rs; gameplay.md §6.20; Commands 41-47; the HUD's Gather button casts then fills at random and approves. [R] the 0.8 s update cadence and the shuffle match one recorded Kingdom-Bot party (oracle_heroes). No party panel | M (panel) |
| Graveyard and resurrection | done-unverified | world/heroes.rs (graves, `resurrect`, Command 40); the button and the G key raise the cheapest dead hero. No graveyard panel; no resurrection recorded yet | S (panel) |
| Guard points, ProtectEntity, AttackEntityInZone, Guard, UseBuilding, GoHome, Pursue tasks | missing / partial | exe@0x517330, @0x50a3e0, @0x527b50, @0x522550; not evaluated in ai.rs | M |
| Waypoint tasks (WaypointBold/Timid): scripted unit movement | missing | exe@0x524a20; also script `Waypoint` (84 uses) | M |
| Perks, elixirs, artefacts, enchants (hero items beyond weapon, armour and potions) | partial | gameplay.md §7.5.7 [U]; exe@0x66baf0 PerksStorage | L |
| Hero abilities (`Ability`, `ShooterAbility`) and splash damage (`.splash_hit`, 14 defs) | missing | exe@0x44ebc0, @0x5664f0; no `splash` in crates | M |
| Knockback (107 defs) | partial | m2-game/src/combat.rs reads it; world has no knockback | S |
| Sensor lists and safety field instead of a fixed sight and 12 m danger | partial | play.md "Not yet"; m2-game targets/sensor.rs and safety.rs not wired. The sensor sends no notify 0x4a (its one sender is Death 0x43a420); the port's enemy-in-sight reaction [I] is now off for units on an order (missions.md §8) | M |
| Building attack by allure order (fights take the nearest enemy) | partial | play.md "Fights take the nearest attackable enemy" | S |
| Single generator for behaviour and task draws (port uses `World::task_rng`) | partial | play.md; needed for exact replays | M |
| Emotions and emoticons (EmotionsManager, `.emotiocons` 33 defs) | missing | exe@0x4ed860 | S |
| Jailer and sewers (rat spawns) | partial | m2-game guards/jailer.rs, sewers.rs; world only spawns from sewers | S |
| Terrain regions in the path network (water, steep slopes) | partial | play.md; water is kept out of destinations instead | M |
| Commodity version and mission filters (0x4cf230); temple and market items in panels | partial | play.md: they show greyed | M |
| Rebuilding the static scene when a map building is destroyed or upgraded (castle model) | partial | play.md | M |
| Hall of Lords and lords: summon a lord | done-unverified | m2_game::lords (roster of 28 by mission, prices), World `commit_lords`/`set_lords`/`summon_lord` (Command 48); the campaign wires the profile and the LordsTransferWindow; no lord list window | M |
| Kingdom bot (`m2KingdomAI`, console only, off in normal play) | partial | m2-game guards/kingdom_ai.rs; not wired; never runs in shipped play (gameplay.md §6.16) | S |

## 2. AI opponents and monsters

| Feature | Status | Evidence | Effort |
|---|---|---|---|
| Lairs and monster spawning (lair and city executors, place finder) | done-verified | gameplay.md §8.0 oracle_finder | – |
| Monster roaming, hunting, attacking units and buildings | done-unverified | play.md; world/fight.rs | – |
| Scripted rival "castles": spawn programs, `Set spawn prog` (858 uses), `Update spawner` | done-unverified | world/script.rs | – |
| Scripted attacks on the player (`Attack entity`, 34 uses; `Waypoint`, 84) | missing | Event::Unsupported (docs/missions.md §5) | M |
| Scripted protection (`Protect entity`, 106 uses) | missing | same | M |
| `Update behaviour` (everyday behaviour switch, 18 uses) | missing | exe TriggerSystem eAtom_sc_everyday_behaviour_* @0x6a0d80 | S |
| Monster healers, casters and summons (CastingTask etc.) | missing | see §1 | (in §1) |

## 3. UI / HUD

Coverage: 16 of the 103 layouts are opened by `crates/m2` (`aftermath`,
`briefing`, `game_window`, `profiles`, `campaign_map`, `campaign_select`,
`menu_campaign`, `menu_ingame`, `menu_main`, `menu_single`, `mission_single`,
`save_game`, `load_game`, `quest_log`, `options`, `hint`), plus the row
templates of the lists they fill and `tmp_ingame_healthbar`/`manabar`. Of the 362 `Game::Ui` classes, 60 are named anywhere
in the crates.

| Feature | Status | Evidence | Effort |
|---|---|---|---|
| Main, single-mission and campaign menus; save and load; aftermath | done-unverified | crates/m2/src/menu.rs, dialogs.rs | – |
| Build, upgrade, hire and flag panels | done-unverified | hud.rs, world/build.rs | – |
| Magic panel (kingdom spells) | done-unverified | hud.rs (GUIMagicPanel exe@0x5c45b0 not used as such) | – |
| Unit and building info card: stats, description, visitors, tenants | done-unverified | hud.md "Entity card"; panels.rs (EntityCardPanel exe@0x5d9d70, fill @0x5da300) | – |
| Info card: backpack, actions, merchandise, perks, tax collector page | missing | exe@0x5da300 | M |
| Health and mana bars over units (SceneBars, `tmp_ingame_healthbar`, `m2HpBarsMode`, Alt) | done-unverified | hud.md "Health and mana bars"; bars.rs (exe@0x5ab3e0, @0x5aac30) | – |
| Selection marker (`selection_unit` decal, `select_building`) | done-unverified | hud.md "Selection marker"; selection.rs (exe@0x476a30, @0x476800) | – |
| Hover highlight; building marker as the game's mesh sized by `selection_area` | missing | exe@0x476800 | S |
| Tool tips (HintWindow) and the action-button hint panel (HintPanel) | done-unverified | hud.md "Tool tips"; m2-ui hint.rs, hud.rs (exe@0x7ed780, @0x7edbe0, @0x5c4260) | – |
| Hint panel timing and slide, entity, perk and zone hints | missing | exe@0x5c4dd0, @0x5c45b0, @0x5c5e80 | S |
| Hero list panel (all heroes) | done-unverified | hud.md "Hero list"; panels.rs (EntityListPanel exe@0x5d19b0) | – |
| Hero list: parties, in-building and goods filters, slide animation | missing | exe@0x5d1300 | S |
| Quest log (`quest_log`, QuestlogWindow, J) | done-unverified | hud.md "Quest log"; questlog.rs (exe@0x609ac0, @0x60a5e0) | – |
| Quest log counters (remaining tags/days/raws), focus button | missing | exe@0x609b60 | S |
| Event log (deaths, builds, upgrades, heroes, research, quests; click to focus) | done-unverified | hud.md "Event log"; panels.rs (EventLogPanel exe@0x5cf630, add @0x5cc3c0) | – |
| Event log: gold income, castle attacked, low treasury, lords | missing | exe@0x5cf630 | S |
| Flag list panel | missing | exe@0x728330 | S |
| Production queue display and cancel (ProductionPanel, DeleteProductionRequestUserAction) | missing | exe@0x5b06b0 | S |
| Graveyard, party, lords and Hall of Lords panels | missing | exe@0x5c9320, @0x4619e0, @0x619c90 | (with §1) |
| Options window (`options`): pages, sliders, counters, resolution list, presets, Accept/Cancel/Default; `m2_options.set` and `key_bindings` in the port's profile; volumes, windowed/full screen, bar mode, shadow type applied | done-unverified | hud.md "Options"; options.rs, optionswin.rs (OptionsWindow exe@0x60da80, actions @0x60e480) | – |
| Options the renderer does not use yet: gamma, texture quality/filtering, anisotropy, antialiasing, lights, FX/model quality, glow, refraction, vsync; in-window key rebinding (the game has none) | missing | hud.md "Options" | M |
| Profiles window (create, delete, select) | partial | layout is opened in menu.rs; ProfileWindow exe@0x60be70 actions not handled | S |
| Loading screen (`loading_scr`) | missing | exe@0x4079f0 | S |
| Credits / Extras (`credits`, `menu_extraz`) | missing | exe@0x62ab60 | S |
| Message boxes (`game_msg`, `msg_system`, M2MessageBox), save reminder | partial: script boxes (Message box, Show Advisor) are the modal GAME_MSG (msgbox.rs); system messages and the save reminder are not | missions.md §5; exe@0x6305d0 SaveReminderDialog | S |
| Quest banners over entities (EntityQuestBanner) | missing | exe@0x489720 | S |
| Minimap's own drawing: fog shading, signals and pings (MinimapSignal), spell props | partial | exe@0x4d9040; play.md "minimap's fog shading not done" | S |
| Lists, scroll bars, edit boxes, progress bars, counters; 3-D portrait | partial | ui.md "Not done" | M |
| Keyboard input, tab order, hot keys, WASD camera (WASDCameraControl) | partial | ui.md; exe@0x4340d0; m2 has WASD scroll | S |
| Panel dragging, UI effects and fades | missing | ui.md; PanelDragAction | S |
| Runtime texts (counters, names, hint text), localized unit names (LocalizeUnitName) | partial | ui.md | S |
| Cursors (GUICursor, programmable cursor, magnet cursor) | partial | console `m2MagnetCursor*`, `m2programCursor` | S |
| Game-speed switcher and pause widgets | done-unverified | +/− and Space in play.md (GameSpeedSwitcher exe@0x6247e0) | – |
| In-game chat | missing | exe@0x5c0b80 IngameChatPanel | S (needs MP) |
| Micropayment shop (`shop_*` layouts, ShopMainWindow): the 1C online shop, a dead service | missing (deliberate) | exe@0x5fa0b0 | – |

## 4. Missions and campaign

Script command use counts are over all `.mi` scripts. The handled set is in
`crates/m2/src/world/script.rs:270-345` and `crates/m2-game/src/mission/run.rs:416-505`.

| Feature | Status | Evidence | Effort |
|---|---|---|---|
| Triggers, quests, terms (Arrival, Annihilation, Building exist, Counter, Random, …), delays, if/while/for_each | done-unverified | missions.md §2-5; no oracle run (§8) | – |
| Spawn (364), Set spawn prog, advisor and message (251+152), music and ambient, gold, diplomacy, fraction, delete | done-unverified | world/script.rs | – |
| Fog of war script command (reveal) and autofog zones | done-unverified | missions.md §5; world/mstate.rs | – |
| Cut-scenes (`css.play`, 44 css defs) and `camera.linked_trajectory`: script side, cut-scene mode, health lock | done-unverified: world, and on screen the trajectories (Hermite keys as eTrajectory), HUD hidden, shutter, fader, input lock, Esc/Enter/Space skip at speed 20 (cinema.rs) | missions.md §5.1; shutter look [I] | – |
| `Waypoint`, `Protect entity`, `Attack entity`, `Go safety building`, spawn programs' AI tasks | done, partly verified | missions.md §5, §8 (single_01's ogre: den, leave time, path within 3.3 m and the mage quest within 1.1 s of the game, `install_single_01_ogre_replay`) | – |
| `Message box` and `Show Advisor {pause_script}` stop the script until closed | done: world and the modal box; [R] 12_tradepost | missions.md §5, §8 | – |
| `Experience`, `Unit action`, `Unit perk`, `Health lock`, `Pocket`, `player.regal_artefact`, `Cast spell`, `Link zone`, `Link fx`, `entity.spawn`, `gui.lock_item`, `Update behaviour` | done-unverified | missions.md §5 | – |
| `Unit artefact`, `Unit elixir` | partial: kept per entity, no artefact or elixir items in the port | missions.md §5 | S |
| Terms `Check level`, `AI task active`, `Flag exist`, `Invention exist`, `Player spell casted`, tags counter | done-unverified | missions.md §4; every script item of every mission is known (`install_every_mission_script_runs`) | – |
| Message box with tutorial video (`{Video …}`, 5 uses) | missing | data; m2-video exists | S |
| single_01 winnable in live play | done-unverified | buildings are attackable since b686372; the ogre walks and its quest launches (about 1 s after the game, missions.md §8) | – |
| Campaign flow: map, open levels, completion | partial | saves.md §5 | – |
| Campaign medals | done: every won level completes with gold (result 3), as 0x62d010 / 0x5a2d00 pass to CompleteLevel 0x760920; the game computes no silver or bronze | main.rs proceed | – |
| Level's starting shop | partial: the mission's `upgrades_limitations` cap upgrades [I]; `hasStartingShop` is never read by the game | world/build.rs | S |
| Carried heroes (lords) | done-unverified: after a won campaign level LORD_TRANSFER (lords.rs) picks, renames and dismisses lords and commits them (`World::commit_lords`) into the campaign's roster in the profile (`lords/<campaign>.json`); the roster is set on the world when a campaign level starts | LordsTransferWindow exe@0x619c90, Open 0x61c7a0, Back 0x61d5e0; m2_game::lords | – |
| Briefing window | done: BRIEFING with `#<level>_name` / `#<level>_desc` (0x62c710 via GenerateEntityNameKey 0x46eae0 / DescKey 0x5c6560), Start / Back; every campaign level's keys exist (test `install_briefing_keys_exist`, 52 texts) | dialogs.rs, menu.rs | – |
| Campaign movies | partial: `s_videoINTRO` on a new campaign (0x458550, a click skips), the map's `s_video`, the outro list (CampaignCompleteInfo/Movies, reader 0x765200) when no level is left [I: when the game plays it]; sound not played | menu.rs | S |
| Lord transfer between Kingmaker campaign levels | missing | exe@0x619c90 | L |
| Expansion campaigns: content loads under `--expansion N` (exp1 9, exp2 9, exp3 11 levels) | done-unverified | m2tool ls per edition; no end-to-end run of an expansion campaign | M (verify) |
| Monster Kingdom playable monster faction (mks_ buildings, SelectRaceMonster) | done-unverified (single player data) / missing (MP race select) | exe Game::Ui SelectRaceMonster | M |
| Saves: m2's own saves | done-unverified | saves.md §3 | – |
| Reading original `.sav` files | partial | saves.md §7.5: script threads, tasks, orders, items, spells and stats are not read | M |
| Writing original `.sav` files; `sshot.dds` thumbnails | missing | saves.md §6 | M |

## 5. Audio and video

| Feature | Status | Evidence | Effort |
|---|---|---|---|
| Sound defs, decoders (WAV bit-exact), Miles 3-D falloff, mixer, music playlists | done-verified (decode) / done-unverified (mix) | audio.md Validation and Gaps | – |
| Menu and UI sounds, menu music, mission music and ambient from script | done-unverified | crates/m2/src/audio.rs | – |
| 3-D world sounds: weapon-on-armour hits and hit cries, animation frame sounds, building construction/fire/crash/people/selection, timed entity sounds (`generic`), player spell sounds | done-unverified | audio.md "World sound"; crates/m2/src/sound.rs | – |
| Unit voices (`ask.xml` through the ask manager: range, skip counter, queue, delay) | done-unverified | audio.md "World sound"; exe@0x680390, @0x67d810 | – |
| Advisor speech for `#id` messages (`music/voice/#id.mp3`) | done-unverified | audio.md "World sound"; exe@0x49cdc0 | – |
| World sound left out: chest opening and caravan events, building door sounds, event-log voices (`VoiceNotifier` beyond `#id`), unit fx sounds (`snd_effect.xml` for hero skills), frame sounds without loaded models; only map emitters and their timers are checked against a recording | missing | audio.md "World sound" gaps | M |
| Music driver per frame (action and fallback music: `sc_play_action_music`, `sc_play_fallback_music`) | partial | audio.md Gaps; exe SC_Play_ActionMusic_Params | S |
| Miles inner mix loop, ramps, resampler | partial | audio.md Gaps (approximated) | M |
| Theora video, bit-exact on all 37 movies | done-verified | video.md Validation | – |
| Menu movie | done-unverified | play.md | – |
| Campaign intro, outro and intermission movies; video inside GUI controls | missing | video.md "Not done" | S–M |

## 6. Rendering and effects

| Feature | Status | Evidence | Effort |
|---|---|---|---|
| Terrain, water, sky, grass, decals, shadows, bloom, camera, map fx | done-unverified | rendering.md; no frame capture of the original yet | – |
| Skinned unit models with clips | done-unverified | play.md | – |
| Dynamic in-game effects: missiles in flight, hit splash, action effects, `player_spell_gfx`/`target_gfx`, level-up, building fire and smoke | done-unverified | render/game-fx.md; crates/m2/src/visuals.rs; exe@0x547100, @0x56ab20, @0x566530, @0x4a6020, @0x44f3b0; no frame comparison with the original; debris (`building_broken_parts`) and construction effects not played | M (verify) |
| Hero equipment on the model (ItemsAttachment: weapon on `p_weapon`, `Upgrades` by level, armour and weapon glows) and texture modifiers (M2TexModManager tracery, armour grade textures) | done-unverified | render/game-fx.md; exe@0x719c00, @0x711f20, @0x64b130, @0x7258e0; VisualPatchesManager (exe@0x722280) mesh swaps and Randomizer painters still missing | M |
| Unit shadows | missing | play.md | S |
| Death: corpses, fades, BuildingDeath debris and ruins | partial | exe@0x552a70, @0x554e50; ruins merged (2fd9452); rendering.md "broken pieces falling" | M |
| Transient building looks: piece fade-in, scaffold fade-out | partial | rendering.md "Not done yet" | S |
| Fog of war fades, minimap fog, one-second entity fade | partial | play.md; render/fog.md | S |
| Glow post-process, local lights, animated UVs (water scroll), refraction, skeleton-shape particles | missing | rendering.md "Not done yet" | M |
| Animation blending (`anim.inc` blend and pose), `.anm` key flags, AnimatedDoll requests | partial | MILESTONES M2; exe@0x42b9b0 | M |
| Frame captures of the original to confirm colours, bias and filtering | missing | rendering.md | M |

## 7. Multiplayer

| Feature | Status | Evidence | Effort |
|---|---|---|---|
| Rooms on MQTT, STUN, hole punching, relay, server browser (m2online-compatible) | done-unverified | net.md; loopback tests | – |
| Lockstep session, state-hash desync detection; World implements `Simulation` | done-unverified | net.md; world tests compare hashes | – |
| **Driving the world tick through a session from the game** | missing | MILESTONES M7 [ ] | L |
| **Lobby, room, server-list, faction-select and wait screens** (`menu_multiplayer`, `mplayer_lobby_new`, `mult_fraction_new`, `tmp_list_server` …) | missing | exe@0x5e8620 MultiplayerLobbyWindow; no layout handled | L |
| Multiplayer missions (12) and MP aftermath and statistics (AfterMatchMultiplayerManager) | missing | data; exe Game::AfterMatchMultiplayerManager | M |
| Original LAN and GameSpy states (GameStateLan*, GameStateGameSpy*) | missing (GameSpy dead; replaced by m2-net) | exe@0x456360, @0x456ad0 | – |
| Hot-join, reconnect, host migration, sync-restore dialog | missing | net.md; exe GameStateConfirmSyncRestore | L |
| Encrypted traffic, rate limits | missing | net.md | M |

## 8. Platform, installer, options

| Feature | Status | Evidence | Effort |
|---|---|---|---|
| Install discovery (Steam, GOG, Heroic, Wine), settings, updater, `m2native://` links | done-unverified | distribution.md; m2-launch tests | – |
| Borderless fullscreen with Alt+Enter | done-unverified | play.md | – |
| Choosing the edition (base or expansion) from a GUI | partial | `expansion=` in m2native.ini and `--expansion`; no in-game or launcher GUI | S |
| CI and release workflows | partial | .github/workflows committed, release never run; no tag | S |
| First release, macOS `.app`, code signing, graphical launcher | missing | MILESTONES M8 | M |
| Resolution and video presets, gamma, key binding persistence | missing | see Options in §3 | (with §3) |
| Map and mission editor (M2Editor.exe, editor GameStates, `m2*Editor` console) | missing (out of scope) | exe GameStateEditor* | – |

---

## Totals

There are 122 rows. A few rows carry two statuses, such as "done-verified
(decode) / done-unverified (mix)"; each of those counts under both statuses.
Most "partial" and "missing" rows already have a static trace in the docs;
what is missing is the wiring into the running world, UI or audio.

| Status | Rows |
|---|---|
| done-verified | 8 |
| done-unverified | 24 |
| partial | 30 |
| missing | 63 |

Most of the done-verified work is under the hood: the simulation, combat and
the economy are bit-exact. Almost all of the missing work is something a
player can see or hear.

## Top 10 biggest gaps (by what a player notices)

1. **Heroes' class abilities: casting, healing, buffs, theft, loot, towers
   shooting.** Wizards don't cast, clerics and healers don't heal, rogues don't
   steal, nobody picks up chests, and guard towers never fire.
   * **Gap:** CastingTask, HealEntityTask, BuffEntityTask, TheftTask,
     CollectLootTask and StationaryAttackTask are all traced as classes
     (exe@0x50ed50, @0x508d00, @0x50d850, @0x520020, @0x5288f0, @0x51f130),
     and `m2-game` has their data. `world/ai.rs::evaluate` returns `None` for
     all of them.
   * **Plan:**
     * Trace each task's Evaluate/OnStart/OnQuant with REA `function`/`decompile`
       on those vtables.
     * Add the `TaskPort` hooks for spell targets, heal targets, the theft cash
       grab and chest entities.
     * Wire the towers' sensor setup (the `tower_sensor_setup` stub).
     * Record each task with Frida recorders built on tools/oracle
       (record_tasks.js) and replay them in `oracle_tasks`.
   * **Effort:** L.
2. **World sound (rest).** Hits, frame sounds, buildings, timed entity
   sounds, unit voices, the advisor's voice and player spells play
   (crates/m2/src/sound.rs, audio.md "World sound").
   * **Gap:** chest and caravan events, building door sounds, event-log
     voices, hero skill effect sounds. Only map emitters and their timers
     are checked against a recording (tools/oracle/record_sound.js).
   * **Plan:** record a fight with `record_sound.js`, with the camera on it,
     and compare hits, asks and frame sounds. Trace the fx system's
     `snd_effect.xml` lookup and the door animation sound (0x535d98).
   * **Effort:** M.
3. **No dynamic effects or equipment visuals.** There are no arrows or
   fireballs in flight, no hit sparks, no spell visuals, no building fires, and
   no level-up glow. Heroes look the same at every level and with every item.
   * **Gap:** `m2-fx`/`m2-render` can already draw any fx def. The world never
     spawns any. ItemsAttachment (exe@0x719c00), VisualPatchesManager
     (exe@0x722280) and M2TexModManager are not referenced anywhere.
   * **Plan:**
     * Add an fx spawn channel from world events (missile, hit, cast, level,
       fire state) to `Effects`.
     * Trace FXAttachment and ItemsAttachment for bone links and the
       visual-patch rules for level and upgrade looks.
     * Capture frames of the original to compare.
   * **Effort:** L.
4. **Missing HUD information panels.** The player can't open a hero's card
   (stats, inventory, level), and there are no health bars over units, no
   tooltips, no hero list, no quest log, no event log and no selection circle.
   These are the main ways to read the game.
   * **Plan:**
     * Implement EntityCardPanel (exe@0x5d93a0), SceneBars (exe@0x5ac920),
       HintPanel (exe@0x5c4100), EntityListPanel (exe@0x5d0440),
       QuestlogWindow (exe@0x609ac0) and EventLogPanel (exe@0x5cc6c0) on the
       existing m2-ui layouts.
     * This first needs the list, scroll bar and progress bar behaviour and the
       runtime texts that ui.md lists as not done.
   * **Effort:** L.
5. **Mission scripting gaps that break campaign stories.** Closed on the
   world side (missions.md §4-5, §8): every term and command of every
   mission runs, orders, fog reveals, cut-scene mode and message-box waits
   included; cut-scenes and the modal message box are on screen. Left:
   artefact and elixir items, and the differences in missions.md §8 (fights,
   single_02's temple guards, spawner cadence). The plan below is kept for
   reference.
   * **Plan:**
     * Trace each `SC_*` atom (Game::TriggerSystem, 321 classes in REA).
     * Carry out Waypoint, Protect and Attack through the WaypointBold/Timid,
       ProtectEntity and AttackEntity tasks.
     * Implement Fog of war over the existing fog map with AutofogZones
       (exe@0x5333a0).
     * Then add CSSManager (exe@0x551520) and LinkedCameraPlayer
       (exe@0x550760) driving the game camera from the 44 css defs.
     * Run all 58 missions headless to a win or a timeout as a regression.
   * **Effort:** L–XL.
6. **Options window and key bindings.** There is no way to change resolution,
   quality, volumes or hot keys in the game.
   * **Plan:**
     * Trace OptionsWindow_* (exe@0x60d990), GameSpecificOptions
       (exe@0x6604d0) and KeyBinder (exe@0x40d850).
     * Bind them to `m2native.ini` and the renderer and mixer settings, and
       handle the `options` layout.
   * **Effort:** M.
7. **Multiplayer is not playable from the game.** The network layer and
   lockstep exist, but there is no lobby, room list, faction select or wait
   screen, and the world is not driven by a session.
   * **Plan:**
     * Wire `m2_net::lockstep` into the game loop: commands become inputs, and
       the desync report goes on screen.
     * Implement the `menu_multiplayer`, `mplayer_lobby_new`,
       `mult_fraction_new` and list templates over `m2-net`'s ServerBrowser and
       rooms.
     * Add the MP aftermath and statistics, and test with two local copies.
   * **Effort:** L.
8. **Parties, graveyard and resurrection, and Hall of Lords and lords
   (Kingmaker).** These are core building functions from the base game and
   expansion 2. All of them show greyed or do nothing.
   * **Gap:** `m2-game` traces parts of them (gameplay.md §6.16: PartsBuilder,
     graves, resurrect 0x5a5e40).
   * **Plan:**
     * Implement the PartyPort (stubbed at ai.rs:1048) and the party panel
       (exe@0x4619e0).
     * Add the graveyard panel (exe@0x5c9320) with resurrect pricing.
     * Trace lord commodities and the LordsTransferWindow (exe@0x619c90) for
       carrying lords between Kingmaker levels.
   * **Effort:** L.
9. **Campaign progression fidelity.** Wins now complete with gold (the
   game's only result), a briefing precedes each level, the intro and map
   movies play, the outro plays when no level is left, every briefing text
   exists, lords are carried (LORD_TRANSFER after a won level, the roster in
   the profile) and `upgrades_limitations` apply. An end-to-end run of the
   expansion campaigns is left.
   * **Plan:**
     * Apply campaign.rs's traced medal conditions (0x75aae0) at mission end.
     * Trace GameStateCampaignIntermission (exe@0x5a1860) and BriefingWindow
       (exe@0x62c6c0) for the movie and briefing order.
     * Load each level's shop restrictions.
     * Script a headless run of all campaigns in each edition.
   * **Effort:** M.
10. **Remaining hero-item and stat systems.** Perks, elixirs, artefacts,
    enchants, abilities, splash damage, knockback and the unit's random stat
    block are missing. The 22 unmatched recorded hits are the ones whose
    attacker lacks its random stat block.
    * **Plan:**
      * Trace PerksStorage (exe@0x66baf0), PerkInstance, ShooterAbility
        (exe@0x44ebc0) and SplashHitProperty (exe@0x5664f0).
      * Add the temple and market commodities that sell them, and the
        Experience, Unit perk and Unit elixir script commands that reuse them.
      * Extend `oracle_items`/`oracle_combat` to the remaining 22 hits and to
        recorded purchases.
    * **Effort:** L.

Just below the top 10:

* 3-D audio mix accuracy.
* Glow and local lights.
* Writing original saves.
* Hot-join and reconnect.
* The first public release.
