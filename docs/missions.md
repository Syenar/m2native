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
  an empty condition is true (0x6664f0). Event 0x331e reinitialises them
  (0x666120).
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
| `Arrival {Observe type "Named entity"}` | zone not found → **true**; no name → any entity in the zone | 0x6fab70 [O] |
| `Building exist {kingdom} {building} {count} {operation} {zone} {completely_built}` | the number of the kingdom's buildings of that raw type (scene building list 0xacad98; with a zone, those whose position is inside it), compared as unsigned integers with `count`. A finished building and one being upgraded always count; one under its first construction counts only when `completely_built` is off. Unknown kingdom, or a named zone that is not found: error and false. | 0x6eea00 [O] (MCP procedure_assembly ev_9c29a7d2fe32c7ef7d63d0b12ec6330e7b49feba78a7d9ad45795bca615ab0cf) |
| `Tags count`, `Check health`, `Check player gold`, `Counter {type raw}` | counts compared with `Operation` | [I] |
| `Counter {type days} {count} {current}` | days since first checked + `current` ≥ `count` | [I] |
| `Random {MaxRndValue} {Operation} {Value}` | a draw in 1..=MaxRndValue compared with Value | [I: range] |
| `Randomization`, `Autolaunch` | true | [I] |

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

Carried out by the world (`m2/src/world/script.rs`): `Play ambient`, `Play
music`, `Message box` and `Show Advisor` (the advisor message, when meant
for the local player's kingdom or no kingdom), `Spawn` (zone spawn, random
zone; fx spawn is presentation only), `Set spawn prog`, `Set rnd spawn prog`,
`Update spawner`, `Go safety building`, `Change player gold` /
`player.change_gold`, `Change fraction`, `Delete entity`, `Diplomacy`.

Accepted with no effect yet (no fog reveal, cut-scene or camera script in the
port): `Fog of war`, `camera.linked_trajectory`, `css.play`, `entity.spawn`,
`Link fx`, `gui.lock_item`.

Not carried out (reported once each as `Event::Unsupported`): `Waypoint`,
`Protect entity`, `Attack entity`, `Experience`, `Unit perk`, `Unit action`,
`Unit artefact`, `Unit elixir`, `Cast spell`, `Health lock`, `Link zone`,
`Update behaviour`, `Building upgrade` (as a command), `Pocket`,
`player.regal_artefact`, and the rarer ones.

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
* `m2` `world::tests::install_single_01_destroying_the_houses_wins`: both
  quests launch at the start, the opening advisor message plays; when every
  `rouge_house` is gone, the quest is won, the `D5` message plays and five
  seconds later the mission is won. `install_single_01_losing_the_castle_loses`:
  the castle's annihilation loses the mission.

## 8. Not verified

* No run of the original game was recorded for this; the polling order,
  the per-quant loop limit and the `Random` range are read or inferred, not
  compared.
* In live play single_01 cannot reach its victory yet: units never attack
  buildings in the port, so the rogue houses stand. The world test removes
  them directly.
* `Waypoint` does not move units, so single_01's ogre never walks to the
  castle and `ogre_near_castle` (and the quest it unlocks) does not fire.
