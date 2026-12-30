# Saves, mission list and campaigns

How the shipped game saves, lists missions and runs campaigns, and how m2
does the same. Everything about the shipped game was read with REA from
`Majesty2.exe` and `scene.dll` of the Collection install. Addresses are in
`Majesty2.exe` unless marked SCN (`scene.dll`). Evidence ids:

* EXE decompile-all: `ev_9aafb6b411f7bd09c1e4f4b31e51c855a5c83c6e4214b91b5f92cf9f66ac2f97`
  (per-function pseudocode for every address below unless another id is given);
* scene.dll decompile-all: `ev_8570f4d5734f65091e4a56311f34f23fad6d754f0884abd8d885754bd2ef4196`;
* live queries (id prefixes): 0x4ad9d0 `ev_f5590da0`, 0x4e1150 `ev_06ca51bb`,
  save strings `ev_93195ee7`, `Save<N>` 0x4df3d0 `ev_5742d41b`, 0x4e02c0
  `ev_d85b03bc`, file name strings `ev_994fffdf` `ev_d61241ab` `ev_378e6d3b`,
  `.sav` cipher 0x74e540 `ev_b5dbc70a`, 0x72f3e0 `ev_cf8285b6`, info writer
  0x48e0e0 `ev_15a37242`, autosave without callers `ev_f9405588`
  `ev_870a22cf` `ev_22b16bc6`, mission list 0x608670 `ev_9eeb4be5`, 0x608100
  `ev_12aa3bd3`, 0x6099a0 `ev_9cb78b8d`, `/map/Single_missions`
  `ev_324a28c7`, `/map/` `ev_dc91b53c`, `.mi` `ev_45118e46`,
  `/mission_image.dds` `ev_fb45661d`, `:` `ev_23d8d3fe`, action vtables
  0x8a6e60 `ev_db5fa411`, xref 0x6091c0 `ev_3fa6ed14`, campaign map buttons
  0x6037a0 assembly `ev_a7a87952f23259b91cde831386c2453fa6455be191da6396ca9d22a8ec7745ff`,
  suffix strings 0x8a08b4 `ev_5e8dad2cc8f596f29033e5bd36629314c1aafef584a67549b4a3908583c9c029`
  and 0x8a69d0 `ev_674d1650a617c9f3116fdc9a7c48806938f93e00ecac9cf4c82a0a959af71bef`.

Marks: [I] inferred, [U] unknown.

## 1. The shipped save system

**Where.** A profile lives in `Documents\majesty2\profiles\<id>\` (0x4ada90
`/profiles/`, `profiles.list` 0x4adb00; the profile loader 0x4ae9a0 appends
`saves`). The SaveLoadManager (0x4e1150) keeps two roots: +0x2c
`saves\singles\` and +0x48 `saves\campaigns\`; 0x4def20 picks the campaign
root when a campaign is played (0x4358f0). The list is a scan of the root
(0x4e0c70 → 0x4dfdb0).

**Slots.** Each save is a folder `Save<N>`: a new save takes the first N
whose `<N>/info.sav` is missing (0x4df3d0). Saving under a display name that
already exists reuses that folder (0x4e02c0, which clears the old one with
0x4df140).

**Files in a slot.**

| file | written by | holds |
|---|---|---|
| `map.sav` | SCN `xScene::eManager::Store` 0x100bedd0, layer 1 | the scene's map layer |
| `mission.sav` | same, layer 2 | mission objects, scripts |
| `state.sav` | same, layer 4 | the world state |
| `info.sav` | 0x48e0e0 (reader 0x48e4c0) | what the lists show |
| `sshot.dds` | event 0x6ad1e5 | the picture shown in Save/Load |
| `kingdoms.fogmap.tga` | 0x59c610 on 0x3312 → 0x59c150 (loader 0x59c370 from 0x6554f0) | explored maps |

`StorePrepare` is SCN 0x100bf470; loading goes 0x4e0db0 → SCN Process
0x100bf550; quests read their part in 0x668cb0. The `*.sav` files go
through `FileSystem::M2SaveLoad` (vtable 0x8903d8): magic `m2s ` and version
`v1.1`, an encrypting stream (cipher 0x74e540, 0x72f3e0); the reader 0x72efc0
also takes plain files and versions below 1.2. The key derivation (hash
0x751410) is [U] in part.

**info.sav** is SDL:

```
{name "..."} {campaing_id "..."} {origin "<eLocation>"}
{savemethod 0|1|2}        0 auto, 1 quick, 2 named
{systime Y M D h m s} {day N}
```

The label builder 0x48e800 shows the name, or "Quick save" (`#uiQuicksave`)
/ "Autosave" (`#uiAutosave`), the mission, the day and `%1%/%2% %3%:%4%`
(month/day hour:minute); a month of 0 gives "bad game save time". Saves
needing a DLC the install lacks are flagged by 0x4e0920 → 0x4dfc40, with the
warnings of 0x4abc20.

**Keys.** The in-game key handler 0x626b30: DIK 0x3F (F5) quick saves
(0x4ac480), DIK 0x43 (F9) quick loads (0x4abfb0: the latest entry with
savemethod 1 of the current mode, loaded by 0x4abde0). A quick save is named
`QuickSave-` + 0x4ac390 `%02d%02d%02d_%02d-%02d-%02d` (day, month, year−2000,
hour, minute, second), savemethod 1 (0x4abb70); OnQuickSave is 0x62f9a0.
`AutoSave-` (0x4ac530) has no callers; the `auto_save` option is registered
(0x65ed80) but nothing reads it [U] — the shipped game does not autosave.
The console's save (0x55d490) writes savemethod 2; its list is 0x55e060.

**Last save and Continue.** Globals 0xac4c04/0xac4bd8 (last single save) and
0xac4bbc/0xac4b90 (last campaign save), kept in the profile as `{last_saves
{single ""} {campaign ""}}` (read 0x4ded80, written 0x4decd0). MENU_SINGLE's
Continue is enabled only with a last single save (0x609130); it validates
(0x4abc20) and loads it (0x616610, event 0x6ddd1a).

## 2. The windows

From `interface/enguine/skins/general/windows/`:

* `MENU_INGAME`: `but_return_to_game` CloseWindow, `but_save_game`
  IngameSaveMissionAction (0x61f4a0), `but_load_game`
  IngameLoadMissionAction, `but_restart_mission` MissionRestartAction,
  `but_options`, `but_exit_to_menu` OpenMainMenuAction,
  `but_exit_to_windows` ExitGameAction.
* `SAVE_GAME` (MissionSaveWindow, ctor 0x6133f0 → base 0x614990, registered
  0x62f9e0): on open (0x613850) the name box `new_save_name` gets
  `%1% (%2%/%3% %4%:%5%)` — mission title, month/day hour:minute — and the
  newest save is selected. Save (0x6141c0) on an existing name asks
  `#uiSaveRenHeader` / `#uiRenConfirmPart2Save` first, then 0x613f40 →
  0x4e02c0(name, 2). Delete (0x614b60) asks `#uiSaveDelHeader` /
  `#uiDeleteConfirmPart1` `#uiDeleteConfirmPart2Save`. The picture is
  `<folder>/sshot.dds` (0x6150d0, mounted by 0x614de0).
* `LOAD_GAME` (0x616160): `list_load`, the picture `pss_bg9`, `but_load`
  LoadDlgLoadSelectedGameAction, `but_delete`
  LoadDlgDeleteSelectedGameAction, `but_cancel` MissionLoadBackAction.
* `MENU_SINGLE`: `but_continue` SingleMenu_ContinueGame (0x6098f0,
  0x609550), `but_quick_mission` SingleMenuSelect (0x6091c0 →
  evOpenSingleSelectMission 0x6ddd19, opening `MISSION_SINGLE`),
  `but_load_mission` SingleMenuLoad (0x6090e0 → evLoadMissionDlg
  0x6ad022), `but_back` SingleMenuBack (0x609190).
* `MENU_CAMPAIGN`: `but_continue` OpenCampaignSelectWindowAction,
  `but_new_campaign` StartNewCampaignAction, `but_load_campaign`
  OpenCampaignLoadDlgAction, `but_back` CloseWindow.
* Questions use `SYSTEM_MSG` (`msg_system.xml`: `win_title_text`,
  `win_text`, `but_yes` _SysMsg_Yes, `but_not` _SysMsg_No).

## 3. m2's saves

`crates/m2/src/saves.rs`, `crates/m2/src/world/save.rs`.

**Where.** A profile of m2's own: `M2NATIVE_PROFILE` if set, else
`profiles\0` beside m2native's settings file (`%APPDATA%\m2native\`). m2
never writes into the game's `Documents\majesty2`. Below it the game's
layout: `saves\singles\Save<N>\` and `saves\campaigns\Save<N>\`, the same
first-free-N rule and folder reuse by name.

**Files.** `info.sav` is the game's SDL block (same keys, same savemethod
values) plus `{m2native {map "<dir>"} {level "<name>"} {camera x y dist}}`;
it is plain text, not run through the game's cipher. `state.sav` is `M2NS`,
a u32 format version, then the deflated world state. The game's `map.sav`,
`mission.sav`, fog map and screenshot are not written: the state holds what
they hold for m2.

**The world state** (`World::state`, `World::restore`) is a postcard
(serde) encoding, floats bit-exact, of everything that changes while
playing: the map folder and load seed (the path network is built from it),
the clock, the three random generators, every entity with its def name,
position, health, level, task, behaviour, motivators, fight and movement
state, the next id, the kingdoms with their treasuries and inventories, the
player, the day counter, mission locals, the building place finder, the war
table, hits, missiles, the mission run (trigger and quest states, running
threads with their frames, `Counter-days` counters, `ended`, `reported`),
the outcome, the quants, the fog explored maps, the bounty flags, and on
each building its construction or upgrade state (`in_build`, `site`) and
its hire queue (orders with their progress), the magic state (research
queues with their progress, spell cooldowns,
summons and when they go), every unit's mana and the land the buildings
put down in play flattened (the field's samples, the source heightmap's
samples and the land mesh's vertex heights, STATE_VERSION 34). What the install gives
(defs, globals, terrain, navigation, zones, shops, the mission script) is
loaded again from the map folder; defs are found by name. A load checks the
version (now 11), the folder and the seed. A `Counter days` term's start
day is kept by the term's number in the script (`Term::uid`, given in parse
order), so copies of an action list (an `If` body run again each pass of a
loop, a nested `If`, a trigger fired again) and a script parsed again for a
load all find the same counter [I: the game keeps the counter in the script
node]. Version 2 keyed it by the term's address, which a nested `If` changed
on every pass, so its counter never reached its count
(`mission::tests::day_counter_in_if_counts_and_saves`,
`day_counter_in_nested_if_counts_and_saves`).

**Identical play.** `world::tests::install_save_and_load_continue_identically`
plays single_01 for 1600 ticks (recruits, speed changes, and just before
the save a market bought and under construction, a hero ordered at the
warrior guild, the guild's upgrade begun, an attack and an explore flag),
saves, restores,
plays 1600 more and compares the state hash every 100 ticks and the state
bytes at the end with the saved world and with an uninterrupted 3200-tick
run. `saves::tests::install_game_save_round_trip` does the same through the
program's path (Game, the store's files, `Game::load_save`). A save of
single_01 at 80 s is about 1 MB of state before deflate.

**Menus.** F5 / F9 and the four windows of §2 work as there: MENU_INGAME
(Escape or the menu button; the world waits), SAVE_GAME with the typed
name defaulting to `Title (MM/DD hh:mm)`, replace and delete questions in
SYSTEM_MSG, LOAD_GAME with labels in the 0x48e800 form, Continue loading
`last_saves`. A quick save is `QuickSave-DDMMYY_hh-mm-ss`. No autosave, as
the shipped game.

## 4. Mission list

`SelectSingleMissionWindow` (ctor 0x608470) fills `LIST_mission` (0x608670,
0x608a00): eSelect (0x5e8f80) over `/map/Single_missions`, kept by
extension `mi` (0x4722d0), entries 0x473010; `user_maps` are mounted there
too (0x72bc60). Shop missions (0x484c60: pp01, pp03, pp05, pp06, pp11–pp14 at
`/map/<p>/<p>.mi`) are added when owned (states 0x1013/0x9b7a; Steam
ownership [U]). Title 0x472070: the `.info` name (reader 0x471e30) else
`#<mission>_name` (0x46eae0); description 0x4721a0: the `.info` description
else `#<mission>_briefing` (0x409cc0); picture `<dir>/mission_image.dds`.
Selecting (0x608100) sets eLocation `dir:name` (0x6ddd18); Start (0x607d20 →
0x6ddd14 → evLoadSelectedMission 0x6ddd16).

m2 (`missions.rs`, `dialogs.rs`): the same scan, sorted [I], then the shop
missions present in the install. Every edition's `map/single_missions`
holds pp02, pp04 and single_01..06; expansions add none. Rows are
`TMP_LIST_MISSION` with `mission_name`; the selection shows
`select_mission_name`, `select_mission_img` and `select_mission_description`.

## 5. Campaigns

`CampaignsManager::LoadFromNode` (0x436190) reads `map/*/campaign.xml`, at
most five: base `campaign_01`, `campaign_exp_01`, `campaign_exp_02`,
`campaign_exp_03`. A level (reader 0x75b330): `trueFolder`,
`hasAftermath`, `hasStartingShop`, `showOnStrategicMap`, `isMovieOnly`,
`hidden` (+0x582/+0x583), `repeatable` (+0x581, default true), `condition`
(+0x554 via 0x75aae0: gold 3, silver 2, bronze 1, none −3), ExtraConditions.
State +0x540: 0 open, 1 complete, 2 closed.

* Reset 0x75f120: all open, result (+0x52c) −3, hidden restored.
* Available (Level::HasAvailableLevels 0x759fb0, Campaign 0x75e790): an
  open level with no result is playable; a complete one passes on to its
  NextLevelSet (+0x494).
* Complete (Level::MakeComplete 0x759d70): siblings under the same parents
  (+0x420) close; children open when the result reaches their condition and
  their extra conditions hold (0x759950).
* Levels are linked by CreateLevels 0x760cc0 / 0x760b20 (adders 0x759d00
  next, 0x759f40 previous). State: Campaign::LoadState 0x761260; profile
  statistics Profile::Store 0x4ae350, CampaignStatistics 0x71e230.

The campaign map (0x6037a0) fills `battle_N` from a template: position
`map.x + location.x × map.w`, `map.y + location.y × map.h`; the button
textures are `s_buttonActive` / `s_buttonPassed` with `_n` (or `_f` for an
open level), `_h`, `_p`, `_d`. The install registers none of those names,
so m2 draws `but_cmap_temp` for them.

The map's background is the campaign's `s_video`. `win_bg` (`MAP_M2_WORLD`,
1024 wide) is only its stand-in: 0x604390 starts the movie (0x477840) and
sets `win_bg` `visible` when there is none or it did not start
(0x60454a..0x604609) [O]; `Menu::show_map_still` does the same.

m2 (`m2-game/src/campaign.rs`, `menu.rs`): `Campaign::all`, `available`,
`complete` follow those rules; `campaign::tests::install_campaigns` plays
every campaign by always taking the first available level and reaches every
level (Campaign_01 17 of 17, Campaign_Exp_03 11 of 11). Progress per
campaign (state, medal, hidden per level, and the last campaign) is
`campaigns.sav` (SDL) in m2's profile. Movie-only levels (the intro) are
done on reaching the map. A won level counts as bronze [I]; medals by
ExtraConditions, carried heroes, starting shops and the aftermath's campaign
statistics are not done.

## 6. Not done

* m2 reads the shipped game's saves (§7) but does not write them; the game
  cannot read m2's. Of an original save, the running script threads, unit
  tasks and behaviour state, production orders, items and spells, music and
  statistics are not read (§7.5).
* `sshot.dds` is not written; Save/Load show the mission picture instead.
* Shop missions are listed when present, without an ownership check.
* Campaign saves record the campaign and level; loading one plays on, and
  winning it completes the level.

## 7. The original game's saves

m2 lists the shipped game's own saves in LOAD_GAME beside its own and loads
them, and can write a save the original game loads (§7.8). m2 never writes
or deletes in the game's profile: `Game::save_orig` and `m2 --headless
--orig-save OUT` write into a new folder the caller names.
Code: `crates/m2-origsave` (folder, cipher, fog map), `crates/m2/src/world/
origsave.rs` (`World::from_original`), `Game::load_orig`,
`SaveStore::list_all`.

Labels: **[R]** observed with REA (static, with the Evidence id), **[S]**
checked against real saves (three quick saves of `single_01` at days 3, 5
and 7, made with the hidden oracle copy and `tools/oracle/quicksave.js`;
not committed), **[U]** unconfirmed or inferred.

REA Evidence used below: decompile-all of Majesty2.exe
`ev_9aafb6b4…2f97`, scene.dll `ev_8570f4d5…4196`, gembase.dll
`ev_1cfb95c3…c4bc`, base.dll `ev_28efdd31…9da`; live calls: base.dll
`search_procedures Cipher` `ev_34214930…7378`, `eCipher::Init` 0x1000f5f0
pseudocode `ev_e22e6d34…bf37`, Majesty2.exe imports `ev_2e15a4bd…8944`,
base.dll exports `ev_a0986348…b6ed2`, hash 0x751410 instructions
`ev_e2d0ff46…abd9`, table bytes at 0x8c6d80 `ev_de5e2d2c…887f`, reader
0x72efc0 instructions `ev_c7142357…0b7b`, scene.dll
`eTriggers::LoadFrom` 0x100d7910 `ev_608e9100…78e7`, `eQuantControl::Load`
0x100ca1a0 `ev_494ab1d0…c5a3f`.

### 7.1 Folder

`Documents\majesty2\profiles\<id>\saves\singles\save<N>` (campaigns:
`saves\campaigns`) [S]. Files: `info.sav` (plain SDL: `name`,
`campaing_id`, `origin "dir:mission"`, `savemethod`, `systime`, `day`) [S],
`map.sav`, `mission.sav`, `state.sav` (enciphered SDL) [S],
`kingdoms.fogmap.tga`, `sshot.dds` [S]. The quick save entry 0x4ac480 →
0x4abb70 [R exe decompile] writes them; `xScene::eManager::Store`
0x100bedd0 writes scene layer 1 to `map.sav`, 2 to `mission.sav`, 4 to
`state.sav` [R scene decompile; S]. `M2_ORIG_PROFILES` overrides the
profiles folder (tests).

### 7.2 Cipher

* Header `"m2s "` then the version `"v1.1"`; no header means plain SDL; the
  reader 0x72efc0 refuses versions from `"w1.1"` up [R exe decompile +
  instructions `ev_c7142357…`; S].
* Body: AES-128 ECB blocks (`xCrypt::eCipher` imported from base.dll:
  `Init` 0x1000f5f0 builds the key schedule with key length 0x10 from the
  MD5 of the key string, `Encrypt` 0x1000f480, `Decrypt` 0x1000f4d0) [R
  `ev_e22e6d34…`, `ev_2e15a4bd…`, `ev_a0986348…`; S: decrypts to SDL].
* Key string: 15 bytes `(~seed[i]) ^ h`, a 0 byte becomes `'X'`. The seed is
  15 immediates the reader and writer 0x72f3e0 store on the stack
  [R `ev_c7142357…`]. m2 does not ship it: `KeySeed::from_exe` finds the
  stores in the player's Majesty2.exe and checks them against their MD5 [S].
* `h`: low byte of the hash 0x751410 (`a = (a >> 8) + T[(c ^ a) & 0xff]`
  from 0; `T` at 0x8c6d80 is the standard CRC-32 table) of the file name
  after the last `/` or `\` (v1.1; 0x74ec30) or of the whole path (v1.0)
  [R `ev_e2d0ff46…`, `ev_de5e2d2c…`; S: 0xf0 map, 0xab mission, 0x0a state].
  For v1.0 m2 tries all 256 values and keeps the one whose text is SDL [U:
  no v1.0 save was seen].
* The writer pads its buffer to `len + len % 16` and enciphers
  `ceil(buf / 16)` blocks, so the last block carries stray bytes; the text
  ends at the first NUL [R exe decompile 0x72f3e0, 0x72fbd0; S: re-enciphered
  layers equal the files but for the last block].

### 7.3 Fog map

`kingdoms.fogmap.tga`: TGA type 3, 8 bpp, descriptor 0x20, 512 wide and
512 × kingdoms high; per kingdom 0x8000 bytes of bits, cell
`i = ix * 512 + iy` at bit `0x80 >> (i & 7)` of byte `i >> 3`, kingdoms in
the order of the kingdoms block (writer 0x59c150, 0x4d0f40, list 0x6548e0;
loader 0x59c370) [R exe decompile; S: plane count = kingdoms, `FogMaps::
write` gives the file back bit for bit]. The bytes as pixels are [U]: m2
reads them as bits only.

### 7.4 What is read

| Save | m2 | Label |
| --- | --- | --- |
| `mission.sav` = a `.mi` with the save's entities, kingdoms, treasuries, diplomacy, tags, zones | `World::load_docs` with `map.sav` | [S] |
| `{"quant_control" {quant N}}` (+0x40, game ms; also sets the global quant) | `clock.time_ms` | [R `ev_494ab1d0…`; S] |
| `quant_control {speed}` (scene.dll Store 0x100c9ce0 writes the top of the speed stack, Load 0x100ca1a0 `BeginSpeed(S, 20)`) | `Command::Speed` | [R `ev_494ab1d0…`, scene decompile-all] |
| `days_counter {timer F}`: eQuantTimer, seconds left, negative = not armed; load `deadline = now - round(F * -1000)` (gembase 0x1000fbc0, store 0x1000fb80) | `DaysCounter::load` | [R gembase decompile; S: 0 < left ≤ 45 s] |
| `health {value_new {max} {current}}`: `max` only when not the prototype's, `current` only below `max` (0x56ced0 / 0x56d2e0) | `hp`, `max_hp` | [R exe decompile; S] |
| `level {maxlevel} {currentlevel} {currentexperience}` (0x56a9e0; `currentlevel` → +0x1c, experience → +0x24) | `fighter.level`, `level` | [R exe decompile; S] |
| `ideath {is_alive 0}` | `alive = false` | [U: no dead entity in the saves seen] |
| `extenders id {unit {owner_building} {in_building} {personalcashcard {treasurekeeper "money" N}}}` | `home`, `inside`, `gold` | [S] home and purse checked, `in_building` [U] |
| `building {in_build} {cashmachine {accounts {tax "money" N} {personal "money" N}}}` | `in_build`, `gold` = sum of accounts | [U] sum as the building's gold |
| `state.sav helper/triggers` names: `LoadFrom` (layer 4) sets flag bit 0 (on) | `TriggerState.on` | [R `ev_608e9100…`; S: names resolve] |
| `mission.sav helper/quests {launched} {state}` | `QuestRun` | [S]; `launch_time` meaning [U] |
| `state.sav camera_serializer {camera {pos x y z} {distance}}` | camera target and distance | [S]; yaw, fov not set |
| fog map | `WorldFog::set_cells` | [S] |

### 7.4b Read since the save writer work (REA Majesty2.exe session, script.dll decompile-all `ev_6942eb81…3b31`)

| Save | m2 | Label |
| --- | --- | --- |
| `trigger.script_threads {inherited {thread …}}` (script.dll scene writer 0x100d6700, loader 0x100d64e0, eInstance::Load 0x10017a50, eStack load 0x100166a0): a thread's eval frames name the suspending command it waits on — every `delay`, `delay_days` and message box splits its list, a thread at the i-th of S such commands has S−i five-valued frames; the data stack holds a box's title, text, picture, kingdom, a delay's argument, `delay_days`' days counted | `Mission::resume` at that command: a message box is shown again and waited on, `delay_days` keeps its deadline, `delay` restarts | [R decompile; S: 6 of 6 threads of the three saves, 4 of 5 in later game saves] |
| threads inside nested `if`/loop frames (`[0, 2, 93, 91, …]`): within one action list the number of eval frames plus leading `{data error}` entries stays the same, a later command's frame chain is a prefix of an earlier one's, the deepest frame reads `N 0 1 0 state` (`delay`: seconds waited as a float, `delay_days`: days counted, box: −1) | `Mission::resume` at that command; a `delay` resumes with `d − state` seconds left | [S: mission_start at its 1st, 3rd, 4th suspending commands (21+2, 16+7, 11+12 frames + errors), 5 of 5 threads of a later game save] |
| `spawner_extender {sp_executor / sp_global_executor NAME CLASS {spawned_entities {smart_cont {entity_id X}…}} {first_execute b}}` (Store 0x688d40; Lair store 0x68b7a0 list and `first_execute`, City store 0x68fac0 list only; timers not saved) | `SpawnerExtender` rebuilt by name, the lists filled, so homes are not filled again after a load | [R `ev_c164ffd7…986b`; S: after 600 ticks from the day-10 save only script bears and AI-hired hunters are new] |
| `behaviour` (Load 0x4b4550 / Store 0x4b5c20): `is_start` +0x30, `is_force` +0x31, `is_attack_mode` +0x33, `is_safety_mode` +0x34, `is_lock_safety_mode` +0x35, `use_speed_elixir` +0x36, `safety_timer` +0x40 / `updatetimer` +0x44 as seconds from now (0 none), `current_task` +0x1c (name from vt+0x14), `new_strategy` +0x60, `current_strategy` +0x64, `fighter` +0x68, `attack_target` +0x38 | unit flags, timers, strategies, target; the task resumed with its target (`target`/`buildingid`/`entityid` inside it) | [R exe decompile-all; S: names resolve] task names m2 has no task for are noted |
| `entity_seller {orderindex} {tradeorder NAME TYPE 1 {"callback dda serializing" {"Callback name" RecruitHeroOrderCallback / InventionOrderCallback …}} {Progress} {"Payer ID"} {"Order id"} {"Commodity type"}}` (seller store 0x589600, load 0x589bc0, TradeOrder store 0x44b110); `state.sav production_manager {order SELLER {type "recruit"/"invent"} {started} {seller} {commodity_type} {commodity_id} {purse} {trade_order} {uid}}` (registered 0x8692f0) | recruit orders → the guild's hire list, inventions → `magic.labs` research, with progress; `rest` (BuyRestOrderCallback `{owner id}`) → the hero is inside the seller and heals there (CommodityRest 0x442bd0); the writer drops a rest order whose hero is no longer inside | [R exe decompile-all; S] rest progress and new rest orders [U] |
| `autofog_zones` (store 0x5331e0, layer 4: `{not_opened …}`) | the zones still closed | [R decompile] format beyond single_01 (no zones there) [U] |
| `musicstorer {playlist NAME {pausemin} {pausemax} {playposi} {songs "" …}}` (song names without `.mp3`) | the playlist started again (`Event::Music` / `Event::Ambient`); the writer puts the music and ambience asked for last into `main_music` / `ambience` (not kept in m2's own saves) | [S] position in the song [U] |
| items: `m2inventory {allitems}` — Weapon 0x58d380 (`w_base`, `weapon_name`), Armour 0x64ac40 (`type class grade`), HealthPotion 0x650400 / ManaPotion 0x64f620 (`bottle_base {cost}`, `effect`), Elixir 0x64dfb0 (`perk`, `type`), Enchant 0x4f8ff0 (`base_inventory`, `name`, `perk`, `type`), Artefact 0x64ce10 (`name`, `perk`) | `fighter.items` | [R instructions `ev_27b57fd2…eae7`, `ev_1b12ce88…ab6c`, bytes `ev_6cf44bc9…50e`, `ev_5251c314…082d`, `ev_d1515df6…bbe5`; S: item count per unit] |
| `actionmanager {actions {action {name}}}` | `fighter.active` | [S] |
| `motivator {current_motive} {source_motives}` | unit motive values | [S] |
| laboratory `{inventedinvention}`, kingdom `spellbook` | `World.inventions` | [S] |
| `upgrades {currentupgrade}` | building upgrade | [S] |
| `state.sav game_statistic {stat_record …}` (record writer 0x675690: money +0x14, player_heroes +0x18, enemy_heroes +0x1c, monsters +0x20, player_buildings +0x24, enemy_buildings +0x28, loseFlag +0x2c; section registered at 0x86e340, name 0x8b13a0) | `World.stats` (end screen) | [R exe decompile; S] |
| `camera_serializer {camera {yaw}}` | camera yaw | [S] |

### 7.5 Not read (rebuilt as at a mission start, and printed on load)

The day timer's half-day phase restarts from the read state.

### 7.6 Thread numbering, outer counters, rest progress (written by m2)

Threads with no template thread of the save at their command (the
`randomizer`, message-box waits) are written from the script's atom
numbers (orignodes.rs) [O, through REA decompile-all of scene.dll and
script.dll]: scene.dll compiles each trigger in file order into one atom
collection, its action list (0x100d63b0) and then its condition
(0x100d6ab0), commented and `{disabled}` triggers too; every atom made
takes the next collection index (eAtom::eAtom 0x1001a870 → eCollection
AtomAdd 0x10017ec0), the block first and then each argument value
(LoadValue 0x10018930). A list counts 3 + its commands, a condition 2 + its
term (1 when empty). A command counts as its exe class's parameters (one
pair of vtable slots each in the constructor): `Spawn` (zone / random
zone) 9, `Set spawn prog` 5, `Waypoint` 5, `Go safety building` 3 (zone
5), `Fog of war` 3, `Update spawner` 4, `Health lock` 4 (class 5),
`camera.linked_trajectory` 3 (script 2), `music` 5, `Message box` 6,
`Change player gold` 3, `Update quest` 3, `css.play` 2, `Lose mission` 2,
`delay` / `delay_days` 2, `if` / `while` 1 + condition + body; terms
`Arrival` 4 (tagged) or 3 (player unit), `Building exist` 6, `Annihilation`
2, `Random` 4, `or` / `and` 1 + their terms, `!` 1 more. Eval frames: the
root, root + 2, the commands after the current one (last first, "id 0 0 0",
a delay's frame with a fifth 0), then the current one ("id 0 1 0 state");
`{data error}` fills the data stack to commands + 2 − frames. Checked: the
numbers reproduce every frame of the game saves' threads: mission_start,
4houses and 5houses (save0-2), 2houses at its box (212, 214, 218),
3houses (187, 189, 198) and ogre_near_castle (101, 103, 135, 133, 130,
124) [S: sav2 game_ctrl, game_v2]; the randomizer's (root 351, commands
354 / 363 / 365 / 370 / 384; an `if` is 5 atoms + term + body, a `while`
2 + term + body, script.dll eAtomIf / eAtomWhile [O]) stay predictions
[I]: no game save holds a
randomizer thread, not even save0 at the first message box: its
`Randomization` term is the randomizer mode (the mission menu's
`but_random` box, RandomizationManager +0x3c [O]), off in those games and
in m2 unless the box is ticked (docs/missions.md §4); the profile file
m2native.profile now also holds the boxes, `{randomizer {rnd_camp N}
{rnd_single N} {rnd_mplayer N}}` as the game's profile does (0x4ae060),
and m2's state saves the mode with the zones RandomizeALL moved
(STATE_VERSION 29), so the term keeps its value after a load; the round trip test reads them back [R: m2's own writer].
A thread inside an `if` / `while` body keeps the body block's frame (`if +
4` / `while + 1`, `id base 1 1`, the base the commands finished outside),
then the body's commands after the current one and the current one, all
with that base; the `if` / `while` frames themselves are gone (eStack
0x10016210 pops a frame before its atom's Execute and pushes the atom it
returns with flag 2); `params` is 1 + the nesting depth; a pending `if`
frame carries -1 (its branch index, 0x1000cf80) [O script.dll; I: no game
save has a nested thread]. m2 writes and reads them (orignodes.rs
`body_ids` / `find_path`, `Mission::thread_paths` / `resume_path`). A
command or term with no known count (or a thread inside an
`entity.for_each`) is still left out and named in the notes.

Outer `delay_days` counters: DaysScriptCounter (0x707570) Load (0x707420)
calls Start and then sets the count, and the day event (0x6ad085, handler
0x707460) raises every started counter, so every pending `delay_days`
frame of a loaded thread counts the days since the load [O]; m2 writes
the template's value plus the days played since (0 in four saves, 2 in two
later ones: loaded and played two days [S]).

Rest orders: CommodityRest (0x442bd0) heals while progress × the resting
time is below the healing time, so the progress is the elapsed time over
the resting time [O / I]; a kept rest order is written with the template's
progress advanced by the time played since the load (below 1).

`skeleton_base` (scene.dll `entity_skeleton_base.cpp`, load 0x100142d0):
bone poses of skinned entities (`{state id {"bone/position" …}
{"bone/orientation" …}}`); m2 draws no saved poses, so it is not read; the
writer keeps the template's block, and the game only warns and skips a
state whose entity is gone [O].
The world gets the port's own random seed.

### 7.7 Thumbnail

`sshot.dds`: 256 × 256 DXT1, one level, 32896 bytes, header flags 0x1007,
pixel format FOURCC `DXT1`, caps 0x1000 [S]; the game grabs the screen
(Majesty2.exe 0x613740 `tmp_sshot.dds`, 0x6150d0 `/sshot.dds`, 0x66fc00
`sshot.dds`) [R decompile]. With a renderer (`m2 --shot OUT.png
[--orig-load DIR] --orig-save DIR`) m2 writes the rendered scene without
the interface, its middle square scaled to 256 × 256; headless it writes
the map's `mission_image.dds` scaled (`m2_origsave::sshot`) [S: the game
loaded both; it shows the picture only in its load list].

### 7.8 Writing

`World::to_original(template, extra)` (`crates/m2/src/world/origwrite.rs`)
and `m2_origsave::write_save` (refuses a folder that is not empty). The
layers start from a template — the original save the world was loaded from,
or the map's `map` and `.mi` for a port game — and only what the world holds
differently is edited (`m2_origsave::edit`, a span editor that keeps the
rest byte for byte; floats like the game's `%g`):

* `map.sav`: `quant_control {quant}`.
* `mission.sav`: units removed in play, with the entities linked under them,
  their extenders, links and `{unit id}` / `{guildentity id}` lines;
  position, health (`max` only when not what the load gave, `current` only
  below `max`, as the game's writer), level, experience, purse, home,
  building gold (the tax account takes the difference), items when changed;
  new units as an entity (nationality, level, health) plus extenders (home,
  purse, items), listed in their home and guild; treasuries, `days_counter`,
  quests `launched`/`state`. Bodies the template shows dying stay as they
  were.
  Spawner lists (`spawned_entities`: ids alive in m2 or dead in the
  template) and `first_execute`; `current_task` left out when m2's task is
  not the one read (the game picks one on its next update); the seller's
  recruit/invent `tradeorder`s rebuilt (template text kept for an order
  still running, new ones with `Order id` `<prefix>_<orderindex>`,
  `orderindex` moved on); `quant_control {speed}` when not 1;
  `autofog_zones`. Buildings put up in play are written with their parts:
  the ground stamp (`building {stamp}`, `xform scale` of the `.def`), one
  entity per `"structure" {place DUMMY NAME}` linked to the building at
  DUMMY, the scaffolds of the levels built left out and named in `placer
  {state DUMMY {unlinked}}` [S: the game's level-1 warrior guild: l0/l1
  scaffolds unlinked, 219 linked parts]. The pieces of a building gone in
  play go with it: the game stops loading at a piece whose
  `buildingpiece {ownerbuilding}` is missing ("Building piece …: missing
  owner building!", BuildingPiece load 0x540880, then ExitProcess(1))
  [R decompile; S: Frida hook on ExitProcess, oracle run].
* `state.sav`: camera, `game_statistic`, `helper/triggers`,
  `production_manager` (orders of the sellers m2 wrote rebuilt, template
  text reused by `trade_order` id, new ones with a synthesized `uid`), and
  the script threads: a template thread of the same list at or before the
  command is cut to that command's frame depth (the node numbers are known
  only from such a thread), the deepest frame's state and the data stack
  set from m2's wait; threads with no such template thread are dropped
  with a note.
* `info.sav`, `kingdoms.fogmap.tga`, `sshot.dds`.

Live check [S, hidden oracle copies, `tools/oracle/sandbox.js` +
`quickload.js`]: `sandbox.js` points io.dll's cached Documents path
(`xIo::MyDocumentsPath` 0x1000a260, buffer io.dll+0x2a128, pointer
+0x2a118) at a copy of the profiles, so the game never touched the
player's folder (sha256 of all its files equal before and after).
`quickload.js` calls the F9 path 0x4abfb0 (→ 0x4abde0 → 0x4e0db0), lets the
game play ~1500 frames and quick saves (0x4ac480).

| Save loaded by the game | Loaded | Played | Its own quick save afterwards |
| --- | --- | --- | --- |
| the game's own day-7 save (control) | yes | day 7 → 9 | written, read by m2 |
| m2's write of it, 0 ticks (mission layer byte-identical to the template) | yes | day 7 → 9 | written (2927 entities), read by m2 |
| m2's write after 600 ticks (30 units added by m2, positions, health, purses changed) | yes | day 8 → 10 | written; the 30 m2 units are in it; read by m2 |
| m2's write after 2400 ticks of the day-10 save (spawner lists, tasks, orders, a synthesized `mission_start` thread at `delay 240`) | yes (after the piece fix) | day 10 → 12 | written; the thread went on to its next `delay 90`; read by m2 (106 lines equal) |
| the same with a warrior guild bought by m2 and a rendered thumbnail (`--shot`) | yes | day 10 → 12 | written; the guild kept with its 220 linked parts; read by m2 (104 lines equal) |

Before the piece fix every save written after 2400 ticks (also by the
round-1 writer) ended the game while loading: a destroyed guild_hunter
(0xc61) had been left out but its pieces kept [S: crash hook evidence
`ev_103bb8db…7a162`, loads `ev_3aec9519…e475`, `ev_78a395f5…a6a1`].

A first writer that added `health`/`level` blocks the game had left out
(prototype defaults) loaded but made the game's next save throw
`xScene::eManager operation was not completed (scene_manager.cpp, 88)`; the
writer now leaves out what the load gave.

Not written [U]: task details beyond leaving out a changed `current_task`,
threads with no template thread before them in their list, `musicstorer`
changes, other order types. Buildings and units the port added get ids
from the port's counter (0xf8xx in the test), building parts ids above
every id in use; the game kept them.

The game's logs (`Documents\majesty2\M2_Debug.log`, `M2_Error.log`)
cannot be pointed at the sandbox: `LogManager::GetStdLogFileName`
(0x4b2bd0) builds the name from `xIo::ProfilePath` once and the log
object (0x7509e0 → 0x750c30) opens it while the game starts, before Frida
attaches. `tools/oracle/keeplogs.ps1 -Save DIR` / `-Restore DIR` copy
them away and back (restore only when no Majesty2.exe runs).

### 7.9 Tests

* `crates/m2-origsave` unit tests: layer hashes, `'X'` for a 0 key byte,
  cipher round trip, fog bits round trip.
* Env-gated (`M2_ORIG_SAVE` = save folders joined by `;`, `M2_GAME` the
  install): `m2-origsave/tests/oracle_origsave.rs` (key from the exe,
  decrypt, parse, re-encipher, fog write);
  `m2` `world::origsave::tests::original_saves_load_and_play` (clock, day,
  timer, treasuries, entity health/max/experience, homes, purses, fog,
  triggers, 400 ticks); `saves::tests::install_original_save_loads_as_game`.
* `m2` `world::origwrite::tests::original_save_written_reads_back`
  (`M2_ORIG_SAVE`): load, 100 ticks, write, read back: entities, health,
  experience, purses, homes, item counts, treasuries, day, clock, triggers
  and the player's statistics equal. Run on the three saves and on the
  game's quick saves of m2-written saves (reverse round trip).
* `m2` `world::origwrite::thread_tests::threads_made_from_an_earlier_position`
  (`M2_THREAD_PAIR=A;B`, B a later game save of the same game): every
  thread of B made from A's earlier thread of the list equals B's but for
  the deepest state and outer `delay_days` counters [S: 5 pairs, 10
  threads].
* `m2tool orig-cat SAVEDIR map|mission|state` prints a layer.
* `saves::tests::original_saves_listed_read_only`: listing, no delete, not
  a quick-save slot.
