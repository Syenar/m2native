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
  camera trapezoid [R]. Still different: the real unit dots are orange,
  the port's in the nation colour; the camera edges' colour is a guess.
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
* Options: real game greys the V-sync box and draws a dark track behind the
  sliders; while the options state is up the real game shows a grey
  backdrop instead of the scene [R].
* In-game menu: the real game highlights the first button (keyboard focus)
  [R].
* Fires: the real castle at 20-30 % burns with more and larger flames and
  thicker smoke than the port at 40 % [R]; not compared at equal health.
* Unit cards and arrows in flight: selecting a hero through the selection
  control from Frida faulted, so no hero card and no missile frames were
  grabbed.
* The real scene is dimmed under the quest log and the menus; the port's is
  not [R].

## Tools

* `m2 --shot ... --camera X,Y,Z,YAW,PITCH,DIST` sets the camera after the
  start position and prints the camera, castle and door.
* `m2tool ui tree` with `M2_UI_ALL_PROPS=1` prints every property.
