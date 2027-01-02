# Reference recorder

These scripts drive the original Majesty 2 from the command line and record
values from it, which the Rust port is tested against (REA's differential
oracle practice). They need no screen control, and the game can stay behind
other windows.

1. `pwsh start.ps1` starts `Majesty2.exe` minimized without activating it
   and prints its pid. The game waits at its launcher. `start.ps1 -Multi`
   adds the game's `-multi_run` switch so several copies can run at once.
   Every script writes to `<tmp>/m2oracle-<pid>-<name>`, so the copies'
   logs and recordings stay apart.
2. Attach Frida, for example with REA `start_frida_session` (attach, pid),
   and load the scripts with `load_frida_script`:
   * `background.js` (first): answers the launcher with Majesty 2, creates
     the game's windows hidden, off-screen and without a taskbar button,
     never lets them activate, makes the game believe it is still the
     active window so it keeps running, and reports dialogs instead of
     showing them. In a test the game held the foreground for 0 seconds.
     (A separate hidden desktop does not work: Direct3D 9 cannot create a
     device there.)
     It also silences OutputDebugString: that call raises exception
     0x40010006 and catches it itself, and Frida's native-call wrapper takes
     the exception for a crash, so any game function called from a script
     would be abandoned halfway.
     Another game of the launcher: its index in
     `<tmp>/m2oracle-<pid>-game.txt` before loading (0 = Majesty 2; the
     expansions' indices are not checked).
   * `statewatch.js`: logs the menu/game state machine's active state.
   * `record_randomizer.js` (before `startmission.js`): forces the
     randomizer mode as the mission starts (the handler 0x41ca30's byte at
     this+0x38; the profile's boxes stay as they are) and records
     RandomizeALL 0x41c960: each pass with the synced generator's counter,
     entity moves 0x41b1c0, the place picks 0x411cc0, the zone pass's castle
     0x63ea50, no-build tests 0x41d170 and zone moves 0x41b6d0 (centre
     before and after, trees deleted) in `m2oracle-<pid>-randomizer.jsonl`.
   * `record_spellbook.js` (before `startmission.js`): every kingdom
     SpellBook read (0x4dd6c0), add (0x4dd3d0, with the spell-table lookup
     0x4ddda0 result and the caller), research add (0x4dd4a0), removal
     (0x4dd5f0) and default ctor (0x4dd2b0) in
     `m2oracle-<pid>-spellbook.jsonl`.
   * `record_copyspawn.js` (with `record_randomizer.js`, before
     `startmission.js`): inside the copies pass 0x41b3f0 only, logs in order
     the place picks, the eSpawn of each copy, its grass clearing 0x545980,
     0x41dc90, the Building quants 0x549820 (last percent +0xc0, +0x80,
     in_build, visual state) with their fire / piece / rising / falling /
     notify 0x5d calls, the health set 0x56d260 (value, max, new), FX
     starts, the painter extender and the tags, and every synced step
     charged to the record_rng.js reader sites
     (`m2oracle-<pid>-copyspawn.jsonl`).
   * `record_treefall.js` (with `record_randomizer.js`, before
     `startmission.js`): for each tree fall 0x65d850, the counter around
     its `xPhysics::SimulationTry` (scene.dll 0x10070650); for the first
     twelve falls the thread is followed with Stalker and each synced step
     is charged to the basic block that ran before it
     (`m2oracle-<pid>-treefall.jsonl`).
   * `startmission.js`: starts a single mission the way the menus do
     (evSingleGame, then the mission list's 0x6ddd18 with an eLocation
     "map:mission", then the start button's 0x6ddd14). Another mission:
     write its location `dir:mission` (for example
     `campaign_01/12_trade_posts:12_tradepost`) to
     `<tmp>/m2oracle-<pid>-location.txt` before loading it; a campaign
     level runs as a single mission (no carried lords or briefing).
   * `statewatch.js` + `startmission.js` reach `GameStateLevel` and the
     mission runs normally. Then load `unpause.js` (the level starts with two
     pauses set) and `record_movement.js`.
   * `loadmap.js`: calls the level loader (`OnConsoleLoadLevel`, 0x452790)
     directly from the main menu. The map loads, but the level state's own
     start-up (game mode, starting units, mission script) does not run.
   * `events.js`, `exec.js`: send game events / run console commands on the
     main thread.
   * `unpause.js`: clears the scene clock's pause set (and refuses new
     pauses while recording).
   * `record_tick.js`: records the game clock.
   * `quicksave.js`: quick saves (0x4ac480) three times, 1500 frames apart,
     for `M2_ORIG_SAVE` tests (docs/saves.md §7). It replaces GetMessageA
     like `exec.js`, so unload that first. The saves land in the user's
     profile: copy them out, then delete the new `save<N>` folders and put
     the profile file back.
   * `record_movement.js`: records every FootMover tick and combat hits.
  * `record_missiles.js`: each Missile quant (0x7234d0): game ms, position
    before and after, start, aim, velocity, mode, slope and k, as JSON lines
    in `<tmp>/m2oracle-<pid>-missiles.jsonl` (render/game-fx.md "Missiles").
  * `record_mixer.js`: where Miles' inner mix loop is (the function pointer
    at sample +0x72c, logged as module + offset) and its first calls'
    arguments, in `m2oracle-<pid>-mixer.log`.
  * `record_vis.js`: VisialStateManager people-inside switches (0x535230:
    count, caller, game ms) in `m2oracle-<pid>-vis.jsonl`.
  * `exec.js` `control` names the current scene control; `select` and
    `selcastle` say which control is current when it is not the selection
    control; `selev castle|NAME` sends the selection event 0x6ad0e5 alone.
    `select`/`selcastle` now call 0x6287a0 on the control's +0x108
    sub-object (as its caller 0x6241d0 does); `okbox` presses OK on the shown
    message box (0x5de200, the ManagerWindows singleton's close; 0x5de750
    does not close it); `call0 0xADDR` calls a no-argument cdecl function.
    `select` only knows units seen after exec.js loads (0x4ebb90 hook):
    load it before the mission's units appear. After selecting, `select`
    and `selcastle` send event 0x6ad0e2 with {ctl+0x138, ctl+0x104} as a
    left click does (0x576220 -> 0x576690); the interface handler 0x625060
    opens the card on it (0x623b10). `card` sends it alone.
    `wheel X Y N` moves the pointer to (X, Y) of a 1280x720 frame and posts
    N WM_MOUSEWHEEL notches there (negative: down), e.g. over a card's
    description.
  * `record_card.js`: follows event 0x6ad0e2 (selection → entity card)
    through the interface handler 0x625060 and logs which gate stops it
    (0x5747b0, GameWindow+0x48 states 4 and 2, item type 0x100) or that
    0x623b10 / 0x5d8690 / 0x622d40 ran, with the item's fields and
    GameWorkspace (DAT_00acfc34) +0xd0/+0xd1, in `m2oracle-<pid>-card.jsonl`.
  * `record_scroll.js`: the UI transition writer 0x7b8e10 (component,
    step argument, reverse flag +0x1815) and the rect properties it sets
    through 0x77e610 (property id named by its DAT_00a0d5xx slot, int and
    float value), in `m2oracle-<pid>-scroll.jsonl`; also each transition
    start, 0x7b9500 (type string FADE/SCROLL_*, show flag, the start offset
    left at +0x18a4). `grab.js` takes
    `burst NAME COUNT [STEP] [EVERY]` lines: COUNT grabs, one every EVERY
    frames, STEP times smaller (default 4), with the wall clock logged, to
    see which way a panel slides; MENU_SINGLE's Back button is
    evBackToMainMenu, `event 0x6ad02f` (0x59d560 registers SelectMission →
    main menu on it; 0x6c5693 evBack only leaves SelectMissionDialog); four more numbers `X0 Y0 X1 Y1` (in a
    1280x720 frame) keep only that box, so a small STEP stays fast.
  * `record_death.js`: UnitDeath (0x553e90) phase and fade changes with the
    game ms, and when a corpse is last seen, in `m2oracle-<pid>-death.jsonl`.
  * `grab.js` writes the game ms (eQuantControl +0x40) with each grab;
    `exec.js` also takes `explore X Y R` (M2Fogmap::Explore 0x4d14a0 for
    every kingdom), `fogrestore` (0x59bec0: rebuilds the shown fog map, so
    an explore shows on screen) and `clock` (game ms and castle health).
    Its log is appended to, so reloading it with new commands keeps the old
    lines.
  * `record_avoid.js`: records avoidance calls (offset before/after, the
    neighbours seen, pushes); spawn a crowd with `exec.js` first.
  * `record_curve.js`: records path curves (waypoints, rotors after each
    stage, and the final lines and arcs).
  * `record_follow.js`: records path-following steps (controller before and
    after, step distance, path point, turn, new position and facing).
  * `record_pnet.js`: records each path network build at map load (input
    obstacles, block edges and randomizer state; output trees, nodes and
    portals), and per top-level BSP split (0x100ffb10) the segment count, the
    synced counter before and after and each recursive call's count and
    counter (`{kind:"bsp"}`), to place the port's BSP draws block by block.
    Load it together with `background.js`, before the map loads.
  * Gameplay recorders (docs/gameplay.md section 8 gives the hooks, 8.0 the
    results). They read memory only; load them in `GameStateLevel`. Each
    writes `<tmp>/m2oracle-<pid>-<name>.jsonl`, which a test in
    `crates/m2-game/tests` replays when its variable names the file:
    | Script | Records | Test (variable) |
    |---|---|---|
    | `record_behaviour.js` | behaviour first deadline, cadence, ask period, crazy and SOS draws, motive counts, safety timer | `oracle_behaviour` (`M2_BEHAVIOUR_RECORDING`) |
    | `record_tasks.js` | candidate sorts, evaluation walks, ChooseBest; `QUESTS = true`: heroes' ChooseBest only, with the hero and its quest rankings (explore prize, explorers) | `oracle_tasks` (`M2_TASKS_RECORDING`) |
    | `record_targets.js` | target allure with the term inputs (flag quests: prize, hero count, divisor, reward, statue), manager factors, Order AddHero/RemoveHero, flag payouts, death takes and splits, GiveMoney | `oracle_targets` (`M2_TARGETS_RECORDING`) |
    | `record_areas.js` | scene.dll per-area passage cost and the sum over met areas | `oracle_areas` (`M2_AREAS_RECORDING`) |
    | `record_buildings.js` | building health-percent hook 0x542f80 (piece direction and its draws) | `oracle_buildings` (`M2_BUILDINGS_RECORDING`) |
    | `record_finder.js` | building place finder requests, reshuffles, place tests, deliveries | `oracle_finder` (`M2_FINDER_RECORDING`) |
    | `record_economy.js` | Pay and building prices | `oracle_economy` (`M2_ECONOMY_RECORDING`) |
    | `record_fog.js` | fog of war explores (0x4d14a0): position, radius, bounds, cells and block counters before and after | `crates/m2-render/tests/oracle_fog` (`M2_FOG_RECORDING`) |
    | `record_duty.js` | duty payment and tax collection through cash machines, the day counter, daily building income | `oracle_duty` (`M2_DUTY_RECORDING`) |
    | `record_flags.js` | protect bounty day ticks (share, split, prize left), explore bounty completion | `oracle_flags` (`M2_FLAGS_RECORDING`) |
    | `record_repair.js` | health adds (peasant repair, damage), magic construction regrowth, fire thresholds, upgrade start | `oracle_repair` (`M2_REPAIR_RECORDING`) |
    | `record_hire.js` | seller order payment, trade progress, hero hire completion, spawn placement and push-out | `oracle_hire` (`M2_HIRE_RECORDING`) |
    | `record_shop.js` | every order copy (0x582b90, the queued 0x57d390 / 0x57d620 / 0x57d8b0, the Purchaser's 0x4fe980..0x4ff8e0) with tag, price, buyer, payer and seller account before and after; Purchaser needs order and choice; inventory adds and removes; health and mana potion drinks; income bonus set and daily income with the bonus; upgrade per-day adds | `oracle_shop` (`M2_SHOP_RECORDING`, `;`) |
    | `record_pmlag.js` | seller order completion vs the ProductionManager's IsDone, per quant | none (docs/gameplay.md 6.18 step 5) |
    | `record_netedit.js` | path network edits: obstacle inserts and removals, the rebuild queue and its applies, block rebuilds, terrain changes, disables; every 5 s, walker probes (eHandle(entity) by caller, PassageCost with a walker, the walker IsPassable/Try paths) | `oracle_netedit` in m2-sim (`M2_NETEDIT_RECORDING`, `;`) |
    | `record_sound.js` | every sound start (audio.dll `eManager::Alloc`: name, flags, position, handle, Majesty2.exe return addresses) and Ask calls; load it before the mission starts | `oracle_sound_emitters` in crates/m2 (`M2_ORACLE_SOUND`) |
    | `record_voice.js` | the advisor's voice notifiers: message / row line adds (0x49c630 / 0x49ce20), their per-frame updates (0x49cbb0 / 0x49c8a0, logged on change), the message box call 0x5de9e0, with both notifiers' slots and the two channels' state | the voice notifiers in crates/m2/src/sound.rs |

    `record_areas.js` has a walker mode: create the empty file
    `<tmp>/m2oracle-<pid>-areas-walker` before loading it and it keeps only
    the area sums made for a walker (eHandle with an entity). In a running
    mission none were seen (see docs/simulation.md). `record_netedit.js`
    counts the same walker calls in its probes. Its file is large (whole
    networks for the first 400 rebuilds; about 1 GB for 6 minutes).

    Frida's `this.returnAddress` is wrong for an entry hooked by more than
    one loaded script (it came back as the hooked address itself), so the
    newer recorders match nested calls by the call in progress on the thread,
    not by return address.
    | `record_siege.js` | the player's castle health on every change; every unit or building with Health as it appears (`new`), dies (`dead`) and leaves the scene (`gone`), with name, position, health, max and level; a snapshot of all of them every 5 s (`<tmp>/m2oracle-<pid>-siege.jsonl`); use with `record_quests.js` (`CLOSE_BOXES`) and `record_combat.js` | `m2 --headless --siege DIR --compare REC` and `siege_replay` in m2 (`M2_SIEGE_RECORDINGS`; docs/missions.md §8.1) |
    | `record_gold.js` | the player kingdom's treasury every 5 game s (`{ev:"gold",t,g}`, `<tmp>/m2oracle-<pid>-gold.jsonl`); read-only | the `gold` lines of `m2 --headless --siege` (siege mode also takes `M2_SIEGE_SPAWN="raw n x y; ..."`, units spawned for the player at 2 s, and `M2_KINGDOM_AI=<delay>`, the game's Kingdom Bot playing) |
    | `record_rng.js` | every reader of the synced generator: the 124 exe sites of IAT 0x87d0d0 and the scene.dll / render.dll / ps.dll / features.dll / app.dll / geometry.dll / Multiplayer.dll functions that read gembase's randomizer import (pf.dll and audio.dll step their own or `xRnd::std` and are left out); the synced object's counter (randomizer + 0x550, not the variable, which render and 0x48f190 swap to `xRnd::std`) charged to sites per quant (`{ev:"q",t,c,s,d}`; module functions are charged only for steps between their entry and exit, gembase's xRnd exports by export and caller, and the rest after a module function returns goes to `other`), plus sampled call stacks every 10 s (`<tmp>/m2oracle-<pid>-rng.jsonl`; CRLF lines); load after background.js and statewatch.js, before startmission.js | `M2_RNG_LOG=1 m2 --headless --siege DIR` (docs/missions.md §8.2) |
    | `record_loadsteps.js` | every step of the synced generator charged to the instruction that loaded its pointer, in every module: it probes a static list of 278 loads of gembase's randomizer import slot (`A1`/`8B` mov with the slot as disp32) in the exe and ten DLLs, built with REA xrefs and search_bytes (no runtime scan, which made the game exit twice), checking each one's bytes first, so the load steps record_rng.js puts on `other` get a site (`{ev:"start"}`, `{ev:"var",at,c}`, `{ev:"candidates",n,by,bad}`, an `attach` line per probe, then `{ev:"q",t,c,d}` per quant; `<tmp>/m2oracle-<pid>-loadsteps.jsonl`); no hardware watchpoint; load after background.js, before startmission.js; single_03 run av2-9676: 261 sites in the loaded modules, all verified, the load placed in docs/missions.md 8.2 | the port's load draws (gaps row 105, docs/missions.md §8.2) |
    | `record_lateset.js` | the late path-network set and the Periodic first ticks on a load: network ctor 0x100fb190 and Build 0x100faee0 (enter/leave with the synced counter), each `eZones::OnPnetInside` 0x10096db0 and `xNetwork::InsertObstacle` 0x100fab60 with the entity's def name (+0x84) and caller, the queued-rebuild apply 0x100faa90 when it draws, and every Periodic first tick (0x48f760 with `[ecx]==0`) with object, caller and fuzzy backtrace, plus 0x48f6d0 draws from elsewhere (`{ev:"net"|"build"|"inside"|"insert"|"apply"|"p1"|"prnd"}`, at most 3000 lines a kind; `<tmp>/m2oracle-<pid>-lateset.jsonl`); static REA addresses, only reads memory; load after background.js, before startmission.js (unpause.js after it); single_03 run av2-33868: 7 builds with every zone in, no InsertObstacle until 35 s, 6 Periodic first ticks at t=62 | the port's network build and first-quant draws (gaps row 105) |
    | `record_loaddraws.js` | the synced draws of scene 0x10013300 (periodic random start, from 0x10013410) and render 0x100134f0 / 0x10014db0 (sprite animation phase, eSprite::MakeInstance) counted by their first two return addresses (`<tmp>/m2oracle-<pid>-loaddraws.jsonl`, cumulative every 5 s); load after background.js, before startmission.js | the port's load draws (docs/missions.md §8.2) |
    | `record_town.js` | once a second every peasant, guard and taxer: position, behaviour task and sub-task (RTTI), the Unit extender's inside fields, safety mode (Behaviour +0x34); notifies 0x45..0x5c with the sender (`<tmp>/m2oracle-<pid>-town.jsonl`; skip the records with task null, they are duplicates) | by hand against `M2_SIEGE_TOWN=F m2 --headless --siege DIR` (docs/missions.md §8.1) |
    | `record_monsters.js` | every 0.5 s each undead_skeleton, fantasy_serpent and undead_zombie: position, behaviour task and sub-task (RTTI), health, and the Sensor's enemy list (extender index *0xac0588, list +0x6c..+0x70, what AttackEntity gathers from, 0x50ceb0) as `[name, x, y]`; notifies 0x45..0x5c with the sender (`<tmp>/m2oracle-<pid>-monsters.jsonl`); only reads memory | single_03 skeleton target finding (gaps row 127) |
    | `record_exit.js` | every call of the safety-stay exit conditions PeasantExit 0x4e4cf0, PeasantBreak 0x4e4dd0 and TaxerExit 0x4e39f0 with the unit and the result (`<tmp>/m2oracle-<pid>-exit.jsonl`) | by hand (docs/missions.md §8.1) |
    | `record_mood.js` | every building's brownie mood and repair factor about once a second (`<tmp>/m2oracle-<pid>-mood.jsonl`) | by hand (docs/gameplay.md 6.9) |
    | `record_quests.js` | quest launches and results with the game time, script orders (Waypoint, Protect, Attack); `CLOSE_BOXES` closes message boxes and pausing Show Advisor boxes at once | compared by hand with `install_single_01_ogre_walks_its_waypoints` (docs/missions.md §8); with record_ogre.js, `install_single_01_ogre_replay` |
    | `record_ogre.js` | per quant, every unit whose behaviour owner is an ogre: position, task and sub-task (RTTI), waypoint flags, inside; notifies to the behaviour (0x45..0x5c with the sender); go-safety, waypoint and protect orders | `install_single_01_ogre_replay` in crates/m2 (`M2_OGRE_RECORDING`; the `-quests.jsonl` of the same run is read too) |
    | `record_research.js` | laboratories, Inventor steps, StartInvent, CanInvent, invented marks, InventUserAction apply with money before/after; commands from `<tmp>/m2oracle-<pid>-research.txt`: `labs`, `invent <building> <invention>`, `mult <spell> <building or all> <d,..>` (cost multiplier 0x4de790 at points around a building, with the cost cache) | `install_research_replay` in crates/m2 (`M2_RESEARCH_RECORDING`, `;`) |
    | `record_combat.js` | ComputeHit (with both sides' random and cache blocks), ApplyHit, AddExperience, Health SetMax and SetValue, the hero spawn stat roll 0x66c840 with the generator before and after; load it before units spawn | `oracle_combat` and `oracle_items` in m2-game (`M2_COMBAT_RECORDING`, `;`) |
    | `record_combat.js` | ComputeHit, ApplyHit, AddExperience, Health SetMax and SetValue | `oracle_combat` in m2-game (`M2_COMBAT_RECORDING`) |
    | `record_spells.js` | The spell table (0xac0ce0); casts it drives from `<tmp>/m2oracle-<pid>-casts.txt` through the sender's own calls (cooldown 0x65bba0, multiplier 0x4de790, SpellCastUserAction 0x5ad4a0 + ApplyUserAction): candidates with defence, cooldown fraction before/after, price inputs, money; health changes 0x47ed40, filter 0x481ef0, cooldown clock 0x65ba10 | `oracle_spells` in m2-game (`M2_SPELLS_RECORDING`, files of one run joined by `;`) |
    | `record_mana.js` | Game::Mana first sighting, level notify 0x35/7, regen 0x442fe0, set 0x5694d0; Inventor 0x478300, Laboratory 0x642b50, InventUserAction 0x635000 | `oracle_mana` in m2-game (`M2_MANA_RECORDING`) |
    | `record_abilities.js` | guard tower gathers (0x51fd90) and targets, HealEntity / BuffEntity hand-overs (0x52bf90 in OnStart) with the fellow list, UnitAction::Execute with the caster's mana, the steal 0x4d2fd0 with its GiveMoney, Theft MakeOffer | `oracle_abilities` in m2-game (`M2_ABILITIES_RECORDING`, `;`) |
    | `record_items.js` | caravan income 0x4e8d70 (caravan position, the market / castle tests that passed, the GiveMoney amount), elixir drinks (Use 0x64e0e0: type, perk, owner, caller and a fuzzy backtrace), artefact and enchant activation (0x64d380 / 0x4f95d0) with the perks PerkExt::Add 0x66dfc0 added inside them, weapon perks appended to a hit (0x4a2010) | `oracle_perk_use` in m2-game (`M2_ITEMS_RECORDING`, `;`) |
    | `record_heroes.js` | loot chests: RandomizerLootPickUpStrategy draws with the item function called and the gold given, LootPickup Open/PickUp times; resurrections, party casting ends, party shuffles, party speed factor changes | `oracle_heroes` in m2-game (`M2_HEROES_RECORDING`, `;`) |
    | `record_potions.js` | HealthPotion default ctor 0x650bb0 (effect 0) and clone 0x650330 with effect and a backtrace; every 5 s each hero's inventory: HealthPotion effects and other item count | none yet (free-potion source, gameplay.md §7.5.4) |

    `record_spells.js` casts one line every 40 frames: `<spell> <unit name
    substring|self>` (the target nearest the first hero), `!<console
    command>`, `wait`, and `+<line>` for the same frame as the line before.
    It replaces `GetMessageA`, so unload `exec.js` first. x87 float returns
    (0x4de790, 0x65bc90, the RPG defence getter) are read through a small
    CModule caller; Frida's `'float'` return type gave garbage here.

    `M2_TARGETS_RECORDING` and `M2_BUILDINGS_RECORDING` take several files
    joined by `;`. The recordings are large and are not committed.
  * `exec.js` runs the console commands in `<tmp>/m2oracle-<pid>-commands.txt`
    (one per line) when that file exists, else it spawns 12 rats. For
    example `m2SpawnCrowd "hero_warrior" "player" 3` adds heroes, and
    `m2SetPlayerGold 20000` then `m2KingdomAI 1` start the Kingdom Bot, which
    builds, hires and places flags (that drives the place finder, prices,
    payments and flag payouts). A line `wait N` waits N frames before the next
    command; `m2SetGameSpeed 4` speeds the hidden game up, and
    `m2CheatMoneyGenaratorMulti "player" 50 100000` sets a 50 % income bonus.

    **Rule: never reload `exec.js`, or any script with an input hook
    (`GetMessageA` replacement, DirectInput or mouse hooks), inside a running
    game.** Load every script once at the start and unload only at close.
    Unloading while the main thread is inside the replacement can hang the
    game: run r87 (pid 28336) stopped responding after a reload, and REA's
    `close_frida_session` then timed out. Start the commands file with a
    `tail` line instead, and append later chunks to it (`cat >>`); the script
    reads appended lines in turn.

  * `grab.js` dumps the back buffer to PNG. It hooks render.dll
    `xRender::eScreen::Present` (export 0x10056c20) and every 5 frames reads
    `<tmp>/m2oracle-<pid>-grab.txt`; each new line is one grab: a bare name
    goes to `<tmp>/m2oracle-<pid>-<name>.png`, a path is used as is. The copy
    is GetBackBuffer, then a system-memory surface filled by
    GetRenderTargetData (device vtable +0x80; resolved through a render
    target first when multisampled), LockRect, and a PNG written in JS. A
    3840x2160 grab takes 13-19 s; log in `m2oracle-<pid>-grab.log`.
  * `exec.js` `buildat RAW X Y [K]` puts down building RAW at (X, Y) for
    kingdom K of the kingdom list (default 0) through the game's own
    BuildingUserAction (0x464270) and ApplyUserAction, as the Kingdom Bot's
    placer callback 0x4a0b30 does, without the bot: for example a trade post
    on a `place_tradepost` marker, to record build, destroy and respawn.
    The seller is the player's castle, as BuildInZoneAction (0x602120)
    does; a building the castle's list hides fails with
    ECommodityNotFound. In 12_trade_posts the mission's own `tradepost`
    commodity carries `quest_helper {quest_id supportcaravan}`, and
    CommodityQuestHelper::IsAllowed (0x43d420) lets it through only when
    that quest's state (+0xc) is 1, Victory: put a player unit in zone
    `nearport` (visitport), then the great caravan must reach
    `nearcastle`.
    `places [PREFIX]` lists the entities whose name starts with PREFIX
    (default `place_`) and their positions. `upgrade NAME` starts the next
    upgrade of each building whose name holds NAME (MakeUpgradeAction ctor
    0x635a70 and ApplyUserAction, as the Kingdom Bot's 0x6732f0 does);
    `bldinfo NAME` prints health, max health and Upgrades level without
    changing anything; `spawnat RAW KINGDOM N X Y` is m2SpawnCrowd at a
    point instead of under the cursor (SpawnCrowdUserAction ctor 0x560610,
    position +0x3c overwritten; use N = 1 to leave the synced generator
    alone).
  * `exec.js` `kaifix` hooks the Kingdom Bot's special-site branch
    (0x673e00 at 0x67400b, just before the `CALL EAX` at 0x674016) to fill its placer callback as the normal branch
    does (0x4a0af0), so `m2KingdomAI 1` then builds trade posts and temples
    through the game's own BuildingUserAction (0x464270, ApplyUserAction);
    unpatched, that branch places the last normal pick or reads a null
    descriptor. The port's bot mirrors both (`M2_KINGDOM_AI_PLACER=fixed`).
  * `exec.js` command lines beyond console commands: `shot NAME` (queue a
    grab), `gui ACTION` (`m2ExecuteGUIAction`: `QuestlogOpenAction`,
    `IngameOpenOptionsAction`, `SelectMyCastleAction`,
    `FocusCameraOnSelectionAction`, ...), `castlehp F` (the player's castle
    health through Health::SetValue 0x56d260), `exp RAW X` (AddExperience
    0x56a460 on living units of a raw id), `select RAW [K]`, `event 0xID`
    (send a base.dll event; `event 0x6ad1a4` is the loading screen's Start),
    `dikey CODE` (a DirectInput key down/up through ui.dll
    `xUi::xInput::eEvent::Process`: `dikey 0x1c` is Enter, which closes the
    advisor's message boxes; posted window messages do not reach the game,
    which reads DirectInput), `cam` (log `xRender::cameraPerspective`:
    pitch +0xc, yaw +0x10, fov +0x14, distance +0x18, target +0x2c, eye
    +0x3c), `dikeydown CODE` / `dikeyup CODE` (hold a key over the frames
    between), `uimouse X Y` / `uimousedown X Y` / `uimouseup X Y` /
    `uiwheel X Y N` (the GUI's own mouse events through
    eDesktop::ProcessInterface: type 2 with flags 0x10 move, 1 down, 2 up;
    type 3 the wheel; the pointer position the desktop reports through its
    vfunc +0xc4 is overridden to (X, Y) of a 1280x720 frame). Unload and
    load `exec.js` again to run a new commands file. `holdkey CODE N`
    holds a DirectInput key for N camera updates by writing 0x80 into the
    keyboard state the camera control 0x4cb950 reads (+0xc, by DIK code);
    `dikeydown` does not move the camera. `topwin` logs the window on top
    of the window stack: the interface (0x625060) only acts on events,
    such as the card's 0x6ad0e2, while that is GAME_WINDOW. The options
    window closes with `event 0x6ad02b` (0x60ff70 → 0x60db30: pops the
    window, then sends evBack 0x6c5693); evBack alone leaves the window up.
    After `okbox`, run `wsinput`: GameWorkspace+0xd1 (cards dropped while
    set) is recomputed only by the workspace's input handlers (OnMouse
    0x63ae80, OnScroll 0x63ad50, gamepad 0x63abc0 → 0x63aa00), so in the
    real game the first mouse event after the OK click clears it; `wsinput`
    makes that call with `not taken by a window`. `wsflag` reads the flag,
    `wsclear` zeroes it (a test only).
    `click`/`key` (posted messages) and `callv` stay for reference; they do
    not work. `select` still faults (selection control 0x574a50).
  * `closebox.js` marks the script's message box atom closed (0x6ea810);
    the GUI box stays on screen, so prefer `dikey 0x1c`.

Mission start for screenshots: `start.ps1 -Multi`, attach REA Frida, load
`background.js`, `grab.js`, `statewatch.js`; at the main menu
`startmission.js`; on GameStateLevel unload it, load `unpause.js` and
`exec.js` with `event 0x6ad1a4`, then `dikey 0x1c` three or four times about
200 frames apart. The scenes compared so far are in `docs/visual-compare.md`.

Scripts log to files in the temp folder (`m2oracle-*.log`, `*.jsonl`).
Calls into the game run from the main thread's message loop (`GetMessageA`
is pumped once per frame), never from inside the scene clock step.

What is recorded so far:

| File | What it holds | Checked by |
|---|---|---|
| `crates/m2-sim/tests/oracle_tick.json` | 1,000 quants on single_01 | `cargo test -p m2-sim` |
| `crates/m2-sim/tests/oracle_movement.json` | FootMover definitions and 2,000 moving ticks on single_01 | `cargo test -p m2-sim` |
| `crates/m2-sim/tests/oracle_combat.json` | Recorded rat hits | `cargo test -p m2-sim` |
| `crates/m2-sim/tests/oracle_avoid.json` | 1,565 avoidance calls | `cargo test -p m2-sim` |
| `crates/m2-sim/tests/oracle_curve.json` | 283 path curves | `cargo test -p m2-sim` |
| `crates/m2-sim/tests/oracle_follow.json` | 2,234 path-following steps (sample of 30,000, all of which match) | `cargo test -p m2-sim` |
| `crates/m2-sim/tests/oracle_pnet.json.gz` | One path network build on single_01 (all 7 match; set `M2_PNET_RECORDING` to a full recording to check them all) | `cargo test -p m2-sim` |
