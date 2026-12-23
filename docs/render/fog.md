# Fog of war

How the original hides unexplored ground, and what `crates/m2-render/src/fog.rs` rebuilds.
Addresses are Majesty2.exe unless marked `render:` or `scene:`. "Traced" means read in the
binaries, "seen" means observed in shipped data or shaders, "inferred" means reasoned but
not confirmed.

REA evidence names used below (REA decompile-all output, manifest evidence ids):

| short name | module | manifest evidence id |
|---|---|---|
| exe-decomp | Majesty2.exe | ev_9aafb6b411f7bd09c1e4f4b31e51c855a5c83c6e4214b91b5f92cf9f66ac2f97 |
| scene-decomp | scene.dll | ev_8570f4d5734f65091e4a56311f34f23fad6d754f0884abd8d885754bd2ef4196 |
| render-decomp | render.dll | ev_a9ab26d825ee914ec81e7aa6fe8d9efafaa2196c1e3aa9be0c96b2954f2e9b69 |

## Two kinds of map (traced)

* **Render map** (`render: xRender::xFog::eLayerFogmap`): 256x256 (0x4d44bd, in
  0x4d41f0, starts the block that forces `map_size` 0x100), A8R8G8B8 [unconfirmed] targets
  `instant`, `overall` and a temp; the scene reads alpha. It spans the haze box of
  `map/<m>/map`, `{"clippers" {"[auto]" {haze minx miny maxx maxy}}}` (ClipperCommon
  +0x30..+0x3c), read once by the `scene: eFog` constructor (0x100d0b00, the WorldBound call
  at 0x100d0b52); row 0 is min y [unconfirmed]. It is never saved (FogOfWar's StoreTo
  0x59ba30 writes only the on flag +0x20, LoadFrom 0x59c050 reads it). A system-memory copy
  exists (`render:` 0x1003f120 copies the shown map into it every `n`th frame), but
  `interface/cs/initialize.con` turns it off and game logic does not read it.
* **Explored map** per kingdom (`M2Fogmap` at kingdom +0x104): 512x512 bytes at +8 indexed
  `ix * 512 + iy` (x-major), 16x16 block counters at +0x40008 (`bx * 16 + by`, set cells;
  0x400 = full), bounds = the haze box at +0x40428..+0x40434, init flag +0x40420. Cells
  never clear. Saves keep them (`kingdoms.fogmap.tga`); after a load the render map is
  rebuilt from them (0x59bec0 → 0x4d12a0: pixel (ix, iy) is 0xffffffff for a set cell,
  D3DX box filter (5) 512 → half the system-memory map (128) → the system-memory map (256),
  then `ForceRestoreFogmapFromSystemMemory`).

REA evidence: exe-decomp 0x4d2090.c (M2Fogmap ctor: bounds from ClipperCommon +0x30..+0x3c
into +0x40428..+0x40434, init flag +0x40420), 0x4d14a0.c, 0x59bda0.c (+0x104 map in the
kingdom: bytes at kingdom +0x10c, flag at +0x40524), 0x4d12a0.c, 0x59bec0.c, 0x59ba30.c,
0x59c050.c, 0x4d41f0.c (map_size 0x100); scene-decomp 0x100d0b00.c; MCP
inspect_native_instruction ev_0ff4b3d03fb74de4c2b3c895120dfe982eb3cfdf383581f1aba05614d081ee6a
(0x4d44bd reads map_size); search_strings
ev_a9a67634a2729933bda9a5042d60221c864f972d03d72fc76c28f00bdefb02ba (`kingdoms.fogmap.tga`).

## Render map, every frame (traced `render:` 0x1003f120, seen `shader/fogmap.hlsl`)

1. Clear `instant`, draw every disc solid white (below) [unconfirmed: not in 0x1003f120,
   which runs after the layer's draws].
2. Blur `instant` → temp, then temp → `instant` (`render:` BlurLinear 0x1004d300, linear
   clamp sampling, one pixel shader per direction; horizontal first [unconfirmed])
   (`shader/postprocess/gauss_blur.hlsl`): 7 taps weighted `sampleWeight * 0.42427` =
   0.0963, 0.1167, 0.1756, 0.2227, 0.1756, 0.1167, 0.0963 (sum 1.0000044). The shader
   steps `(offset + 1) * halfPixel`; with D3D9's texcoord `i / 256` at pixel i every tap
   lands on a texel centre, so the kernel is plain whole-texel offsets -3..3, clamped.
3. If the layer's clear flag is set, clear `overall`.
4. `merged = max(instant, overall * r_fogHalfBrightness)` (`MergeForScenePS`, into temp).
5. `overall = max(overall, instant)` (`AddToOverallPS` with BLENDOP_MAX on PC).

The scene samples `merged` (the temp; `instant` when the map is not accumulative); every
pass stores 8 bits. initialize.con sets `r_useAccumulativeFogmap 1` and
`r_fogHalfBrightness 1` (default 0.5): explored looks seen. Steps 3 to 5 run only when
the map is accumulative; the merge and add passes sample point, clamp; the add pass blends
ONE, ONE, BLENDOP_MAX.

REA evidence: render-decomp 0x1003f120.c (targets by their debug dump names
`fogmap_instant`, `fogmap_overall`, `fogmap_sysmem`; merge constant c0 =
r_fogHalfBrightness), 0x1004d300.c (BlurLinear), 0x1003e940.c (RenderBegin picks the map
the scene samples). The blur weights are shader data.

## Discs (traced `scene:` 0x100d20b0)

`eAreaCircle::CreateMesh` (`scene:` 0x100d04d0) calls `CreateSectorMesh(r, 6.2831855,
1.0)` (0x100d2450), so the angle A is the f32 2pi; 0x100d1f00 returns A/2 unchanged when its
third argument is 1. The sector mesh has rings at r, r-2, ... while above 0, each with
`max(1, trunc(0.5 * A * ring_r))` segments (x87); the angle starts at f32(-A/2) and steps by
f32(A / n), stored in f32, while the unrounded sum is below f32(A/2 + 1e-5); vertices
`(f32(cos a) * r, f32(sin a) * r)` in f32, colour WHITE, plus a centre vertex.
Inner rings lie inside the outer one, so coverage is the outer regular polygon; under 3
segments (r < 0.96) it has no area. Inferred from a simulation of the loop: above r = 84
the f32 angle sum can stop one vertex short. D3D9 samples at whole pixel coordinates, so
texel (i, j) holds the coverage at world `min + (i, j) * size / 256`.

REA evidence: scene-decomp 0x100d20b0.c, 0x100d1f00.c, 0x100d2450.c (CreateSectorMesh),
0x100d04d0.c (the 6.2831855 and 1.0 arguments); CLI `instructions scene.dll 0x100d20b0`
ev_99c9fcd3762795b6dd88ad422bb92ee7484f4ed18d51797fcd15050573758b48 (x87 order of the
segment count, step, start and end).

## Shading (seen `shader/fogofwar.inc`, `tools.inc`; constants traced)

* VS: `fogmapCoord = (p, 1) * worldToFogmap` (c96..c99), i.e. `uv = (p.xy - min) / size`.
  Sampler s10: linear, clamp, no mips.
* PS (`FOGMAP_APPLY`, before haze): `fogK = fogmap.a`, `lumK = 1 - min(fogK + fogAmount,
  1)`, `rgb = lerp(rgb, luminance(rgb), lumK) * lerp(fogBrightness, 1, fogK)`, luminance
  weights (0.2125, 0.7154, 0.0721). `fogParams` c12 = (r_fogAmount, r_fogBrightness).
* r_fogAmount 0.7 is the cvar default (`render:` 0x100a4c80); no shipped .con sets it.
  r_fogBrightness defaults to 0.8 (`render:` 0x100a4cb0); initialize.con sets 0, so
  unexplored ground is black, and desaturation is left only where fogK < 0.3.
* Half texel: content made at `min + i * size / 256` is read at texel centres, so the game
  shows the map shifted half a texel (0.5 to 0.85 world units) toward +x and +y. fog.rs
  stores the D3D9 content, so the plain uv reproduces it; no shader offset.
* Users (traced): terrain (`xBigMesh` pool items), decals, grass and particles always;
  entities only when UsingFog (below); the sky (`eSky`) never. [unconfirmed in this audit]

REA evidence: render-decomp 0x1003e940.c (RenderBegin: s10 min/mag linear, no mip, clamp
U/V; VS c96..c99 = the transposed world-to-fogmap matrix; PS c12 = (0x100a4c80,
0x100a4cb0, 0, 0)); CLI xrefs ev_f7b283354644ba511b075740eef08d24af0eea6f69013ec10777e65f7be2ca13
and ev_bf1c239c5177c3b8f036dce79ed029fb45e6b361237d2ec7f0333aefb985c96d (the cvar
initialisers at 0x10060ea0, 0x10060ed0); read-bytes
ev_160710483ad1c2e4fdce6a4b85dfb240e59a61643aa99d126aa2f434d9e2f619 (they load floats from
0x10066e70, 0x10066e80) and ev_f376373f63e45de1345ee316c465bda1764ad38a0908aab3295bfdaf13644277
(0.7 `r_fogAmount`, 0.8 `r_fogBrightness`). The shader formulas are shader-file data.

## Explore (0x4d14a0) and Fogged (0x59bda0) (traced)

`cell(v) = trunc((v - min) / (max - min) * 512)` on the x87 stack (53-bit precision);
`_ftol` (0x7f3840) truncates, NaN or out of range gives 0x80000000.

* Explore(p, r): `c = cell(p)`, `x0 = cell(px - r)`, `x1 = cell(px + r)` (y alike), cell
  size `sx = 2r / (x1 - x0)`. Over blocks touching the range that are not full, every unset
  cell with `x0 <= ix < x1`, `y0 <= iy < y1` and `trunc((ix - cx) * sx)^2 + trunc((iy - cy)
  * sy)^2 <= r^2` is set and counted. Distances truncate to whole world units, so small
  discs come out generous; the end cell is never set.
* Fogged(p), for the current kingdom: false when FogOfWar or eFog is off, there is no
  kingdom or the map is not initialised; otherwise true when a cell index is outside 0..511
  (unsigned compare) or the byte is 0.

REA evidence: exe-decomp 0x4d14a0.c (blocks of 32 cells, x range clamped to blocks
0..16, counters at +0x40008 + (bx * 16 + by) * 4 below 0x400, bytes at +8 + ix * 0x200 +
iy, test `tx^2 + ty^2 <= r^2`, end cells exclusive), 0x59bda0.c, 0x7f3840.c (`_ftol`).

## FogVisor (traced)

* Constructor 0x59ad40: radius 15 (global at 0x9bc400; 0x59ad20 can set it), multi 1,
  enabled, radius not explicit. Loader 0x59afe0 compares token strings (case-sensitive):
  `{radius X}` (also marks it explicit), `{disabled}`, `{multi X}`; absent keys keep their
  values. Repeated `{"FogVisor"}` nodes merge: ExtenderCreate (`scene:` 0x10003e60) returns
  the entity's existing extender and ExtenderLoad (`scene:` 0x100099e0) loads into it; a
  `.mi` entity's inline `{"fogvisor" ...}` loads after the def.
* No explicit radius: if the owner has a zone named `build_area`, radius = `2 *
  sqrt(a^2 + b^2)` of the shape's floats at +0x14, +0x18 (0x59b310). Seen: build areas are
  all `obb2`, in the model's `.mdl` `{"zones"}` (88 models) or inline in `.mi` entities;
  extent times the def's `{xform scale}` gives exactly the radii the editor saved in
  missions: guild_warrior `2 * sqrt(10.5^2 + 12.5^2) * 0.6` = 19.5898, rogue 13.6821, elf
  19.4207, dwarf 16.0711, beastmaster 18.6255, marksman 18.6762. Inferred: the zone is
  world-sized, so an instance scale multiplies as well.
* Kingdom: the owner's EntityNationality fatherland (0x59b1bd takes the extender through
  0x40fcf0, which 0x4b3620 names in its error text at 0x4b37c0), resolved to a kingdom by
  its descriptor tag (0x654b60 compares kingdom +0xfc), stored at visor +0x24.
* Both use `R = multi * radius`. Disc (0x59b190): drawn when relation(visor, player) is
  Same or Ally; it does not test `enabled`. Explore (0x59b090): when enabled (0x59b096) and
  fog is on, explores every kingdom k with relation(visor, k) Same or Ally.
* Exploring happens on the first quant (NC_Quant, then unsubscribed in 0x59b310), on moves
  (0x59b630) and on events (0x59b570): 0x32fe, 0x6ad194 (sent by FogOfWar's OnEnabled
  0x59bb40 when fog turns on) and 0x6ad1e7 when the diplomacy change involves the owner's
  kingdom. Each runs 0x59b310: it always ends in Explore (0x59b090); before that it
  recomputes the radius and redoes the disc (0x59b190) unless the visor's kingdom (+0x24)
  is set and passes a descriptor test (meaning [unconfirmed]). Openers (spells, explore flags) add a disc for about two quants
  (0x3308, eQuantControl::NextQuant) [unconfirmed]. Inferred: `instant` is cleared every
  frame, so the layer keeps each visor's disc and draws it every frame at the visor's
  position.

REA evidence: exe-decomp 0x59ad20.c, 0x59ad40.c (radius +0x28, multi +0x30 = 1.0, +0x2c = 1,
explicit +0x2d = 0, enabled +0x2e = 1), 0x59afe0.c, 0x59b310.c (zone shape floats +0x14,
+0x18, `2 * sqrt`, only when not explicit), 0x59b190.c, 0x59b090.c, 0x59b570.c,
0x59bb40.c, 0x4b3620.c, 0x40fcf0.c, 0x654b60.c; scene-decomp 0x10003e60.c, 0x100099e0.c;
MCP read_bytes ev_54292630c9a0802206b4ac2599143025f2904926f85d027e48fb03c79c6d602a
(0x9bc400 = 15.0).

## Diplomacy (traced 0x557b20, 0x557310; seen)

`{"diplomacy" {kingdom {kingdomdescriptor "NAME"} {humanplayer 0|1}} ... {relations
{diplomacyrelation V} ...}}`, V = 0 neutral, 1 enemy, 2 ally, 3 same (names 0x898ae0). The
relations are the lower triangle row by row, (1,0), (2,0), (2,1), (3,0), ...; lookup takes
the larger index as row, the diagonal is Same. The player is the kingdom with
`{humanplayer 1}`: one in single-player missions, several on multiplayer maps (mp_01:
player, red_player), so fog.rs takes the player as a parameter. Ally appears only in
mp_03 (once) and mp_04 (twice).

REA evidence: exe-decomp 0x557b20.c (`kingdoms`, `kingdomscount`, `kingdom`, `relations`:
row r reads r entries), 0x557310.c (larger index is the row; the diagonal returns the
fixed relation at 0x9b9a50); MCP read_bytes
ev_3af50499e5beb7e1742d0f5d3ff3fc1c2f72b2403628ee531916b3c9d677ebb4 (0x9b9a50 holds 3, Same),
ev_7afff26c042b562b63a7ad19b220542211540d5fdb288da2ff42d12aae655280 (0x898ae0: name
pointers with values 0..3) and ev_5fb3ba8f7590731e13326fc9aecba3953c65d9ab84e6414e9b513792530aa2f9
(names Same, Ally, Enemy, Neutral at 0x898ac0..0x898ad8). The shipped mission data is data.

## Entities (traced UsingFog 0x59bba0, VisibleByUser 0x59ba70)

* UsingFog: false for no entity or flag bit 15 of +0xb4; true for always_fog_visible and
  for the land entity (`xScene::xLand::eLand`); false for not_fogable; else Fogged(pos).
  Which flexible-flag bits are always_fog_visible and not_fogable [unconfirmed]: the code
  tests two entity flags (+0x28) by runtime ids.
* VisibleByUser: true when fog is off, always_fog_visible, land, not_fogable, not UsingFog,
  or +0xa8 = 0xffff; otherwise an entity flag that the fade (0x59d000: opacity ± frame delta,
  clamped to 0..1) sets when fully shown and clears when fully hidden.

REA evidence: exe-decomp 0x59bba0.c, 0x59ba70.c, 0x59d000.c.
* Settled: ordinary entities are hidden in fog and drawn without the fog map outside it;
  always_fog_visible (seen in 112 defs: landscape and water, stamps such as build_bg,
  patches, rock cracks, the lava plane) and the land are drawn with it; not_fogable (only
  `entity/items/flags/flag_explore{,_multi}`) is drawn without it.

## Who carries a FogVisor (seen in the shipped defs)

Sight is data, not code: an entity explores only with a `{"FogVisor" ...}` extender,
usually from an `extenders/fog_visor.inc` include. Without `{radius}` the constructor's 15
applies (buildings with a `build_area` zone take it from the zone instead).

* Units: peasants (`peasant_male`, `peasant_female`), guards, taxers, caravans, gnomes,
  `warrior_student`: no radius, so 15. Heroes (`hero_*`): `{radius 17}`. Summons and the
  goblin units and bosses of the expansions carry one too; ordinary monsters (rats, wolves,
  ogres) do not, so they explore for nobody.
* Buildings: castle 50 (and its expansion variants), guilds 30 or 35 or a build area, gnome
  houses and graveyard 20, cheese trap 25; towers and houses set theirs per entity in the
  mission (`{"fogvisor" {radius R}}` inline in the `.mi`).

## Exploring while playing (traced, REA)

* FogVisor's notify handler (0x59b630, REA decompile-all of Majesty2.exe, evidence
  `ev_9aafb6b4...`): on attach (0x7ffffff0) it subscribes to NC_Placement, 0x33, NC_Quant
  and NC_Dda; notify 0x1c runs Explore (0x59b090); 9 (taken to be NC_Quant [unconfirmed])
  runs 0x59b310 once (flag +0x2c), 0x33 runs it every time; 0x7ffffff1 subscribes to
  events 0x32fe and 0x6ad194 and runs it.
* `xEntity::eEntity::OnPlacementChange` (scene.dll 0x10003940, REA `procedure_pseudo_code`,
  evidence `ev_7934b0ba...`) sends notify 0x1c after every placement change (and 0x1f
  when the land type under the entity changes). It sends nothing while the entity has never
  left (0, 0) (bit 23 of +0xb4 marks the first non-zero position). So a visor explores on
  every step its owner takes, every quant it moves.
* Explore (0x59b090, same decompile) also copies the owner's position into the visor's
  render disc (+0x20 node, +0xc..+0x14), so the disc follows the unit.
* Resolution: the explored map is 512 x 512 over the haze box (single_01: -150..150 by
  -199.75..200, so 0.59 by 0.78 m a cell; the bounds at +0x40428 are min x, min y, max x,
  max y, as the recording shows), the render map 256 x 256.
* What stays revealed: explored cells never clear, and with `r_fogHalfBrightness 1` the
  accumulated render map makes explored ground look exactly like ground in sight. There
  is no darker "explored but not in sight" state in the shipped settings (with the cvar
  default 0.5 it would be half bright). Buildings and enemies on explored ground stay
  visible, since VisibleByUser asks the explored map, not the discs.

`tools/oracle/record_fog.js` records calls of 0x4d14a0 (window of cells and block counters
before and after); `crates/m2-render/tests/oracle_fog.rs` replays each call on
`ExploredMap::explore` (`M2_FOG_RECORDING`). On single_01 all 3,000 recorded calls match
bit for bit.

REA evidence: exe-decomp 0x59b630.c, 0x59b090.c (disc node +0x20, position +0xc..+0x14),
0x4d2090.c; scene-decomp 0x10003940.c. The single_01 bounds and the recording are
oracle data.

## In m2native

* `m2-render` `fog.rs`: `ExploredMap` (0x4d14a0, 0x59bda0), `FogDef`/`VisorDef` (def and
  inline FogVisor), `FogOfWar` (render map; `disc` queues a disc without diplomacy).
* `m2` `world/fog.rs`: `WorldFog`, one `ExploredMap` per kingdom of the world, the
  diplomacy relations and each visor's last explored position. `World::quant` ends with
  `update_fog`: every enabled visor whose entity is new or has moved explores for all
  kingdoms sharing vision (Same or Ally). The world also explores once at load (the
  visors' first quant). `World::seen` is VisibleByUser for the local player; the explored
  cell counts are part of the state hash.
* `m2` `game.rs`: each frame queues the discs of the visors the player shares vision with,
  runs `FogOfWar::frame` and uploads the map (`Renderer::set_fog`); when the player's
  explored count changes it hides the map entities in fog (`LoadOptions::fog_dynamic`
  makes `Scene::fog_entities` list their draws; `Renderer::set_hidden`). Units and
  buildings raised in the game, their minimap dots and clicks are hidden the same way.

## Mission start (seen)

* `.mi` `{"fog" 0}` everywhere; 0x452c20 (called by 0x452be0, which the
  GameStateForOfWarInitHelper states call [unconfirmed which]) sets eFog +0x20 and calls
  the virtual OnEnabled; FogOfWar's override (0x59bb40) turns fog off again when
  `m2ProhibitFogOfWar` (0xacc568) is set, else sends event 0x6ad194.
* Visors: entities of `map` + `.mi` with a FogVisor and a fatherland. Owned entities carry
  `{"entitynationality" {fatherland {kingdomdescriptor "player"} ...}}` inline in the
  `.mi`, some also `{"fogvisor" {radius R}}`; `{player 255}` is not the kingdom. single_01:
  castle 50, tower_guard 17 (x2), peasant_house1 20 (x2), guild_warrior 19.5898.
* `{"autofog_zones" {zones {"circle" {position x y} {id ...} {radius r}} ...}}` (single_03)
  open when the player's entities enter; closed at start.

REA evidence: exe-decomp 0x452c20.c, 0x452be0.c, 0x59bb40.c; MCP search_strings
ev_4d5ff5382f13f0f48beda0c176da924f144c88e5d2afe6e1d6095789a62f3752 (`m2ProhibitFogOfWar`
at 0x89eb7c), xrefs ev_1661fb29c5e2373e3f8576b4d4ba6d00cd4779c31e438da859964c19d85ea7c0
(used at 0x86af9a, outside any recovered function). The rest is mission data.

## fog.rs approximations

No fades (state at a given moment): entities pop in instead of fading over a second.
Openers last one frame. Disc edges are inclusive
instead of D3D9's top-left rule. The blur sums in f32 in a fixed order, so a value can
differ by 1 where the GPU rounds the other way. The save-load rebuild, unclosed rings
(r > 84), runtime diplomacy changes and script-spawned visors are not modelled. The mesh
uses the f32 2pi of `scene:` 0x100d04d0, as the game; fog.rs does the x87 sums in f64.

## Open questions

* When the first discs are drawn relative to map load and the first quant.
* D3DX box-filter details of the save rebuild; FogOfWar events 0x2b0b and 0x3303.
* Blend state of the disc mesh's vertex colour; who reads the OPF_FOG_* flags.
* Minimap blend `2 * src * dst` (0x5e1380); overlays (flags, bars) of hidden entities.
* Who sets `m2ProhibitFogOfWar`; what +0xb4 bit 15 and +0xa8 = 0xffff mean.
* Whether an instance scale multiplies a build area (no shipped visor has one).
