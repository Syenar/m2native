# Building pieces

Which parts of a building the original draws, at map load and while it is built,
damaged and repaired, and what `m2_world::pieces` and `crates/m2-render/src/buildings.rs`
rebuild. Addresses are Majesty2.exe unless marked `scene:` or `render:`. "Traced" means read in the
binaries, "seen" means observed in shipped data, "inferred" means reasoned but not
confirmed.

REA evidence short names (decompile-all manifest ids):

| short | module | manifest evidence id |
|---|---|---|
| exe-decomp | Majesty2.exe | ev_9aafb6b411f7bd09c1e4f4b31e51c855a5c83c6e4214b91b5f92cf9f66ac2f97 |
| scene-decomp | scene.dll | ev_8570f4d5734f65091e4a56311f34f23fad6d754f0884abd8d885754bd2ef4196 |
| render-decomp | render.dll | ev_a9ab26d825ee914ec81e7aa6fe8d9efafaa2196c1e3aa9be0c96b2954f2e9b69 |

`exe-decomp 0x541580.c` means the file `functions/0x541580.c` of that output. Other ids
are REA MCP results on Majesty2.exe.

## What a building is made of (seen)

A building model (`castle.mdl`) has bones but no meshes. Everything visible is a piece:
a separate entity with a `BuildingPiece` extender, linked to a bone of the building by
the building's `{"structure" {place "bone" "def"} ...}`. Maps store each piece as an
entity, a `{link PIECE {BUILDING "bone"}}` and `{extenders PIECE {"buildingpiece"
{ownerbuilding BUILDING} {placename "bone"} ...}}`. Every `{link}` in the shipped
missions is a building piece.

The castle has 141 places, and other buildings use the same scheme:

* `objectNN_lK_base_castle`, `..._ground_...`: parts of level K. The `_dust_` ones have
  `{breakable 1}` and light grey broken edges; `_nati_` ones are roofs.
* `castle_l0`, `castle_l0_nati_`, `castle_l1`, ... on the `dummy_static_N` bones:
  `{static 1}` meshes, each the whole of one level merged (exported from
  `castle\No_destroy_version\castle_L0.max`), without broken edges.
* `scaffold_lK__scaffold_castle`: the scaffolding of level K.
* Props: `banner04` (an `{autostart}` skeleton animation), `torch_base_castle` (holds
  the `fx_torch_fire` bone of a visual state effect).

Of the 5,565 defs under `entity/buildings`, 5,445 have a BuildingPiece: 4,930 say
`{built 0}`, 394 `{built 1}` and 210 `{static 1}`; no piece def has a level key. In the 57
shipped missions the piece blocks hold only `ownerbuilding`, `placename`, `built` (52,971
times) and `broken` (38 times, all in pp12, on four `peasant_house1`, a `peasant_house2`
and the `tavern`).

## The BuildingPiece extender (traced)

Vtable 0x897258, ctor 0x541580, loader 0x540880, store 0x540b30, notify 0x5416d0.

| Field | Meaning | Key | Ctor |
|---|---|---|---|
| +0x28 | opacity | – | 1.0 |
| +0x30 | attached to its building | – | 0 |
| +0x34 | level: the digit after the first `_l` of the def name (0x53ad00, case-sensitive; 0 if none) | – | -1, set at init |
| +0x38 | scaffold: the def name contains `scaffold`; init also sets built | – | |
| +0x39 | breakable | `breakable` | 0 |
| +0x3a | broken | `broken` | 0 |
| +0x3b | built | `built` | 1 |
| +0x3c | static | `static` | 0 |
| +0x40, +0x48 | owner building, place name | `ownerbuilding`, `placename` | |
| +0x64, +0x65, +0x66 | vanishing, forced vanishing, appearing (ignored if static) | `wanishing`, `forceVanishing`, `appearing` | 0 |

The store writes a key only when it differs from the def prototype (`ownerbuilding` is
always written when set, `appearing` never for a static piece), so the value in
effect is the map's, else the def's, else the ctor's. Init (notify 0x7ffffff1) sets the
level and the scaffold flag. The loader and store sit in the second vtable 0x897230
behind the thunks 0x541d10 and 0x541d30; the notify is slot 9 of 0x897258.

REA evidence: exe-decomp 0x541580.c, 0x540880.c, 0x540b30.c, 0x53ad00.c, 0x5416d0.c;
ctor instructions ev_c24d03737d4b8628fc8ad08181a7592160eb4bd3554ffa550ba6dabbe0fa2623
(vtables 0x897258, 0x897230, 0x897228 stored at 0x5415aa..0x5415b7); vtable bytes
ev_ad5e258e6e1cc3b9b0b98619b91fcc79f0c51bba0e2188f4705172da4438bf93 and
ev_3cd8477d2bda489df6ce599e48e8fb190f7482224ecd01ec1a588e59ddb9991c.

## Which pieces are drawn (traced)

Three passes set a piece's visibility (entity +0xb4 bit 12, shown by 0x53f980 and hidden
by 0x53faa0 / 0x53f7c0) and opacity, in this order:

1. **Spawn** (notify 7 of 0x5416d0): hidden if not built, level > 0 or static.
2. **Attach** (0x5401d0), from the building's first quant (and from the piece quant
   0x540f60 for a piece not yet attached), only if the building has an Upgrades and a
   Health extender. With `cur` = Upgrades +0x208 and `pct` = health percent: if
   `cur < level`, or (not built or static) and (`95 <= pct` or not static), the piece
   is hidden with opacity 0 (non-static) or 1 (static); else it is shown at opacity 1. So built non-static parts show, unbuilt parts hide at opacity 0, static
   meshes show only below 95 % (asm 0x540372: `fcomp 95; test ah,5; jp hide`, NaN
   hides). A broken piece that attach shows fades out over 6 s in the piece quant
   (0x540f60) and is hidden; a shown appearing piece starts at opacity 0.05 with the
   `magic_construction` view and fades in.
3. **Mode pass**, only with `{"building" {has_static}}` (+0x13c), over the pieces of
   levels up to `cur` (set +0x9c):
   * **Static mode** (0x5446b0) sets opacity 1 and shows a piece iff it is static and
     the level of its name is at most `cur`, or a scaffold, or 0x53fbd0 holds; all
     others are hidden.
   * **Pieces mode** (0x543910) hides static pieces and shows the others; unbuilt ones
     stay invisible at opacity 0 from attach.

0x53fbd0 ("still needed") holds when the piece has running animators (its eAnimationSystem
list), entities linked to it (eLinker downlinks), or the building's visual state manager
uses it (0x535720, 0x535760): it hosts an entry (an effect is spawned at the first
downlink of the building that has the `ref` bone, 0x535650, and that is a built piece), or
a `desc` names its def (`ref`, compared with the raw id name). The hide (0x53f7c0) starts
a 10-quant countdown at +0x68 when the piece was visible (0x53f790 does the same for a
shown piece), after which the piece quant (0x540f60) turns its quant off unless 0x53fbd0
holds (the countdown runs only for pieces that are not broken, scaffold or vanishing); it
does not show it again. The piece quant also deletes pieces whose
building is gone.

**The mode is building state** (+0x81). The first building quant (0x546400) runs once,
from whichever of the quant 0x549820 (notify 9 of the Building notify 0x54b080; 0x54a2c0
is only a thunk to it), 0x548fc0 (notifies 0x47 and 0x50, a hit) or 0x548c40 (called by
the entity replacements 0x416a30 and 0x7219f0) first finds +0x80 set (only the ctor
0x546c90 sets it): at map load, and when a
bought building spawns. It picks static mode iff `has_static` and not `pct < 95` (asm
0x54671d: `fld 95; fcomp pct; test ah,0x41; je pieces`, so NaN is full), else pieces
mode. The quant switches to pieces mode
when the percent falls from at least 95 to below it with +0x81 set (inline loop at
0x549d49). Nothing switches back: 0x5446b0 is called only from 0x546400 and from
0x416a30 (when `99.9 < pct`), which replaces an entity by its nationality variant (it
logs "Replacing entity" to the console; callers 0x417550 and 0x5eb760). A building bought
in a session, or repaired after damage, keeps showing its parts; the static meshes are
only used for buildings that are whole when a map or save loads.

REA evidence: exe-decomp 0x53f980.c, 0x53f830.c, 0x53faa0.c, 0x53f7c0.c, 0x53f790.c,
0x5401d0.c, 0x540f60.c, 0x5446b0.c, 0x543910.c, 0x53fbd0.c, 0x535720.c, 0x535760.c,
0x535650.c, 0x535e20.c (the downlink must have a built BuildingPiece), 0x546400.c,
0x546c90.c, 0x549820.c, 0x54b080.c, 0x54a2c0.c (thunk), 0x416a30.c; 0x546400
instructions ev_42d91ff622d176f8d2e8b958273f04effa6eff9f47e0819b3868de69be2b9f76 (asm at
0x54671d); 0x540372 `fcomp [0x8917a0]`
ev_868ec09956d418bf4e3d8fdd1c5923e85eafe4ebd2f85117b710861e4031b6e5 and the following
`fnstsw; test ah,5; jp` ev_055d0e159b151d1ffd299da159da23e4c13e6ba48da97b4a45ee3e6321defade;
95.0 at 0x9b92c8 ev_db9cceae3267fa39c5dfc93ac5b4e20afc122f89e7f6402a92a69e4355695c7c;
xrefs of 0x5446b0 (0x417301, 0x54673b)
ev_d1a30b85c01703c86764678255ad29fc9e69c7d1c560af662a6b7c7dbf39aeb6; xrefs of 0x54a2c0
ev_477fdab8bdd852842c89b659d30f0f3204d3a1d5fd89230333247c48f0615ead.

## Construction and damage (traced)

0x546400 sorts the placed pieces (the building's ePlacer places) into sets: those of
levels up to `cur` (+0x9c), and of those the unbuilt (+0xa8), the built breakable intact
(+0x90) and the built breakable broken (+0x84); pieces of higher levels are kept apart.
It stores the percent in +0xc0 and clears in_build (+0x74) at 100 %.

**Rising** (0x547a30, percent up; `pct` new, `last` old). When the price +0xc4 is
negative (set by the ctor 0x546c90, a fall, and 0x5467f0 when Upgrades 0x53bcf0 starts
the next level) it becomes `f32((95 - last) / (unbuilt + broken))`, at least 1e-7
(0x897918). With `left(p) = trunc(f32((95 - p + price - 0.001f)
· (1 / price)))` (x87: the reciprocal of the price times the sum, rounded to f32 once),
at least 0 (0.001f at 0x880134, 95.0 at 0x8917a0), `left(last) - left(pct)`
pieces of the unbuilt and broken sets are built in order of world z, then entity id
(comparator 0x542c40; the id is entity +0xa8, m2native uses the map id). Building one
(0x53ffe0) sets built 1, broken 0 and vanishing on the old entity, and 0x549f80 spawns a
fresh copy at its place that 0x53f900 marks built and appearing (opacity 0.05, rising by
a quarter a second). The sum over many small steps equals one step, so a building has all
its parts at 95 % and the last 5 % is health only. At 100 % with in_build set, completion
(0x544420) makes the scaffolds of levels up to `cur` vanish (0x540dd0: opacity falls by a
third a second, then 0x53f8b0), clears in_build, raises event 0x6ad110 and applies the
upgrade slot (0x53b720). 0x547a30 has a fourth argument; every caller passes 0 except
0x416a30; with it set a price computed here uses 0 for `last`, and pieces are built
until the unbuilt and broken sets together hold `left(+0xc0)` pieces (asm 0x547e47).
**Falling** (0x5485c0). The price is reset to -1. With `n` = built breakable pieces
(intact and broken) and `kept(p) = trunc(max(p - 10, 0) / (85 / n))` (0x542c90; 10.0 at
0x8974d8, 85.0 at 0x88ed9c), `kept(last) - kept(pct)` intact breakable pieces break
(0x53fdb0: broken 1 and an impulse if shown, else deleted) in order of squared distance to
the hit point, then id (0x54dc20 with comparator 0x54bc00). The per-quant path passes no
hit point; then it is the building position raised by 1000, so the top parts go first.

REA evidence: exe-decomp 0x546400.c, 0x547a30.c, 0x5467f0.c, 0x53bcf0.c, 0x53ffe0.c,
0x549f80.c, 0x53f900.c, 0x544420.c, 0x540dd0.c, 0x53f8b0.c, 0x53b720.c, 0x5485c0.c,
0x53fdb0.c, 0x54dc20.c; set members from 0x546400 instructions
ev_42d91ff622d176f8d2e8b958273f04effa6eff9f47e0819b3868de69be2b9f76 (+0x84, +0x90, +0x9c,
+0xa8, higher levels +0xb4); 0x547a30 instructions
ev_c7c6f407670cf062de6f5fa2ba67845ef59b0740e6dd44ad7fbc00a525a59790; 0x542c90
instructions ev_7035aaade43746e2a9ec6309f2b60329d129c37cb700953b42ec93d6a67a67a2;
0x54bc00 instructions ev_8ea0b87636e281aaed2b94ebf0185ce83040ec18505e1c44e140f48ead0c475b
(nearest first); comparator 0x542c40 (not a Ghidra function, referenced only as data at
0x547c67 ev_3fc2c8e8a5757e67437f97f34d979d25d013503b45827b9c004eff67f91e915f) bytes
ev_2360b3c98488afbfa2dfcef0289fc3983b681d2b59436bab3182bdfc878df5e4 decoded by hand
(`z(a) - z(b) < 0`, equal z by the word at +0xa8); constants 1e-7
ev_1166580a4b69c4b798e17321f0b84c150eb618ac5b4e75719210766475891974, 0.001
ev_0bb7c5c842adb4f2f2a345e7ba600863ee056ebce7373ad5e7d4aaa0ca7f85fb, 95.0
ev_83921c6d8b08e3a59a0f08f55fe84949c900768d4cc676e0a2ca66c157535d0c, 10.0
ev_eff0d6d8542736019ad3e9d23da67d67fa7e38113cec8917cb0fe836bfe36cc3, 85.0
ev_77821ed91fa35c8b921d706c1666e0d5ac644ff8062b68d81ceef949b991bddd.

## Health at load (traced)

The Health loader (0x56d2e0) reads `{value_new {max M} {min m} {current V}}`; the store
(0x56ced0) writes `max` when it differs from the def, `min` above 1e-6 and `current` only
below the maximum. `{rpg_building}` takes the maximum from the RPG module (0x47f870, its
params' virtual +0x10) and sets the value to 10 % of it (a bought building). A missing
value is the maximum at the end of the load. In the 57 mission files 16 buildings store a
`{current}`, none of them with a `{max}`: the five houses and the tavern of pp12, the goblin archer
and minotaur guilds and the arch hero temple of the exp3 campaign, the two guard towers of
21_gasterbaters, the dragon lair of 41_vampire_persuit and the arch hero temple of
testing/heroes. All others start at their maximum.

The Building block of a map (`{extenders ID {"building" ...}}`, loader 0x548100) also
stores `in_build` (+0x74; 1 for ten of those sixteen, placed and not built up: their
stored percent is 10, 1 for the two towers),
`lastupdatedhealthpercent` (+0xc0, which the first quant overwrites with the current
percent) and `onepiecebuildhealthpercentprice` (+0xc4, kept, so the next rise uses the
stored price unless it is negative). A broken piece in a map lies where it fell: it has a
position and orientation of its own and no `{link}`.

REA evidence: exe-decomp 0x56d2e0.c (`rpg_building`: max from 0x47f870's object +0x18,
vtable +0x10, value max·0.1; with load flag 2 and no value, the value is set to the max
through 0x4c91f0 / 0x442f50), 0x56ced0.c, 0x47f870.c, 0x548100.c (`has_static` +0x13c,
`in_build` +0x74, `lastupdatedhealthpercent` +0xc0, `onepiecebuildhealthpercentprice`
+0xc4); key strings `min` 0x883568 and `max` 0x883584
ev_53b5cba5dd2653397536eef294d144a73c3f4ca70f7f7047319fa7121b20ff9b. The mission counts
are shipped data.

## Linked entities (traced)

`scene: eLinker::UpdatePosition` (0x1008b9f0) sets a linked entity's matrix to the world
matrix of the bone it hangs on **with row 1 negated** (its other branch aligns a
`handlebone`, a key no resource uses). Model roots carry the y mirror `orientation 1 0 0
0 -1 0 0 0 1` (`dummy01` of `castle.mdl`, `root_transformed` of `castle_l0.mdl`), so
without the negation a piece's vertices would pass through two mirrors, its own root's
and the building's; with it they pass through one, like any model placed on its own.
Composing the plain bone matrix (as m2native did before) gives pieces a determinant of +1,
mirrors them about their bones and turns their faces inside out under the fixed
D3DCULL_CCW of single-sided meshes: `render:` `ePolyMesh::Render` (0x10027cf0) sets
primitive flag bit 0 (+0x64) for a submesh whose flag word +0xa has bit 0 clear
(single-sided, inferred), and
`eLayer::RenderPrepare` (0x1004ee20) sets render state 22 (cull mode) to 3 (CCW) for bit
0, 2 (CW) for bit 1, else 1 (none). The static meshes lost their roofs and showed their
rafters.

REA evidence: scene-decomp 0x1008b9f0.c (`xEntity::eLinker::UpdatePosition`: the bone's
world matrix copied to entity +0x30, then +0x3c, +0x40, +0x44 negated); render-decomp
0x10027cf0.c, 0x1004ee20.c. That no resource uses `handlebone` and the model root
orientations are shipped data.

## In m2native

* `m2_world::pieces` holds the rule as plain functions for the renderer and, later, the
  simulation: `PieceKeys` (map over def over ctor), `PieceFlags::new` (level, scaffold),
  `BuildingState` (`first_quant`, `set_health`, `mode`), `drawn`, and the progression
  `rise` and `fall` (which carry the building's price +0xc4) and `complete`, with
  `piece_price`, `pieces_left`, `intact_kept`, `builds_before`, `breaks_before`.
  `m2_world::BuildingRecord` is the stored Building block.
* `m2-render` (`buildings.rs`) reads `has_static`, Upgrades, Health (`max`,
  `rpg_building`), the structure places and the `visialstatemanager` descs from building
  defs, the BuildingPiece keys and `{autostart}` from piece defs, and works out
  `PieceFlags::keep`; `scene.rs` applies the link mirror. `m2view --building-health PCT`
  moves every building to PCT from its map health (a broken piece built again shows as a
  copy on its bone, standing in for the one 0x549f80 spawns); `--construct PCT` builds
  every building afresh to PCT (pieces lying off their bones are left out, missing places
  filled). `M2VIEW_PIECES=<building id in hex>` prints the state and every piece.

## Open

* **Visual state effects at load** [U]. In static mode a torch piece stays only while
  the visual state manager hosts its fire. Whether the manager has created that entry when
  the building's first quant runs depends on the order in which the two extenders get the
  first quant (scene.dll's notify lists), not read here [unconfirmed]. m2native assumes the steady state
  (effects of the IDLE and NO_PEOPLE_INSIDE descs hosted, so `torch_base_castle` and
  `torch01_base_castle` stay). A capture would settle it: break at the first call of
  0x5446b0 after a map with a castle loads, and read the torch pieces' entity +0xb4 bit
  12 after it returns and the manager's entry list (+0x2c..+0x30) at entry.
* **Maximum health of base-game buildings** [U]. Every building def takes its maximum
  from `{rpg_building}`, but the base `rpg_params.xml` is a stub and no shipped table has
  rows for `castle`, `peasant_house1`, `tavern` and the other base buildings, so where
  their RPG maximum comes from is not known. For a `{current}` without a known maximum
  m2native takes the stored `lastupdatedhealthpercent` (pp12: 42.86 % for the houses,
  150 of 350, and 45.45 % for the tavern, 250 of 550), else 10 %.
* Transient looks are not drawn: falling broken pieces, fade-ins of built and appearing
  pieces, vanishing scaffolds.
* `--building-health` evaluates attach at the new percent. That is exact for pieces
  spawned since, but a static piece attached at load keeps its look; it only shows on
  the two buildings with static pieces and no `has_static` (`castle_pp1`,
  `guild_ice_mage`), whose static meshes attach shows below 95 % over the parts.
