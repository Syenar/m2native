# Missions: triggers, quests, victory and defeat

How a mission's script runs: the triggers and quests a map defines in its
`.mi` file, the conditions and commands they are made of, and how the game
decides a mission is won or lost. Reimplemented in `crates/m2-game/src/mission`
(data model, trigger and quest state machines, command interpreter) and
`crates/m2/src/world/script.rs` (the terms and actions the world answers).

Conventions as in [gameplay.md](gameplay.md): **[O]** observed in the
decompiled code or the shipped data, with an address; **[I]** inferred;
**[U]** unknown. Addresses are in `Majesty2.exe` (image base 0x400000) unless
prefixed `scene.dll` (image base 0x10000000). All addresses were read with REA
(the scene.dll ones in a live REA session, the exe ones in REA's decompile-all
output).

## 1. Where the script lives

A mission `NAME.mi` (an SDL document beside `NAME.map`) holds, among others:

| Node | What |
|---|---|
| `helper/triggers` | the triggers: `{"name" {condition ...} {actions ...} [{disabled}] [{autoreset}] [{on}]}` |
| `helper/quests` | the quests: `{"name" {state Active} {launch_condition ...} {victory_condition ...} {defeat_condition ...} {victory_reaction ...} {defeat_reaction ...} {quest_data ...}}` |
| `helper/zones` | named circles (`{"circle" {name ...} {position x y} {radius r}}`) the terms and spawns refer to |
| `helper/waypoints` | named paths for the `Waypoint` command |

Of the 75 missions in the base game and the three expansions, 70 have
triggers and 56 have quests (814 triggers, 305 quests in all; counted by the
install test, section 7).

An item written `{## "name" ...}` is one the editor has commented out: it is
parsed and skipped [I: the shape is consistent across all missions and the
items it marks are the ones a mission's other items never reach; the `##`
string sits in scene.dll's script reader, REA `search_strings "##"`].

## 2. Triggers (scene.dll `xHelper::eTrigger`) [O]

Object layout: +4 condition, +8 action list, +0xc flags (bit 0 on, bit 1
disabled, bit 2 autoreset), +0x14 timer. The DDA reader 0x100d4f30 reads
`disabled`, `on`, `autoreset`, `condition`, `actions`.

* `eTriggers::Quant` 0x100d7850 runs every trigger, only in game mode and
  while the quant control is not paused (+0x3c == 0).
* `eTrigger::Quant` 0x100d4d90 does nothing until its timer (0x10013410 with
  0.25 s) is due, and nothing while disabled. An `autoreset` trigger is set
  to the value of its condition (true when it has none). Otherwise a trigger
  that is off turns on when its condition holds; it never turns off by
  itself, so it fires once.
* `eTrigger::On` 0x100d4bb0: when the state changes on an enabled trigger,
  turning on starts the action list (vt+0xc), turning off resets the
  condition (vt+0x10).
* `eTriggers::HandleEvent` 0x100d79f0: event 0x331e (mission start / load)
  initialises every trigger's condition (vt+0xc).

A `{condition ...}` block compiles its **first enabled child only**; with
none, the condition is the constant `"1"` (`eScriptCondition::Store`
0x100ed270). The containers `and`, `or`, `not` (`eST_Sequence`, `eST_Not`)
and the constants `true`, `false` are scene.dll terms; everything else is a
game term compiled to an xScript atom.

Commands of the same engine: `delay` (`eSC_Delay`, string at 0x1011f8b0,
seconds), `if`, `while` (`eSC_If`, `eSC_While`; a `while` may have no
condition, a loop forever), and the camera trajectory command 0x100ea570
which writes `{"camera.trajectory" n}{delay x}`.

## 3. Quests (`Game::SC_Quest`) [O]

* Constructor 0x669200: +8 launched, +9 disabled, +0xc state, +0x14 quest
  data, +0x1c name, +0xf0 timer, +0xf4 launch time, +0xf8 / +0xfc / +0x100
  launch, victory and defeat conditions, +0x104 / +0x108 victory and defeat
  reactions. DDA 0x669630 (`launched`, `state`, `launch_condition`,
  `victory_condition`, `defeat_condition`, `victory_reaction`,
  `defeat_reaction`, `quest_data`, `atoms_data`); quest data DDA 0x6694f0
  (`Counter_type` ...); save reader 0x668cb0.
* State: Active 0, Victory 1, Defeat 2.
* A quest condition is compiled as `"{expr " + condition + "}"` (0x6663f0);
  an empty condition is false: the three conditions come from the factory
  at DAT_00ad0388 (= 0x666f40, set by 0x86d990; object 0x18 bytes, ctor
  0x6667b0, vt 0x8afaec), whose test (slot 5, 0x666a90) starts from false
  and evaluates the terms only when slot 9 (0x6664f0, "no terms": +0x10
  null or its list empty) is false [O, REA procedure_assembly]. So a quest
  without a victory condition never wins and its defeat condition stays
  live (11 quests: single_06's and 22_attack's `donot_destroy_castle`,
  11_tutorial's `player_castle`, 43_imp's `defend_tradepost`, mp_05's
  statues, 12_tradepost's `wait_for_caravan`, 10_exp_03's
  `do_not_destroy_enemy_castle`, pp12's `dfgdfg`); the port took them as
  won at once until this. Event 0x331e reinitialises them (0x666120).
* `Quests` quant 0x6675b0: in game mode, every 0.25 s (timer 0x48f760 with
  0x3e800000), each quest in list order runs 0x669310.
* Quest quant 0x669310, for a quest that is Active and not disabled:
  1. not launched and the launch condition holds: event 0x6ad19e (quest
     launched), 0x668ab0 sets launched and the launch time, 0x669020 adds the
     quest banners (`QuestBannerManager` 0x6683b0);
  2. launched: if the victory condition holds, the banners go (0x6690e0,
     0x668060), the victory reaction starts, the state becomes Victory and
     event 0x6ad1a0 (name, state) is sent; else if the defeat condition
     holds, the same with the defeat reaction and Defeat.

  Launch and victory can happen in the same check. Victory is tested before
  defeat.

The port gives a quest with an empty or missing defeat condition a false
one, so it never fails. [I] Under the empty-is-true rule of 0x6664f0 such a
quest would fail at its first check whenever its victory condition does not
hold yet, which the shipped missions plainly do not do; where the exe skips
an empty defeat condition was not found **[U]**.

## 4. Terms (conditions)

| Term | Meaning | Source |
|---|---|---|
| `Mission start` | true once the mission runs | [I] event 0x331e |
| `Quest complete {quest} {state}` | the quest's state is `state` (default Victory); unknown quest → false | atom 0x704710, term ctor 0x7048e0 [O] |
| `Trigger complete {trigger}` | the trigger is on | [I] |
| `Annihilation {Entity type "All tagged"} {tag}` | no tagged entity is alive (true when nothing has the tag) | `AllTagAnnihilation` 0x6fd320 [O] |
| `Annihilation {Entity type Tagged} {tag}` | some tagged entity is dead | `TagAnnihilation` 0x6fd120 [O] |
| `inverse` on a term | the result is negated (`{! ...}` prefix) | 0x6fd0c0 [O] |
| `Arrival {Observe type ...} {zone} {count}` | Player unit / Tagged entity / Entity model in the zone, at least `count` | tagged 0x6faea0 [O]; others [I] |
| `Arrival {Observe type "Named entity"}` | no zone → **false** in the port: 0x6fab70 packs true when eZones::Find finds nothing, yet in the game single_01's `visit_mage` (an `or` with a zone-less, name-less one) stays unlaunched until `ogre_near_castle` (record_quests.js, §8) [O]; why is [U]. No name → any entity in the zone | 0x6fab70 [O] |
| `Building exist {kingdom} {building} {count} {operation} {zone} {completely_built}` | the number of the kingdom's buildings of that raw type (scene building list 0xacad98; with a zone, those whose position is inside it), compared as unsigned integers with `count`. A finished building and one being upgraded always count; one under its first construction counts only when `completely_built` is off. Unknown kingdom, or a named zone that is not found: error and false. | 0x6eea00 [O] (MCP procedure_assembly ev_9c29a7d2fe32c7ef7d63d0b12ec6330e7b49feba78a7d9ad45795bca615ab0cf) |
| `Tags count`, `Check player gold` | counts compared with `Operation` | [I] |
| `Check health {tag} {operation} {health}` | percent = round(hp / max × 100); `==` / `!=` with a 0.05 tolerance; every tagged entity overwrites the result, so the last one decides | SC_CheckHealth 0x6f7bb0 [O] |
| `Counter {type raw}` | the kingdom's living entities of the defs plus those ordered at its guilds **equal** `count` | raw_counter 0x7071f0 / 0x706bf0 [O] |
| `Counter {type tags}` | entities with the tag (units only while alive) equal `count` | tags_counter 0x7064c0 [O] |
| `Check level {level}` | some matching entity (tag, name or raw) has at least `level` | SC_CheckUnitLevel 0x6f5e10 / 0x6f5fd0 / 0x6f6070 [O] |
| `AI task active {type all/any} {tag} {zone} {task}` | the tagged entities (in the zone) running protect (ProtectEntityTask), sleep (SleepTask) or the aggressive mode; all: every one and at least one; any: one | 0x6f8a30 / 0x6f8b00, checkers 0x6f93e0 [O; task names I] |
| `Flag exist {kingdom} {flag_type} {cost} {type raw/tag/zone}` | a flag of the kingdom of that type worth at least `cost` on a matching entity or in the zone | 0x700060 / 0x700ad0 / 0x700a50 [O; type names I] |
| `Invention exist {kingdom} {invention}` | some matching building of the kingdom and the kingdom has the invention | 0x6f17e0 / 0x6f18c0 [O] |
| `Player spell casted {spell}` | the last spell cast (event 0x6ddd29) is this one; never reset | 0x703f00..0x704180 [O] |
| `Counter {type days} {count} {current}` | days since first checked + `current` ≥ `count` | [I] |
| `Random {MaxRndValue} {Operation} {Value}` | a draw in 1..=MaxRndValue compared with Value | [I: range] |
| `Randomization` | the randomizer mode is on: RandomizationManager +0x3c (eval 0x418630 → 0x41b0d0), set on event 0x3304 (0x4094b0 → 0x41b0b0, "Randomizer::EnableRandomization") from the multiplayer server's randomizer mode, or in a single / campaign mission from the mission menu's `but_random` box (profile +0xaaccd / +0xaaccc, 0x607b60 / 0x6035e0); m2 reads the same boxes (saves.rs `SaveStore::random`) and the lobby setup's mode; off in every game save read (no randomizer thread) [O, S]. With it on, RandomizeALL 0x41c960 moves and copies the flagged map entities at the start and the `N@name` helper zones (0x41c110) (world/randomize.rs); the mode is saved (STATE_VERSION 29) [O] |
| `Autolaunch` | true | [I] |

Operations in the data: `==` (365), `<<=` (48), `>=` (43), `<<` (3), `!=`
(1); `<<` is "less than" [O]: the comparer 0x6ebb60 knows `==`, `!=`, `>`, `<<`, `>=`, `<<=` and returns `value < count` for `<<` (`>` is a single character; `>=` is false on NaN). Its only caller is 0x6eba30, which passes the measured value first (MCP procedure_callers ev_3f09fcbab6c3e660f57011fd9b1de98f653e078bf1333ec23ec66379fb8da6e7; bodies in exe-decomp 0x6ebb60.c, 0x6eba30.c). `Building exist` (0x6eea00) tests the same six strings and compares the building count unsigned (`==` SETZ, `!=` SETNZ, `>` SETA, `<<` SETC, `>=` SETNC, `<<=` SETBE; any other string leaves false) [O] (ev_9c29a7d2fe32c7ef7d63d0b12ec6330e7b49feba78a7d9ad45795bca615ab0cf). Port (`crates/m2/src/world/script.rs`): follows `completely_built` and the missing-zone rule; it still counts any kingdom when the kingdom name does not resolve, and also matches a building class, where the game wants the exact raw type.

## 5. Commands

Run by the interpreter (`mission::run`): `delay` (seconds), `delay_days`
(game days; `SC_DaysDelay` 0x6eb5f0 / 0x6eb740 suspends until enough days
have passed [O]), `if`, `while`, `entity.for_each` (body per selected entity,
which is the body's `script` entity), `Rnd_command` (one child at random),
`con` (console line), `Update trigger {trigger} {enabled on|off}`,
`Update quest {quest} {enabled on|off}` (the quest's disabled flag, +9),
`Win mission`, `Lose mission`.

`Win mission {Kingdoms "..."}` (atom 0x6e0a70) [O]: with no kingdoms, the
local player wins (0x5a3310(client, 0)). Otherwise each listed kingdom gets
event 0x6ad01d (won) and, when the player's is among them, the player wins;
every other active kingdom gets 0x6ad01e (lost), and the player loses when
theirs is one of those. `Lose mission` is the mirror [I: the atom near
0x6e12b0 was not read line by line].

Carried out by the world (`m2/src/world/script.rs`, orders in
`world/orders.rs`, the rest of the script state in `world/mstate.rs`):
`Play ambient`, `Play music`, `Spawn` (zone spawn, random
zone; fx spawn is presentation only), `Set spawn prog`, `Set rnd spawn prog`,
`Update spawner`, `Go safety building`, `Change player gold` /
`player.change_gold`, `Change fraction`, `Delete entity`, `Diplomacy`, and:

* `Set spawn prog` (SC_SetSpawnProg, factory 0x6bb8d0 registered at
  0x8717d3; script functions 0x6b9aa0 subject, 0x6b9b70 tag, 0x6ba6a0 raw) [O]:
  * The targets are the subject, the tagged entities or the raw's entities.
    With `Zone` (13_giant_ogre is the one mission that has it) only those
    inside that zone are taken.
  * Each target gets a `spawner_extender` if it has none (0x6b9a50).
  * Then 0x689dd0 sets the local list (`Spawn_prog`) and 0x68a340 the global
    one (`Global_prog`). A missing property sets an empty list, so the 435
    local-only commands also empty the global programs and the 92
    global-only ones the local programs.
  * Every set drops the old executors and builds new ones (timer 0, nothing
    spawned yet, First wave pending), even when the name is the same.
* `Set rnd spawn prog` (0x6bbc40) [O]: for each entity, one name is drawn from
  `Spawn_prog`, then one from `Global_prog`, each with `(r >> 8) % n` on the
  synced randomizer. A side whose list is empty is left as it was.

* `Message box` (SC_MessageBox atom 0x6ea810, ev_256169c5…) [O]: for the
  local player's kingdom outside multiplayer the box is shown and the script
  thread is **suspended until the player closes it** (CloseM2MsgBox sets the
  atom's +0x2d); while a cut-scene plays the box waits unshown; a box for
  another kingdom, or with no kingdom, shows nothing and goes on. In the port
  the thread waits (`Thread::waiting`, saved) until `Command::CloseMessage`
  (opcode 30; `Mission::close_message`, oldest box first [I]). In an
  unattended run of the game the first box of single_01 stops its
  `mission_start` thread for good (§8).
* `Show Advisor {title} {message} {picture} {Kingdom} {pause_script}`
  (eAtom_show_advisor, vftable 0x8bb580, execute 0x6e73c0 → 0x6e6da0;
  ev_54fc5097…) [O]: the **same GAME_MSG box** (0x5de4d0 → the message
  queue 0x5de410), shown unless the kingdom is found and is not the local
  player's; with `pause_script` the script is suspended until the box's close
  event 0x6ddd35 names it (handler 0x6e7010 sets +0x2d), without it the
  script goes on. Unlike Message box it does not wait for a cut-scene. [R]
  12_tradepost (§8): its `mission_start` Show Advisor with `pause_script`
  holds the trigger's cut-scene and spawn programs until it is closed.
* The box on screen (port `m2/src/msgbox.rs`): GAME_MSG
  (`Game::Ui::M2MessageBox`, registered 0x5de300, filled 0x5df660; the
  advisor box at the start of single_01 closes with 0x5de200, the handler on
  the ManagerWindows singleton 0x5dee90, not with 0x5de750 [R, run 57044]) with the
  title in `win_title_text4`, the text in `win_text`, the picture texture in
  `win_image` and only `but_ok`; boxes show one at a time, oldest first, and
  the game keeps running under them [R: single_01 ran 390 s with the first
  box open]. OK, Enter or Escape closes the front box and, when its script
  waits, sends `Command::CloseMessage` [I: the keys, through
  StandartDialogHotKeyProcessor]. Boxes a script still waits on are kept in
  the world state (`ScriptState::boxes`), so a loaded game shows them again.
* Orders (golem strategy: SetStrategy(0) then ExecuteOrder 0x4b4e40; the
  behaviour runs the order at its next update, or at once when it already
  runs) [O]:
  * `Waypoint {type} {Tag} {Path} {Mode}` 0x4c8050: `pacific` →
    WaypointTimidTask, `aggressive` / `ultra_agressive` / `berserk_agressive`
    → WaypointBoldTask (is_agressive for ultra, is_berserk for berserk). The
    walk starts at the first waypoint of the group in the waypoint map
    (0x5255a0; file order [I]), then each waypoint's first transition
    (0x525400). Bold: every `m2WaypointBoldTask_UpdateTime` (1 s) it looks for
    enemies within the internal radius (15) of the waypoint (of itself when
    berserk) and fights them until the zone is clear (AttackEntityInZone,
    0x50aa30), then goes on with the closer of the current and the next
    waypoint. Reaction 0x524db0 (ev_dcb27b4e…): the sub-task first, then
    fight the attacker when aggressive, berserk, or the attacker is within
    the external radius (20) of the waypoint.
  * `Protect entity` 0x4c7f20: each protector protects the nearest protected
    entity (tag, raw, zone) with `Protect_radius` (ProtectEntityTask; every
    0.6 s the enemies within the radius of the target are fought, else it
    walks back past 5 + the target's radius).
  * `Attack entity`: by zone, AttackEntityInZone on the zone's circle with r
    and 1.25 r (0x4c7d10 / 0x4c7e30); by raw or tag, attacker i takes target
    i mod n (0x682ae0) [O; the order of the targets, nearest first: I].
  * Spawn programs' `AI task` blocks (waypoints, attack_in_zone, protect,
    attack) give the same orders to what they spawn.
  * `Update behaviour`: SetStrategy(1), back to everyday life (0x6a1670).
* `Experience {count}`: LevelExt::AddXP with level-ups (0x56a460) [O].
* `Unit perk` add / remove (0x66dfc0 / 0x66d9f0), `Unit action` add / remove
  (0x70d110 / 0x70c900; a def action is switched on or off, others are kept
  aside), `Unit artefact` / `Unit elixir`: add makes the item by name and puts it
  in the inventory (an artefact is activated: its perk is on, 0x47c530);
  `Mode remove` takes the first of that name out (0x47c5a0, an artefact's
  perk goes with it) [O]. Names the port cannot resolve stay in the
  per-entity list.
* `Health lock {Mode lock/unlock}`: Health +0x2d; a locked health ignores
  every change (also every health while a cut-scene plays,
  m2GlobalHealthLock) [O].
* `Pocket`: the unit comes out of a random `out_logovo` lair [I: the steps
  were not all read].
* `Cast spell`: the spell's effects for the local player at each tagged
  entity, at one random zone of the list, or at the script entity; no mana,
  gold or cooldown [O].
* `player.regal_artefact` add / remove (RegalList, at most 50) [O].
* `Link zone`: the zones follow the first tagged entity (zone_linker) [O;
  following each quant: I].
* `Fog of war`: reveals only. Zones: each zone's circle is explored for good
  for the kingdom and its allies (OpenZone 0x59c920); tag or name: each
  entity's FogVisor disc (disabled visors skipped); no kingdom → nothing [O].
  `autofog_zones` (43 missions): one not-opened zone per quant, round robin;
  when a unit of the local player is inside, it opens with every not-opened
  zone that touches it, transitively (0x533730, 0x534560) [O].
* `camera.linked_trajectory {Trajectory}`: the trajectory of
  `/gameData/CSS/camera_trajectories.set` relative to the entity; the
  script does not wait; the game enters the cut-scene mode for the
  trajectory's length [O]. `css.play {css}`: `entity/css/<name>.def`
  (`{css <commands>}`) runs as a script of its own (its Spawn, Waypoint,
  camera commands; `branch` holds a parallel camera) and the cut-scene mode
  lasts for its camera keys [O; I: the game ends it when the css entity is
  deleted (CSS manager 0x552240, event 0x32e7), the port at the camera's last
  key]. The world reports both as `Event::Script(ScriptFx::…)` with the
  keys, for the screen (§5.1).
* `Link fx`, `entity.spawn`, `entity.delete` (Delete without a kill),
  `gui.lock_item` (locked buttons kept in the script state and reported).

### 5.1 Cut-scenes on screen

Camera keys (`eKeyFrame`, scene.dll) [O]: +4 position, +0x10 look-at,
+0x1c field of view (the defs give degrees, × 0.017453292), +0x20 time,
+0x40 / +0x44 ease from / to, +0x48 tension (1). eTrajectory::Build
0x100e9120 makes Hermite tangents (first key next − cur, last cur − prev,
the others (cur − prev) + (prev + next − 2 cur) / 2, all / tension, tension
below 1e-5 → 0.1; none under two keys); eKeyFrame::Ease 0x100e9060;
Calculate 0x100e93b0; CalcFrame 0x100e95b0 stops past the last key unless
it loops. ePlayer::HandleEvent 0x100e86e0 moves the camera each frame: target
= look-at, distance = |look-at − position|, view angle acos(d.z) − π/2, yaw
−π/2 − atan2(d.y, d.x), the key's field of view. LinkedCameraPlayer
(ctor 0x550760, quant 0x550800) adds the entity's position to the look-at.
Port: `m2/src/cinema.rs` (tests for the ease, the Hermite keys and the
camera).

The cut-scene mode (CSSManager, static 0xacb3c0; StartCSS 0x5516f0,
FinishCSS 0x551fc0) [O]: StartCSS saves the camera and runs
`{m2GUIVisible 0}{m2GuiShutter 1}{m2LockGuiInput 1}{m2SetGameSpeed 1}
{m2ClipCam 0}{m2GlobalHealthLock 1}{m2FadeOut <m2CSSFadeTime>}`; FinishCSS
shows the GUI again, unlocks health, sets speed 1, fades and restores the
camera and the selection. Escape, Enter or Space (DIK 1, 0x1c, 0x39; key
handler 0x551950) while it plays run `{m2Rewind}` (0x5518d0; state 2), whose
atom 0x551c10 fades to black for 10 000 000 s and sets the game speed to
`m2EndCSSSpeedFactor` = 20 (static init 0x86475a, float 0x88d8a8,
ev_ef0d26b4…, ev_15c5ff17…); `m2CSSFadeTime` = 1 s (ev_20b23f4b…). The
screen fader (ctor 0x550ce0, quant 0x550d50, draw 0x550dd0) adds dir / secs
× delta to its alpha while it lies in 0..1 and then switches off.

Port: the world keeps the cut-scene (`ScriptState::cinematic`, start, skip
flag; speed 1 at the start, `Command::SkipCinematic` (opcode 31) sets speed
20, speed 1 again at the end, and message boxes wait 1 s after it for the
fade). The screen (`Game::cinema`) plays the keys, hides the HUD, draws the
shutter bars (10 % of the height [I: the shutter's look was not found,
`m2GuiShutter` only sends `shutter/on` to the scene view, 0x63fba0]) and the
fader, ignores mouse and keys except the three skip keys, and puts the
player's camera back at the end. [I] which fader atom is m2FadeOut and which
m2FadeIn (0x551430 alpha 1 falling / 0x5513d0 alpha 0 rising).

Every term and command of every `.mi` of the four editions is known
(§7: 0 unknown; 22 items were unsupported before).

Commands per quant: a thread runs until a delay; a `while` loop body runs at
most once per quant, so a loop without a delay yields every 50 ms game quant
[I: the exe's xScript `eStack` suspends the same way; the exact limit was not
read].

## 6. The end of a mission

* Victory dialog: `GameStateWinCampaignLevel` 0x5a2d00 opens a dialog with
  `#uiPlayerVictory` / `#uiPlayerVictoryTitle` and the close action
  `WinCampLevelDlgCloseAction`; defeat 0x5a3090 with `#uiPlayerDefeat` /
  `#uiPlayerDefeatTitle` and `LoseLevelDlgCloseAction` [O].
* The `AFTERMATH` window (registered near 0x7ca580; filled at 0x62e980):
  title `win_title_text` from `#uiPlayerVictoryTitle` / `#uiPlayerDefeatTitle`,
  text `#uiPlayerVictory` / `#uiPlayerDefeat`, banner `win_title_bg_texture`
  (linked to `win_title_fr.texture`) `aftermath_win` / `aftermath_lose`;
  buttons `but_proceed` (`AftermathWindowDoneLevel`) and `but_replay`
  (`AftermathWindowReplyLevel`) [O].

The port pauses the world, opens `AFTERMATH` over the HUD with the title and
banner above (the statistics panel is hidden), Proceed returns to the main
menu and Replay reloads the mission. `--shot` prints quest, advisor and
mission-end lines.

## 7. Tests

* `m2-game` `mission::tests`: parsing (first enabled child, `##`, disabled,
  autoreset, inverse), compare operations, triggers once / autoreset / 0.25 s
  polling / Update trigger, delays in seconds and days, quest launch →
  victory → reaction → `Win mission`, defeat → `Lose mission`, `Win mission`
  for other kingdoms, while / for_each / Rnd_command, day counters.
* `install_every_mission_parses` (needs the install): every `.mi` of the base
  game and the three expansions parses; delays are finite; fewer than 1 in 20
  `Update trigger` / `Update quest` commands name a missing item (the data
  has a few).
* `m2` `world::tests::install_every_mission_script_runs`: every mission of
  the four editions loads; every term and command of its script is tried
  once against the world (none may be unknown) and the mission runs
  `M2_SCRIPT_SECS` (60) game seconds with message boxes closed at once (no
  `Event::Unsupported`). `M2_SCRIPT_ONLY=dir` runs one; quest launches and
  results are printed. `install_single_01_ogre_walks_its_waypoints`: the
  ogre's Waypoint order at day 3 and `destroy_ogre_logo` launching.
* `m2` `world::tests::install_single_01_destroying_the_houses_wins`: both
  quests launch at the start, the opening advisor message plays; when every
  `rouge_house` is gone, the quest is won, the `D5` message plays and five
  seconds later the mission is won. `install_single_01_losing_the_castle_loses`:
  the castle's annihilation loses the mission.

## 8. Checked against the game, and not verified

`tools/oracle/record_quests.js` records quest launches and results with the
game time, script orders (Waypoint, Protect, Attack) and, with
`CLOSE_BOXES`, closes message boxes as soon as they stop a script. Two runs
of single_01 (recordings in `target/oracle-recordings`, not committed):

* Unattended (no box closed): `destroy_roug_houses` launches at 0.06 s;
  `visit_mage` and the disabled `destroy_ogre_logo` stay unlaunched for
  390 s; no order is given: the opening message box stops `mission_start`.
* Boxes closed at once: the box closes at 0.1 s; three Protect orders at
  45.1 s (day 1); the ogre's Waypoint and the hunters' orders at 135.3 s
  (day 3; the port: 135.1 s, the test asserts 134-137 s); `visit_mage`
  launches at 151.7 s (`ogre_near_castle`: the ogre reached `ogre_appear`
  16.4 s after its order); the trigger's next box at 162.9 s.
* The ogre's own run (`tools/oracle/record_ogre.js` with record_quests.js,
  pid 47992): spawned at 0.13 s at (15.4, -86.2) with a `Go safety
  building` order (0x4c7c30: GoSafetyBuildingTask, static params {to_castle
  0, stay 1}); it walks into its den (logovo_ogre 0x26f, inside from 7.5 s
  at (32.26, -91.10)) and stays there [R]. The Waypoint order at 135.363 s
  sends notify 0x57 (ExecuteOrder 0x4b4e40 → 0x4b8c30); GoSafetyBuilding's
  OnNotify 0x511d00 clears the stay flag (+0x117) and, as the task cannot
  stop (vt+0x30), the order waits at behaviour +0x28 until the golem update
  0x4b5950 sees the task end [O, xrefs
  ev_fed06b4b..., vtable ev_76bc6cf8...]; the task switch to WaypointBold
  comes 1.11 s later (136.476 s), the walk from 137.0 s, north along
  x 32-39 at ~3.9 m/s; `visit_mage` at 151.697 s, a zone fight
  (AttackEntityInZone) from 152.1 s near (33.4, -35.8) [R]. The ogre never
  stops at the player's mill and gets no notify 0x4a: in the game 0x4a has
  one sender, Death's hit handler 0x43a420 (to an OrderFlag's protectors),
  not the sensor [O]; the WaypointBold zone check (0x525040) runs only while
  the sub-task is a WalkTask, and the reaction 0x524db0 fights an attacker
  at `<=` the external radius of the waypoint [O, ev_df7f36f8...].
* The port now matches: `Go safety building` gives a `GoSafety` order
  (walk to the den's door, enter, stay); a new order clears the stay and
  waits until the ogre has left; a golem unit (on an order) no longer
  fights whatever enemy its sensor sees. `install_single_01_ogre_replay`
  (`M2_OGRE_RECORDING`): the ogre leaves at 135.10 s (game order 135.36 s),
  reaches the mage at 152.75 s (game 151.70 s); 216 path samples between
  order+3 s and the mage: mean 2.33 m, worst 3.33 m from the game's ogre
  [R]. It waits at the den's door bone (29.25, -93.27), 3.7 m from the
  game's inside point [I: where UseBuilding parks a unit inside is not
  traced].

Three more missions, hidden copies started with `startmission.js` (which
now takes a location file, so campaign levels start too, as single
missions without the campaign state) and recorded with boxes closed at once
(`record_quests.js` now also closes Show Advisor boxes with
`pause_script`). The port: `--shot --close-boxes` with `M2_TRACE_ORDERS=1`.
[R] marks what matched:

| Mission (game s) | Game | Port |
|---|---|---|
| single_02, 870 s | 4 quests launched 0.06; 2 Protect 0.06; box 0.13; Attack-zone groups every ~45 s from 245.07: 4, 4, 4, 3, 1, then 605-830: 3, 3, 2, 2, 2, 2 | quests 0.05 [R]; box 0.1 [R]; no Protect (below); groups 245.05, 290.10, 335.15: 4, 4, 4 [R], then 1 per group from 515 s |
| single_03, 870 s | quest 0.06; box 0.13; 4 Waypoints 450.1; Protect 640.2; `defend_castle` **lost 747.6** (the castle fell), box 747.6; Protect 840.2 | quest 0.05 [R]; box 0.1 [R]; castle falls at 418 s, quest lost; 2 Waypoints 450.05 |
| 12_tradepost (campaign_01), 400 s | 2 of 4 quests launched 0.06 [R]; Show Advisor closed 0.13; Protect 101.18, 151.21, 201.26 | 2 quests 0.05; box 0.1; cut-scene 0.2-9.6 s; Protect 101.1, 151.1, 201.1 [R] |
| single_01 (above), 230 s | Protect ×3 45.14; at 135.32 Waypoint 1, Attack-zone 6, Protect 3 | 45.15; at 135.15 the same 1, 6, 3 [R] |

Fixed from these runs: Show Advisor with `pause_script` now suspends the
script (12_tradepost: unclosed, the game gives no order for 470 s; the port
used to run the cut-scene and spawn programs at once).

Differences left:
* single_02's opening `Protect entity`: fixed, tagged map objects
  (`place_temple`) are world entities now, so the earth elementals get
  their two Protect orders.
* The spawn-program cadence: the port's spawner fires every 45.05 s, the
  game's every 44.98-45.01 s [R: 95.05, 140.10, 185.15 s against 95.0, 140.0,
  185.0 s]. Both sum the quant deltas in an f32, fire at `t >= spawn time`
  and restart from 0, dropping the overshoot (0x68bbf0, 0x68f840 [O asm]). The
  difference is the quants: the port's are 50 ms, so 900 of them sum to just
  under 45 in f32 and the wave comes one quant later. The game's quants vary
  with the frame. Matching would mean replaying the game's quant lengths, so
  this is not a spawner difference [I].
* Later wave sizes on single_02 (game 3, 1, then 3, 3, 2, 2, 2, 2 from 605 s;
  port 1 per wave from 515 s): each lair keeps at most `max count` living
  units of its program (skeleton_guard 5, wolves 3; state 7, gone, frees a
  place). Smaller waves mean the port's attackers live longer. That is the
  fight (§8.1), not the spawner.
* Fights: see the siege recordings below; single_01's ogre is late (above).

### 8.1 Siege recordings: why the castle falls

`tools/oracle/record_siege.js` (with record_quests.js `CLOSE_BOXES` and
record_combat.js) traces the player's castle health on every change, every
unit or building with Health as it appears, dies and leaves the scene, and a
snapshot of all of them every 5 s. `m2 --headless --siege DIR --minutes 15
--out F --compare REC` writes the same trace from the port (no player
action, boxes closed at once) and prints the comparison; `M2_SIEGE_PROBE=raw`
prints that def's units' tasks every 2 s. Recordings (not committed):
`siege-single_03-45140-*` and `siege-single_02-32960-*` (siege, combat3,
quests). `siege_replay` (`M2_SIEGE_RECORDINGS=target/oracle-recordings`)
replays both.

Game: single_03's castle dies at 813.0 s (an earlier run 747.6 s),
single_02's at 832.9 s. Before this work the port's single_03 castle fell
at 418 s, later 561.6 s. The causes found, all port bugs, and their fixes:

| Port bug | Game (evidence) | Fix |
|---|---|---|
| Spawned monsters at level 1 (serpents L1, game L5) | Unit spawn 0x681220 calls Level::SetLevel 0x56a820 only when the program's level is 1 < l < MaxLevel and the level is not locked; `level 0` keeps the def's CurrentLevel [O ev_52b87088…; R: serpent, skeleton, archer L5, zombie L10, ogre, guard skeleton, sniper L15, vampire, bearman L20, 14 kinds in both missions] | `World::set_level`, units start at the def's level |
| Peasants hid in the castle while any enemy was near, so repairs stopped (single_03: repair 0 after 480 s) | GoSafetyBuildingMovement OnEnter 0x514340 sets a stay deadline for heroes only; IsDone 0x514450 polls the task's exit condition every 2.5 s (0x48f760(2.5)): PeasantExit 0x4e4cf0 = a RepairBuilding target, TaxerExit 0x4e39f0 = a CollectDuty target; with none the unit leaves at once [O ev_3e8579c6…, ev_022de47d…] | the stay follows those exit conditions; the danger extension is gone |
| A destroyed building stayed in the world for ever, so the city spawner never rebuilt the house | The destroyed handler 0x547eb0 hands it to the SoftDeleter (6 s) [O ev_4c600b6e…]; [R] houses and the castle leave the scene 14.0 s after health 0 | `BUILDING_GONE_MS` 14 s, then removed; single_03 rebuilds its house |
| Every corpse stayed 8 s, so lairs refilled 20 s early | UnitDeath 0x553090 / 0x553e90: death clip, `unit_putrefaction` (+0x28), then with a `grave_name` `grave_alive`, `grave_putrefaction`, `grave_resurrection` (+0x38, +0x30, +0x34); a lair counts the unit until phase 7 [O ev_984ce685…, ev_a166f902…; R: guard 4.33 s, skeleton 30.6, serpent 29.1, zombie 30.4 from death to gone] | `corpse_ms` per def: death clip + 0.2 s + the phases |
| Lair units came out on the wrong side (rotated 90°), some stuck in the lair's obstacles | No `door_p` bone: [R] units appear on the model's side axis (fwd turned +90°), the obstacles' bounding radius out (single_02: 8 wolf, 4 skeleton lairs, vampire, ogre, dragon; within 0.3 m) | `place_approach` for door-less buildings |
| City value counted 1 for every building (single_02 spawned a second and third house and a mill at 35 s) | 0x543a90: the `building` extender's `building_value` (houses none, castle 1) plus the built upgrades' values [O, def data] | `DefData::building_value` and `slot_values` |
| An attacked wolf on an attack-zone order kept hitting the castle (guards got 0 wolf hits) | AttackEntityInZone's reaction 0x50ac70: an attacker within the external radius is offered to the running AttackEntity, whose reaction 0x50c4d0 lets go when the current target is > 25 m (`m2AttackEntityTask_ResetDistance`) and the attacker nearer, or when the attacker has a harm action and the target none [O] | `ai::attack_keeps`, used by AttackEntity and the zone order |

After the fixes, per minute of single_03 (repair / damage on the castle):
game 171/136, 303/356, 220/229, 316/255 for minutes 3-6, port 239/242,
551/576, 519/520, 388/369 [R: same order of magnitude; RNG-dependent]. The
port's castle no longer falls within 15 minutes in either mission.

Left [I]:
* The synced RNG cannot follow the game's (single_03 at ~95 s: game counter
  111327, port 13182); 8.2 lists what draws where. House places (the place
  finder reshuffles with it) and target draws differ, so runs diverge after
  the first fights.
* Monster targets on attack-zone orders (single_02 wolves, skeletons): the
  zone's Evaluate scores every enemy within the zone with the
  HeroMonsterTargetManager allure (`ability::zone_target`, used by the
  order since this work) [R targets-single_02-25544: 316 zone batches; the
  best-scored candidate is later hit by that monster in 220]. Buildings
  score below units (example batch: guard 2.20, peasant 0.39, castle -1.20,
  houses -1.90 to -4.65), so the game's wolves and skeletons turn to the
  houses and the castle only when a zone batch holds no unit [R: every
  batch the castle or a house won in 25544 had only buildings as
  candidates]. That happens in the game from minute 6-7 (town units alive:
  11 at 5 min, 7 at 8 min, 0 at 14 min; wolf hits on houses 221 in minute
  7, then castle 542 in minute 9); in the port the town keeps 10-11 units
  through 14 minutes, so the castle is hardly hit (15 min: skeleton 9,
  archer 49 hits; game 753 skeleton, 1301 wolf by 840 s). Why the port's
  town units survive is open (deaths by 10 min are close: game guards
  10, males 17, females 19; port 11, 9, 17).
* A zone attack drops its target when it leaves the external radius of
  the zone (0x50aa30 -> 0x50a900) and otherwise pursues it without the
  sight leash of the roaming fights. Port wolves on single_02 by 15 min:
  31 spawned, 20 dead (before: 21 and 10; game by 840 s 46 and 22).
* Death timings now match (dead to gone, medians, single_02): skeleton game
  30.5 s / port 30.57, guard 4.27 / 4.37, wolf 4.27 / 4.37, peasant_female
  7.44 / 7.37, peasant_male 4.46 / 4.37 (the peasants' `death_anim` tag
  names `death01`, 170 frames at speed 0.6; the 4.5 s fallback noted
  earlier no longer applies). The port's quant is 50 ms, the hidden game's
  about 120 ms, so a game quant is the resolution.
* The game's castle falls in minutes 11-13 to heavier damage (single_03
  1310 in minute 11, repairs 199); the port's repairs keep pace.

#### 8.1.1 The town empties (single_02, single_03)

Recordings (not committed): `town-single_02-30740-*`, `town-single_02-45888-*`
(town, exit, exit2, exit3, mood, siege, combat3, quests) and
`town-single_03-16180-*` and `town-single_03-39156-*` (record_town.js,
record_exit.js, record_mood.js, record_ogre.js with record_siege.js). The game's castle falls are spread wide: single_02
523.2, 832.9 and 1070.9 s (mean 809 s); single_03 747.6, 813.0, 735.4 (39156) and
about 736 s (16180: the process ended at 737 s with the castle at 73/1500
and losing 18/s). Whether peasants survive to repair decides it: 30740 had no
castle repair after minute 5 (523 s), 45888 repaired 530-840 a minute
(1071 s).

Port bugs found and fixed:

| Port bug | Game (evidence) | Fix |
|---|---|---|
| Peasants went into hiding only with an enemy within 12 m | GoSafetyBuilding candidates 0x512bc0 ask for no enemy (MCP ev_7d17ecc9…) [O]; [R 30740/45888: 62-80 % of the peasants' seconds inside from minute 0] | the danger test is gone; idle peasants and taxers wait inside |
| Peasants came out to repair any hurt building and fought back (port: repair episodes median 3 s, 196 of them in 7 min; female deaths 165 by 15 min, game 16) | PeasantExit 0x4e4cf0 / RepairBuildingTestFunctor 0x51c1f0 take a building only when its brownie mood is below 100, unless the peasant is on its Home list (procedure_assembly ev_63ecade5…) [O]; exit3 trace: a castle at 1270/1500 refused 208 of 211 times [R]; RepairBuildingTask OnStart 0x51ba60 / OnStop 0x51bac0 cheer the mood and halve, then double, its factor (ev_467b2f54…, procedure_callers ev_52966ddd…) [O]; mood.js: castle mood 138 falling 0.75/s, factor 1 -> 0.5 -> 1 around each repair [R] | `Ent::mood` / `mood_factor` with the brownie quant, `ai::claim_repair`, `ai::repair_stop`; STATE_VERSION 17 |
| A homeless peasant (house destroyed) cycled castle in / out every quant, cheering the castle's mood each time | its GoSafetyBuilding {1, 0} (0x4e48f0) has no exit condition; IsDone then asks the sensor test 0x514050 [O] | stays while an enemy is within 12 m [I] |
| The peasants repaired every quant, twice the game's rate | the repair adds +45·dt every second game quant: 349 of 350 gaps, about 22.5 hp/s per peasant [R 16180] | `Body::Repair { skip }` |
| A wounded castle was capped at mood 80 when no resident was alive | OnStop 0x51bac0 caps at 80 only when no peasant is on the building's Home list (+0x3c..+0x40); 0x56be80 adds to it from PeasantExit 0x4e4cf0, RepairBuilding OnStart 0x51ba60 and three others (ev_99433802…): claimers and repairers, not residents [O] | `Ent::repair_claim` |
| Swings were timed from the next tick after a clip ended | the next blow starts when the clip ends: hit intervals serpent 2290, skeleton 2236, guard 1857 ms medians [R 16180] | `fight::strike_as` chains at `end_at` |
| single_03's sleeping ogres woke up whenever an enemy was in sight and attacked the castle without end; the castle never dies under repair, so that AttackEntity never finished and they never slept again | HeroMonsterBehaviour (vtable 0x890ae4): StartRelaxation 0x4e5a20 is SleepTask, React 0x4e56b0 answers hits (xrefs ev_2ad811ef…, ev_deb897b6…) [O]; giant_ogre Motivator `max_tasks {work 4} {relaxation 1}`; 39156: each ogre kills four targets, then sleeps about 240 s next to the castle among guards and wakes only on a guard's hit, strikes once and sleeps again; the ogres never hit the castle [R] | the sight reaction skips a unit whose task is Sleep |
| Guards saw every enemy in sight and chased it with a bare AttackEntity (single_02: 46 guards dead by 1000 s, game 24) | PatrolTask (ctor 0x526a90, vtable 0x8954f4: GuardTask at +0x3c, AttackEntityInZone at +0x104; ev_404e7d9f…, ev_ec80c979…) Process 0x527120: while GuardTask runs and the guard is within the post's guard radius (GuardPoint +0x24) of the post's position (0x527690) it tries a zone round its own position, zone radius +0x20 and guard radius as the external one (0x526d00 → 0x427fc0); when the zone ends GuardTask starts over. The radii come from the post's def: the GuardPoint loader (GuardPoint.cpp, decomp all.c 342420) reads `zoneradius` (>= 1) and `guardradius` (>= zone + 5); shipped castles 15 / 20, guard towers 12 / 18, lairs and guilds 20 / 25 (the port had the ctor's 5 / 10 for every post). Guard React 0x4e8280 (vtable 0x890e94 slot +0x58) starts AttackEntity only on a hitter. 36960: the guards ran PatrolTask/GuardTask or PatrolTask/AttackEntityInZoneTask only, never a bare AttackEntity; every guard AttackEntity Process ran under the zone's [R] | `Body::Patrol { post, zone }`, `DefData::guard_point`; guards left the sight reaction; STATE_VERSION 21 |

Result with zone fights' pursuit limited and `.black_out` (round F, 12
seeds, release): single_02 port 702-1126 s, mean 905 s, game 902 s
(+0.3 %); single_03 port 610-882 s, mean 749 s, game 774 s (−3.2 %); the
same build without the zone limit: single_02 mean 1017 s.

Earlier result, 12 seeds each (`siege_castle_fall`, `M2_SIEGE_RECORDINGS`; within
10 % or two standard errors of the game's mean):
single_02 port 611-1139 s, mean 1032 s, game mean 902 s (+14.5 %, inside
two standard errors, ±291 s, of four game runs 523-1179 s; 1072 s before
the guards' patrol zone, 979 s before the pursuit limit below);
single_03 port 661-1044 s, mean 802 s, game mean 774 s (+3.6 %).

single_02's wolves, traced in the game (`tools/oracle/record_zone.js`,
36960, castle down at 1179 s) and in the port (seed 1, castle down at
1120 s, with the patrol zone but before the def radii) [R]: by allure the zone picks peasants, taxers and guards (game
403 / 238 / 208 picks of females / taxers / guards, port 429 / 231 / 203);
those mostly end with the target's death, 3-4 s (guards 6-7 s). When a
victim dies at the castle's door, the pack re-picks the castle all at
once (game waves at 545, 827, 966, 1088 s of 4-11 wolves; port 336, 497,
779, 908, 1108 s) and stays on it for about 90 s, until a guard's hit
makes 0x50c4d0 let go (22 of 30 switches: current target the castle,
attacker a guard; the Behaviour +0x32 flag was 0 in all 167 asks). The
castle took 834 / 596 / 467 damage in minutes 9-11 of 36960, port 546 /
403 / 432; repair 0-400 / 390-450 a minute.

A pursuit ends after `m2PursueTask_LimitTime` (10 s; PursueTask 0x507f10 /
0x5080e0; static params default to a
limited pursuit, ctor 0x50bc50 / 0x4282b0) [O], and a fight in reach no
longer gives up on time. AttackEntityInZone's own AttackEntity is limited
the same way [O], but with that limit the port's single_02 castle held to
1211 s over 12 seeds (rechecked after the guards' patrol zone: chasing 1026 s,
game 902 s; single_03 777 s against 766 s): the zone's re-pick after a pursuit differs, so zone fights still
chase [I], open.

What AttackEntity does when its pursuit gives up [O, REA assembly of
0x50c790]: the pursuit sub-task (+0x3c) returning 2 does not end the
attack. It builds a notify (0x4b8c90, the attacker at +8), sends it to the
target with flags 0x45 (0x50d020), counts a statistic (0x680820), clears
the Attacker extender's bit 0 (+0x28), sets +0x17e and drops the sub-task;
the task returns 1. The next Process, with the Attacker state (+0x1c) 2,
starts a new approach (0x52c5b0 gives the spot; it ends with 2 only when
both coordinates are -1). So the limit re-plans a chase rather than
stopping it, unless the Attacker state changes. The attack ends with 2
when the target goes (0x461850), when sub-task 0 finishes without a
blackout entry (0x50d420), or when the blackout time (+0x180) runs out.
`tools/oracle/record_zone.js` now logs these (`lost`, `ae`) for single_02's
wolves, to see whether the zone re-picks the same target; not yet run.

AttackEntityInZone [O]: the order 0x4b8f60 keeps the zone's r at +0x54
and 1.25 r at +0x50 (0x4c7d10 / 0x4c7e30); the static params 0x427fc0
and OnStart 0x50a9d0 make them task +0x200 (r) and +0x204 (1.25 r). Its
reaction 0x50ac70 takes a hitter within r (the port had 1.25 r; fixed),
Process 0x50aa30 drops a target beyond 1.25 r and re-picks by allure
(0x50a900) whenever its AttackEntity stops working. The fix leaves the 24
castle-fall seeds unchanged (the wolves' hitters are within r).
Peasant deaths by 10 min: single_02 game 25 / 36 / 31 (30740 / 32960 /
45888), port 5-16 per seed (mean 9.3); single_03 game 15 / 14, port 5-13
(mean 8.1). The port's peasants now die too seldom (before: far too
often); fewer die, so fewer respawn (single_03 by 9 min: game 12.5
females spawned, port 7.4).

Left [I]:
* single_02 (open): the port's mean fall is 14.5 % later than the game's
  four runs; its twelve seeds spread 611-1139 s, the game's 523-1179 s.
  The guards out match (game 0.85 on average, port 0.94; the game's
  town recordings also list one guard_veteran entity at (0, 0) that never
  acts, so the earlier 1.9 counted it).
* single_03: the port's guards do not attack the sleeping ogres (game:
  48 guard hits on one ogre, each waking it for one strike).

Not verified: the polling order, the per-quant loop limit and the `Random`
range.
* Units attack buildings in live play: heroes and monsters pick targets in
  allure order (`ability::attack_target`, and `ability::zone_target` on
  zone orders), where buildings score below units (§8.1), so single_01's
  rogue houses can fall. `install_single_01_destroying_the_houses_wins`
  still removes them directly; headless, the assist run wins single_01 and
  the fair bot loses it at 19 game minutes (docs/playthrough.md). No win
  in the port is recorded against the game.
* single_01's ogre walks its waypoints and `ogre_near_castle` fires
  (`install_single_01_ogre_walks_its_waypoints`), about 1 s later than in
  the game (`install_single_01_ogre_replay`, above).

### 8.2 Synced draws: game against port

`tools/oracle/record_rng.js` probes every reader of the synced generator
and charges each step of its counter to the site that made it, per quant
(`<tmp>/m2oracle-<pid>-rng.jsonl`). Until round G it charged every step to
the last probe passed, so steps made by unprobed code after a probed
function returned were put on that function (render 0x100134f0's 16,871
below). It now probes module functions at entry and exit and gembase's
xRnd exports with their caller, and charges steps made outside any probed
function to `other`; the module counts in the table below are from the old
script. Round G recording (single_03, pid 34128, boxes closed, 221 game
seconds, `roundG-rng-single_03-34128`, not committed) [R]: 267,480 steps;
by level start (t < 1 s) `other` 43,664, scene 0x100ffb10 37,664, the
grass clearing 0x545cbc 14,066, scene 0x10013300 639, render 0x100134f0
215 and 0x10014db0 205 (the same as record_loaddraws.js), PassageCost
0x100ef890 52. Over the whole run: 0x4b63fe 73,884 and 0x4b68c5 73,500,
`other` 43,760, scene 0x100ffb10 37,672, 0x545cbc 14,205, 0x54302e /
0x54305a / 0x54308b 5,370 each, PassageCost 4,445, the place finder
0x685750 1,932, scene 0x10013300 828. `other` (steps outside every probed
exe site and module function, none through gembase's one xRnd export) is
almost all at load and is still to be split. Round H probed the five other modules that read gembase's randomizer (ps.dll 9 functions, features.dll 14, app.dll 2, geometry.dll 2, Multiplayer.dll 1; pf.dll has its own LCG and audio.dll uses `xRnd::std`) on 12_trade_posts (pid 24896, `roundH-tp-24896`, 37 game minutes) [R]: of 1,155,608 steps only geometry 0x100077d0 drew (80); ps, features, app and Multiplayer drew none; `other` was 32,962, 32,694 of them in the load quant, so the load draws come from none of these modules' functions either. `M2_RNG_LOG=1 m2 --headless --siege
DIR` prints the port's draws by source line (`m2_sim::num::draw_sites`).
Recording `rng-single_03-54328-rng.jsonl` (not committed).

The generator [O]: the variable at gembase 0x1001d6c4 (the exe reads it
through IAT 0x87d0d0; REA xrefs list 124 reader sites,
ev_e65a5f72935bbe72d14690a9834d2fd113fade648b650de549dbd69d9d795869)
points at the synced object gembase 0x1001dc14 (variable + 0x550; +0 state,
+4 counter; LCG `s * 0x7ff8a3ed + 0x2aa01d31`). While rendering, and inside
the Periodic 0x48f190 with its +4 flag set, it is swapped to `xRnd::std`
(variable + 0x548, IAT 0x87d07c) and back
(ev_96d90ff10191a8c3168f03870974e1d7743190e729a3975ada26f17e7c303d8c), so
the recorder reads the synced object's counter, not the variable's. In
the decompile-all output scene.dll has 34 functions and render.dll 11 that
step it through their own import; pf, ui, audio, io, base and video none.
The seed is time-based (single player) and the counter is 0 at level
start.

single_03, game draws by site [R rng-single_03-54328]:

| Phase | Site | Game | Port |
|---|---|---|---|
| level load (one quant) | scene 0x100ffb10 (pnet BSP rebuild) | 64,768 | 0 (the port builds its nav once from a separate generator) |
| | render 0x100134f0 / 0x10014db0 | 16,871 / 205 | 0 (render side: the sprite animation's random phase, one draw per animated sprite in `eSprite::ApplyAnimation` with bit 0x40 and in `eSprite::MakeInstance`, which draws again for a sprite with flag 0x400 [O, REA CLI decompile]; counted at their entries on a single_03 load (record_loaddraws.js, pid 1596) these functions draw only 205 (MakeInstance, all from scene 0x10034087) and 216 (the phase): the 16,871 of this row came from record_rng.js charging every counter step up to the next probe to the last probe passed, so other, unprobed code drew them [R]) |
| | 0x545980 grass margin (0x545cbc) | 14,066 | 0 |
| | scene 0x10013300 | 636 | 0 (the random start of a periodic timer, 0x10013410 on its first run; called from `eZones::Quant` (0.15 s), `eSkeleton::ViewVolumeUpdate` (0.4 s), `eSimulatorRigidBody::SimulateBody`, `xHelper::eTrigger::Quant`, 0x10049cc0 and 0x1006d5a0 [O, REA CLI xrefs and decompile]; counted at its entry on a single_03 load, 1,921 random starts by level start and about 2,750 after 59 s, most from the eSkeleton timers (FUZZY backtraces, so the per-caller split is rough) [R]) |
| | 0x71c086 FXAttachment start delay (0x71c000 notify 7), 0x65d98a tree fall | 94, 67 | 94 (the 94 chests' `delay 5` `delay_min 1`), tree fall ported |
| play, per 221 s | 0x4b63fe + 0x4b68c5 (behaviour, 2 per unit per quant) | 31,992 | 48,910 per 240 s (draw24; scales with the quant count: port 50 ms, game about 120 ms) |
| | scene 0x100ef890 xPather::PassageCost | 5,122 | 7,547 per 221 s (`install_play_draws_single_03`; from the curve check `eCurveBuilder::CheckPassability` 0x10106030 of every walk, as FootMover 0x4bc330 calls it) |
| | 0x542f80 building piece direction (3 each) | 2,078 triples | 2,313 per 240 s (since this work) |
| | 0x685750 place finder | 1,932 | 1,932 |
| | 0x4c87b0 random animation pick (StartAnim 0x4c8930) | 298 | 105 per 221 s: 49 `{random}` attack clip picks (`AttackAnims::start_clip`) and 56 idle loop picks (`World::idle_anims`) |
| | 0x545cbc grass margin | 225 | 0 |
| | 0x48f6da Periodic random start | 86 | 126 per 240 s |
| | 0x4bae00 (from 0x4bb910), 0x52de70 / 0x52dfb0 / 0x52e010 | 61+61, 43+41+33 | not identified in the port |
| | 0x411dd3 / 0x411e03 disc point | 27 + 27 | 107 + 107 per 240 s |
| | 0x56e2a4 / 0x527dfc guard patrol | 6 + 6 | 8 + 8 |
| | 0x49e3db building turn | 1 | 1 |

Counter 143,125 at 221 s in the game. Left [I]: exact stepping against a
single-player recording is not possible (time seed, frame-driven quants).
Since round E the port's load draws from the synced generator.

The single_03 load, site by site [R av2-9676: `record_loadsteps.js`, a
static REA list of the instructions that load the randomizer import slot,
261 of them in the modules the game loads, all verified; 95,847 steps,
counter 2 before the level]:

| Site | What | Game | Port (seed 1) |
|---|---|---|---|
| scene 0x100ffb64 | BSP splitter 0x100ffb10 (4 draws a node of 8 or more segments) | 64,696 | 62,1xx: a network builds from the zones already in the path storage (ctor 0x100fb190 -> Build 0x100faee0 -> 0x100fad50) and takes later ones through `eZones::OnPnetInside` 0x10096db0 -> InsertObstacle [O]; on the load every zone is in at the build: the seven builds make all of it (64,640 in run av2-33868, counter 31,367 -> 96,007) and the first InsertObstacle comes at game time 35,080 ms (an m2dummy, a stone, a peasant house), `OnPnetInside` at t=185 finding all zones in [R av2-33868, `record_lateset.js`]; the port builds with all zones too (61,0xx before the terrain fixes below, 62,8xx after them and 62,1xx with the land-mesh flattening; the draws also move by a few hundred a network with the generator state, as the game's own networks of one radius do). Given the game's inputs its Build matches all seven networks exactly (`oracle_pnet` with run av2-35312, `record_pnet.js`: per network 961 blocks, 8,932 to 9,524 BSP draws); the inputs differed in the terrain cost regions only (4,912 against 5,038; the 184 entity obstacles match). Now 5,045: the first sample row takes the type of sample (0, 0) (eHeightmap::Include 0x100b5e70, the snap at 0x100b6574 sets the column for a row in (-0.5, 0] [O]), undef costs 0 in the profile, and the flatten box turns by the build_area axis; the flattening edits the land mesh and draws its triangles into the source heightmap (0x54e8b0 -> 0x54e440 -> SetNodeAltitude, then eLand::UpdateHeightmap) [O], and every height comes through `eHeightmap::Include` as ftol(h x 0.01f x 100.0f), 1 cm nearer zero [O]: 56 samples still differ by a slope step, about 10 near the lairs (were 207, then 72) [R] |
| traceable 0x1000b768 | `CalculateRandomPoints` from `ePolyhedron::Load` (16 points inside each model `{polyhedron}` volume, 3 draws a try) | 15,900 | `effects::polyhedron_random_points`, once per def as its first entity loads; 15,891 to 17,445 with the seed |
| exe 0x545cbc | grass clearing (box turned by the build_area's `axis`) | 14,066 | 14,066 |
| render 0x10012e64 | `xSprite::Load`: a sprite resource with a non-`material` child gets an FX animator and its phase | 15 | 15 |
| render 0x10012953 / 0x10013502 | per decal or sprite view instance: `eSprite::MakeInstanceLocal`, then `ApplyAnimation(0x40)` (`eSpriteView::MakeInstanceLocal` scene 0x10034070); an `fx` sprite once more as it starts [I] | 205 / 215 | 205 / 215 (road and beach decals, `bg_*`, water waves; `defs::LoadDraws`) |
| scene 0x1008d99c | script `rand` (0x1008d990) at `@spawn` of `start_2_rnd_anim_frame` | 2 | 2 (banner04 ×2) |
| exe 0x71c086 | FXAttachment start delay | 94 | 94 |
| exe 0x52de71 | creatures_anim (frog, rabbit) state 4 at its first quant: idle time `min + (max-min)·((s>>8)%10)/10` | 8 | 8 (later walks and idles not made) |
| exe 0x48f6da | Periodic random start at the first quant (t=62), in order: the InfrequentQuantManager's game-time section 0x48f190, each kingdom's fogmap 0x4d2170 (2), SafetyField 0x501160, EntityOpacityHelper 0x6776c0, Quests 0x6675b0 [R av2-33868] | 6 | 6 (5 at the load, SafetyField with the safety field at the first quant) |
| scene 0x1001330a | periodic timers' random first tick (0x10013410): skeleton view volumes, the sprite view fade 0x10049cc0 (camera), zones, triggers, bodies | 636 | 0 (not reproducible headless) |
| exe 0x65d954 / 0x65d96f / 0x65d98a / 0x65da74 | tree fall | 1 each | in `World::fell` |

The port's total is 93,575 (test `install_load_draws_single_03`; the sources
without geometry are counted exactly by `install_load_draw_sources_single_03`).
The game builds one network per name of pp_profiles.set, `dont_delete_modify`,
`medium`, `medium_0_5`, `medium_1`, `medium_1_5`, `medium_destroyer_1`,
`medium_destroyer_1_5` (m2oracle-pnet); 0x65d98a is the tree fall (0x65d850, ported as
`World::fell`).
