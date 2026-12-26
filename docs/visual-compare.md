# The port next to the real game: effects, gear and HUD

Screens of the real game were grabbed from a hidden copy (`tools/oracle`:
`grab.js` on `xRender::eScreen::Present`, scenes set up with `exec.js`) and
the same scenes were rendered with the port's headless `--shot` at the same
size (3840x2160) and camera (`--camera X,Y,Z,YAW,PITCH,DIST`, new). The
screenshots stay out of the repository.

Labels: [O] read from the binary or data through REA, [R] seen in the real
game's frames (a recording), [I] inferred.

## Scenes

| Scene | Real game | Port |
|---|---|---|
| Mission start | single_01 after the intro and the advisor's boxes, `cam` logged | `--map single_01 --ticks 100` |
| Castle selected | `gui SelectMyCastleAction` | `--select castle --card` |
| Quest log | `gui QuestlogOpenAction` | `--menu QUEST_LOG` |
| Damaged castle | `castlehp 0.3`, then `0.2` | `--fxdemo` (castle at 40 %) |
| Heroes | `m2SpawnCrowd` warriors, hunters, a mage, rats; `exp` to level 7-14 | `--fxdemo` |
| In-game menu | Escape | `--menu MENU_INGAME` |
| Options | `gui IngameOpenOptionsAction` | `--menu OPTIONS` |

Real camera at the start: pitch 0.7600, yaw 0.3109, fov 1.1345, distance
43.6, target (13.0827, 32.0303, 6.2352) [R]. The port now starts at target
(13.0827, 32.0303, 6.2659): same x/y, 3 cm higher [R].

## Fixed

1. **Def scale** (`{xform scale S}` in a def). eEntity::LoadIt (scene.dll
   0x10002730) keeps the scale at entity+0x60 apart from the angles and sets
   it only for a `scale` key, so a map entity without one keeps its def's
   [O]. The port dropped def scales: the castle (0.6) was drawn 1/0.6 too
   big, its `door_p` (the start camera target, SetDefaultCameraPosition
   0x4cbdf0) 1/0.6 too far from its centre, heroes (1.0-1.45) too small. Now
   the scene, units, linked gear (through the bone matrices), buildings
   raised in play and fire points carry it; the world's obstacle outlines and
   door are scaled with it, and a map `scale` replaces the def's (the fog
   visor already scaled by def × instance; it now gets the replaced value)
   [O]. Castle size, door, start camera and selection marker match [R].
2. **Nation colour.** `*nati_*` building pieces take their kingdom's `color`
   (Kingdom+0xf4) as entity colour +0x98: 0x65c8a0 reads the kingdom
   (`MOV EDX,[EAX+0xf4]`), 0x65c7f0 / 0x65c730 set it on the pieces whose
   name holds `nati_` [O] (REA `ev_0c472e80e2d574aef4c95e419e4347d6c6ed1ba2c9d28e7014cffbdd9c218d45`),
   and the view draws it as TFACTOR (docs/render/land.md). The port's roofs
   were grey; the player's are now blue (0xff6cabff) on the map's buildings
   and on those raised in play [R].
3. **Selection panel of the castle** [R]: the name is `#castle_name`
   ("Royal Palace", the label's own white font, not the string's markup);
   no kingdom name as task line; no level bar or task marker; the
   production line (bar and queue) only while something is trained; the
   castle shows the kingdom's treasury.
4. **Tagged text** (`<font face=..>` runs): drawn 1 px tighter a glyph than a
   kerning-0 label (quest titles: 184 px real, 265 px port before, now
   matching) [R]; the tag parser keeps a per-run kerning at style+0x38
   (0x7da1a0, `kerning` attribute) [O], why it is -1 without the attribute
   is not traced (the Defaults give 0) [I].
5. **`formatted_mode` labels** use the tagged-text Defaults of
   `interface/enguine/common/taggedtext.xml` (read at 0x7d7030; built-in
   default `TAL_WIDTH`, 0x7d68b0) [O]: a TAL_LEFT label is justified and a
   line is as tall as its tallest glyph (quest description: 22 px lines in
   both now) [R].
6. **Option sliders** draw no dent at the first and last stop [R].

## Matched without change

In-game menu (frame, buttons, captions: pixel positions equal) [R]; quest
log frame, lists, title, status and counter labels [R]; options window frame,
tabs, sliders, check boxes, buttons [R]; selection panel frame, portrait,
health bar and gold box; minimap frame and the four buttons above it; the
action panel (castle build buttons, costs); top bar; selection marker
corners; fires and smoke on damaged buildings appear at their bones.

Counts: 7 scenes compared; 6 differences fixed; 14 elements matched as they
were; 12 differences remain (below).

## Remaining

* Minimap (round 2, real grab `m2oracle-53728-b11`, port `--map single_01
  --ticks 200`): now matched in kind: black unexplored, explored land
  yellow with the terrain grain and a soft edge, building signs, the
  camera trapezoid [R]. The dots are the kingdom colours in both (the
  "orange" real dots are the monster kingdom's 0xffff635e rats; round 3,
  hud.md "Minimap") [O][R]. Still different: the camera edges' colour is
  a guess.
* Castle panel residents and income (round 2): the port lists the castle's
  citizens with counts and `+50` after the treasury [O] (hud.md "Entity
  card"); the `+50` is not green yet and the counts were not grabbed at the
  same moment as the real frame.
* A row of six small slots above the selection panel in the port; none in
  the real game [R]. Fixed: they were the magic panel backdrop `spellpanel`
  (M2_SPELLPANEL, 256 px from the layout) drawn with no spell; MagicPanel
  fill 0x5beeb0 sets its width to 0x5be220(n) =
  (m + 1) * `item_border` + 32 * m + 52, m = min(`size_columns`, n), and
  `visible` to n > 0 [O]. Port shot of single_01 with the castle selected
  no longer shows them.
* Quest list rows: real two-line titles use 22 px lines, the port 17 [R].
  A plain text steps by Font+0x28, the font's tallest glyph (0x7c6b80,
  0x7e1c00) [O]: 23 px for `minion_paragraph`, which the port now uses;
  the 22 read from the frame is to be measured again.
* The mage guild of single_01 belongs to a kingdom whose colour is
  0xffdd9bff in the map; the real roof looks player blue [R] (kingdom or
  ownership not traced).
* Options: the V-sync box is now grey while windowed, as in the real game
  (round 3) [O][R]. The dark track behind the sliders
  now draws (round 4): texture-set tracks keep their own size and add an
  unnormalised `autocoef` share (TexturesSet resize 0x797d70), so
  `m2_scroll_hs_bar`'s one autosize row of coefficient 0 stays 20 px high
  instead of collapsing [O]; port shot checked against
  `real_g11_options` [R]. Still different: the real grey backdrop
  instead of the scene (the port dims the scene to half through the root's
  TRANS50DARK) [R]. The port draws `M2_BG1` (m2_gui tuv 13, an opaque
  256 px tile averaging RGB 28,51,71) tiled and tinted 0x80000000, i.e. a
  half-black veil; a real-game pixel sample of the backdrop would tell
  whether the original keeps the tile's colour. Run 57044 (single_01,
  `IngameOpenOptionsAction`): the frame after the box closed shows the scene
  scaled by 0.47-0.66 equally in R, G and B, so a black veil as in the port
  [R]; a frame two minutes later, after Escape and a castle selection, had
  no scene at all (black to RGB 29,37,39), cause not found.
* Waiting bars: the magenta is the real game's too. GUI::ProgressBar
  0x7e9da0 tints its `bar` child with `color AND bar_color` (`and eax, edi`
  at 0x7e9f5d) and `bar_frame` with `color`; the waiting bar's
  M2_ACTION_BUT_NORMAL 0xFFFFFFA0 AND FUCHSIA gives 0xFFFF00A0, so FUCHSIA
  is no colour key [O, `ev_6cb8d21a…`]. The port draws the same.
* In-game menu: the first button is now focused and lit, as in the real
  game (round 3) [R].
* Fires: the real castle at 20-30 % burns with more and larger flames and
  thicker smoke than the port at 40 % [R]; not compared at equal health.
* Unit cards and arrows in flight: selecting a hero through the selection
  control from Frida faulted, so no hero card and no missile frames were
  grabbed.
* The real scene is dimmed under the quest log and the menus. The port
  dims it too (the in-game menu to about 40 %, the options to 50 %,
  measured in the round-3 shots); the real levels were not measured.
* Loading screen (round 3): port `--menu LOADING_SCR --map single_01` next
  to the real `m2oracle-17112-s2` / `m2oracle-53728-b0`: same picture set,
  description top right with title and mission name, logo top right, tip
  and Start at the bottom [R]. Still different (4K crops): the real box
  ends just under the text while the port's runs to the bottom, the real
  box starts about 90 px lower, the real text is spaced wider and wraps
  earlier; the real frame has a status line top left (the "No Internet
  connection" notice).
* Round 3, not compared with a real frame (no multiplayer or end-screen
  recording): the chat panel (`--chat "+Ann:hi;Bob:yo"`), the waiting
  window (`--waiting Bob:16,Cid:6`, the host at 16 s and 6 s: Bob's kick
  shown, Cid's countdown 9) and the end screen with its statistics column
  (`--aftermath win --ticks 3000`: day 4, gold gained, kills). The bars in
  the waiting window are drawn in the skin's FUCHSIA `bar_color`, which
  looks wrong.

## Tools

* `m2 --shot ... --camera X,Y,Z,YAW,PITCH,DIST` sets the camera after the
  start position and prints the camera, castle and door. The pitch does
  apply: shots of single_01 at pitch 0.4 and 1.4 differ. Without
  `--close-boxes` the mission's opening message box covers the whole frame,
  so every camera gives the same picture (byte-identical PNGs at
  640x360); pass `--close-boxes` when comparing cameras.
* `m2tool ui tree` with `M2_UI_ALL_PROPS=1` prints every property.

## Round 2: units, doors, message boxes

A second hidden copy (pid 44828; `start.ps1 -Multi`, `background.js`,
`grab.js`, `statewatch.js`, `startmission.js`, `unpause.js`, `exec.js`)
ran single_01 with three `hero_warrior` spawned; grabs
`m2oracle-44828-start_units.png`, `-start_units2.png`, `-clear1.png`
(3840x2160, kept in `target/oracle-recordings`). The port's frames came
from `m2 --shot ... --map single_01 --ticks 300 --close-boxes` at the same
size. The real camera logged pitch 0.6000 there (0.7600 in the first
round's start), the same yaw, fov, distance and target x/y.

* **Unit shadows** [R]: the real tax collector throws a soft shadow on the
  ground. The port drew none: only static draws went into the shadow map.
  Fixed: dynamic draws with the caster flag cast (render/shadows.md "Port
  notes"); heroes, rats and peasants now shadow the ground in the port's
  frames.
* **Door sounds** [R]: 40 of the 42 `misc/door_open` / `misc/door_close`
  sounds of the sound recording (`m2oracle-59236-sound.jsonl`) sit on a
  door bone the port now computes (x and y to 1 mm; z 4-5 cm high, the
  same offset as the castle's door_p in the first round); see audio.md
  "Doors".
* **Brightness under the advisor's box** [R]: the real ground averages
  (68, 65, 30) in the lower right quarter, the port's (136, 132, 59). The
  advisor's message box stayed open in all three real grabs (`dikey 0x1c`
  did not close it in this run), and the real game dims the scene under
  its windows (first round), so this is not yet a colour difference;
  regrab with the box closed.
* The mage guild's roof is player blue in the real game and grey in the
  port (first round's open item, unchanged).

Counts this round: 2 scenes; 1 difference fixed (unit shadows); 1 sound
check matched (40 of 42 door positions); 1 comparison left open
(brightness, box not closed).

## Round 3: brightness, damage, construction, effects

A third hidden copy (pid 56528; `start.ps1 -Multi`, `background.js`,
`statewatch.js`, `startmission.js`, then `unpause.js`, `grab.js`,
`exec.js`) ran single_01. The loading screen waits for its Start: send
`event 0x6ad1a4` (a `click` on the button does not reach it); the advisor's
box stayed open through four `dikey 0x1c` again. Grabs
`m2oracle-56528-r3c_*.png` (3840x2160) in `target/oracle-recordings`:
start, two warriors spawned and raised to level 11-12 (`exp`), the castle at
40 % (`castlehp 0.4`), eight rats, and the player's AI (`m2KingdomAI 1`)
building. Camera: pitch 0.6000, yaw 0.3109, fov 1.1345, distance 43.6,
target (13.0827, 32.0303, 4.1700) [R]. The port's frames:
`m2 --shot ... --map single_01 --close-boxes --size 3840x2160 --camera
13.0827,32.0303,4.17,0.3109,0.6,43.6` (`--fxdemo` for the castle at 40 %).

* **Colours** [R]: the real scene under the open box averages (68.1, 63.4,
  50.5) in the lower left and (65.9, 63.3, 31.0) at the right; the port's
  same regions (136.7, 126.4, 100.6) and (132.6, 127.2, 63.0): the real is
  0.50 of the port in every channel, within 1 %. So the real game dims the
  scene to half under a message box, and the port's lit colours (ground,
  grass, buildings) match the real ones. Round 2's open brightness item is
  closed by this.
* **Damaged castle** [R]: at 40 % the real castle drops its static model for
  single pieces and loses the top of its big tower, the roof behind it and
  the right tower's roof. The port drew the intact castle (map buildings
  stayed static). Fixed: below full health a map building's static pieces
  go and its single pieces show without the broken ones
  (render/game-fx.md, "Damaged map buildings"); the tower top now breaks
  the same way. Still different: the port breaks fewer pieces at 40 % (the
  right roof and the right tower's top stay).
* **Fires on the damaged castle** [R]: a fire on the left roof and smoke
  over the tower in both.
* **Construction** [R]: scaffolds in both are grey poles with brown plank
  floors; the real AI's buildings and the port's `--build guild_warrior`
  are different buildings, so only the materials were compared.
* **Shadows** [R]: buildings, barrels and the cart throw soft shadows to the
  lower right in both. The strength was not measured (the box's dimming
  hides it).
* **Level-up glow**: the warriors levelled far from the camera (they were
  spawned at the map's spawn point), so the glow was too small to compare.
  The port now draws `hero_levelup`'s fx meshes (`star`, `heal_base`) with
  their luminosity glow and its light.
* Not compared this round: a corpse fading (the rats fought out of view),
  lava UV scroll (no lava in single_01; pp01 and campaign 44_demon_king have
  `lava_01` patches) and the mage guild's roof colour (still grey in the
  port, blue in the real game).

Counts this round: 6 scenes grabbed (start, heroes, level-up, castle at
40 %, fight, AI building), 5 compared; 1 difference fixed (damaged castle
pieces), 4 matched (colours to 1 %, fires, scaffold materials, shadow
direction), 2 remain (fewer broken pieces, mage guild roof); level-up,
corpse fade and lava not compared.

## Round 4: castle pieces, nation colours, level-up, lava

Two more hidden copies: pid 43476 on single_01 and pid 28268 on pp01
(`m2oracle-28268-location.txt` = `pp01:pp01`). Grabs
`m2oracle-43476-r4*` and `m2oracle-28268-r4_lava*` in
`target/oracle-recordings`, with `m2oracle-43476-pieces.log` and
`-natcolor.log`. New tools: `record_pieces.js` (every damage call of a
building, 0x5485c0, and every piece it breaks, 0x53fdb0), and in `exec.js`
`camto NAME [i [dx dy]]` (m2MoveCamera, event 0x6ad0ee, to a living unit,
shifted to keep it clear of the advisor's box) and `unithp NAME FRAC`.
`m2ProhibitFogOfWar 1` did not lift the fog of war.

* **Castle at 40 %** [R]: the real castle broke 14 pieces: objects 39, 94,
  40, 41, 95, 87, 91, 90, 88, 92, 38, 31, 33 and 89, top first
  (`pieces.log`; the hit point was 0, so the owner's position + 1000 up).
  The port's `pieces::fall` breaks the same 14. Round 3's "fewer broken
  pieces" came from the port's frame: at 300 ticks its peasants had
  repaired the castle above 65 %, where fewer pieces are broken. A port
  frame at 20 ticks (still about 40 %) shows the right roof's tiles and the
  right tower's roof gone, as in the real frame. No change needed.
* **"Mage guild" roof** [R]: the building in round 3's frames is the
  player's warrior guild (13.9, 50.8), not the mage guild (−85.2, 142.3, far
  out of view). Its `*nati_*` pieces use a `simple` material, and the port
  multiplied the nation colour (TFACTOR) only in `bump` materials. Measured
  on the tiles: real ×2 (the box's dimming) ÷ port untinted = (0.42, 0.66,
  0.97), the player's 0xff6cabff. Fixed (TFACTOR flag on every nati draw);
  now within 3 % in each channel. Checked on the way, live: the mage
  guild's colour extender (index 0xa0e8c8) points at mage_side's kingdom,
  whose +0xf4 colour is 0xffdd9bff at run time, as the port has it.
* **Level-up** [R]: three warriors walked from the spawn point, `camto`
  followed them and `exp` raised them. The real frames show a yellow star
  rising and turning over the hero and a soft glow ring around the hero's
  feet. The port drew the star white: fx meshes ignored the particle
  colour. Fixed (pf 0x1000e1d0 writes the colour into the skeleton's +0x98,
  the field 0x65c7f0 uses for nation colours; drawn as TFACTOR). Now the
  star is yellow: (223, 184, 20) over bare ground in the port, (214, 214, 0)
  over grass in the real frame (×2), where the star blends with the green.
  Size and height over the hero agree by eye; the game time between grabs
  is not known (grabs stall the game), so timing was not compared.
* **Corpse fade**: not compared. A falling warrior shows 15 frames after
  `unithp 0` and is gone 50 frames later, but the game time those frames
  stand for is not known.
* **Lava on pp01**: both lava patches (`lava_01` 54.6, 168.8; `lava_02`
  173.2, −101.6) lie under unexplored fog of war at the start. The real
  frames are black there, and the terrain's outline matches the port's.
  The port drew glowing red rocks through the black fog near both spots:
  the fx meshes (`demon_lava_small`) of the map's volcano explosion fx.
  Its fx meshes had neither the fog of war nor the boundary haze that its
  sprites have. Fixed (both flags on fx mesh draws); the port's frames are
  now black there too. The lava's UV scroll itself could not be seen.

Counts this round: 22 frames grabbed (castle, level-up, deaths, lava), 4
scenes compared. 3 differences fixed (nation colour on simple materials,
fx mesh colour, fx meshes through the fog of war); 1 matched without
change (14 broken castle pieces); 2 not comparable (corpse timing, lava
under fog).

## Round 5: missiles, corpses, lava, refraction

Recorded on single_01 and pp01 (hidden copies, before the one-instance
rule) with the game clock read in the grab hook (`game N ms` in grab.log).

* Missiles [R]: 23 flights (hunters, mages, the guard tower) logged per quant
  by record_missiles.js. Velocity 13, ballistic mode in all; they end one
  step short of the target's chest. The port drew a straight line and now
  flies the same arc and stops on its last whole step short of the chest
  (render/game-fx.md "Missiles"); tests `missile_arc_matches_recording`,
  `missile_stops_on_its_last_whole_step`. Not compared as frames.
* Corpses [R]: 6 rats, death clip 1175 to 1182 ms, then the 1.5 s
  putrefaction fade, deleted 1546 to 1548 ms later. Matches the port's model;
  no change.
* Lava [R, rough]: explored with `explore` + `fogrestore` on pp01; 4 frames
  at game ms 475771, 477613, 479432 and 482824. The ribbons scroll without
  `autostart` at about the port's rate (render/materials.md).
* Hero card portrait: not compared; `select` in exec.js failed (the
  selection control at 0x574a50 returned null).
* Refraction layer and the buildings' visual state effects: written from
  REA static reads and the shaders. Port shots on single_01 (one turn,
  three sequential runs): the castle's two door torches burn
  (`fx_torch_fire` on the torch pieces' bones), at the torch holders' tops;
  no real frame shows the castle door side, so not compared. The refraction
  of `cheese_trap_fx` showed no visible change at 1080p, and no missile was
  in flight in the `--fxdemo` frame, so neither was checked on screen.
* Castle repair [R]: RepairBuildingTask's quant 0x51bb70 ran on every
  second game quant (349 of 350 gaps), each adding m2Repair_Speed (45) ×
  delta: about 22.5 health a second per peasant (castle 600 → 1339 in about
  36 s). The port adds every tick, twice as fast (world/ai.rs, gameplay;
  reported, not changed).

Counts this round: 30 frames grabbed (fights, arrows, corpses, lava; the
3 card frames show no card), 23 flights, 6 deaths,
350 repair quants recorded; 1 difference fixed (missile arc), 2 matched
(corpse timing, lava scroll), 1 reported (repair speed), 3 not compared
(hero card, refraction, state effects).

## Round (HUD requests, run 58476)

A hidden copy (pid 58476) ran single_01 for the castle panel and the quest
log title pitch. The advisor's opening box stayed open through 7
`dikey 0x1c` (also after 40 game minutes), so `gui SelectMyCastleAction`
and `gui QuestlogOpenAction` grabs show only the box over the dimmed scene
(`hud-58476-castle*.png`, `hud-58476-questlog*.png` in
target/oracle-recordings, 3840x2160): neither the empty-slot row question
nor the 22/23 px pitch could be read [R: open]. The castle's build list was
still filtered (record_hud.js, `hud-58476.jsonl`): 25 buildings, of which
the micropayment table holds guild_ice_mage (state 0x9b7a, shown) and
guild_death_knight (0xfffe, hidden). Closing the box needs its button's
handler, not a DirectInput key.

## Round E: refraction pair, chimney smoke, hero card

One real-game run on single_01 (sandboxed profile, hidden) and four port
shots, one process at a time.

* Refraction: port pair with the option on and off (`M2NATIVE_PROFILE`
  sandbox profiles), `lunord_temple_aura` + `fireball_explosion` at the
  castle: with it on, the scene inside the aura's quad is bent (edges of
  the castle and ground shift, up to 183 levels in one channel; the
  towers in front of the quad stay sharp, as the layer tests the scene
  depth). No real-game pair: no refraction effect is on screen at
  single_01's start.
* Chimney smoke [R]: record_vis.js saw units enter buildings from 3.5 s
  game time (0x535270 via 0x56c434, counts 1 to 4) and leave later
  (0x5352d0 via 0x56bbad); the count never went back to 0 in 76 s, so the
  houses stay PEOPLE_INSIDE and smoke, as the real start frames show. The
  port's start shot after 60 s shows the same smoke on its houses. The
  houses stand elsewhere in the two (peasant houses are placed at run
  time), so this is a feature match, not a frame match.
* Castle door torches and the hero card: not compared. The mission's first
  message box stayed open in the real game (neither `dikey 0x1c` nor
  closebox.js closed it) and covers the castle door; calling the
  selection (0x6287a0) from a script faulted (access violation at 0x96d4)
  although the current control was the GameEntitySelectionControl.
  The port's card (`--fxdemo --select hero_hunter --card`) draws; it shows
  "Level 8" on the card and "Level 1" in the unit panel at once (the demo
  sets the level directly; reported, not changed).

Counts: 7 real frames, 4 port shots; 1 matched (chimney smoke), 1 checked
in the port only (refraction), 2 not compared (door torches, hero card).

Second run (single_01, exec.js `okbox`, `selcastle`, `select hero_hunter`;
port `--shot --close-boxes --ticks 60` at 3840x2160 from the same start
camera):
* The opening box closes with `okbox` (0x5de200), and `select` no longer
  faults now that it runs on the control's +0x108 sub-object.
* Castle door torches [R]: one small flame on each side of the castle door
  in both, same place and size (crop of the door at 3840x2160).
* Hero card and castle panel: not compared. The select calls ran (the
  current control stayed the GameEntitySelectionControl) but neither the
  hero card nor the castle's build panel opened in the real game, so
  0x6287a0 alone does not open them.
* Seen in passing: the real start has a peasant house east of the castle
  where the port has a large tree, and guards walking by the towers (the
  real frame is 48 s in, the port's 3 s).

Counts: 5 real frames, 2 port shots; 1 matched (door torches), 2 not
compared (hero card, castle panel).

## Round 8: menu slide, card, felled trees (single_01)

A hidden copy (pid 6248) ran the main menu and single_01. Its shots are in
`target/av2shots/r8` and are not committed.

* **MENU_SINGLE** [O]: `event 0x6ad05e` opens it. Full-frame bursts (about
  550 ms a grab at 4K) show the panel at x 1135..1250, y 280..430 (1280x720)
  missing in one grab and whole in the next, so no frames of the slide were
  caught. record_scroll.js saw no call of 0x7b8e10. `key 27`, a click on
  Back and `event 0x6c5693` all left the state at SelectMission. The Back
  button is evBackToMainMenu 0x6ad02f [R: 0x59d560 registers SelectMission →
  main menu on it, and evBack 0x6c5693 only from SelectMissionDialog].
  grab.js bursts now take a box (about 150 ms a grab), and record_scroll.js
  logs the transition start, 0x7b9500.
* **Card** [O]: `selcastle` and `select hero_hunter` sent 0x6ad0e2 with one
  item, but no card or castle panel showed. The handler's gates are in the
  gaps.md row "Frame captures"; record_card.js logs them next time.
* **Script** [R]: by 183 s the real game showed `#sg01_D2_Hero_text1` (the
  ogres and the Mage). The port's shots showed `#sg01_D1_Hero_text1` (plan
  of attack) at 47, 370 and 520 s. That is not a timing fault. D1 is the
  "Mission start" trigger's box, and the trigger waits on it before it
  spawns `first_ogre`. D2 comes from the `ogre_near_castle` trigger
  (arrival of `first_ogre` in `ogre_appear`, then a 10 s delay). The real
  run pressed OK on D1 (`okbox`) at the start; a port shot never closes
  boxes unless told to. `--okbox-at S,..` now presses OK at given game
  seconds, as exec.js `okbox` does. The real start camera is the one from
  round 3: `--camera 13.0827,32.0303,4.17,0.3109,0.6,43.6`, at
  `--size 3840x2160`, so the HUD has the same pixel size.
* **Felled trees** [O]: no house came up over a tree in this run. A new
  house rose northwest of the castle between 183 and 370 s on open ground.
  The big tree east of the castle still stood at 520 s.

## Round 9: menu, keys, options, card gate (single_01)

A hidden copy (pid 25504) ran this round. Its recordings were moved to
`target/oracle-recordings/av2-25504`; none are committed.

* **MENU_SINGLE** [O]: `event 0x6ad02f` (evBackToMainMenu) closes it, and
  the state went back to MainMenu. Cropped bursts at about 4 grabs a
  second showed no slide either way: the panel is in place in the first
  frame after the menu scene loads. On close, the main menu's panel
  replaces it from one frame to the next. Neither 0x7b9500 (transition
  start) nor 0x7b8e10 ran. This panel shows and hides without a SCROLL
  transition.
* **Start camera** [R]: the real game reads pitch 0.7600, yaw 0.3109, fov
  1.1345, distance 43.6, target (13.0827, 32.0303, 6.2352), eye (22.7514,
  62.1178, 36.2722). The port's own start camera is the same: target z
  6.2659, eye z 36.3028. Round 3's pitch 0.6 was a moved camera, not the
  start one. Shots at 183 s from both frame the same view.
* **Camera keys** [O]: W, Right, and W with Left held for 40 frames as
  ui.dll key events (`dikeydown`/`dikeyup`) did not move the camera, and
  `cam` was unchanged. The game's scrolling does not read those events,
  so the ramp still needs another input path. B and L sent the same way
  changed nothing on screen either.
* **Options** [O]: `event 0x6ad028` in a level opens GameStateOptions on
  the Video tab. LIST_Resolution shows 5 rows. Unselected rows have dark,
  rounded row backgrounds; the selected row (1024x768 (4:3)) has a blue
  glow bar. The scroll bar is at the right, with up and down buttons and a
  thumb. `event 0x6c5693` put the state back to GameStateLevel, but the
  options window stayed on screen over a dark scene. Only the real close
  path closes it.
* **Card gate** [O]: 0x625060 does receive 0x6ad0e2 (event id at +0 of the
  eEvent). Its gate at 0x62522e, vfunc +0x34 = 0x61f9e0 (`mgr+0x44 ==
  this` on the StackWindow at *(DAT_00b43ce8+0x1c)), returned 0, so none of
  the later gates ran. The stack's current window was still OptionsWindow
  (see above). The interface only acts on the event while MainGameWindow
  ("GAME_WINDOW") is the current window. Calling 0x7897b0 with that name
  faulted, so the current window is not set from a script yet.
* **Script** [O]: with `--okbox-at 47` the port's single_01 closed D1 at
  47 s. By 183 s it showed no D2 box and no ogre at the north-east tower,
  where the real game had both (first_ogre's arrival in `ogre_appear`).
  That is a gameplay difference, for the gameplay side.

## Round 10: card opened, camera keys, options close

A hidden copy (pid 49916) ran this round. Its recordings were moved to
`target/oracle-recordings/av2-49916`; none are committed.

* **Top window** [O]: GAME_MSG before `okbox`, GAME_WINDOW after it, after
  `select` and after the options window closed. A later script box puts
  GAME_MSG back on top.
* **Card gate** [O]: with GAME_WINDOW on top, 0x5747b0 still dropped
  0x6ad0e2 because GameWorkspace (DAT_00acfc34) +0xd1 was 1. That flag is
  written only by 0x63aa00 (vfunc +0xc4): either its argument, or 0x63b1c0
  (`0x7cfe80() && !0x61f7f0()`). It stayed 1 after the boxes closed
  through 0x5de200. With it cleared by hand (exec `wsclear`), the gates
  passed and 0x623b10 ran: castle item {kind 3, type 4, ok 1}, hunter item
  {kind 1, type 2, ok 1}. Both cards then showed. How the real OK click
  clears +0xd1 is still to find.
* **Royal Palace card** [R] (real at 3840x2160 against the port's
  `--select castle --card`; the times differ, so the gold and unit counts
  differ):
  * the real title ribbon is blue; the port's is dark grey;
  * the port draws the portrait, the icons and the frame darker;
  * the real card has a fourth unit slot (a chest with 5) in the second
    row, which the port leaves empty;
  * the layout, the health bar and the gold line match.
* **Hero card** [O]: hunter "Diameth Huntswell - Ranger", "is protecting
  lands", a Level 1 bar, 72/72 health, gold 0, and bow and armour slots.
* **Camera keys** [O]: `holdkey` (0x80 into the camera's keyboard state at
  +0xc) moves the camera. Per camera update (0x4cb950, dt ≈ 5.3–6.9 cs),
  the speed factor at control +0x7c went 0.533, 0.787, 1.0 and then stayed
  at 1.0. At 1.0 the target moved about 2.0 m per update at distance
  43.6. One release step later, the target snapped back inside the map
  bounds (x 124.96). Held for 40 updates, W and Right ran the camera to
  the map edge.
* **Options** [O]: `event 0x6ad02b` closes the window and puts the state
  back to GameStateLevel, with GAME_WINDOW on top again.

### Round 10 follow-up (static)

* **The +0xd1 card gate** [O exe decompile-all]: the OK click does not
  clear it. Only the workspace's own input handlers call 0x63aa00: OnMouse
  0x63ae80, OnScroll 0x63ad50 and the gamepad case of HandleEvent 0x63abc0.
  Each first offers the event to the windows (0x787b20) and then calls
  0x63aa00(taken), so the first mouse event on the world after GAME_MSG is
  popped sets +0xd1 to 0. Frida's `okbox` makes no mouse event, so the flag
  stayed 1. exec `wsinput` makes the same 0x63aa00(0) call.
* **Darker panel** [R]: the port's shot still had a box open (the
  plan-of-attack message after the one closed at 38 s). GAME_MSG's root is
  a full-screen `BG_WHITE` tinted `TRANS50DARK`, so every pixel outside the
  box was at half (none above 127 in the shot). The ratios port/real for
  the portrait, the frame, the icons and the health bar are all 0.50. The
  next port shot must close both boxes.
* **Ribbon** [R]: 0x5d8690 sets `PANEL_banner_color` (the
  `M2_INFOPANEL_STRIPE` strip) to the selection's kingdom colour, written
  `0x%x` (0x63cb50 → 0x63cb00, the format at 0x8ac654, the kingdom's
  +0xf4), or WHITE without a kingdom. The player's 0xff6cabff turns the
  port's undimmed grey (58, 58, 58) into (24, 39, 58), the real blue. The
  port now sets it.
* **Fourth slot** [O]: after the `.citizen_options` rows, 0x5d6520 adds
  rows by `ui_modes.xml` flags (defaults at 0x9afabc: seller 0, the others
  1). For the castle that is the visitors row: `IMG_VISITORS`,
  `name{#uiCardVisitors}`, and the number of units in the Home extender
  (index 0x429310). That is the chest with 5. The port now adds it for any
  building of the player's with a Home. It also shows the citizens
  container for every building, as 0x5d7c30 calls 0x5d6520 for all of
  them. Still missing: the seller's hired-unit rows, the hall of lords'
  `img_tenants` row and a lair's `SpawnedEntitiesInfoList` rows.
* **Camera keys** [R]: the recorded ramp (Right held, yaw 0.3109) is
  matched by the port's `scroll_keys`. Each update moves by the old speed
  × dt along the unit right axis, and the speed then grows by 0.04 dt up
  to 1. The "2 m per update" was the y part of a Right move (right =
  (0.952, −0.306)), and x went back to 124.961 before every move. That is
  0x4cbfb0's order: keys (0x4cb950), then eCameraControl::Update clamps.
  The port does the same in `update`. Test
  `key_scroll_matches_the_recorded_ramp` replays five recorded updates to
  within 2 mm.

## Round 11: the card gate without a hand clear; castle panel matched

One hidden copy ran (pid 40508). Its recordings were moved to
`target/oracle-recordings/av2-40508`; none are committed.

* **Card gate** [O]: `okbox` popped GAME_MSG (GAME_WINDOW on top), and
  +0xd1 was still 1. `wsinput`, the workspace's 0x63aa00(0) that an
  untaken mouse event makes, set it to 0. The castle's and a hunter's
  0x6ad0e2 then passed 0x5747b0 and ran 0x623b10, and both cards opened.
  No `wsclear` was used. No second script box came up within 60 s.
* **Royal Palace panel** [R]: the real panel against the port's
  `--select castle --close-boxes --ticks 480` at 3840x2160. Mean colours of
  the portrait, panel background, ribbon (24, 39, 58), frame, first icon and
  health bar agree within 1 per channel. The fourth slot is the visitors
  chest in both. Only the counts differ, because the times differ
  (gold 5050/5000, peasants 8/6, guards 3/3, visitors 2/4).

### Round 11 follow-up (static): the other `LIST_sitizens` rows

0x5d6520 then adds these rows [O exe decompile-all]. `ui_modes.xml` (reader
0x40d4a0) in the installed edition marks the expansion's guilds, its hall of
lords and the father frost temple as sellers. It turns visitors off for the
mill, statue, lich tower, trade post and obelisks. The file is merged
(XMLFileMerger generic merge 0x730330): resource_patch.pak's 68 rows (the
castle without merchandise among them), then the DLC paks' and the
expansion's; the port read only the last copy until `UiModes::load` took
`Vfs::read_merged` [O].
* a seller lists the units its shop sells: `IMG_<raw>` (0x4f9b00),
  `name{#<raw>_name}about{#<raw>_desc}` (0x63ca90), the number of its own
  units of that raw, and `/max` from the commodity's type-6 parameter
  [I: read as Max count];
* a hall of lords (0x5724c0) lists up to three lords, then `img_tenants`,
  `name{#uiCardTenants}` and `n/3`;
* only when there is no row yet, a spawner lists its local executors
  (0x68a0c0): `name{%s} about{%s}` and `%d/%d`. single_01's lairs have none,
  so they show nothing.
None of these rows has been compared with the real game yet.

## Round 12: seller guilds, hall, lair and the hero card (08_exp_03)

One hidden copy ran (pid 18328, Monster Kingdom, launcher index 3 through
`<tmp>/m2oracle-<pid>-game.txt`, a background.js that reads it, mission
`campaign_exp_03/08_exp_03:08_exp03`). An earlier start (pid 11704) took the
base game and stayed in GameStateSelectMission, so it was stopped. The
recordings are in `target/oracle-recordings/av2-18328` and `av2-11704`.
None of them are committed. The port shots used `--expansion 3 --map
campaign_exp_03/08_exp_03 --close-boxes --ticks 480 --size 3840x2160`
with `--select DEF@X,Y`. The real ones used exec.js `selbld` at the same
map points. Object ids came out the same in both (castle 1105, lich guild
1472, imp lair 1892).

* **Citizens rows** [R]: the rows match in icons, order and texts:
  * Ratman Guild: `0/3`, `0/2`, then the visitors chest `0`.
  * Liches Guild: `0/3`, then `0`.
  * Hall of Chieftains (mks_hall_of_lords, built by `buildat` / `--build`
    at 39.08, 8.92 and finished): `img_tenants` `0/3`, then `0`.
  * Portal to Hell (logovo_imp): one imp row. It read `3/3` in the game
    once its imps were out; the port at 24 s read `0/3`.
* **Panel differences** [R]: the game shows no status line and no Level
  bar on these guilds, the hall and the lair; the port draws both. The
  lair's panel has no info button and no gold box in the game.
* **Hero card** [R]: port `--map single_01 --spawn hero_hunter --select
  hero_hunter`, compared with the real hunter of round 11. These match:
  the frame, portrait, health bar, Level 1 bar, gold box and slot grid.
  These differ:
  * the game titles the card with the hero's name and class; the port
    shows only "Ranger";
  * the status reads "is looking for adventure" with a spyglass icon in
    the game, and "In a building" with a dark icon in the port;
  * the game's ribbon is red;
  * the port has an info button;
  * the port lacks the hunter's starting bow, armour and 2 potions.
* **exec.js** [O]: `Infinity` reads as NaN in the scripts' runtime, so the
  first `selbld` never chose a building. It now starts from 1e30.

### Round 12 follow-up (static): panel and hero card fixes

All read with REA (procedure_assembly 0x5d7c30, 0x5d3f30, 0x63cb50;
decompile-all 0x5d8690, 0x5d35c0, 0x63e220, 0x5d7350, 0x572160, 0x557550).
None of it has been re-shot yet.

* 0x5d8690 sends a building to 0x5d7c30 and a unit to 0x5d78b0, which
  calls 0x5d3f30.
* **Buildings:**
  * `select_obj_lvl_panel_visible` and `select_obj_lvl_visible` are always
    false, as is `panel_marker_task_vis`.
  * The task text is a static empty string (0xa1274c).
  * `BUT_hero_info_vis` = the selection item is own (its first field 3)
    and the entity has the `building` class (0x572160 → 0x571fe0, tag
    0xacb730).
  * `select_obj_gold_panel_visible` = ui_modes `b_cash` and a cash machine
    (Building +0x7c) and no war with the player (0x557550 relation code 1).
  * The Portal to Hell has the `building` class and a cash machine, but it
    belongs to the monsters, so it shows neither.
* **Units:**
  * The name is the Name extender's string (index 0x46ea80, +0x98), else
    the localized raw name. A hero (tag 0xacb734 "hero") gets " - " and
    the localized raw name appended.
  * The level panel, bar and caption show only for a hero.
  * `BUT_hero_info_vis` = hero or taxer (0xacb754) and relation code 3
    (own).
  * `panel_marker_task_vis` = hero, monster (0xacb73c) or citizen
    (0xacb738).
  * `panel_marker_task` = the task's icon, or `img_state_homeless` for a
    homeless hero.
  * The task text comes from 0x63e220: the task's display name, or
    `#ai_Death_name`.
  * 0x5d7350 fills `LIST_items`, `LIST_bottles` and `LIST_artefacts`; each
    `inventory_*_container` is visible only when its list has rows.
* **The ribbon:** 0x63cb50 writes the colour of the kingdom from 0x40fdf0
  (the unit's nationality). By the code above, the round 11 hunter's red
  ribbon and missing info button both mean it was not the player's own
  unit [I]. A hero hired from a guild would show the player's colour and
  the info button.

### Round 13: port re-shots after the panel fixes

The port shots were taken the same way as in round 12. They are in
`target/av2shots/r13` and are not committed.

* **Buildings** [R]: Liches Guild, Ratman Guild, Portal to Hell and Hall of
  Chieftains now match the game's panels.
  * No status line and no Level bar.
  * The lair has no info button and no gold box.
  * The citizens rows are as before. The imps still read 0/3 against the
    game's 3/3 because of timing.
* **Hunter card** [R], against the round 11 real card. These now match:
  * the "<name> - Ranger" title;
  * the bow (`img_bow0`) and leather (`img_leather0`) icons, taken from
    unit_decour `gui_name`, in the item column;
  * the Level bar, the gold box and the layout.

  These still differ:
  * the game's hunter has 2 health potions in the bottle column. The def's
    m2inventory lists only the bow and the armour, so the potions come from
    somewhere else (not found).
  * health: the game shows 51/51, the port 61/61.
  * the status: the game shows "is looking for adventure" with the
    spyglass. The port's spawned hunter has no home, so it shows
    `img_state_homeless` (which 0x5d3f30 lays over the task icon) and "is
    going home".
  * the ribbon and the info button: by 0x5d8690 / 0x5d3f30 these mean the
    real hunter was foreign [I].

  Settled by run av2-42708 [R] (single_01, two hunters spawned with
  `m2SpawnCrowd "hero_hunter" "player" 2`): the game's console-spawned
  hunters hold only the bow and the armour, have no home, and have 46.8 and
  43.2 health (stamina rolls), as the port's do. The round 11 hunter was
  another kingdom's unit, which explains the potions, the home, the ribbon
  and the button.
