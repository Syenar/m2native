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
