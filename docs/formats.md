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
  `3d_patch.pak`. The first u16 is a key check word; the rest is a ZIP inside
  a Rijndael stream with 0x8000-byte blocks.

Key derivation, traced in `Majesty2.exe` (`FileSystem::Crypt`):

* `StreamFactory::Create(name, mode)` lowercases the name and picks
  `PakSetKeyCrypters` for `.pak` files.
* The stream reads the check word, derives a key string from the file name,
  and calls `SetKey(string, index, crypter)`.
* `SetKey` hashes `string || u32 index` with MD5 and maps the digest to a
  16-byte password through `PakExeDecryptPassword`, an obfuscated 32-entry
  table built by code in the exe. The XOR of the password's eight u16 words
  must equal the check word; then the Rijndael crypter is keyed with it.

Open question (milestone M1b): which name form and index the game passes, so
that the check words match. Keys will be derived at run time from the
player's own `Majesty2.exe`; m2native will not contain them.

Mount order and overrides: provisional (base, patch, DLC packs,
localization, then the `resource.mod` folder). To be confirmed in io.dll
`xRepository`.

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

## Binary formats (seen, layouts to be traced in M2)

| Ext | Magic | Notes |
|---|---|---|
| `.mesh` | `PMSH` `MTBL` ... `MESH` `PM01` `BNDS` `SUBM` | material table, mesh with bounds and submeshes |
| `.anm` | `EANM` `FRMS` `BMAP` `FRM2` | frame count, bone map by name, per-frame transforms |
| `.heightmap` | `HMAP` `MAP0` `MAP1`... | terrain heights plus named layers (`ground`, `shallow_water`, `water`, `fly_over`) |
| `.grass` | `GRASPMAP` | grass type names then a density map |
| `.tuv` | `TUVTXT` | text: texture atlas rectangles |
| `.ks` | `KS1C` | compiled game script (`gameData/smp/majesty2.ks`) |
| `.dds` | `DDS ` | DirectDraw Surface textures |
| `.graphml` | XML | AI state machines |
| `.con` | text | key-value console/config |
| `.xml` | XML | GUI layouts, Windows-1251 |
| `.wav .mp3` | | sound, voices, music |
| `.ogg` | | Theora video (in `video/`) |
