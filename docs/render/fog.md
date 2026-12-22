# Fog of war

How the original hides unexplored ground, and what `crates/m2-render/src/fog.rs` rebuilds.
Addresses are Majesty2.exe unless marked `render:` or `scene:`. "Traced" means read in the
binaries, "seen" means observed in shipped data or shaders, "inferred" means reasoned but
not confirmed.

## Two kinds of map (traced)

* **Render map** (`render: xRender::xFog::eLayerFogmap`): 256x256 (0x4d44bd forces
  `map_size` 0x100), A8R8G8B8 targets `instant`, `overall` and a temp; the scene reads
  alpha. It spans the haze box of `map/<m>/map`, `{"clippers" {"[auto]" {haze minx miny
  maxx maxy}}}`, read once by `scene: eFog` (0x100d0b52); row 0 is min y. It is never
  saved (FogOfWar's StoreTo 0x59ba30 and LoadFrom 0x59c050). A system-memory copy exists,
  but `interface/cs/initialize.con` turns it off and game logic does not read it.
* **Explored map** per kingdom (`M2Fogmap` at kingdom +0x104): 512x512 bytes at +8 indexed
  `ix * 512 + iy` (x-major), 16x16 block counters at +0x40008 (`bx * 16 + by`, set cells;
  0x400 = full), bounds = the haze box at +0x40428..+0x40434, init flag +0x40420. Cells
  never clear. Saves keep them (`kingdoms.fogmap.tga`); after a load the render map is
  rebuilt from them (0x59bec0 → 0x4d12a0: pixel (ix, iy), D3DX box filter 512, 128, 256).

## Render map, every frame (traced `render:` 0x1003f120, seen `shader/fogmap.hlsl`)

1. Clear `instant`, draw every disc solid white (below).
2. Blur `instant` → temp horizontally, then temp → `instant` vertically
   (`shader/postprocess/gauss_blur.hlsl`): 7 taps weighted `sampleWeight * 0.42427` =
   0.0963, 0.1167, 0.1756, 0.2227, 0.1756, 0.1167, 0.0963 (sum 1.0000044). The shader
   steps `(offset + 1) * halfPixel`; with D3D9's texcoord `i / 256` at pixel i every tap
   lands on a texel centre, so the kernel is plain whole-texel offsets -3..3, clamped.
3. If the layer's clear flag is set, clear `overall`.
4. `merged = max(instant, overall * r_fogHalfBrightness)` (`MergeForScenePS`, into temp).
5. `overall = max(overall, instant)` (`AddToOverallPS` with BLENDOP_MAX on PC).

The scene samples `merged`; every pass stores 8 bits. initialize.con sets
`r_useAccumulativeFogmap 1` and `r_fogHalfBrightness 1` (default 0.5): explored looks seen.

## Discs (traced `scene:` 0x100d20b0)

The sector mesh has rings at r, r-2, ... while above 0, each with `max(1, trunc(pi *
ring_r))` segments; the angle starts at -pi and steps by `2pi / n` in f32 while below
`pi + 1e-5`; vertices `(cos a * r, sin a * r)` in f32, colour WHITE, plus a centre vertex.
Inner rings lie inside the outer one, so coverage is the outer regular polygon; under 3
segments (r < 0.96) it has no area. Inferred from a simulation of the loop: above r = 84
the f32 angle sum can stop one vertex short. D3D9 samples at whole pixel coordinates, so
texel (i, j) holds the coverage at world `min + (i, j) * size / 256`.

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
  entities only when UsingFog (below); the sky (`eSky`) never.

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
  0x40fcf0, which 0x4b37c0 names), resolved to a kingdom by descriptor name (0x654b60).
* Both use `R = multi * radius`. Disc (0x59b190): drawn when relation(visor, player) is
  Same or Ally; it does not test `enabled`. Explore (0x59b090): when enabled (0x59b096) and
  fog is on, explores every kingdom k with relation(visor, k) Same or Ally.
* Exploring happens on the first quant (NC_Quant, then unsubscribed), on moves (0x59b630)
  and on events 0x32fe, 0x6ad194, 0x6ad1e7 when a diplomacy change involves the owner
  (0x59b570). Openers (spells, explore flags) add a disc for about two quants (0x3308,
  eQuantControl::NextQuant). Inferred: `instant` is cleared every frame, so the layer
  keeps each visor's disc and draws it every frame at the visor's position.

## Diplomacy (traced 0x557b20, 0x557310; seen)

`{"diplomacy" {kingdom {kingdomdescriptor "NAME"} {humanplayer 0|1}} ... {relations
{diplomacyrelation V} ...}}`, V = 0 neutral, 1 enemy, 2 ally, 3 same (names 0x898ae0). The
relations are the lower triangle row by row, (1,0), (2,0), (2,1), (3,0), ...; lookup takes
the larger index as row, the diagonal is Same. The player is the kingdom with
`{humanplayer 1}`: one in single-player missions, several on multiplayer maps (mp_01:
player, red_player), so fog.rs takes the player as a parameter. Ally appears only in
mp_03 (once) and mp_04 (twice).

## Entities (traced UsingFog 0x59bba0, VisibleByUser 0x59ba70)

* UsingFog: false for no entity or flag bit 15 of +0xb4; true for always_fog_visible and
  for the land entity (`xScene::xLand::eLand`); false for not_fogable; else Fogged(pos).
* VisibleByUser: true when fog is off, always_fog_visible, land, not_fogable, not UsingFog,
  or +0xa8 = 0xffff; otherwise the fade state (1 opacity per second, 0x59d000).
* Settled: ordinary entities are hidden in fog and drawn without the fog map outside it;
  always_fog_visible (seen in 112 defs: landscape and water, stamps such as build_bg,
  patches, rock cracks, the lava plane) and the land are drawn with it; not_fogable (only
  `entity/items/flags/flag_explore{,_multi}`) is drawn without it.

## Mission start (seen)

* `.mi` `{"fog" 0}` everywhere; GameStateForOfWarInitHelper (0x452c20) turns fog on anyway
  unless `m2ProhibitFogOfWar`.
* Visors: entities of `map` + `.mi` with a FogVisor and a fatherland. Owned entities carry
  `{"entitynationality" {fatherland {kingdomdescriptor "player"} ...}}` inline in the
  `.mi`, some also `{"fogvisor" {radius R}}`; `{player 255}` is not the kingdom. single_01:
  castle 50, tower_guard 17 (x2), peasant_house1 20 (x2), guild_warrior 19.5898.
* `{"autofog_zones" {zones {"circle" {position x y} {id ...} {radius r}} ...}}` (single_03)
  open when the player's entities enter; closed at start.

## fog.rs approximations

No fades (state at a given moment). Openers last one frame. Disc edges are inclusive
instead of D3D9's top-left rule. The blur sums in f32 in a fixed order, so a value can
differ by 1 where the GPU rounds the other way. The save-load rebuild, unclosed rings
(r > 84), runtime diplomacy changes and script-spawned visors are not modelled. The mesh
angle is taken as 2pi in f64; it comes from `scene:` 0x100d1f00, not read.

## Open questions

* When the first discs are drawn relative to map load and the first quant.
* D3DX box-filter details of the save rebuild; FogOfWar events 0x2b0b and 0x3303.
* Blend state of the disc mesh's vertex colour; who reads the OPF_FOG_* flags.
* Minimap blend `2 * src * dst` (0x5e1380); overlays (flags, bars) of hidden entities.
* Who sets `m2ProhibitFogOfWar`; what +0xb4 bit 15 and +0xa8 = 0xffff mean.
* Whether an instance scale multiplies a build area (no shipped visor has one).
