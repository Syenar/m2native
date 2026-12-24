# m2: the playable program

`m2` (crate `crates/m2`) puts the subsystems together into one program: the
front end, a mission's world tick and its presentation. It reads everything
from the player's install at run time, like every other part of m2native.

```
m2 [--game DIR] [--expansion N] [--map NAME] [--windowed | --fullscreen] [--mute] [--seed N]
m2 --shot OUT.png [--map NAME [--ticks N] [--select DEF] [--distance M]
    [--build RAW] [--flag KIND] [--open GROUP] [--place RAW]] [--menu NAME] [--size WxH]
m2 --map NAME --ticks N --headless
```

With no arguments it opens the main menu, borderless fullscreen (Alt+Enter
toggles a window). The launcher's `m2native://join` links start it the same
way. `--map single_01` (or a folder such as `map/single_missions/single_01`)
goes straight into a mission. `--shot` renders off screen: the menu over its
movie, or with `--map` the mission after `--ticks` world ticks of 50 ms, with
the HUD, `--select DEF` selecting the unit of that def nearest the castle.
`--headless` runs the world tick alone and prints its state hash and every
unit's task.

## What runs

**Front end** (`menu.rs`, `dialogs.rs`). The game's own layouts, drawn by
`m2-ui` over the main menu movie (`video/mainmenu.playlist`, `m2-video`),
with the interface sounds the layouts name and the menu music (`m2-audio`,
cpal output). Single Mission: Quick Mission opens `MISSION_SINGLE`, the
list of every mission of the install (`missions.rs`: `map/single_missions`
then the shop missions present) with its title, picture and briefing; Start
plays the selected one. Load opens `LOAD_GAME` over the profile's single
saves, Continue loads the last one (both off without saves, as the game's
0x609130). Campaign: New opens `CAMPAIGN_SELECT` (every `map/*/campaign.xml`),
Start begins it on `CAMPAIGN_MAP` with the open levels as buttons; a level
won marks it complete and the map shows what it opened; Continue goes back
to the campaign played last. Exit leaves; Escape goes back one window.
Rules and sources: [saves.md](saves.md).

**In a mission**, Escape or the menu button opens `MENU_INGAME` over the
game (the world waits while it is open): Save (`SAVE_GAME`, a typed name,
replacing asks first), Load (`LOAD_GAME`), Restart, End Game (to the menu),
Exit to Windows. F5 writes a quick save and F9 loads the latest one.
`--shot --map NAME --menu SAVE_GAME` draws one of these windows over the
mission off screen.

**Drawing** (`painter.rs`). `m2_ui::Painter` on the GPU: the draw list as
textured quads in one small wgpu pass, matching `m2_ui::Canvas` (the CPU
reference): straight-alpha blending, the colour tint, bilinear filtering and
each clip rectangle as a scissor. Textures and movie frames are uploaded when
they first appear or change. The world is drawn first by `m2-render`, the
interface over it in the same frame.

**Mission** (`game.rs`). The map as `m2-render` loads it (land, water, sky,
grass, scenery, buildings, effects) with the game camera of `camera.rs`
(WASD or arrows scroll, the wheel zooms, the middle or right button rotates,
Home goes to the castle). Units are drawn every frame from their own skinned
models (`models.rs`): the def's mesh posed on the CPU with the clip of what it
is doing (idle, walk, attack, sleep, death), placed at its position and
facing (the model's +X axis, as `FollowPath` keeps the forward vector in row 0
of the matrix) and handed to the renderer as dynamic geometry. Buildings put
up during the game are drawn from their finished `NAME_l0` model.

**HUD** (`hud.rs`, `panels.rs`, `bars.rs`, `questlog.rs`, `msgbox.rs`,
`optionswin.rs`; details in [hud.md](hud.md)). The game's `GAME_WINDOW`
layout: the treasury of the player's kingdom, the day, the advisor panel,
the selection panel (name, task, health, gold, level, production line; a
guild offers its hero for R), the info card (I or a right click: stats,
description, visitors, tenants), the hero list, the event log, tool tips
and the action-button hint panel, health and mana bars over units (Alt),
the selection marker, the minimap (`minimap.dds` with a dot per unit and
building and the camera's spot; clicking it moves the camera), the quest
log (J), the pause and menu buttons and the options window. Script message
boxes are the game's modal `GAME_MSG`; cut-scenes hide the HUD and run
their camera trajectories (`cinema.rs`). Space pauses, + and - change the
game speed. Left click selects the unit (or building) under the cursor.

**World** (`world/`). One deterministic tick (`World::quant`) on `m2-sim`'s
`QuantControl`, in the game's order:

1. the day counter (`m2LongDay` 45 s) and its income: the castle's
   `TreasuresGenerator` pays into the kingdom's treasury, other buildings fill
   their own account for the taxers;
2. the mission's `Mission start` trigger (`world/script.rs`): music, ambience,
   advisor messages and message boxes, delays (`delay`, `delay_days`),
   zone spawns with nationality and tag, spawn programs (`Set spawn prog`,
   `Update spawner`), orders (`Waypoint`, `Protect entity`, `Attack
   entity`, `Go safety building`, `world/orders.rs`), fog reveals, cut-scenes,
   gold changes (every command of every mission, missions.md §5);
3. spawners: `m2-game`'s `SpawnerExtender` per building with the lair and city
   executors and the place finder, behind `SpawnWorld`/`PlaceWorld`
   (`world/spawn.rs`). The castle raises peasants, guards and taxers and puts
   up houses and mills; lairs release ogres and bears; the rogue houses send
   hunters;
4. every unit: its `Behaviour` (motivator, reflexes, the class's task choice)
   through the `TaskPort`/`UnitPort`/`PartyPort` of `world/ai.rs`. Roaming
   runs `m2-game`'s own task state machines (`RandomWalkTask`, `WaitingTask`,
   `HuntingTask`, `SearchAdventureTask`, guard routes) over a `Mover` on the
   unit's path handle; visits (taxes, shopping, rest, hiding) and fights are
   short engine-side tasks;
5. movement: paths on the map's path network (`m2-sim` `pnet` with the
   obstacle polygons of the placed entities, `pquery` A* with the recorded
   query parameters), curves from `curve::CurveBuilder` followed with
   `curve::follow_step` at the FootMover's speed, then unit avoidance
   (`m2-sim` `avoid`).

Health follows the game's unit class (Majesty2.exe 0x66ca40): stamina plus
`maxHealth` of `rpg_params.xml`, times (level + 2) x 1.2 for heroes (the
factor a static initialiser stores at 0xad0510; the class tag is `hero`),
times 1 for everyone else.

Fights (`world/fight.rs`, simulation.md §4.10): units pick their def's
actions by the game's score, swing with the attack clip's timing (hit at the
`ATTACK` frame), shoot missiles for ranged actions, and resolve hits with the
game's ComputeHit/ApplyHit (defence, experience, level ups with the health
ratio kept), bit for bit against recorded hits. Heroes, monsters and guards
also attack enemy buildings (which have `rpg_params` rows); a building at 0
health is destroyed and its occupants come out. Annihilation quests such as
single_01's `destroy_roug_houses` are won when every tagged entity is gone.

The world changes only through its clock and `Command`s (pause, speed,
recruit, build, upgrade, hire, place, raise and delete a flag, research, cast a spell, gather a party, resurrect, summon a lord). The program queues the player's commands as encoded lockstep
inputs and applies them at the next quant; `World` implements
`m2_net::lockstep::Simulation` (`run_tick` at the session's 50 ms, the state
hash over the clock, the generators, the treasuries and every entity), and a
test runs two worlds from the same seed and inputs and compares their hashes
every 100 ticks.

## Multiplayer

Main menu → Multiplayer → LAN or Internet joins the room of `m2native.ini`;
host a mission from "New server" or join one from the list, pick a place,
Ready / Start. The game runs in lockstep with the others (no pause, speed or
saves, as the original); Escape → "back to server select" leaves it. See
[net.md](net.md) "Playing from the game".

## Building, hiring and flags

Selecting one of the player's buildings fills the action panel with the
game's own control group `<raw>_main` (`castle_main`, `guild_warrior_main`,
`market_main`...; see [ui.md](ui.md), "Dynamic menus"); a selected flag
shows `flag_main`. Buttons switch groups (`transition`) and each control's
look follows its state action every frame (`hud.rs`, `world/build.rs`):

* **Build menu.** `castle_main` has the castle's upgrade and the four
  categories (guilds, standard, defence, temples). A category lists its
  buildings with `CheckBuildAvailableAction`: hidden when the castle's
  shop (`set/trading/shops.set`) does not sell the entity; otherwise the
  price on the button (GetCost 0x4ce130: the shops.set cost raised by
  `1/m2BuildingCostChangeCoefficient` for each one the kingdom already has,
  rounded to 10), active only when the treasury holds it and the
  prerequisites pass (0x4ce5c0: `gold`, `heroes count`, `buildings`,
  inventions, and `Max count` 0x43f7c0), greyed (the disabled frame)
  otherwise. A `buildings` entry `name_N` needs a finished `name` at level N
  ([I]: the helper is a virtual call, 0x43f030); an invention needs its
  research (`InventAction`, gameplay.md §6.19).
* **Placing.** A building button switches to `castle_build_in_progress`
  (its button cancels, as does the right mouse button) and the building
  follows the cursor, finished, facing the camera, with a footprint ring:
  green where it can stand, red where not. It can stand on explored, dry,
  walkable land clear of other buildings (the spawn probe of
  `world/spawn.rs`). A left click sends `Command::Build`: the kingdom pays,
  and the building appears (BuyBuildingOrderCallback 0x586580) at 10 % of
  its health (`{"Health" {value_new {rpg_building}}}`, loader 0x56d2e0) and
  `in_build`, with its spawner off.
* **Construction.** Peasants pick RepairBuildingTask (their class asks for
  it first, 0x4e4c60): their home if it is hurt, else the building missing
  the most health. They walk to its side and add `delta x m2Repair_Speed`
  (45 per second, 0x51bb70) each quant. At full health the building is
  complete (`Event::Built`), its spawner starts. The building is drawn
  from the pieces its def's `structure` puts on its model's bones, as
  `m2_render::buildings` does for the map's: pieces mode from the first
  quant at 10 %, pieces built in z order as the health rises (0x547a30),
  scaffolds gone at completion (0x544420). A building a spawn program
  raises stands finished (static mode).
* **Upgrades.** `BuildUpgradeAction` with `CheckBuildUpgradebleAction`: the
  next slot of the def's `Upgrades` (its `cost`), hidden at the top level
  (the def's slots, `max_upgrade`, the castle shop's `Max upgrade`),
  greyed while building or short of gold or of the level's `Upgrades
  prerequsity`. Starting one (GotoNextUpgrade 0x53bcf0) pays, raises max
  health by the slot's `health` with the value kept, and peasants build it.
* **Hiring.** `RecruitHeroAction` with the guild's unit commodity: the
  price on the button, greyed while the guild is building, when the queue
  holds 4 (ProductionManager), when the guild's heroes of the type with
  those ordered reach `Max count` ([I]), or short of gold. The price is paid
  at once; the hero steps out after the commodity's `Production time`
  (10 s for warriors; the seller quant 0x589810 adds `dt / time`). R on a
  selected guild orders its first hero.
* **Flags.** The four flag buttons over the minimap (`CreateFlagAction`)
  arm a flag; the next click on the map places it: attack and protect on
  the unit or building clicked (an enemy, or not, and one order per
  kingdom and target, 0x4d0db0), fear and explore on explored land
  (0x4d09a0), each for the kingdom's `defflagcosts` reward, withdrawn as
  whole gold (AddOrder 0x598160, `trunc(money)` 0x4d0ab0). `flag_main` adds
  100 or 500 (`IncreaseFlagRewardAction` with `CheckMoneyAction`) or
  deletes the flag. When an attack flag's target dies, the hero who killed
  it takes the reward (0x598620); heroes take attack, protect and
  explore quests by the flag's allure, and a fear flag lowers its kingdom's
  safety field around it for its active period (`world/quest.rs`). Flags stand as the
  `texture/fx/billboards/factionflags` billboards.

Off screen: `--build RAW` buys RAW at the castle on a free spot nearby
before `--ticks` run (and selects it), `--flag attack|protect|fear|explore`
places a flag, `--open GROUP` shows a group for the selection, and
`--place RAW` shows the castle placing RAW. The shot prints the panel's
controls and their states. For example
`m2 --shot rogue.png --map single_01 --ticks 300 --build guild_rogue --distance 30`
shows the rogue guild two thirds built.

## Not yet, or simplified

The full list, with evidence and what was checked against the real game,
is [gaps.md](gaps.md). In short:

* Saves hold the whole world but not the game's own `.sav` files (see
  [saves.md](saves.md)); no screenshot (`sshot.dds`) is written. Campaign
  levels complete with gold (the game's only result), lords are carried
  between levels (LORD_TRANSFER); the level's starting shop is the
  mission's `upgrades_limitations`: the game reads its `max_up_level` only in
  the prerequisite check 0x486aa0 (through 0x539b50), which hides a building
  or hero whose prerequisite building cannot reach the level it needs [O]
  (`World::prereq_reachable`); the port also caps the building's own upgrade
  button by it [I].
* Fog of war ([render/fog.md](render/fog.md)): FogVisors explore as units
  move and autofog zones and script reveals apply; hidden entities pop in
  without the game's one-second fade, and the minimap has no fog shading.
* Sight is the def's `m2sensor` ViewRadius (18 m without one) and the
  danger that sends peasants and taxers into hiding a fixed 12 m, in place
  of the Sensor lists; the safety field is built (`world/quest.rs`) but
  only the flag quests read it. Peasants
  roam within 35 m of home.
* Heroes heal, buff, steal, open chests, form parties, are raised at the
  graveyard and buy weapons, armour and potions; guard towers shoot.
  Targets follow the allure order. Not done: AoE heals and summons, splash
  damage, knockback, hero abilities, and the actions, artefacts, enchants
  and elixirs heroes buy in the game; caravans; the Guard, GoHome, Pursue
  and UseBuilding tasks.
* Task internals draw from a generator of their own (`World::task_rng`); the
  game draws behaviour and task decisions from one generator.
* Destroyed map buildings are hidden and drawn as ruins; an upgraded map
  building (the castle) hides its map model and draws its def's model at
  the new level [I: the game's map castle is an ordinary building]. The
  game hides a disabled commodity by version and mission filters
  (0x4cf230: edition 0x40afa0, prerequisites 0x43e660) that are not
  applied here. Temple and trade-post sites (zones named `...@temple`,
  `...@tradepost`) select and offer their buildings
  (CheckBuildInZoneAction 0x622090 / 0x601790, BuildInZoneAction 0x622200,
  group `<kind>_zone[_<castle>]_main` 0x622b10) [O]. A script's `Spawn` of
  a building def (a lair, `null_spawner`) puts down a building with its
  spawner [I]. The graveyard, party, Hall of Lords and flag list buttons
  act without opening their windows. No demolish or repair button exists in
  the shipped menus (the game repairs with peasants only).
* The path network holds the placed entities' obstacles (in-game
  buildings included), not the terrain regions the game also inserts
  (water, steep slopes); water is kept out of destinations instead.
* Campaign movies play without
  sound; there is no loading screen and no game cursor.
* The windowed path (event loop, surface, input) shares all drawing and
  world code with `--shot`, which is what the tests and the pictures exercise.
