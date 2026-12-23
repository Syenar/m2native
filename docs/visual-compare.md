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
  the real game [R].
* Quest list rows: real two-line titles use 22 px lines, the port 17 [R].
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
  TRANS50DARK) [R].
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
