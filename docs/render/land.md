# Land, grass, ground decals, water and sky

How the original draws the map surface and what lies on it. Addresses are scene.dll
unless marked `render:` or `exe`. "Traced" means read in the binaries, "seen" means
observed in shipped data, "inferred" means reasoned but not confirmed. Z up, row vectors
(`p·M`). Layers, haze, lights, winding and the water and sky shaders are in
`materials.md`; this file covers geometry and placement. Code:
`crates/m2-render/src/{grass,decal}.rs`.

REA evidence names used below (REA decompile-all output, manifest evidence ids):

| short name | module | manifest evidence id |
|---|---|---|
| exe-decomp | Majesty2.exe | ev_9aafb6b411f7bd09c1e4f4b31e51c855a5c83c6e4214b91b5f92cf9f66ac2f97 |
| scene-decomp | scene.dll | ev_8570f4d5734f65091e4a56311f34f23fad6d754f0884abd8d885754bd2ef4196 |
| render-decomp | render.dll | ev_a9ab26d825ee914ec81e7aa6fe8d9efafaa2196c1e3aa9be0c96b2954f2e9b69 |
| gembase-decomp | gembase.dll | ev_1cfb95c38748b0bc84cadf022c78dfd6734c26edaca497eeb54c3838b9cec4bc |

## Land (traced)

* `eLand::Create` (0x100a4850) builds the land from `set/landscape/startup/land.set`:
  bone `map` with orientation diag(1, −1, 1) and `{view polybig "map" {Ground}}`, an
  `eBigPolyView` in layer ground. Mesh `<map>/.mesh` (BM01), library `<map>/.material`.
  `eLand+0x28` is `water_altitude` (LoadLocal 0x100a4b10, default 0 from the ctor
  0x100a4600; `xScene::WaterAltitude` 0x100a5100 returns it, or 0 with no land).
* `eBigMesh::Create` (0x10039ac0) splits the mesh into cells of `r_bigMeshCellSize` =
  12.8 m (initialiser 0x10110ac5 loads 0x1011da90 = 12.8 into 0x101affe4) for frustum culling and
  light choice. Paint (0x100365c0) draws visible cells with no geometric LOD (layer
  ground when the view has none). The pool render (0x10040490, used only while a debug
  flag at 0x101b0108 is set, else `ePolyMesh::Render`) sets VCOLOR, BOUNDARY_HAZE, shadow
  receiving, fog of war and primitive flags 9; back-face culling, lighting and Z write
  [unconfirmed] are not spelled out there.
* Seen: the 41 land meshes have only BNDS, BSUB, VERT, IND4 and BAS2 (no InfG, no MTLS).
  Format 0x17 (position, normal, D3DCOLOR, uv). mp_01: 33262 vertices, 65814 triangles,
  20 submeshes on a 2.2 m grid. UV0 = (x/15, y_world/15). Vertex alpha blends diffuse
  (1) against diffuse1 (0); rgb is a tint the shader doubles (0x7f ≈ ×1).
* Materials: every submesh `mtl_NNN` is `{blend "mtl_NNN" {diffuse ..} {diffuse1 ..}}`,
  two-texture blend, opaque. Land textures are 512² DXT1 with 4 mips; keep exactly those.
* Outside the map: the clear colour is the haze colour, boundary haze (25 m) fades the
  land into it inside the haze rect, the sky has alpha 0 below the horizon. No skirt
  geometry was found (inferred).
* The heightmap is CPU-only (placement, grass, camera). `eHeightmap::Altitude`
  (0x100b3e50) is bilinear over int16 cm samples; `eHeightmap::Normal` (0x100b4090) is
  `normalize(h(x−s,y) − h(x+s,y), h(x,y−s) − h(x,y+s), spacing)` with s = spacing/2,
  (0, 0, 1) when degenerate. Both use the LOD record: +0 spacing, +4 half spacing,
  set from the file's cm value ×0.01 and ×0.01×0.5 (`eHeightmap::Load` 0x100b6810).

REA evidence: scene-decomp 0x100a4850.c, 0x100a4b10.c, 0x100a4600.c, 0x100a5100.c,
0x10039ac0.c, 0x100365c0.c, 0x10040490.c, 0x100b3e50.c, 0x100b4090.c, 0x100b6810.c;
string search ev_4862c9f3c6fdde4ed292ed0e946cc6afbfc84c0044c9857aeeadba5058daace4
(`r_bigMeshCellSize` at 0x1011da94), xrefs
ev_2d8964059abb5763deb46ca7937b7aa8f72d71ec0684f531a5a08e6b547eeed1, read-bytes
ev_c255489ad0a905f8d2e61c53a94b13567654a8ead86a35aa2b80cebdb03f7dd9 and
ev_dbfff9dd10a7a9bf55f469d08108aa323899c5b34f0b23d4d61043cf3e236aa5 (12.8).

## Grass (traced)

**Data.** `.grass` = `GRAS`, optional `PMAP` (u32 count, u8-length names), rect x0 y0
x1 y1 (absolute cells, exclusive end), f32 cell size, one u32 per cell row by row. Bits
0–11 pattern, 12–15 variant, 16–23 rotation byte, 27 present. `eManager::Load`
(0x100a9d50) maps each `PMAP` name to a pattern of `/set/grass.set` by exact,
case-sensitive comparison (0x100ac080) and clamps the variant to the pattern's model
count; unknown patterns clear the cell. Seen: every shipped `PMAP` name matches.

**Patterns.** `ePatterns::GM_Create` (0x100b0370) reads `/set/grass.set` in order:
`{"name" {models {"model"} ...} {dencity N}}`; a repeated name (compared without case,
0x100b08f0) loads into the first. Model names are lower-cased. Each model is spawned as
an entity (`ePattern::eModel::Skeleton` 0x100afdf0): the entity index (0x1000eed0) maps
the stem of every `entity/**.def`, then of every `.mdl` without a `.def`, to its path
(two `eSelect` passes over `/entity/`; lower-casing is `_strlwr_s` in 0x10005ec0);
the model is that path with `.mdl` (`xRaw::Load` 0x1000e6e0). Seen: `grass_02` has a
def but its folder holds only `grass_01.mdl`, so it has no geometry; no map uses it.

**Bake** (0x100affd0, once per model). Every view of the skeleton in bone pre-order
(0x100b0a10), LOD ignored; per view the whole vertex and index buffer, positions through
the bone's world matrix relative to the entity (the `.mdl` y mirror is baked in), colour
from the mesh or white, uv through the texture's atlas transform, uv1.x = z / box.max.z
(sway weight; box = the views' mesh boxes through their bones, `xBone::GetBoundingBox`
0x1001a420), no normal. Each view's indices are offset by the vertex count before it
(asm 0x100b00dc..0x100b0102 and 0x100b0253; the pseudocode drops this).
The material is the first submesh's.

**Placement** (UpdateCluster 0x100aa0e0). Per present cell, in rows (y outer, x inner)
within its cluster: centre c = ((x + 0.5)·cs, (y + 0.5)·cs), z = Altitude(c),
N = Normal(c), θ = byte·0.024639944 (2π/255). Heading d = (cos θ·sin(π/2), sin θ·sin(π/2),
cos(π/2)) in x87 then floats; basis (0x10004da0): Z' = N, X' = normalize(d − N(d·N)) (d
replaced when |d × N|² < 1e-5: by `I` if |N.x| ≤ |N.z|, else by `K`), Y' = N × X'. Vertex = src·[X'; Y'; Z'] + (c, z), normal = N,
uv1.y = sin(0.01·|(500, 500) − c|) (wind phase). No scale, jitter or randomness. A
cluster takes no cell that would bring it to 0x10000 vertices or triangles. Clusters are
20 × 20 cells, cluster = floor(cell/20) (CellToCluster 0x100ab8d0); the cluster box is
the union of each cell's model box moved to (c, z) unrotated, its centre at +0x1c.

**Paint** (0x100aabd0). Clusters whose box is in the frustum and meets the sphere of
radius `r_grassDistance` around the camera are sorted by squared distance to the box
centre: back to front with `r_grassBlend` (default 1), front to back otherwise
(0x100acd90). Per cell: distance² < `r_grassDistance`² and a 2 m sphere at (c, z) in the
frustum; the visible cells, sorted the same way, rebuild the cluster's index buffer. One
primitive per cluster with the single grass material (the atlas): BLEND in layer alpha
(TEST in entity when `r_grassBlend` 0), culling only with `r_grassCull` (default 0),
light descriptor 2, VCOLOR, BOUNDARY_HAZE (only for clusters whose box leaves the
clipper rect shrunk by the haze width, 0x100c6710; inside it haze is 0 anyway), shadow
type when shadows are on, fog of war, format 0x27
(position, normal, colour, uv0, uv1). The models' own `{blend}` is ignored.
`interface/cs/initialize.con` sets `r_grassDistance 2000` (default 100). The cvar
initialisers at 0x10113d75.. set `r_grassDistance` 100 (0x1011aab4) into 0x101b12c0,
`r_grassBlend` 1 (0x101b12f0), `r_grassCull` 0 (0x101b1320), `r_grassShowClusters` 0,
`r_grassHighlight` 0 (0x101b1380) and `r_grassTransparentMIP` 4 (0x101b13b0).

**Atlas and fade.** `eManager::Initialize` (0x100a9a60) groups the 15 textures of
`texture/groups/default/grass.bg` (`render:` GroupSurfaces) into one atlas and makes
every atlas mip from `r_grassTransparentMIP` (4) on transparent: that is the distance
fade. Seen: eleven 64² textures (DXT5 with 4 mips; swamp_02 uncompressed with 7),
`grass_green_01` 128² (3 mips), `grass_diffuse_group_v01`, `_group_y` and `reed` 256²
(4 mips); every texture a shipped map uses is 64². The atlas is the first power-of-two
rectangle by area that holds them (`render:` 0x10008340 lists power-of-two sizes up to
`max_surface_size` (0x10008180), 0x100081b0 drops those smaller than the summed area,
0x10008420 tries to place them; no padding: the area margin is the first field of
`eRectAllocator`, zeroed by its ctor, gembase 0x10009fa0): the 258048 texels need 262144,
at most 1024 wide [unconfirmed: depends on the size sort order, 0x10009ae0], so
`r_BigAtlasDisableMips` (it drops the mips of atlases wider than 0x400, `render:`
0x10009e80) does not apply; that the packing succeeds is inferred. Each texture sits 1:1 in the atlas, so atlas level k is texture
level k: drawn separately, each texture needs levels ≥ 4 transparent (chain extended to
1×1) and no UV remap. Seen: used models have UVs within [0.01, 0.99]; unused `grass_01`
spans u −1..2 and would sample atlas neighbours.

**Shading.** simple_vs/ps: `(Σ light·shadow + ambient)·tex·vcolor`, no ×2, lit with the
land normal, then fog of war and haze. Wind (`render:` `CalculateWindParameters`
0x1005b890 with global = true, grass world matrix identity): `c16.xy = (0.4, 0.91)·
amplitude·0.05`, `c16.z = 2π·frac(t/4)`, `c16.w = 0` (the per-object variant uses 0.005,
adds the sin(0.01·|(500, 500) − pos|) phase on the CPU and sets w = 1); WIND_GLOBAL adds
`c16.xy·sin(c16.z + uv1.y)·uv1.x` to xy (shader file, data).

**Removal** (exe 0x00545980, only caller 0x54e8b0; on construction): cells in a
building's `Construct` box are cleared, cells in the box grown on each side by
`m2GrassRemoveAreaScale` (0.5) × its size are cleared when a game-LCG draw (×0x7ff8a3ed
+ 0x2aa01d31, then 0x7f3840) is below `m2GrassRemoveProb` (30); then the clusters are
rebuilt (`eManager::Update`). The defaults are loaded from 0x880130 (0.5) and 0x88da1c
(30.0) by the cvar initialisers at 0x86423a and 0x86428a.

Seen (mp_01): cell size 1, rect −251..251, 16704 cells, 790 (cluster, texture) batches,
1.74 M vertices, 1.22 M triangles; no cluster reaches the limit.

REA evidence: scene-decomp 0x100a9d50.c, 0x100ac080.c, 0x100b0370.c, 0x100b08f0.c,
0x10005ec0.c, 0x100afdf0.c, 0x1000eed0.c, 0x1000e6e0.c, 0x100affd0.c, 0x100aa0e0.c,
0x10004da0.c, 0x100ab8d0.c, 0x100aabd0.c, 0x100acd90.c, 0x100c6710.c, 0x100a9a60.c;
render-decomp 0x10008180.c, 0x10008340.c, 0x100081b0.c, 0x10008420.c, 0x10009e80.c,
0x1005b890.c; gembase-decomp 0x10009fa0.c; exe-decomp 0x545980.c; MCP callers
ev_93dd097a5a8ac428f552981c0786f8dec347554fc648592a0514881e2d76416f, strings
ev_3e496c1b260008c794e9023cdea26c506f9800c187edc031e6b880e9a5ba7f61, xrefs
ev_0bc617a92ec9b17e4003f711b3139b0d9759a2482d869f0079a17ea365bfb090 and
ev_c7dd990aa6d4776e3b45e3760e64c8d4b4f11b25cc6427e172e8e3cbf3c53817, read_bytes
ev_4cd897e51a1c802489d1ff29f12a39d4cb81d33d69b60de58017627f44e58ec0,
ev_4f1e00823c8ae7e926d67d8c676f153494d324a79724dce5627d3bdef423f484,
ev_68dd067d452ec45f861a2eacf3b6e332b5926e30480d3b3491d4edede8ed5ee1; scene string search
ev_51bfb5e043900f5d2a444ccaf56dfa4b1bd3e17e54502c4d3ad1a7b92b4a50b0 (`r_grass*` names),
xrefs ev_54abfdef7a46a034445a1a1d498d6f0c3c59a090698c9a07daaec28cb1ff4434, read-bytes
ev_34f06aa0b6140915ecab2b81660b8b8028326071f99a33de4ae2e33f528e253c (initialisers) and
ev_f016c0b7813303116bea7054cdc901bf0c3af362247dc1c930226ac4646bf8c2 (100.0); scene
instructions ev_45dc9a91b38256185be0189eb36c7a1bf82f06fc1a3b91b76ae706dafb78708a (bake).

## Ground decals (traced)

**Definition.** `{entity {skeleton {view decal {Sprite {material CLASS {diffuse "t"
{Axis x y}} ... {Blend b}} CHANNELS} {orientation normal} {layer grounddecal}
{use_direction}}}}`, texture names relative to the def. `eDecalView::LoadIt` (0x1001a060)
runs eDecalView::LoadLocal (0x1002bad0, forces orientation normal: +0x38 = 1, and
clears sprite flag 0x80), eSpriteView::LoadLocal
(0x10034270: `offset`, `orientation`, `sprite` through `render: xSprite::Load` 0x10012c50
with flags 0x608) and eView::LoadIt (`layer`, flags). `use_direction` and `use_scale` are
view flags the ctor (0x1002c170) sets. In the sprite, `material` is an inline material
and the other keys are FX channels (`render:` eFXAnimator::LoadLocal 0x100193b0, names
at 0x100657b8). DDA `{"decal/bias" N}` (sublevel decal, key bias; DDA_Handle 0x1002c5a0)
is a byte at +0xe0 that ends up in the static group key: batching, not depth. Seen: 44
ground decals (43 stamps under `entity/landscape/stamp/`, `selection_unit` with bias 10);
`area_med_10` is a decal in layer alpha; FX `{decal {sprite ..}}` is another system.

**Quad.** The axis (bitmap +0x24, default 0, 0) is the image point on the owner. Corners
(pixel corner − axis)·0.05 (sprite flag 0x200, `render:` eRenderInfo::Init 0x100151b0) in
vertex order (0,0), (0,h), (w,0), (w,h) (`render:` 0x100139f0), through the FX matrix
(`render:` GetMatrix 0x10018860: prescale x/y, preturn, preshift, then scale or
scalex/y, turn, shift; channel values as stored), then ×k, k = `r_stampResolutionScale`
(0.5859375) unless a channel 5–9 (prescale or scale) exists, else 1
(ResolutionScaledMatrix 0x1002bc00). Seen: every stamp has Scale or PreScale, so k = 1;
road_big (256 × 512, axis 128 256, Scale 1) is 12.8 × 25.6 m centred on the owner.

**Frame** (Cast 0x1002d1d0). Origin = owner position + offset (unturned); rotation
rz(atan2(row0.y, row0.x)) with `use_direction`, scaled by |row0| with `use_scale`.
Targets: views with F_DECAL_TARGET (the `eBigPolyView` ctor 0x10036690 sets it) with
polygons in the quad's box, z ±1000. The bounds grow by 0.1 (0x10012fb0), culling only;
as decompiled the grow vector is 0.1 × the first three floats of `ID` (the identity
matrix), so only x grows.

**Static mesh** (0x1002cb40), used by map stamps; owners on moving roots or flagged
`dynamic` reuse the target's triangles instead (geometry type 6 DECAL: CLAMP, UVs in the
shader). Per land patch in its local frame: triangles whose two edges from the first
corner are parallel in xy (‖dot| − 1| ≤ 1e-5) are skipped, the rest are clipped to the
quad (v0 v1 v3 v2) in xy by `render: eSlicer` (Process 0x10025360) with shared vertices;
GetMesh (`render:` 0x10024820) interpolates position, normal (renormalised) and uv. Bump
materials add a tangent (decal x in the land plane, w = −1). Format 0x17 (+0x100).

**UVs and colour.** Cast hands each piece to `render: GroupMeshUpdate` (0x1002d500) with
flags 0x100 | 0x200 | 0x400 | 0x2000 | bias. The group copy (`render:` 0x1002bc90) sets
uv = world position through inverse(frame)·UVM (0x1002bca0: ÷(0.05·k), inverse of
translate(−axis)·FX, ÷ texture size) and colour and alpha to the decal's tFactor
(primitive +0x38) = animator colour (alpha = Visibility) × owner colour (× byte +0xe1
unless 0xff); the group then applies no TFACTOR of its own (`render:` 0x1002b330). So
u runs along the decal's x and v along its y (image rows), (0,0) at pixel corner (0,0):
a planar projection, exact on the clipped mesh, UVs in [0, 1], colour applied once.

**Draw.** Layer from the view (grounddecal: Z test without write, bias 1, lit, shadow
receiver, water reflection), the material blend (`blend`: SRCALPHA/INVSRCALPHA, test >
0), BOUNDARY_HAZE, fog of war. With static pieces the geometry type is set to 0 (WRAP)
and UV_FROM_POSITION is cleared; clipped UVs make WRAP and CLAMP agree.

REA evidence: scene-decomp 0x1001a060.c, 0x1002bad0.c, 0x10034270.c (`offset`, `sprite`
via `xSprite::Load(.., 0x608)`, `orientation`), 0x1002c170.c (USE_DECAL, ACTIVE,
USE_DIRECTION, USE_SCALE; +0xe0 = 0, +0xe1 = 0xff), 0x1002c5a0.c, 0x1002bc00.c,
0x1002bca0.c, 0x1002d1d0.c (offset origin, atan2 turn, |row0| scale, z ±1000, group flags
bias | 0x100 | 0x2600, owner colour +0x98, byte +0xe1), 0x1002cb40.c (|‖dot| − 1| ≤ 1e-5
skip, format 0x17 + 0x100), 0x10036690.c (F_DECAL_TARGET), 0x10012fb0.c; render-decomp
0x100193b0.c, 0x10019300.c (channels 5–9 set animator flag 4), 0x100151b0.c (×0.05),
0x100139f0.c, 0x10018860.c, 0x10012c50.c, 0x10025360.c, 0x10024820.c, 0x1002d500.c,
0x1002bc90.c, 0x1002b330.c (no group TFACTOR when flags & 0xa00). `r_stampResolutionScale`
(string 0x1011ced8, search ev_2bcb4b734c55d74c905e80e48fc41554785c8cad2eb6893c353209e9a5c1d1ae,
xrefs ev_dec87e22dbc1ec16246cecb21f6f1cc5d0518c05aca1cd7809bfbe3efd8c0b33): initialiser
0x101105c5 loads 0x1011ced4 = 0.5859375 into 0x101afd54, the k of
`ResolutionScaledMatrix` (read-bytes
ev_00b3959e63aceafed274375ed14cfe9f4106e00690277df0ce7a741968308bc3,
ev_dc681f5c5bb2162f5330d951db7a105e604870223bdc1b0dbaeec71ea13901bc).

## Water (traced, summary; shading in `materials.md`)

* Entities `entity/landscape/water/<n>/`: y-mirror bone, `{view poly {Layer water}}`,
  constrain water: upright at z = `WaterAltitude` (eLand+0x28). mp_01 has 528.
* Meshes PM01 format 0x117, flat at z = 0; water_m2_01 has 21 vertices, alpha 3 at the
  outer ring, 204 inner, 229 centre: shores are this alpha fade over land that dips
  below 0. uv ≈ 0.5 + x/19.7, 0.5 − y/19.7. water_m2_01's `{uv "run" {view ..}}`
  names no shiftU / shiftV, so it does not move; 19 other water defs scroll (for
  example water_m2_02 `{shiftV 0 1 0.0006}`) [O] (render/materials.md, UV animations).
* `eWaterMaterial` (`render:` 0x10049a70); default options take the full water shader
  with BUMP and REAL_REFLECTION; medium/low use the simple path (vertex alpha only).
  Layer water: Z test without write, no bias, never static-batched; no shadows (the def
  sets receiver 0, inferred).
* Grass and alpha draws come after water and water writes no depth, so grass under the
  surface shows through (inferred).

REA evidence: scene-decomp 0x100036e0.c (`GetPlacementDefault` case 3: upright basis,
z = `WaterAltitude`), 0x100a5100.c; render-decomp 0x10049a70.c (the `eWaterMaterial`
ctor). The option split and layer properties are covered in `materials.md`; not
re-checked here [unconfirmed].

## Sky (traced, summary)

* eSky (0x100b9e00 [unconfirmed: REA has no function there; the decompiled eSky code is
  the dtor 0x100b9b50, the environment-map setup 0x100b9c00 that picks up the
  `eMaterialSky` and the shader binder 0x100b9fd0]) loads `interface/scene/sky/.mesh`
  [unconfirmed]: 114 vertices, 224 triangles, an
  ellipsoid of radius 210.14 × 110.32, alpha 0 at elevation ≤ 0°, 255 from about 10°.
* Paint (0x100b9990): centre (cam.x, cam.y, WaterAltitude) (cam.z instead when the
  sky's flag +0x15 is set), Rz(atan2(light.y, light.x) + π), scale
  0.9·3000/((box max.y − min.y)/2) = 0.9·3000/210.14, row 1 negated; layer background,
  paint targets 4 (| 8, water reflection, unless +0x15). No Z, no haze and drawing first
  are properties of the layer [unconfirmed here].
  sky.hlsl samples the preset's cube (`globalEnvironment`) along the view direction
  lifted by 150; z = 0.999·w; blend with test > 0; below the horizon the haze-coloured
  clear shows.

REA evidence: scene-decomp 0x100b9990.c, 0x100b9b50.c, 0x100b9c00.c, 0x100b9fd0.c;
0x100b9e00 lies between the REA functions 0x100b9de0 and 0x100b9fd0 and is not in the
decompile-all output; a CLI decompile there was rejected (no evidence id issued).

## Open questions

1. Whether the atlas packing succeeds at 262144 texels (the fade assumes each texture at
   1:1 with its mips kept).
2. Whether initialize.con runs at startup (`r_grassDistance` 2000 versus 100).
3. Draw order of overlapping decals inside grounddecal (group key order, creation
   order?) and whether a higher bias draws later.
4. Whether FX channel values reach the colour unscaled (Visibility 0.9 → alpha 0.9
   assumed); units of the turn channels (no stamp uses them); the 0x2000 group flag.
5. The strictangle and canburn pattern keys (GM_Create stores them as bytes +0x30 and
   +0x31, `dencity` as a float at +0x2c; no reader traced); what `dencity` drives in the
   editor.
6. Which duplicate stem wins in the entity index (first in sorted order assumed).
7. Tangent handedness of bump decals (the puddle) under the land's mirror.
