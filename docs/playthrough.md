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
  zone when one is named; then the first guild of a kind and the first
  market, whose 250 a day is the town's income; the blacksmith, tavern and
  a first guard tower; only two guild kinds until six heroes are out, a
  second guild of a kind at eight heroes or when it is the only kind),
  hires heroes, upgrades, researches; quest upgrades and quest inventions
  come before the rest; keeps a reserve when fighting goals are open, 400
  for bounties once three heroes are out, the price of a quest building or
  upgrade that waits only on money (two minutes per step), and a gold goal
  only once half of it is in the treasury (a 35,000 goal held from the
  start froze the bot on 32_robin_must_die and 02_exp02);
* raises explore flags on fogged quest zones and attack flags on quest
  targets and nearby lairs, bounties (15 % of the treasury, at most 400) on
  enemy units within 30 m of its buildings, and raises idle flags; it puts
  no attack flag on what its heroes cannot take, read from the target's
  card as a player would: a unit more than four levels above the best hero
  or with more than twice the heroes' summed health, a building with more
  than four times it, or a lair whose own units are such (quest targets get
  twice the margin);
* casts panel spells (heals on wounded heroes, attack spells on enemies near
  the castle), never a scenario spell on its own heroes.

Measured in one process (`fair_set`, seed 1, 90 game minutes, no twins)
on the 54 missions pt-f7's fair run did not win, before and after the
bounty, build-order, saving and target-strength rules above: wins 3 / 2,
quests won 24 / 36, mean game time 2042 / 2318 s; the four pt-f7 wins
(11_tutorial, 12_trade_posts, 21_gasterbaters, 03_exp01) still win, so
6/58 in all. The losses that remain are the bot's play, not the port
(main quest bosses far above the heroes, lair raids on the town, as in
the real game's own Kingdom Bot on single_03, recording
bal-single_03-kai-5456).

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
| campaign_01/11_tutorial * | base | win 8 | 11/11/0 of 11 | - | win 0 | 3/2/0 of 11 | - | 0 | - | ok / ok | - / - |
| campaign_01/12_trade_posts * | base | timeout 90 | 4/2/0 of 4 | 749s+1599s 2559s+2841s | win 5 | 3/3/0 of 4 | - | 0 | - | ok / ok | ok / - |
| campaign_01/13_giant_ogre | base | loss 24 | 3/1/0 of 4 | 473s+952s | win 0 | 2/1/0 of 4 | - | 0 | - | ok / ok | - / - |
| campaign_01/14_ratking | base | loss 6 | 2/0/0 of 3 | - | win 1 | 3/2/0 of 3 | - | 0 | - | ok / ok | - / - |
| campaign_01/21_gasterbaters * | base | timeout 90 | 2/1/0 of 3 | 176s+2188s 2623s+2628s | win 0 | 2/2/0 of 3 | - | 0 | - | ok / ok | ok / - |
| campaign_01/22_attack | base | timeout 90 | 4/1/0 of 4 | 114s+5286s | win 0 | 3/2/0 of 4 | - | 0 | - | ok / ok | ok / - |
| campaign_01/23_nervous_dragon | base | loss 18 | 2/0/0 of 5 | - | win 0 | 1/1/0 of 5 | - | 0 | - | ok / ok | - / - |
| campaign_01/24_dark_mage * | base | loss 35 | 3/0/0 of 4 | 57s+1093s | win 1 | 3/2/0 of 4 | - | 0 | - | ok / ok | - / - |
| campaign_01/31_rival_gods | base | loss 22 | 2/0/0 of 4 | - | win 15 | 3/3/0 of 4 | - | 0 | - | ok / ok | - / - |
| campaign_01/32_robin_must_die | base | loss 9 | 2/0/0 of 3 | - | win 0 | 2/2/0 of 3 | - | 0 | - | ok / ok | - / - |
| campaign_01/33_lich | base | loss 19 | 1/0/0 of 2 | 161s+962s | win 0 | 1/1/0 of 2 | - | 0 | - | ok / ok | - / - |
| campaign_01/34_skeleton_king | base | loss 28 | 2/0/0 of 2 | 285s+1376s | win 1 | 1/1/0 of 2 | - | 0 | - | ok / ok | - / - |
| campaign_01/41_vampire_persuit | base | loss 17 | 2/0/1 of 3 | - | win 1 | 2/2/0 of 3 | - | 0 | - | ok / ok | - / - |
| campaign_01/42_cross_fire | base | loss 61 | 1/0/0 of 1 | 450s+3202s | win 0 | 1/1/0 of 1 | - | 0 | - | ok / ok | ok / - |
| campaign_01/43_imp | base | loss 11 | 2/0/0 of 4 | - | win 0 | 1/1/0 of 4 | - | 0 | - | ok / ok | - / - |
| campaign_01/44_demon_king | base | loss 18 | 3/0/0 of 3 | - | win 4 | 3/1/0 of 3 | - | 0 | - | ok / ok | - / - |
| pp01 | base | loss 12 | 1/0/1 of 1 | - | win 56 | 1/1/0 of 1 | - | 0 | - | ok / ok | - / ok |
| pp03 | base | loss 19 | 3/0/1 of 6 | 92s+1030s | win 1 | 1/1/0 of 6 | - | 0 | - | ok / ok | - / - |
| pp05 | base | timeout 90 | 2/0/0 of 8 | 419s+4981s | win 40 | 8/8/0 of 8 | - | 0 | - | ok / ok | ok / - |
| pp06 | base | loss 16 | 4/0/1 of 4 | - | win 0 | 1/1/0 of 4 | - | 0 | - | ok / ok | - / - |
| pp11 | base | timeout 90 | 5/2/1 of 7 | 471s+4929s | win 10 | 7/7/0 of 7 | - | 0 | - | ok / ok | ok / - |
| pp12 | base | loss 45 | 4/2/1 of 4 | 328s+2372s | win 0 | 3/3/0 of 4 | - | 0 | - | ok / ok | ok / - |
| pp13 | base | timeout 90 | 4/2/0 of 7 | 661s+1094s 1755s+3645s | win 14 | 7/7/0 of 7 | - | 0 | - | ok / ok | ok / - |
| pp14 | base | loss 34 | 5/0/0 of 5 | 406s+1349s | win 2 | 1/1/0 of 5 | - | 0 | - | ok / ok | - / - |
| single_missions/pp02 | base | loss 19 | 1/0/0 of 1 | - | win 74 | 1/1/0 of 1 | - | 0 | - | ok / ok | - / ok |
| single_missions/pp04 | base | loss 13 | 2/0/1 of 2 | - | win 0 | 2/2/0 of 2 | - | 0 | - | ok / ok | - / - |
| single_missions/single_01 | base | loss 17 | 3/0/0 of 3 | - | win 0 | 1/1/0 of 3 | - | 0 | - | ok / ok | - / - |
| single_missions/single_02 | base | win 8 | 4/1/0 of 4 | - | win 0 | 4/4/0 of 4 | - | 0 | - | ok / ok | - / - |
| single_missions/single_03 | base | loss 27 | 1/0/1 of 1 | 0s+1611s | win 56 | 1/1/0 of 1 | - | 0 | - | ok / ok | - / ok |
| single_missions/single_04 | base | loss 22 | 1/0/0 of 1 | 0s+1329s | win 56 | 1/1/0 of 1 | - | 0 | - | ok / ok | - / ok |
| single_missions/single_05 | base | loss 19 | 1/0/1 of 1 | - | win 56 | 1/1/0 of 1 | - | 0 | - | ok / ok | - / ok |
| single_missions/single_06 * | base | timeout 90 | 3/1/0 of 4 | 900s+4500s | win 0 | 2/2/0 of 4 | - | 0 | - | ok / ok | ok / - |
| campaign_exp_01/01_exp01 | exp1 | loss 11 | 3/0/1 of 3 | - | win 0 | 1/1/0 of 3 | - | 0 | - | ok / ok | - / - |
| campaign_exp_01/02_exp01 | exp1 | loss 10 | 2/0/1 of 4 | - | win 15 | 4/4/0 of 4 | - | 0 | - | ok / ok | - / - |
| campaign_exp_01/03_exp01 | exp1 | loss 12 | 6/4/0 of 6 | - | win 3 | 6/4/0 of 6 | - | 0 | - | ok / ok | - / - |
| campaign_exp_01/04_exp01 | exp1 | loss 12 | 4/0/1 of 4 | - | win 0 | 2/2/0 of 4 | - | 0 | - | ok / ok | - / - |
| campaign_exp_01/05_exp01 | exp1 | loss 12 | 3/0/0 of 4 | - | win 1 | 1/1/0 of 4 | - | 0 | - | ok / ok | - / - |
| campaign_exp_01/06_exp01 | exp1 | timeout 90 | 3/1/0 of 5 | 0s+2386s 2386s+3014s | win 0 | 3/2/0 of 5 | - | 0 | - | ok / ok | ok / - |
| campaign_exp_01/07_exp01 | exp1 | loss 12 | 3/1/0 of 3 | - | win 1 | 3/3/0 of 3 | - | 0 | - | ok / ok | - / - |
| campaign_exp_01/08_exp01 | exp1 | loss 16 | 6/1/0 of 8 | - | win 0 | 2/2/0 of 8 | - | 0 | - | ok / ok | - / - |
| campaign_exp_02/01_exp02 | exp2 | loss 14 | 3/1/1 of 3 | - | win 3 | 3/3/0 of 3 | - | 0 | - | ok / ok | - / - |
| campaign_exp_02/02_exp02 | exp2 | loss 27 | 3/1/1 of 6 | - | win 0 | 2/1/0 of 6 | - | 0 | - | ok / ok | - / - |
| campaign_exp_02/03_exp02 | exp2 | loss 21 | 4/1/0 of 5 | - | win 17 | 4/4/0 of 5 | - | 0 | - | ok / ok | - / - |
| campaign_exp_02/04_exp02 | exp2 | loss 20 | 4/2/0 of 4 | 145s+1026s | win 0 | 2/1/0 of 4 | - | 0 | - | ok / ok | - / - |
| campaign_exp_02/05_exp02 | exp2 | loss 11 | 2/1/0 of 4 | - | win 0 | 2/2/0 of 4 | - | 0 | - | ok / ok | - / - |
| campaign_exp_02/06_exp02 | exp2 | loss 10 | 4/0/0 of 6 | - | win 0 | 1/1/0 of 6 | - | 0 | - | ok / ok | - / - |
| campaign_exp_02/07_exp02 | exp2 | loss 16 | 2/0/0 of 3 | - | win 0 | 1/1/0 of 3 | - | 0 | - | ok / ok | - / - |
| campaign_exp_02/08_exp02 | exp2 | loss 18 | 2/1/0 of 8 | 136s+923s | win 5 | 6/5/0 of 8 | - | 0 | - | ok / ok | - / - |
| campaign_exp_03/01_exp_03 * | exp3 | loss 41 | 5/0/0 of 5 | 252s+2205s | win 2 | 4/4/0 of 5 | - | 0 | - | ok / ok | - / - |
| campaign_exp_03/02_exp_03 | exp3 | loss 14 | 2/0/1 of 2 | - | win 41 | 2/2/0 of 2 | - | 0 | - | ok / ok | - / - |
| campaign_exp_03/03_exp_03 * | exp3 | loss 17 | 2/0/0 of 5 | - | win 0 | 3/2/1 of 5 | - | 0 | - | ok / ok | - / - |
| campaign_exp_03/04_exp_03 | exp3 | loss 31 | 4/0/1 of 4 | - | win 0 | 3/3/0 of 4 | - | 0 | - | ok / ok | - / - |
| campaign_exp_03/05_exp_03 | exp3 | loss 31 | 5/1/2 of 5 | 331s+974s | win 0 | 5/4/0 of 5 | - | 0 | - | ok / ok | - / - |
| campaign_exp_03/06_exp_03 | exp3 | loss 18 | 1/0/0 of 4 | - | win 1 | 3/2/0 of 4 | - | 0 | - | ok / ok | - / - |
| campaign_exp_03/07_exp_03 | exp3 | loss 18 | 1/0/0 of 2 | - | win 0 | 1/1/0 of 2 | - | 0 | - | ok / ok | - / - |
| campaign_exp_03/08_exp_03 * | exp3 | loss 42 | 4/1/0 of 4 | - | win 59 | 4/4/0 of 4 | - | 0 | - | ok / ok | - / ok |
| campaign_exp_03/09_exp_03 | exp3 | timeout 90 | 4/1/0 of 9 | 0s+2948s 2949s+2451s | win 0 | 4/4/0 of 9 | - | 0 | - | ok / ok | ok / - |
| campaign_exp_03/10_exp_03 | exp3 | loss 32 | 5/1/0 of 6 | 887s+1029s | win 2 | 3/3/0 of 6 | - | 0 | - | ok / ok | - / - |

fair wins 2/58, assist wins 58/58 (seed 1, one mission at a time,
`--jobs 1`, main a7702a2, STATE_VERSION 29; rows marked * are fair reruns
with the bot fix below, everything else is the a7702a2 run).

This run (round F): the full run on a7702a2 gave fair 1/58 (single_02 at 8,
new) and assist 58/58, 0 panics, hangs, desyncs, save/load mismatches or
script errors; 16 fair rows and 3 assist rows changed against the last
run (`D:/m2native/target/playthru-108`, fair 2/58, assist 58/58, not
tabled here). Fair wins lost or regressed:

* 11_tutorial (fair 7/5 quests before, 3/1 now): the bot built nothing.
  The mission's own shop now gates the tutorial's guilds on its quests
  (`quest_helper`, CommodityQuestHelper 0x43d420, as the game does), and
  with no hero guild yet the bot's opening tried guilds only, so it never
  built the `tower_guard` the active quest wanted. Fixed in the bot: with
  no guild on sale it builds what the castle offers, quest buildings first
  (`autoplay.rs`). Rerun: fair win at 8 with 11/11 quests.
* single_06 (fair win at 15 before): the win came after the `randomizer`
  trigger had fired at 0 s; since the Randomization term is off (0a8f750,
  as in the game without the menu box) the run differs from the start, the
  bot's heroes all die by 310 s (zombies, serpents) and the castle falls at
  about 910 s. The mission is not lost then: `donot_destroy_castle` has no
  `victory_condition`, so it is won at 0 s and its defeat condition is never
  checked. That was a port fault: in the game an empty quest condition is
  false (0x666a90 / 0x6664f0 [O, REA procedure_assembly], missions.md §9),
  so the quest stays active and the castle's loss loses the mission. Fixed;
  rerun (port, one process, `D:/m2native/target/quest-empty-cond`): fair
  loss at 16 (castle destroyed), assist win at 0. The other missions with
  such quests keep their results (assist wins 11_tutorial, 12, 22_attack,
  43_imp, 10_exp_03, pp12; fair 11_tutorial win at 8); only their won-quest
  counts drop by that quest.
* 21_gasterbaters (fair win at 7 before): a hero now reaches zone
  `around_minotaur` at 109 s, which sets the cave's spawn program to
  `minotaur` (trigger `find_minotaur_logo`); the L10 minotaur keeps killing
  the bot's heroes and none reaches `around_towers` (find_foundation).
  A different path of the same bot; no script or port fault found.

The other fair changes are loss times and timeouts (pp11, pp13, 06_exp01,
09_exp_03 now time out). Assist: 11_tutorial wins with 3/2 quests (5/4),
03_exp01 at 3 (5), 03_exp02 at 17 (45).

Previous run (round E, main 8cbd5ff with the prerequisite-reachability check 0x486aa0):
fair wins 11_tutorial at 4, 21_gasterbaters at 17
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

## Bot or port: single_03 against the real game

Three real single_03 runs (hidden copy, the usual Frida scripts plus
record_siege.js and record_gold.js; recordings under
`target/oracle-recordings/bal-single_03-*`, not committed) set the port's
numbers beside the game's [R]:

* Monster strength: every monster, lair and town unit has the same max
  health at the same level (serpent L5 120, skeleton L5 60, zombie L10 120,
  ogre L15 850, lairs 800-3000, castle 1500).
* Income with no player action: the game's treasury goes 5000 -> 6500 in
  900 s, the port's 5000 -> 6750.
* Castle fall with no player action: game 909 s, port 714-1026 s over three
  seeds.
* Six heroes spawned from the console (`spawnat`, M2_SIEGE_SPAWN in the
  port) have no guild: in the game they stand idle and leave the scene
  together at about 466 s; in the port they fight and die. Homeless
  console heroes are not what a player hires, so this run says nothing
  about hired heroes.
* The game's own Kingdom Bot (`m2KingdomAI 1`; the port's M2_KINGDOM_AI=1
  in siege mode): the game's castle fell at 930 s after it lost all its
  guilds; the bot itself loses single_03. In the port the same bot built
  only a market in the first 230 s: an upgrading seller sold nothing. The
  game sells from an upgrading castle (its castle upgraded at 10 s and sold
  guild_rogue at 16 s and guild_hunter at 25 s while its health rose; the
  build check 0x603330 asks only for a living seller, 0x43b6e0, with a shop
  list, 0x58a880 [O]); fixed in `World::build_offer`. With the fix the
  port's bot has a guild at 70 s (game 16 s).
* Heroes broke off in the game, not in the port: the game's heroes leave a
  fight at 14-40 % health (HealthReflex 0x4ef9e0, 35 % for hunters), walk
  home and are back to full health within about 10 s. The port's entered
  safety mode too, but the next hit made them turn on the attacker: the port
  let the behaviour react to every hit, while the game first asks the
  current task (vt19), and GoSafetyBuildingFearTask (0x511af0) and
  GoHomeTask (0x510fb0) always keep running [O]. Fixed in
  `UnitEnv::handles_react`. The port's heroes with the Kingdom Bot now
  live 100-500 s (the game's 100-600 s), and the fair bot holds single_03
  for 2099 s instead of 1370 s (still a loss).
* Still different: with the Kingdom Bot the port's castle stands after 16
  minutes on three seeds; the game's fell at 930 s (one run).

The upgrading-seller fix does not change the fair bot's single_03 and
14_ratking results (it upgrades the castle only after four heroes). 14_ratking is a bot limit:
the boss_ratman_king raids the castle zone every ~47 s for as long as no
neutral cheese_trap exists. Nobody builds the trap: the mission spawns it
(neutral, `cheeze_trap_appears`) in `defend_caravan`'s victory reaction,
after `visit_port`, and the fair bot wins neither quest.

## Not done

* Trade-post markers (world::markers): a building put on one takes it
  (0x430b90, a building spawn effect with a 2 s SoftDeleter, not a console
  helper) and a dead trade post puts one back (0x670430); the fades are not
  drawn (gaps row 209).
