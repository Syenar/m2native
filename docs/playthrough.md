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
| campaign_01/11_tutorial | base | win 4 | 7/6/0 of 11 | - | win 0 | 5/4/0 of 11 | - | 0 | - | ok / ok | - / - |
| campaign_01/12_trade_posts | base | timeout 90 | 4/2/0 of 4 | 675+2142 3072+2016 | win 7 | 3/3/0 of 4 | - | 0 | - | ok / ok | ok / - |
| campaign_01/13_giant_ogre | base | loss 12 | 3/0/0 of 4 | - | win 0 | 2/1/0 of 4 | - | 0 | - | ok / ok | - / - |
| campaign_01/14_ratking | base | loss 6 | 2/0/0 of 3 | - | win 1 | 3/2/0 of 3 | - | 0 | - | ok / ok | - / - |
| campaign_01/21_gasterbaters | base | win 17 | 2/2/0 of 3 | - | win 0 | 2/2/0 of 3 | - | 0 | - | ok / ok | - / - |
| campaign_01/22_attack | base | timeout 90 | 4/1/0 of 4 | 196+5204 | win 0 | 3/2/0 of 4 | - | 0 | - | ok / ok | ok / - |
| campaign_01/23_nervous_dragon | base | loss 20 | 2/0/0 of 5 | - | win 0 | 1/1/0 of 5 | - | 0 | - | ok / ok | - / - |
| campaign_01/24_dark_mage | base | loss 30 | 3/0/0 of 4 | 57+1518 | win 1 | 3/2/0 of 4 | - | 0 | - | ok / ok | - / - |
| campaign_01/31_rival_gods | base | loss 27 | 2/0/0 of 4 | - | win 12 | 3/3/0 of 4 | - | 0 | - | ok / ok | - / - |
| campaign_01/32_robin_must_die | base | loss 11 | 2/0/0 of 3 | - | win 0 | 2/2/0 of 3 | - | 0 | - | ok / ok | - / - |
| campaign_01/33_lich | base | loss 19 | 2/0/0 of 2 | - | win 0 | 1/1/0 of 2 | - | 0 | - | ok / ok | - / - |
| campaign_01/34_skeleton_king | base | loss 67 | 2/0/0 of 2 | 287+3313 | win 1 | 1/1/0 of 2 | - | 0 | - | ok / ok | ok / - |
| campaign_01/41_vampire_persuit | base | loss 16 | 1/0/0 of 3 | - | win 1 | 2/2/0 of 3 | - | 0 | - | ok / ok | - / - |
| campaign_01/42_cross_fire | base | loss 28 | 1/0/0 of 1 | 450+1242 | win 0 | 1/1/0 of 1 | - | 0 | - | ok / ok | - / - |
| campaign_01/43_imp | base | loss 13 | 2/0/0 of 4 | - | win 0 | 1/1/0 of 4 | - | 0 | - | ok / ok | - / - |
| campaign_01/44_demon_king | base | loss 12 | 3/0/0 of 3 | - | win 4 | 3/1/0 of 3 | - | 0 | - | ok / ok | - / - |
| pp01 | base | loss 14 | 1/0/1 of 1 | - | win 56 | 1/1/0 of 1 | - | 0 | - | ok / ok | - / ok |
| pp03 | base | loss 14 | 3/0/1 of 6 | - | win 1 | 1/1/0 of 6 | - | 0 | - | ok / ok | - / - |
| pp05 | base | timeout 90 | 2/0/0 of 8 | 419+4981 | win 42 | 8/8/0 of 8 | - | 0 | - | ok / ok | ok / - |
| pp06 | base | loss 17 | 4/0/1 of 4 | - | win 0 | 1/1/0 of 4 | - | 0 | - | ok / ok | - / - |
| pp11 | base | loss 11 | 5/2/1 of 7 | - | win 9 | 7/7/0 of 7 | - | 0 | - | ok / ok | - / - |
| pp12 | base | loss 45 | 4/2/1 of 4 | 943+1757 | win 0 | 3/3/0 of 4 | - | 0 | - | ok / ok | ok / - |
| pp13 | base | loss 19 | 4/1/0 of 7 | - | win 14 | 7/7/0 of 7 | - | 0 | - | ok / ok | - / - |
| pp14 | base | win 1 | 1/1/0 of 5 | - | win 1 | 1/1/0 of 5 | - | 0 | - | ok / ok | - / - |
| single_missions/pp02 | base | loss 19 | 1/0/0 of 1 | - | win 74 | 1/1/0 of 1 | - | 0 | - | ok / ok | - / ok |
| single_missions/pp04 | base | loss 16 | 2/0/1 of 2 | - | win 0 | 2/2/0 of 2 | - | 0 | - | ok / ok | - / - |
| single_missions/single_01 | base | loss 13 | 3/0/0 of 3 | - | win 0 | 1/1/0 of 3 | - | 0 | - | ok / ok | - / - |
| single_missions/single_02 | base | loss 20 | 4/0/0 of 4 | - | win 0 | 4/4/0 of 4 | - | 0 | - | ok / ok | - / - |
| single_missions/single_03 | base | loss 20 | 1/0/1 of 1 | 0+1177 | win 56 | 1/1/0 of 1 | - | 0 | - | ok / ok | - / ok |
| single_missions/single_04 | base | loss 19 | 1/0/0 of 1 | 0+1150 | win 56 | 1/1/0 of 1 | - | 0 | - | ok / ok | - / ok |
| single_missions/single_05 | base | loss 17 | 1/0/1 of 1 | - | win 56 | 1/1/0 of 1 | - | 0 | - | ok / ok | - / ok |
| single_missions/single_06 | base | win 86 | 4/2/0 of 4 | - | win 0 | 2/2/0 of 4 | - | 0 | - | ok / ok | ok / - |
| campaign_exp_01/01_exp01 | exp1 | loss 13 | 3/0/1 of 3 | - | win 0 | 1/1/0 of 3 | - | 0 | - | ok / ok | - / - |
| campaign_exp_01/02_exp01 | exp1 | loss 15 | 2/0/1 of 4 | - | win 14 | 4/4/0 of 4 | - | 0 | - | ok / ok | - / - |
| campaign_exp_01/03_exp01 | exp1 | loss 16 | 5/2/0 of 6 | - | win 7 | 6/6/0 of 6 | - | 0 | - | ok / ok | - / - |
| campaign_exp_01/04_exp01 | exp1 | loss 16 | 4/0/1 of 4 | - | win 0 | 2/2/0 of 4 | - | 0 | - | ok / ok | - / - |
| campaign_exp_01/05_exp01 | exp1 | loss 13 | 3/0/0 of 4 | - | win 1 | 1/1/0 of 4 | - | 0 | - | ok / ok | - / - |
| campaign_exp_01/06_exp01 | exp1 | loss 9 | 3/1/0 of 5 | - | win 0 | 3/2/0 of 5 | - | 0 | - | ok / ok | - / - |
| campaign_exp_01/07_exp01 | exp1 | loss 16 | 3/1/0 of 3 | - | win 1 | 3/3/0 of 3 | - | 0 | - | ok / ok | - / - |
| campaign_exp_01/08_exp01 | exp1 | loss 12 | 5/1/0 of 8 | - | win 0 | 2/2/0 of 8 | - | 0 | - | ok / ok | - / - |
| campaign_exp_02/01_exp02 | exp2 | loss 18 | 3/1/1 of 3 | - | win 3 | 3/3/0 of 3 | - | 0 | - | ok / ok | - / - |
| campaign_exp_02/02_exp02 | exp2 | loss 30 | 3/1/1 of 6 | - | win 0 | 2/1/0 of 6 | - | 0 | - | ok / ok | - / - |
| campaign_exp_02/03_exp02 | exp2 | loss 16 | 4/1/0 of 5 | - | win 34 | 5/5/0 of 5 | - | 0 | - | ok / ok | - / - |
| campaign_exp_02/04_exp02 | exp2 | loss 10 | 4/2/0 of 4 | - | win 0 | 2/1/0 of 4 | - | 0 | - | ok / ok | - / - |
| campaign_exp_02/05_exp02 | exp2 | loss 11 | 2/1/0 of 4 | - | win 0 | 2/2/0 of 4 | - | 0 | - | ok / ok | - / - |
| campaign_exp_02/06_exp02 | exp2 | loss 11 | 4/0/0 of 6 | - | win 0 | 1/1/0 of 6 | - | 0 | - | ok / ok | - / - |
| campaign_exp_02/07_exp02 | exp2 | loss 15 | 2/0/0 of 3 | - | win 0 | 1/1/0 of 3 | - | 0 | - | ok / ok | - / - |
| campaign_exp_02/08_exp02 | exp2 | loss 14 | 2/1/0 of 8 | - | win 4 | 6/5/0 of 8 | - | 0 | - | ok / ok | - / - |
| campaign_exp_03/01_exp_03 | exp3 | loss 26 | 3/0/0 of 5 | 60+1497 | win 3 | 4/4/0 of 5 | - | 0 | - | ok / ok | - / - |
| campaign_exp_03/02_exp_03 | exp3 | loss 16 | 2/0/1 of 2 | - | win 41 | 2/2/0 of 2 | - | 0 | - | ok / ok | - / - |
| campaign_exp_03/03_exp_03 | exp3 | loss 14 | 2/0/0 of 5 | - | win 0 | 3/2/1 of 5 | - | 0 | - | ok / ok | - / - |
| campaign_exp_03/04_exp_03 | exp3 | loss 18 | 4/0/0 of 4 | - | win 0 | 3/3/0 of 4 | - | 0 | - | ok / ok | - / - |
| campaign_exp_03/05_exp_03 | exp3 | loss 18 | 5/0/0 of 5 | - | win 0 | 5/4/0 of 5 | - | 0 | - | ok / ok | - / - |
| campaign_exp_03/06_exp_03 | exp3 | loss 21 | 1/0/0 of 4 | - | win 1 | 3/2/0 of 4 | - | 0 | - | ok / ok | - / - |
| campaign_exp_03/07_exp_03 | exp3 | loss 26 | 1/0/0 of 2 | 360+945 | win 0 | 1/1/0 of 2 | - | 0 | - | ok / ok | - / - |
| campaign_exp_03/08_exp_03 | exp3 | loss 49 | 4/3/0 of 4 | - | win 59 | 4/4/0 of 4 | - | 0 | - | ok / ok | ok / ok |
| campaign_exp_03/09_exp_03 | exp3 | loss 36 | 4/1/0 of 9 | 691+1435 | win 0 | 4/4/0 of 9 | - | 0 | - | ok / ok | - / - |
| campaign_exp_03/10_exp_03 | exp3 | timeout 90 | 5/2/0 of 6 | 3655+997 | win 28 | 5/5/0 of 6 | - | 0 | - | ok / ok | ok / - |

fair wins 4/58, assist wins 58/58 (seed 1, one mission at a time,
`--jobs 1`, main 8cbd5ff with the prerequisite-reachability check 0x486aa0)

This run (round E): fair wins 11_tutorial at 4, 21_gasterbaters at 17
(new), pp14 at 1 and single_06 at 86; single_02 now loses at 20 (it won at
9 in the run below). 50 losses, 4 timeouts; 8 fair rows changed against
the previous run, assist unchanged (58/58). Again 0 panics, hangs, desyncs, save/load
mismatches (14 save checks) or script errors. The zone fights' pursuit limit
was tried and left out (single_02 castle at 1211 s, docs/missions.md
§8.1.1); since round F it is in, with `.black_out` (single_02 castle mean
905 s, game 902 s); this table was not rerun.

Previous run (fair 4/58, assist 58/58, after the guard patrol-zone and
GuardPoint radius changes below):

Over both runs (116 mission runs): 0 panics, 0 hangs, 0 load errors, 0
desyncs, 0 save/load mismatches (14 runs reached the save check), 0 script
errors, no `Event::Unsupported`.

**Every mission can be won with assist** (58/58): no script is
uncompletable in the port. single_02 needed a bot change: its main quest
`destroy_boss_logos` asks `building exist[kingdom=enemy
building=logovo_dragon count=0 operation===]` (and the ogre and vampire
lairs), and the bot made no goal of an enemy building count of 0; such a
term is now a kill goal for that def (attack flags; assist removes them).
Without it assist timed out on single_02 (same seed, run just before).

The fair bot wins 4: 11_tutorial at 4, pp14 at 1, single_02 at 9 and
single_06 at 29 (new; it timed out before). 48 runs are losses and 6 time
out with the quest open. Against the previous round (fair 3, assist
58/58) 13 fair rows changed, mostly loss times; 09_exp_03 now loses at 28
instead of timing out.

Regression found and fixed: with guards fighting only through their
patrol zone, assist lost 03_exp02 at 31 min (three of its eight
`unique_tower_guard` towers destroyed, the script's lose trigger
`3tower_destroyed`). It was not the guards: over seeds 1-6 the assist bot
won the mission 2 of 6 times with the old guards and 1 of 6 with the new
ones, as the towers fell to serpents, skeletons and the dragon either
way. The quest `build_towers` asks for eight towers the castle does not
sell (they are won by reaching their sites); assist now locks the health
of the quest buildings the player holds and cannot buy, and wins seeds
1-4.

Port changes in this round that move the results:
* Guards fight only through PatrolTask's AttackEntityInZone (0x527120 /
  0x526d00), not on sight, and patrol with their post's GuardPoint radii
  from its def (castles 15 / 20, guard towers 12 / 18, lairs 20 / 25; the
  port had 5 / 10 everywhere) [O+R] (docs/missions.md §8.1.1).

Earlier round:
* Sleeping monsters wake only on hits (HeroMonster React 0x4e56b0; the
  sight reaction skips a Sleep task) [O+R].
* A pursuit ends after `m2PursueTask_LimitTime` (10 s): PursueTask
  OnStart 0x507f10 sets the deadline, Process 0x5080e0 returns 0 at it and
  AttackEntity Process 0x50c790 then ends with 2 (no `.black_out`); the
  AttackEntity static params default to a limited pursuit (ctor 0x50bc50,
  0x4282b0) [O]. In reach a fight no longer gives up on time. Zone orders
  still chase (docs/missions.md §8.1.1).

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

* Trade-post markers (world::markers): a building put on one takes it
  (0x430b90, a building spawn effect with a 2 s SoftDeleter, not a console
  helper) and a dead trade post puts one back (0x670430); the fades are not
  drawn (gaps row 209).
