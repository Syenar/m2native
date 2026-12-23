# Mission playthroughs

`m2 --headless --autoplay` plays one mission with a bot and no window;
`m2 --playthrough` runs every mission that way in parallel processes
(`crates/m2/src/autoplay.rs`). The world runs as fast as it can (an hour of
game time takes 2-30 s), so all 58 missions take about 10 minutes of wall
time with 6 jobs.

```
m2 --headless --autoplay campaign_01/12_trade_posts [--expansion N] --minutes 90 --report out.json [--assist]
m2 --playthrough --jobs 6 --minutes 90 --out DIR [--assist] [--only SUBSTR] [--wall SECONDS]
```

The playthrough writes one JSON report per mission and `DIR/summary.md`.
`M2_AUTOPLAY_DEBUG=1` logs every command, quest buildings and hero deaths;
`M2_AUTOPLAY_PROBE=tag` follows the units with a tag.

## The bot

Every second of game time (20 ticks) the bot issues lockstep `Command`s
only, the same ones the HUD sends:

* closes message boxes and skips cut-scenes;
* reads the launched quests' victory conditions (and the triggers and
  quests they wait for) into goals: kill tag, protect tag, reach zone, own
  building N at level L (in a zone), hire heroes, hold gold, invent, cast,
  flag, unit level;
* economy in turn: builds the guilds and economy buildings the castle sells
  (quest buildings first, their prerequisites before them, inside the quest
  zone when one is named), hires heroes, upgrades, researches; keeps a
  reserve when fighting goals are open;
* raises explore flags on fogged quest zones and attack flags on quest
  targets and nearby lairs, and raises idle flags;
* casts panel spells (heals on wounded heroes, attack spells on enemies near
  the castle), never a scenario spell on its own heroes.

`--assist` checks that a mission's script can be completed: besides the bot
it tops the treasury up (to 20000 or a gold goal + 1000), kills the targets
of kill goals, health-locks protect targets, puts a hero into reach zones,
gives experience for level goals and grants inventions. It changes the world
outside commands, identically in every twin.

## What every run checks

* result: win, loss, timeout (time cap), hang (the clock stops), panic
  (caught, with message), load-error;
* quests launched/won/lost, triggers fired, the quest log at the end;
* stalls: no quest or trigger progress for 15 game minutes;
* script errors: zones, quests, kingdoms and tags the script names that the
  map or its spawn programs do not have;
* `Event::Unsupported` from the mission script;
* desync: a second world with the same seed gets the same commands; the
  hashes are compared every minute;
* save/load: at half time the state is saved and restored into a third
  world, which must give the same hash at once and for 2 minutes after;
* commands issued and refused, heroes, buildings.

## Tests

* `autoplay_smoke` (always): single_01, 11_tutorial and exp3 01_exp_03 for
  2 game minutes each: no panic, a result, no desync, the bot acts.
* `playthrough_all` (`M2_PLAYTHROUGH=1`; `M2_PLAYTHROUGH_MINUTES`,
  `M2_PLAYTHROUGH_ONLY`, `M2_PLAYTHROUGH_ASSIST`): every mission through the
  release `m2.exe`; fails on a panic, hang, desync or save/load mismatch.

## Results (90 game minutes, seed 1)

Fair is the bot alone, assist is `--assist`. "game min" is when the mission
ended. Stalls are start+length in seconds. Desync and save/load show "-" when
the mission ended before the check ran.

| mission | ed. | fair: result, game min | fair: quests launched/won/lost | fair: stalls (s+len) | assist: result, game min | assist: quests | panics | script errors | unsupported | desync fair/assist | save/load fair/assist |
|---|---|---|---|---|---|---|---|---|---|---|---|
| campaign_01/11_tutorial | base | win 10 | 7/6/0 of 11 | - | win 11 | 7/6/0 of 11 | - | 0 | - | ok / ok | - / - |
| campaign_01/12_trade_posts | base | timeout 90 | 2/0/0 of 4 | 675+4725 | win 3 | 3/3/0 of 4 | - | 0 | - | ok / ok | ok / - |
| campaign_01/13_giant_ogre | base | loss 14 | 4/0/0 of 4 | - | win 0 | 2/1/0 of 4 | - | 0 | - | ok / ok | - / - |
| campaign_01/14_ratking | base | loss 8 | 2/0/0 of 3 | - | win 1 | 3/2/0 of 3 | - | 0 | - | ok / ok | - / - |
| campaign_01/21_gasterbaters | base | win 54 | 3/2/0 of 3 | 781+2454 | win 0 | 2/2/0 of 3 | - | 0 | - | ok / ok | ok / - |
| campaign_01/22_attack | base | timeout 90 | 4/1/0 of 4 | 127+5273 | win 0 | 3/2/0 of 4 | - | 0 | - | ok / ok | ok / - |
| campaign_01/23_nervous_dragon | base | loss 29 | 3/1/0 of 5 | - | win 0 | 1/1/0 of 5 | - | 0 | - | ok / ok | - / - |
| campaign_01/24_dark_mage | base | timeout 90 | 3/0/0 of 4 | 515+1060 1575+3825 | win 1 | 3/2/0 of 4 | - | 0 | - | ok / ok | ok / - |
| campaign_01/31_rival_gods | base | loss 53 | 2/0/0 of 4 | 900+2278 | win 8 | 3/3/0 of 4 | - | 0 | - | ok / ok | ok / - |
| campaign_01/32_robin_must_die | base | loss 17 | 2/0/0 of 3 | - | win 0 | 2/1/0 of 3 | - | 0 | - | ok / ok | - / - |
| campaign_01/33_lich | base | loss 28 | 2/0/0 of 2 | 498+1176 | win 0 | 1/1/0 of 2 | - | 0 | - | ok / ok | - / - |
| campaign_01/34_skeleton_king | base | loss 35 | 2/0/0 of 2 | 291+1777 | win 1 | 1/1/0 of 2 | - | 0 | - | ok / ok | - / - |
| campaign_01/41_vampire_persuit | base | loss 46 | 2/0/1 of 3 | 309+2462 | win 1 | 2/2/0 of 3 | - | 0 | - | ok / ok | ok / - |
| campaign_01/42_cross_fire | base | loss 23 | 1/0/0 of 1 | 450+924 | win 0 | 1/1/0 of 1 | - | 0 | - | ok / ok | - / - |
| campaign_01/43_imp | base | loss 15 | 3/0/0 of 4 | - | win 0 | 1/1/0 of 4 | - | 0 | - | ok / ok | - / - |
| campaign_01/44_demon_king | base | loss 35 | 3/0/0 of 3 | 668+1411 | win 4 | 3/1/0 of 3 | - | 0 | - | ok / ok | - / - |
| campaign_exp_01/01_exp01 | exp1 | loss 15 | 3/0/1 of 3 | - | win 0 | 1/1/0 of 3 | - | 0 | - | ok / ok | - / - |
| campaign_exp_01/02_exp01 | exp1 | loss 20 | 2/0/1 of 4 | 45+1182 | win 8 | 4/4/0 of 4 | - | 0 | - | ok / ok | - / - |
| campaign_exp_01/03_exp01 | exp1 | loss 23 | 6/5/0 of 6 | - | win 6 | 6/6/0 of 6 | - | 0 | - | ok / ok | - / - |
| campaign_exp_01/04_exp01 | exp1 | loss 18 | 4/0/1 of 4 | - | win 0 | 2/2/0 of 4 | - | 0 | - | ok / ok | - / - |
| campaign_exp_01/05_exp01 | exp1 | loss 15 | 3/0/0 of 4 | - | win 1 | 1/1/0 of 4 | - | 0 | - | ok / ok | - / - |
| campaign_exp_01/06_exp01 | exp1 | timeout 90 | 3/1/0 of 5 | 67+5333 | win 0 | 3/2/0 of 5 | - | 0 | - | ok / ok | ok / - |
| campaign_exp_01/07_exp01 | exp1 | loss 48 | 3/1/0 of 3 | 0+1305 1305+1036 | win 1 | 3/3/0 of 3 | - | 0 | - | ok / ok | ok / - |
| campaign_exp_01/08_exp01 | exp1 | loss 15 | 6/1/0 of 8 | - | win 0 | 2/2/0 of 8 | - | 0 | - | ok / ok | - / - |
| campaign_exp_02/01_exp02 | exp2 | loss 25 | 3/1/1 of 3 | 180+1302 | win 3 | 3/3/0 of 3 | - | 0 | - | ok / ok | - / - |
| campaign_exp_02/02_exp02 | exp2 | loss 46 | 4/1/1 of 6 | 990+1744 | win 0 | 2/1/0 of 6 | - | 0 | - | ok / ok | ok / - |
| campaign_exp_02/03_exp02 | exp2 | loss 28 | 5/1/0 of 5 | 180+1442 | win 15 | 4/4/0 of 5 | - | 0 | - | ok / ok | - / - |
| campaign_exp_02/04_exp02 | exp2 | loss 14 | 4/2/0 of 4 | - | win 0 | 2/1/0 of 4 | - | 0 | - | ok / ok | - / - |
| campaign_exp_02/05_exp02 | exp2 | loss 8 | 4/1/0 of 4 | - | win 1 | 2/2/0 of 4 | - | 0 | - | ok / ok | - / - |
| campaign_exp_02/06_exp02 | exp2 | loss 15 | 4/0/0 of 6 | - | win 0 | 1/1/0 of 6 | - | 0 | - | ok / ok | - / - |
| campaign_exp_02/07_exp02 | exp2 | loss 24 | 3/0/0 of 3 | - | win 0 | 1/1/0 of 3 | - | 0 | - | ok / ok | - / - |
| campaign_exp_02/08_exp02 | exp2 | loss 24 | 3/1/0 of 8 | 136+1324 | win 4 | 6/5/0 of 8 | - | 0 | - | ok / ok | - / - |
| campaign_exp_03/01_exp_03 | exp3 | loss 47 | 4/0/0 of 5 | 90+1818 | win 3 | 4/4/0 of 5 | - | 0 | - | ok / ok | ok / - |
| campaign_exp_03/02_exp_03 | exp3 | loss 41 | 2/1/0 of 2 | 1305+1035 | win 41 | 2/2/0 of 2 | - | 0 | - | ok / ok | - / - |
| campaign_exp_03/03_exp_03 | exp3 | loss 18 | 2/0/0 of 5 | - | win 0 | 3/2/1 of 5 | - | 0 | - | ok / ok | - / - |
| campaign_exp_03/04_exp_03 | exp3 | loss 37 | 4/0/2 of 4 | - | win 0 | 3/3/0 of 4 | - | 0 | - | ok / ok | - / - |
| campaign_exp_03/05_exp_03 | exp3 | loss 34 | 5/2/2 of 5 | 0+1305 | win 0 | 5/4/0 of 5 | - | 0 | - | ok / ok | - / - |
| campaign_exp_03/06_exp_03 | exp3 | timeout 90 | 1/0/0 of 4 | - | win 1 | 3/2/0 of 4 | - | 0 | - | ok / ok | ok / - |
| campaign_exp_03/07_exp_03 | exp3 | loss 18 | 1/0/0 of 2 | - | win 0 | 1/1/0 of 2 | - | 0 | - | ok / ok | - / - |
| campaign_exp_03/08_exp_03 | exp3 | loss 32 | 4/2/0 of 4 | - | win 46 | 4/4/0 of 4 | - | 0 | - | ok / ok | - / ok |
| campaign_exp_03/09_exp_03 | exp3 | timeout 90 | 4/1/0 of 9 | 1777+3623 | win 0 | 4/4/0 of 9 | - | 0 | - | ok / ok | ok / - |
| campaign_exp_03/10_exp_03 | exp3 | timeout 90 | 4/1/0 of 6 | - | win 16 | 5/5/0 of 6 | - | 0 | - | ok / ok | ok / - |
| pp01 | base | loss 18 | 1/0/1 of 1 | - | win 56 | 1/1/0 of 1 | - | 0 | - | ok / ok | - / ok |
| pp03 | base | loss 21 | 3/0/1 of 6 | 96+1140 | win 1 | 1/1/0 of 6 | - | 0 | - | ok / ok | - / - |
| pp05 | base | timeout 90 | 2/0/0 of 8 | 419+4981 | win 42 | 8/8/0 of 8 | - | 0 | - | ok / ok | ok / - |
| pp06 | base | loss 22 | 4/0/1 of 4 | - | win 0 | 1/1/0 of 4 | - | 0 | - | ok / ok | - / - |
| pp11 | base | timeout 90 | 5/2/1 of 7 | 1+2600 2940+2460 | win 9 | 7/7/0 of 7 | - | 0 | - | ok / ok | ok / - |
| pp12 | base | loss 45 | 4/3/1 of 4 | 618+2082 | win 0 | 3/3/0 of 4 | - | 0 | - | ok / ok | ok / - |
| pp13 | base | timeout 90 | 5/2/0 of 7 | 231+1524 1755+2840 | win 14 | 7/7/0 of 7 | - | 0 | - | ok / ok | ok / - |
| pp14 | base | win 1 | 1/1/0 of 5 | - | win 1 | 1/1/0 of 5 | - | 0 | - | ok / ok | - / - |
| single_missions/pp02 | base | loss 19 | 1/0/0 of 1 | - | win 74 | 1/1/0 of 1 | - | 0 | - | ok / ok | - / ok |
| single_missions/pp04 | base | loss 29 | 2/0/1 of 2 | - | win 0 | 2/2/0 of 2 | - | 0 | - | ok / ok | - / - |
| single_missions/single_01 | base | loss 19 | 3/0/0 of 3 | 165+998 | win 0 | 1/1/0 of 3 | - | 0 | - | ok / ok | - / - |
| single_missions/single_02 | base | loss 40 | 4/0/0 of 4 | 860+1559 | win 26 | 4/2/0 of 4 | - | 0 | - | ok / ok | - / - |
| single_missions/single_03 | base | loss 18 | 1/0/1 of 1 | 0+1101 | win 56 | 1/1/0 of 1 | - | 0 | - | ok / ok | - / ok |
| single_missions/single_04 | base | loss 25 | 1/0/0 of 1 | 0+1471 | win 56 | 1/1/0 of 1 | - | 0 | - | ok / ok | - / ok |
| single_missions/single_05 | base | loss 21 | 1/0/1 of 1 | 182+1083 | win 56 | 1/1/0 of 1 | - | 0 | - | ok / ok | - / ok |
| single_missions/single_06 | base | timeout 90 | 3/1/0 of 4 | 900+4500 | win 0 | 2/2/0 of 4 | - | 0 | - | ok / ok | ok / - |

fair wins 3/58, assist wins 58/58 (rerun after the siege fixes and this work; seed 1)

Over both runs (116 mission runs): 0 panics, 0 hangs, 0 load errors, 0
desyncs, 0 save/load mismatches (24 runs reached the save check), 0 script
errors, no `Event::Unsupported`.

**Every mission can be won with assist** (58/58): no script is
uncompletable in the port. pp13 needed a bot change: its main quest
`defend_smithy` is lost when the smithy is annihilated (a defeat
condition), and the bot read only victory and launch conditions; the
defeat condition's annihilation tags now become protect goals (assist
health-locks them). Before that the smithy fell at 6 minutes, also on
main (49a3a50) [checked: loss at 348 s there, 372 s with this work].

The fair bot wins 3 (11_tutorial at 10, 21_gasterbaters at 54, pp14 at 1;
the earlier run, before the siege fixes, won 6). 44 runs are losses, at
8 to 53 game minutes (median 23), and 11 time out with the quest open.
The siege fixes made the port harder and closer to the game: spawned
monsters now have their def's level (L5 to L20 instead of L1), and the
game's own castles fall to the monsters alone at 13-14 minutes in single_02
and single_03 (docs/missions.md §8.1). A bot that builds and hires but
does not defend loses about as fast.

## Why castles fell: the siege recordings

Part of "heroes die faster than the bot replaces them, the castle is
destroyed" was the port. Real-game runs of single_03 and single_02 with no
player action (`tools/oracle/record_siege.js`, docs/missions.md §8.1)
against `m2 --headless --siege` showed seven port bugs, now fixed:
spawned monsters at level 1 instead of their def's level; peasants hiding
in the castle while any enemy was near (repairs stopped); destroyed
buildings never leaving the world (houses not rebuilt); one 8 s corpse
time for every unit (lairs refilled 20 s early); lair units placed on the
wrong side of door-less lairs; a city value of 1 per building (extra houses
and mills); and zone attackers that ignored the guards hitting them. The
game's castles fall at 813 s and 833 s; the port's held 418 s / 562 s
before and now hold the full 15 minutes. The results above are a rerun
with these fixes.

## Port fixes found by the playthrough

* Tagged scenery kept (`World::load`): map objects without gameplay
  extenders were dropped, also tagged ones; 34_skeleton_king's `Protect
  entity {Protected_tag temple1}` then had no target, the elementals marched
  on the castle and destroyed it at 4 minutes.
* Buildings on place markers (`probe_fits`): `place_tradepost` has
  `zones {ObstacleID "fly_over"} {body {permit body}}` and its obstacle made
  every point of the trade-post zones unbuildable, so 12_trade_posts and
  02_exp02 could not be won. Land under an object whose zones permit a body
  now takes a building [I]; the game's TradepostsObserver (0x670430) puts a
  `place_tradepost` back at a destroyed trade post's position [O], so the
  post stands on its marker.
* Script-spawned spawners run (`Spawn` action): 08_exp_03 spawns a
  `null_spawner` and gives it the final party with `Set spawn prog`; the
  spawned entity had no spawner extender, so the final party (tag `final`,
  the main quest's target) never came [I].

## What still blocks the fair bot

These are bot limits, not port bugs: with assist every one is won.

* Defence: heroes die to rogue hunters, bears, ogres and the mission
  attacks faster than the bot replaces them; most losses are the castle
  destroyed (13, 24, 32, 33, 41, 43, 44, most of exp1-exp3).
* Escort and survival missions (pp02 99 days, 42_cross_fire, pp11's hunter)
  need the castle to hold, see above.
* Gold goals (32_robin 35000, 02_exp02 50000) and level goals (pp03 mage
  level 35) take longer than 90 minutes at the bot's income.

Real-game sample (hidden copy, `start.ps1 -Multi`, REA Frida session with
background.js, statewatch.js, startmission.js, unpause.js, record_quests.js,
exec.js): 12_trade_posts with `m2SetPlayerGold 20000`, `m2KingdomAI 1` (the
game's own Kingdom Bot). After 13.5 game minutes it had finished no quest,
not even "Visit the Port", which the port's fair bot wins; the fair bot's
stall there is the same kind of limit [R: recording
`target/oracle-recordings/playthru-12_trade_posts-kingdomai-quests.jsonl`,
not committed].

## Not done

* The port does not put `place_tradepost` back when a trade post dies
  (0x670430) and does not move markers to `@` zones (0x430b90, a console
  helper).
