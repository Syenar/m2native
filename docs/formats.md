# Data formats

What is known about the files in a Majesty 2 install. "Seen" means observed in
the shipped data; "traced" means confirmed in the binaries with REA.

## Archives (`.pak`)

Two kinds, told apart by the first two bytes:

* **Plain ZIP** (`PK`): `resource/resource.pak` (19,241 files),
  `resource/resource_patch.pak` (1,302), `localization/sound/2d/2d.pak`,
  `localization/sound/3d/3d.pak`. Methods store (0) and deflate (8), no ZIP
  encryption, no ZIP64. Traced: io.dll mounts them with minizip 1.01.
* **Encrypted**: every expansion pak, `resource_pp_01..04.pak`,
  `resource.std.pak`, `resource.editor.pak`, `texts.pak`, `2d_patch.pak`,
  `3d_patch.pak`. The whole file is a ZIP encrypted in 16-byte blocks.

Encryption, traced in `Majesty2.exe` (`FileSystem::Crypt`,
`FileSystem::Secure`) and implemented in `crates/m2-vfs/src/crypt.rs`:

1. `StreamFactory::Create` picks `PakSetKeyCrypters` for `.pak` files and
   opens a `FileRijndaelStream` with 0x8000-byte buffers.
2. The key name is the file name only, lowercased (`resource.expansion_1.pak`).
3. `PakSetKeyCrypters::SetKey` computes `MD5(name || u32 LE file size)` and
   passes it to `PakExeDecryptPassword`, which looks it up in a 32-entry
   table. The table is written byte by byte by obfuscated code
   (`mov byte [ebx], imm8; inc ebx`, 0x82 bytes per entry, entered through a
   `push; stc; jnc; ret` trampoline and visited in pseudo-random order).
   Each entry is 16 digest bytes and 16 key bytes, both XOR a 32-bit mask
   set at run time. Every shipped pak (25 of them) has an entry.
4. The XOR of the key's eight u16 words is compared with the file's first
   u16. Equal means the pak is stored plain (true for the four base paks,
   whose check word is `PK`); otherwise every 16-byte block is decrypted as:
   `b[j] ^= b[j+1]` for j = 0..14, then AES-128 decrypt (the exe's
   `Rijndael` class, standard S-box), then `b[j] ^= b[j-1]` for j = 15..1.
   Blocks are independent, so any range can be read directly.

m2native reads the table from the player's Majesty2.exe (found through the
trampoline code, not its contents) and recovers the mask from the player's
paks, so no key material is in the source. `m2tool verify` decrypts and
CRC-checks every file: 24 paks, about 2 GB, with no errors.

### Mount table

Traced with REA in Majesty2.exe. `FileSystem::MountResources` (0x72e510)
calls `MountDefault` (0x72bc60, MountConfig.cpp), then `MountExpansion`
(0x72dd50) for the edition chosen in the launcher. Editions come from a table
at 0x8c0c98 (name, campaign, resource dir, localization dir, xbox dir, GUID,
short name). Later mounts override earlier ones, except that for the 16
files of `XMLFileMerger`'s table (0x8c1b58) a copy from a mount with a
non-zero FolderType is merged into the earlier one: the DLC paks get 4..7
(0x72bbc0), the expansion's paks and sound folders the edition number,
everything else 0, so `resource_patch.pak` replaces `resource.pak`'s copy
(io.dll 0x10012250, `Vfs::read_merged`). Paths are relative to the
install; mount points are virtual folders (`/` is the root).

| Order | Source | Mount point |
|---|---|---|
| 1 | `resource.std/resource.std.pak` | `/` |
| 2 | `resource.editor/resource.editor.pak` | `/` |
| 3 | `localization/texts/texts.pak` (+ `_patch`) | `/` |
| 4 | folders `localization/texts/video`, `localization/texts/enGUIne` | `/video`, `/enGUIne` |
| 5 | `resource/resource.pak` (+ `resource_patch.pak`) | `/` |
| 6 | folders `resource/video`, `resource/gameData/smp` | `/video`, `/gameData/smp` |
| 7 | folder `localization/sound/2d` (voices) | `/music` |
| 8 | folder `localization/sound/3d` (unit asks) | `/sound` |
| 9 | `resource.mod/{entity,localization,interface,gameData,music,properties,set,sound,texture,video}` | the same name |
| 10 | folder `user_maps` | `/map/Single_missions` |
| 11 | `resource/resource_pp_01..04.pak` | `/` |
| Expansion N | `localization.expansion_N/texts/texts.expansion_N.pak` (+ `_patch`), `resource.expansion_N/resource.expansion_N.pak` (+ `_patch`), then the same video, enGUIne, `sound/2d`→`/music`, `sound/3d`→`/sound` folders from the expansion dirs | as above |

Two helpers explain the rest. `FUN_0072b950` mounts `X.pak` and then
`X_patch.pak` if it exists. A folder mount (vtable slot 1 of the repository)
also mounts the `.pak` files inside it at the folder's mount point, which is
how `2d.pak` and `2d_patch.pak` end up under `/music`. The game's own dump of
its file tree, `interface/file_system.txt`, and references such as
`asks/#ATTACK_...` in `gameData/units/ask.xml` agree with this table.

## SDL text (`.def .inc .mi .set .material .fx .ebm .mover .mdl`)

Seen and parsed in full by `m2-sdl`. Nested brace nodes:

```
;comment to end of line
{entity "s_fir_01" 0x35
    {position 91.18 -35.27}
    {"entityclasses" "tree"}
}
```

* A node is `{`, a head (bare word or quoted string), values and child nodes,
  then `}`. Values are quoted strings, words, decimal or `0x` integers, and
  floats.
* Head-less nodes exist (`{ ;1st level` followed by child nodes), as does a
  stray top-level `}` in one `.material` file.
* Text is Windows-1251 (Russian comments). Some files start with `;SDL`.
* Resource paths are absolute (`/entity/...`), relative to the file, or
  `$/...` (a library root, to be traced).

## `.mesh` (traced, read by `m2-mesh`)

Traced with REA in render.dll and scene.dll, whose export tables name the
functions. All integers little-endian; strings are a `u8` length then bytes.

* Container (`eMeshContainer`, render.dll 0x10023d50): `"PMSH"`, `"MTBL"`,
  `i32` count, then per mesh a name string and a `u32` offset counted from
  the end of the table. A mesh runs to the next offset or the end of file.
* Mesh blob: `"MESH"`, a kind, then chunks until the blob ends (`eMesh::Load`
  0x10022af0). Chunks carry no size.
* Kind `PM01`, `ePolyMesh::LoadChunk` (0x10028370), models:
  * `BNDS`: 6 floats, min and max corner.
  * `SUBM`: `u16` format, `u16` first triangle, `u16` triangle count, `u16`
    first vertex, `u16` vertex count, `u8` flags, `u8` unused; if
    `flags & 2`, a `u8` count and that many bone palette bytes; then the
    material name (`eSubMesh::Load` 0x1002add0).
  * `VERT`: `u32` vertex count, `u16` stride, `u16` unused, then the vertices.
    The stride is the widest submesh format; narrower submeshes use a prefix.
  * `INDX`: `u32` count, then `u16` indices (absolute, three per triangle).
  * `SKIN`: `u32` count, then bone names.
* Kind `BM01`, `eBigMesh::LoadChunk` (scene.dll 0x1003a1a0), map geometry:
  `BNDS`, `BSUB` (`u16` format, `u32` first triangle, `u32` triangle count,
  material name), `VERT`, `IND4` (`u32` count, `u32` indices), `BAS2`
  (12 floats), `InfG` (4 `i32` grid rectangle, 2 floats, `u32` count, `u16`
  cells) and `MTLS` (`u32` size, then an SDL material library).
* Vertex format bits (`VertexSizeByFormat` 0x1004e140 and the declaration
  builder 0x1004e220), in memory order: `0x1` position (3 floats); bits 9..10
  = n blend weights (n floats) followed by 4 `u8` bone indices; `0x2` normal
  (3 floats); `0x4`, `0x8` two D3D colours; bits 4..7 = number of float2
  texcoord sets; `0x100` tangent (4 floats).
* Seen in the Collection: 6,525 files, 6,824 meshes (300 skinned), 5.1
  million triangles, formats `0x13 0x17 0x113 0x117 0x213 0x217 0x413`.
  Bone palettes hold one more entry than the mesh has bones and start at 0;
  how the extra entry is used is not traced yet.

## `.anm` (traced, read by `m2-anim`)

Traced with REA in scene.dll (bone_ani_state_binary.cpp). `"EANM"`, `i32`
version (at least `0x60001`; every shipped file is `0x60001`), then chunks
until the end of the file (loader 0x100226a0, chunk switch 0x100223c0):

* `FRMS`: `i32` frame count.
* `BMAP`: `i32` bone count (at most 255), then bone names; a `_lodN` suffix is
  split off as a level of detail.
* `FRM2` (0x10022150): a key frame. `u16` frame number, `u8` key count, then
  per key `u8` bone index, `u16` flags, and: `0x1` translation (3 floats),
  `0x2` rotation quaternion x, y, z (w = `sqrt(|1 - x² - y² - z²|)`), `0x20`
  user data (`i32` size and bytes). `0x4`, `0x8`, `0x10` carry no data.
* `FRMN`: an older key frame layout; no shipped file uses it.

All 1,499 animations of the Collection parse (3.9 million bone keys).

## `.heightmap` (traced, read by `m2-terrain`)

`eHeightmap::Load` (scene.dll 0x100b6810, land_heightmap.cpp):
`"HMAP"`, `u8` version (must be 2), `u8` sample spacing in centimetres (50 in
every shipped map), `u16` width, `u16` height, two floats, then two string
maps, `MAP0` (passability: `ground`, `no_pass`, `shallow_water`, `water`,
`deep_water`, `fly_over`...) and `MAP1` (a second class), each a `u8` count
and `u8` id + name pairs (helper 0x100b7b00). Then `"GRID"` and width x
height samples, row by row: `i16` height in centimetres, `u8` `MAP0` id,
`u8` `MAP1` id. All 58 shipped heightmaps parse to their exact end.

## `.grass` (traced, read by `m2-terrain`)

`xGrass::eManager::Load` (scene.dll 0x100a9d50) and `Store` (0x100a9390):
`"GRAS"`, optional `"PMAP"` with an `i32` count and pattern names, an `i32`
rectangle x0, y0, x1, y1 (exclusive), a float, then (x1 - x0) x (y1 - y0)
`u32` cells. A cell has grass if bit 27 is set; its low 12 bits index the
pattern list and bits 12..15 pick a variant (clamped to the pattern's
variants). All 54 shipped grass maps parse.

## Map instances (`map`, `<mission>.mi`) and `.mdl` skeletons (traced, read by `m2-world`)

A map folder holds `map` (static scenery) and `<mission>.mi` (the mission's
entities), both SDL. `xEntity::eEntity::LoadLocal` (scene.dll 0x1000b2d0) and
`StoreLocal` (0x10009db0) give the entity keys:

* `{entity "DEF" ID ...}`: DEF names the folder `entity/.../DEF/` that holds
  `DEF.def`, `DEF.mdl`, `.mesh` and `.material`.
* `{position X Y [Z]}`: world position. Z is absolute and only stored when it
  differs from the ground (the loader sets a flag when it is present).
* `{xform zl A y B zw C scale S}`: angles in degrees, composed by
  `Matrix33::Compose`, and a uniform scale. Shipped maps use `zl` and `scale`.
* `{constrain water|zero|surface}`, `{player N}`, `{aid N}`, `{flags ...}`.
* `{link CHILD {PARENT "bone"}}` attaches an entity to a bone of another.
* `{extenders ID {"buildingpiece" {built 1} {ownerbuilding OWNER}
  {placename "bone"}}}` marks building parts. `dummy_static_N` pieces are the
  upgrade levels.

Ground height comes from the heightmap: sample (0, 0) is at world
(-params[0], -params[1]). The land mesh is stored mirrored in Y, like every
exported model; each `.mdl` root carries the same `orientation 1 0 0 0 -1 0 0 0 1`.

`.mdl` skeletons (`xBone::eBone::LoadLocal`, 0x10018da0): nested `{bone
"name" ...}` with `orientation` (3 rows), `position`, or `matrix34` (3 rows
then the translation row). Points are row vectors (`p * R + T`), and a child
applies its local matrix and then its parent's. `{view poly "mesh" {lod N}}`
draws a mesh of the folder's `.mesh` on that bone.

Material texture paths starting with `$/` resolve under `/texture/common/`,
the default path that `xRender::eTexture::Load` pushes (render.dll
0x100322b0). Submesh material names can be paths (`../common/name`) that point
into another folder's `.material`. Material kinds are `simple`, `blend` (two
layers), `bump`, `envmap`, `water` (surface texture in `simple`, a `color`)
and `sky`.

## Entity definitions (`.def`) and extenders

Each `entity/.../NAME/NAME.def` is SDL with one `{entity ...}` node (includes
already expanded by the exporter). Each child node names a component that
scene.dll's `xEntity::eEntity::ExtenderCreate` builds through a name registry;
the game classes in Majesty2.exe register their own (errors such as
"Cannot find 'Health' extender. Check '.def' file for errors" name them).
A dotted name like `Mover.FootMover` or `Behaviour.HeroBehaviour` is the
interface and the concrete class. Names are matched case-insensitively by the
registry (both `EntityNationality` and `entitynationality` occur).

Game components derive from `xEntity::eExtender` (scene.dll) and
`xDda::eServer` (dda.dll), a reflection layer: they publish named fields and
react to changes in `DDA_Handle` (vtable slot 2). `tools/rtti.ts` recovers
every class, base class and vtable from Majesty2.exe's RTTI (2,391 classes
with vtables) and names slots from the DLL exports and import thunks. For
example `Game::Health` (vtable 0x89b30c) handles `value`, `min` and `max`
(fields at +0x1c, +0x20, +0x24) in 0x56d880: it clamps value to the range and,
on a change, sends event 0x6ad122 with the owner entity and the difference.

`m2tool extenders` counts them over all 7,371 definitions (all parse):

| Node | Definitions |
|---|---|
| `zones` | 5678 |
| `BuildingPiece` | 5515 |
| `volumes` | 5399 |
| `simulator` | 5113 |
| `snd_props` | 337 |
| `xform` | 321 |
| `RPGModule` | 272 |
| `skeleton` | 260 |
| `EntityClasses` | 257 |
| `sound` | 250 |
| `actor` | 244 |
| `Health` | 234 |
| `Name` | 226 |
| `EntityNationality` | 225 |
| `EntityPrimeCost` | 224 |
| `Level` | 223 |
| `m2inventory` | 223 |
| `Skeleton` | 211 |
| `safety_emitter` | 208 |
| `FogVisor` | 181 |
| `m2sensor` | 176 |
| `Flags` | 153 |
| `ItemsAttachment` | 150 |
| `Attacker` | 138 |
| `ActionManager` | 137 |
| `FXAttachment` | 132 |
| `Unit` | 128 |
| `.audible` | 125 |
| `.speed_property` | 125 |
| `FSM.AnimationsFSM` | 125 |
| `IDeath.UnitDeath` | 125 |
| `Mover.FootMover` | 125 |
| `M2TexModManager` | 118 |
| `placer` | 110 |
| `Knockback` | 107 |
| `building` | 107 |
| `structure` | 107 |
| `mover` | 101 |
| `IDeath.BuildingDeath` | 100 |
| `Home` | 98 |
| `Upgrades` | 98 |
| `Building` | 96 |
| `Behaviour.HeroMonsterBehaviour` | 79 |
| `visialstatemanager` | 76 |
| `constrain` | 70 |
| `M2Particle` | 69 |
| `spawner_extender` | 63 |
| `entity_seller` | 54 |
| `script` | 44 |
| `flags` | 42 |
| `Laboratory` | 40 |
| `Motivator` | 40 |
| `MotivationModifier` | 38 |
| `guard_point` | 37 |
| `.emotiocons` | 33 |
| `.sleep_in_guild` | 31 |
| `Behaviour.HeroBehaviour` | 31 |
| `simulator.pillar` | 25 |
| `tree_extender` | 25 |
| `.black_out` | 24 |
| `Missile` | 17 |
| `TreasuresGenerator` | 16 |
| `.splash_hit` | 14 |
| `Mana` | 13 |
| `Behaviour.GuardTowerBehaviour` | 12 |
| `entitynationality` | 12 |
| `entityspawner` | 11 |
| `flagview` | 8 |
| `sewers` | 7 |
| `Behaviour.CaravanBehaviour` | 5 |
| `Behaviour.PeasantBehaviour` | 5 |
| `land_patch.cut` | 5 |
| `.citizen_options` | 4 |
| `Behaviour.GuardBehaviour` | 3 |
| `Doll.Human` | 3 |
| `creatures_anim` | 3 |
| `parts_builder` | 3 |
| `treasures` | 3 |
| `Behaviour.TaxerBehaviour` | 2 |
| `KeepPopulation` | 2 |
| `Safety_Emitter` | 2 |
| `Sewers` | 2 |
| `buildground` | 2 |
| `grave_extender` | 2 |
| `home` | 2 |
| `jailer` | 2 |
| `smart_spawn` | 2 |
| `GuildExtender` | 1 |
| `LootPickup` | 1 |
| `M2Inventory` | 1 |
| `MagicMissile` | 1 |
| `anim_notifier` | 1 |
| `exploreflag` | 1 |
| `fearflag` | 1 |
| `fx` | 1 |
| `fxattachment` | 1 |
| `rpgmodule` | 1 |

## Skinning and animation playback (traced, used by `m2view`)

`ePolyView::UpdateSkinBones` (scene.dll 0x10035600) finds each `SKIN` bone
name in the skeleton, and `ePolyView::InitSkinMatrices` (0x100356d0) calls
`ePolyMesh::InitSkinBone` (render.dll 0x10027bc0) for each skin slot with the
view bone's matrix and the inverse of the slot bone's bind matrix. Skin slot 0
is the bone that shows the mesh (`{view poly ...}`); slot k is `SKIN` name
k-1. A skinned vertex has 3 index bytes that go through the submesh palette
to a slot, and 2 stored weights; the third weight is 1 minus the other two.
(`m2tool skincheck DIR` confirms the slot order: with it, vertices sit next to
their bones in the bind pose.)

`.anm` keys are bone-local: the quaternion gives the same rotation rows as the
`.mdl` (`m2tool animcheck DIR CLIP` compares them; static bones match
exactly), and the translation replaces the bone position. The folder's
`anim.inc` lists clips as `{binary "NAME" {speed S}}` (read by
`xBone::eAnimationSystem::Load`, 0x10024380). A clip plays at `speed × 50`
frames per second, and `speed` defaults to 1.0. Most shipped clips use 0.6,
which is 30 frames per second (traced and verified; see simulation.md,
"Animation timing"). `m2view` uses that rate and interpolates linearly
between keys.

## Textures

Plain DirectDraw Surface files: DXT1 (923, plus 13 cube maps), DXT3 (8),
DXT5 (327), uncompressed 16 and 32 bit (199, two of them volumes). One
`.dds` (`enGUIne/fonts/console.dds`) is really a BMP. There are also 81
`.bmp`, 44 `.jpg` and 22 `.tga` files. `m2tool textures` tallies them.

## Binary formats (seen, layouts to be traced in M2)

| Ext | Magic | Notes |
|---|---|---|
| `.tuv` | `TUVTXT` | text: texture atlas rectangles |
| `.ks` | `KS1C` | encrypted micropayment licence store (`gameData/smp/majesty2.ks`, opened by 0x46ff00 → 0x7f6e00 with the key name `MAJESTY2`); its item states (0x7f56a0: 0x1013 / 0x9b7a shown, 0xfffe not bought) decide two build-menu guilds; not decoded on purpose: m2 reads the states recorded from the player's game (`micropayment.txt`, world/build.rs) |
| `.es` | SDL text | entity scripts for `script.dll` (`{using ...}`, `{NAME func {...}}`) |
| `.dds` | `DDS ` | DirectDraw Surface textures |
| `.graphml` | XML | yEd source of the animation state machines in `fsm.inc` |
| `.con` | text | key-value console/config |
| `.xml` | XML | GUI layouts, Windows-1251 |
| `.wav .mp3` | | sound, voices, music |
| `.ogg` | | Theora video (in `video/`) |

## Game data tables (binary TXML)

Unit stats, actions, spells and similar tables are `.xml` files in a binary
form, `txml binv2.0` (16 of the 211 `.xml` files; the rest are plain XML for
the UI, campaigns and sound). The `.xsd` schema still ships beside each one.
The layout was traced in Majesty2.exe at `TXML::BinaryReader::LoadNode`
(0x73e980, `Source\TXMLBin.cpp`), and `m2-txml` reads it. All 16 parse
(`m2tool txml`).

* Header: the magic, then 5 `u32`s.
* String table: `u32` count, `u32` blob size, then `count` pairs of
  (`u32` offset, `u32` length) into the blob, then the blob. Id 0 is "".
* Node: name id; attribute count and (name id, text id) pairs; value count
  and (name id, `u32` type, data) triples; child count and children.
* Value types: 0 int, 1 float, 2 string id, 3 bool (1 byte), 8 `u32`
  (likely a colour), 9 `u32` size plus bytes, 5/6/10 8 bytes, 7 12 bytes and
  11 16 bytes (vectors and rectangles, not identified yet).

This is where combat stats live, not in the `.def` files. A unit's `Health`
extender has a placeholder of 1, and `gamedata/units/rpg_params.xml` gives
the real figures, for example `mks_guard`: `maxHealth` 100, `dps_hth` 8 and
melee/ranged `Distance` and `Angle` ranges.

### Typed definitions (m2-def)

`m2-def` loads every `entity/**/*.def` into an `EntityDef`. It keeps the
extender nodes in order, the `EntityClasses` tags and a typed
`Mover.FootMover`, and joins the `rpg_params.xml` row whose `type` equals
the file stem. All 96 rows match a `.def`. The install has 6,636 entity
definitions. All of them load (`m2tool defs`): 125 have a foot mover and 96
have combat stats. The other 735 `.def` files have a different root: `fx`
(690 effects), `css` (44 cut-scene camera tracks) and one stub.
