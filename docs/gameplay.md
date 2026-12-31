# Gameplay

What heroes, monsters and citizens decide, how buildings are built, upgraded and hire, and how gold moves: the native `Game::` code in `Majesty2.exe`, reimplemented in `crates/m2-game`. The simulation underneath (tick, movement, pathfinding, combat, animation timing) is in [simulation.md](simulation.md); the class list is in [classes.md](classes.md) and the recovered `.def` field names per class are in [components.md](components.md).

## Conventions

- Same as simulation.md: **[O] observed** in disassembly or shipped data, with an address; **[I] inferred** from observed code but not seen directly or run; **[U] unknown**. Addresses without a module prefix are in `Majesty2.exe` (image base 0x400000).
- Numbers that come from the player's install (definitions, `.set` files, console scripts) are read at run time and are not repeated here beyond examples. Constants compiled into the exe are given with their address.
- **Checked against the running game:** the behaviour timers and motive counting (3.4, 3.6), task choice (4.1.3), target allure (5.2, 5.3), the flag and death prizes and GiveMoney (5.4.3, 7.4.4, 7.4.5), the per-area passage cost without a walker (2), the building piece direction (6.5), the place finder (6.11), Pay and building prices (7.2.2), duty, tax collection, the day counter and daily income (7.3, 8.5), protect and explore bounties (5.4.3), repairs, fire thresholds and upgrade starts (6.5, 6.7), hero hire cost and time, trade progress and spawn placement (6.18). Each such section says so; 8.0 lists the recordings and what they did not reach.
- **Checked twice against the asm:** the per-area passage cost (section 2), the behaviour first deadline and cadence (3.4), task evaluation, sorting and choice with the slot-16 skip (4.1.3), hero allure (5.2), the attack bounty amounts (5.4.3), building cost and daily income (7.2.2, 7.4.2) and the building health pipeline (6.5) were each read a second time by someone who had not written them; the corrections that came out of it are in the code and the text.
- **REA evidence sources.** "REA evidence" notes cite REA's decompile-all output by these short names (file `<addr>.c` per function); MCP and CLI results are cited by their full evidence id.

| Short name | Module | Manifest evidence id |
|---|---|---|
| exe-decomp | Majesty2.exe | ev_9aafb6b411f7bd09c1e4f4b31e51c855a5c83c6e4214b91b5f92cf9f66ac2f97 |
| scene-decomp | scene.dll | ev_8570f4d5734f65091e4a56311f34f23fad6d754f0884abd8d885754bd2ef4196 |

---

## 1. Console settings

- **Registration [O].** Majesty2.exe's static initializers build 189 `xSet::eAbstract` objects (constructor `xSet::eAbstract::eAbstract(name, type_info)`, imported from base.dll (`??0eAbstract@xSet@@QAE@PBDPBVtype_info@@@Z`, IAT 0x87ccb8 [O] MCP inspect_pe_imports ev_89853deeea24105509ebcb1c1d51bc0e4378bb2d496d3d9c0a080b6a0572aea1) and called through 0x87ccb8) and store each default right after the call. The value lives at object +0x2c; game code reads that global directly. Types by `type_info`: float 0x9afc68 (`.M`, 113), bool 0x9af180 (`._N`, 51), int 0x9af18c (`.H`, 25).
  - 166 of them are `m2*` settings; the others are camera (`cam_*`), video and `Behaviour_SafetyTimer` (0xabeddc, 5.0).
  - The full table with addresses and defaults is `m2_game::consts::SETTINGS`.
  - Two defaults are not constants: `debug_syncer` stores a zeroed register (false); `cam_invertMouseWheel` copies a byte from the imported global `invert_mouse_wheel` (pointer at 0x87cb80), whose start value lives in a DLL [unconfirmed; the table keeps false].
  - Ten more calls through 0x87ccb8 register string settings (`type_info` 0x9af198, `.?AVstring@@`): `m2RandomChestGoldFX`, `m2RandomChestItemsFX`, `cam_type`, `lastCampaignSaveName`, `lastSingleSaveName`, `m2AutoUpdateURL`, `m2AutoUpdateRequest`, `m2SleepTask_ApplyPerk`, `m2UnitUpgradeFx`, `m2HpBarsMode`. They are not in the table; script lines naming them are kept as raw text.
- **Start-up scripts [O data, I order].** `interface/cs/startup.con` and `m2startup.con` run console lines `name value` and `exec "file"` (`interface/cs/<file>.con`). Every gameplay change the shipped game makes is in `m2gameconst.con`; the other scripts set only camera, video, minimap and HP-bar settings. Script names that no `xSet` object matches (`m2TimeBetweenQuantCommands`, `m2QuantSmoothFactor`, `m2MagicPanelColor`, ...) are not named anywhere in exe-decomp, so they are registered outside the exe (network, colour or vector settings) [U].
- **Defaults versus shipped values** (from `m2gameconst.con`; everything not listed keeps its default):

| Setting | Value at | Type | Default | Shipped |
|---|---|---|---|---|
| m2LongDay | 0xad08f8 | f32 | 20 | 45 |
| m2LevelUpSpeed | 0xac05cc | f32 | 1 | 6 |
| m2Repair_Speed | 0xac8f2c | f32 | 1 | 45 |
| m2MagicRepair_Speed | 0xacb19c | f32 | 30 | 15 |
| m2Repair_DeltaMood | 0xacb16c | f32 | 50 | 20 |
| m2Radius_PresentPrize | 0xac4d24 | f32 | 10 | 17 |
| m2Economics_PercentTreasuresForDie | 0xac4d54 | f32 | 20 | 20 |
| m2PurchaseMovement_BuyingTime | 0xabf17c | f32 | 2 | 7.0 |
| m2Unit_DisappearanceTimeInBuilding | 0xabf1b4 | f32 | 1 | 0.5 |
| m2Mana_MinPercent | 0xacb658 | f32 | 30 | 33.333 |
| m2Health_MinPercent | 0xacb6e4 | f32 | 30 | 33.333 |
| m2GoSafetyBuildingMovement_DeleteTime | 0xac7d88 | f32 | 20 | 450.0 |
| m2HealEntity_PercentHealth | 0xac66f0 | f32 | 95 | 90.0 |
| m2UndergoTreatmentTask_PercentHealth | 0xac9c8c | f32 | 80 | 0 |
| m2ProtectFlag_GuardRadius | 0xac521c | f32 | 20 | 18 |
| m2ProtectFlag_ActivePeriod | 0xac054c | int | 2 | 5 |
| m2FearFlag_ActivePeriod | 0xac051c | int | 2 | 10 |
| m2FearFlag_EmissionPower | 0xacc464 | f32 | 0.2 | 0.1 |
| m2FearFlag_EmissionRadius | 0xacc494 | f32 | 12 | 20.0 |
| m2ExploreFlag_FogRadius | 0xac4d84 | f32 | 10 | 30.0 |
| m2ExploreFlag_ActivationRadius | 0xac4db4 | f32 | 10 | 10.0 |
| m2GoSafetyBuilding_OnDamage_Health | 0xac7b04 | f32 | 50 | 50.0 |
| m2BuildingCostChangeCoefficient | 0xac04c4 | f32 | 1 | 2.0 |
| m2BuildingsDistance | 0xabf310 | f32 | 1.5 | 0.8 |
| m2PursueTask_LimitTime | 0xac65dc | f32 | 20 | 10.0 |
| m2PartyGatherCost | 0xacca68 | f32 | 150 | 500.0 |
| m2PartyGatherRadius | 0xacca38 | f32 | 15 | 15.0 |
| m2ResurrectCostCoefficient_1 | 0xacc69c | f32 | 0.5 | 1 |
| m2ResurrectCostCoefficient_2 | 0xacc6cc | f32 | 0.5 | 0.5 |
| m2UpgradeCostCoefficient_1 | 0xabfad4 | f32 | 0.5 | 1 |
| m2UpgradeCostCoefficient_2 | 0xabfb04 | f32 | 0.5 | 0.2 |
| m2LordCostCoefficient_1 | 0xac0780 | f32 | 0.5 | 1 |
| m2LordCostCoefficient_2 | 0xac07b0 | f32 | 0.5 | 0.5 |
| m2SleepTask_StandTime | 0xac9a14 | f32 | 2 | 2.0 |
| m2SleepTask_SleepTime | 0xac9a44 | f32 | 10 | 220 |
| m2UnitUpgradeDelay | 0xacba5c | f32 | 1 | 0.5 |
| m2DefaultUpgradedUnitTreasures | 0xacb5c4 | f32 | 100 | 600 |
| m2StatueAllure | 0xabf098 | f32 | 1.2 | 1.5 |
| m2Building_CanBeAttacked | 0xacb1cc | f32 | 30 | 12.0 |
| m2WaypointBoldTask_InternalRadius | 0xac9fc4 | f32 | 15 | 15 |
| m2WaypointBoldTask_ExternalRadius | 0xac9f94 | f32 | 20 | 20 |
| m2TargetManager_maxHeroLevel | 0xabf13c | int | 20 | 20 |
| m2BuildingSOS | 0xacb07c | f32 | 50 | 50 |
| m2BuildingSOSTime | 0xacb0ac | f32 | 20 | 12 |
| m2BuildingSOSCounter | 0xacb0dc | int | 2 | 2 |
| m2SpecialBuildingZoneWidening | 0xabf370 | f32 | 1 | 1.4 |
| m2RandomizerNearRadius | 0xa0e9fc | f32 | 0 | 30 |
| m2RandomizerFarRadius | 0xa0ea2c | f32 | 1 | 60 |
| m2SuperRandomizerMinValue | 0xa0ea5c | int | 1 | 0 |
| m2SuperRandomizerMaxValue | 0xa0ea8c | int | 1 | 5 |
| m2SuperRandomizerNearRadius | 0xa0eabc | f32 | 1 | 10 |
| m2SuperRandomizerFarRadius | 0xa0eaec | f32 | 1 | 200 |
| m2ZonesRandomizerNearRadius | 0xa0eb1c | f32 | 1 | 10 |
| m2ZonesRandomizerFarRadius | 0xa0eb4c | f32 | 1 | 200 |
| m2ChestRandomGold | 0xa0ee28 | int | 0 | 100 |
| m2RandomChestArmour1Possibility | 0xa0ef24 | int | 50 | 50 |
| m2RandomChestArmour2Possibility | 0xa0ef54 | int | 30 | 30 |
| m2RandomChestArmour3Possibility | 0xa0ef84 | int | 20 | 20 |
| m2RandomChestWeapon1Possibility | 0xa0efe4 | int | 50 | 50 |
| m2RandomChestWeapon2Possibility | 0xa0f014 | int | 30 | 30 |
| m2RandomChestWeapon3Possibility | 0xa0f044 | int | 20 | 20 |
| m2RandomChestWeaponPossibility | 0xa0efb4 | int | 10 | 10 |
| m2RandomChestArmourPossibility | 0xa0eef4 | int | 10 | 10 |
| m2RandomChestElixirPossibility | 0xa0f074 | int | 30 | 30 |
| m2RandomChestPotionPossibility | 0xa0f0a4 | int | 30 | 43 |
| m2RandomChestArtefactPossibility | 0xa0f0d4 | int | 20 | 7 |

- A float setting is parsed as a decimal and stored as f32 (`m2Health_MinPercent` 33.333 → 33.33300018) [I: the console's parser was not traced; decimal to f64 to f32 could differ from a direct decimal-to-f32 conversion only for halfway cases].

REA evidence: MCP xrefs ev_287592cdf9a785fa2d9e82e8e5459719bfde9e0db3aafe7030f89b2274e2ec4e (199 call sites of 0x87ccb8, 0x855cd4..0x872774); read_bytes ev_bd90a37a2b6aacbb872f8d62f80f54922f6ae81d4391223110d1446280e20d2b (initializers 0x855c80..0x872800) and ev_3c72d879ebf18a80121fcc1451cc1c69d517776e1ce470370cc05c572543842b (names and float constants 0x87ff70..0x8bbe00); each site is `push type_info; push name; mov ecx, object; call [0x87ccb8]` followed by the default store to object+0x2c (`mov m32/m8, imm`, or `fldz`/`fld1`/`fld m32` then `fstp`), shapes checked with inspect_native_instruction ev_8b527b306fc7c7b0248cde015729cf02c55a1d01b0e64539c5c9806d0344f70e (0x85629a), ev_dc91c80aa7f022734102148a8e5deae4197dc77afcd0d4db1725bf3619e92500 (0x855d80), ev_b311d9ed639e7ce4f1a16994125c193228660d13c5457311074a25ca2c5a1ec5 / ev_827408195e92af4c92c96a573a57a0df4ebb086d3c47d4121b27005aa9dcad09 / ev_1f35e0c29d40553cc36ecbb16760cdce908fb23fe7dc61a231de05da9371d5f3 (0x85ea15/1b/37), ev_112061833378cea62b33fdb9f6e85758c5cd08c9be921153aed6c80253fbdddd (0x87cb80; its other reader 0x4cbfb0 in exe-decomp writes `invert_mouse_wheel`); type descriptors read_bytes ev_f248836b474460abad2664870e81040c15db77f4ec4db5a224222d4273734207, ev_26aefb50c8b205e1ece478ce9bcdffbe42e5d092fc373e6aa2598a903ec6906d; string settings in exe-decomp all.c. All 189 rows of `consts::SETTINGS` (name, value address, init address, type, default) match, so every row of the table above is confirmed.

## 2. Entity areas (pather input)

The pather's cost walks (`m2_sim::cost`) take the cost of other entities' areas met on each step as an input. That cost comes from the entities, so it lives here (`m2_game::passage`, `m2_game::defs::zones`).

- **Definition data [O data].** An entity's `zones` extender node gives `ObstacleID "class"`, `Collider "name"` and `body {proper ...}{permit ...}` (which volumes are its own). Shipped: 5,391 defs have one `zones` node, 142 buildings a second one holding only `Collider "can_stir"`, one def three. Obstacle classes: destructable 5,183 defs, fly_over 183, no_pass 1; `set/obstacles.set` numbers them nothing 0, fly_over 1, destructable 2, no_pass 3 (`xPather::eObstacleDescriptors` ctor scene 0x10101570 reads the file; `ObstacleId` 0x10101520 maps an unknown name to 0xFF). Each pass-ability profile (`set/pp_profiles.set` `Obstacles`) prices every class (m2_sim::pather::Profile).
- **Colliders [O data].** `set/colliders.set` entries name a `colliderId` tag and `collideWith` tags (default: id default, collides with destroyer and default; destroyer: tree and default; can_stir: bush; stirable: id bush, collides with can_stir; tree; nothing).
- **Per area, `xPather::PassageCost(eHandle, eArea)` (scene 0x100ee9f0) [O]:** the area's owner is `eArea+8`, its class `eArea+0x18`; the handle holds the walker entity (+0), profile (+4), flags (+9, bit 0 = count blockers) and an ignore mask (+0xa). In order:
  1. The walker's own areas and class 0xFF cost 0.
  2. With both a walker and an owner: an owner linked under the walker (`xEntity::Uplink` 0x1008bcf0) costs 0. If the owner is a unit (entity +0xb7 bit 0):
     - not stationary (`xEntity::Stationary` 0x1005dec0: zones extender +0xdf bit 4) and `(dz² + dy²) + dx² >= 0.5²` (positions +0x54..+0x5c, x87 order; 0.5 at 0x101aed3c): cost 0;
     - the walker's collider mask (zones +0xc0, +8, 64 bits) contains the owner's collider id (zones +0xc0, +0x28) (test 0x10056260) and `Relation(owner player, walker player) != 2`: cost 0. `Relation` (0x100c1f90 → `ePlayers::DiplomacyGet` 0x100c2600) is 2 for the same player, else the diplomacy matrix entry `[walker][owner]` for ids below 18, else 0.
  3. With the class's descriptor flags (+0x1c): a hit in the handle's ignore mask costs 0; with blockers counted, a hit in the profile's blocker mask (+0xc) costs 100000. Shipped obstacles.set gives no flags, so neither applies [O data].
  4. Otherwise `eProfile::ObstacleCost` (0x1005f2a0): the profile's cost for the class, 100000 past the end of its table.
- **Sum over the met areas (scene 0x100eeb30) [O]:** last area first; the running total is kept as f32, but the compare with 100000 uses the unrounded sum, and the function returns the unrounded last sum (left in st0). At 100000 or more it returns exactly 100000 and, if asked, records the blockage (`{1, owner}`).
- **Checked at run time** (8.0, `tests/oracle_areas.rs`): 1,485 area costs and 148,514 sums recorded on single_01 match `passage::area_cost` and `areas_cost` to the bit, blockages included. Every recorded call had no walker entity (handle +0 = 0) and a class the profile prices, so the walker rules of step 2 and the class flags of step 3 were not reached.
- [I] The collider mask test is implemented by tag name (a collider "collides with" another if its `collideWith` tags contain the other's `colliderId`); the tag-to-bit numbering was not traced.
- [U] Which entities set +0xb7 bit 0 and the zones +0xdf bit 4 (stationary); both are inputs.

REA evidence: scene-decomp 0x100ee9f0.c (owner +8, class +0x18, handle +0/+4/+9/+0xa, +0xb7, positions +0x54..+0x5c, zones +0xc0 via 0x10056700, descriptor +0x1c, profile +0xc), 0x100eeb30.c, 0x1008bcf0.c, 0x1005dec0.c (+0xdf & 0x10), 0x10056260.c, 0x100c1f90.c, 0x100c2600.c (same → 2, ids < 0x12, matrix +0x24 with row length +0x2c), 0x1005f2a0.c, 0x10101520.c (unknown → 0xFF), 0x10101570.c (`/set/obstacles.set`); REA CLI read-bytes ev_3d0d0afac02494080a32bda4cfd4e5d9ba6ae0a15fd57aa654b5d123e18a7b57 (0x101aed3c = 0x3f000000, 0.5); REA CLI instructions ev_5193931b4156fb0a2581bee600ed89213615c8b5b0fd1cc68ef6b9d89aac87d5 (0x100eeb30: `fadd`/`fst float` running total, `fcom` against 100000 on the unrounded st0, `fstp st1` returning 100000).

## 3. Behaviours and motivation

Traced from Majesty2.exe (MSVC8, x86). Code: `m2_game::behaviour`. Tags: **[O]** observed in
the asm/decompile, **[I]** inferred (strong unless said otherwise), **[U]**
unknown. Numbers from `.def`/`.set` files are read from the install at run
time; only exe constants appear here, with their addresses.

Numerics follow docs/simulation.md: the x87 runs at 53-bit precision, so an
f64 evaluation in the exe's exact operation order is bit-exact; `fstp
dword` rounds to f32; `fistp` truncates (RC = chop). The synced generator is
`xRnd::randomizer` (IAT 0x87d0d0; `*(*0x87d0d0)` = state, `+4` = counter).
A "draw" below means one `next_raw`, `r = state >> 8` (24 bits) and usually
`u = r · 2⁻²⁴` (f32 constant 0x33800000 at 0x88cdb8).

REA evidence: inspect_native_instruction ev_195385773a91829b84c97dacc7e34644c6e4e12d543ce84d5805ea7fcba7ab78 (0x4b6ab2 in 0x4b6980: `mov eax,[0x87d0d0]`); exe-decomp 0x4b68a0.c, 0x4b6980.c (`randomizer_exref`: counter `+4` incremented, `state·0x7ff8a3ed + 0x2aa01d31`, `>> 8`); read_bytes ev_3c72d879ebf18a80121fcc1451cc1c69d517776e1ce470370cc05c572543842b (0x88cdb8 = 0x33800000).

### 3.1 Objects

#### 3.1.1 `Game::AI::Behaviour` (base extender)

vt 0x88d554, ctor 0x4b4c10, OnNotify 0x4b6980, def reader 0x4b4550. The
base part is 0x90 bytes (GuardBehaviour adds nothing). [O]

| Off | Type | Field | Notes |
|---|---|---|---|
| +0x1c | Task* | current task | TaskManager scope |
| +0x28 | Order* | golem order | executed by 0x4b4e40, then deleted |
| +0x2c | i32 | lock | def `lock`; see §3.3 step 2 |
| +0x30 | u8 | is_start | def `is_start` / `isstart`; first quant done |
| +0x31 | u8 | is_force | def `is_force`; run the next update now |
| +0x32 | u8 | is_dummy | def `is_dummy`; a dummy guard never reacts |
| +0x33 | u8 | is_attack_mode | set/cleared by AttackEntityTask (0x4b3d00 / 0x4b3e30) |
| +0x34 | u8 | is_safety_mode | fleeing to a safe building |
| +0x35 | u8 | is_lock_safety_mode | set by Disable 0x4b3620, cleared by Enable 0x4b38b0; blocks enter/leave safety |
| +0x36 | u8 | use_speed_elixir | def key present → 1; its readers are task code [U] |
| +0x38 | link | attack_target | |
| +0x40 | u32 ms | safety_timer | 0 = none |
| +0x44 | u32 ms | updatetimer | next update deadline, 0 = none |
| +0x48 | Periodic | elixir check | period UseElixirPeriod |
| +0x4c | Periodic | safety-exit check | period 0.8 s |
| +0x50 | Periodic | hero ask | jittered HeroAskPeriod |
| +0x58 | group*[2] | strategy groups | index = strategy id; null → "Strategy … not found" |
| +0x60 | i32 | new_strategy | 0 golem, 1 everyday, 2 none |
| +0x64 | i32 | current_strategy | same ids |
| +0x68 | link | fighter | who to react to while a task holds the reaction |
| +0x74 | string | label | last task label sent to the panel |

Def keys read by 0x4b4550 [O]: `order`, `lock`, `is_start`, `isstart`,
`is_force`, `is_dummy`, `is_attack_mode`, `is_safety_mode`,
`is_lock_safety_mode` (bools), `use_speed_elixir` (presence),
`safety_timer` and `updatetimer` (seconds; loaded as now + trunc(s·1000)
via 0x4b97d0, 0 stays 0), `current_task`, `new_strategy`,
`current_strategy`, `fighter`, `attack_target`. Skipped: `is_lock`,
`is_timid`, `path_name`, `buypotions`, `currentmotive`,
`motivationinfluence`. Shipped defs only use `lock`, `is_dummy`,
`use_speed_elixir`, and the class keys below; the rest are save-game keys
[I].

Virtual slots used here (vt offsets) [O]: +0x30 GetPartyId, +0x40
StartWork(prev), +0x44 StartRelaxation(prev), +0x48 GoSafetyBuilding
dynamic params, +0x4c notify-7 hook, +0x50 PostInit, +0x54 notify-0x4b hook,
+0x58 React(reason, e), +0x5c SetPartyId, +0x60 SetPartyRank.

#### 3.1.2 Subclasses [O]

| Class (component) | vt | Size | Own fields | Reader |
|---|---|---|---|---|
| HeroBehaviour | 0x890c6c | 0x244 | +0x228 party_id, +0x22c party_rank (−1), +0x230 crazy_factor (−1.0), +0x238 ChooseBest list | 0x4e6780 |
| HeroMonsterBehaviour | 0x890ae4 | | | |
| PeasantBehaviour | 0x890994 | 0xb4 | +0xa4 smart, +0xa8 GoSafety dynamic params | |
| TaxerBehaviour | 0x8906d4 | 0xa8 | +0xa4 smart | |
| GuardBehaviour | 0x890e94 | 0x90 | (`secperiod`, `timernewguardpoint` are matched and skipped with `SkipBlock`, never stored [O, corrected]: 0x4e84e0 calls only eReader::Token, string ==, SkipBlock; MCP procedure_callees ev_e4f45d830a3f79e58202d7222fbe1d60e9ef93b134c07935d1874b814e30a44a; the port already ignores them) | 0x4e84e0 |
| GuardTowerBehaviour | 0x890da4 | 0x94 | +0x90 can_attack | |
| CaravanBehaviour | 0x890fac | 0x90 | | |
| SecurityGuardMonsterBehaviour | 0x890884 | 0x90 | | |

Shipped component counts (Expansion 3 install): HeroBehaviour 31,
HeroMonsterBehaviour 79 (61 with nodes, 18 empty), PeasantBehaviour 5,
TaxerBehaviour 2, GuardBehaviour 3, GuardTowerBehaviour 12,
CaravanBehaviour 5, SecurityGuardMonsterBehaviour 0 (only in the unused
template guard_monster_default.inc). `use_speed_elixir`: hero_mage,
hero_rogue, hero_warrior, mks_hero_goblin_spear, mks_hero_lich,
mks_hero_ratman, mks_hero_ratman_paladin. `crazy_factor 0.2`: six heroes
(darkpriest, dwarf, elf, high_darkpriest, high_paladin, paladin); the rest
keep −1. The templates `properties/units/behaviour/*.inc` are not included
by any def.

#### 3.1.3 `Game::AI::Motivator`

vt 0x891990, 0x64 bytes, ctor 0x4f1040, reader 0x4f0a60, OnNotify
0x4f13d0. Motive ids: 0 work, 1 relaxation (2 = none). [O]

| Off | Type | Field | Ctor |
|---|---|---|---|
| +0x18 | i32 | current motive | 0 |
| +0x1c | i32 | previous motive | 2 |
| +0x20 | i32[2] | max_tasks | 0 (≤ 0: never counts) |
| +0x28 | i32[2] | task counters | 0 |
| +0x30 | ValueBounds[2] | motive values (0x14 each) | value 0, min 0, max 100, use_min/use_max 1 |
| +0x58 | u8[2] | refresh flags | 1 |
| +0x5c | f32[2] | change factors | 1.0 |

`ValueBounds<float>` (vt 0x8859f8): +4 value, +8 min, +0xc max, +0x10
use_min, +0x11 use_max. Set (0x442f50): lo = use_min ? min : v, hi =
use_max ? max : v; result lo if v < lo, v if v ≤ hi, else hi. [O]

Def keys: `current_motive`, `previous_motive`, `max_tasks`,
`task_counters`, `source_motives` (value/min/max/usemin/usemax),
`update_motives`, `change_factors`, each keyed by motive name. Lookup
0x423260 returns the map's end node for an unknown name (undefined
behaviour in the exe); the `max_tasks` loop does not skip `safety`, the
other loops do [O]. Shipped: 40 Motivator components.

#### 3.1.4 `Game::AI::MotivationModifierExtender`

vt 0x8918a8, 0x2c bytes, ctor 0x4f0140, reader 0x4f02c0, OnNotify
0x4effe0. +0x18 isentitydie (death notifies 0x4d/0x50 set it, revive 0x4e
clears it); +0x20 vector of modifiers in load order. An unknown class
name raises EClassNotFound; `General_BehaviourInfluence` (only in the
templates) is not a class in the exe. [O]

| Modifier | Fields | Enter | Leave check |
|---|---|---|---|
| HealthReflex (factory 0x4efcd0) | +0x14 health_percent | 0x4ef9e0 | 0x4ef9b0: hp% ≥ 95.0 (f32 at 0x8917a0); NaN → no |
| SafetyReflex | | 0x4ee120 | 0x4ee060: is_safe |
| SafetyMotivationModifier_Health | falldowncoefficient, risecoefficient | none | 0x40a770: always false |
| SafetyMotivationModifier_SafetyField | (two coefficients) | none | 0x40a770: always false |

Leave is allowed (0x4eff80) only when every modifier's check passes [O],
so a def with an SMM modifier could never leave by the exit timer [O]: the only caller of 0x4eff80 is the Behaviour tick 0x4b63f0, on the timer path (`+0x34` set, deadline `+0x40 <= current`, 0.8 draw), and an SMM check (0x40a770) is always false (MCP procedure_callers ev_85735fec204ad103e3146b85beb69118b281eda414481c5d39225501884c9aac). The HealthReflex ctor
0x4ef760 does not initialise health_percent [U: defs without the key
read garbage; every shipped HealthReflex has it]. Shipped: 38
MotivationModifier components; (health_percent, has SafetyReflex)
histogram: (0,F) 3, (5,T) 3, (10,T) 4, (15,T) 1, (20,F) 3, (20,T) 18,
(30,T) 1, (35,T) 2, (50,T) 2, (70,F) 1.

HealthReflex enter (0x4ef9e0, event 0x6ad122 whose entity is the owner):
game mode, hp% ≤ health_percent (`test ah,0x41`), not in safety mode,
alive, not inside a building (Unit +0x20), party id −1 → enter safety.
SafetyReflex enter (0x4ee120, event 0x6ad096 "safety field updated", sent
by 0x501160): owner check, game mode, !is_safe, not in safety mode, alive,
not inside a building, party −1 → enter safety. is_safe is targets scope
(SafetyField/SafetyEmitter). [O]

Port (`World::is_safe`, world/quest.rs): is_safe 0x4ee060 is the kingdom's
field at the unit plus its own emitter power (plus level for heroes) ≥ 0;
the SafetyReflex runs only in the quant whose field poll rebuilt the field
(event 0x6ad096), and HealthReflex, GoSafetyBuilding's stay and the
behaviour port's `is_safe` read the same query. The sensed enemy a unit
reacts to is the AttackEntity choice over the sensor's enemy list in allure
order (`ability::attack_target`), not the nearest. [O]

GoSafetyBuilding candidates 0x512bc0 ask for no enemy: a peasant's offer is its
home (0x429480 +0x58), the castle with `to_castle`, anyone else's the
GoSafetyBuildingTestFunctor buildings (MCP procedure_pseudo_code
ev_7d17ecc9…) [O]. So an idle peasant or taxer waits inside until its exit
condition holds [R record_town.js single_02 30740 / 45888: 62-80 % of the
peasants' seconds are inside from the first minute]. IsDone 0x514450 does
not ask the exit condition while the behaviour is in safety mode (+0x34)
(ev_3e8579c6…) [O]. A homeless peasant's GoSafetyBuilding {1, 0} (0x4e48f0)
has no exit condition, and IsDone then asks the sensor test 0x514050
[O; the port models it as "no enemy within 12 m" (I)].

#### 3.1.5 Behaviour properties

`.sleep_in_guild` (reader 0x513cb0; 31 components, exactly the heroes),
`.emotiocons` (EmotionsManager 0x4ed9b0, 33, cosmetic), `.citizen_options`
(0x63ff30/0x63fc10, 4: icon, localize, hide_for_enemies, entityes). Loaded
and typed; their consumers (SleepTask, the UI) are outside this scope.
`set/caravans.set` (0x4e87e0): 20 rows (dist, money), read +8 then +4 [O].

REA evidence (3.1): vtables by RTTI, read_bytes ev_3c72d879ebf18a80121fcc1451cc1c69d517776e1ce470370cc05c572543842b (locator pointer before each vtable), ev_9bba6aad3f7c3c9f051591fc033d62bf6a69d3505bb8a182957aaae6d364050d and ev_b6dc468a65f4c6868063b8cb10f828554bc86ef3a74d6fdd196ca17c302b1f6c (locators, offset 0), ev_d67ff2d41d109b612e4c286b4e6c3e0e444502d91c93db04a43a99beba878ec1 (type names): all twelve vtable addresses above name the stated class (0x8859f8 is `Utility::ValueBounds<float>`). Bodies read in exe-decomp: 0x4b4c10.c (vftable, +0x48/+0x4c/+0x50, handlers 0x6ad121/0x6ad122), 0x4f1040.c (+0x18 = 0, +0x1c = 2, bounds at +0x30 step 0x14, max 100, +0x58 = 1, +0x5c = 1.0), 0x442f50.c, 0x4ef9b0.c (`95.0 <= hp%`), 0x4ef9e0.c (event 0x6ad122), 0x4ee120.c (event 0x6ad096), 0x501160.c (sends 0x6ad095 and 0x6ad096), 0x4e87e0.c (reads +8 then +4). The other functions named in 3.1 exist as entries in exe-decomp; their bodies were not re-read in this pass. The factories' `operator_new` sizes 0x244, 0xb4, 0xa8, 0x94, 0x90 appear in exe-decomp all.c, but which factory builds which class was not traced [unconfirmed: class sizes]. Component counts and def keys in shipped files are data.

### 3.2 Console settings

Value addresses are the f32/byte the code reads. `.con` = the shipped
console file's value when it overrides the default.

| Setting | Value at | Default | .con |
|---|---|---|---|
| m2Behaviour_UpdatePeriod | 0xabed1c | 0.1 | |
| m2Behaviour_UpdateFrequency | 0xabed4c | 1.0 | |
| m2Behaviour_UseElixirPeriod | 0xabed7c | 10 | |
| m2Behaviour_HeroAskPeriod | 0xabedac | 30 | |
| Behaviour_SafetyTimer | 0xabeddc | 5 | |
| m2AIFix1 (byte) | 0xabee0c | 1 | |
| m2Health_MinPercent | 0xacb6e4 | 30 | 33.333 |
| m2Mana_MinPercent | 0xacb658 | 30 | 33.333 |
| m2GoSafetyBuilding_OnDamage_Health | 0xac7b04 | 50 | 50 |
| m2BuildingSOS (buildings) | 0xacb07c | 50 | 50 |
| m2BuildingSOSTime (buildings) | 0xacb0ac | 20 | 12 |
| m2BuildingSOSCounter (buildings) | 0xacb0dc | 2 | 2 |

Compiled constants: hit-ask threshold 60.0 (0x8817dc), HealthReflex leave
95.0 (0x8917a0), safety-exit period 0.8, first-deadline constants 4.0
(0x882d88), 0x33666666 (0x88d7c8), 0x3f666666 (0x88ba54), 1.5 (0x883334),
React attack weight 100.0, RandomWalk ranges (hero 10–15, peasant/taxer
20–25), tower Waiting 0.8, taxer Waiting 2.0 (0x40000000). [O]

REA evidence (3.2): the setting rows match `consts::SETTINGS`, checked against the initializers (section 1 evidence); readers in exe-decomp 0x4b68a0.c (0xabed4c, 0xabee0c, 0xabed1c), 0x4b6980.c (0xabed1c, 0xabed7c), 0x4b63f0.c (0xabedac), 0x56d110.c (0xacb6e4), 0x569360.c (0xacb658), 0x512b70.c (0xac7b04), 0x54b080.c (0xacb07c, 0xacb0dc); 0xabeddc is read at 0x4b63c6 inside 0x4b6290 and 0xacb0ac at 0x54b4db (MCP xrefs ev_07abf69033b610f4ee07ad1c14449e0515e7696e04a742c9fa31ad9671ec98e4, ev_788ac93ae3830901430f89134d2ec0273902a95c2f061d01bbd82d451e2a89cd). Constants by read_bytes ev_3c72d879ebf18a80121fcc1451cc1c69d517776e1ce470370cc05c572543842b: 0x8817dc = 60.0, 0x8917a0 = 95.0, 0x882d88 = 4.0, 0x88d7c8 = 0x33666666, 0x88ba54 = 0x3f666666, 0x883334 = 1.5; 0.8 is `0x3f4ccccd` in 0x4b63f0.c and 60.0 is the hit-ask literal in 0x4b6980.c. React weight 100.0 is `0x42c80000` passed to 0x4b91c0 in 0x4e5ee0.c; RandomWalk (15, 10) in 0x4e5e30.c and (25, 20) in 0x4e44c0.c; Waiting `0x3f4ccccd` in 0x4e7be0.c and `0x40000000` in 0x4e3560.c.

### 3.3 The quant (notify 9, 0x4b69e6)

Quant notifications reach the behaviour only while they are enabled:
Disable (0x4b3620) turns them off and Enable (0x4b38b0) back on, so a
disabled behaviour (tower part included) does nothing per quant [O]. The
caller of `Behaviour::on_quant` must honour `UnitPort::quant_enabled`.

1. Return unless the owner is alive (Death flag, 0x461850) and the scene
   is in game mode (`eScene +0x504`). [O]
2. Lock (+0x2c ≠ 0): unless bit 0 is set and 0x44a180(owner) is non-null
   with its +0x18 zero, return. Otherwise clear bit 0; if the lock is now
   0 run Enable 0x4b38b0 (+0x35 = 0, quant notifications on, rejoin the
   party); then, if the owner has a Unit extender (0x415590), Unit
   0x716950; then **continue** with this quant. [O] The
   meaning of 0x44a180 is [U].
3. First quant (!+0x30): if a strategy is requested, stop the task and
   switch (0x4b5870); else if none is current, request everyday
   (0x4b6100(1)). Set +0x30, then **draw 1**: the first deadline
   (§3.4.1). No early return. [O]
4. Elixir Periodic +0x48 (period UseElixirPeriod; its first poll draws a
   random start, **draw 2** on the first quant): on fire, when the motive
   is work (0x4f0ff0; work without a Motivator), drink the first usable
   elixir of type 3, 4, 5 or 7 (0x4b3fe0). [O]
5. Cadence 0x4b68a0 (§3.4.2): **draw 3** when due or forced, then the
   update. [O]
6. Subclass OnNotify: only GuardTower (0x4e7d80) adds quant work, and it
   runs even when the base returned early: if the tower's Death extender
   is alive (+0x18) and 0x544290(building) is false → +0x90 = 1, else stop
   the task and +0x90 = 0. [O]

The Motivator's own quant handler (0x4f13d0) also runs 0x4f1220 each quant
while alive in game mode (§3.6). [O]

REA evidence (3.3): exe-decomp 0x4b6980.c, case 9 (0x4b69e6 lies inside it per the index): alive 0x461850 and game mode `+0x504`; lock +0x2c bit 0, 0x44a180(owner) +0x18, clear bit, Enable 0x4b38b0 at 0, then 0x716950 (called only when the owner's Unit extender, 0x415590, exists); first quant +0x30, +0x60/+0x64, 0x4b5870, 0x4b6100(1), draw and 0x420760; Periodic poll with UseElixirPeriod, motive 0x4f0ff0 = 0 → 0x4b3fe0; then 0x4b68a0. 0x4e7d80, 0x544290, 0x4f13d0 and 0x4f1220 exist in exe-decomp; 0x4e7d80 and 0x4f13d0 were not re-read [unconfirmed: step 6 and the Motivator quant].

### 3.4 Timers and formulas

#### 3.4.1 First deadline (0x4b6aac–0x4b6b13) [O]

**Checked at run time** (8.0): 45 first deadlines match, the delay bits and the deadline.

With P = UpdatePeriod (f32) and A = P·4.0, all in f64:

    secs = f32( ((r · (A − (−A))) · c₁ + (−A) · c₂) + A · 1.5 )
    c₁ = f32 0x33666666 (≈ 0.9·2⁻²⁴), c₂ = f32 0x3f666666 (0.9f)
    +0x44 = now + trunc(secs · 1000)          (0x420760)

At P = 0.1f: r = 0 → 0x3e75c290 (240 ms), r = 2²³ → 0x3f19999a (600 ms),
r = 2²⁴−1 → 0x3f75c28f (959 ms). `num::first_update_secs`.

#### 3.4.2 Cadence (0x4b68a0) [O]

**Checked at run time** (8.0): 57,421 gates, draws and next deadlines match (speed 1, UpdateFrequency 1.0).

- Skip unless +0x31, or +0x44 ≠ 0 and now ≥ +0x44 (u32 compare, `jb`).
- Draw; pass when u ≤ UpdateFrequency (f64 compare against the f32,
  `test ah,0x41; jp`; NaN fails). A failed draw leaves the deadline and
  +0x31 unchanged, so the next quant draws again.
- Pass: +0x31 = 0; update 0x4b6780 (§3.5.3); then
  `+0x44 = now − trunc((k·P)·(−1000))`, k = eQuantControl::Speed() (the
  global scene speed) when m2AIFix1 is set, else 1. Equivalent to now +
  trunc(k·P·1000) with that product order. `num::update_delay_ms`.

#### 3.4.3 Hero ask period (0x4b63fe) [O]

**Checked at run time** (8.0): 57,421 periods and 57,376 ask-timer deadlines match.

Every everyday update draws: `period = f32((r · 2⁻²⁵ + 1) · HeroAskPeriod)`
(30–45 s at the default; 45.0 itself is reached after rounding). The ask
Periodic +0x50 is polled with that period (first poll: random start, one
more draw). `num::ask_period`.

#### 3.4.4 Compared with `m2_sim::timers::BehaviourCadence`

1. The first delay is computed as above, not as `(0.24 + 0.72u) as f32`:
   the bits differ for some r, e.g. r = 0 gives 0x3e75c290 (240 ms) in the
   exe and 0x3e75c28f (239 ms) naive. [O, tested]
2. The first quant does not return after drawing: it continues to the
   elixir poll and the cadence check (which does not fire unless +0x31 is
   set, because the deadline is ≥ 240 ms away). [O]
3. The elixir Periodic is polled on every quant before the cadence; its
   first poll draws (draw 2 of the first quant). [O]
4. Before the first draw the first quant may request/switch strategies
   (no draws there, but a Motivator refresh change). [O]
5. The period is the f32 setting 0.1f, multiplied by the speed in f64:
   at speed 0.11f the exe waits 11 ms where f64 0.1 gives 10. [O, tested]
6. The speed factor is the scene speed, and only when m2AIFix1 = 1. [O]
7. Gating: lock, alive and game mode come first; a locked behaviour does
   not draw. [O]
8. Missing from it: the everyday ask draw (every update), the ask and
   safety-exit Periodics, and the draws inside tasks and StartWork. [O]

m2-sim's cadence now follows points 1, 2, 3, 5 and 6 (`timers.rs`: the exact first deadline, no stop after it, the elixir poll in between, the f32 period, the scene speed under `m2AIFix1`, which is on by default). Points 4, 7 and 8 belong to the whole quant, `Behaviour::on_quant`.

REA evidence (3.4): exe-decomp 0x4b6980.c (0x4b6aac..0x4b6b13 inside it: `P·4.0`, `·1.5`, `·0.9`, `·5.364418e-08` = 0x33666666, then 0x420760), 0x4b68a0.c (gate on +0x31 / +0x44 against now, `u ≤ UpdateFrequency`, +0x31 = 0, 0x4b6780, speed under 0xabee0c, `now − trunc(k·P·−1000)`), 0x4b63f0.c (0x4b63fe inside it: `(r·2.9802322e-08 + 1)·HeroAskPeriod`, 2.98e-08 = 2⁻²⁵); constants as in 3.2. The x87 operation order and the f32 rounding points were checked at run time (8.0), not re-read in the asm in this pass.

### 3.5 Strategies

#### 3.5.1 Request 0x4b6100(id) [O]

Missing group → log, nothing else. Same as current → nothing. Otherwise
new = id; when there is no task or the task can stop (vt+0x30), stop it
and switch.

#### 3.5.2 Switch 0x4b5870 [O]

current = new. Everyday: both Motivator refresh flags on (u16 0x101 at
+0x58). Golem: refresh flags off; if an order is pending, execute it
(0x4b4e40), delete it, clear +0x28. Then new = 2 on every path.

#### 3.5.3 Update 0x4b6780 [O]

1. A pending strategy switches when there is no task or it can stop.
2. If the everyday update (§3.5.5) returns false and the golem update
   (§3.5.4) returns true: stop the task, request everyday.
3. If the task label (vt+0x1c; "" without a task) differs from +0x74,
   store it and send event 0x6ad13a with the owner.

#### 3.5.4 Golem 0x4b5950 [O]

Not golem → true. Golem: leave safety mode if in it; no task → true; task
Process (vt+0x2c) = 1 (working) → false; no order → true; else stop,
execute and delete the order → false. The order executor 0x4b4e40 calls
CRT `rand` three times only when a waypoint path name does not resolve
(0x4b3170 fails): unsynced, fault path [O].

#### 3.5.5 Everyday 0x4b63f0 [O]

Returns false unless current = 1. Then, in order:

1. Ask draw (§3.4.3); ask Periodic +0x50; on fire, if the owner is a hero,
   its task is SearchAdventureTask and it is not in attack mode → Ask with
   the "hero" ask object (0xad0a38).
2. If in safety mode with a safety timer set and now ≥ +0x40: poll the
   safety-exit Periodic +0x4c (0.8 s; first poll draws); on fire, if the
   owner has a MotivationModifierExtender whose leave check (0x4eff80)
   passes: stop the task if it can stop, then leave safety (0x4b3410).
3. No task → 0x4b59c0(motive): send the everyday mode tag (notify 0x39,
   tag 0xa0f6d4), then start the motive (§3.5.6). Its first test ("a task
   that can stop → return") can never fire because it is only called
   without a task.
4. Still no task → true. Process = 1 → true.
5. Succeeded (vt+0x38): unless the task is AttackEntityTask during
   relaxation, count it (0x4f1470 → 0x4f1320, §3.6, may flip the motive);
   then stop it and start the (re-read) motive with prev = its name.
6. Not succeeded, SleepTask and a fighter (+0x68) is set: stop, react
   0x4b5b90(0, 0, 1, fighter), → true.
7. Otherwise stop and start the motive (no count). → true.

#### 3.5.6 Starting a motive 0x4b4080 [O]

Work → 0x4b3540, relaxation → 0x4b35b0. Both call the Mover (extender
index 0x41fdc0) vt+0x68(0), then the class's StartWork (vt+0x40) or
StartRelaxation (vt+0x44) with the previous task name.

REA evidence (3.5): exe-decomp 0x4b6100.c ("Strategy … not found" when +0x58[id] is null; same as +0x64 → nothing; else +0x60 = id, vt+0x30, 0x4b5870), 0x4b5870.c (u16 0x101 / 0 at Motivator +0x58, order 0x4b4e40 then delete, +0x60 = 2), 0x4b6780.c (vt+0x1c label against +0x74, event 0x6ad13a), 0x4b5950.c, 0x4b63f0.c (0xad0a38, 0x680820, `SearchAdventureTask`, +0x33, 0.8 `0x3f4ccccd`, 0x4b9ad0 then 0x4eff80, 0x4b3410, 0x4b59c0, vt+0x2c/+0x38/+0x10, `AttackEntityTask` in relaxation skips 0x4f1470, `SleepTask` with +0x68 → 0x4b5b90(0, 0, 1, fighter)), 0x4b4080.c (0 → 0x4b3540, 1 → 0x4b35b0). 0x4b59c0, 0x4b3540, 0x4b35b0, 0x4b4e40 and 0x4b3170 exist in exe-decomp but were not re-read; the order executor's three CRT `rand` calls appear in 0x4b4e40.c [unconfirmed: on which path].

### 3.6 Motive counting (Motivator) [O]

**Checked at run time** (8.0): 123 Count calls (value, counter and motive flip) match `Motivator::task_done`.

- Count 0x4f1320 (a task of the current motive finished): m = current; if
  max_tasks[m] ≤ 0 return; counter[m] += 1; if refresh[m]:
  value[m].Set(f32((100.0f / max_tasks[m]) · factor[m] + value[m])); then
  the check.
- Force 0x4f1380(m) (task code 0x514450): if max_tasks[m] > 0: counter =
  max; if refresh: Set(f32(factor · 100 + value)); check.
- Check 0x4f1220 (also every quant): for i in 0, 1 with refresh[i] and
  value[i].max ≤ value[i].value: counter[i] = 0, value[i].Set(0), current
  = 1 − i.

Because 100/max is rounded to f32 and added in f32 steps, some max values
need one task more than max (e.g. 15 needs 16, 12 needs 12; tested).

REA evidence (3.6): exe-decomp 0x4f1470.c (max_tasks +0x20 ≤ 0 → return, counter +0x28 += 1, refresh +0x58 → 0x442f50, then 0x4f1220), 0x4f1380.c (`factor·100 + value`), 0x4f1220.c (`max ≤ value` → counter 0, Set(0), current = 1 − i). REA has no procedure at 0x4f1320: inspect_native_instruction ev_33873f814fd1ab04868b3ae30f78200bffd8535d6752c7e846ff9ea8acf8b555 shows code there entered by a jump from 0x4f14a9, so Ghidra shows Count inside 0x4f1470.c. The `100.0f / max` term of Count is not visible in that pseudocode [unconfirmed]; it was checked at run time (8.0).

### 3.7 Reactions and notifies

React 0x4b5b90(a, no_broadcast, reason, e) [O]: if e: +0x68 = e, and
unless no_broadcast tell the party (0x4b4280: nothing when party id = −1;
members get notify 0x5c when a = 0, else 0x5b). If the task takes the
reaction (vt+0x3c(e)) → false. Else clear +0x68 and return the class
React (vt+0x58)(reason, e).

GoSafetyBuildingTask vt+0x3c (0x512b70) takes the reaction (fleeing
continues) when its +0x3c flag is set, e is null, or hp% <
m2GoSafetyBuilding_OnDamage_Health (NaN → false). [O]

| Notify | Handler | Gate | Action |
|---|---|---|---|
| 7 spawn | 0x4b5b40 | | in safety mode and the class has dynamic params → give them to GoSafetyBuildingTask (vt+0x28); class vt+0x4c |
| 9 quant | 0x4b69e6 | §3.3 | §3.3 |
| 0x30 | | lock 0, alive | +0x31 = 1 (meaning of the sender [U]) |
| 0x32 party leave | | | stop; +0x31 = 1; leave the party; party id/rank −1 |
| 0x45 help | | lock 0, alive | react(0, 0, 1, payload +8) |
| 0x46 magic threat [I] | | none | first usable elixir of type 5 |
| 0x47 hit {+8 attacker, +0xc f32 pct} | | lock 0, alive | hero non-healer with hp% ≤ 60 and no HealthPotion → Ask "help"; return unless 0 ≤ pct; attacker → first usable elixir of type 0/1/2; react(1, 0, 1, attacker) even when null |
| 0x48 building SOS {+8 building, +0xc enemy} | 0x4b6d47 | lock 0, alive, enemy, Unit extender | own home → react(1, 0, 3, enemy), no draw; else **draw**, u ≤ Unit +0x24 (def key `sos`) → react(1, 0, 3, enemy) |
| 0x4a | | e non-null | react(1, 0, 1, e) |
| 0x4b arrived | | | class vt+0x54 (caravan income) |
| 0x4d, 0x50 death | | | stop; leave safety if in it; leave the party |
| 0x4e revive | | | +0x31 = 1; rejoin the party, else 0x4b3af0 |
| 0x4f disable | 0x4b3620 | | stop; +0x35 = 1; quant notifications off; Mover vt+0x64; party 0x4f2270 |
| 0x5b party react | | lock 0, alive | react(1, 1, 1, e) |
| 0x5c party react | | none | react(0, 1, 1, e) |
| 0x7ffffff1 init | | | task tags and Task::Init (0x4b40d0), then class PostInit vt+0x50 |

Hero events (HeroBehaviour eEventable 0x4e5d70; the base ctor registers
them but the base handler 0x4b3f60 only handles 0x6ad146 → 0x4b3af0) [O]:
0x6ad122 health changed (sent by Health::Set 0x56d260 with {entity,
delta}) → 0x56d110: own hp% < m2Health_MinPercent (strict, `test ah,5`)
→ drink the first HealthPotion; 0x6ad121 → 0x569360: mana% <
m2Mana_MinPercent → ManaPotion. Whether 0x56d110 filters the event entity
is [U]; the result only differs in when the check runs.

Elixir type ids (table 0x8ad800) [O]: 0 wisdom, 1 strength, 2 accuracy,
3 melee_prot, 4 range_prot, 5 magic_prot, 6 speed, 7 antipoison,
8 regeneration. "Usable" (0x64dcc0) = its effect is not already active.

REA evidence (3.7): exe-decomp 0x4b6980.c (registers notifies on 0x7ffffff0; 0x7ffffff1 → 0x4b40d0 then vt+0x50; 7 → 0x4b5b40 then vt+0x4c; 0x30 gate and +0x31; 0x32; 0x45 → react(0, 0, 1, +8); 0x46 elixir type 5; 0x47 `hp% ≤ 60.0`, HealthPotion check, Ask object 0xad0a4c, `0 ≤ pct`, elixir types 0/1/2, react(1, 0, 1, attacker); 0x48 home +0x58 against the building +0xa8, draw against Unit +0x24, react(1, 0, 3, enemy)), 0x512b70.c (+0x3c, null e, `hp% < 0xac7b04`), 0x56d110.c (`hp% < 0xacb6e4`, HealthPotion), 0x569360.c (`mana% < 0xacb658`, ManaPotion), 0x4b3f60.c (only 0x6ad146 → 0x4b3af0), 0x56d260.c (sends 0x6ad122); elixir names and ids 0..8 at 0x8ad800 by read_bytes ev_3c72d879ebf18a80121fcc1451cc1c69d517776e1ce470370cc05c572543842b. 0x4b5b90, 0x4b4280, 0x4f2270, 0x4e5d70 and 0x64dcc0 exist in exe-decomp; their bodies were not re-read beyond the vt+0x3c call in 0x4b5b90.c.

### 3.8 Safety and attack mode [O]

- Enter 0x4b6290 (from HealthReflex 0x4ef9e0, SafetyReflex 0x4ee120):
  return if +0x35, golem strategy, or RPGModule +0x1a0 > 0 (0x66c0e0,
  "fearless"). If alive: stop the task, mode tag fear (notify 0x39, tag
  0xa0f6cc), Mover vt+0x64() and vt+0x68(1), then 0x4b5a90: TryStart
  GoSafetyBuildingFearTask {0, 0}; on success give it the class's
  dynamic params (vt+0x48 → task vt+0x28) and make it current. Always:
  +0x34 = 1, +0x40 = now + trunc(Behaviour_SafetyTimer·1000).
- Leave 0x4b3410 (callers 0x4b5950, 0x4b63f0, death 0x4b6980, building SOS
  0x54b080): return if +0x35; if alive and not in attack mode, mode tag
  everyday (0x4b30b0); +0x40 = 0; +0x34 = 0.
- Attack mode 0x4b3d00(e) (AttackEntityTask 0x50c600): if alive: tag
  attack (0xa0f6d0), Mover vt+0x64, vt+0x68(arg [U]); +0x38 = e; +0x33 =
  1. 0x4b3e30 (0x50c730): if alive: tag everyday, Mover calls [U],
  notify 0x36; +0x33 = 0.

REA evidence (3.8): exe-decomp 0x4b6290.c (+0x35, +0x64 = 0 golem, 0x66c0e0, alive, stop, tag 0xa0f6cc with notify 0x39, Mover vt+0x64 and vt+0x68, 0x4b5a90, +0x34 = 1, 0x420760; 0xabeddc read at 0x4b63c6, MCP xrefs ev_07abf69033b610f4ee07ad1c14449e0515e7696e04a742c9fa31ad9671ec98e4), 0x4b3410.c (+0x35, alive, +0x33, 0x4b30b0, +0x40 = 0, +0x34 = 0). Callers by the exe-decomp index: 0x4b6290 from 0x4ee120 and 0x4ef9e0; 0x4b3410 from 0x4b5950, 0x4b63f0, 0x4b6980, 0x54b080; 0x4b3d00 from 0x50c600; 0x4b3e30 from 0x50c730. The RPGModule +0x1a0 test inside 0x66c0e0 and the bodies of 0x4b3d00/0x4b3e30 were not re-read [unconfirmed].

### 3.9 Class decisions [O]

"Try X" = TryStart, and on success make X current; the chain stops at the
first success. "Start X(p)" = Task Init (vt+0x24) with p, then current.
Params shown as the exe builds them; their meaning is tasks scope.

**Hero home check 0x4e6890** (first in both hero chains): pass if the home
exists and is not dead (0x47f8b0), else pass if 0x7172c0 [U]; else leave
the party, try GoSafetyBuilding {1, 0}, else notify 0x4f; fail.

| Class | StartWork (vt+0x40) | StartRelaxation (vt+0x44) |
|---|---|---|
| Hero 0x4e6b90 / 0x4e6c80 | home check; try PayDuty; **draw** (0x4e64b0, every time PayDuty did not start, even with crazy −1): u ≤ crazy_factor → try AttackEntity {1, 1, 0}; try HealEntity; try BuffEntity (Buff); try UndergoTreatment unless a HealthPotion is held; ChooseBest [AttackQuest, ProtectQuest, ExploreQuest, Theft, Casting, CollectLoot, AttackEntity] → start it; else start SearchAdventure | home check; try HealEntity, BuffEntity, UndergoTreatment, Purchase, GoSafetyBuilding {0, 0}; else start RandomWalk(10, 15) |
| HeroMonster 0x4e59f0 / 0x4e5a20 | try BuffEntity (Buff), AttackEntity; else start Hunting | start Sleep |
| Peasant 0x4e4c60 | no living home → try GoSafetyBuilding {1, 0}, else notify 0x4f; try RepairBuilding; try GoSafetyBuilding {0, 0} with dynamic {PeasantExit, PeasantBreak}; else start RandomWalk(20, 25) | empty |
| Taxer 0x4e3b70 | no living home → notify 0x4f; prev = Waiting → try CollectDuty, GoSafetyBuilding {0, 0}; try PayDuty {0, [castle, tower_guard]}, CollectDuty; else start Waiting(2.0) (0x4e3560 always succeeds, so the later GoSafety/RandomWalk fallbacks are dead code) | empty |
| Guard 0x4e8560 | living home → make Patrol current (no Init); else try GoSafetyBuilding {1, 0}, else notify 0x4f | empty |
| GuardTower 0x4e7e50 | try StationaryAttack (0x4e7d20); else start Waiting(0.8) (0x4e7be0) | empty |
| Caravan 0x4e8cf0 | try PayDuty {1, [market]}, PayDuty {1, [castle]}; else if alive notify 0x4d (to itself) | empty |
| SecurityGuardMonster 0x4e40e0 | make Patrol current | empty |

React (vt+0x58): Hero 0x4e5ee0 and HeroMonster 0x4e56b0 attack any
attackable e (0x4f77b0/0x4f7a40/0x4f8900, targets scope); a HeroMonster
woken with no e stops its SleepTask. Peasant 0x4e4610 / Taxer 0x4e3390
only when `smart`; Guard 0x4e8280 unless is_dummy; others never. Attack =
stop the task, start AttackEntity with {0, 0, reason}, weight 100.0
(0x4b91c0) and the target, → true.

Other slots: Peasant vt+0x48 (0x4e4470) returns {exit PeasantExit, break
none}; Taxer PostInit 0x4e3310 gives GoSafetyBuildingTask {exit
TaxerExit}; GuardTower vt+0x4c (0x4e7c80) sets up its sensor; Caravan
vt+0x54 (0x4e8d70, in game mode) pays the income (§3.10); Hero SetPartyId
0x4e60c0 registers/unregisters the 0x6ad146 handler.

Conditions (polled by GoSafetyBuildingTask, tasks scope): PeasantExit
0x4e4cf0 = a RepairBuilding candidate with a target (+0x24) → adopt it as
home (0x4e50f0/0x56be80) and claim it (0x543c40), true; PeasantBreak
0x4e4dd0 = the same with RepairBuildingStaticParams {0}, adopt only;
TaxerExit 0x4e39f0 = CollectDuty has a candidate.

REA evidence (3.9): every address in this section is a function entry in exe-decomp. Bodies read: 0x4e64b0.c (draw, `u ≤ +0x230`, AttackEntity with (1, 1, 0)), 0x4e6c80.c (home check 0x4e6890 first, then the try chain, fallback 0x4e5e30 = RandomWalk), 0x4e4c60.c (home +0x58 and 0x47f8b0, fallback 0x4e44c0 = RandomWalk), 0x4e3b70.c (`WaitingTask` test, 0x4e3560), 0x4e7be0.c, 0x4e3560.c, 0x4e5ee0.c (AttackEntityTask, weight 100.0 via 0x4b91c0), 0x4e8d70.c (game mode +0x504, positions +0x54/+0x58, `SQRT(dy² + dx²)`, 0x718280, 0x679e30). The order of the other try chains and the condition functions (0x4e4cf0, 0x4e4dd0, 0x4e39f0) were not re-read in this pass [unconfirmed].

### 3.10 Synced draws, in order

| # | Site | When | Use |
|---|---|---|---|
| 1 | 0x4b6ab2 | first quant | first deadline §3.4.1 |
| 2 | Periodic +0x48 first poll | first quant | elixir random start |
| 3 | 0x4b68c5 | each due/forced update | u ≤ UpdateFrequency |
| 4 | 0x4b63fe | each everyday update | ask period |
| 5 | Periodic +0x50 first poll | first everyday update | ask random start |
| 6 | Periodic +0x4c first poll | first check past the safety timer | safety-exit random start |
| — | task Process (vt+0x2c) | inside steps 4–7 of §3.5.5 | tasks scope |
| 7 | 0x4e64c8 | hero StartWork after PayDuty | crazy |
| 8 | 0x4b6e6b | notify 0x48, other building | SOS chance |

Unsynced: the Ask functions (0x680820 → 0x680390) use `xRnd::std`
(0x87d07c), gated by the local player's kingdom and camera distance; the
golem order's CRT `rand` (fault path). [O]

REA evidence (3.10): the draw sites lie inside the stated functions per the exe-decomp index: 0x4b6ab2 and 0x4b6e6b in 0x4b6980, 0x4b68c5 in 0x4b68a0, 0x4b63fe in 0x4b63f0, 0x4e64c8 in 0x4e64b0; each shows the `randomizer_exref` step in its .c file, and 0x4b6ab2 reads 0x87d0d0 (ev_195385773a91829b84c97dacc7e34644c6e4e12d543ce84d5805ea7fcba7ab78). 0x680390.c steps `std_exref`; MCP xrefs ev_173690043983c3b3d7640b1c3f2f8a9d475fd05aa57c8e0c7efef1d6b922d7b0 lists 0x680466, 0x680602 and 0x6806d1 among the readers of 0x87d07c. The Periodic first-poll draws (rows 2, 5, 6) happen inside the Periodic helper 0x48f760, not re-read [unconfirmed].

### 3.11 Calls into other scopes

Modelled as traits in `ports.rs` (`TaskPort`, `UnitPort`, `PartyPort`).

- **tasks**: TryStart/Init/SetCurrentTask, Process (vt+0x2c, status 0–3,
  1 = working), can_stop (vt+0x30), succeeded (vt+0x38), handles_react
  (vt+0x3c), name (vt+0x10), label (vt+0x1c), dynamic params (vt+0x28),
  ChooseBest, Evaluate, the golem order 0x4b4e40, GoSafetyBuildingTask
  0x512b70 and the three conditions (`classes::condition`).
- **targets**: is_safe (SafetyField/SafetyEmitter, 0x4ee060), can_attack
  0x4f77b0/0x4f7a40/0x4f8900, the party code (0x4b4280, 0x4f2270), the
  Ask objects.
- **economy**: caravan income 0x4e8d70 (`data::caravan_income`: the
  first row with dist < row.dist, else 0; the distance is the f32
  sqrt(dy² + dx²) from the owner's +0x54/+0x58 to the trade building;
  pays via 0x718280, then 0x679e30(owner, 17, 1)); PayDuty tags.
- **buildings**: building SOS 0x54b080 makes heroes in safety mode leave
  it (0x4b3410) and orders own-guild heroes to protect (request golem +
  ProtectEntityTask order 0x4b9000 / 0x4b4e40).

REA evidence (3.11): all addresses here are function entries in exe-decomp; 0x512b70.c and 0x4e8d70.c were read (see 3.7, 3.9), 0x4e87e0.c reads each caravans.set row +8 then +4; 0x54b080 reads 0xacb07c, 0xacb0ac (at 0x54b4db) and 0xacb0dc and names 0x4b3410 (index). The first-row-below rule of `data::caravan_income` and the building SOS order 0x4b9000 were not re-read [unconfirmed].

### 3.12 Unknowns

- [U] 0x44a180 and its +0x18 (what holds the lock); Unit 0x716950.
- [U] Mover vt+0x64/vt+0x68 meaning and the attack-mode argument.
- [U] 0x7172c0 (the hero home-check override).
- [U] Senders of notify 0x30 and 0x46.
- [U] Readers of use_speed_elixir (+0x36).
- [U] HealthReflex default health_percent (uninitialised).
- [U] Whether the hero potion handler filters the event entity.
- CommuteValue is loaded but not simulated. EmotionsManager is ported in
  world/emotion.rs [O]: ctor 0x4ed860 (+8 current and +0xc previous
  emotion eName, +0x10 time), set only through 0x4edc30 → 0x4edb80
  (previous := current unless empty; time stamped unless the new name
  equals the current or the previous one). Names attack, search, collect,
  fear, quest, party, building (0xac5030..0xac5048). Set by the OnStart
  (vtable slot 22) of AttackEntity, the three quests, Casting, CollectLoot,
  SearchAdventure, GoSafetyBuildingFear, PayDuty, Purchase and
  UndergoTreatment; cleared by the OnFinish (slot 23) of the first seven,
  by the GoSafetyBuilding / PayDuty / Purchase / UndergoTreatment
  movements on entering (slot 3; not CollectDuty) and by UnitDeath (slot
  12, 0x553dc0). Save 0x4ed930 / load 0x4ed9b0 `{emotion name}`. Nothing
  reads it for a decision; the flag painter (0x592f60 → 0x58fdf0,
  `show_emotions`) draws the icon (0x58fc20: ff_atlas frame 0x20 + index,
  alpha `min(clamp(logic − m, 0, 0.3), clamp(m, 0, 0.3)) / 0.3` with
  `m = fmod(t, logic + pause)`; the shipped unit_emotions.xml is empty, so
  every name gets the default entry 0x422fa0, logic 1 s, pause 0).
- Knockback (`Game::Knockback`, start 0x70a9c0, end 0x70b100, simulation.md
  §4.7) [O]: 0x4a8e30 tries the hit's type-5 effect first; 0x4a9060 needs
  the target's Knockback extender (0x44a0c0, 75 unit defs) not already
  flying (+0x18) and the Perks guard 0x66c750 (`test_knockback`, block
  `Knockback`); direction normalize2(target − user) on the plane (default
  vector at [0x87d1b4] when they coincide), then normalize(d.x, d.y, 1);
  force `300 + (r >> 8) · 2.9802322e-05` with one synced draw (300..800).
  0x70a9c0 stores the hit without its knockback effect, stops the
  behaviour (0x4b4dc0) and throws the body; 0x70b100 puts it on the land
  and applies the stored hit. [R] (record_actions.js, run 31532, 6 throws
  of heroes, guards and a peasant, recordings/actions-31532.jsonl): the
  body starts 1 m up, flies at ≈ force / 50 under g ≈ 9.6 (heroes; guards
  and peasants fit noisier), a wall stops its horizontal motion, lands
  after 1.7..2.4 s; the deferred hit is applied at the landing time. Port
  (world/fight.rs `knockback`, `fly`): that ballistic model; the hit's
  numbers are computed at the landing [I] (the game computes them before
  the throw), and a perk with an `Imunity2Knockback` block refuses it [I]
  (bearman, ogre, wolfman, dragon, elementals: `perk_imunity2specials`).

REA evidence (3.12): 0x44a180, 0x716950 and 0x7172c0 are function entries in exe-decomp; 0x4b6980.c shows the lock test reading 0x44a180(owner) +0x18 and the 0x415590 gate before 0x716950. The unknowns stay unknown.

## 4. Tasks

How a unit's next task is chosen and how each task runs, traced from
Majesty2.exe (1.5.x, Collection). Code: `m2_game::tasks`. Tags: **[O]** observed in code (address given), **[I]**
inferred, **[U]** unknown / not traced. Times are game milliseconds
(`eQuantImpl::current`); "draw" = one synced RNG step
(`state = state·0x7FF8A3ED + 0x2AA01D31`, counter + 1, `u = (state >> 8)·2^-24`).

Boundaries: the Behaviour update / Think / strategy / motive and each
behaviour's TryXxx order are in §3; scoring (`TargetManager` slot 3), Sensor
and allure in §5; CollectDuty, PayDuty and what Purchase buys in §7;
construction and repair maths on the building side in §6; movers and
pathfinding in m2-sim (simulation.md).

### 4.1 Framework

#### 4.1.1 Task object

Base `Game::AI::Task` vtable 0x883744 (24 slots), ctor 0x426850, dtor
0x4268c0. A Task is also a `Game::AI::TaskManager` (vtable 0x883824): it can
run one sub-task of its own. [O]

| off | field |
|---|---|
| +0x00 | vtable |
| +0x04 | TaskManager current sub-task (null = none) |
| +0x08 | ISDLSerialized vtable (save/load use this+8) |
| +0x0c | display name (std::string): `"<lockey>_<entity id>_name"`, else `"<lockey>_name"`, else empty, translated if the key exists |
| +0x28 | owner entity |
| +0x2c | Purchaser* |
| +0x30 | TargetManager* (scorer), may be null |
| +0x34 | active (u8) |
| +0x38 | status: 0 idle, 1 working, 2 done, 3 failed (names at 0x9b0ddc, also the save values) |

| slot | meaning | base |
|---|---|---|
| 0 | dtor | |
| 1 | display name | 0x426b60 |
| 2 | Clone | |
| 3 | CopyFrom; every class's copy calls the shared helper 0x4267c0 (copies +0x34/+0x38) | purecall 0x7f37c4 |
| 4, 5 | type name `char*` ("AttackEntityTask"), compared **by pointer** | |
| 6 | loc key `#ai_<Type>` | |
| 7 | image `IMG_<Type>` or "" | 0x4273c0 |
| 8 | Validate | |
| 9 | Activate(StaticParams*, Success* offer) | |
| 10 | SetDynamicParams | |
| 11 | Process → status (stored at +0x38) | |
| 12 | CanInterrupt | purecall 0x7f37c4 |
| 13 | OnNotify (most forward to their sub-task first) | |
| 14 | Succeeded (behaviour counts it for the motivator) | 0x6e49c0 (1) |
| 15 | ReactTo(entity) = CanInterrupt ? slot19(entity) : 1 | 0x4273d0 |
| 16 | skip candidates with score <= 0 | 0x6e49c0 (1) |
| 17 | reset hook after stop (usually resets the static params) | |
| 18 | OnInit (end of Init) | |
| 19 | handle reaction (1 = keep the task, 0 = behaviour reacts) | 0x493f40 (0) |
| 20 | CollectCandidates(param, out list) | 0x428b00 (none) |
| 21 | MakeOffer(out, f32 score, candidate) → heap Success | 0x7f7a90 (null) |
| 22 | OnStart | |
| 23 | OnStop | |

Slot 16 is the shared "return true" 0x6e49c0 in 25 of the 33 task classes (AttackEntity, AttackQuest, Casting, CollectDuty, CollectLoot, ExploreQuest, GoHome, Guard, Hunting, Patrol, ProtectEntity, ProtectQuest, Pursue, RandomWalk, RepairBuilding, Rotate, SearchAdventure, Sleep, StationaryAttack, Theft, UseBuilding, Waiting, Walk, WaypointBold, WaypointTimid); the other 8 return false and never skip: AttackEntityInZone 0x50a600, BuffEntity and HealEntity 0x40a770, GoSafetyBuildingFear 0x511ae0, GoSafetyBuilding 0x511900, PayDuty 0x515de0, Purchase 0x518e50, UndergoTreatment 0x521590 [O, read twice; `TASKS` in `framework.rs` has the same split].

- [O] Init 0x426930(owner, purchaser, target manager): stores +0x28/+0x2c/+0x30,
  builds the name, calls slot 18. Behaviour 0x4b40d0 inits every task of both
  groups when the entity spawns (hero: Purchaser = HeroBehaviour+0x90,
  TargetManager = +0x1e4 HeroTargetManager, vtable 0x88e330).
- [O] Registration: each task has a static `TaskRegistrator` that puts a
  `TaskCreator<T>` into the task factory 0x00a0f4bc (ObjectFactory, created by
  0x503b70 on first use) under the class name (e.g. 0x50d6b0); lookup
  0x4264d0/0x426510/0x4266d0 (throws "Class … not found"). Used for saves.
- [O] `StaticParams` family vtable: [0] dtor, [1] SDL read, [2] SDL write,
  [3] reset, [4] is-valid. `Success` base vtable 0x88cebc: +4 f32 score, +8
  task type name; ctor 0x4b91c0(score, name). `TestFunctor` ctor
  0x426810(task, list): [1] list, [2] task; subclasses filter candidates.

#### 4.1.2 Lifecycle

- [O] Start 0x426bf0: if already active, stop it first (logged "(task
  active)"); run Validate, a failure is only **logged** ("validate is fail")
  and the task starts anyway; active = 1; OnStart.
- [O] Stop 0x426a60: if active: OnStop, active = 0, status = 0, slot 17.
- [O] TaskManager::SetCurrentTask 0x427d00 (asserts that the new task is not
  null and that the current task is null or inactive): current = new,
  Start(new).
  TaskManager::Stop 0x427bf0: Stop(current), current = null.
  TaskManager::OnNotify 0x427c10: forward to the current task if active.
- [O] Tasks are created once per behaviour (in the behaviour ctor) and reused:
  any field not reset by OnStart/slot 17 carries over between runs (see
  SearchAdventure timer, ExploreQuest counter, Sleep stand deadline).
- [O] A task's Process result is read by the behaviour every AI update
  (§3): working → keep; anything else → Succeeded (slot 14)
  feeds the motivator counter, then Stop and choose again.

#### 4.1.3 Choosing a task

**Checked at run time** (8.0): 2,242 candidate sorts, 1,558 evaluation walks with the slot-16 skip and 729 ChooseBest calls match.

- [O] Evaluate 0x4271a0(out, param): clears the global candidate vector
  0x00a0f4c0, calls slot 20 (CollectCandidates), then 0x426f90:
  - no candidates → no offer;
  - a `PathsFinder` (0x4f7a40(owner), dtor 0x4f7aa0) lives around the loop;
  - **no scorer** (+0x30 null): candidates in collection order, each offered
    with score 100.0 (0x42c80000); first non-null offer wins;
  - **scorer**: each candidate scored once in collection order by
    TargetManager slot 3 (task type name, candidate); the x87 result is stored
    as f32; pairs (score, candidate) sorted by `std::sort` 0x427a70 with
    "greater score first"; then in sorted order: if slot 16 is true (called
    every iteration) and the score is not strictly above 0 the candidate is
    skipped (0x4270ef fldz/fcomp/test ah,5/jp: NaN is skipped too); else
    MakeOffer(score); the first
    non-null offer wins. No RNG anywhere in this path (§5: no RNG
    in scoring).
- [O] `std::sort` 0x427a70 is the MSVC (Dinkumware) introsort: >32 elements
  partition (0x4276c0, fat partition around a median: 0x4274c0, median of
  nine when the span is >40, median of three 0x427430), depth budget starts at
  n, then budget/2 + budget/4; exhausted → heap sort (0x427940, 0x427a10,
  0x4278c0, 0x427570); ≤32 → insertion sort 0x427990 (rotate 0x4275d0).
  Stable up to 32 candidates, **not stable above** (hand-traced example in
  `sort.rs`). Ported step by step.
- [O] TryStart 0x4272f0(task, param): Evaluate; no offer → false; if the task
  is active stop it; Activate(param, offer); delete the offer; true. The
  caller then stops its current sub-task and SetCurrentTask(task).
- [O] ChooseBest 0x427c40(out, entries, &index): for each (param, task)
  entry in order, Evaluate; keep the offer only if its score is **strictly**
  greater than the best so far (ties and NaN keep the earlier entry); losers
  are deleted; index = winner.
- [O] Hero (HeroBehaviour Think 0x4e6b90, §3): after its fixed
  TryXxx checks, ChooseBest over the choose list (HeroBehaviour +0x234):
  AttackQuest, ProtectQuest, ExploreQuest, Theft, Casting, CollectLoot,
  AttackEntity (all with param 0); winner: Activate(0, offer) + SetTask; none:
  0x4e6150 starts SearchAdventureTask with no offer.
- [O] Selectable tasks (real slots 20/21): AttackEntityInZone, AttackEntity,
  AttackQuest, BuffEntity, Casting, CollectDuty, CollectLoot, ExploreQuest,
  GoSafetyBuildingFear, GoSafetyBuilding, HealEntity, PayDuty, ProtectQuest,
  Purchase, RepairBuilding, StationaryAttack, Theft, UndergoTreatment. The
  others are started directly with static params.
- [O] Slot 16 = 0 (non-positive scores are offered too): AttackEntityInZone,
  BuffEntity, HealEntity, GoSafetyBuilding, GoSafetyBuildingFear, PayDuty,
  Purchase, UndergoTreatment. All others 1.

#### 4.1.4 Task sets (hard-coded in the behaviour ctors, no data)

Group 0 = strategy "golem" (orders/scripts), group 1 = "everyday". AddTask
0x4b88b0 skips a type already present; FindTask 0x4b3f90 by type name. [O]

| behaviour (ctor) | group 0 | group 1 |
|---|---|---|
| Hero 0x4e6da0 | WaypointBold, WaypointTimid, AttackEntity, AttackEntityInZone, GoHome, ProtectEntity, GoSafetyBuilding | AttackQuest, ProtectQuest, ExploreQuest, Theft, Casting, BuffEntity, HealEntity, AttackEntity, SearchAdventure, RandomWalk, CollectLoot, PayDuty, Purchase, UndergoTreatment, GoSafetyBuilding, GoSafetyBuildingFear |
| HeroMonster 0x4e5200 | same 7 as hero | Hunting, BuffEntity, AttackEntity, Sleep |
| Taxer 0x4e36e0 | – | PayDuty, CollectDuty, AttackEntity, Waiting, RandomWalk, GoSafetyBuilding, GoSafetyBuildingFear |
| SecurityGuardMonster 0x4e3fd0 | – | Patrol |
| Peasant 0x4e4980 | – | RandomWalk, RepairBuilding, AttackEntity, GoSafetyBuilding, GoSafetyBuildingFear |
| GuardTower 0x4e79f0 | – | Waiting, StationaryAttack |
| Guard 0x4e8030 | – | AttackEntity, Patrol, GoSafetyBuilding |
| Caravan 0x4e8840 | WaypointTimid | PayDuty |

- [O] RandomWalk radii set by the behaviour before each start (0x5071a0):
  hero 10/15 (0x4e5e30), taxer and peasant 20/25 (0x4e3250, 0x4e44c0).
- [O] Install (expansion 3): 137 entities have a behaviour: HeroMonster 79,
  Hero 31, GuardTower 12, Caravan 5, Peasant 5, Guard 3, Taxer 2;
  SecurityGuardMonster is unused by data.

#### 4.1.5 Limits (`Motivator`)

- [O] `{"Motivator" {max_tasks {work N} {relaxation N}}}` (DDA handler 0x4f18d0
  runs the sublevels "Max tasks" 0x4f1630, "Task counters" 0x4f14b0, "Motives",
  "Refresh", "Change factors"). Heroes in the install: work 8–15, relaxation
  3–5 (beastmaster 12/3); peasants and taxers −1 ([O] no limit: 0x4f1470 returns before the counter and the switch when max < 1, and 0x4f1380 has the same `0 < max` gate; MCP procedure_pseudo_code ev_7cf9501330352c72b1b26cdc7f788f124319a18b032bc1d35c9c45c4bc905fa1). The counter of
  the current motive is increased by 0x4f1470 when a finished task reports
  Succeeded (slot 14); the caller is Behaviour 0x4b63f0, which skips it for
  AttackEntityTask when the motive (0x4f0ff0) is 1, relaxation. The motive
  switch itself is in §3.

#### 4.1.6 RNG draws made by tasks

| where | draws | what |
|---|---|---|
| Periodic 0x48f760 first poll (deadline 0) | 1 | random start: now + trunc(r24·period·2^-24·1000); then fires |
| disc point 0x411dd0 | 2 | radius, angle |
| ring point (RandomWalk 0x5076b0, Hunting 0x515710, SearchAdventure 0x51da00) | 2 | via disc point |
| SearchAdventure OnStart 0x51dbd0 | 2 + 1 | ring point, then elixir roll `u <= 0.5` (unconditional) |
| ExploreQuest OnStart 0x504ab0 | 1 | elixir roll `u <= 0.75` |
| ProtectEntity 0x5176e0 / 0x518190 | 1 / 1 | side bit `(raw>>8)&1`; start angle `(raw>>8)%360` degrees. [O] Activate / OnStart: ProtectEntityTask vt 0x89442c has 0x5176e0 in slot 9 (Activate) and 0x518190 in slot 22 (OnStart), slot 11 = Process 0x518300 (MCP search_bytes ev_ef161f5fd2d23f1a4a98aed0cfc9f4545aeb5447d600324d6b0457f0aec13234, read_bytes ev_a5de6f3721fcce434acf0a1dca517aef3c3883bf98f90fbb05cdd9bdb4f577c2) |
| ProtectEntity next point 0x5177d0 (called by 0x517910, 0x5179c0) | 1 + 0 or 1 | angle += `(24 + (raw>>8) % 12)°`, signed by the side bit; distance `0.5·inner + (raw>>8) % n`, `n = round(0.45·inner)` (no draw when n = 0), from the protected entity's position +0x54. [O] Ported (m2-game `ProtectRing`, used by `orders::protect_step`) |
| GuardPoint 0x56e280 | 0 or 1 | `(raw>>8) % trunc(guard−zone)` when that is non-zero |
| Guard OnStart 0x527d50 | +1 | reverse the 3 points when `raw & 0x100` |
| AttackEntity Process 0x50c7e9 | 1 on first poll | Periodic 2.0 s at +0x184, polled every update while the target exists and +0x17c is clear; zeroed only by the ctor (stale-deadline catch-up after restarts) |
| UseBuilding Process 0x522e6c | 1 on first poll | Periodic 0.2 s at +0xac (abort check), zeroed only by the ctor |

REA evidence (4.1): exe-decomp bodies of every function cited in 4.1 (0x426930, 0x426bf0, 0x426a60, 0x427d00, 0x427bf0, 0x427c10, 0x4271a0, 0x426f90, 0x427a70, 0x4274c0, 0x427990, 0x4272f0, 0x427c40, 0x4e6b90, 0x4e6150, the 8 behaviour ctors with their AddTask 0x4b88b0 call order, 0x4e5e30/0x4e3250/0x4e44c0 → 0x5071a0, 0x4f18d0, 0x4f1470, 0x4b63f0, 0x48f6d0, 0x51dbd0, 0x504ab0, 0x5176e0, 0x518190, 0x5177d0, 0x56e280, 0x527d50, 0x50c790, 0x522e40). MCP read_bytes ev_d0f9b6e8ad3566d983785bf793cfa9d0f5a65e21e4057d0c42b6ec5d4118b207 (base vtable 0x883744, all 24 slots) and address_name ev_720b51e232d460caac243720a97b1bcf9bf91f64cc8f2fc07349b9aa245911a1 / ev_28539de1ddc632318e86e594aa01dde02e122d1b66648b03c4dfa70b3e4651fc (`Task::vftable`, `TaskManager::vftable`). Assembly: ev_43aefa33aa1d8d100734a58d75a665650cde7b544200397268066aee62d103c3 (0x426f90: skip test at 0x4270ef, no-scorer score read from 0x880a30), ev_5dfda449f9a558a2925bc6936aa2dbf670d6426de8cb4f42de59a1a279408c0c (0x427c40: `fcomp; test ah,0x41; jnz keep` = ties and NaN keep the earlier entry), ev_4eb5c4e6e30e30ff847bfc5547faf7dff66c1bb50bd0f7e64b13d05acfd95d9d (0x48f760: first poll fires; later fires at `now >= deadline`, deadline += period with chop), inspect_native_instruction ev_9980139f152ce02fa833f530bdf4c7e89d4cc7459996db7ed6fe05beacc0a3e3 (0x50c7e0 `lea ecx,[esi+0x184]`).

### 4.2 Shared maths

- [O] Disc point 0x411dd0(center, R): `u = r24·2^-24`, `r = f32((1−u²)·R)`;
  `a = f32(r24·f32 0x34c90fdb)` (2π/2^24); `c, s = f32(fcos/fsin a)`;
  result `(f32(c·r + cx), f32(s·r + cy))`. The radius favours the rim.
- [O] Ring point: disc point with R = max gives a direction `d = p − c`;
  `L² = dy² + dx²`; if `L² > 1e-5` (f32 at 0x893168) `n = d·(1/√L²)` else
  `n = Vec2::I` (geometry.dll import, [U] value, assumed (1,0)); result
  `f32(c + (n·(max−min) + n·min))`: always at distance **max**; min has no
  effect beyond rounding. Hunting: centre = owner position at OnStart,
  m2HuntingTask_Min/MaxDistance; RandomWalk: centre stored at OnStart
  (+0xa8/+0xac, [O] the owner position: OnStart 0x507850, slot 22 of RandomWalkTask vt 0x89318c, copies owner (+0x28) +0x54/+0x58; MCP read_bytes ev_fc18f7c627ff34d5b110db18eec94271321da8033d687c28000a94c4ef613df4, search_bytes ev_6e4f21e31f3bd8d0174468285d94aa006d0c9b251b11f5f56f2705a41cb95369), radii +0xb0/+0xb4; SearchAdventure:
  radii from Behaviour ext +0x70 → +0x60/+0x64, ordered (tie keeps the first
  as min).
- [O] Timers: `deadline = now − ROUND(secs·−1000)` with the control word set
  to chop (0x420760, 0x48f760): `now + trunc(secs·1000)` (m2_sim::timers::set).
  Deadline 0 = unset; checks are `deadline != 0 && now >= deadline`.
- [O] Health percent `cur/max·100` (Health ext +0x1c/+0x24) in f64;
  "full" = `max <= cur`.

REA evidence (4.2): exe-decomp 0x411dd0 (two draws, `(1−u²)·R` with R the third float of the centre argument, angle `r24·3.7450704e-07`), 0x5076b0 / 0x515710 / 0x51da00 (ring point, `Vec2::I` read through the `I_exref` import), 0x420760, 0x48f6d0, 0x48f760, 0x521c90 / 0x521cf0 / 0x512b70 (health percent); read_bytes ev_ebe3a1e2da53529e9a07ef14c1dadbd65ccf1d08937a96481c7340501d7eec60 (0x893168 = 0x3727c5ac = 1e-5).

### 4.3 Catalogue

Vtables (classes.json) and ctors; `R` = reaction slot 19 (1 = task keeps
going, 0 = behaviour reacts, else the rule's address).

| task | vtable | ctor | sel | slot16 | R |
|---|---|---|---|---|---|
| AttackEntityInZoneTask | 0x8936d4 | 0x50a3e0 | y | 0 | 0x50ac70 |
| AttackEntityTask | 0x893844 | 0x50bc50 | y | 1 | 0x50c4d0 |
| AttackQuest | 0x893074 | 0x5057e0 | y | 1 | 0x5059c0 |
| BuffEntityTask | 0x8939ac | 0x50d850 | y | 0 | 1 |
| CastingTask | 0x893aa4 | 0x50ed50 | y | 1 | 0x50ef50 |
| CollectDutyTask (economy) | 0x893bac | 0x50fb70 | y | 1 | 0 |
| CollectLootTask | 0x895764 | 0x529070 | y | 1 | 0 |
| ExploreQuest | 0x892e44 | 0x503f20 | y | 1 | 0x5040d0 |
| GoHomeTask | 0x893d34 | 0x510dd0 | n | 1 | 1 |
| GoSafetyBuildingFearTask | 0x893ecc | 0x511940 | y | 0 | 1 |
| GoSafetyBuildingTask | 0x893e34 | 0x511760 | y | 0 | 0x512b70 |
| GuardTask | 0x89565c | 0x527b50 | n | 1 | 0 |
| HealEntityTask | 0x89346c | 0x508d00 | y | 0 | 1 |
| HuntingTask | 0x8941bc | 0x515620 | n | 1 | 0x515310 |
| PatrolTask | 0x8954f4 | 0x526a90 | n | 1 | 0x526c90 |
| PayDutyTask (economy) | 0x8942ec | 0x515c30 | y | 0 | 0 |
| ProtectEntityTask | 0x89442c | 0x517ae0 | n | 1 | 0x517440 |
| ProtectQuest | 0x892c2c | 0x5027d0 | y | 1 | 0x502750 |
| PurchaseTask | 0x8945ac | 0x518c90 | y | 0 | 0 |
| PursueTask | 0x8932a4 | 0x507d80 | n | 1 | 0 |
| RandomWalkTask | 0x89318c | 0x506f80 | n | 1 | 0 |
| RepairBuildingTask | 0x8946cc | 0x51ae30 | y | 1 | 0x51b270 |
| RotateTask | 0x894854 | 0x51c590 | n | 1 | 0 |
| SearchAdventureTask | 0x894914 | 0x51d8f0 | n | 1 | 0x51d570 |
| SleepTask | 0x894a5c | 0x51e750 | n | 1 | 0x51e630 |
| StationaryAttackTask | 0x894b8c | 0x51f130 | y | 1 | 0 |
| TheftTask | 0x894cb4 | 0x520020 | y | 1 | 0 |
| UndergoTreatmentTask | 0x894dd4 | 0x521400 | y | 0 | 0x521cf0 |
| UseBuildingTask | 0x894f3c | 0x5227d0 | n | 1 | 0 |
| WaitingTask | 0x8950ac | 0x5237d0 | n | 1 | 0 |
| WalkTask | 0x89516c | 0x523d10 | n | 1 | 0 |
| WaypointBoldTask | 0x895224 | 0x525780 | n | 1 | 0x524db0 |
| WaypointTimidTask | 0x8953dc | 0x525ef0 | n | 1 | 1 |

The "1" reactions are task-own functions that return 1: 0x7e1980 (BuffEntity, HealEntity, WaypointTimid), 0x510fb0 (GoHome), 0x511af0 (GoSafetyBuildingFear). The "0" ones are the base 0x493f40 except GuardTask (own 0x527600, returns 0). Slot 16 "0" classes use their own `return 0` functions listed in 4.1.1. "sel" = slots 20/21 are not the base 0x428b00/0x7f7a90.

#### 4.3.1 Movement: Walk, Rotate, Pursue

- [O] WalkTask (size 0x6c): +0x40/+0x44 point, +0x48 distance (−1 = to the
  point), +0x4c stop flag (1), +0x50 tick timer, +0x68 mover handle
  (0x10001000 new, 0x20002000 released, 0x30003000 destroyed). Activate
  0x524340 gets/creates the handle (IMover slot 12 IsValid, 11 Create) and
  copies params. OnStart 0x5243f0: tick timer, flags |= 1, SetTarget,
  SetDistance, slot 19, Move. Process 0x5243b0: handle status bit 0x10 → done,
  0x24 → failed, else working. Tick 0x5244e0: when the behaviour waits (ext
  byte +0x18) and status & 0x34, set Behaviour +0x31 (think now). OnStop
  0x524490: only with the stop flag: timer off, mover Stop, Release.
- [O] RotateTask: +0x40/+0x44 point, +0x60 handle; OnStart 0x51cb10
  SetOrient(point) + Rotate; Process 0x51cad0 as Walk; OnStop 0x51cb60.
- [O] PursueTask (size 0xdc): +0x3c offset, +0x44 PathInfo (slot +0x48,
  point +0x4c..+0x54, radius +0x58), +0x5c target, +0x64/+0x68 last
  destination, +0x6c WalkTask, +0xd8 deadline. Params (0x504ed0): offset,
  is_infinity, PathInfo, target.
  - Activate 0x507f10: unless is_infinity, deadline = now +
    `m2PursueTask_LimitTime`.
  - Process 0x5080e0: no target → failed; deadline passed → deadline 0,
    returns **idle (0)** = "gave up"; goal = building ? PathInfo point :
    f32(target pos + offset); re-walk when `0.2f·|last−owner| + 0.5 <
    |goal−last|` (2-D, strict, NaN no); then the walk's status.
  - StartWalk 0x507fe0: last = goal, stop the walk, new Walk {last,
    PathInfo radius, stop flag 0}; false only without target.
  - OnStop 0x507c30: set the walk's stop flag, stop it.

#### 4.3.2 Roaming: Waiting, RandomWalk, Hunting, SearchAdventure

- [O] WaitingTask: OnStart 0x523780 deadline = now + time, working; Process
  0x5235d0 done once the deadline passed.
- [O] RandomWalkTask: Validate min, max ≠ −1, min ≤ max, max > 0; OnStart walks
  to the ring point; slot 17 resets centre (FLT_MIN) and radii (−1).
- [O] HuntingTask (+0x3c timer, +0x40 Walk, +0xac Buff, +0x254 AttackEntity):
  OnStart 0x515840 walks to a ring point around the owner (12/20). Process
  0x5157e0: poll Periodic(`m2HuntingTask_UpdateTime` 0.5) **first, always**;
  if it fired and the current sub is the walk: TryStart Buff (params
  is_infinity 0, 0x515000), else AttackEntity (0x5150a0); a start → stop the
  walk, set the sub, working; otherwise the sub's status.
- [O] SearchAdventureTask (size 0x734; +0x3c timer, +0x40 Walk, +0xac Buff,
  +0x254 Heal, +0x3dc CollectLoot, +0x580 AttackEntity): same scheme with
  `m2SearchAdventureTask_UpdateTime` and the order Heal, Buff, AttackEntity,
  CollectLoot. OnStart 0x51dbd0: ring point, start sound 0x680820, counter,
  then the elixir roll (u <= 0.5 → first usable type-6 elixir).
- [O] The roaming timers (+0x3c) are zeroed only in the ctors: a restarted
  task fires on every update until its deadline (advanced one period per
  fire) catches up. Reactions (Hunting 0x515310, Search 0x51d570, Explore
  0x5040d0): the sub-task's ReactTo first; else find an attack path (0x4f8900
  mode 0) and switch to AttackEntity with an AttackEntitySuccess (100.0,
  "AttackEntityTask"); always 1. [O] No switch when no path is found: the
  switch is inside `if (0x4f8900(...) != 0)` and the function returns 1 either
  way (Explore 0x5040d0 MCP procedure_pseudo_code
  ev_e0b61c20bb520fdf29ef0a6977444f439905d5ca842f8f4a87667fe87bf54e03; Hunting
  0x515310 has the same body in exe-decomp).

#### 4.3.3 AttackEntityTask (most used)

- [O] Size 0x1b4. +0x3c PursueTask, +0x118 RotateTask, +0x188 params
  (is_crazy +0x18c, is_infinity +0x18d, mode +0x190), +0x194 point, +0x1a0
  pursue distance, +0x1ac target link, +0x17c finished, +0x17d, +0x17e
  re-approach, +0x180 timer. Params ctor 0x4282d0, reset 0x4282b0 (mode 1).
- [O] Candidates 0x50ceb0: AttackEntityTestFunctor 0x50d180 (is_crazy,
  fatherland 0x654b60, 0x509d50) over Sensor enemies (+0x6c/+0x70), or with
  is_crazy over allies (+0x54) and fellows (+0x9c). MakeOffer 0x50b8f0 needs an
  attack path (0x4f8900 mode 0).
- [O] Process 0x50c790: no target or finished → done; Periodic 2.0 s: within
  `m2AttackEntityTask_ResetDistance` (25) drink elixir types 0/1/2; driven by
  the Attacker extender (0x509c40) state +0x1c: 4 → +0x17d; 1 → failed;
  0 with no pending flag → done; on re-approach: state 2 → pursue the
  approach point (0x52c5b0; no valid point → done), state 3 → rotate
  (0x52c020); the sub's result: failed → failed; Pursue done → notify 0x45 to
  the target + sound, re-approach; Pursue idle (gave up) → the attacker's
  `.black_out {time}` (Game::BlackOut 0x50d420): none → done, else wait that
  long (0x420760) and stop the pursuit; target inside a building → failed;
  target dead (!0x461850) → done.
- [O] OnStart 0x50c600: attacker setup 0x52bf90/0x52b9a0, counter, mode 3
  name `#ai_AttackDefenceTask`. OnStop 0x50c730. Reaction 0x50c4d0 compares
  distances with ResetDistance (not ported). [U] details.

#### 4.3.4 Building visits: UseBuilding, Purchase, GoHome, GoSafety, Undergo

- [O] UseBuildingTask (+0x3c abort, +0x3d inside, +0x3e exit requested,
  +0x40 Walk to the "door_p" bone 0x5441b0, +0xac periodic, +0xb0 abort
  functor, +0xb4 movement, +0xb8 building), Process 0x522e40: walking with a
  0.2 s abort check (Periodic +0xac before the walk's Process, its first
  poll a draw; → done; failed when the building is gone or 0x44a1c0;
  the functor comes from UseBuildingDynamicParams +4 via 0x522460: only
  the peasant's {0, 0} GoSafetyBuilding (0x4e4830) passes one, its break
  condition PeasantBreak at PeasantBehaviour +0xa0, ctor 0x4e4980),
  entering (0x4c6a00, fade with `m2UseBuildingMovement_Min/MaxVisibility`
  0/1 over `m2Unit_DisappearanceTimeInBuilding`, movement slot 5 OnEnter),
  inside until movement slot 8 IsDone or an exit request, leaving (slot 6).
  Notify 0x522630: 0x49 (not in a castle, movement state ≠ 4) → exit;
  0x5d/3 → abort if state 4, else exit (not in a castle).
- [O] PurchaseTask (+0x3c UseBuilding, +0xfc PurchaseMovement 0x88e570):
  OnEnter 0x4c52f0 deadline = now + `m2PurchaseMovement_BuyingTime` (7);
  IsDone 0x4c5050 when passed and something was bought (+0x14). Candidates
  0x5194f0 / MakeOffer 0x5192f0 (door PathInfo, `m2CheckExactPath` needs a
  path) are economy's.
- [O] GoHomeTask (+0x3c GoHomeMovement 0x883ab4, +0x5c UseBuilding); params
  point + building; reaction 1; notify 0x57 ends the stay.
  Created only into the hero / hero-monster golem groups (ctor 0x510dd0 callers
  0x4e5200, 0x4e6da0 [O ev_6b6295f615cd2ab684f006bf1a1b3f7d7d6127c8ce5b1594b27d9f6796929134]),
  so it runs by order. Port: a visit to the living home with a door. Guard,
  Pursue and UseBuilding are in no group list: they run only as sub-tasks
  (Patrol, AttackEntity's chase, the visits), which the port models inside
  those tasks.
- [O] GoSafetyBuildingTask (+0x3c stay, +0x40 UseBuilding, +0x100
  GoSafetyBuildingMovement 0x894064). Params +4 to_castle, +5 stay.
  Candidates 0x512bc0: to_castle → first own castle in building-observer
  order; peasant → its home; else GoSafetyBuildingTestFunctor (vftable set in
  0x512bc0, holding the unit's personal cash card from 0x718080; per building
  0x522090) over the building observer (scene ext 0xacad98). Per building [O]:
  relation 3 (0x5575d0), not dead (0x47f8b0), not 0x544290 / 0x544380 (health
  below 5 %); with a lord id (0x5133e0 +0x28 non-empty) the building must be
  `hall_lords` (0x5724c0) or tag 0xacb7c4 (0x572340), else its machine (+0x7c)
  must take the card (0x431990); then it must sell rest (category 8,
  0x58a880) and one rest commodity's price (vt+0x18 for the unit) must be at
  most the money on the hero's card: 0x4b1120 on card +0x20 is stored, then
  `FCOMP` with the price, `TEST AH,0x41`, `JNP` accept price < money and price
  == money (REA instructions 0x5221d0..0x522207) [O]. The shipped rest
  commodities cost 0 (`"count money" 0`), so the money never excludes.
  **Port**: heroes without a lord, the nearest such building [I: the scorer's
  term is not read]. The port had offered heroes nothing, so their relaxation
  always ended in RandomWalk; the game run tt-2604 had 292 hero
  GoSafetyBuilding starts and no RandomWalk in 1121 s [R]. Reaction 0x512b70: stay or no
  entity → 1; health% < `m2GoSafetyBuilding_OnDamage_Health` (50) → 1; else 0.
  Movement OnEnter 0x514340 (normal mode): when the flags +0x16 and +0x17 are
  clear, a hero stays `.sleep_in_guild {time}` (heroes 7 s, default 10 s from
  0x87ff78) at movement +0x20. Other mode (+0x14): a non-hero goes to 0x513fa0
  and returns; a hero is healed to full and +0x24 = now +
  `m2GoSafetyBuildingMovement_DeleteTime` (450) — [U] who sets +0x14 and what
  the deadline does.
  GoSafetyBuildingFearTask: candidates 0x513090 only without to_castle
  (GoSafetyBuildingFearTestFunctor over the observer, peasants their home),
  reaction always 1, Process = UseBuilding status.
- [O] UndergoTreatmentTask: offered only when health% <=
  `m2UndergoTreatmentTask_PercentHealth` (default 80, **shipped 0** → never in
  a stock game); Process 0x521c90 done at health% ≥ 95 when interruptible;
  reaction 0x521cf0 below 50 %.

#### 4.3.5 Quests, theft, loot, heal, buff

- [O] ExploreQuest (+0x3c counter, +0x40 Pursue, +0x11c AttackEntity, +0x2d0
  flag): Pursue {offer PathInfo, flag, is_infinity}. Process 0x504520 when the
  sub stops: if it was the Pursue: 3-D distance ≤ 2·`m2ExploreFlag_ActivationRadius`
  (10) → explore (0x504fc0 → 0x59a670), done; else counter + 1, > 2 → explore
  anyway; else the Pursue status. Not the Pursue → pursue again. The counter
  is never reset. OnStart AddExplorer 0x450900 + elixir roll 0.75; OnStop
  removes the explorer. Candidates: explore flags (flags manager +0x50).
- [O] AttackQuest (+0x3c Buff, +0x1e4 Heal, +0x36c AttackEntity, +0x520 flag
  target): AttackEntity params (crazy 0, infinity 1, mode 1); Process 0x506610
  done when the target is gone/untargetable or the flag no longer lists the
  own kingdom; after the attack: Heal, else Buff, else attack again. OnStart:
  type-6 elixir, no draw.
- [O] ProtectQuest (+0x3c ProtectEntity, +0xa50 flag target): R =
  `m2ProtectFlag_GuardRadius` (shipped 18), ×1.5 for a building; params
  0x429710(0.85·R, R, −1). CastingTask: 0x429710(0.9f·r, r, −1), r =
  0x4e3080(building+0x24); candidates over the building observer.
  ProtectEntity's params land at +0x58 time, +0x5c inner, +0x60 outer
  (Activate 0x5176e0). 0x572040 = 0x571fe0(target, eTag "unit") (the tag
  set by 0x865aa0). For a unit target 0x5179c0 fixes one offset point with
  0x5177d0 when the protector is 5 m or more
  (`m2ProtectEntityTask_DeltaDistance`) from target + offset, walks there,
  then waits 5 s (0x517120) and walks again only when 5 m off (it follows
  the unit); any other target is circled: walk to the next ring point
  (0x517910 → 0x5177d0), wait 5 s, next point. Reset 0x517780 clears the
  angle and the offset. So a casting hero circles the tavern at
  `[0.5, 0.95)·0.9 r` from its entity position, the same centre RandomFill
  (0x5b4da0) measures m2PartyGatherRadius from (0x5b73e0 with
  +0x54/+0x58/+0x5c, squared radius). [O] Game run tp-27536
  (12_trade_posts, record_party.js, 916 s) [R]: 1,400 ring points, every one
  at `[0.5, 0.95)·inner` from the target with the recorded angle (tavern
  1,172, inner 15.3; logovo_bear 194, inner 30; taxer 22; party leaders 12,
  inner 10); successive points of one task 24..35 degrees apart, median
  9.5 s (walk + 5 s); a party follower (unit target) draws one point per
  start; RandomFill candidates up to 15.0 m (0 to 22 heroes); 37 approve
  calls (each hooked twice at 0x5b4300), not parties: run tr-32476 (same
  settings, treasury hooks) shows 24 approve calls in 946 s and 3 paid (500
  each, call site 0x5b43d9); the rest found the treasury below 500.
- [O] TheftTask (rogues): candidates from Sensor lists ally, enemy, fellow,
  neutral (in that order); MakeOffer needs a path (0x4f8890) within the Thief
  ext steal distance (+0x100→+0x4c); walk → rotate → steal 0x4d2fd0 → done;
  victim invalid → done; dead building → failed.
- [O] CollectLootTask (+0x3c Pursue, +0x118 Rotate, +0x194 loot, +0x1a0
  deadline): candidates from the loot list (scene ext 0xad0728); pursue,
  face (acos vs Thief-ext angle, [U] maths), mark the loot taken (0x725f70),
  1.0 s later move the inventory (0x648770) and delete the loot; CanInterrupt
  0 only while working without a sub. OnStart/OnStop count looters.
- [O] HealEntityTask (+0x17c target): candidates only for "healer" owners
  (0x572580), fellows (L3) with health% ≤ `m2HealEntity_PercentHealth`
  (shipped 90), not buildings, active, not inside, 0x70c000(1, cand);
  MakeOffer needs an attack path mode 1 unless healing itself; Process
  0x5091a0 ends at full health / dead; uses the caster state (0x4f8c30) with
  Pursue/Rotate like AttackEntity. BuffEntityTask: same scheme over fellows,
  path mode 2, state 0x4f8b40.

##### Abilities in detail (port: `crates/m2/src/world/ability.rs`)

- [O] **CastingTask is the tavern's party casting, not spell casting.**
  Candidates (0x50f4b0, functor 0x50f9f0) exist only while the hero's party
  id is −1: own-kingdom (code 3) buildings whose PartsBuilder (ext index
  0x4f3ea0) has `has_casting` (+0x18) set. The sub-task is ProtectEntity in
  the ring 0.9r..r, r = m2Radius_PresentPrize (0x4e3080 reads 0xac4d24); the
  allure is the constant `m2HeroTargetManager_CastingTask_TotalAllure` (50);
  MakeOffer needs a walk path (0x4f88b0); OnStart registers with the
  PartsBuilder (0x4f6de0); notify 0x5a ends it. Hero spells run through
  HealEntity, BuffEntity and AttackEntity with the UnitActions. Vtable
  0x893aa4 read_bytes ev_500065ce204e72f5250f11d21643065263607bfe6008ab8efebe1d04138845d0 The port has no parties, so it never
  evaluates (gap).
- [O] **StationaryAttack** (vt 0x894b8c, ev_12484b3716ab54b15540f2ae8c48dcc8ba2a3f3fbd06c38e3148602e2510d779): gather 0x51f790 is the
  sensor's enemy list (+0x6c..+0x70) through 0x51fd90 (alive by the Death
  extender +0x18, the 0x415170 ext +0x19 flag or absent, not fogged); MakeOffer
  0x51f280 always succeeds (no path); OnStart 0x51f760 hands the target to the
  attacker in mode 0 (0x52bf90(target, 0), 0x52b9a0); Process 0x51f3f0 reads
  the attacker state (+0x1c via 0x4f8b40): 1/2/3 failed, other nonzero
  working, 0 done. The tower behaviour (vt 0x890da4) slot 15 = 0x5cf8a0
  returns 0: no target manager, so the first candidate of the gather wins
  (ev_daf8c635034192e126ff00fccc983252143a4187bf5b5831d17b856711dfad0a). `can_attack` (+0x90) is refreshed in notify 9 (0x4e7d80):
  alive and not under construction (0x544290). Without a target the tower
  starts Waiting(0.8 s).
- [O] **AttackEntity gather** 0x50ceb0: the enemy list (+0x6c); the crazy
  attack (`AttackEntityStaticParams` +4) takes the ally (+0x54) and fellow
  (+0x9c) lists. Test 0x50d520: not the owner, alive, not inside, a building
  must be attackable (0x413200 +0x75), the optional 0x70c000(0, cand), not
  fogged (0x59bf20). Scored by the behaviour's target manager (hero TM, hero
  monster TM), ranked, scores ≤ 0 skipped, the first MakeOffer with a path.
- [O] **Sensor list order** (5.6): for each kingdom in kingdom order with the
  visor's code, that kingdom's units in observer order, then buildings. The
  fellow list is the own kingdom's units, the owner included.
- [O] **CanUse** 0x4a2780 of a UnitAction on a target: cooldown (+0x2c), mana
  (0x4a2190), minimum level (0x46ebc0 +0x2c ≤ level), summon cap (0x4a1cc0),
  a `heal`-type action only on a hurt target (0x4a21f0), silence (0x66c0b0:
  RPG +0x198 > 0 blocks mana actions), a range test for other teams
  (0x4f7ea0: the mean of both rows' +0x50 `h2hDe` for melee), then 0x4a2670:
  the class filter 0x4a2290 (`Target/Filter`) and the target-group tests
  (0x4a62d0: `self` +0x35, `ally_unit` +0x36, `ally_building` +0x37,
  `enemy_unit` +0x38, `enemy_building` +0x39). 0x70c000(mode, target): some
  action of static alignment `mode` passes CanUse.
- [O] **Alignment and type.** The parser 0x4a6590 reads `alignment` "harm" 0,
  "help" 1, "buff" 2 (anything else 0) and `type` "attack" 1, "heal" 2, else
  0. The shipped data spells the heal alignment "help" (priest_std_heal,
  cleric_heal, …). The per-type hit test at UnitAction +0x1c + type·4
  (installed by 0x4a2250): type 2 is 0x4a1c80, `dmg = −raw` (`fld [eax+0xbc];
  fchs; fstp [eax+0xb8]`, read_bytes ev_4b0edc73c1c39b2db92cc5f4167b8181f091b660f01abae2ee861dc727f1af6c, inspect_native_instruction
  ev_8a4516c6acd974142edbbee4a33a151cb97bb6201347ad51cf9d9cc20ff38eb1); types 0 and 1 (0x4a1ca0, 0x4a1c70) return 1 and keep the
  ComputeHit damage. ApplyHit 0x4d2d80 adds the experience only when
  |dmg| ≥ 1e-5.
- [O] **HealEntity** (vt 0x89346c, ev_c4227d96b8b4f738d4ee808b50b92fa59266b16b2906c39d202151e3413adb0c): only owners of class
  `healer` (tag 0xacb7a0); the fellow list through 0x50a150: health% ≤
  m2HealEntity_PercentHealth (shipped 90), no Building extender (0x4131a0),
  alive, not inside, not fogged, 0x70c000(1, cand). Allure
  `(Dist + st(Danger)) + st(Heal)`, heal = 100 − hp% for the same kingdom; no
  skip (0x40a770). MakeOffer: itself always, else an attack path mode 1
  (0x4f8900). OnStart 0x509850: 0x52bf90(target, 1). Process 0x5091a0: done
  without a target, on the stop flag (+0x184, notify 0x30), at full health or
  dead; failed inside a building; attacker state 1 failed, 0 with nothing
  pending done, 2 Pursue (0x4f77e0, the row's +0x54), 3 Rotate.
- [O] **BuffEntity** (vt 0x8939ac, ev_ccac2ad93ddf352bc1e6a8806a172f1d125e66a80ef614357cd4b12f3fb3ecee): the fellow list through
  0x50eaf0 (no Building extender, alive, not inside, 0x70c000(2, cand); no
  fog or health test); allure `Dist − st(Danger)`; MakeOffer path mode 2
  unless itself; OnStart 0x50e6e0: 0x52bf90(target, 2).
- [O] **Theft** (vt 0x894cb4, ev_ee5a30372474740f05327898ad84416b2782cd361d36c3270a1d9a1d5c6fd845): only owners of class `rogue`
  (0xacb768). Gather 0x520b90 walks ally, enemy, fellow, neutral through
  0x521160 (ev_dacce4dac61de43367f88219080aa84a0b7a92e722c61f255da8321480456569): a living candidate must be a building (class
  `building` with a Building extender) that is not a castle (0x5721c0) or a
  guard tower (0x572280), of an enemy kingdom (code 1) and not fogged; a dead
  candidate must be a unit whose Death state is 4 (0x552c20), not fogged.
  Slot 16 is 0x6e49c0 (read_bytes ev_6a1bbc9999a7ab375dff074e9531a23cf09305588ef32366be692b4139043de9): scores ≤ 0 are skipped.
  MakeOffer 0x520910: the target's position (a building's `door_p` bone), a
  path (0x4f8890) within the rpg row's +0x4c, which is `Distance.h2hDa`
  (0x451700 loads `Distance` at +0x4c and `Angle` at +0x38,
  ev_16da5ab09be0abb858e166653c412eae97aea737180c7d8235be92624964f153). Process 0x5203a0: walk, rotate, steal, done. The steal
  0x4d2fd0 takes the whole purse (a unit's two cash cards, or the building
  cash machine's (+0x7c) cards 0 and 1, zeroed), gives it to the thief
  (GiveMoney 0x718280), voices `theft` (0xad0a50) and plays the `theft` FX at
  `head_fx_point`. The hero TM's theft relations are `unit ×7` (only
  corpses), so next to a living enemy building AttackEntity (loot relation
  `building ×2`) usually scores higher.
- [R] Run 7140 (8.0): towers take the first living enemy of the gather; heals start at ≤ 90 %; buffs mode 2; mana spent per Execute; every recorded theft was from a corpse.
- [O] **Execute** 0x4a3820 (world/fight.rs `release`): dead pets leave the
  ActionManager's pet list (+0x30/+0x34, StackArray<10>); the targets are
  the target alone when the static `aoe_radius` (+0x10) is ≤ 0, else the
  AoE gather 0x4a3440: centred on the user for `location "self"` (static
  +0x30 = 0), else on the target; `self` when the 3-D distance from the
  centre to the user is below r; `ally_unit` units of relation 3 then 2
  (0x4a4a60), `ally_building` buildings of relation 3 then 2 (list
  0xacad98, relation 0x65c6f0), `enemy_unit` / `enemy_building` relation
  1; 2-D distance strictly below r, each once (0x4a4940). BuildHits
  0x4a2960: at most 30 hits, the dead skipped (Death +0x18), only with an
  effect (+0x68) and passing the class filter 0x4a2290, ComputeHit
  0x4d2730 and the per-type hit test. Harm actions add the weapon
  enchants (0x4a2010). Ranged (Missile extender, setup 0x723ca0 / 0x723420, quant 0x7234d0): each quant
  the missile steps `delta · velocity` (the action's `missile_velocity`, +0x18, default 13) along the
  chord to its arc point towards the aim, re-taken from the target every quant, and lands (its hits
  apply) in the first quant whose step is longer than the ground distance left [O]. `gunsCount` missiles to the action's target, each
  carrying the whole hit list, so all hits land together (0x4a3280; [R] runs 4112
  and 44092: one landing time for every hit of an AoE execute), else the
  hits apply at once (0x4a9390 → 0x4a8e30: nothing on a dead target or one
  inside a building; a knockback runs first and defers the rest when it
  throws). Then the mana cost and the cooldown.
- [O] **Effect types** (parser 0x4a6590, handlers filled by 0x4a9750 at
  0xa1358c): 1 the implicit hit of `attack`/`heal` types (0x4a8de0 →
  ApplyHit 0x4d2d80); 2 `Summon {name; cap; removePets}` (0x4a94e0: the
  def spawned 2 m short of the target along x (the direction is
  normalize(dx, 0, dheight), a quirk: the plane's y is not used; a
  self-target summon takes the default vector (0, 0, 1) [R: run 4112,
  9 summons], so the pet appears on the user's spot), in the
  user's kingdom, golem ProtectEntityTask(user, 12, 15) via 0x4d2bf0, at
  most 3 a hit, into the pet list; CanUse's cap 0x4a1cc0 refuses once the
  living pets reach `cap`) [R: run 43508, single_01, two player dark
  priests at level 1: `darkpriest_summon_skeleton` (cooldown 20, cap 3)
  summoned three skeletons each, 23.6–23.8 s apart for one priest
  (23.5 s, then 88 s, for the other), each on its summoner's spot, and no
  fourth in the 627 s recorded while the three lived; the pets have no
  lifetime (alive ≥ 300 s later)]. Execute 0x4a3820 spends the mana and
  stamps the cooldown (+0x2c) at its end, at the ATTACK frame, not when
  the swing starts [O 0x4a3aec..0x4a3b83], so casts come cooldown + cast
  time apart [R: run 43700, single_01, two spawned level-1 dark priests:
  9 skeleton and lich summons 3.47–3.50 s after the CanUse that chose
  them, each cooldown stamp = summon time + 20000 ms; run 24064,
  campaign_exp_03 mission 10, a player `beast_greater_werewolf`: four
  `summon_wolf` (cap 4; then CanUse's cap check returned 0), 4.94 s
  cast, stamp = summon + 30000 ms, pets on its spot]. The lich
  (`darkpriest_summon_lich`, minimum level 10, cap 1) came once per
  priest after their levels passed 10 (520.6 / 531.5 s); one lich
  appeared 4.68 m from its summoner, the other on its spot [R 43700].
  0x421ac0(pet, spot, target position) faces the pet along normalize(spot
  − target) in the plane; closer than dist² 1e-10 or 0.01 m (every
  self-target summon) it draws the randomizer twice (y first, then x,
  each (r >> 8)·2⁻²⁴ − 0.5) and then calls the engine's SetPlacement with
  the spot unchanged: no free-spot search in the game code, so the lich's
  offset came from the engine [O]. A heal's amount is the hit test of
  type 2 (0x4a1c80): dmg = −(ComputeHit's raw, `ff·dps·skill / (ff·
  timeDiff)` stored to f32), no defence [O]; for a hero healer without
  a weapon that is skill · (base dps + base int + random int) · (level +
  5) · 0.07 on the magic channel, which fits every recorded heal (22
  cleric_heal hits in run 43508, 2 priest_mass_heal in run 44092) with
  one random int roll in −5..=5 per caster [R];
  3 `theft` (0x4a8e00 → the steal 0x4d2fd0); 4
  `taunt` (0x4a8fe0: unless the Perks guard 0x66c780 `test_taunt` refuses,
  0x4d2ab0 switches a living target with a Behaviour to golem and
  AttackEntityTask(user)); 5 `knockback` (0x4a9060, 4.7); 6 `addPerk`
  (0x4a9240), 7 `removePerk` (0x4a9320 → 0x66d9f0), 8 `addPerkSelf`
  (0x4a92b0, on the user); 9 `healSelf` (0x4a93e0: a hit on the user with
  `dmg = −|v · raw|`).
- [I] Port choices: help and buff actions other than `heal` only carry
  their effects (no damage, no experience); the AoE lists are walked in id
  order; the taunt guard passes; missiles compute their hit when they land (0x7234d0 lands it when a step passes the aim or it is at or above the height limit DAT_00a0b84c = 200.0; DAT_00a0b850 = 1e-10 is its zero-step threshold; REA read_bytes ev_91f290fb85bc02617a07af6b84a6a036af209955ea0fb3dee2e9a6cd942eaa2d: 0xa0b84c, 8 bytes `00004843 fee6db2e`) [O]; a unit's missile starts at its `p_missile` bone (0x4a3030 finds it from the root bone, 0x4a3280 spawns the missile at its position; no bone, no missile) [O], in the port the bind pose times the def scale with model x along the direction to the aim and y to the left [I: the game reads the animated pose]; [R] 147 shots of hunters, liches, goblin archers, beastmasters, taxers and marksmen at units standing still (runs 4112 / 44092, velocity 13): 50 % land in the recorded quant and 91 % within one (the fitted 1 m offset gave 31 % / 81 %), mean error −0.02 / −0.17 quants. A building's missiles start at its missile bones (0x4a2330: every bone whose name contains `p_missile` with a level, from the 0x53ad00 parse, of at most the current upgrade, or below it while in_build) sorted by 0x4a3e20 (zero-length threshold DAT_009b4bc0 = 1e-10, REA read_bytes ev_01719db4a87e45e76f33175757873a25d1a893d401cad17311ef3088b99c5088; the largest dot of the xy directions shooter→bone and bone→target first; one gun, as no weapon sets `gunsCount`) [O]; [R] 127 tower_guard / tower_dwarf shots at standing units: 48 % in the recorded quant and 92 % within one (the 1 m start: 39 % / 87 %; the fit takes level 0 and the facing +x). Units without the bone start 1 m towards the aim, 1.5 m up [I] (the game sends no missile). The missile aims at the target's `chest_fx_point` bone, else at its position (0x52b9d0) [O], bind pose with model x along the target's facing [I]; [R] on the 147 unit shots it scores 40 % exact / 91 % within one (target facing the shooter), against 50 % / 91 % for the earlier 1 m aim, so the remaining error is elsewhere (bind poses, the first quant) and at a building's force point [O]: the building's model bones named `attack_p…` whose level (the digit after `_l`, 0x53ad00) is the building's current upgrade (BuildingForcePoints, Building+0x104, collected by 0x433410/0x433840). The attacker takes one when its target is set (0x52bf90 → 0x5488b0): the point with the fewest holders, then the nearest in xy, first on ties (insertion sort 0x54d720), and keeps {level, point} (Attacker +0x2c/+0x30) until it stops (0x544210 frees it). The missile setup 0x52c020(1) aims at the held point while the upgrade is unchanged, else makes one synced draw `(s>>8) % n` over the current level's points (none → no draw) and keeps the held slot. Building targets are not re-aimed in flight (0x723420 re-aims only targets without the Building extender). The approach 0x52c5b0 (AttackEntity 0x50c790 state 2) walks to the xy of 0x52c020(0): the held point while its level is current, else a new one from 0x5488b0 (no draw), and stops within the radii sum (0x4f7c60) plus the reach of the best action of the attacker's mode (0x52bbc0): melee 0x4f7de0 (h2hDa), ranged 0x4f7f60 (dstDa) [O]; ported in `World::approach_point` for the fight chase ([I] the port's mover radii, a building counting none; the best action is `choose_action` at no distance). [I] the port takes the point at the first release or approach at the building, counts holders instead of the game's counters, and aims at the centre when the level has no point. [R] run 4112: 99 mks_hero_lich shots at unique_fatherfrost_temple (13 m from its centre) fit the default velocity 13 to the nearest force point at 0.7 m rms (the centre would need 20–30 m/s); `mks_hero_lich_basic_attack` has no `missile_velocity` (Monster Kingdom unit_actions) [O]; the knockback
  flight is the fitted ballistic throw above; a perk with an
  `Imunity2Specials` block refuses a taunt (the bearman's two recorded
  refusals, run 31532 [R]); a unit
  dying unit keeps what the death prize (7.4.5) leaves on the corpse for a
  rogue (20 % for a unit with a `grave_name`, all of it when no hero is near); corpse theft
  uses "dead unit still in the world" for Death state 4; the enemy code of the
  sensor lists follows the world's war table (scripts change it).

#### 4.3.6 Guards, patrols, waypoints, zones, protection, repair, sleep

- [O] GuardPoint (ctor 0x56e0f0): step 144, phase 0, zone 5, guard 10.
  0x56e280: k = draw % trunc(guard − zone) (no draw when 0); 3 points at
  phase + 0/120/240° (f32 deg→rad 0.0174532924 at 0x9bab0c) radius k + zone;
  phase += step, −360 at ≥ 360. GuardTask OnStart 0x528220/0x527d50: register,
  points, reverse on `raw & 0x100`, walk; wait 2.0 s at each, cyclic;
  reaction 0. PatrolTask: Guard + AttackEntityInZone(own pos, zone, guard)
  near the post.
- [O] AttackEntityInZone params (centre, aggressive 1, internal −1, external
  −1; valid 0 < internal ≤ external, 0 < external). Process 0x50aa30 retargets
  (0x50a900) when the target leaves the external radius. WaypointBold: zone
  around the waypoint with `m2WaypointBoldTask_Internal/ExternalRadius`
  (15/20), deadline +0x3c re-armed with `UpdateTime` (1); WaypointTimid just
  follows the chain (0x5263e0).
- [O] ProtectEntityTask (ctor 0x517ae0; sub-tasks +0x6c Walk, +0xd8
  Waiting, +0x120 Pursue, +0x1fc Theft, +0x328 BuffEntity, +0x4d0
  HealEntity, AttackEntity, +0x80c AttackEntityInZone): draws listed in
  4.1.6. Process 0x518300: target gone or dead → 2; a Walk/Waiting past
  the time limit +0x4c → 2. While the sub-task runs: unless it is Heal or
  Buff, try the HealEntity (0x517280) and BuffEntity (0x5171e0) offers,
  then, unless it is AttackEntityInZone, its offer (0x5175d0:
  AttackEntityInZone(target +0x54, internal +0x5c, external +0x60,
  aggressive 0)); a unit target that is Waiting re-runs 0x5179c0. When
  it ended: 0x518270 (false → 3), then the offers Theft (0x5171a0), Heal,
  Buff, AttackEntityInZone; then a unit target walks to its offset
  point when 5 m or more away (0x5179c0) else waits 5 s (0x517120); another
  target walks to the next ring point (0x517910 → 0x5177d0) unless the
  ended sub-task was that walk, then it waits 5 s. Port:
  `orders::protect_step` for protect orders, ProtectQuest and CastingTask
  [I: Theft, Heal and Buff offers, 0x518270 and the time limit not ported];
  its zone fight is dropped once the target leaves the external radius of
  the protected target (as AttackEntityInZone Process 0x50aa30; external =
  1.25 r for a protect order, 0x4c7940, the outer radius for ProtectQuest
  and CastingTask) [O]. A spawn program's `protect` task passes
  `protect_radius` r as inner and 1.25 r as outer (0x6838c0 loads it at
  +0x20, 0x6820f0 → 0x4c7940 → 0x4c7f20 → order 0x4b9000) [O]. Settings `m2ProtectEntityTask_UpdateTime` 0.6 (no
  reader of 0xac838c: [O] the setting is never read; the only reference is the initialiser's `FSTP [0xac838c]` at 0x861c45, MCP xrefs ev_c3d5d3aee4124495fb93eab8c6e11596941295c81a6aa6365ad3f9927f0146eb, inspect_native_instruction ev_26f0cf5df8ebece6f8da6ea5e04c394791072be7cef996272c2eb9387fe25b24),
  `DeltaDistance` 5 (read by 0x5179c0).
- [O] RepairBuildingTask (peasants; +0x2cc building, +0x44 repairing, +0x48
  Walk, +0xb4 Rotate): Process 0x51bb70: walk, turn, then **every update** while the building
  exists, is alive (0x461850) and `max > cur`:
  `health += f32(eQuantImpl::delta · m2Repair_Speed)` (`fmul [0xac8f2c]` at 0x51bdf1, default 1,
  shipped 45) via ValueBounds 0x443070 (clamp 0x442f50) and Health::Set
  0x56d260(v, 0) (ignored while locked +0x2d/+0x2e, else event 0x6ad122 with
  the change). Done when gone, dead or full. An AttackEntity sub (self
  defence) returns to the walk when it ends.
- [O] SleepTask (+0x3c state, +0x40 sleep deadline, +0x44 stand deadline,
  +0x48 waking, +0x49 finished): OnStart 0x51e700 state 2, stand deadline =
  now + `m2SleepTask_StandTime` (2); Process 0x51e240: stand passed → play
  "sleep"; sleep passed (not waking) → play "idle". Animation notify 0x37:
  SLEEP(0) asleep + deadline `m2SleepTask_SleepTime` (220) + zzz; SLEEP_UP(0)
  zzz off; SLEEP_UP(1) finished; SLEEP_DOWN(0) lying. Reaction 0x51e630
  (called directly): stand pending → 0; asleep → start waking ("idle"), 1.
  CanInterrupt in states 2/4; Succeeded = not woken.

REA evidence (4.3): vtable slots 16–21 of all 33 task vtables read with MCP read_bytes (vtable+0x40, 24 bytes): AttackEntityInZone ev_2965db83aaf8274eef7528db7066c2686bc88b9047bf8d6bb2995f714190a3ed, AttackEntity ev_8f4033309e64ccd572834db99a78e23fdfce02ca300c0a363542b8cb2a17faad, AttackQuest ev_e26cef3c0dd00b609e5a6a4e0dd26905bf2dfeebd15b527e891b933a6378e606, BuffEntity ev_81fd3cb2f5f9e1c8e94a3ce36934d5798a2d70e6572e7a6325f88086f418688a, Casting ev_6d653ffd7cdc6f6815902f9433707d0dd0f83d2956e98c38f606c6eb9bae1d48, CollectDuty ev_1ecb5c2afa403a10e6bd2bbe765dd7bb5d53c675d18d11e48625c06049ee911f, CollectLoot ev_9176dc2497758550312d58d5f8651db34b17694a04248672ab664cfc104c61db, ExploreQuest ev_c5ca768801b2eea8188636c834b328e0de10f7ee1118ea53b6b37dcba2ebf352, GoHome ev_160e729209fd69c11e7b982860f4a0cd1fb75c5ef190f7abf97ec3a869ef577e, GoSafetyBuildingFear ev_f06d9920f1c7b0b2c7aafdfa2af59b1de9dd7e24234dfc4009efafb3ea8905ac, GoSafetyBuilding ev_2bc62aedca9304bce0ed513e79eeafffa0b893cb9bc9dedcc637551b789fc663, Guard ev_72967dc2d05cd47f5f9d74e6236c37c187ef6537cb6e2a3e7b0298e3d4297148, HealEntity ev_839b11cbffc06efaee0a9d16038e44a11053c6861c490d6dd18a0b05fc4f5aa5, Hunting ev_7774c4a0e0795a09380f73b9d51af577d2ac8a1e41b0d90da2c60e5e09531447, Patrol ev_181cade4e119cbc8e770f1dd4b464d79031c7952ed7c8bddcb46f10cf39119d8, PayDuty ev_2231ee252f0e7c78f6dc9f6828ee14fc2fcd9452b1bb038a41af9012e8de1f7d, ProtectEntity ev_b713b34cb5c3b96980233c80128b4be28a38b1f6e3a24f415cff19b6077eac31, ProtectQuest ev_e86ecf3b9c7fd0c48d1ea03342322a978db0519a751f6e356818bc2cdba03e41, Purchase ev_c881061b75be59a227a79063a2a3d794f0e40be24b0ad00b12018ae56fa0582c, Pursue ev_0405963a2626250bc7a35b8f6eeb81d6341c24df29076ab46468c872bc3a710a, RandomWalk ev_9bf650e23532eab7ec136e1dfa16411a29ee8eae42b1bd3f758ead977baa8206, RepairBuilding ev_56fe3b6d70fa3b6f346ab87678e3136c6b70004cbc123c766edc0809bf2382c3, Rotate ev_017433d05b7d4725a69fa8ec6ba814ce527df45ecc81faddf3af977255268766, SearchAdventure ev_3e2e6908430e697e8bdac7127b93fe06baa9dd73e04a14148f73bee73c8b196d, Sleep ev_6ac7754ff4f4339fe5c41ee2be1170b63f59e7df80cefbaecc1a4663cde56f94, StationaryAttack ev_b9f46f72577fd0667facb7f975f418ef9837d9b1b904a97d6404af3b6b9d0666, Theft ev_86def3de06a7e052feeef34455141356491ce4455aba80dc11bfcf68069fef8c, UndergoTreatment ev_ea52c11d26eb45cfe56f6bddac6377b4f696de7de7fae8efd8ef8ecc0683a5c1, UseBuilding ev_b791eee45d7342729e10ee37de7db21e8effb97eb335c86856d7b8591eb9bb66, Waiting ev_6d7d2d5d322a060f0af92b9ff359419102de2541a8a5499840a0d8562be53a0e, Walk ev_9298c5a5f03bdaa5972f34b9a5a4e49decb6a3e2ff6b14b1e7cc3552749bf890, WaypointBold ev_99b147aed6f7a6ac64eea9f9154f166cd5ffaf20acab821c22d39cd0862723d1, WaypointTimid ev_7ffb2ac29e2ca15ecb08c06826536709ee563f704c9c7232e4d5839454ea081d; address_name ev_d1c81e81cabd28d5c0a475ecc38eb2401650a0b27c5fd81730471f481c7c02a4 (0x8936d4 = `AttackEntityInZoneTask::vftable`; the other vtable addresses are tied to their class by slot functions that sit inside that class's code). Every ctor in exe-decomp stores its `Game::AI::<Task>::vftable` after the base ctor 0x426850 (RotateTask 0x51c590; 0x51c870 is its dtor; UseBuildingTask 0x5227d0). Bodies read in exe-decomp: 0x507f10, 0x5080e0, 0x507fe0, 0x507c30, 0x5243b0, 0x5244e0, 0x524490, 0x5235d0, 0x523780, 0x5157e0, 0x515710, 0x51dbd0, 0x504ab0, 0x50c790, 0x522630, 0x4c52f0, 0x4c5050, 0x512b70, 0x521c90, 0x521cf0, 0x56e0f0, 0x56e280, 0x51e700, 0x51bb70. Assembly ev_d6a0a160b6981a094add4392c08fd5b26bbd3e8ed8d72f6595c98d8d963e785e (0x514340; the decompiler output drops its early return); read_bytes ev_d509e2e6d94d5eaf8a9e45606e4545f76c32ce692ce86eb8e3e6a1faca900ff7 (0x51bdef: `fld [eax]; fmul [0xac8f2c]; fstp`), read_bytes ev_f25894298e8b3bed939826d655bcf17ca3783ada68b024d0625b920a5d872d57 (0x9bab0c = 0.0174532924).

### 4.4 Console settings

Value address = console object + 0x2c; "—" = not in the shipped
`interface/cs/m2gameconst.con`. The install test checks this table against
the install.

| setting | addr | default | shipped |
|---|---|---|---|
| m2HuntingTask_UpdateTime | 0xac7dd4 | 0.5 | — |
| m2HuntingTask_MinDistance | 0xac7e04 | 12 | — |
| m2HuntingTask_MaxDistance | 0xac7e34 | 20 | — |
| m2SearchAdventureTask_UpdateTime | 0xac929c | 0.5 | — |
| m2PursueTask_LimitTime | 0xac65dc | 20 | 10 |
| m2AttackEntityTask_ResetDistance | 0xac6ac0 | 25 | — |
| m2HealEntity_PercentHealth | 0xac66f0 | 95 | 90 |
| m2GoSafetyBuilding_OnDamage_Health | 0xac7b04 | 50 | 50 |
| m2GoSafetyBuildingMovement_DeleteTime | 0xac7d88 | 20 | 450 |
| m2ProtectEntityTask_UpdateTime | 0xac838c | 0.6 | — |
| m2ProtectEntityTask_DeltaDistance | 0xac83bc | 5 | — |
| m2SleepTask_StandTime | 0xac9a14 | 2 | 2 |
| m2SleepTask_SleepTime | 0xac9a44 | 10 | 220 |
| m2UndergoTreatmentTask_PercentHealth | 0xac9c8c | 80 | 0 |
| m2WaypointBoldTask_UpdateTime | 0xac9f64 | 1 | — |
| m2WaypointBoldTask_ExternalRadius | 0xac9f94 | 20 | 20 |
| m2WaypointBoldTask_InternalRadius | 0xac9fc4 | 15 | 15 |
| m2PurchaseMovement_BuyingTime | 0xabf17c | 2 | 7 |
| m2Unit_DisappearanceTimeInBuilding | 0xabf1b4 | 1 | 0.5 |
| m2UseBuildingMovement_MinVisibility | 0xabf1e4 | 0 | — |
| m2UseBuildingMovement_MaxVisibility | 0xabf214 | 1 | — |
| m2HeroTargetManager_CastingTask_TotalAllure | 0xabf0c8 | 50 | — |
| m2Party_UpdatePeriod | 0xabefd4 | 0.8 | — |
| m2Party_AccelerateRadius | 0xabf004 | 15 | — |
| m2Party_TranquillityRadius | 0xabf034 | 10 | — |
| m2PartyGatherRadius | 0xacca38 | 15 | 15 |
| m2PartyGatherCost | 0xacca68 | 150 | 500 |
| m2ProtectFlag_GuardRadius | 0xac521c | 20 | 18 |
| m2ExploreFlag_ActivationRadius | 0xac4db4 | 10 | 10 |
| m2Behaviour_HeroAskPeriod | 0xabedac | 30 | — |
| m2Repair_Speed | 0xac8f2c | 1 | 45 |
| m2CheckExactPath (bool) | 0xac5130 | 0 | — |

REA evidence (4.4): the full settings check in the Conventions section covers every row (all 189 rows of `consts::SETTINGS`). For the 18 task settings the registration stubs were also read here: search_strings ev_ea0c6b16fca21f6e10e567eefaf92efa832c53d5bfcaa7368b2d3f9abde4d0cd; xrefs ev_1f0b1b74e024c4a5c0e9acd56cb80e0bc51e351759c6d947ec47919d5f4f700b (0x86127a), ev_d7c14da32ac5ae5849cbbe53458ea9f3da6ca998657fa4be6d54c4d40d37be3d (0x861aba), ev_9c1e5af88f82e0a628ce11ef6de22b10c5ddfa00db324ae45940f9563e6f12d7 (0x86243a); stub bytes ev_8ef4f033d46c511101b168f0fec2901f4170f288b03c5f24940c413c5e21aecb, ev_d7b72232cb858a1986358f18b2c1b69e7382e0ed783b8404bc0b570f6988e144; default floats ev_1408c5619ddd72d10546e856c1846447bb504fa3e84becbd67c26f95645c3e5d (15, 10, 2), ev_ef0d26b4cec27cbef3d39b7f3d13972105a61dd61aa75625075d32e313bd0acc (20), ev_83921c6d8b08e3a59a0f08f55fe84949c900768d4cc676e0a2ca66c157535d0c (95), ev_aaf440b04cc02a9c9abbc997e5a2a6eb680b035d20f7c32258e05ebcaba837cc (25), ev_ae659f18c258a03599fbe8545d4f39bf3fdc967e468fb79010bcd9b7c550b4b8 (50), ev_4f1e00823c8ae7e926d67d8c676f153494d324a79724dce5627d3bdef423f484 (0.5), ev_0af7e561da75e56bd07678de25adfa6e23df47bc73229392c04743ce87ab073e (12), ev_1ccb0d09a2b088fafb06e93104912ce5c723dc036b562c4adc06a7d819b4b9fb (0.6), ev_e0a742b9a944f8f310945ce829246aaab35cdaa3b58ed5ef2b0b5a9ba9168be2 (5), ev_87574c47b940e867be0891ab4d537335004f6c95bef414aa40d47ab1fe4e5c6e (80). Readers in exe-decomp: 0xac65dc in 0x507f10, 0xac6ac0 in 0x50c790, 0xac7b04 in 0x512b70, 0xac7d88 in 0x514340, 0xac7dd4 in 0x5157e0, 0xac83bc in 0x5179c0, 0xac9a14 in 0x51e700, 0xabf17c in 0x4c52f0; 0xac8f2c only in the bytes of 0x51bb70 (see 4.3). 0xac838c has no reader [O] (§4.3.6).

### 4.5 Data

- [O] No `.def` lists tasks. Task-related components: `Behaviour.<Class>`
  (task sets), `Motivator {max_tasks {work}{relaxation}}`, `.sleep_in_guild
  {time}` (31 heroes: 7 s, one 10 s), `.black_out {time}` (24 defs: bears and
  others). `GuardPoint` radii are not in any `.def` (exe defaults or map DDA).

### 4.6 Not covered / open

- [U] AttackEntity reaction 0x50c4d0, notify 0x50bd70 (party target sharing
  0x30), the Attacker extender states (m2-sim combat).
- [U] ProtectEntity Process, AttackEntityInZone retarget details, WaypointBold
  chain selection 0x525400, Casting reaction 0x50ef50, StationaryAttack beyond
  "enemy list (+0x6c), attacker state 0x4f8b40".
- [U] DefaultAITask classes (0x681820–0x683b00) and Party / PartyData /
  PartyMember (0x4bf3e0, 0x4bf720, 0x4c0260, timer 0x4c00e0): only the
  settings are listed.
- [U] `Vec2::I` value; CollectLoot facing maths; GoSafety +0x14 mode.
- [U] ProtectEntity's 0x518270 check; `m2ProtectEntityTask_UpdateTime` is
  never read.
- CollectDuty / PayDuty / Purchase buying: §7.

REA evidence (4.5, 4.6): no new addresses in 4.5 (install data only). The open items in 4.6 were not checked further; their addresses exist as function entries in exe-decomp (0x50c4d0, 0x50bd70, 0x518300, 0x525400, 0x50ef50, 0x4f8b40, 0x4bf3e0, 0x4bf720, 0x4c0260, 0x4c00e0) [unconfirmed] beyond that.

## 5. Targets, bounties, purchases and perception

This section covers how a unit scores the targets of a task ("allure"), the bounty flags, what a hero wants to buy, the vision sensor and the safety field. The code is in `m2_game::targets`.

Tags: **[O]** observed in the decompile or asm of Majesty2.exe. **[I]** inferred. **[U]** unknown or unverified. Addresses are VAs in Majesty2.exe.

Notation:
- `st(x)` is a store to f32 (`fstp dword`). Everything else is the x87 register at 53-bit precision.
- `trunc` is `_ftol2` (0x7f3840), which truncates toward zero.
- No function in this section draws from the synced RNG, with one exception: the safety field timer's first poll draws one value (§5.7) [O].

### 5.1 How a task picks its target

`Task::Evaluate` (0x4271a0 → 0x426f90) runs in four steps [O]:

1. **Gather.** The task prototype's gather (vt[20], +0x50) fills a candidate list. The gather functions are in §4; the sensor lists of §5.6 feed most of them.
2. **Score.** The task's target manager is at `Task+0x30`.
   - If it is null, every candidate scores 100.0 (f32 @0x880a30).
   - Otherwise each candidate scores `st(TM->vt[3](&id, candidate))`. The store is at 0x427052, and the pair `{f32 allure, entity*}` is 8 bytes.
3. **Sort.** The list is sorted by allure, highest first (driver 0x427a70; MSVC 8 `std::sort`, see §5.1.1).
4. **Pick.** The engine walks the sorted list:
   - If vt[16] (+0x40) is true and `allure <= 0`, the candidate is skipped. A NaN allure is skipped too (the test is `fcomp`, `test ah,5`). Only the 0x6e49c0 prototypes return true; Buff/Heal (0x40a770), PurchaseTask (0x518e50) and 0x50a600 / 0x511ae0 / 0x511900 / 0x515de0 / 0x521590 return false. Which prototype vtables hold the stubs other than PurchaseTask's is [unconfirmed].
   - With no target manager there is no sort: vt[21] is tried with 100.0 for each candidate in gather order.
   - Otherwise vt[21] (+0x54) tries to create the task, and the first success wins.

Across task kinds, `ChooseBest` (0x427c40) keeps the strictly greatest allure (task+4); on a tie the earlier task stays [O].

Task ids are compared by pointer identity with the string literals: "AttackQuest" @0x88e1e0, "ProtectQuest" @0x88e1ec, "ExploreQuest" @0x88e1fc, "TheftTask" @0x88e1a8, "AttackEntityTask" @0x88cdd4, "AttackEntityInZoneTask" @0x88cde8, "CollectLootTask" @0x88e1d0, "PayDutyTask" @0x88dfa4, "PurchaseTask" @0x88e1c0, "UndergoTreatmentTask" @0x88e190, "CastingTask" @0x88e1b4, "BuffEntityTask" @0x88e180, "HealEntityTask" @0x88e170, "GoSafetyBuildingTask" @0x88ce20, "GoSafetyBuildingFearTask" @0x88ce38 [O].

Code: `allure::rank`, `allure::choose_best`, `allure::NO_MANAGER_ALLURE`.

#### 5.1.1 Sort order

MSVC 8 introsort (`_ISORT_MAX` 32):
- With 32 candidates or fewer, the sort is the stable `_Insertion_sort` (0x427990), so equal allures keep the gather order [O].
- Larger lists are partitioned (0x4276c0; median of 3, or a ninther above 40 elements). That step is not stable, and ties come out in partition order. The heap fallback is 0x427940 / 0x427a10 [O].

`sort::msvc_sort` and `sort::insertion_sort` reproduce both paths.

REA evidence (§5.1): exe-decomp 0x4271a0.c, 0x426f90.c, 0x427a70.c, 0x427c40.c, 0x427990.c, 0x4276c0.c, 0x427940.c, 0x427a10.c, 0x6e49c0.c (returns 1), 0x40a770.c / 0x518e50.c / 0x50a600.c / 0x511ae0.c / 0x511900.c / 0x515de0.c / 0x521590.c (return 0). MCP procedure_assembly 0x426f90 ev_43aefa33aa1d8d100734a58d75a665650cde7b544200397268066aee62d103c3 (`fld [0x880a30]` at 0x427142, `fstp` at 0x427052, vt +0x10/+0xc/+0x40/+0x54, TM at +0x30); xrefs 0x518e50 ev_7aa08af4b63b2316e8127a0437d368f59aaacab59161f8d509212f3ba6f5225a (slot 16 of 0x8945ac) and address_name ev_5cbefe968cb9579018aec6696a5998aa41b926167af572998ee67e64474135e3 (`Game::AI::PurchaseTask::vftable`); read_bytes 0x880a30 ev_f28407b2360c7848832b7a6df443923055a7d8f9e726c89a61cb31b8208fae49 (100.0); task-id strings read_bytes ev_8a14e1b08644bcdb850436c1660d14fdba67f25cbd87cdaa6ad848666a2ee6d6 (0x88e170..0x88e20f), ev_3669f9fe743bbb233e3472c057877fd85fe85fee758e4991a7d2cb605521bd38 (0x88cdd4..0x88ce4f), ev_699837a5d50cc59c2743671754eb2e2d28663efc69218e6c58b683c39864980a (0x88dfa4).

### 5.2 HeroTargetManager

`Game::AI::HeroTargetManager`: vt 0x88e330, base ctor 0x4c45f0, ctor 0x4c2c20, loader 0x4c13d0. It is a base of `HeroBehaviour` at +0x1e4: the HeroBehaviour ctor 0x4e6cd0 writes vt 0x890bf8 there (slot 1 = loader 0x4c13d0, slot 3 = Evaluate 0x4c2580, slot 4 = DDA 0x4c2830). It is returned by HeroBehaviour vt15 [O]: slot 15 of vt 0x890c6c is 0x4e77f0, `return this ? this + 0x1e4 : 0` (MCP read_bytes ev_b08058f09115b16f1a94d68c498f377205f2dea7a01e5471daf8823295c5b692; exe-decomp 0x4e77f0.c). Its owner is at +4 (0x4e5e00 writes HeroBehaviour+0x1e8) [O].

| Offset | Field (def key in `AllureFactors`) | Default |
|---|---|---|
| +8 | `cl_dist` | 1.0 |
| +0xc | `cl_danger` | 1.0 |
| +0x10 | `cl_flag_attack` | 1.0 |
| +0x14 | `cl_flag_protect` | 1.0 |
| +0x18 | `cl_flag_explore` | 1.0 |
| +0x1c | `cl_loot` | 1.0 |
| +0x20 | `cl_theft` | 1.0 |
| +0x24 | `cl_building` | 1.0 (loaded; no formula reads it [O]) |
| +0x28 | `cl_research` | 1.0 (loaded; no formula reads it [O]) |
| +0x30 | `loot_relations` std::map (size +0x34) | empty |
| +0x3c | `theft_relations` std::map (size +0x40) | empty |

Loader details [O]:
- Inside `AllureFactors` (literal `allurefactors`), the loader skips the keys `dist`, `loot`, `danger_1`, `danger_2`, `flag_attack`, `flag_protect`, `flag_explore`, `building`, `research`, `ord_flag` and `cl_ord_flag`, and the block `relations`.
- Relation blocks are `{"loot_relations" "class" k ...}` pairs, inserted with `map::insert` (0x4c30f0), so a repeated class keeps its first value.
- The map is ordered by the class tag's name (`std::string operator<`). That order is the order of the f32 products below.
- DDA 0x4c2830 warns about a relation below 0.

The global factors `Game::AI::HeroAllureFactors` live in the static at 0x9b5384 (vt 0x88e210). They are loaded once (flag 0xabf068) by 0x4c12f0 → 0x4c0fc0 from `/set/ai_hero_allure_factors.set`, block `allure_factors`. Their compiled defaults are 1.0 [O]. Fields: +4 dist, +8 loot, +0xc danger_1, +0x10 danger_2, +0x14 flag_attack, +0x18 flag_protect, +0x1c flag_explore, +0x20 theft, +0x24 building, +0x28 research.

Shipped values: dist 0.1, loot 1, danger_1 30, danger_2 20, flag_attack 2, flag_protect 1.5, flag_explore 1, theft 1.0, building 0, research 0.

#### 5.2.1 Inputs [O]

- **D** (0x4c4590): `sqrt(dx² + dy²)`, where `dx = t.x − o.x` and `dy = t.y − o.y` (+0x54 / +0x58, Z-up world, register).
- **L** (0x56a490): Level extender +0x1c (int), or −1 without one.
- **danger** (0x4c49e0): the safety-field value `v` of the owner's kingdom (nationality+0x20) at the cell of the target's position. The result is `−v` when `v < 0`, else 0; NaN gives 0. Without a grid the value is 0 (§5.7).
- **G** (0x4c4620): `EntityPrimeCost` +0x18. This is the `prime cost` component, key `cost` (vt 0x89b640, ctor 0x56f200, load 0x56f0d0, index getter 0x4c4d20). It is 0 without one.
- **has_gold** (0x4d2960): the target's Unit purse (+0x44 / +0x48), or its building treasury (+0x7c), holds money > 0.
- **heal** (0x4c1280):
  - When the owner and target are the same kingdom (0x5575d0 code 3) and the target has `Health` (+0x1c hp, +0x24 max): `100 − (hp/max)·100`.
  - Otherwise 0.
- **statue**: `m2StatueAllure` when the owner's kingdom (0x654b60) has `exist_statue` (kingdom+0x40550), else 1.

#### 5.2.2 Terms [O]

| Term | Address | Value (register unless `st`) |
|---|---|---|
| Dist | 0x4c1de0 | `−((dist·cl_dist)·st(D))` |
| Danger | 0x4c1d70 | `t = st((danger_1·st(danger))/L)` with an int divide (fidiv); `u = t − danger_2`. Result `−(cl_danger·st(u))` if `0 < u`, else `−(cl_danger·0)`. The `0 < u` test reads the unrounded `u` (`fst` at 0x4c1db4). |
| Loot | 0x4c1bc0 | `v = ((st(G)·loot)·cl_loot)/(L+5)` with an int divide. If `!(0 < v)` or the map is empty, the result is `v`. Otherwise `m = st(v)`, then for each relation in map order whose class the target has (0x571fe0), `m = st(k·m)`; the result is `m`. |
| Theft | 0x4c1c90 | `v = ((st(Loot)·theft)·cl_theft)·(has_gold ? 1 : 0)`, then the same rule and chain over `theft_relations`. |
| Flag X | 0x4c1e10 attack, 0x4c2050 protect, 0x4c2290 explore | `((st(R)·flag_X)·cl_flag_X)·statue` |
| R (reward) | 0x4c4780 attack, 0x4c48b0 protect, 0x4c4670 explore | `trunc(prize) / ((min(L, maxHeroLevel)+5)·min(heroes+1, 20))`, with an int product. With no order, `money = 0` and the count is 1. |

Where R gets its order [O]:
- Attack and protect orders come from the target's OrderFlag lists (attack obj+0x28..+0x2c, protect obj+0x38..+0x3c, stride 0x38). The entry used is the one whose kingdom tag (+0x30) is the owner's (nationality+0x24).
- Explore uses the ExploreFlag (prize obj+0x48, heroes obj+0x34..+0x38) with no kingdom check.
- The level cap is `m2TargetManager_maxHeroLevel` (int @0xabf13c).

#### 5.2.3 Evaluate (vt[3] 0x4c2580) [O]

**Checked at run time** (8.0): the 834 hero scores whose term inputs were recorded (attack, loot and safety tasks) match `HeroTargetManager::evaluate` to the bit with the lazily loaded globals (0x4c12f0), and the factors of 33 hero managers equal what `targets::data` loads from the defs. Flag, casting, purchase and the other tasks read inputs the recorder does not log.

| Task id | Allure |
|---|---|
| AttackQuest, ProtectQuest | `(Flag + st(Dist)) + st(Danger)` |
| ExploreQuest | `Flag + st(Dist)` |
| TheftTask | `(Dist + st(Danger)) + st(Theft)` |
| AttackEntityTask, AttackEntityInZoneTask, CollectLootTask | `(Dist + st(Danger)) + st(Loot)` |
| PayDutyTask, PurchaseTask, UndergoTreatmentTask | `Dist + st(Danger)` |
| CastingTask | `m2HeroTargetManager_CastingTask_TotalAllure` (f32 @0xabf0c8) |
| BuffEntityTask | `Dist − st(Danger)` |
| HealEntityTask | `(Dist + st(Danger)) + st(Heal)` |
| GoSafetyBuildingTask, GoSafetyBuildingFearTask | `Dist` |
| anything else | `xDebug::Error("Udefined task id")`, 0 |

The caller then stores the result as f32 (0x427052).

Two consequences of these formulas:
- Danger is ≤ 0, so it lowers the allure. A hero ignores danger while `danger_1·danger/L ≤ danger_2`: with the shipped factors, while the enemy pressure is at most `20·L/30`.
- Loot and flag rewards shrink with level (`/(L+5)`). Bounties shrink further with the number of heroes already on them.

Example (unit test `attack_entity_hand_checked`): cl_dist 3, L 2, target 5 away, safety value −4, prime cost 70.
- Dist = −(0.1f·3·5); Danger = −40; Loot = 10.
- Allure: `st(−1.5000000223517418 − 40 + 10) = −31.5`.

Code: `allure::{HeroAllureFactors, HeroTargetManager, TargetWorld, order_reward, dist2d, danger_of, TaskKind}`.

REA evidence (§5.2): exe-decomp 0x4c2c20.c (nine 1.0 defaults at +8..+0x28), 0x4c45f0.c, 0x4c13d0.c (keys; `cl_*` reads at +8..+0x28), 0x4c0fc0.c, 0x4c12f0.c (flag 0xabf068, path, static 0x9b5384), 0x4c2830.c, 0x4c30f0.c, 0x4e5e00.c, 0x4e6cd0.c, 0x4c4590.c, 0x56a490.c, 0x4c49e0.c, 0x4c4620.c, 0x4c4d20.c, 0x56f0d0.c, 0x56f200.c, 0x4d2960.c, 0x4c1280.c, 0x5575d0.c, 0x654b60.c, 0x4c1de0.c, 0x4c1d70.c, 0x4c1bc0.c, 0x4c1c90.c, 0x571fe0.c, 0x4c1e10.c, 0x4c2050.c, 0x4c2290.c, 0x4c4780.c, 0x4c48b0.c, 0x4c4670.c, 0x4c2580.c. MCP procedure_assembly 0x4c2580 ev_6b4afb3a6dba7d59d0754dfbd1f9a7b59d93504f4ddbbfdde643a4e9eb0f685f (the store pattern of every row of §5.2.3, `fld [0xabf0c8]`), 0x4c1d70 ev_f332a921f6002fdf2f312d60868f0ae9ef53c605b7860823bdbb75abf4905b64 (`fidiv`, `fst` at 0x4c1db4, `0 < u` on the unrounded value), 0x4c49e0 ev_e6d35c806f0ed297ccc99b2b5d3e19867ee10dec13c7c1ce4303250845c4ebab (NaN gives 0); address_name ev_ca43f33a69c6f8fe0c52e817e60d0cb882d71f9f7c26a59fdf08268a635b9226 (0x88e330), ev_a3134cc9d9ea16049cae78cfa17bbd322f3d09b12db93fda05ac647e2089b950 (0x890bf8), ev_9358aa48dbf41af051de268a9e7a45ba0c3236b50f826850e62ab6f7a4ef96e4 (0x88e210), ev_f2bc7970444e048077b8680f60c9f2bb8bf8843476b18d327e797a23a1bf362c (0x89b640 `EntityPrimeCost`); read_bytes 0x890bf8 ev_029d2ec81e87cd5bb93742ef25f7a0a974b10aab8b1faf6509c484daf096115d; xrefs 0x890bf8 ev_4b474537b3fabb08edf5f3736e91d6082195c2bb910182d68db38fe485540d98 and inspect_native_instruction 0x4e6d26 ev_8f18e6438a58f39b6f7c925da8e7159cf07a11dbba4d5ece8752e9fe4a44e3c4; skip-key strings read_bytes ev_66eaccf6a8858f6b62394163aa99d8cb7f52865be27f091ecdc712d5983b6805 (`dist`), ev_6d7de2167297027ad78407353731278770207df45c209541531595b8d122006a (`loot`).

### 5.3 Other target managers [O]

**Checked at run time** (8.0): 1,628 HeroMonsterTargetManager scores (factors of 101 managers equal the defs), 141 peasant and 250 taxer GoSafety scores match.

**HeroMonsterTargetManager** (vt 0x88e448, ctor 0x4c4410, loader 0x4c3b70):
- Fields: +8 `cl_dist`, +0xc `cl_danger` (default 1), +0x14 `relations` map.
- Loader: `allurefactors` holds `cl_dist` and `cl_danger`, compared case-sensitively with `std::operator==`; `loot`, `dist` and `danger` are skipped. `relations` holds pairs.
- Globals: static 0x9b5410 (vt 0x88e408), loaded once (flag 0xabf0cc) by 0x4c3a90 → 0x4c38f0 from `/set/ai_hero_monster_allure_factors.set`. Fields +4 dist, +8 loot, +0xc danger_1, +0x10 danger_2 (default 1). Shipped: 0.1, 2, 0, 0.
- Loot (0x4c3f40): `(st(G)·loot)/(L+5)`, then the relation chain whenever relations exist. There is no `0 < v` check here.
- Danger (0x4c4010): same form as the hero version.
- Evaluate (0x4c4130):
  - AttackEntity, AttackEntityInZone: `(Dist + st(Danger)) + st(Loot)`;
  - BuffEntityTask: `Dist − st(Danger)`;
  - otherwise 0 with the error.

**PeasantTargetManager** (vt 0x88e07c, ctor 0x4c0800, loader 0x4c0900):
- Field +8 `building` (default 1); `dist` is skipped.
- RepairBuildingTask: 1000.0 (f32 @0x882d9c) when the building's Home lists the peasant (0x56ba50 over +0x3c..+0x40). Otherwise `(max − hp)·building` when hp < max (Building +0x30 hp, +0x38 max), else 0.
- GoSafety(Fear): `−D`.
- No shipped def configures one, so the defaults apply.

**TaxerTargetManager** (vt 0x88dfc4, ctor 0x4c03f0, loader 0x4c0560):
- Fields +8 `dist`, +0xc `taxes` (default 1).
- Pay/CollectDuty: `T·taxes + st(D·dist·−1)`. T (0x4c4a80) is 10000 when the Home lists the collector, else the building treasury amount (0 without one).
- GoSafety: `(D·dist)·−1`.
- No shipped def configures one.

REA evidence (§5.3): exe-decomp 0x4c4410.c, 0x4c3b70.c, 0x4c3a90.c, 0x4c38f0.c, 0x4c3f40.c, 0x4c4010.c, 0x4c4130.c, 0x4c0800.c, 0x4c0900.c, 0x4c0aa0.c, 0x56ba50.c, 0x4c4750.c, 0x4c03f0.c, 0x4c0560.c, 0x4c06c0.c, 0x4c4a80.c. MCP address_name ev_4d5cf61a355887529ccec809e0699042c93074ee41c61471c0c4460ee02f9109 (0x88e448), ev_82d0343f089d5afeca858fa810f4c59d123740d519dd6e6b0f0b131b8318fc18 (0x88e408), ev_6d2a49328f80dd76feef5d6f5b87920d081572971c940cea00b7a910c6234a0c (0x88e07c), ev_d9f60ad0cfcac32423ad31584374428ac17c2ce65262e3c32692863a12db9627 (0x88dfc4); read_bytes 0x882d9c ev_cd1c47226412e3b1d49527bbe1510c187d329f70039750dc16bd9ce0edc6d3d8 (1000.0). The run-time counts are oracle checks, not REA claims.

### 5.4 Bounty flags

#### 5.4.1 Objects [O]

**Type codes**: 0 attack, 1 protect, 2 fear, 3 explore. OrderFlag vt[3] (0x596cc0) returns 0 when the ordering kingdom is an enemy of the entity, else 1.

**OrderInfo** (vt 0x886e94, ctor 0x450180, load 0x450350, save 0x4504a0, copy 0x450260):

| Offset | Field | Default |
|---|---|---|
| +4 | days | 0x7fffffff |
| +8 | prize (f32) | −1 |
| +0xc | id (u16) | 0xffff |
| +0x10 | kingdom descriptor (+0x14 tag) | — |

**Order** (vt 0x886edc, ctor 0x450890, load 0x450970 `info` / `heroes`, save 0x450660; 0x38 bytes): heroes at +0x10..+0x14, info at +0x1c.

**OrderFlag** extender (index getter 0x429370): an attack vector at obj+0x24 and a protect vector at obj+0x34, one order per kingdom. Flag+8 is UI-only (local player) [I].

**Kingdom**:
- +0x4053c..+0x40548: `defflagcosts[4]` (map key `defflagcosts`; ChangeFlagDefCostUserAction execute 0x6572c0 sets `[type] = value`).
- +0x40550: `exist_statue`.
- +0x40524: fog flag.
- Treasury: amount 0x4b1120(0), change vt+0x10.

Every shipped map stores `defflagcosts 0 0 0 0` for every kingdom (199 of 199). The default cost is the UI's "default flag cost" control (`#uiDefaultFlagCost`) [O data; UI side not traced].

#### 5.4.2 Placing and raising [O]

**Placement checks.**
- 0x4d0db0 (attack / protect):
  - treasury ≥ `defflagcosts[type]`;
  - attack needs an enemy target, protect a non-enemy;
  - the kingdom has no order on the entity yet.
- 0x4d09a0 (fear / explore): treasury ≥ the default cost. A fear flag also needs an explored fog cell when the fog flag is on.

**Building the order** (SetOrderFlagAction 0x594a60, fields +4 type, +8 money, +0xc id, +0x10 kingdom): it creates the `orderflag` extender, then 0x4d0ab0 builds the info:
- `prize = (f32)trunc(money)`;
- days: protect `m2ProtectFlag_ActivePeriod`, fear `m2FearFlag_ActivePeriod`, otherwise 0x7fffffff;
- then `flag->vt[7]`, and event 0x6ad15a on success.

SetFearFlagAction 0x595180 works the same way. ChangeOrderAction 0x5962b0 also goes through 0x4d0ab0. SetExploreFlagAction 0x5957d0 was not read [U].

**AddOrder** (vt[7] 0x598160; FearFlag 0x599a20):
- A new order needs `trunc(prize) ≤ treasury`. The full `trunc(prize)` is withdrawn at once, and the order goes into the attack list (enemy) or the protect list.
- For an existing order, `delta = trunc(new) − trunc(old)` must be in `0..=treasury`. `delta` is withdrawn and the info is replaced, which also resets the days.
- Event 0x6ad154 fires when the flag had no orders.

**RemoveOrder** (vt[8] 0x597af0; RemoveOrderAction 0x595cd0) never refunds. It fires 0x6ad15b, and 0x6ad155 when the flag is left empty.

#### 5.4.3 Paying out [O]

**Checked at run time** (8.0): one attack-flag payout (orders summed to 100, plus the dead rat's purse 10, gives 110 to the one hero) matches `flag_reward_sum` and `flag_prize_total`. Protect and explore payouts were not seen.

**Recipients** (0x5975e0, called with the target and a relation code):
- heroes whose area bounds meet the sphere of radius `m2Radius_PresentPrize` (read through
  0x4e3080, stored as f32 at 0x597605; eSphereGeneric 0x52b630) around the target's
  +0x54/+0x58/+0x5c, found by scene.dll `xSpatial::_IntersectMain(sphere, 1, target)`: a 3D
  bounds test, not a centre distance [O call, U inclusion rule]; `economy::rewards::prize_recipients`;
- whose diplomacy code to the target equals the code;
- with Unit+0x18 == 0, i.e. not inside a building [O]: the byte is at +0x18 of the Unit `eExtender` sub-object (index 0x415170), which is +0x20 `in_building` of the 0x60-byte Unit (7.3.2; 0x415590 returns that pointer − 8), exe-decomp 0x5975e0.c;
- alive (UnitDeath+0x18 ≠ 0);
- not the target itself, and carrying the class tag at 0xacb734 (the hero tag [O]: the static initialiser at 0x865d25..0x865ddc builds it from the string "hero"; MCP xrefs ev_cc1e539028dc0f6a562efb5a3080c69381f5e18660e7645f6ac248aaee1552df, body in exe-decomp all.c).

The order follows the spatial query [U].

**Split** (0x597280): if the amount is ≤ 0 nobody is paid; NaN passes the test. Otherwise every slot of the recipient vector gets `st(amount / n)` through 0x718280 (economy).

**Attack, on the flagged entity's death** (OnNotify 0x598620, notify 0x50 / 0x4d → 0x5984e0):
1. `total = st(Σ trunc(prize))` over every kingdom's attack orders, summed in the register.
2. Recipients use code 1 (enemies of the target).
3. If there is at least one recipient:
   - when the target is a building with class `tower_guard` (0x572280), the amount is `total`;
   - otherwise it is `st(B + st(U + total))`, where U (0x597000) and B (0x5970f0) are the gold taken from the target's unit purse and building treasury.
4. U and B each take, from both money containers, `(a·(100 − pct))·0.01f` (100 @0x880a30, 0.01 @0x881a90). The total is `st(st(t0) + t1)`, and each container is debited by its share.
   - `pct` (0x4e30b0) is `m2Economics_PercentTreasuresForDie` for a dying unit whose death record names a grave (UnitDeath+0x50 non-empty).
   - Otherwise `pct` is 0, which is always the case for buildings.
5. All attack and protect orders on the flag are cleared (0x598480), paid or not.

**Protect, each new day** (Flag OnEvent 0x4d08a0 on 0x6ad085 → vt[12] 0x597d10):
1. `per = trunc(prize) / days` (int).
2. Recipients use the ordering kingdom's code to the target (0x597730).
3. If there are recipients, they split `per` and the prize becomes `trunc(prize) − per`.
4. `days −= 1` (event 0x6ad15d).
5. At 0 the order is removed (event 0x6ad15e). The unpaid rest is lost: nobody is refunded.

**Fear flag** (order obj+0x24, info obj+0x40, prize obj+0x48, tag obj+0x54):
- Day tick 0x599e40: `days −= 1`; the flag is removed when `days < 1` (0x599c80). It carries no payout.
- Emission 0x599e90 on 0x6ad095: into its own kingdom's grid only, `power = st(trunc(prize)·EmissionPower·−1)` over `EmissionRadius` (§5.7).
- OnNotify 0x599ba0 fires 0x6ad151 on 0x7ffffff1.

**Explore flag** (prize obj+0x48, completed +0x5c, time +0x60):
- ExploreQuest (0x504520) completes when the hero is within `2·m2ExploreFlag_ActivationRadius` of the flag, or after more than 2 retries.
- Completion 0x59a670 pays the hero `st(trunc(prize))` and creates a `fogvisor` of `m2ExploreFlag_FogRadius`.
- The next quant (0x59a780, notify 9 → 0x59a540) fires 0x6ad15b and 0x6ad158, then deletes the flag.

**Guard radius** (0x502a90, ProtectQuest): `m2ProtectFlag_GuardRadius`, ×1.5 for buildings; 0x429710 uses the ring `[0.85 r, r]`.

**FlagsObserver** (scene extender "FlagsObserver" @0xacc3e4, vt 0x89e5a4, handler 0x596a00). The handler uses this+0x18 / +0x30 / +0x48; the offsets below assume the handler's `this` is obj+8 [unconfirmed]:
- fear list obj+0x20 (0x6ad151 add, 0x6ad152 remove);
- order flags obj+0x38 (0x6ad154 / 0x6ad155);
- explore list obj+0x50 (0x6ad157 / 0x6ad158).

Code: `flags::{OrderInfo, Order, OrderFlag, FearFlag, ExploreFlag, FlagsObserver, Treasury, add_rule, can_place_order, can_place_flag, gold_taken, split, attack_payout, protect_day_tick, guard_radius}`.

REA evidence (§5.4): exe-decomp 0x596cc0.c, 0x450180.c, 0x450350.c, 0x4504a0.c, 0x450260.c, 0x450890.c, 0x450970.c, 0x450660.c, 0x429370.c, 0x6572c0.c, 0x4d0db0.c, 0x4d09a0.c, 0x594a60.c, 0x4d0ab0.c, 0x595180.c, 0x5962b0.c, 0x598160.c, 0x599a20.c, 0x597af0.c, 0x595cd0.c, 0x5975e0.c, 0x4e3080.c, 0x597280.c, 0x598620.c, 0x5984e0.c, 0x572280.c, 0x597000.c, 0x5970f0.c, 0x4e30b0.c, 0x598480.c, 0x4d08a0.c, 0x597d10.c, 0x597730.c, 0x599e40.c, 0x599c80.c, 0x599e90.c, 0x599ba0.c, 0x504520.c, 0x59a670.c, 0x59a780.c, 0x59a540.c, 0x502a90.c, 0x429710.c, 0x596a00.c. MCP address_name ev_6e9bf8f158b6dae25bce28ab6ca11d97836ac710b870822fc68d931a07e73ca2 (0x886e94), ev_24ed55885af71a76c9e2cdf481ab3d4eb2b0464cd0a696ca9c29bbe0f0a9d999 (0x886edc), ev_3a098dee80c1aa6c510902617c77152951ddf7a3b2dbc8e89e051822eca820f4 (0x89e5a4); read_bytes 0x880a30 ev_f28407b2360c7848832b7a6df443923055a7d8f9e726c89a61cb31b8208fae49 (100.0), 0x881a90 ev_0caa70cd220db4a6a859e30eaaa80dd6d52f31679e993b598ca93741866521f2 (0.01); procedure_assembly 0x4e3080 ev_947f55c8aca48fc4c9cfbc35bd87d2a7e40240f278da3f004557b5f35d147603 (`fld [0xac4d24]`). The scene.dll `_IntersectMain` rule and the map/run-time counts are not REA-checked here.


#### 5.4.4 Heroes and flags in the world (`crates/m2/src/world/quest.rs`, `ai.rs`)

Labels: **[O]** observed with REA static analysis (live REA call, Evidence id given), **[R]** oracle-checked against a recording of the real game (8.0), **[I]** inferred or approximated, not confirmed.

**Choosing a quest.** A hero with nothing more urgent calls ChooseBest over AttackQuest, ProtectQuest, ExploreQuest, Theft, Casting, CollectLoot, AttackEntity (4.1.3). The world implements the gather, score and pick for the three quests and AttackEntity (Theft, Casting and CollectLoot have no candidates in the port).
- Candidates [O, live batch decompile ev_ba785bdd3eb99ce131f74d572a25867c161d39c5fa8c5ba26175deee9888cf4c: 0x506830, 0x506d20, 0x503270, 0x5039c0, 0x504c40, 0x5054b0]: AttackQuest and ProtectQuest walk the FlagsObserver order-flag list in placement order and keep the flag's entity when it is not the hero, not inside a building (unit ext 0x415590 +0x21) and the flag holds an attack (protect) order whose kingdom tag (+0x30) is the hero's. ExploreQuest walks the explore list (+0x50..+0x54) and keeps the flags of the hero's kingdom (+0x54). AttackEntity: the enemies in sight [I: the port's sensor is a radius scan in id order].
- Score [O + R]: `HeroTargetManager::evaluate` (5.2). The reward function divides `trunc(prize)` by `(min(level, m2MaxHeroLevel) + 5) * min(heroes on the order + 1, 20)` as an int product: attack 0x4c4780 (ev_6efb764edd7c4526fbdb15281af23e3e9b83bceaf63fb858deac5b10cce609b6, `imul ebp,[eax]` at 0x4c488d, `cmp ebx,0x14`), protect 0x4c48b0 (ev_f392759067bcb5529ac39983e2887c6136a228783ebbc0d36aa27ec4d188c44b), explore 0x4c4670 (ev_5c127a5c3c558850d3f84616093e489985ef5ae07cc43d90dfe44cdbec7af894, `fidiv`). The flag terms 0x4c1e10 / 0x4c2050 / 0x4c2290 (ev_bf5c00d5534096bd848a56647ed02e9e25340fee06c53185b7a513f5c7bd5da4, ev_33913cd4d58ca8df9f60579473be61950c34d9b037661bdd95efee7894e63181, ev_78125313ba6183f41b873fbebbf9e33fb2481f4f66c3a8dde3e1b92606b53bdf) multiply `st(R) * flag_X * cl_flag_X * statue` (globals +0x14 / +0x18 / +0x1c, the manager's +0x10 / +0x14 / +0x18), statue = `m2StatueAllure` when kingdom+0x40550 is set, else 1 (`fld1` default). Recorded [R]: 1,021 quest scores (27 attack, 852 explore, 142 protect reward values) match to the bit, with the logged prize, hero count, level, distance, danger and statue factor (8.0).
- Pick [O, 4.1.3; R for the sort and ChooseBest in `oracle_tasks`]: per kind the candidates sorted by score (desc), scores <= 0 and NaN skipped (vt[16] is 0x6e49c0 for all four), the first MakeOffer that succeeds; across kinds the strictly greatest score, ties keep the earlier kind. MakeOffer's path tests (AttackQuest 0x505b50 attack path 0x4f8900, ProtectQuest 0x502970 walk path 0x4f88b0; ExploreQuest 0x504260 none) are taken as passing [I].
- Danger [O 5.7; I wiring]: the safety field is now kept by the world (one grid per kingdom over the world clipper, rebuilt every `m2SafetyField_UpdatePeriod`, the first poll drawing its phase from the synced generator). Emitters are entities with a `safety_emitter` (heroes add their level), in id order [I: the game uses its event router's order]; fear flags emit into their own kingdom's grid. Relations: same kingdom 3, else the mission's diplomacy code.

**Running a quest** (vtables read live: AttackQuest 0x893074 ev_799d20a0745d9a102ee5337ec53f4e25c362386c3da2b02e23d1d51f2c016587, ProtectQuest 0x892c2c ev_078adcbad5daba755e71b8bc0a2e8e313fd85c08332e9b5ea67fc0d65a37ae7e, ExploreQuest 0x892e44 ev_44de97f5acd57786c6800d9afce8ea2d81c67ef38369aeab1f13a1afd78167df; bodies in ev_ba785bdd…):
- OnStart (0x5066d0 / 0x5031c0 / 0x504ab0) finds the hero kingdom's order and calls Order::AddHero 0x450900, which does nothing when the hero is already listed and fires 0x6ad15d; OnStop (0x5067e0 / 0x503220 / 0x504c00) calls RemoveHero 0x4507c0 [O]. So `Order::heroes` are the heroes running that quest right now; it feeds the `heroes + 1` divisor above. Recorded [R]: 33 AddHero and 23 RemoveHero calls; one AddHero for a hero already on the order (the early return), and no RemoveHero for a hero not on it. The port also drops a dead hero from every order [I].
- ExploreQuest OnStart draws once (`u <= 0.75` uses a speed elixir) [O]; the port draws from the task generator [I: the game uses the synced one]. AttackQuest OnStart draws nothing [O].
- AttackQuest Process 0x506610 [O]: done when the target is gone or inside a building, or the kingdom's attack order on it is gone; otherwise attack it (AttackEntity crazy 0, infinity 1: the port's quest fight never gives up on distance or time [I]). The heal and buff sub-tasks between attacks (0x505730, 0x505690) need spells and are skipped [I].
- ProtectQuest Process 0x502b90 [O]: done when the target is gone or the protect order is gone; ProtectEntity 0x518300 with params `[0.85 r, r]` (`m2ProtectFlag_GuardRadius`, ×1.5 for a building): ring points from 0x5177d0 and AttackEntityInZone within 0.85 r of the target (see the ProtectEntityTask entry) [O].
- ExploreQuest Process 0x504520 [O]: pursue to `m2ExploreFlag_ActivationRadius`; at the end, 3-D distance <= 2·ActivationRadius completes (0x59a670), else a failure is counted (never reset; kept with the unit) and the task ends with the pursuit's status; after more than two failures the flag is completed anyway.

**How a flag ends and pays** (5.4.3 for the formulas, [O]; payouts [R] in 8.0):
- Attack: on the target's death every kingdom's attack orders are pooled, the target's gold is taken into the pool (unless `tower_guard`), and the pool is split among enemy heroes within `m2Radius_PresentPrize` that are alive and outside buildings; every order on the target goes, paid or not. The port uses a centre distance for the radius [I: the game tests 3-D bounds], and the grave percentage for dying heroes only [I].
- Protect: each new day `trunc(prize)/days` is split among the heroes present with the ordering kingdom's relation to the target; after `m2ProtectFlag_ActivePeriod` (5) days the order goes.
- Fear: counts down `m2FearFlag_ActivePeriod` (10) days, no payout.
- Explore: the completing hero gets `trunc(prize)` once, the kingdom sees `m2ExploreFlag_FogRadius` around the flag, and the flag goes on the next quant.
- Removed flags raise `Event::FlagGone`. Flags (days, heroes, completed) and the safety field are saved (state version 3) and hashed (flags) for lockstep.

### 5.5 Purchases [O]

What a hero buys in a given shop and how the item reaches its inventory: §7.5.3.

`Game::AI::Purchaser` (vt 0x892350, ctor 0x4fae70, loader 0x4fa780) sits in HeroBehaviour+0x90 (ctor 0x4e6cd0). HeroBehaviour vt14 returns it [O]: slot 14 of vt 0x890c6c is 0x4e77e0, `return this ? this + 0x90 : 0` (MCP read_bytes ev_b08058f09115b16f1a94d68c498f377205f2dea7a01e5471daf8823295c5b692; exe-decomp 0x4e77e0.c). Its arrays have 21 slots; slot 20 means "none".

| Offset | Array | Meaning |
|---|---|---|
| +4+4t | level | ctor 4 = `min` |
| +0x58+4t | limit | ctor 0, which excludes a type the def does not name |
| +0xac+4t | desired share | |
| +0x100+4t | owned count | refreshed by 0x4fb020 |

- **Types** (names @0x9b0d40): money, armour, weapon, action, artefact, enchant_help, enchant_buff, enchant_attack, enchant_static, potion_mana, potion_health, elixir_wisdom, elixir_strength, elixir_accuracy, elixir_melee_prot, elixir_range_prot, elixir_magic_prot, elixir_speed, elixir_antipoison, elixir_regeneration.
- **Levels** (@0x9b0d94): max, high, medium, lower, min, with weights 1, 0.75, 0.5, 0.25, 0 (f32 @0x9b6930).

**TypeNecessity** rows are `type level [count]`. A row without a count gets limit −1 (unlimited). Loading sets `desired[t] = W[level[t]]` for t < 20 and normalises.

**Normalise** (0x4fb8d0 tail):
1. Sum slots 0..19 in index order, in the register.
2. If the sum is > 0, compute `inv = 1/sum` (unrounded), and every one of the 21 slots becomes `st(inv·v)`.

The loader's normalisation is assumed to be the same idiom [I].

**Actual shares** (0x4fb8d0), followed by the same normalisation:
- `[0] = st(gold)` (0x718260).
- For each `Game::Bottle` in the inventory (0x4fb020): `[type] = st(price + [type])` and `count[type]++`. The type comes from item vt+0x70, the value from 0x4b1120.
- 0x4fb780 fills the rest:
  - `[1]` = the armour value (0x4fb2b0), if > 0;
  - `[2]` = the weapon price (0x4fa9c0), if > 0;
  - `[3]` = `m2PurchaseManager_ActionCost`.

**Needs** (0x4fbce0):
1. Build the pairs `(st(desired − actual), t)` for t < 20.
2. A type with `limit ≠ −1` and (`limit == 0` or `limit ≤ count`) becomes `(0, 20)`.
3. Sort with the stable insertion sort (0x4ffb70 → 0x4fe3e0). The predicate: at the same level, the larger deficit goes first; otherwise the larger desired share (that is, the higher level) goes first.

**Shop choice** (0x4fbf00):
- Requires gold > 0.
- Walks the needs in order and skips type 0. Negative deficits are not skipped.
- Each case asks the shops for a category (0x58bfe0): armour 10, weapon 7, action 0xb, artefact 0xd, enchants 0xe (only ones not already owned), potions 6, elixirs 0xc.
- For armour and weapon, the candidates are the items dearer than the current one and affordable. The most expensive wins, and a tie goes to the later item (0x4fad90).
- The first type that yields an item wins. There is no RNG.
- 0x4fcd80 gates the armour/weapon pick [U].

**PurchaseTask** (gather 0x5194f0, create 0x5192f0):
- It gathers only when the purse is > 0. PurchaseTestFunctor (0x51a980 / 0x519b50) runs over the own kingdom's shops in the building_observer, with a party fallback.
- Creating it needs the building's `door_p`.
- Its allure is `Dist + st(Danger)` (§5.2.3).
- `m2PurchaseMovement_BuyingTime` (f32 @0xabf17c) is read at 0x4c531f (§4).

Code: `purchase::{Purchaser, Wealth, actual_shares, normalise, shop_category, pick_upgrade, TYPE_NAMES, LEVEL_NAMES, LEVEL_WEIGHTS}`.

REA evidence (§5.5): exe-decomp 0x4fae70.c (21 levels of 4, zeros after), 0x4fa780.c, 0x4fb020.c, 0x4fb780.c (0xac518c), 0x4fb8d0.c, 0x4fbce0.c, 0x4ffb70.c, 0x4fe3e0.c, 0x4fbf00.c (categories, 0x4fcd80 / 0x4fad90 calls), 0x58bfe0.c, 0x5194f0.c, 0x5192f0.c, 0x4e6cd0.c (+0x90). MCP procedure_assembly 0x4fb8d0 ev_fc3b86086111d8c33abe6264006db7e3abeb36024cf10c1414d96f03bdf7907d (sum in the register, skip when ≤ 0 or NaN, unrounded `inv`, 21 stores); address_name 0x892350 ev_988147bc4d627b557c2a9f5a02bb46c43086584c102ce0741de347e7279b7996; read_bytes 0x9b6930 ev_3ea5a1795c831c203f3323f25972925da8ec5d8a192f43c07e686f523d20e86f (1, 0.75, 0.5, 0.25, 0).

### 5.6 Sensor (`m2sensor`) [O]

`Game::AI::Sensor`: vt 0x8959cc, ctor 0x52a690 (0xb0 bytes), factory 0x52b7b0, load 0x52b860 → 0x52aba0.
- Fields: +0xa8 `ViewRadius` (default 100), +0xac `updateperiod` (default 0.5; loaded but never used), visors at +0x24..+0x28.
- Each `Visors` sub-block finds (0x52a3d0) or creates (0x52b730) a visor and lets it load (vt[1]).

**Refresh**:
- On activation (notify 7, owner+0xb4 bit 8 clear), OnNotify 0x52a9b0 subscribes to the InfrequentQuantManager at 0.5 s (f32 @0x880130, 0x48ee60 / 0x48f450) and refreshes once. The callback is 0x52a840.
- Refresh 0x52a750 clears the four lists. If the owner is alive (Death extender +0x18 ≠ 0), it runs the visors in def order; each visor appends to its own list.

| List | Visor | Matches |
|---|---|---|
| +0x54 | AllyVisor (0x42a7d0) | diplomacy code 2 |
| +0x6c | EnemyVisor (0x42a6c0) | code 1 |
| +0x84 | NeutralVisor (0x429f40) | code 0 |
| +0x9c | FellowVisor (0x42a040, collect 0x42a100) | the owner's own kingdom (the owner included) |

**Entity visor** (0x42a330):
- Radius `r` = visor+8 if > 0, else ViewRadius (0x42b570).
- The owner needs a fatherland.
- For each kingdom in "kingdoms" extender order (+0x18..+0x1c) whose code to the owner's kingdom matches, it takes that kingdom's units from the unit_observer (@0xb41cfc; 0x466320 → vector +0xc..+0x10) with `sqrt((dx²+dy²)+dz²) < r`.
- Then it takes every building_observer entity (@0xacad98, list +0x38..+0x3c) with a nationality of a matching code and `sqrt((dx²+dz²)+dy²) < r`.

**Fellow visor**: only the own kingdom's units, `sqrt((dy²+dz²)+dx²) < r`. It collects no buildings.

The summation orders are as decompiled; they matter only on the boundary. Diplomacy is 0x557310 via 0x42a650: the same kingdom gives code 3, otherwise the triangular table at +0x18. `m2Sensor_ViewSosRadius` (@0xacaab4) is referenced only by its static init 0x862681.

Shipped `ViewRadius` values over 176 sensor defs: 10 ×42, 20 ×16, 25 ×46, 30 ×14, 35 ×44, 50 ×2, 100 ×12. No def gives a visor a radius.

Code: `sensor::{Sensor, Visor, VisorKind, SensorLists, SensorWorld, collect, SENSOR_PERIOD}`.

REA evidence (§5.6): exe-decomp 0x52a690.c (+0xa8 = 100, +0xac = 0.5), 0x52b7b0.c (new 0xb0), 0x52b860.c, 0x52aba0.c, 0x52a3d0.c, 0x52b730.c, 0x52a840.c, 0x52a750.c, 0x42a7d0.c, 0x42a6c0.c, 0x429f40.c, 0x42a040.c, 0x42a100.c, 0x42a330.c, 0x42b570.c, 0x42a650.c, 0x557310.c, 0x466320.c. MCP procedure_assembly 0x52a9b0 ev_78c82f8c871d2adc474dd928c3e016f27561a02fee822b826c195580cfc4dd25 (`fld [0x880130]`, notify 7, owner+0xb4 bit 8); read_bytes 0x880130 ev_4f1e00823c8ae7e926d67d8c676f153494d324a79724dce5627d3bdef423f484 (0.5); address_name 0x8959cc ev_7252184daa0a0a1c3e4b93c17fcf24053f81b23bcd0ff855b4e94d254d13f4da; `m2Sensor_ViewSosRadius` string 0x895a84 ev_438f1090b84194458698a383c6dde3ee2a6fdd11099615d5093648009536ba3a and its static init (`mov byte [0xacaab4], 0` at 0x86267f) read_bytes ev_13d9764bc074767d2116ac33dacac381641bf4deb584aaf55a879f98ce003aee. That 0xacaab4 has no other reader was not re-checked with xrefs [unconfirmed].

### 5.7 Safety field [O]

`Game::AI::SafetyField` is a scene extender ("safety_field" @0xac51c4; vt 0x892a4c, factory 0x501e10, 0x3c bytes, ctor 0x500c40).

| Offset | Field | Default / source |
|---|---|---|
| +0x14 | std::list of kingdom grids | |
| +0x1c | nx | 32.0 |
| +0x20 | ny | 32.0 |
| +0x24 | cw | 1.0 |
| +0x28 | ch | 1.0 |
| +0x2c | W | ctor 1.0, set at init |
| +0x30 | H | ctor 1.0, set at init |
| +0x34 | initialised | 0 |
| +0x38 | timer | 0 |

- The .mi block `safety_field` (loader 0x4ffef0) has `widthresolution`, `heightresolution`, `widthcellspacing` and `heightcellspacing`; the loader also accepts and skips `timer` and `updateperiod` sub-blocks. All 58 shipped maps use 32×32; the spacing values (e.g. 7.78625) are overwritten at init.
- A grid is a kingdom tag plus `trunc(nx)` rows of `trunc(ny)` cells, indexed `[ix][iy]`. Event 0x6ad079 adds a grid (0x500d60, appended) and 0x6ad07a removes one (0x500bf0).

**Quant** 0x501160 runs on a Periodic timer of `m2SafetyField_UpdatePeriod` (doc 1.12). The first poll starts at a random phase, which is one synced draw, and fires. On each fire:
1. If needed, init (0x501110): `W = x1 − x0` and `H = y1 − y0` of the ClipperCommon rectangle, `cw = st(W/nx)`, `ch = st(H/ny)`, a grid per kingdom (0x5010b0).
2. Zero every grid (0x500bb0).
3. Event 0x6ad095: emitters and fear flags add themselves.
4. Event 0x6ad096: the heroes' SafetyReflex 0x4ee120 (§3).

**Cell lookup** (0x500000):
1. Compute `a = (W·0.5 + px)/cw` in the register.
2. If `a < 0`, the cell is 0. If `a > nx − 1`, the value is `st(nx − 1)`. Otherwise it is `st(a)`.
3. `ix = trunc` of that value. The same steps apply to y.

**Value lookup** (0x500200) returns 0 for a kingdom without a grid.

**Emission** (0x500830; kingdom, position, r, power, own_only):
1. Compute in the register: `inv = 1/cw`, `rx = r·inv`, `cx = (W·0.5 + px)·inv`.
2. `x0 = clamp(trunc(cx − rx), 0, trunc(nx) − 1)` and `x1 = clamp(trunc(cx + rx), 0, trunc(nx) − 1)`. The same applies to y. The box is square and inclusive; there is no circle test.
3. With `own_only = 0` (emitters), every grid gets `cell = st(s·power + cell)`, where `s` depends on the grid kingdom's code to the emitter's:
   - code 0 → 0;
   - code 1 → −1;
   - codes 2 and 3 → +1;
   - an unknown code warns "Unknown type WarRelation." and reuses the last sign.
4. With `own_only = 1` (fear flags), only the emitter's own grid is touched: `cell = st(power + cell)`.

**SafetyEmitter** (`safety_emitter`; vt 0x892b20, 0x2c bytes, factory 0x502630, ctor 0x5020c0, load 0x502140):
- Fields: +0x20 is_active (1), +0x24 power, +0x28 radius. Load keys: `is_active` / `isactive`, `power` / `emissionpower`, `radius` / `emissionradius`.
- DDA 0x5023e0 warns unless power ≥ 0 and radius ≥ 1. Five shipped defs leave both at 0: cheese_trap, wall_large, wall_mid, wall_tower and taxer.
- Handler 0x502320 on 0x6ad095, when active, emits with `st(P)` and `own_only = 0` at the owner's position, where P (0x5022d0) = power + (Level+0x1c for class `hero`).
- Example: a hero with `safety_emitter {power 15}{radius 10}` at level 3 adds 18 to its own and allied grids and subtracts 18 from enemy grids.

The order in which emitters run follows the event router [U]. It matters only for rounding when powers are not integers.

Code: `safety::{SafetyField, SafetyFieldDef, SafetyEmitter}`. `SafetyField::new` now starts W and H at 1.0 like the ctor (test `safety::tests::ctor_defaults_before_init`).

REA evidence (§5.7): exe-decomp 0x500c40.c (ctor: +0x1c/+0x20 = 32, +0x24..+0x30 = 1.0, +0x34 = +0x38 = 0), 0x501e10.c (new 0x3c), 0x4ffef0.c (keys and the skipped `timer` / `updateperiod`), 0x500d60.c, 0x500bf0.c, 0x501160.c, 0x501110.c, 0x5010b0.c, 0x500bb0.c, 0x500000.c, 0x500200.c, 0x500830.c, 0x502630.c (new 0x2c), 0x5020c0.c, 0x502140.c, 0x5023e0.c, 0x502320.c, 0x5022d0.c. MCP address_name 0x892a4c ev_f75166f8ca07554bf9ac8cd93ec76666bef004a765a252dc7bbee13fd54a5ef0, 0x892b20 ev_a0660066e5c2e7a56eb4fbcb089ec70e18c5534137733ec0b4da3c28a6a97325. The map counts are data checks, not REA claims.

### 5.8 Settings used here

The value is at object+0x2c; the addresses below are those value fields, and the code reads them directly. Each default is stored by the setting's static initialiser (a `fld [const]` / `fstp`, or a `mov` for ints and bools).

| Setting | Address | Type | Exe default | m2gameconst.con |
|---|---|---|---|---|
| m2StatueAllure | 0xabf098 | f32 | 1.2 | 1.5 |
| m2HeroTargetManager_CastingTask_TotalAllure | 0xabf0c8 | f32 | 50.0 | — |
| m2TargetManager_maxHeroLevel | 0xabf13c | i32 | 20 | 20 |
| m2ProtectFlag_ActivePeriod | 0xac054c | i32 | 2 | 5 |
| m2FearFlag_ActivePeriod | 0xac051c | i32 | 2 | 10 |
| m2FearFlag_EmissionPower | 0xacc464 | f32 | 0.2 | 0.1 |
| m2FearFlag_EmissionRadius | 0xacc494 | f32 | 12.0 | 20.0 |
| m2ExploreFlag_FogRadius | 0xac4d84 | f32 | 10.0 | 30.0 |
| m2ExploreFlag_ActivationRadius | 0xac4db4 | f32 | 10.0 | 10.0 |
| m2ProtectFlag_GuardRadius | 0xac521c | f32 | 20.0 | 18 |
| m2Radius_PresentPrize | 0xac4d24 | f32 | 10.0 | 17 |
| m2Economics_PercentTreasuresForDie | 0xac4d54 | f32 | 20.0 | 20 |
| m2PurchaseManager_ActionCost | 0xac518c | f32 | 2.0 | — |
| m2SafetyField_UpdatePeriod | 0xac51c0 | f32 | 2.0 | — |
| m2Sensor_ViewSosRadius | 0xacaab4 | bool | 0 | — (unused) |
| m2PurchaseMovement_BuyingTime | 0xabf17c | f32 | 2.0 | 7.0 (§4) |

REA evidence (§5.8, exe defaults only; the .con column is shipped data): static initialisers read with MCP read_bytes.
- Present-prize unit (init 0x85f79a, name xref ev_3d402064cbf786dbd3d07fdf9e5dab3dad0fb1f0462f6ec535f67d1583168029, string search ev_07c342dcd58cf8385ca0027d906a54f67f7f5f8c4820e0c9ed9651ffed226cdb, resolve ev_f988ee843060adb1fb08cc2da56dedcb63e35392a436c424e16598c2105e868c, inspect ev_de6198b1cc65d407d1e8ac86405604bb894ee771d87908643a8549b4942dbeaf, bytes ev_4560d727579eb1b66dbdda4c105fdca27aa78e38139160e7412eeb1ea61ed9fa, ev_a35a27c8119fdf7c87054804e3af586977cc85f472fb9b5abf766c49d6d4516c): 0xac4d24, 0xac4d84, 0xac4db4 ← [0x87ff78] = 10.0 (ev_36ebe72de0eefb9ae8796a069e53844f677ade09cfa3fd1692f14cefa00c9e68); 0xac4d54 ← [0x88d8a8] = 20.0 (ev_ef0d26b4cec27cbef3d39b7f3d13972105a61dd61aa75625075d32e313bd0acc).
- Target-manager unit (init 0x85e0ea; search ev_6bde580b4fe328e9878eb1d8300e2780ddfd2cdb580e1118c10586c11314a2ac, xref ev_a909677bef6323a36601484a2502ebb857e1737bf816e68d326dce0232b4dac2, bytes ev_1b3345b8ad19e8e47b0fceb1f498e76b2fa5168a17ebb5d4532c0f136a95d8de): 0xabf098 ← [0x88db54] = 1.2 (ev_6f5a22a828f795d7000a7eaa3f0c495c85cb263bece81c6c6750f18c9fa5ab41); 0xabf0c8 ← [0x882b6c] = 50.0 (ev_ae659f18c258a03599fbe8545d4f39bf3fdc967e468fb79010bcd9b7c550b4b8); 0xabf13c ← `mov 0x14`.
- 0xabf17c ← [0x87ff7c] = 2.0 (init bytes ev_7c9600f95aa3a1dffd53c92e182db1bcc5189aa85bd7b37d153063a7f77bdc41; constant ev_c1747a963cf59eb3f72ffe0fab540f2728196d2612db541910575d94b77054a6).
- Flag periods (init 0x85ef4a; search ev_929f2953009181eefdc33e3db011a305fc5c7f0c348dd045f0a5820325126e94, xref ev_08cf2ace54ddb250562bd56bad87271ed1a7f3e2cad4f4d1291415427c5d131a, bytes ev_5fe7c15a1d71c7127297709514b8b84e22cec72453020fd3653e63a6ff3f8b4f): 0xac051c and 0xac054c ← `mov 2`.
- Fear emission (init 0x86ad4a; search ev_fdad027d3886e817c5ce5332269b3ff2a31c6899eeee47d953390cae4c7fdfb7, xref ev_4d952e58232c332d5974eca3f5351ab44ca2a338a70b5f8e5df74bf63e2a9f80, bytes ev_33de9e8522f5b3f462878ff923874db84077a2d1c3c791264eb0d672ddb04ed9): 0xacc464 ← [0x880a34] = 0.2 (ev_7e67c76b3d8287df6826c2389341e783e2d7f9cc0974fb9b4d2f23b5fe0d4ee9); 0xacc494 ← [0x8829a8] = 12.0 (ev_0af7e561da75e56bd07678de25adfa6e23df47bc73229392c04743ce87ab073e).
- Action cost and safety period (init 0x860f2a; search ev_671e21aadef0dd9e938887c4ead329c54c5a9318801decb4246e297e999f858f, xref ev_4dd5051460e9442617bdbe94acdfcee194a94d4c8133e7febaa0f204c17c03ae, bytes ev_4565ed7bbef6b99ebefee6f4237085ef7e5d9a7d86729eeb87c1774761f837bc): 0xac518c and 0xac51c0 ← [0x87ff7c] = 2.0.
- 0xac521c ← [0x88d8a8] = 20.0 (bytes ev_cb3ffbc63c0d5020e2a9a89ada993b8c2dd00e7e84380128451ab8c209cf9a47).
- 0xacaab4 ← `mov byte 0` (bytes ev_13d9764bc074767d2116ac33dacac381641bf4deb584aaf55a879f98ce003aee).

Code: `consts::Settings::{DEFAULTS, SHIPPED, apply_con}`. The install test checks that applying the shipped .con to the defaults gives exactly `SHIPPED`.

### 5.9 Data (install test, Expansion 3)

- 6636 entity defs load, none fail.
- 31 defs configure a HeroTargetManager and 31 a PurchaseManager (heroes). 59 have a HeroMonsterTargetManager, 176 an `m2sensor`, 210 a `safety_emitter`.
- Beastmaster:
  - cl_dist 3, cl_danger 1, cl_flag_attack 1.3, cl_flag_protect 1, cl_flag_explore 1.3, cl_theft 0, cl_building 1, cl_research 1;
  - armour high, weapon high, action max, potion_health max 5, potion_mana min 0;
  - ViewRadius 25 with 4 visors; safety_emitter 15 / 10.
- Rogue: cl_danger 0.6, cl_flag_protect 0.8, cl_flag_explore 1.4, `loot_relations building 2.0`, `theft_relations unit 7.0`, weapon max, elixir_speed high 3.
- Maps: 58 .mi files, all with a 32×32 safety field, and 199 `defflagcosts` blocks, all zero.
- `hero_default.inc`, `hero_monster_default.inc` and `peasant_default.inc` are included by no shipped file [I unused].

### 5.10 Open points

- [U] The order of the hero spatial query in 0x5975e0, which decides who gets the rounding remainder; the split itself is equal.
- [U] The order in which emitters run on 0x6ad095.
- [U] SetExploreFlagAction 0x5957d0, and how ExploreFlag's cost and days are set. The code assumes the order rules.
- [U] Who appends to `Order::heroes` (the tasks, at quest start, §4) and when entries are removed.
- [U] 0x4fcd80, which gates the armour/weapon purchase; the bottle "price" source in 0x4fb020; the internals of 0x4fb2b0 and 0x4fa9c0.
- [U] LootObserver, LootPickup and RandomizerLootPickUpStrategy, beyond the fact that CollectLootTask candidates are scored by the Loot term (gather 0x529880, §4).
- [O] `cl_building` and `cl_research` are only touched by the saver 0x4c0d20, the loaders 0x4c0fc0/0x4c13d0, the DDA 0x4c2830 and the copy 0x4c2cd0; Evaluate 0x4c2580 dispatches on the task prototype and never reads +0x24/+0x28 (MCP procedure_assembly ev_6b4afb3a6dba7d59d0754dfbd1f9a7b59d93504f4ddbbfdde643a4e9eb0f685f), and no f32 read of HeroBehaviour+0x208/+0x20c exists in exe-decomp all.c. `building` and `research` are keys the loader skips (5.2).

## 6. Buildings

Code: `m2_game::buildings`.
Tags: **[O]** observed in code (address given), **[I]** inferred, **[U]** unknown.
All addresses are Majesty2.exe (MSVC8, x87 with 53-bit precision). Health math runs in
f64 and is rounded to f32 wherever the game stores a dword (`m2_sim::num::st`).

Sections 6.10 to 6.12 summarise the guards, spawn and hire modules; their full notes are
§6.16 to §6.18.

### 6.1 Settings (module `consts`)

| setting | address | compiled | shipped .con | reader |
|---|---|---|---|---|
| m2Repair_Speed | 0xac8f2c | 1.0 | 45 | RepairBuildingTask, `fmul` at 0x51bdf2 |
| m2MagicRepair_Speed | 0xacb19c | 30.0 | 15 | Building quant 0x549af5 |
| m2Repair_DeltaMood | 0xacb16c | 50.0 | 20 | 0x543c50, 0x543c89 |
| m2Building_CanBeAttacked | 0xacb1cc | 30.0 | 12.0 | Building notify 9, 0x54b103 |
| m2BuildingSOS | 0xacb07c | 50.0 | 50 | 0x54b17a |
| m2BuildingSOSTime | 0xacb0ac | 20.0 | 12 | 0x54b4db |
| m2BuildingSOSCounter | 0xacb0dc | 2 | 2 | `idiv` at 0x54b147 |
| m2BuildingsDistance | 0xabf310 | 1.5 | 0.8 | placement 0x4c9d30, 0x4ca090 |
| m2SpecialBuildingZoneWidening | 0xabf370 | 1.0 | 1.4 | no reader (only xref is the init store at 0x85e701) |
| m2UnitUpgradeDelay | 0xacba5c | 1.0 | 0.5 | 0x5817c0 (hire) |
| m2Brownie_UnhappyTime | 0xabf2dc | 60.0 | - | Brownie quant 0x4c91b3 |
| m2GrassRemoveAreaScale | 0xacb10c | 0.5 | - | 0x545980 |
| m2GrassRemoveProb | 0xacb13c | 30.0 | - | 0x545980 |
| m2DefaultUpgradedUnitTreasures | 0xacb5c4 | 100 | 600 | DelayedUnitUpgrade 0x564720 (economy) |

`BuildingSettings::default()` uses the shipped values; `compiled()` uses the exe defaults.
The spawn finder has its own settings struct (`spawn::finder::FinderSettings`).
The "compiled" column is [O]: the static initialisers that store these values (for
example 0x85e701 `fstp` into 0xabf370) are not inside any Ghidra procedure, but every row matches
`consts::SETTINGS`, whose 189 defaults were read from the initialiser stores (§1, ev_bd90a37a2b6aacbb872f8d62f80f54922f6ae81d4391223110d1446280e20d2b).

REA evidence: exe-decomp 0x51bb70.c, 0x549820.c, 0x543c40.c, 0x543c70.c, 0x54b080.c, 0x4c9150.c,
0x545980.c, 0x5817c0.c, 0x564720.c, 0x4c9d30.c, 0x4ca090.c (each names its setting);
MCP inspect_native_instruction ev_9c44dbdcb2d63c93c2b9c05c13477ac44c5178335b24bc8a7cfca495e9851656
(0x51bdf2 `fmul [0xac8f2c]`), ev_aff0f141eddf81cb608d37ab672b0ea682c7b5401cbe1ffda452b0acb49f7ce2
(0x54b4db `fld [0xacb0ac]`), ev_726ba676cb7a37a8b88ce7f8eb53062d63e5551d41e2e77d3a7c24d2ad82e290
(0x85e701); xrefs ev_af5be6988823e9561549448b9d04af6990bb379964fb48681ea44c8c7ebc38a4 (0xabf370: only
0x85e701).

### 6.2 The Building extender (module `building`, loader in `defs`)

Constructor 0x546c90 [O]; the shared BuildingLogic/Guild part (0x413630) sits at +0x20.
Fields used here: +0x24 building_value (f32), +0x28 Brownie, +0x4c "stop magic
construction" flag (set by 0x542db0 on notify 0xc, which also raises event 0x6ad10c),
+0x50 visual state (starts at 5), +0x54 owner-guild link (0x543730), +0x5c guild unit list,
+0x74 in_build (starts at 1), +0x75 can_attack, +0x80 first-quant flag (1), +0x81 (0),
+0xa8/+0xb0 a list that blocks the spawner tick (spawn docs), +0xc0 last health percent,
+0xc4 one-piece price (-1.0), +0xc8 stamp, +0xe4 stampset, +0xf8 sos (24.0, use not
traced), +0xfc SOS hit counter, +0x104 force points, +0x138 population points,
+0x13c has_static. [O]

Def loader 0x548100 [O] reads, from every `building` node in file order: dummy, sos,
sos_counter, brownie, force_points, guildentity, lastupdatedhealthpercent,
onepiecebuildhealthpercentprice, stampset, stamp, has_static, cashmachine, building_value,
castlecashmachine, population_points, ownerguild, vismanager (skipped), can_attack, version,
attachedunit/visitingunit (skipped), in_build. Most are save-game keys; the shipped defs use
has_static, building_value, stamp, the cash machine (economy) and version.

Install data (test `defs::install_building_defs`): 109 of the 6,636 defs have a `building`
node. building_value is 0.5 in 31 defs, 0.2 in 10, 1.0 in 2, and absent in 66. Seven defs
carry the class tag `magic_construction`: guild_mage, magic_bazaar, mks_guild_lich,
mks_magic_bazaar, mks_tower_lich, tower_magic, unique_fatherfrost_temple.

DDA_Handle 0x545f80 is only the debug inspector. Its predicates are the ones used below:
built = !in_build; constructing 0x544290; upgrading 0x544400; damaged 0x5442b0; current
upgrade 0x543a40 = Upgrades+0x208. [O]

REA evidence: exe-decomp 0x546c90.c (vtable `Game::Building::vftable` at +0x20, +0x80 = 1, +0x81 = 0,
+0xc4 = -1.0, +0xf8 = 24.0, +0xfc, +0x134, +0x138, +0x13c), 0x413630.c (BuildingLogic part: +0x50 = 5,
+0x74 = 1 at Building offsets), 0x548100.c, 0x545f80.c, 0x544290.c, 0x544400.c, 0x5442b0.c, 0x543a40.c;
MCP address_name ev_aae269cfbdd5f424485e1d952a257c907a8ab5a48bcfcc137f9d6a63f8b84bb7 (0x897750 =
`Game::Building::vftable`).

### 6.3 How a placed building gets built

1. **Purchase** (economy owns it): BuyBuildingOrderCallback 0x586580 raises event
   0x6ad1f2, spawns the def raw through eSpawn manager 0 at the chosen position and
   direction, sets the nationality (0x65c980), links it to the guild (0x543730) and raises
   event 0x6ad10d. [O]
2. **Spawn** (NC_Spawn 0x547850): if health percent is already >= 100, in_build is cleared
   (map-placed buildings start finished). It raises events 0x6ad106 / 0x6ad107, sets the
   owner's +0xb4 byte to 2, sets the cash machine level (0x543b50), and 0x546e00 spawns the
   ground stamp and an `m2dummy` entity with a `buildground` extender (zones copied,
   obstacles disabled) unless stampset. [O] On this path 0x54e8b0 -> 0x545980 clears grass,
   which **draws synced RNG** (§6.8). The starting health of a bought building is not
   traced [U]; health comes from the RPG row named in `{"Health" {value_new {rpg_building}}}`.
3. **Construction progress is health.** There is no separate progress value. Each
   repairing peasant adds `f32(delta * m2Repair_Speed)` on every second quant [R: a
   rendering-agent recording, 349 of 350 gaps between one peasant's adds are two quants,
   so about 22.5 health a second; castle 600 -> 1339 in about 36 s. O: the task is
   processed from the behaviour's update, due every `m2Behaviour_UpdatePeriod` 0.1 s
   (0x4b68a0), every second 50 ms quant; the port adds on each process (it had also
   skipped every other process, half the rate: 11.25 a second;
   `repair_adds_22_5_health_a_second`)] through Health.Add
   (0x443070 -> 0x443010: f32(value + amount) clamped by 0x442f50 on a copy of the bounds;
   then SetValue 0x56d260 stores it, again through 0x442f50, unless Health +0x2d or +0x2e is
   set, and raises event 0x6ad122 with the change), as long as
   `max > value` (RepairBuildingTask 0x51bb70, asm 0x51bdea..0x51bdfb; owned by "tasks").
   At 45/s with n peasants the time is about `(max - start) / (45 n)` seconds, quantised
   per quant (`building::quants_to_complete`). [O]
4. **Magic construction** (0x549acb..0x549b37): every quant, if +0x4c is clear and the
   owner has the class tag `magic_construction` (0x571fe0), the building adds
   `f32(delta * m2MagicRepair_Speed)` to its own health. This happens whether it is being
   built, upgraded or repaired. [O]
5. **Pieces**: when health percent rises, 0x547a30 makes building pieces appear, spreading
   the 95 % band over the piece count (cosmetic). Which pieces show, how they are built and
   broken, and the static meshes of whole buildings are in
   [render/buildings.md](render/buildings.md) (`m2_world::pieces`). [O]
6. **Completion** (0x547a30 -> 0x544420): when in_build is set and health percent is
   >= 100, the scaffold pieces are removed, in_build is cleared, event 0x6ad110 (building
   finished; the jailer listens) is raised, bit 0x2 of an extender's +0x28 is cleared (index
   0x4f8b40), and Upgrades 0x53b720 applies the slot of the level just built (§6.7). [O]

REA evidence: exe-decomp 0x586580.c (events 0x6ad1f2, 0x6ad10d), 0x547850.c (0x6ad106, 0x6ad107,
+0xb4), 0x546e00.c, 0x54e8b0.c, 0x51bb70.c, 0x443070.c, 0x443010.c, 0x56d260.c, 0x549820.c (0x571fe0
tag test, `delta * [0xacb19c]`), 0x547a30.c, 0x544420.c (0x6ad110), 0x53b720.c; MCP
inspect_native_instruction ev_9c44dbdcb2d63c93c2b9c05c13477ac44c5178335b24bc8a7cfca495e9851656
(0x51bdf2 `fmul [0xac8f2c]`).

### 6.4 Building state (0x5448e0) and notify 0x5d

The tests run in this order [O]: in_build and level > 0 -> 4 Upgrading; !in_build and
hp >= 95 -> 0 Ready; in_build and level == 0 -> 1 Constructing; then, only for a building
that is not in_build or has level > 0: 5 <= hp < 95 -> 2 Damaged; hp < 5 -> 3 Ruined;
otherwise 5 (NaN health, no Health, or in_build with a negative level). The quant 0x549820
compares the new state with +0x50. On a change it sends notify 0x5d {old, new} to the owner
and to the entities of two lists of another extender (index 0x429310, lists +0x24 / +0x3c)
and stores +0x50. The building's own notify handler 0x54b080 passes 0x5d to 0x5431f0, which
starts or stops effects (0x71bb70) for states 1 and 4. `building::building_state`.

REA evidence: exe-decomp 0x5448e0.c, 0x542f10.c, 0x544290.c, 0x5442b0.c, 0x544380.c, 0x543a40.c,
0x549820.c, 0x54b080.c, 0x5431f0.c. Corrected on 2026-12-23: Constructing tests level == 0 (was
"in_build -> 1"), and the effect start sits in the 0x5d handler, not in the quant.

### 6.5 Health-percent pipeline (0x549820 per quant; 0x548fc0 on a hit)

**Checked at run time** (8.0): 19,337 calls of 0x542f80 (18,644 with a zero hit vector, three draws each) make the draws of `piece_direction`, and the 18,004 recorded with their direction match it to the bit. The x256 scale when the percent did not fall is observed too (17,493 calls); the falling factor (pow) is not modelled.

`building::HpTracker::update` [O, asm 0x549c28..0x549ee3]:
- `p = value / max * 100` in f64; `pct = f32(p)`. When Building +0x80 is set, 0x546400 runs
  first and the percent is re-read from its f32 store (0x549c43 / 0x5490ae), so the change
  test below sees `pct` (`reloaded`).
- Nothing happens unless `|last - p| >= 1e-6` (NaN passes).
- Fire thresholds 0x547320(last, pct) and smoke 0x542af0 run first (0x549c98; on a hit
  0x5490ff). Crossing 25, 50 or 75 % in either direction starts effects through 0x71bc50 ->
  0x71bfb0 -> 0x71bcc0, which makes one synced draw per effect node with a non-empty variant
  list (`(s>>8) % n`, drawn even when n = 1) [O]. These draws come before the piece draws; the
  caller supplies them through `fire(last, pct, rng)`, since the effect data is not modelled.
  Which effects start or stop is `building::fire_change(last, pct, in_build, level)`: while
  in_build, level 0 (first construction) does nothing and a level above 0 (an upgrade) stops
  every `fire_25_` / `fire_50_` / `fire_75_` effect; otherwise health at or below 0.001 %
  (not NaN) stops them all; falling (`pct <= last`) starts threshold `t` when
  `last >= t > pct` (0x547100 with the prefix); rising stops the effects whose tag name starts
  with the prefix of each `t` with `last < t <= pct` (0x71bc50). Checked against 30,797 calls
  (8.0) [O]; none of the 92 recorded starts drew from the synced generator.
- If `pct < 95 <= last`, has_static is set and +0x81 is set, the building leaves static
  mode (0x549d49): +0x81 is cleared, its static pieces are hidden (0x53faa0) and the others
  shown (0x53f980), see [render/buildings.md](render/buildings.md) [O]. The other branch
  conditions at 0x549cdf..0x549d1b are always true for real numbers (dead code).
- 0x542f80 always runs next. With a zero hit vector (always the case on the per-quant path)
  it makes **three synced draws** r1, r2, r3 and builds the piece direction
  `x = 5 - (r3>>8)%10`, `y = 5 - (r2>>8)%10`, `z = -5 - ((r1>>8)%10)%5`, normalised. A NaN
  hit also takes the draw branch (`test ah,5; jp` at 0x542ff6). A vector with
  `len² <= 1e-10` (f32 at 0x9b92c4) is not normalised; the result is geometry.dll
  `Vec3::K` = (0, 0, 1) (0x54317d). The scale (x256, or x(pow(...)+1)x256 when falling) is
  cosmetic. `building::piece_direction`.
- If `pct <= 0` (or NaN), 0x547eb0 runs (destroyed) and last is not updated. If
  `pct >= last`, 0x547a30 runs (rising, completion). Otherwise 0x5485c0 runs (falling).
  Both handlers run before +0xc0 is written and read the old value (the piece price
  +0xc4 = (P - last) / pieces, at least 1e-7; `HpUpdate::prev`). Then `last = pct`.

So every quant in which a building's health percent moves (construction, repair, magic
construction, damage) uses three synced draws. Which entities run the per-quant part depends
on a scene flag (entity +0xb4 bit 20) [U].

REA evidence: exe-decomp 0x549820.c (gate `+0xb4 >> 0x14 & 1`; +0x80 -> 0x546400; `1e-06` change
test; 0x547320, 0x542af0, then 0x542f80; `pct < [0x9b92c8] <= last` with +0x13c and +0x81; 0x547eb0 /
0x547a30 / 0x5485c0 and the +0xc0 store), 0x542f80.c (three draws, `5 - %10`, `-5 - %10 %5`,
threshold 0x9b92c4), 0x548fc0.c, 0x547320.c, 0x71bc50.c; MCP read_bytes
ev_64e2d4a7a3a8aca3189b1a344e55c50a602a7f519c4210a125a89b7aa6ce9c8e (0x9b92c4 = 0x2edbe6fe, 1e-10 as f32).

### 6.6 Attackability, SOS, hits

- Notify 9 (quant), 0x54b0f4 [O]: `can_attack` becomes true once health percent is strictly
  above m2Building_CanBeAttacked (12 %), and never resets. Then the quant 0x549820 runs.
- Notify 0x47 (hit), 0x54b120 [O]: 0x548fc0 handles the hit (effects at the hit position;
  the health pipeline gets the hit direction, so it makes no draws when that direction is
  non-zero). If the hit had an attacker, `hits += 1`. When `hits % m2BuildingSOSCounter == 0`
  (C remainder; the game would divide by zero with 0) and health percent is below
  m2BuildingSOS (or NaN), the SOS runs over the units inside the building (list at extender
  0x4d3550, +0x9c..+0xa0). Only heroes (0x572060) with a Unit extender (0x415590) take part.
  Three cases, by the Unit fields that point at a building (compared by entity id +0xa8):
  if Unit +0x50 is this building, the hero gets the tag "test_fearless" and a perk (0x66dfc0,
  notify 0x54b9d0; console text "Ferlesses unit in building") so it leaves and fights; else
  if Unit +0x58 (owner building) is this building and its AI extender (0x48b090) has +0x64
  set, it gets a ProtectEntityTask with arguments (f32 bits 0x41233334 = 10.200001, 12.0
  from 0x8829a8, m2BuildingSOSTime) [O order, I meaning]; otherwise it is sent notify 0x48
  with the building (0x54b9b0 / 0x54b980) [U meaning]. `building::SosCounter`,
  `sos_protect_task_args` (the per-hero cases are not modelled).
- Destruction: BuildingDeath (vt 0x8988d0) and 0x547eb0 [O names only; not traced further].

REA evidence: exe-decomp 0x54b080.c (case 9: `[0xacb1cc] < pct` sets +0x75, then 0x549820; case
0x47: 0x548fc0, +0xfc counter, `% [0xacb0dc]`, `pct < [0xacb07c]`, the three hero cases),
0x54b9b0.c, 0x54b980.c; MCP inspect_native_instruction
ev_aff0f141eddf81cb608d37ab672b0ea682c7b5401cbe1ffda452b0acb49f7ce2 (0x54b4db `fld [0xacb0ac]`), read_bytes
ev_eaea5a2bb412ee4bc4f99078205ce61e1e6ea92420bd9e1b90c668a66fc60faa (0x54b4a8..: SOSTime, then
`fld [0x8829a8]`), ev_0af7e561da75e56bd07678de25adfa6e23df47bc73229392c04743ce87ab073e (0x8829a8 =
12.0); address_name ev_859d4ec73e50721085921a027343153da3d287072ae060823a5e45cbf0216c64 (0x8988d0 =
`Game::BuildingDeath::vftable`).

### 6.7 Upgrades (module `upgrades`)

The def form is `{"Upgrades" {available {slot}...} {currentupgrade n} {max_upgrade n}}`.
Slot keys: cost (resource/amount pairs), money, health (<= 1e-6 loads as 0),
building_value, add_action, remove_action (loader 0x53b800, slot reader 0x53afc0) [O]. At
most 5 slots. In the install, 97 defs have an Upgrades node: 61 are empty, 17 have 1 slot,
19 have 2 and 1 has 3; all slots together hold 10 add/remove actions. Castle: money 75 /
150, health +1000 / +1500, building_value 1 / 1, cost money 2000 / 4000.

- **Max level** 0x53bb40: `max_upgrade` if it is not -1 (capped at the slot count); else,
  if the scene's UpgradesLimitations extender (0xacadcc; 0x53ca40 / 0x53cad0) gives a limit
  L, `min(slots, L - 1)`; else the slot count. [O] `max_upgrade` (+0x210) is the
  entity's: a map entity's `{"upgrades" {max_upgrade N}}` overrides the def's. Eight
  campaign maps set it on the castle (11_tutorial, 12_trade_posts, 21, 22: 0; 13, 14, 23,
  24: 1; m2tool grep). On 12_trade_posts the castle stays at 1500 of 1500 for 677 s under
  the Kingdom Bot with 50000 gold [R, kai-tp-3824], where the port had upgraded it at 25 s
  and its peasants spent a minute on the 1000 new health before the guilds
  (`World::upgrade_cap`, `install_12_tradepost_mission_shop`).
- **Check** 0x53bc70 / 0x53b180 [O]: at max (max <= current, unsigned) -> 1; not ready while
  the pay flag +0x20c is set -> 5. Then 0x53b180 gets the pay flag: only when it is set,
  owner without kingdom (nationality +0x2c clear) -> 2 and cannot afford (0x4b1220) -> 3.
  Event 0x6ad115 is always raised; a veto gives 4 only when the pay flag is set. Else 0.
- **Start** GotoNextUpgrade 0x53bcf0 [O]: max health += slot[current].health (0x53b750 ->
  SetMax 0x56d5b0; the value stays, so the percent drops); announced (+0x204) = 0; subscribe
  to the 0.5 s infrequent quant (0x48f450); pay (0x53b270 -> 0x4b1280); current += 1. Then
  Building 0x5467f0(level) sets +0xc4 = -1, the pieces up to the level, +0xc0 = the current
  percent (so the drop is not seen as damage) and in_build = 1. Zones whose names end in
  `_l<digit>` are switched (0x53ade0). 0x432390 pushes overlapping entities out; this draws
  two synced values (0x421ac0) only for an entity whose push direction is shorter than 0.01
  [O]. 0x53be00 is the same without payment; 0x53bdb0 loops it to reach a given level.
- Peasants then build the building up to the new max (state 4 -> 0).
- **Built** 0x53b720 (from completion 0x544420): if current-1 >= 0, slot[current-1] is
  applied (0x53b2e0): TreasuresGenerator money (0x724880(0, money)), ActionManager add_action
  (0x70d110) and remove_action (0x70c900). [O] The world applies it when construction
  completes (§7.5.5).
- **Announce** 0x53af10 (infrequent slot 1 of vt 0x896d54): once the building is Ready, it
  sets announced = 1, raises event 0x6ad114 {building, level} and unsubscribes
  (0x48f100). [O]
- NC_Spawn of Upgrades (0x53b6d0, notify 7) re-applies the `_l<level>` zones (0x53ade0). [O]
- **Building value** 0x543a90 (from the spawn code, §6.17): Building+0x24 plus the
  building_value of every slot below the current level, summed without rounding.
  `Upgrades::building_value`. The city value 0x538690 adds these into an f32 over the
  BuildingObserver list (`spawn::prereq::city_value`).

REA evidence: exe-decomp 0x53b800.c, 0x53afc0.c, 0x53bb40.c (+0x210, scene extender 0xacadcc,
`L - 1`), 0x53bc70.c, 0x53b180.c (pay flag argument, 0x6ad115), 0x53bcf0.c (0x5467f0, 0x48f450),
0x53b720.c, 0x53b2e0.c, 0x53af10.c (0x6ad114), 0x53b6d0.c, 0x543a90.c, 0x538690.c; MCP address_name
ev_a3e2ec5b71d077306fbe02b9fc8900a9681d30cfec4e8b62a1a34e37fb13e1c7 (0x896d54 = `Game::Upgrades::vftable`).
Corrected on 2026-12-23: the kingdom, cost and veto results apply only with the pay flag
(`Upgrades::check`).

### 6.8 Grass removal at construction (0x545980): synced draws

This is called on the spawn path (0x547850 -> 0x546e00 -> 0x54e8b0 -> 0x545980) when the
grass manager is active [O]. It takes the building's "Construct" zone box (0x42ffe0), widens
it on each side by `m2GrassRemoveAreaScale x size`, and walks the grass cells of the outer
box. Cells whose centre lies inside the inner box are cleared. Cells in the margin ring
**draw one synced value each** (asm 0x545cc4..0x545d09): `k = (r >> 8) % 200`, the FPU
value on the stack (0.5, [I]: Ghidra shows 0.5 kept on the x87 stack through the loop) is
multiplied by k and truncated (`_ftol` 0x7f3840) to a percent 0..99, and the cell is cleared
when that percent is below m2GrassRemoveProb (30) [O except the 0.5 factor].
`building::grass_margin_cleared` models one cell. The number of draws depends on the grass
grid (cell size at grass manager +0x10), so a native port needs the grass map or must
reproduce the cell count; the cell walk itself is not modelled.

REA evidence: exe-decomp 0x545980.c ("Construct" zone via 0x42ffe0, `* [0xacb10c]`, cell size
+0x10, the inner/outer box tests, the inline draw, `_ftol` 0x7f3840, `< [0xacb13c]`; Ghidra keeps
0.5 in an x87 register through the loop), 0x54e8b0.c, 0x546e00.c; MCP read_bytes
ev_9cfdc72022945774b3ac112de592ac26f8235a7349ae3464364e46adf9012c4c (0x545cc4: LCG step, `shr 8`,
divide by 200 through `mul 0x51eb851f` and `imul 0xc8`, `fimul` of the remainder into ST0, `_ftol`,
`fcomp [0xacb13c]`).

### 6.8.1 Trees under a new building (BuildingSpawnEffect_WoodCutter)

The same spawn path also sends event 0x6ad10f with the building (end of 0x54e8b0) [O].
`building_spawn_effects` (ctor 0x5397d0; 0x539730 makes one effect per factory in the list at
DAT_00a0f6dc: WoodCutter 0x42f380, DonkeyKiller, EntityPreparer) runs slot 3 of each effect on
it (0x5396d0 -> 0x539640) [O]. WoodCutter's slot 3 is 0x42f8f0 (vftable 0x8843c8): it takes the
building's `build_area` zone (none: "Can't find build area zone in building"), grows both half
extents of the oriented box by 1.5, intersects the scene with it (0x42f8a0, `_IntersectMain`
mask 1) and calls 0x65d850 on the `tree_extender` (`Game::Nature::Tree`, id DAT_00a0f0dc, name
0x65dec0) of every hit entity [O].

0x65d850 ("FallDown") [O]:

1. Unless the tree already has a `SoftDeleter`, it gets one (0x745080 -> 0x744ff0) with the
   tree's FadeTime: the run ends `round(FadeTime * 1000)` ms on; 0x744ca0 draws the entity at
   `max(1 - (FadeTime - left) / FadeTime, 0.01)` and deletes it at the end. Every tree def says
   `{FadeTime 9}` (`properties/tree.inc` and 24 more) [O, game data].
2. With no `position` in the current notify script, three synced draws make a direction
   `((r >> 8) - 8388608 + 0.5) * 2^-23` each (constants 0x9c381c, 1.1920929e-07), taken as z, y,
   x in draw order; it is normalised in 3-D, and below |d|² = 1e-10 (0x9c3818) the x, y of K
   (0, 0) are used.
3. The pillar simulator gets flag 8 and SimulationTry(owner, 1, "FallDown") runs; on success a
   fourth draw is made, then with |d.xy|² <= 1e-5 the axis is I's (1, 0) unscaled, else d.xy is
   scaled to `(r4 >> 8) * 7.490141e-08 + 1.0681416` rad/s. The body's angular velocity is
   K x (d.x, d.y, 0) = (-d.y, d.x, 0) (the top moves along d), linear damping 0.

The spawn path runs for every building that enters the world: notify 7 of the building extender
(0x54b080 -> 0x547850) [O], taken to be the start each entity gets, map-loaded or spawned [I]. A
tree still fading is still an entity, so a second building over it hits it again (four more
draws, a new spin; its SoftDeleter is kept) [O by the code path].

Port: `m2_game::buildings::spawn::effects` (`fells`, `fall_spin`, `fall_angle`,
`fade_opacity`) and `World::fell` (at load for the map's buildings, in `spawn_building_at`).
The draws come from `World::rng` in the game's order; `World::felled` (saved, STATE_VERSION 26)
keeps each tree's felling time and spin. The tree's static draws are hidden from the felling on,
and `game::falling_trees` draws a copy of them turned about the foot and faded for 9 s. [I]: the
hit is the trunk point inside the box (the trunk cylinder is left out); trees are visited in map
order (`_IntersectMain`'s order is not read); SimulationTry is taken to succeed (every tree has
`simulator.pillar {able 1}`); the topple is a rod of the tree's height turning about its foot
under gravity from the drawn spin, stopping at 90° (physics.dll's pillar body is not read). In
single_01 no map building stands over a tree; the felled trees come from spawned buildings (the
east peasant house of the real game stands where the port kept a tree). Tests:
`woodcutter_box_is_half_as_big_again`, `the_box_turns_with_the_building`,
`the_spin_follows_the_draws`, `the_tree_falls_and_fades`.

### 6.9 Brownie (building mood, Game::Utils::Brownie at Building +0x28)

Ctor 0x4c8f00 [O]: mood 80, lower bound 0, no upper bound, scale max 100, factor 1.0.
- The per-building quant 0x4c9150 (from 0x549820 when the scene is in game mode, and from
  0x54a2c0) is skipped while the visual state +0x50 is 5. With `f = 1 - hp/maxhp` in f64: if
  `|f| <= 1e-5` the mood is set to 100; otherwise mood = f32(mood - (100 /
  m2Brownie_UnhappyTime) x factor x delta x f) (asm 0x4c91aa..0x4c91c3), then the clamped
  store.
- The repair step 0x543c70 (from RepairBuildingTask 0x51ba60) sets mood = f32(mood +
  m2Repair_DeltaMood) and factor = f32(factor x k); factor snaps to 1.0 when within 0.01
  (0x4c8df0). 0x543c40 (from 0x4e4cf0) only adds the delta. With no upper bound the mood can
  pass 100 while repairs continue. `building::Brownie`.
- Readers [O]: RepairBuildingTestFunctor 0x51c1f0 takes a building only
  when 0x4a3cd0 finds the mood below its scale (100), unless the building's
  Home list holds the asking peasant (flag +0xc, 0x56ba50) (MCP
  procedure_assembly ev_63ecade5…). PeasantExit 0x4e4cf0 puts the peasant
  on that list (0x56be80) and cheers the mood; RepairBuildingTask OnStop
  0x51bac0 multiplies the factor by 2.0 (undoing the start's 0.5), takes the
  peasant off the list (0x56bc00) and, when the building is still hurt and
  no other peasant is left on its Home list, caps the mood at 80 (0x4c9120). The Home list (+0x3c..+0x40) holds the claimers and repairers only: its adders are PeasantExit/Break, RepairBuilding OnStart and 0x5101c0, 0x522c90 [U] (MCP procedure_callers ev_99433802…); residents are not on it. [R mood.js,
  single_02 45888: the castle's mood 138 falling 0.75/s at 823/1500 health,
  factor 1 -> 0.5 at each repair start and back to 1 at its end; exit3 trace:
  the castle at 1270/1500 refused 208 of 211 times for its mood.] So one
  peasant at a time repairs a lightly hurt building, and only once its mood
  has fallen below 100. Port: `Ent::mood`, `ai::repair_stop`,
  `ai::claim_repair`.

REA evidence: exe-decomp 0x4c8f00.c (`Game::Utils::Brownie::vftable`, +8 = 80.0, +0xc = 0, +0x10 =
100.0, lower-bound flag 1, upper-bound flag 0, +0x18 = 1.0), 0x4c9150.c (skip when +0x50 == 5,
`|1 - hp/max| <= 1e-05` -> 100, else `mood - (+0x10 / [0xabf2dc]) * factor * delta * f`, store
0x442f50), 0x549820.c, 0x543c70.c, 0x543c40.c, 0x4c8df0.c, 0x51ba60.c, 0x4e4cf0.c.

### 6.10 Guards, jailer, sewers, graves, parts builder, KingdomAI (module `guards`)

Full notes in §6.16. Highlights:
- GuardPoint loader 0x56e650: the zone radius is accepted when >= 1, the guard radius when
  >= zone + 5.
- Patrol points 0x56e280 make one synced draw when `trunc(guard - zone) != 0`.
- A guard serves its owner building's guard point.
- The jailer re-homes hero occupants on events 0x6ad110 / 0x6ad11c.
- Sewers follow a level chain: 0x53d420 deletes the entity and spawns the next level.
- GraveManager 0x5a48b0 keeps up to 32 dead heroes per kingdom (8 kingdoms). This feeds the
  spawn prerequisite `dead_heroes` (0x686d40: `min <= count < max`).
- PartsBuilder is the tavern's party state.
- KingdomAI (0x674a00) is an off-by-default debug bot that uses the non-synced `xRnd::std`.

REA evidence: see §6.16.

### 6.11 Spawning (module `spawn`)

Full notes in §6.17. Highlights:
- `gamedata/spawn/global_spawn_settings.set` exists in 2 mounted copies (34 and 91
  programs). The game loads only the resolved file (0x4a0420), so the last copy (91
  programs: 62 unit, 29 building) applies.
- Programs: count "min max" (one draw only when min != max, 0x687d40), spawn time, max count
  (default 16), First wave, gold; unit type (Nationality, level, AI task, postspawn);
  building type (Rand turn: one draw, uniform in (-RT, RT]; Remoutness default 8).
- Lair executor 0x68bbf0 (f32 timer, not saved) and city executor 0x68f840 (prerequisites
  are checked before the timer advances).
- The place finder 0x6852a0 reshuffles a 1,936-cell spiral table on every request: 1,932
  synced draws with the defaults. That order is per process and not saved, which is a
  desync risk on load.
- City value 0x538690 is `f32` accumulation of each owned building's value (§6.7)
  over the BuildingObserver list; the prerequisite passes when `Min <= v < Max`.
- Owner killed (notify 0x50): one draw picks a postspawn unit program.

REA evidence: see §6.17.

### 6.12 Hiring, production, residents, research (module `hire`)

Full notes in §6.18. Highlights:
- After economy accepts an order: ProductionManager create 0x57edd0 places the trade order
  at once (0x57d390 -> 0x589400) and queues the request (at most 4 per queue, event
  0x6ad183). The seller quant 0x589810 advances only the front order of each of its 15
  lists: `progress = f32(dt / time + progress)`, or 1 when `|time| <= 1e-5` (0x44b000). At
  progress >= 1 the commodity callback runs and event 0x6ad182 is sent; the PM completes at
  most one request per queue per quant (0x57df70, event 0x6ad184), one quant behind.
- "Production time" comes from `set/trading/shops.set` (298 items; e.g. hero_hunter 10 s).
- Hire 0x5862a0: spawn at the `door_p` bone (else the seller position), place with 0x421ac0
  (2 synced draws only when the spawn point is within 0.01 of the origin), copy the kingdom,
  move the population reservation to a member, SetOwnerBuilding 0x716fc0. No level is set.
- Home 0x89b264 (residents sorted by level, enter/leave events 0x6ad112/0x6ad113),
  KeepPopulation (1.5 s infrequent; schedules missing units at 15 s + 2 s each, no draws),
  PopulationManager (free = max - reserved - members; a building adds its
  population_points on 0x6ad110), DelayedUnitUpgrade (m2UnitUpgradeDelay, then a swap
  sequence), TemporaryActionHolder, and research (inventions graphml: 156 entries, 30
  edges; CanInvent 0x642170 requires level <= Upgrades+0x208 + 1).

REA evidence: see §6.18.

### 6.13 Passage-cost areas of buildings (for m2_sim::cost)

No building component gives a passage cost as a number. What the defs give [O data, I use]:
- All 109 building defs have exactly `{"zones" {ObstacleID "fly_over"} {body {proper body
  sensible} {permit body}}}`. The obstacle class is named by `ObstacleID`; the shape is the
  model's own bodies (the `body` list names which body sets count). The cost per class must
  come from the scene's obstacle tables, not from the def.
- A second `zones` node with `{Collider "can_stir"}` (from the selection-box include) and the
  `volumes` node (`selection_box1..5` with `able` flags such as `obstacle 0`, `overlap 1`)
  describe selection volumes, not obstacles.
- `{"placer"}` is empty in the defs: the placement rules are code (m2BuildingsDistance in
  build-area sizes, readers 0x4c9d30 / 0x4ca090; prohibited zones and nations are classes I
  did not trace). The build area comes from the model (BuildAreaStorage, not traced).
- `{"structure" {place "<dummy>" "<model>"} ...}` lists the static pieces per level (`_l0`,
  `_l1`, ...); upgrades switch zones by the `_l<digit>` suffix (0x53ade0).
- The ground stamp (`stamp "bg_castle"`) and the `m2dummy` + `buildground` entity spawned at
  0x546e00 copy the building's zones with obstacles disabled (terrain planing).
- The spawn place finder tests building OBBs against a disc (0x5387c0) and sewers within
  Remoutness (0x53cdd0); see §6.17.

REA evidence: exe-decomp 0x4c9d30.c, 0x4ca090.c (both name 0xabf310), 0x53ade0.c, 0x546e00.c,
0x5387c0.c, 0x53cdd0.c. The def contents above are shipped data, not RE claims.

### 6.14 Synced RNG draws in this area

1. Building quant 0x549820, when the health percent moved: first the effect-variant draws
   of 0x547320 -> 0x71bcc0 when 25, 50 or 75 % is crossed (one per effect node with
   variants), then 3 draws in 0x542f80.
2. Building hit 0x548fc0 with a zero hit direction: the same 3 draws.
3. Building spawn: one draw per grass margin cell in 0x545980.
4. Upgrade start: 2 draws per pushed entity with a degenerate push direction (0x421ac0).
5. GuardPoint patrol points 0x56e2cb: 1 draw (guards), then GuardTask 0x527dfc: 1 (tasks).
6. Spawn: count draw 0x687d40 (min != max); 1,932 draws per place request (0x6859b0); retry
   picks at 0x68ffa4; the building turn at 0x49e3db; the program pick on owner death at
   0x68a982.
7. Hire: placement 0x421ac0 draws 2 values (0x421b93 -> dir.y, 0x421bb3 -> dir.x) only when
   the spawn point is within 0.01 of the origin (a hire without a `door_p` bone, or an
   EntitySpawner spawn on its origin). No draws in the production queue, seller, KeepPopulation,
   PopulationManager, Home, DelayedUnitUpgrade, the action holder or research.

REA evidence: inline LCG steps (`* 0x7ff8a3ed + 0x2aa01d31` on `randomizer_exref`) in exe-decomp
0x542f80.c (3), 0x545980.c (1 per margin cell), 0x421ac0.c (2), 0x56e280.c, 0x527d50.c, 0x687d40.c,
0x68fe30.c, 0x49e3c0.c, 0x68a8d0.c; 0x432390.c and 0x5862a0.c / 0x68ca70.c call 0x421ac0; 0x6859b0.c
passes 0x685750 (queue A) or 0x685790 (queue B) to 0x685910. Those two helpers are not Ghidra
procedures; MCP read_bytes ev_8bbe2dadfd4532fcc4e2b98408e5d3ed9c31cae1722ca52009a4e7a1f5df0322 shows
0x685750 loading the synced randomizer pointer [0x87d0d0] and 0x685790 loading [0x87d07c]
(`xRnd::std`), each returning `(s >> 8) % n` and making no draw when n = 0. MCP procedure_assembly
ev_f1fb4ecfbda6112e207d70423b5f6000359389a1e2b5b3dbfe0a07e5b2703c8e (0x56e2cb draw in 0x56e280).

Port: `World::building_pieces` (each quant, before construction) and the
hit path in `fight::apply_hit` run `HpTracker::update` with the stored
percent (`Ent::hp_last`, Building +0xc0), so items 1 (piece draws only)
and 2 are made. [R] single_03 (rng-single_03-54328): game 2,078 piece
triples in 221 s, port 2,313 in 240 s (about 2,256 scaled to 240 s). [I]
The load quant makes no piece draws (the first percent is taken without
drawing). Items 3, 4 and the effect-variant draws of item 1 are not made.

### 6.15 Not covered / open

- BuildingConstructor, BuildingObserver (beyond the city-value list), BuildingCondition,
  BuildingPiece internals, BuildGround, BuildAreaStorage, PlacerHack,
  ProhibitedBuildingsZones/Nations and the placement test itself (only the setting readers
  are known).
- BuildingDeath (vt 0x8988d0) and the destroyed handler 0x547eb0 beyond their call sites.
- The meaning of the block at 0x549d49 (crossing below 95 %), of +0xf8 `sos`, of the
  ProtectEntityTask constants, and who reads the brownie mood.
- The starting health of a bought building; the exact compare in the grass draw.
- Building auto-respawn 0x54a2d0 (recreates a building keeping upgrades, spawners and the
  laboratory; debug/version path) is not modelled.

REA evidence: exe-decomp 0x547eb0.c, 0x549820.c (block at 0x549d49), 0x54a2d0.c; MCP address_name
ev_859d4ec73e50721085921a027343153da3d287072ae060823a5e45cbf0216c64 (0x8988d0 = BuildingDeath vtable).
- Spawn: EntitySpawner and SmartSpawn runtimes, SC_SetSpawnProg / SC_SetRndSpawnProg /
  SC_UpdateSpawner, BuildingSpawnEffect(s), AISpawnExecutor, save/load I/O (see
  §6.17).
- Guards: see the open questions in §6.16.

### 6.16 Guards, jailer, sewers, graves, party builder, kingdom bot

Tags: [O] observed in decompile/asm (address given),
[I] inferred, [U] unknown. Code: `m2_game::buildings::guards`.

#### Guard point (`Game::GuardPoint`, vt 0x89b4a4, size 0x38)

| off | field | default (ctor 0x56e0f0) | SDL name |
|---|---|---|---|
| +0x18 | delta angle, deg (f32) | 144.0 | deltaangle |
| +0x1c | start angle, deg (f32) | 0.0 | startangle |
| +0x20 | zone radius (f32) | 5.0 | zoneradius |
| +0x24 | guard radius (f32) | 10.0 | guardradius |
| +0x28/+0x2c/+0x30 | list of guard soft links / head / count | empty | guards (u16 ids) |
| +0x34 | debug info (bool) | 0 | debuginfo |

- [O] Loader 0x56e650 (LoadIt 0x56eed0) applies fields in file order, names compared lowercase.
  Zone radius is taken only if `v >= 1.0`, guard radius only if `v >= zone + 5.0` using the zone
  radius loaded so far; a refused value prints a warning and the old value stays. NaN is refused.
  Nothing re-checks the pair afterwards (guard before zone can leave guard < zone + 5).
- [O] DDA 0x56e3e0 (editor/console): zone radius taken if `1.0 <= v <= guard - 5.0`, guard radius if
  `v >= zone + 5.0`; "guards/count" read-only. Script SC_MakeGuardPoint (0x6c4d80 by name, 0x6c4ea0 by
  tag) creates/reuses the extender and writes both radii unchecked.
- [O] OnNotify 0x56dcc0: subscriptions only, plus debug circles (0x56dbc0). No tick, no timer.
- [O] Assignment: a guard's GuardTask (0x527d50, tasks area) uses the guard point of the unit's owner
  building (Unit +0x58 -> task +0x50 via 0x528220): castle for royal guards, towers, lairs. It adds the
  unit if absent (0x56dfd0), requests patrol points, resets its index (+0x3c), then makes the direction
  draw. Task end (0x5278a0) removes it (0x56e070; warning "Is not removed guard." if absent).
- [O] Patrol points 0x56e280: `n = trunc(guard - zone)` (fistp chop, low 32 bits). If `n != 0` ONE
  synced draw, `k = r24 % n`, else `k = 0`. Ring `R = f32(k + zone)`. Three points at angles
  start, start+120, start+240 (deg, kept in registers), `x = f32(cos(c*a)*R + ox)`,
  `y = f32(sin(c*a)*R + oy)`, `c = f32 0x3c8efa35` (0x9bab0c), owner position +0x54/+0x58. Then
  `s = delta + start`, `start = f32(s)`, and if `s >= 360` (unrounded) `start = f32(s - 360)` once.
- [O] PatrolTask 0x527120: defends when the 2-D distance from the guard to the guard point's
  building is `<= guard radius` (fsqrt, inclusive, NaN fails); the attack-in-zone params (0x526d00)
  use the GUARD's own position as centre with radii (zone, guard).
- [O] Building ruin conversion 0x544c30 deletes the extender. Debug text 0x570060 "Guards count".
- Data [O, install test]: 37 nodes in 36 defs (logovo_bear has two identical nodes; [I] both load into
  the same extender). Radius pairs per def: (20, 25) x27, (15, 20) x8 (castle among them),
  (12, 18) x1 (tower_guard). No def sets angles or debuginfo.

#### Jailer (`Game::Jailer`, eExtender at +8, vt 0x89b1dc, size 0x20)

- [O] Node `{"jailer"}` empty, in castle and mks_castle. DDA 0x56b1f0 and OnNotify 0x56b200 empty.
  Ctor 0x56b240 subscribes events 0x6ad11c and 0x6ad110 (handler 0x56b3c0). No timer, no RNG.
- [O] 0x6ad110 "construction finished" (0x544420 when Building +0x74 in_build clears): if data is set,
  castle Home occupants (Home ext +0x24..+0x28) from LAST to FIRST; each hero (tag "hero", 0x572060)
  for which Unit::FindHome (0x7172c0, units area) succeeds gets notify 0x56 (leave safe building).
- [O] 0x6ad11c "guild member deleted" (Guild::UnitsList 0x4135c0 on event 0x32e7; data = dead unit's
  owner building): occupants FIRST to LAST, no stop; each hero the building can take (0x449ef0: refused while
  Building +0xb0, the size of the piece set at +0xa8 (0x546400: the current level's `BuildingPiece`s whose
  `built` flag +0x3b is clear; the def reader 0x540880 names +0x39 `breakable`, +0x3a `broken`, +0x3b `built`),
  is non-zero and the upgrade index (0x543a40) is < 1; the port takes that as an unfinished first
  construction (`in_build` at index 0) [I];
  else the hire list must contain its type) gets notify 0x56, then that
  building as owner (0x716fc0). [O] 0x449ef0 has no kingdom check and every castle gets the event
  ([I] a hero in one kingdom's castle could join another kingdom's guild).
- Port (`world/jailer.rs` over `guards::jailer`): 0x6ad110 after each completed construction,
  0x6ad11c when a hero with a home dies; occupants = units inside the castle (entity id
  order [I]); FindHome = the first own guild that sells the hero's type [I: free slots not
  tested]; notify 0x56 ends the stay inside.

#### Sewers (`Game::Sewers`, vt 0x896f50, size 0x4c; a Game::Guild, iface vt 0x896f04 at +0x18)

| off | field | default (ctor 0x53d340) |
|---|---|---|
| +0x1c..+0x28 | vector of Sewers::Level (0x20 bytes, vt 0x896ed4, raw type eId) | empty |
| +0x2c | current level (int) | 0 |
| +0x30 | "reset level list at next `level`" | 0 |
| +0x31 | terrain planed | 0 |
| +0x34 | Guild::UnitsList (vector +0x40..+0x48) | empty |

- [O] Loader 0x53d960: node start arms +0x30; first `level` then clears the list; each `level` pushes its
  raw type; `terrainplaned` sets +0x31 by presence (value not read); `currentlevel` int;
  `dummytoselect` skipped; `guildentity` ids pushed to the units list. Writer 0x53cbc0.
- [O] NC_Spawn 0x53d190, once (+0x31): spawns "m2dummy" at owner pos/dir/manager/scale (+0x60), copies
  zone areas, disables its obstacles, adds "buildground", planes (0x54e8b0).
- [O] Scene list 0xacae30 (vector 0xacae34..0xacae38): owner added on notify 0x7ffffff1 unless entity
  +0xb4 has bit 0x100 ([I] preview entities); removed in dtor; notify 9 compacts dead links of the list
  and of the units list. Graveyards (`{"Sewers"}`) are in it too.
- [O] Count within radius 0x53cdd0 (spawn place finder 0x684ca0 wants 0):
  `sqrt((x-px)^2 + (y-py)^2 + z^2) < r` STRICT, with the entry's own height z not differenced (quirk).
  0x53cd10 (count by raw type) and 0x53ce70 (by type and kingdom) have no callers.
- [O] "GotoNextUpgrade" DDA 0x53d8c0 -> 0x53d420: if `levels.len() <= current + 1` (unsigned) warning
  "Can't upgrade sewers: current level is maximum"; else the owner entity is deleted and
  `levels[current+1]` spawned at the same position/direction/manager, with kingdom (creating
  entitynationality, 0x65c980), copied levels, level + 1 and the terrain flag. Spawn failure: warning
  "model not found". [O] the only caller of 0x53d420 is that DDA handler (REA xrefs
  ev_c64c30a4ad1baa705f146ad251a11304b635976e9a7569251f7c8cd5334be599: one reference, 0x53d937 in
  0x53d8c0), the inspector's editor button (components.md: `Editor functions: GotoNextUpgrade`), so sewers
  never change level in play; the port leaves the chain out. [I] the new entity's own NC_Spawn may run
  before the flag is copied.
- Data [O, install test]: 9 nodes: sewers (levels "", sewers_l1), sewers_king ("", sewers_king_l1),
  sewers_l1, sewers_king_l1, sewers_collector, mks_laystall_big, mks_laystall_small (empty),
  graveyard and mks_graveyard (`Sewers`, empty). Rats come from entityspawner/spawner_extender; the
  castle's sewers_spawner1..6 programs place sewers_l1 / sewers_collector (spawning area). No timer/RNG.

#### Graves and dead heroes

- [O] GraveManager (scene ext vt 0x89f57c): StackArray<8> of KingdomDeadUnits (0x94 bytes, vt 0x89f504:
  +4 KingdomDescriptor (kingdom tag at +8), +0x10 count, +0x14 up to 32 unit links). Event 0x6ad130
  (UnitDeath phase change, sent by 0x553090 with {unit, phase}), handler 0x5a61e0:
  phase 7: non-hero -> deleted (`xEntity::Delete`); hero -> 0x5a5950 adds it to its kingdom's list
  (entry created on first use; 9th kingdom = fatal overflow; list full at 32 -> hero deleted).
  Phase 3 (resurrect, "ressurect" fx at head_fx_point): hero removed from the list (0x5a4fd0).
- [O] Phase 7 (0x553090) moves the unit to (1000,0,0), drops Unit +0x58, sends event 0x6ad12d.
- [O] DEAD HEROES PER KINGDOM = number of entries in that kingdom's list (0x5a48b0; 0 if no entry):
  heroes whose death reached phase 7 and that were not resurrected, at most 32. Used by
  DeadHeroesPrerequsity (vt 0x8b2b08, test 0x686d40, fields min/max 0x686c70): true iff
  `min <= count < max` (asm 0x686f26..0x686f4a, count converted unsigned to float).
- [O] Resurrect 0x5a5e40: hero, price 0x5a5380 (economy) affordable (0x4b1220), in the list, UnitDeath
  present -> phase 0 (0x553920), pay (0x4b13d0), health = max * 0.8 (literal). GraveExtender
  (vt 0x89f674, node `{"grave_extender"}` on graveyard and mks_graveyard, no fields) 0x5a7650 resurrects
  and moves the hero to the graveyard's bone (0x5441b0); DDA "Ressurect" (args Kingdom, Unit,
  0x5a7bb0 -> 0x5a77d0) resurrects the first dead hero of that kingdom with that entity name.

#### Party builder (`Game::AI::PartsBuilder`, vt 0x891de0)

- [O] On tavern, mks_tavern, unique_portal_tavern; empty in defs; saves hold `has_casting` (+0x18),
  `heroes` (+0x20..+0x28), `party_data` (+0x2c; rank slots +0x30..+0xb0, 4 x 0x20). Loader 0x4f6e80.
- [O] DDA 0x4f7580: add member (actor id, rank >= 0), remove member, activate casting (register with
  PartsObserver 0xac5098, 0x4f34e0), deactivate casting + success (unregister; on success create party
  0x4f3550 with a new id, notify members, clear list). NC_Spawn 0x4f6080: re-applies "start gathering"
  (0x5b5d30) when casting and the tavern is the local player's. Still gathering 0x4f5e10 = casting and
  a rank slot empty (0x423a50). Building-side state only; parties/prices belong to other areas.

#### Kingdom bot (`Game::KingdomAI`, scene ext vt 0x8b0c64)

- Settings [O, consts.json; none in shipped m2gameconst.con, no data file reads them]:
  m2KingdomAI bool 0xad07a0 default 0; m2KingdomAIDelay float 0xad0770 default 2.0;
  m2KingdomAICameraMove bool 0xad07d0 default 1. So the bot never runs in a normal game.
- [O] Quant 0x674a00: needs scene GameMode (+0x504) and m2KingdomAI; skips if multiplayer is
  initialised without service 4. Binds the LOCAL player's kingdom (Kingdoms ext 0xacfeec). Arms
  `deadline = current - trunc(delay * -1000)` (0x672990) when 0; fires when deadline != 0 and
  `current >= deadline` (unsigned), disarms (re-armed next quant: period = delay + up to one quant).
- [O] All draws use `xRnd::std` (0x87d07c), NOT the synced randomizer. Case `r24 % 10`
  (0x674ab3, jump table 0x674e18): 0-1 build at a castle (0x673e00), 2 research (0x673120),
  3-5 resurrect (0x672de0) else hire (0x673c10), 6 upgrade (0x6732f0), 7 flag (0x674970),
  8 spell (0x6745c0), 9 party (0x673550 if a tavern is remembered at +0x30, else 0x673440).
  Party step 0x673550 [O]: tavern gone → forget it; while it still gathers (0x4f5e10:
  casting on and a rank slot empty) "Added heroes to party", RandomFill 0x5b5010, keep it;
  else "Party is full": 0x5b46d0 applies the approve action with ok 1, forget it.
  **Port** (`kingdom_bot.rs party_step`): the same; it used to fill and approve at every
  step (empty parties at 500 gold each).
  Building cases loop over the scene building list (0xacad98) in order, own only (0x557550 relation
  code 3), stopping at the first success.
- [O] Build pick 0x673700: counts own markets, taverns, smithies, guilds, towers (tower_guard or
  tower_magic); up to 10 std draws over the castle's build list; normal items: no market -> market only;
  < 2 guilds -> guild only; no 2nd tavern/smithy; tower only while towers < guilds. Special-place items
  (entity flag mask +0x28 bit of the eTag 0xabf2e0, `need_special_zone`, registered by 0x85e610; the defs'
  `{Flags "need_special_zone"}`) need a free special zone (0x672a50). After 10 refusals the last draw is used.
  Then check 0x603330 == 2 (before the flag test of 0x673e00), place finder 0x6852a0 around the castle, radius 5.0,
  or for a `need_special_zone` building the zone search 0x672a50 and the placer callback without its fill.
- [O] Zone search 0x672a50 (REA CLI instructions ev_f6b980b629836eec…): walks the zone manager's
  zones; skips one whose centre fails the fog test (vt+0x60) or whose id has no `@`; the text after the
  last `@` is looked up as an eTag; the zone matches when that equals the building's raw name, or when
  the entity has no extender of index 0x43a780, or that extender's tag set holds it (0x571e00: `find
  != end`). The first match wins; whether a building stands there is not tested.
- [O] Place finder for the normal branch: 0x6852a0(raw, castle position, callback KingdomAI+0x18,
  remoutness 5.0, kingdom, queue B, no turn). The request ctor 0x6859b0 builds the 1,936-cell spiral
  table once and reshuffles it; the step 0x684e00 tests the origin first, then 25 table cells a quant
  (1 with m2ShowDebugBSPF), each `origin + cell * m2BSPFCellSize` clamped to the middle 10/11 of the
  clipper, and delivers the first that fits (0x684ca0: placement test 0x5420a0, no object within the
  remoutness by 0x5387c0 / 0x53cdd0) or, when the table runs out, the origin; the callback (0x4a0b30)
  then builds: it tests only cost <= treasury before the buy action (0x4a0b30) [O]. The port runs this
  through `PlaceFinder` (world `bot_place`); the delivery builds without the port's own footprint test
  (`can_place`), which had refused every hunter and rogue guild on 12_trade_posts.
- [O] Research/hire: one draw over the list (kinds 3/0 of 0x58bfe0) per building tried. Upgrade: no draw.
  Resurrect 0x672de0: own graveyards (GraveExtender, index 0x5a7ef0) from the sewers list
  (0xacae34); for each, the GraveManager's (0xacc658) dead heroes of the owner's nationality (0x5a4870)
  in order; the first with price (0x672460) < gold (strict) whose type an own building still takes
  (0x5a51f0) is raised by RessurectHeroUserAction (graveyard id, hero id, kingdom); no draw.
- [O] Flag 0x674970: gold (kingdom +4) < 100 -> nothing; else draw `r24 % 3`: attack (0x674060,
  type 0), defence (0x674320, type 1), explore (0x6726d0, type 3). Reward (kingdom +0x4053c + 4*type):
  < 100 -> 100; kept if 2r <= gold <= 5r; else gold <= 4000 ? gold*0.5 : 2000; a changed value goes
  through ChangeFlagDefCostUserAction 0x656410(type, value) before the target search, so the
  kingdom's `defflagcosts[type]` keeps it (all maps start at 0, so the first flag sets 100). Attack target: first
  entity of the unit_observer 0xb41cfc (a map keyed by the kingdom's name string, 0x466320, to that kingdom's unit list;
  the same lists the sensor visors read, 4.3; buildings are in the building_observer 0xacad98, so no building, chest or tree
  is a flag target) with relation 1 or failing the fog test (vt+0x68); defence: first own
  unit; explore: random point. [R quest-tp-27504: the game's first protect flag went on a taxer, its first attack flag on an
  undead_skeleton; the port now picks the same two.] Random point 0x6725f0: two draws, `x = trunc((u1-0.5)*trunc(W))`,
  `y = trunc((u2-0.5)*trunc(H))`, centred on 0 (not on the clipper centre).
- [O] Spell 0x6745c0: one draw over the local kingdom's spell tag list (kingdom +0x20, StackArray of 50
  tags: count +0x24, items +0x28; added to only by 0x4dd3d0, whose callers are the `player.regal_artefact`
  atom 0x6dd0c0 and the profile loader 0x4556d0), the spell of that tag (0x4dd320); unit target, or two
  more draws for an area spell. With an empty list it casts nothing. **Port**: `cast_spell` draws over
  `script.regal` (the profile part is not modelled [I]); it used to draw over every spell without an
  invention, the monster spells included. Relation codes [O]: the relation enum is read by 0x556760: `neutral` 0, `enemy` 1, `ally` 2, `same` 3 (MCP procedure_pseudo_code ev_710548070539691e5dffeeb6fdb627193ee9984f87dc906f0bbc8690a5c38200).
- The KingdomAI setting defaults above are [O]: they are set by static initialisers
  outside any Ghidra procedure, and match `consts::SETTINGS` (read from the initialiser stores, §1,
  ev_bd90a37a2b6aacbb872f8d62f80f54922f6ae81d4391223110d1446280e20d2b).

REA evidence: exe-decomp 0x56e0f0.c (+0x18 = 144.0, +0x1c = 0, +0x20 = 5.0, +0x24 = 10.0, +0x34 = 0),
0x56e650.c (`1.0 <= v`, `zone + 5.0 <= v`), 0x56e3e0.c, 0x56dcc0.c, 0x56dfd0.c, 0x56e070.c, 0x527d50.c,
0x527120.c, 0x56b240.c (handlers 0x6ad11c, 0x6ad110), 0x56b3c0.c, 0x449ef0.c, 0x53d340.c, 0x53d960.c,
0x53d190.c, 0x53cdd0.c (strict `<`, z of the entry not differenced), 0x53d420.c, 0x5a61e0.c,
0x5a5950.c (8 kingdoms, 0x94-byte entries, `< 0x20`), 0x5a48b0.c, 0x686d40.c (`min <= n < max` in
float), 0x5a5e40.c, 0x5a7650.c, 0x4f6e80.c, 0x4f7580.c, 0x674a00.c (gate +0x504 and [0xad07a0];
`std_exref` draw `% 10`), 0x674970.c (100.0, `% 3`), 0x673700.c, 0x6725f0.c. MCP procedure_assembly
ev_f1fb4ecfbda6112e207d70423b5f6000359389a1e2b5b3dbfe0a07e5b2703c8e (0x56e280: `fldcw` with 0xc00 chop
before `fistp qword`, unsigned `div`, R stored as f32, angles kept on the x87 stack, unrounded
`s >= 360` test then `s - 360`); read_bytes ev_f25894298e8b3bed939826d655bcf17ca3783ada68b024d0625b920a5d872d57
(0x9bab0c = 0x3c8efa35); xrefs ev_3270065c80f5a5edb4c199d594289a032e5755a9082d66e149aec103b403a130 and
ev_a6dd7befde93b1f2d4a64f9c5cc4758586cf445000869211f3171822b04db5e1 (0x53cd10 and 0x53ce70: no
references). Vtables by MCP address_name: 0x89b4a4 GuardPoint
ev_cc595b755034a81aac8c330f0d56e6312e2d7aeb80b3b2de3da91978c46587a9, 0x89b1dc Jailer
ev_64992d1c707285307c15ad28fd9c454ba5fc2a6ba9cb0d604d4953e6e6895008, 0x896f50 / 0x896f04 Sewers
ev_69028d978ebb07407c8af517b7f151ad967ad62a3a1640a4fd2304449efba2ac /
ev_0f930566984173cb043df9459148e829c2d807f0c893594dd0cf43f8fc8b3445, 0x896ed4 Sewers::Level
ev_426c80ee9f07b8539982e1daf75d3e7f4c0cf27e37dd770d9a63dd07b91ed2df, 0x89f57c GraveManager
ev_a493d594d01a7296ef82ff4e76f9dcca7f49572a37350efce4d75241e82a96be, 0x89f504
GraveManager::KingdomDeadUnits ev_c6db373ef05631c8cfef8d5f8ae58148f1e51de75d0e8f99d5d336ca6a3cbf23,
0x89f674 GraveExtender ev_3f84146ab2d1f6072d169b444d9c30d1a7ff0ed7de99ffbae7296c1a7f8f0a61, 0x891de0
AI::PartsBuilder ev_457a9d8b5ef9fee61e65cdcf9eefb3a2b893e285e29355b6f121793b5b3273fe, 0x8b0c64 KingdomAI
ev_0a13f3bb57ac255fb5243c250a7e363cc30b8ed8a78e5c2ada4cb6f565c6168c, 0x8b2b08 DeadHeroesPrerequsity
ev_2f7218c0a81ff18af1bb9255e4ff3b6b9b9562aaf555f601143690f2cee1e590; 0x674e18 is the switch table of
0x674af1 ev_a1cbd749aa7a58c1a0981d1e252b22a33a7b530005cd8c87474bb9306c4a5080.

### 6.17 Spawning (`m2_game::buildings::spawn`)

These notes come from static reading of the Majesty2.exe decompile and asm. The tags mean:
- [O]: read in the decompile. Where it says "asm", the asm was checked too.
- [I]: inferred.
- [U]: not known, or not traced.

Time is the f32 quant `delta` in seconds (gembase `eQuantImpl::delta`). Wherever the game stores into an f32, the code rounds with `st()` at that point.

#### Files
- `buildings/spawn/mod.rs`: handles, the request structs `UnitSpawn`, `BuildingSpawn` and `SpawnAt`, and the traits `PlaceWorld` and `SpawnWorld`.
- `data.rs`: the program data, `ProgramDb`, and the `.def` nodes.
- `prereq.rs`: the prerequisites and the city value.
- `finder.rs`: the building place finder.
- `exec.rs`: the executors and `SpawnerExtender`.
- `install.rs`: the install tests.

#### 6.17.1 Data

##### Global program DB [O]
`GlobalSpawnProgramsDB` (vt 0x88bb24) is a named vector. Its singleton sits at App+0x4c and is reached through 0x4a0410.
- **Loader (0x4a0420).** It checks that `/gameData/spawn/global_spawn_settings.set` exists (string 0x48bba8). If so, it opens one eReader on that file and calls `xDda::xService::Load`. If not, it prints a console error and the DB stays empty.
- **Replace, not merge.** Only the one resolved file is read.
  - The install mounts 2 copies, and they differ: 34 programs and 91 programs.
  - `ProgramDb::load` uses `vfs.read`, which returns the last mount, so it gets the 91.
- **Store.** 0x4a05a0 runs on event 0x3311 outside GameMode, which means the editor.
- **Re-find event.** 0x688950 is a Load with mode 2. It sends event 0x6ad199, and executors then look their program up again.
- **Lookup.** By name, through 0x6888c0. I assume the match is exact [I].
- **Shipped contents.** 91 programs: 62 unit and 29 building. Every `gold` is 0, and 7 programs have `First wave`.

##### Program fields (SpawnProgramData ctor 0x6879f0, DDA 0x687e50) [O]

| Key | Offset | Type | Default | Notes |
|---|---|---|---|---|
| `First wave` | +0x04 | bool | false | |
| `gold` | +0x08 | f32 | 0 | |
| `count` | +0x0c | string | "" | Parsed into +0x28/+0x2c (see below) |
| `spawn time` | +0x30 | f32 | 1.0 | |
| `max count` | +0x34 | int | 16 | Compared unsigned |
| `spawn type` | +0x44 | enum (0x8b2c38) | 0 | units 0 / buildings 1 |

- **`count` parsing.** The string is split at the first space, and each half goes through an atoi-style parse [O]: 0x687e50 calls base.dll `?_FromString@@YAXPAHPBD@Z` (MCP inspect_pe_imports ev_89853deeea24105509ebcb1c1d51bc0e4378bb2d496d3d9c0a080b6a0572aea1), which (base-decomp 0x1000cbc0.c) sets 0, parses a `0x` prefix as hex and otherwise calls `atoi`. The second half keeps its leading space, so only the first half can be hex.
  - With no space, max stays 0.
  - An empty string gives 0 0, and then nothing ever spawns. This is the case for `sewers_spawner1` and `mks_laystall1` in the shipped data.
- **Type objects.** Unit sits at +0x38 and building at +0x3c. Only the selected type reads the node.

##### Unit type: SpawnerTypeUnit (vt 0x8b253c, ctor 0x681160, DDA 0x681410)
- **Fields.** `raw`, `name`, `tag`, `Nationality` (default Same), `level` (default 0), `AI task {task ...}` (registry 0x6817c0) and `postspawn` (default true).
- **`postspawn_i`** sets postspawn to (value != 0). It is only read in DDA context modes '0'/'@' [U: which mode the DB uses]. In the shipped data every unit program has both keys, so the value is always true.
- **vt[3] 0x680ff0** spawns at the `door_p` bone (0x5441b0). If the bone is missing, it logs an error.
- **vt[2] SpawnAt 0x681220** does the following:
  - Resolves the kingdom with 0x49dac0 → 0x49d8a0. If nothing matches, it returns null.
  - Calls `eSpawn(raw)` with Manager 0 at the position.
  - Sets nationality (0x65c980), name (0x49e200), tag (0x49d5a0) and level (0x56ab00, only when the extender at index 0x46e960 is present).
  - Applies the AI task through 0x681100 → task vt[4].
- **Kingdom resolution (0x49d8a0)** [O]:
  - Same gives the owner's kingdom.
  - Otherwise it takes the first kingdom in the list of 0xacfeec that passes all of these:
    - its diplomacy relation equals the requested one;
    - k+0x100 == 0;
    - 0x683f40 or 0x684010 on k+0xf8 with the raw returns 0.

##### Building type: SpawnerTypeCityBuilding (vt 0x88b938, ctor 0x49e660, DDA 0x49e6d0)
- **Fields.** `raw`, `tag` (SpawnAt never applies it [U]), `Nationality` (default Same), `Rand turn` (f32, default 0) and `Remoutness` (f32, default 8.0).
- **SpawnAt (0x49e3c0)**:
  1. Takes one synced draw, before the kingdom check: `ang = f32((t - r24*t*2^-23) * DEG2RAD)`. This is uniform in (-t, t] degrees, where t is `Rand turn`.
  2. Turns the owner's direction by `ang`. Cos and sin are stored as f32, then each component is f32(c·dx − s·dy) and f32(s·dx + c·dy), with z = 0.
  3. Spawns the building and sets its nationality.
  4. If the building has Health and Building extenders, sets Health to its max (0x56d260), between two calls to 0x549820.

  0x687b50 then gets or creates the "treasures" extender and writes `gold` into it.

##### Prerequisites (collection ctor 0x49edd0, DDA 0x49efc0, check 0x49ed70) [O asm]
`Prerequsities_list` enables kinds by name (table 0x8b2ab0). Their fields live under `Prerequsities {<kind> {...}}`. The checks run in table order, and the first failure decides.

| Kind | Fields | Check |
|---|---|---|
| city_value (vt 0x8b2b54) | `Min_city_summ` / `Max_city_summ` (ints; max = max(min, max)) | min ≤ v < max, where v = city value as f32 |
| dead_heroes (vt 0x8b2b08) | `Min_dead_heroes` / `Max_dead_heroes` | min ≤ n < max, as u32 |
| building_level (vt 0x8b2bc0) | `Level` (default 1; values below 2 become 1), `Operation` (default "==") | lvl = Upgrades+0x208 + 1, then lvl OP Level [I: operand order]; no Upgrades fails |

Valid operators are ==, !=, >, << (less), >= and <<= (less or equal). Anything else is false.

**City value (0x538690, asm).**
- It walks the BuildingObserver list (0xacad98, +0x38..+0x3c) in registration order.
- It keeps entities that have a Building extender and a nationality whose has_fatherland is set and whose kingdom equals the owner's.
- For each one, `acc = f32(bv + acc)`, starting from 0.
- `bv` is computed by 0x543a90: the unrounded sum of slot building_value (Upgrades+0x40+i*0x60) for i < Upgrades+0x208, plus Building+0x24. Without upgrades it is Building+0x24 alone.
- Membership changes on event 0x6ad106 (add) and 0x6ad10c (remove), handled by 0x538a80. Add is sent by 0x547850 at placement, so buildings under construction count [O]: 0x547850 (called from Building OnNotify 0x54b080 case 7 and from 0x41b1c0) clears in_build only when health% ≥ 100, then sends 0x6ad106 unconditionally (MCP procedure_callers ev_90bd72018baa429972c80cd78ca5e348bcdf540615181940278a17de088e73eb; body exe-decomp 0x547850.c).

**Dead heroes.**
- GraveManager (0xacc658, vt 0x89f57c) answers through 0x5a48b0, which returns the per-kingdom entry count (+0x10). It holds at most 8 entries.
- Handler 0x5a61e0 watches event 0x6ad130 {entity, death state}, sent by UnitDeath (0x553090, 0x554990):
  - State 7 with an entity of class hero (0x572060): the hero is added if the kingdom has fewer than 32, otherwise deleted.
  - State 7 with a non-hero: the entity is deleted.
  - State 3 (resurrect): the hero is removed (0x5a4fd0, 0x5a6b20).
- Save keys: kingdom_dead_units, kingdom, unit.

##### .def nodes (m2_def::load_all; includes are not expanded)
- **spawner_extender: 63 nodes.**
  - 14 have programs. Castle and mks_castle have 21 each.
  - 3 have the empty string "".
  - 46 have no `global_spawn_progs` key at all.
  - Every name they reference exists in the DB.
  - castle_pp1, castle_pp2_evil and castle_pp2_graft pull theirs from `extenders/spawner_extender.inc`, which m2_def does not see.
- **entityspawner: 11 nodes.** Keys come from Load 0x68d7b0: count, seccrowdperiod, secperiodincrowd, crowdtimer, crowdmembership, spawnschedule, aliveentities and spawnlimit.
- **smart_spawn: 2 nodes**, each with {time 5.0}{delay 0.0}.

#### 6.17.2 Runtime

##### SpawnerExtender (vt 0x8b3028) [O asm]
- **OnNotify (0x68a8d0)** handles three notifies:
  - NC 9: runs the tick 0x68a740, but only when the scene's GameMode byte (+0x504) is set.
  - 0x50: the owner was killed.
  - 0x7ffffff0: subscribes NC_Dda, NC_Quant and 0x50.
- **Tick (0x68a740)**:
  1. Returns if the owner's Building list at +0xa8 is non-empty (size at +0xb0) and the upgrade level from 0x543a40 is ≤ 0 [U: what the list is].
  2. Builds the local list lazily from `spawn_progs` (0x689dd0, using the map's SpawnProgramCollection 0xad85dc).
  3. Ticks each local executor. A local whose program has vanished triggers a rebuild of the local list and ends the local pass.
  4. Builds the global list lazily from `global_spawn_progs` (0x68a340, DB).
  5. Ticks every global executor.

  Lists are split on ' ' (0x88082c). Each name gets one slot, holding the executor from the type's vt[4] or null if the name is unknown. Null slots are skipped.
- **Owner killed.** 0x689700 lists the executors (locals, then globals) whose program has a unit type with postspawn set. If the list is not empty:
  - one synced draw picks an index, `(s>>8) % n`;
  - that program's 0x68b570 → 0x687cf0 → 0x680ed0 spawns `max count` units at the owner's position.

  These units skip prerequisites, are not kept in the spawned list and get no gold.
- **Save (Store 0x688d40, LoadIt 0x6897f0).**
  - Both name strings are saved.
  - Each executor is saved as an `sp_executor` or `sp_global_executor` block holding the program name, the class name (vt[10]) and the executor's own state.

##### Lair executor (vt 0x8b310c; Init 0x68b5e0; tick 0x68bbf0, asm)
1. **Gate.** Returns if the owner has Death and is not alive, or if there is no program.
2. **Timer.** `t = f32(t + delta)`. The unrounded sum is compared with `spawn time`.
3. **Fire condition.** The executor fires when sum ≥ spawn time, or when First wave and first_execute are both set.
4. **On fire.**
   - Sets timer = 0 and first_execute = false.
   - Drops spawned entries that are gone or in UnitDeath state 7.
     A corpse (states before 7) still counts toward max count [O: predicate 0x552c80 tests Death+0x1c == 7]. **Port**: `SpawnAdapter::death_state` gives 2 to a dead unit until its corpse time (`corpse_ms`) runs out, then 7 [I: the phases before 7 are not told apart].
   - Takes the count from 0x687d40.
   - For each unit:
     - stops if spawned ≥ max count;
     - stops if the prerequisites fail;
     - spawns at the door (0x687dd0);
     - raises gold (Unit+0x48 object: set a flag, then raise slot 0 to `gold` if lower);
     - keeps the unit and joins it to the owner's guild (0x716fc0).
5. **Count (0x687d40, asm).** If min == max, the count is min and no draw is made. Otherwise there is one draw: `r = (s>>8) % |min-max|`, and count = lo + r + 1. So "1 2" always gives 2.
6. **Save.** Only `spawned_entities` and `first_execute` are saved (0x68b7a0). The timer is not saved.
7. **Event 0x6ad199** (handler 0x68b580): the program is looked up again. If it changed, first_execute is cleared and the timer reset to 0.

##### City executor (vt 0x8b3624; Init 0x68f7b0; tick 0x68f840, asm)
1. **Gate.** Returns unless the owner is alive (0x43b6e0), there is a program, and the prerequisites pass. The prerequisites are checked on every tick, so the timer stands still while they fail.
2. **Timer.** `t = f32(t + delta)`. It fires when the sum ≥ spawn time.
3. **On fire.**
   - Sets timer = 0.
   - Stops if the live spawned count (nulls pruned) ≥ max count.
   - Draws the count.
   - Queues that many place searches from the owner's position (finder queue A).
4. **Callback (0x68fe30, asm).** Makes a new probe that has not been turned and places it at the delivered position.
   - **If the probe does not fit the owner's kingdom:**
     - collects observed buildings of the same kingdom within 3D distance < 50 of the owner;
     - makes up to 5 tries, each one synced draw `% n`, to find a building that still exists;
     - searches again from that building's position.
   - **If it fits (or no probe could be made):** deletes the probe. Then, if live < max count and the owner still exists, spawns the building (0x687b50 → 0x49e3c0) and keeps it.
5. **Save.** Only `spawned_entities` (0x68fac0). The timer is not saved, and event 0x6ad199 is ignored (0x68f760).

##### BuildingSpawnPlaceFinder (scene extender vt 0x8b27b4, SE 0xad8504) [O asm]
- **Checked at run time** (8.0, `tests/oracle_finder.rs`): two recordings with 21 requests (9 on queue A with the synced generator, 12 on B with `xRnd::std`) replay through `PlaceFinder` to the bit: the reshuffles (table and generator after), the search boxes, 132 steps with 2,998 place tests (candidate positions) and 20 deliveries. The table built in the process equals `SpiralTable::build()`, checked through its first shuffle. Making the probe (0x545010) can draw `xRnd::std` before the reshuffle (4 draws over 11 requests); it never drew the synced generator.
- **Scheduling.** The quant (vt+0x24, 0x685110) runs in scene bucket {1,0} (QuantInfo 0x542830). simulation.md gives the per-quant order bucket(1), entities NC 8, bucket(2), entities NC 9, bucket(3), so the finder runs before the spawner ticks:
  - a request made in quant N is first searched in quant N+1;
  - a finished request is removed one quant later.
- **Queues.** A (+0x10) and B (+0x54) hold at most 16 each. A request to a full queue is dropped with no draws. A is served before B, and spawning always uses A.
- **Request ctor (0x6859b0)**:
  - Makes a probe of the raw (0x545010).
  - If Rand turn ≠ 0, turns the probe by exactly +Rand turn degrees, not a random angle.
  - Hides the probe (0x543850) unless m2ShowDebugBSPF is on.
  - Builds the spiral table if needed.
  - Reshuffles the table.
  - Sets the search box to the middle 10/11 of the map clipper (k = 0x3ee8ba2e).
- **Spiral table.** There is one per queue, a static at 0xad0bf8 for A and 0xad4880 for B. Each is built once per process.
  - For r = 0, 0.5, 1, ... it computes `(floor(r·cos(c1 r)·c2), floor(sin(f32(c1 r))·r·c2))`, where c1 = 0x3c8efa35 and c2 = 0x3b360b61.
  - A cell is kept only if it is new, until there are 1936 cells.
- **Reshuffle.** On every request, the table is cut into `m2BSPFRandomParts` segments of `trunc(1936/parts)` cells, and each segment gets an MSVC random_shuffle.
  - The generator is 0x685750 (`*xRnd::randomizer`, the synced RNG) for queue A, and 0x685790 (`xRnd::std`) for B.
  - With the defaults that is 3 × 644 = 1932 synced draws per request, and the last cell never moves.
  - The order carries over between requests, and even between maps. The port must keep one finder per process or session [I: possible desync source in the original].
- **Step (0x684e00).**
  - On the first step it tests the origin.
  - It then tests 25 cells per quant (1 with debug) at `clamp(d·m2BSPFCellSize + origin)`. The clamp is applied to the unrounded value, which is then stored as f32.
  - A cell is accepted when all three hold:
    - the probe fits (0x5420a0);
    - no observed building's OBB meets the Remoutness disc (0x5387c0);
    - no Sewers entity is within Remoutness (0x53cdd0).
  - When the cursor passes the table end, it warns "Can not spawn building" and delivers the origin. The callback then retries from a nearby building.
  - Every delivery gets z = LandAltitude.
- **Console settings.** None is overridden by the shipped m2gameconst.con.

| Setting | Address | Default |
|---|---|---|
| m2BSPFCellSize | 0xad0bc0 | 3.0 |
| m2BSPFRandomParts | 0xad0bf0 | 3.0 |
| m2ShowDebugBSPF | 0xad0b60 | false |
| m2BSPFRepitionCount | 0xad0b90 | 30.0 (unused) |

The defaults in this table are [O]: they are set by static initialisers outside any Ghidra
procedure, and match `consts::SETTINGS` (§1). Re-read live for m2BSPFCellSize: xrefs 0xad0bc0
ev_077ce3a72fb930cacac4eb55742e05cf3b0d987d7d9a326bcb42602ce0d0d89a (store 0x870845),
`FLD [0x897ba8]` at 0x87083a ev_07a2ba9c9357a0732ffbd65a06e059f74a6b645bf6c1c861d18f18755a702a8e,
0x897ba8 = 0x40400000 = 3.0 ev_35e9979c844d4b1d4e66aa83e91df871a8e81896b7cc43265e9f281f7566a2dd. The readers are confirmed: 0xad0bc0 and 0xad0b60 in 0x684e00, 0xad0bf0 and 0xad0b60
in 0x6859b0; 0xad0b90 has one reference, its init store at 0x8707f5 (MCP xrefs
ev_327f7d06db45fde2f804bfd3fc4ce551f6f77d1f2338f05f67a2016dd8363f2c).

##### Synced RNG draw sites (in flow order)
1. Lair or city fire: the count draw (0x687d40), only when min ≠ max.
2. Each queued building search (0x6859b0 → 0x685910): (segment length − 1) draws per segment, which is 1932 with the defaults. This happens in the tick, right after the count draw.
3. Callback, no fit: 1 draw per retry pick (0x68ffa4), then step 2 again for the new search.
4. Callback, fit: 1 draw for the building's turn (0x49e3db).
5. Owner killed: 1 draw to pick the postspawn program (0x68a982).

The unit and building spawns themselves (eSpawn, unit init, AI task) may draw inside the engine. That is not traced here.

##### Partly traced or not traced
- **EntitySpawner (vt 0x8b3344).**
  - OnNotify 0x68d730: NC 9 in GameMode runs 0x68d540. 0x7ffffff0 subscribes NC_Dda and NC_Quant. 0x7ffffff1 sets the handler for event 0x32e7.
  - **0x68d540**, from the decompile only:
    - It runs if the owner has no Death extender or Death+0x18 is set, and the owner has no Health or HP% > 0.
    - If the crowd timer (+0x3c, an absolute eQuantTimer) is 0 and the flag at +0x68 is set, it calls 0x68c570.
    - If the crowd timer has expired, it clears it and calls 0x68d290 and then 0x68c570.
    - Spawn-schedule entries (+0x54) whose time has come are spawned by 0x68ca70 and erased.
  - The editor DDA 0x68ddf0 uses different key names and validates them.
  - The ctor defaults and the RNG are [U]. Only the data is ported (`EntitySpawnerDef`).
- **Not traced:**
  - SmartSpawn runtime (OnNotify 0x566df0)
  - AISpawnExecutor (vt 0x88bc44; probably the user of finder queue B)
  - BuildingSpawnEffect(s) (0x896bb4)
  - the Prerequesity family (0x881640, ...)
  - SC_SetSpawnProg (0x8b7954, DDA 0x6b9360)
  - SC_SetRndSpawnProg (0x8b79a4, DDA 0x6b9370)
  - SC_UpdateSpawner (0x8b5188, 0x69f130)

REA evidence (§6.17): exe-decomp 0x4a0420.c, 0x6879f0.c (+0x30 = 1.0, +0x34 = 16, +0x44 = 0),
0x687e50.c, 0x687d40.c (no draw when min == max; `lo + 1 + (s >> 8) % |min - max|`), 0x681160.c,
0x681220.c, 0x49d8a0.c, 0x49e660.c (+0x44 Remoutness = 8.0), 0x49e3c0.c (`r24 * t * 2^-23`, DEG2RAD),
0x49edd0.c, 0x49ed70.c, 0x538690.c, 0x543a90.c, 0x538a80.c, 0x5a48b0.c, 0x5a61e0.c, 0x68a8d0.c,
0x68a740.c, 0x689700.c, 0x68b5e0.c, 0x68bbf0.c (`t + delta` compared with +0x30), 0x68f840.c,
0x68fe30.c, 0x685110.c, 0x6859b0.c (0x790 = 1936 cells, c1 0.017453292, c2 1/360, segment length
`1936 / parts`, 0.45454544 = 5/11 half extent), 0x684e00.c (25 cells per quant, 1 with debug),
0x685210.c (tables 0xad0bf8 and 0xad4880), 0x68d730.c, 0x68d540.c. MCP read_bytes
ev_8bbe2dadfd4532fcc4e2b98408e5d3ed9c31cae1722ca52009a4e7a1f5df0322 (generators 0x685750 synced,
0x685790 `xRnd::std`). Vtables by MCP address_name: 0x88bb24 GlobalSpawnProgramsDB
ev_08a0ed4120334b90d37ef7cc4c1bca63f6a436759c34c4ce914f3dfea863960b, 0x8b253c SpawnerTypeUnit
ev_7faffa169b6f483bd3a1e786436f54fb28e570c664ccbbf6bfcebfb0acb02e27, 0x88b938 SpawnerTypeCityBuilding
ev_f3b2a8e754bd9efd14b59757a84dba8060c2d8e54e4ba66a5a51fb2889adfc16, 0x8b2b54
CityValueSpawnProgramPrerequsity ev_325fa9907b368b9d41b594c0775ad6145a2c603be55a4908edeeff1f403d1467,
0x8b2bc0 BuildingLevelSpawnProgramPrerequsity
ev_ce58fb3db3d90ef732f32158331f62ed33ca75a663aa3e07cb5bbfcd4ef23901, 0x8b3028 SpawnerExtender
ev_44d31aef64251d8a293ef35347916111952153216dbd351aeb122992b446ed1c, 0x8b310c LairSpawnProgramExecutor
ev_94fee0815ff019cdac9e82e960d3ef6fdb117972f30ff2fb96cd26c7eb688632, 0x8b3624 CitySpawnProgramExecutor
ev_a28e728482f967b23b40ddab888a99384489aadc4bd015383b8d1d7b90b98633, 0x8b27b4 BuildingSpawnPlaceFinder
ev_fddca98eaceafd282b0d4be4d32320b8fbdc62bfd735f1f411a0c6926239530c, 0x8b3344 EntitySpawner
ev_342c9a9bc26cfc9465d46df7a46418c0b0a0472785e8bbabdae1fca2e1792f9a, 0x88bc44 AISpawnExecutor
ev_6f112d32784d00ba1800c2536e8c919393a41e61a32985c881b55573ee4bbe76, 0x896bb4 BuildingSpawnEffects
ev_82dc241440955855c8ec8adbb92ea17b096fcd8436ca3219f0ab76b3457b1de3, 0x881640 BuildingCountPrerequisity
ev_d4b2eb7b388d33b54a864d8ad712f605f272c5254b56fdb40044ee27ef2836bc, 0x8b7954 SC_SetSpawnProg
ev_21dfda22ab8884b9fafe9ac069664b5b9641f2b4f42c3677f2d1552bff3d4333, 0x8b79a4 SC_SetRndSpawnProg
ev_13b97039013e5409c9f474aca72804ee210647ff22a3937dd7fb75481d4c3b8c, 0x8b5188 SC_UpdateSpawner
ev_4ca3d9854ff361321cc333f98e56d4aa6e238830a89672a832f947ff64e8a2e9; 0x8b2c38 is the `units` enum
string table ev_e2c742c7cd6e14453a25f8c53406433fb679d13b11c267fe3201769b5d9c6f8a and 0x8b2ab0 the
`city_value` kind table ev_8db7139afbecb1dfed43760e12c8c00b17a5c85ea3ca9b6c5e6fb36be1f0075d.

### 6.18 Hiring, production, residents, population, upgrades, research

Code: `m2_game::buildings::hire`. Addresses are Majesty2.exe VAs.
[O] = observed in the asm or decompile, [I] = inferred, [U] = not traced. `dt` = the quant length in seconds (the f32 that NC 9 handlers get).

#### Order flow after the order is accepted (production.rs)
1. **User action.** RecruitHeroUserAction 0x636560, InventUserAction 0x635000 and BuyTmpActionUserAction 0x6366c0 call the PM wrappers 0x57eec0, 0x57eee0 and 0x57f030. These use request type 0/1/2 and commodity type (seller list) 0/3/4 [O].
2. **CanOrder 0x57e370** [O]. It checks three things:
   - the queue size is below 4 (PM byte +0x1c, ctor 0x57f180);
   - for type 3 only, there is no duplicate request with the same purse, seller, type and id (0x57db60);
   - the seller check 0x58a9f0 (economy) passes.
3. **Create 0x57edd0** [O]. The request ctor 0x57cdf0 places the trade order straight away (PlaceOrder 0x57d390 → 0x589400). That pushes onto seller list `ctype`, calls order vt[5] (→ commodity vt[17]), calls vt[6] (→ commodity vt[16]) if the order is now alone in the list, and sends 0x6ad180.
   - Enqueue 0x57e9c0 then sends 0x6ad183.
   - If the queue is full, the request is deleted but the trade order is left placed. [I] That orphan order still completes.
4. **Seller quant** (NC 9 → 0x589810) [O]:
   - If the owner has Health with value <= 0 (0x589910), nothing moves.
   - Otherwise each of the 15 lists in turn updates its front order:
     - TradeOrder 0x44b000 adds dt/time to progress, rounded to f32. If |time| <= 1e-5 [0x886360], progress is set to 1. A NaN time takes the division path.
     - TradeOrderWithCallback 0x5890b0: at progress >= 1, the callback fires.
     - Then the seller sends 0x6ad182, deletes the order, and calls vt[5] and vt[6] on the new front. The new front first progresses on the next quant.
5. **PM quant 0x57df70** [O]:
   - For each queue (map ordered by kingdom key 0x40fdf0, then seller u16), the front is marked started (0x57bba0).
   - IsDone 0x57bd50 is true when the seller or its EntitySeller ext (0x44a060) is gone. It is false while the seller still holds the order (0x589520). For type 2 it is also false while the temporary_action_holder has a record (0x565610).
   - When the front is done: pop it, send 0x6ad184 {uid, seller}, and start the next front. At most one completion per queue per quant.
   - [R] The PM is a scene manager, so it sees a completion one quant after the seller. `tools/oracle/record_pmlag.js` on single_01 with the Kingdom Bot (pid 996, 6 minutes, 16 PM orders): every IsDone (0x57bd50) first returned true exactly one PM quant (0x57df70) after the seller's TradeOrderWithCallback (0x5890b0) reached progress >= 1, always at a later `eQuantImpl::current`.
6. **Cancel 0x57e5f0** [O]: seller cancel 0x58a710 (commodity vt[15] release, economy refund 0x4b17a0/0x4b1380), then erase 0x57ff40, then 0x6ad185. The request dtor does not cancel the order.
   - Called from DeleteProductionRequestUserAction's apply 0x636230 (vtable 0x8abbdc slot 3) [O]. The treasury refund is only this seller cancel (commodity vt+0x18, the current price for the seller owner's kingdom, AddAll into the order's purse), and only while the seller still holds the order (IsDone 0x57bd50 false); a finished order refunds nothing.
   - The action's own 0x656080 calls only move the *reservable* money (kingdom +0x4054c): the ctor 0x636060 adds the request's stored price (+0x54) for the local player at once, and the apply takes it off again before cancelling, so the reservable money ends where the refund's Kingdom::Add leaves it.
7. **Progress 0x57bdf0** [O]:
   - type 2: holder elapsed/life × 100;
   - otherwise: order progress × 100, or 100 once started and gone.
   - Instant means |T| < 1e-5 (0x57c610).

**Production time** [O]:
- CommodityParam<float> "Production time" (0x43df70), stored at Commodity+0xa4, default 0. Getter vt[5] 0x58c610. Save key `production_time` (0x58cc60).
- Inventions take the DB time instead (+0x258, set by 0x4459b0).
- TradeOrder ctor 0x44aee0 calls commodity vt[13]. For units this is the population reserve (0x441030).

#### Hire completion (RecruitHeroOrderCallback 0x5862a0) [O]
Steps, in order:
1. Spawn point = the "door_p" bone (0x5441b0, model chosen by Upgrades+0x208), else the seller position (+0x54).
2. eSpawn(CommodityUnit+400).Manager(0).
3. Placement 0x421ac0(unit, door, seller pos).
4. If the seller's nationality has a fatherland (+0x2c), copy the kingdom (0x65c980).
5. If CommodityUnit+0x13c is set: population reserved-- (0x418ce0), then add (0x418c60).
6. SetOwnerBuilding 0x716fc0 (Building guild, else GuildExtender guild).
7. Local-player notice (0x7b2950/0x7b2a20).

No level is set. InventionOrderCallback OnComplete 0x580230 is empty.

#### Spawn placement 0x421ac0 (re-read against the asm at the end) [O]
- If there is no mover ext (0x41fdc0), return. No draws are made.
- d = pos − origin in 53-bit precision.
  - If |d|² <= 1e-10 [0x9b0c88] or NaN → random facing.
  - Otherwise len = sqrt. If len <= 0.01 [0x881a90] or NaN → random facing.
  - Otherwise dir = (dx/len, dy/len, 0), computed as a product with 1/len.
- **Random facing:** two inline synced draws (0x421b93..0x421bcb).
  - x = second draw, y = first draw, each (raw>>8)·2⁻²⁴ − 0.5. z = 0 (the x87 leftover is 0 on both paths).
  - The result is not normalised.
- **Push-out** 0x421a40(mover, 20): step = dir × size, where size comes from 0x4213d0 (mover+0x1c → +4) or is 0.0001 [0x882e2c]. While occupied (0x421570), up to 21 iterations: add step, using twice the step from the 11th iteration on.
- SetPlacement(pushed position, unscaled dir).

#### Guild unit lists (residents.rs) [O]
| Guild | Where | AddUnit | RemoveUnit |
|---|---|---|---|
| Building | Building+0x20, vt 0x897750 | 0x5479b0: dedupes, always sends notify 0x5f to the owner | 0x544260 |
| GuildExtender | 0x413b10, +0x18 | 0x413840: plain push | 0x4137b0 |
| Sewers | 0x42fce0, +0x18 | 0x53d760: plain push | 0x53ce40 |

- On a delete, EntitySmartVector 0x413480 (event 0x32e7) sets the slot to NULL. UnitsList vt[3] 0x4135c0 then sends 0x6ad11c {unit's owner building, unit}.
- No compaction of guild lists was found [I].
- Building OnNotify 0x54b080 handles notify 0x60 (sent by the Unit ext on NC 0x32) by calling RemoveUnit.

#### Home [O]
- vt 0x89b264, index 0x429310. Units at +0x18, visitors at +0x30, enter/leave perks (4 tags each). No capacity.
- **Enter 0x56c2f0:** returns 0 if the unit is already inside. Otherwise it leaves the visitors, is pushed, and the list is sorted by Level+0x1c ascending (0x56cd90; [U] the sort is stable only up to 32 entries). Then:
  - enter_perks are applied through RPGModule 0x66dfc0;
  - for Building owners, 0x535720 and 0x4e2000 run and 0x6ad112 is sent.
- **Leave 0x56ba80:** erase, leave_perks, 0x5352d0, 0x4e2030, then 0x6ad113.
- NC 9 compacts the NULL slots of both vectors (0x4304b0).
- Callers are tasks (0x522e40 and others).

#### KeepPopulation [O]
- vt 0x89710c. Reader 0x53ee60 reads (string, int) pairs from `targetpopulation`.
- Subscribes to InfrequentQuants at 1.5 s [0x883334] on NC 7 and unsubscribes on NC 0xc.
- **Tick 0x53e940:**
  - The guild is the Building guild, else the Sewers guild. With neither it crashes at 0x53ea0b.
  - Count the live list members by RawId.
  - For each target in order: deficit = target − live − pending (pending from 0x68c940). Schedule each missing unit with 0x68d010, starting at a 15 s delay [0x8970ac] and adding 2 s [0x8970b0] each time. The delay is shared across all types in one tick.
  - The KP makes no RNG draws.
- Notify 0x4c (spawned): if the RawId is listed, the guild AddUnit runs.
- **Spawner schedule** (+0x54):
  - time = timers::set(now, delay) (0x68e751).
  - Quant 0x68d540 runs only if (no Death ext or Death+0x18 != 0) and (Health% > 0, NaN, or no Health).
  - A due entry (time != 0 and time <= now) gets time 0. When enabled it is spawned with 0x68ca70 and erased. When disabled it stays and keeps counting as pending for ever [O]: an entry with time 0 is skipped by every later quant, also after the spawner is enabled again, and only the quant's spawn path erases entries (the other users of +0x54 are the ctor 0x68d0e0, dtor 0x68d1c0, copy 0x68d6a0, saver 0x68c5f0 and loader 0x68d7b0). The pending count 0x68c940 counts every entry of the type whatever its time; its only caller is the KeepPopulation deficit 0x53e940 (MCP procedure_callers ev_5542d0ca31ebd69549c4f7e2e3c84b4aaba059d71a156609783d58a4d0eaddb7). So that type stays one short for good. `residents::SpawnSchedule` does the same.

#### PopulationManager [O]
- 0x4188b0. free 0x418860 = max − reserved − members; NULL member slots still count.
- 0x6ad110: max += population_points (+0x138).
- 0x6ad0c3: if the building is not in_build (+0x74 == 0), its points move from the old kingdom to the new one.
- Prerequisite 0x40f9c0 passes if the commodity has no need flag (+0x28), or if free != 0 (a negative free value passes).

#### DelayedUnitUpgrade and TemporaryActionHolder (upgrade.rs) [O]
**DelayedUnitUpgrade**
- Started by 0x5817c0 with delay = m2UnitUpgradeDelay [0xacba5c] (compiled default 1.0, .con 0.5). At start the fx entity m2UnitUpgradeFx [0xacba14] is spawned and the mover is stopped.
- **Quant 0x564720:** elapsed = f32(dt + elapsed), and it is due when the unrounded sum >= delay. While due it is blocked, and retried every quant, when the owner or guild is missing, on knockback (0x44a0c0 +0x18), when dead (0x44a1c0), or when the spawn fails.
- **Swap order:**
  1. spawn the target at the unit (with nationality and kingdom);
  2. SetOwnerBuilding;
  3. copy the name;
  4. delete the old unit;
  5. set the level if not locked and 1 < L < max (0x56a820, notify 0x35);
  6. copy tags;
  7. local UI 0x63e340;
  8. cash card reset, then m2DefaultUpgradedUnitTreasures [0xacb5c4] (100 compiled, 600 .con);
  9. copy lord_id;
  10. send 0x6ad13c;
  11. add to the population if counted.

**TemporaryActionHolder**
- Holds one record. Add 0x565e30 (from 0x581f60 with "Work time", "Pets cast count" and FXName) fails if there is no owner or a record is already running.
- start_count == 0 → spawn the fx (0x5654b0). With the actions ext (0x4f8ba0): add the action (0x70d110), then call 0x70d6f0 start_count times.
- **Update 0x5658b0:** elapsed = f32(sum). If sum >= life, the action is removed (0x70c900) and the fx deleted. Then 0x5663d0 drops records with life <= elapsed. [I] A removal caused only by rounding skips the action removal.

#### Research (research.rs) [O]
**DB (graphml)**
- Init 0x479e80.
- Attribute labels 0x479bc0: split on ";", split at the first "=", lower-case and trim. Keys (0x479490): cost money, building, building level, tag, time.
- Red fill = global, green = per lab. Any other colour clears the DB.
- At most 296 entries. Edges run parent → child. Validation is in 0x479080.

**Starting research**
- CommodityInvention vt[16] 0x444d40 runs when its trade order becomes front, and starts Invent 0x644ec0.
  - Non-global inventions go to Laboratory::StartInvent 0x642370.
  - Global ones go to 0x644b10 (Inventions SE list +0x20).
- CanInvent 0x642170 requires: not invented, not in progress, the cost check 0x4b1220 passes, all parents invented, and level <= Upgrades+0x208 + 1.

**Progress**
- Inventor 0x478300: no change at progress >= 1. Otherwise progress += dt/time, or progress = 1 when |time| <= 1e-5 [0x889534].
- Lab quant 0x642b50 updates only the front. When it finishes: mark invented (0x432180), send 0x6ad168, pop.
- The trade order and the Inventor run side by side [I].
- invention_actions.set: no reference to it was found in the exe [O]: no defined string contains `invention_action` (MCP search_strings ev_a289a48a5f265927dbe43030e14c98110e094e4d090770f4265ce771e009732b) and exe-decomp all.c builds no `*_actions.set` path.

#### Synced RNG draws in this module, in order
Only placement 0x421ac0 draws: 0x421b93 is draw 1 (→ dir.y) and 0x421bb3 is draw 2 (→ dir.x). Both happen only when the spawn point is within 0.01 of the origin. That happens once per hire without a door bone (0x5862a0) and once per EntitySpawner spawn (0x68ca70) that lands at its origin.
- [U] EntitySpawner crowd 0x68c570/0x68d290 and eSpawn internals.
- No draws in: the PM, seller, TradeOrder, KP, PopulationManager, Home, DelayedUnitUpgrade, holder or research.

#### Open questions
- 0x421570: what "occupied" means, and the mover+0x1c size.
- Whether a max-level upgraded unit falls back to its def level (because L < max fails at L == max).
- DelayedUnitUpgrade retries without end while knocked back or dead.
- The orphan trade order left when the queue is full.
- Payer 0x4b1cf0.
- Gates 0x544290/0x544380/0x572460.
- 0x57bba0 beyond setting +0x10.
- uid assignment.
- Sort behaviour above 32 entries.
- Whether PopulationManager NULL slots are ever compacted.
- What Death+0x18 means.
- Whether a cancel re-fronts the next order.
- The exe's reaction to a DB validation failure.

REA evidence (§6.18): exe-decomp 0x57e370.c (queue size `< byte +0x1c`, 0x57db60 duplicate test only
for type 3, 0x58a9f0), 0x57f180.c (+0x1c = 4), 0x57edd0.c (0x6ad183), 0x57cdf0.c, 0x57d390.c, 0x589400.c,
0x589810.c (15 lists, 0x589910 gate, 0x6ad182), 0x44b000.c, 0x5890b0.c, 0x57df70.c (0x6ad184),
0x57bd50.c, 0x57e5f0.c (0x6ad185), 0x57bdf0.c, 0x5862a0.c, 0x421ac0.c (`<= [0x9b0c88]`, `0.01 < len`,
second draw -> x, first -> y, `* 2^-24 - 0.5`, z = 0), 0x421a40.c, 0x5479b0.c, 0x413840.c, 0x53d760.c,
0x4135c0.c, 0x56c2f0.c, 0x56cd90.c (insertion sort up to 0x20 entries), 0x56ba80.c, 0x53ee60.c,
0x53e940.c (15.0 start delay, + 2.0 per unit, 0x68c940, 0x68d010), 0x68d540.c, 0x4188b0.c (0x6ad110,
0x6ad0c3), 0x418860.c (max - reserved - vector size), 0x40f9c0.c, 0x5817c0.c, 0x564720.c (`dt +
elapsed < delay` returns, [0xacb5c4]), 0x565e30.c, 0x5658b0.c, 0x479e80.c, 0x479bc0.c, 0x444d40.c,
0x644ec0.c, 0x642370.c, 0x642170.c (required level is a byte at invention +0x3c, compared with
`(0x643600() & 0xff) + 1`, where 0x643600 reads Upgrades+0x208), 0x478300.c, 0x642b50.c. MCP read_bytes:
0x883334 = 1.5 ev_78d06bc3c66835f7134b04793a65d257af12ba6260023cf023c1e20b53f3badf; 0x881a90 = 0.01
ev_55799efd082f71e0b27fff10b36dbf1f505426408cdd0501eebf11f4de0571ba; 0x886360 = 1e-5
ev_0b34519448e1ee1b9b9f4b7708168541c1886ef196efa06d6dcda831f76744fd; 0x882e2c = 1e-4
ev_a92ecd2c12cf4b9c18c4f235fdf88146b65cdc7f1d8f2cb79fab26d32c21ab77; 0x8970ac / 0x8970b0 = 15.0 / 2.0
ev_96a3a92ea6a0a5b5bc47578dfebfb11ae004c8cd8bc67db8491578c8413d12f3; 0x889534 = 1e-5
ev_fe7c8f0351b41a10688fe52276973461ac97255487f399c158acafc395785324; 0x9b0c88 = 1e-10 (f32)
ev_eaa00a4d22169e8fbed272e6c3344d15582406c677c5d56392b4051d93141099. Vtables by MCP address_name: 0x89b264
Home ev_90e52d3d5ffab460e0e5b804faf40a625626d9f561d566a0c622210775e17bb0, 0x89710c KeepPopulation
ev_cb3252cdf5b3866680953aaa4e0e73b922071f9fdee0629473644ae05d89cdbd, 0x897750 Building
ev_aae269cfbdd5f424485e1d952a257c907a8ab5a48bcfcc137f9d6a63f8b84bb7.

### 6.19 Kingdom spells, research in the world, hero mana

Code: `m2_game::magic` (data, price, cooldowns, damage), `m2::world::magic`
(research queues, casting), `m2::world::fight` (hero mana), HUD in
`m2::hud` (`InventAction`/`CheckInventionAction` buttons, `LIST_magic`).

Labels: **[O]** observed with REA (static), with the evidence id of the
live REA call; **[OC]** oracle-checked against a recording of the real
game; **[R]** matches a recording of the real game (tools/oracle
`record_spells.js` / `record_mana.js`, replayed by `oracle_spells` /
`oracle_mana` in m2-game); **[I]** inferred; **[U]** unconfirmed.

Recordings (single_01, one game run, casts driven through the sender's
own calls): `M2_SPELLS_RECORDING` 4 files: the 25-spell table, 38 casts
of 24 spells, 42 health changes, 15,228 cooldown-clock samples;
`M2_MANA_RECORDING`: 5 first sightings, 5 level-ups, 4,390 regeneration
quants. Live REA evidence of the recording runs: record_spells Frida loads
`ev_a9b07c765242f7d223e5bb54ebdacdf2f8b7fc505ee34ccee2424101f4daac05`,
`ev_ceb740a1c3b289c9c53698ab0df179829c42b2fcdaf8b46639670621d1a112f1`,
`ev_7087be1f07a10017d6c2d5be77b2acdc3f079fee6dbad693e7ceebeabfdd848e`;
record_mana `ev_ae88b6b2…`; the mana set driver
`ev_7fefbdfab6cc2dcdb389a871c9df3a7b4692f6e4a40fe9edaa7a0821731fb10d`;
the cost-cache probe
`ev_4ea10049da1a3a00baf22847d78a5f29bfb8744f7cf6a9bb371a56d63f03ba41`;
spell loader instructions 0x480b00
`ev_9be6994d5280bdfac73e4369d437b872ea77d81015a1b3a3199c813ce0a06aa9`.

REA evidence (Majesty2.exe, sha256 7665583…fb757):

* `E1` = batch_decompile `ev_97e913a81d470c3158774ad3224e1fa39845d8f54ba9ecdcd052ce7c8289630f`
  (summary view `ev_f2cffb2b57ab36aca056649b95dccc57902c552be3cc2fd428c58bf435675ec1`):
  0x480b00, 0x4dce60, 0x4805e0, 0x480850, 0x480570, 0x480a00, 0x481440,
  0x481ef0, 0x47ed40, 0x65ba10, 0x65bba0, 0x65bc90, 0x4de790, 0x4de2e0,
  0x5ada50, 0x4a2190, 0x4a3820, 0x569630, 0x569ae0, 0x442fe0, 0x4dd140,
  0x47f2f0.
* `E2` = batch_decompile `ev_fd8edebac9e4332a99eed53479de66c13d01f499a10952a39073e738b2142694`:
  cast 0x47f400, 0x5ad350, spell lookup 0x4dd8b0.
* `E3` = procedure_assembly 0x5ad550 `ev_9d10137d947d3acf9d3ed5b210baaf98cbc492b98ba4bab0ced316cc4d469501`.
* `E4` = procedure_assembly 0x4de4e0 `ev_b7a60f38ef64eb0df24ba428e4cbefe306af6d7cab670bac6ffaeddb1cee8ddf`.
* `E5` = read_bytes: XMLFileMerger table 0x8c1b58 `ev_4b7679507f15b1058c0ab4bb7264e911c4669adda92e0924e0f8fb82272851ca`,
  `/spells.xml` merge 0x7304b0 `ev_50fd51361d4cf862beeada59b0764d794e28a25cbe8d8c9e02ce32816ffef406`,
  append 0x730250 `ev_b8990327de79d6ed4be5fc4fd05c8d5bdbec3b6040bd224f0874735775c4dcd4`.
* `E6` = xrefs of the spell loader strings `ev_a0d91c18c9d7eb2fe623bc59aaf6a66ba566860afea55e304741768ba76d41d5`,
  `ev_eb61d72285c219be573170ce602397c06fe345feeba69dea51d41b18b08a1496`; callers of 0x480b00
  `ev_01298bf06fbb25984709089fecb4ddd688715986ccea4a627ed623c90c5f4825`; search_strings
  `ev_7ca82a7f99d4e3b5145829dbc0927d1e6d7c886b08857b3fd696f647458d12fd`.
* `E7` = batch_decompile `ev_ac6fc5c3aa731ed2b657a99eb8177054afe1a2e5177224ab63f11d8c7846d1d0`
  (summary view `ev_fb2d0556dcac89d86a702e3de6a5dac1606a02a4f925ba4699764b130c483b63`):
  CanInvent 0x642170, Laboratory quant 0x642b50, Inventor 0x478300,
  InventUserAction 0x635000, CanUse 0x4a2780, PointSpellWand 0x6582a0,
  area gather 0x482050 (it goes through a scene spatial index, 0x482500 /
  0x4827c0, so the radius test itself stays [U]).

#### Spell data (`gamedata/magic/spells.xml`)
* Loader 0x4dce60 reads `/gameData/magic/spells.xml` into a
  StackArray<Spell, 50> (array ctor 0x4dd140: 0x32 × 0x134 bytes) [O E1].
  The XMLFileMerger entry for `/spells.xml` (0x7304b0) appends the
  `<spells>` children of every copy the repository merges [O E5]: the
  patch pak's copy replaces resource.pak's (FolderType 0 mounts replace,
  see `Vfs::read_merged`), so the base game reads 19 + 4 + 2 = 25 spells
  without duplicates [R s2-28620]; the port keeps one spell per name, a
  later copy replacing an earlier one (the patch's `magic_roots` costs
  250).
* Spell fields (0x480b00, defaults 0x480850/0x480570) [O E1]: `name`,
  `school`, `icon`, `invention`, `BuildingCount {building count}`,
  `conditions target/area/culldownTime`, `cost_money` (int),
  `DamageBlock strength` stored negative and `HealBlock strength` positive
  in one field, damage channel (default magic; `HANDTOHAND` melee,
  `DISTANCE` missile), `PerkBlock perkName`, `CollectMoneyOffPercent` and
  `BldMoneyPercentMulti percent` (clamped 0..100, NaN kept), `UnitSpawn
  name liveTime`, `cost_dependees`, `fliter`, `special`, `instant`,
  `local`; an absent `local` takes the `instant` value just read
  (0x480d83: AL of the `instant` read is pushed as the default) [R: all 25
  spells]. `target` (0x4805e0 returns `("caster" == s) + 3` after the
  first three): enemy 0, friend 1, grave 2, anything else or absent 3
  (the ctor default), `caster` 4 [R: table]. (Corrected: the port had
  caster 3 / other 4.)
* The recorded table (25 spells) matches `SpellDb::load` field for field
  (target, area, cooldown, cost, strength, channel, percents, liveTime,
  flags, dependees, filter, invention) [R].
* `ranges` {min max multi}: the cost multiplier bands (shipped: 0-25 ×1,
  25-50 ×3, 50-100 ×5, 100-150 ×7, 150-200 ×9, 200-250 ×10, 250-10000 ×15).
  The loader 0x4de320 keeps at most 10, defaults min 0, max 10000, multi 1,
  and stores min and max SQUARED (`min*min`, `max*max`, f32) [O,
  ev_8630c821f4b282ecff6472ca3ea552e76388e75de73d97d1b72d4f606cf5dcb3].
  (Corrected: the port compared the squared distance with the unsquared
  bounds.)

#### Casting
1. **Wand** (PointSpellWand 0x6582a0 [O E7]): a point spell snaps to the
   entity under the cursor when it passes the filter; an area spell
   (0x482050 [O E7]) gathers what passes within `area` ([U] 2-D distance,
   inclusive). The wand casts only when can-cast passes and the cooldown
   fraction is below 1.19e-7 [O E1 0x65bc90].
2. **Can-cast** 0x480a00 [O E1]: a summon needs a placeable point
   (0x4214c0; the port: walkable); a target code 3 spell always passes;
   otherwise there is a target, the kingdom exists and the treasury holds
   `cost_money` (no multiplier).
3. **Filter** 0x481ef0 [O E1]: `fliter` classes (one needed), alive (dead
   with a grave for `grave`), not fogged for the caster's kingdom
   (0x59bf20), not inside a building; code 3 passes here; then a
   nationality, and the relation 0x42a650: enemy 1, friend 2 or 3,
   `caster` (4) 3, grave 2 or 3. [I] The port codes 3 own kingdom, 1 at war, 0 otherwise.
4. **Sender** 0x5ada50 [O E1]: starts the cooldown, takes the cost
   multiplier 0x4de790 and sends SpellCastUserAction.
5. **Cost multiplier** 0x4de790 [O E1, E4]: 1 when the kingdom has no
   finished building with a `cost_dependees` class (CostCache 0x4de800);
   else the band (0x4de2e0: first with `min <= d2 <= max`, both ends
   inclusive, ev_908c96f3...; corrected from `< max`, else 1) of the
   SQUARED 2-D distance to the nearest one (0x4de4e0: no square root,
   start 3.4028235e38, strict less; the distance stays unrounded in x87
   until passed on as an f32, which the port now does in f64). [R] With no
   dependee building of the caster (cost cache empty) the multiplier is 1
   (38 casts); the banded case was not recorded (the only magic building,
   a guild_mage, belonged to another kingdom, which the cache add 0x4deb60
   skips). `record_research.js` `mult` then spawned a player guild_mage
   (`m2SpawnCrowd`) and asked 0x4de790 at points 0..150 m from it: 840
   multipliers (magic_lightning, magic_tunderstorm) all match
   `SpellDb::cost_multiplier` [R]: d2 625 ×1, 676 ×3, 2500 ×3, 2601 ×5,
   10000 ×5, 10201 ×7, 22322 ×7, 36662 ×9, 39635 ×9, 44336 ×10 (the
   boundary belongs to the lower band). magic_heal and magic_recon have no
   dependees (×1). Test `install_research_replay`
   (`M2_RESEARCH_RECORDING`).
6. **Apply** 0x5ad550 [O E3]: multiplier 1 for `instant` spells, else the
   sent one; refused when the treasury is below `cost_money × mult`; cast
   0x47f400 [O E2]; the kingdom pays `f32(cost_money × mult)` [R: 36
   casts, money after = f32(money - price)]; apply checks no cooldown (a
   second cast in the same frame went through and paid) [R]; event
   0x6ddd29 (spell cast). A peer's non-`local` cast plays
   `player_spell_gfx` at the point (0x5ad350 [O E2]; not drawn yet).
7. **Cast** 0x47f400 [O E2]: targets 0x481440 [O E1]; extortion when
   `percent` > 1.19e-7 (0x47f2f0 [O E1], see §7.3.10); a summon (0x47ef20
   [U]: the port spawns the unit for the kingdom and kills it after
   `liveTime` [I]); `BldMoneyPercentMulti` with a cooldown calls 0x656860
   [U] (not carried out: `Event::Unsupported`); per target the perk (when
   it has an RPG module; perk add 0x66dfc0) and the health change.
8. **Health change** 0x47ed40 [O E1]: damage on a target with an RPG
   module is `-((55 / (defence(channel) + 50) - 0.1) × |strength|)`;
   without one, `+|strength|`; a heal is `+strength`. Applied when
   `|(v + d) - v| >= 1e-5`; event 0x6ad00a when lowered, notify 0x47
   alive or 0x50 dead. [R] 42 changes (bears def 20, wolfmen def 30, a
   wolfman at def 0 after magic_rust, heroes, a peasant house, heals
   clamped at max). [I] Buildings without RPG blocks in the port take
   damage at defence 0 (the shipped buildings have an RPGModule).
9. **Cooldowns** (CulldownManager vt 0x8aec3c) [R]: the clock is
   `f32(f32(ms) × 0.001f)` (every `now` given to 0x65ba10 matched, 15,228
   samples; the port kept f64 seconds before); start 0x65bba0 runs only
   for a cooldown above 1.19e-7 and stores now and the duration (`culldownTime`; the `special`
   spells share one record whose duration is the longer of the old and
   the new); remaining 0x65ba10 is 0 once `now - start >= duration`, else
   clamped `duration - elapsed`; fraction 0x65bc90 = remaining /
   duration (0 for a duration at or below 1.19e-7). The fraction before
   and after each of 38 starts and the special record of 6 regalia casts
   match [R]. [I] The game's manager
   is the local player's; the port keeps one per kingdom.
10. [I] A spell is offered when its `invention` is researched and its
   `BuildingCount` met; the magic panel lists the known spells with an
   invention (regalia and scenario spells are granted elsewhere, [U]).
   Spell icons use the `BUT_<icon>` textures [I].

#### Research in the world
* `InventAction` (InventUserAction 0x635000 [O E7]) / `CheckInventionAction`:
  the button is hidden unless the building's shop sells the invention
  (shops.set `inventions`), and hidden once invented [I]; active when
  CanInvent 0x642170 [O E7] passes (not invented, not in progress, price in
  the treasury, parents invented, `Building Level <= upgrade + 1`). The
  price (`Cost money`) is paid at the order [I]; the front of the
  building's queue steps by Inventor 0x478300 [O E7] each quant and, at 1,
  the invention is done (Laboratory quant 0x642b50 [O E7], event
  0x6ad168). Inventions are **per laboratory** [O, REA instructions
  ev_e3ede3cbe7d923a792aac8d2fad57eaf3aca6223ca1cbe17d5b836c0333e87ef]:
  IsInvented 0x644570 reads the invention's global byte (+0x44, 0x644140)
  and, for a non-global one, asks the building's own Laboratory (building
  +0xa0 extender at index 0x54bae0) through 0x641f70 (its +0x24..+0x28
  list); only a global one is the kingdom's (0x477f90). In-research
  0x644200 is per lab the same way (0x641e20 on lab +0x34). The shipped
  graphml has no global inventions, so every warrior guild researches its
  own warrior_imp_attack and every smithy its own Swords_1; a shop item's
  `{invention}` prerequisite is asked of the seller's lab (0x43e420 ->
  0x644840), CanInvent 0x642170 and the bot's list filter 0x644990 check
  the parents in the same lab, and SC_InventionExist (0x6f1bd0) asks each
  matching building. Port: `World::lab_inventions` (building -> list in
  research order, saved, STATE_VERSION 31, hashed; a save's `laboratory
  {inventedinvention X}` maps to it both ways), `invented_at` / `invent_at`;
  `World::inventions` stays the kingdom's record (every invention any of
  its labs finished: the SpellBook's gain on 0x6ad168, the planner) [I: a
  spell stays known after its building falls]. A destroyed building's
  queue and lab list are dropped [I]. 0x644990 also differs from
  CanInvent at the building's own level: `level == upgrade + 1` passes
  only while the building is not upgrading (0x544400 at 0x644a8e) [O, REA
  instructions ev_53590bfd486fe93e0f5329e308f9625a0f3c532bb234814857ffd70087cda1f7]
  (`World::invent_available`).
* Recorded (`tools/oracle/record_research.js`, pid 47992, single_01, orders
  built with the InventUserAction ctor 0x634d20(entity id, invention, kd
  id) and applied through Game::ApplyUserAction; the UI path 0x5aeea0 and
  the Kingdom Bot 0x673120 build it from entity +0xa8) [R]:
  magic_call_to_arms at the guild_warrior 300, magic_recon at a
  guild_hunter 150, magic_lightning then mage_fireball_attack at a
  guild_mage 200 each. The price leaves the treasury in the order's quant,
  also for an order queued behind another; StartInvent 0x642370 for a
  queued one runs in the quant its predecessor completes. Each takes 15.0 s
  of Inventor steps (243 real-time quants, first the quant after the
  order) and the Laboratory quant marks it invented (0x432180) in the
  quant it reaches 1: done 15.025 s after the order, the queued fireball
  30.0 s after the lightning. Level-2 research (warrior_imp_attack,
  warrior_maim_attack, hunter_imp_attack) is refused before the guild's
  upgrade. InventUserAction does not check that the building is the
  orderer's: the map's guild_mage belonged to another kingdom. The port
  (`install_research_replay`): 4/4 prices and completions within one quant
  (15.050 vs 15.025 s, 24.950 vs 24.926, 97.300 vs 97.283, 112.350 vs
  112.320 s from the first order).
* Prerequisites `{invention X}` (build, hire) now need the invention.

#### Hero mana (Game::Mana, vt 0x89af5c)
* The extender (ctor 0x569ae0 [O E1]) holds ValueBounds value/min/max (max
  default 100). Units whose def has a `Mana` component get max =
  RPG max mana (0x66cac0); [U] a new unit starts full.
* A mage's Mana is 1 of 1 when first seen; its first notify 0x35 sets
  the RPG maximum, full [R: 5].
* Level up (notify 0x35/7 in 0x569630 [O E1]): the new maximum, the value
  keeping its ratio, `f32(f32(v / old_max) × new_max)` [R: 5]; notify 7
  leaves it unchanged [R: 5].
* Regeneration (notify 9 in 0x569630 → 0x442fe0 [O E1]): `+dt` per quant
  while below the maximum (0x4a3cd0), when the scene runs the game
  (`the_exref+0x504`): `f32(v + dt)` clamped [R: 4,390 quants of 3 mages
  after their mana was lowered through the game's setter 0x5694d0].
* Not recorded: mana spent by hero actions (no mage cast in 15 minutes),
  the area
  gather radius, the target filter codes against the port's relations,
  extortion amounts.
* CanUse 0x4a2780 [O E7] → 0x4a2190 [O E1]: an action with a mana cost above
  1e-6 needs a Mana extender with `cost <= value`. Execute 0x4a3820 [O E1]
  spends the cost (0x4a4640 with `-cost`) before setting the cooldown.
  The port now lets units pick harmful actions with a mana cost and
  spends it when the swing starts; perk `ManaChange` blocks change mana.
* Spending mana raises the mana event (0x6ad121) for the hero's mana
  reflex (0x569360, below `mana_min_percent` it drinks a ManaPotion). A
  ManaPotion sets mana to `((cur / max) * 100 + effect) * max * 0.01`
  ([I] the HealthPotion rule 0x6506e0 on the Mana bounds; the ManaPotion
  use was not traced).
* Not done: buff and heal actions (the port's fights pick harmful
  actions only), invention-gated hero abilities bought at guilds
  (`CommodityAction`), resurrection (`resurrect_if_can`), spell effects
  (FX), the hero AI's own spell casting (CastingTask vt 0x893aa4).

### 6.20 Loot chests, the dead, parties and lords (`world::heroes`)

Traced with REA (decompile-all output and live `procedure_pseudo_code` /
`read_bytes` calls), recorded with `tools/oracle/record_heroes.js`
(`oracle_heroes`, `M2_HEROES_RECORDING`). Code: `crates/m2/src/world/heroes.rs`,
`m2_game::loot`, `m2_game::lords`.

**Loot chests.**
* Chests (`entity/items/loot/chest/chest.def`, classes `loot chest`, the
  `LootPickup` extender, EntityPrimeCost 300) are placed in `.mi` files
  (45 on single_01, 135 on pp02). The world now loads every entity whose
  def has `LootPickup` [O].
* LootPickup (vtables 0x8bff24/0x8bfefc/0x8bfef4, ctor 0x725e90): vanish
  time 7.5 s, opened flag +0x3c, strategy +0x40 = RandomizerLootPickUpStrategy
  always (vtable 0x881d1c, ev_a0ceb4592ac306b64855762b4965e6f221bb20dfc1dd5dafa6061c7941a6cf83).
  The `.mi` `treasures {money 50}` block is not used while a strategy is
  set [O]. Open 0x725f70: opened = 1, class `loot` removed (LootObserver
  drops it, event 0x6ad188), `open` animation, deadline now + 7500 ms,
  sound event 0xd. Quant 0x725e30: past the deadline the opacity falls by
  the quant delta, deleted at 0 [O].
* CollectLootTask (vtable 0x895764, evidence ev_40aa41918ccbab4b9c3cdf93a5b777c0aa9e6447772628397e5fb3e988b3f027):
  candidates 0x529880/0x52a170 are the loot list entries without
  `loot_locked`, 2-D distance below the sensor view radius, not fogged;
  OnStart 0x5295e0 adds `loot_locked`, OnStop 0x529630 removes it.
  Process 0x528ca0: pursue; within h2h distance + radii open the chest,
  voice `collect_loot`, deadline now + 1 s; then PickUp [O]. Allure: the
  AttackEntity form with the prime-cost loot term (§5.1). The port: [I] no
  facing test, no fog test, reach = h2h + 1 m.
  [R] 2 of 2 recorded pickups came 1003-1007 ms after the open.
* RandomizerLootPickUpStrategy::PickUp 0x414dc0
  (ev_36a115792e59c59f866796b236056288fc562f9a8b2f9103433b2f19b486b248):
  `r = (s >> 8) % 100 + 1`, minus Armour (10) → armour 0x414b00, minus
  Weapon (10) → weapon 0x414330, minus Elixir (30) → elixir 0x414050,
  minus Potion (43) → potion 0x413d50, else artefact 0x414880. When the
  item function gives nothing: `(s >> 8) % m2ChestRandomGold + 1` gold
  (GiveMoney 0x718280) and the `m2RandomChestGoldFX` effect [O].
  [R] 2 of 2 recorded pickups: the first draw picked the item function
  (potion both times), the potion made exactly one draw and gave the
  bottle. After the item the game makes 4 more draws (the pickup effect
  spawn) that the port does not make [I].
  Armour 0x414b00: a grade g by Armour1/2 (50/30), the armour offered is
  g + 1, given only above the worn grade [O]. Potion 0x413d50: health or
  mana by a draw, only when the Purchaser's limit for that type is ≥ 1 and
  not reached (0x4fb180) [O]. Weapons, elixirs and artefacts are not given
  by the port [I] (their draws differ: see the recorded draw counts).
* No death drops: Death 0x439d30 drops an item only when its vt+0x30 is
  true, and it is 0 for every item class (read_bytes 0x89ddf4 = 0x58d340,
  ev_6e74fa144fcac0450d34a39b7748e8c3e87242615bf4f002356e0ecbb55c554c) [O].

**The dead and the graveyard.**
* UnitDeath phase 7 hands a dead hero to its kingdom's KingdomDeadUnits
  list (GraveManager, scene extender 0xacc658), at most 32 [O]. The port
  moves the hero out of `World::ents` when its corpse would vanish
  (CORPSE_MS) into `Heroes::graves` [I: the moment].
* Price 0x5a5380: `f32(((level - 1) * k2 + 1) * k1 * hire)`, k =
  m2ResurrectCostCoefficient_1/_2 (1, 0.5), hire = the CommodityUnit gold
  (0x449670) [O]. Resurrect 0x5a5e40 (RessurectHeroUserAction 0x5c98f0 →
  GraveExtender 0x5a7650, ev_e7d480deaf2a41c5a8729072b9f9f18b218f6bb236cdc6d99c62295aed198693):
  the hero must be in its kingdom's list and the price affordable; pay,
  health `max * 0.8` (m2UnitDeath_ResurrectHealth 80), placed at the
  graveyard's door bone, `ressurect` fx [O]. The graveyard's own kingdom
  is not checked [O].
* CheckGraveyardResurrectAction 0x620380: active iff the player has a
  dead hero [O]. The port's button raises the cheapest (the panel's
  default sort) [I: no panel].

**Parties** (PartsBuilder `parts_builder` on the tavern; evidence
ev_3edf212609a03371495af918f9f0d7e00fbfb6305836db7a872a79e3ecd7f90d,
ev_2582f635f6f1fd0a905a534cde01db29ed4f663ef66724717e39ca040272a53d,
ev_9885c5e05f8490d035c76dd860fef9753d92b6ce2c08b62aed5cc6590c3df49f,
ev_d2347bf79b5d812118e02534d67e25bc881892eb5e95f51c0447fbf763a6dbcf,
ev_992d1908e296fce00a32ded1e9ada729eef24f15c0768621f2204a50e2fd2f9b,
ev_64d3b7b33a8ce21493630a2ab2c9b1f976e91b46c4fa4014869659049709066a,
ev_362ea5de1b4af88d50c85c57d050e47b5257b1be6db00038c634d4da14a60c6e,
ev_4867464e829575f930a68c418aa53194bd5ec9ac9e80737809e273709a079ad0,
CastingTask vtable ev_500065ce204e72f5250f11d21643065263607bfe6008ab8efebe1d04138845d0):
* GatherPartyUserAction 0x5b5dc0: free; the tavern casts; one casting
  tavern per kingdom [O].
* CastingTask: only heroes with party id −1; candidates are own taverns
  that cast; allure `casting_task_total_allure` (50); OnStart registers
  the hero with the builder, OnEnd removes it; notify 0x5a ends it [O].
  The port waits within m2Radius_PresentPrize of the door [I: the ring].
* Four rank slots, sorted by unsigned rank, the first leads (0x4253c0).
  Add 0x4f6710 (registered, not slotted, free slot, rank = ++counter),
  Remove 0x4f67c0, RandomFill (candidates within m2PartyGatherRadius 15,
  3-D; synced shuffle 0x5b6fe0: for i in 1..n, j = rng(i + 1), swap) [O].
* Approve 0x5b4300: pays m2PartyGatherCost (500) from the treasury
  (nothing when short), then 0x4f70a0: party id = ++counter (first 1),
  members lock safety mode (+0x35), take id and rank, followers
  ProtectEntity(leader, 10, 12); Cancel is free [O]. No party pay beyond
  the 500 [O as far as traced].
* PartsObserver quant 0x4f2b60: parties marked for destruction go once
  out of buildings; per party a Periodic m2Party_UpdatePeriod (0.8 s, the
  first poll draws its phase): followers ≥ 15 m from the leader speed ×1.5,
  ≤ 10 m back to normal (0x4eaf00 / 0x4eaf30) [O].
  [R] one Kingdom-Bot party on single_01 (record_heroes.js, 4 members):
  the first poll 13 ms after the approve, the second 447 ms later, then
  every 800 ms (±10 ms of quant rounding) for 51 calls; the game calls
  0x4eaf00/0x4eaf30 for every follower at every poll and the flag at +4
  makes repeats no-ops, which the port's `fast` flag reproduces. The
  synced shuffle 0x5b6fe0 matched 2 of 2 recorded shuffles bit-exact.
* The leader enters a building: followers go in too; it leaves: they
  follow again. Reactions are relayed to the others (notify 0x5b/0x5c)
  [O]; the port relays them next quant [I]. Death: out of the slot, new
  leader, an empty party disbands; resurrection puts the hero back at its
  rank [O].

**Lords** (ev_3c2c9dba2e4b7822dd1aeb4d1ede41dc309d78015490a63ecc8b4b019d516dd5 0x5c0050,
ev_fad382d8aeb1633c8dbcc0c77172a0e3250c8b76121e8918df8290af3a2fd466 0x62ce00,
ev_06d1bc92986affbfb808a104226a124e7c8a3ab7a15e3c8f639cfb6a5f5cbf2d 0x565270):
* The profile's campaign record holds up to 28 LordEntry keyed by the
  mission the hero was made a lord in (its lord id); find-or-add
  overwrites the last at 28 [O]. `m2_game::lords::LordRoster`.
* LordsTransferWindow commit 0x62e1c0: re-capture the living lords, capture
  the chosen hero under the mission name, save the profile [O]. World API:
  `lord_candidates`, `commit_lords(k, selected, &mut roster)`,
  `set_lords(roster)`, `capture_lord`, `rename_unit`.
* Hall of Lords (class `hall_lords`): active when ready, the player's,
  fewer than 3 lords alive or dead (0x4d9b20) and a lord available
  (campaign lords minus present lord ids); price `f32(((level - 1) * k2 +
  1) * k1 * hire)` with m2LordCostCoefficient_1/_2; SummonSelectedLord
  0x5c0400 spawns it at the door at once and pays [O]. The port's button
  summons the first affordable lord [I: no list window]. Gold is captured
  as 0 [O]; the port stores the fighter state as the `rpgmodule` blob [I].

## 7. Economy

How gold moves in Majesty 2, traced from Majesty2.exe. Conventions as in docs/simulation.md: **[O]** observed in the disassembly or shipped data (with address), **[I]** inferred, **[U]** unknown. Amounts are `Game::TreasureKeeper` f32 values; every Set/Add rounds to f32 and intermediates of one expression stay in x87 registers. Code: `m2_game::economy`.

The money cycle in one paragraph [O]: the kingdom treasury pays for buildings, hires and services (§7.2); shop sales other than hires credit the selling building's tax account; heroes earn gold from kills, loot and caravans through `Unit::GiveMoney` 0x718280, half to each cash card (§7.3, §7.4); a tax collector empties building tax accounts above `min_collect_money` and pays its card into a castle or guard tower once it holds `min_duty_money`, which lands in the treasury (§7.3); buildings with a TreasuresGenerator add their per-day income to their cash machine, the castle's straight into the treasury (§7.4). Heroes never start PayDuty, but every GoSafetyBuilding rest leaves the unit's tax card in the building's machine, so heroes' tax halves reach their guilds and taxers carry them to the castle (§7.3.1).

### 7.1 Treasure keepers (`Game::TreasureKeeper`, vtable 0x88ccc8)

Every amount of gold in the game is a TreasureKeeper: the kingdom treasury, the two cash cards of a unit, the accounts of a building cash machine, prices and costs.

| Offset | Field |
|---|---|
| +0 | vtable |
| +4 / +8 | money (f32) / kind id 0 |
| +0xc / +0x10 | wood (f32) / kind id 1 |
| +0x14 / +0x15 | "present" flag of money / wood |
| +0x18 | save-game id (registry map, invalid = 0x9b4e70 value) |

- [O] Two kinds, names at 0x88cc48: `money` (0) and `wood` (1). Wood is never used by the shipped data. Name lookup 0x4b1e20 is a `std::map<string,int>`: exact, case-sensitive.
- [O] Virtual slots: [1] Load 0x4b1f60, [2] Save 0x4b1700, [3] Set 0x4b1130, [4] Add 0x4b1150. `Game::Cost` (vtable 0x881b8c) shares Set/Add; `Game::Kingdom` (vtable 0x8ae834) overrides Set/Add (running total at Kingdom+0x4054c and event 0x6ad07f, see the income section).
- [O] **Set** (0x4b1070) stores the f32 first, then throws `ENegativeValue` ("Negative value of treasures set") if the value is below 0; NaN passes. **Add** (0x4b1150) is `Set(f32(value + d))`.
- [O] **CanPay(cost)** 0x4b1220: for each kind present in `cost` whose amount is above 0 (NaN skipped), the keeper must have the kind present and `cost <= value`.
- [O] **Pay(cost, receiver, throw)** 0x4b1280: if CanPay, then for every kind present in `cost`, whatever its amount: `self.Add(k, -cost)` and `receiver.Add(k, +cost)`. Otherwise false, or `ENotEnoughTreasures` ("TreasureKeeper: Can't pay (not enough treasures)") when `throw`. 0x4b13d0 is Pay(cost, null, throw=true).
- [O] **AddAll(other)** 0x4b1380: `Add(k, other[k])` for kinds present in both. `operator+` 0x4b1860, `operator-` 0x4b18c0 (a throwing Pay), `operator*` 0x4b1920 (Scale 0x4b13f0: every kind, present or not, `Set(f32(v*k))`).
- [O] **Take(from, kind, amount)** 0x4b1170 (on the receiver): kind 2 means every kind present in the receiver with amount -1. Moves `amount < 0 ? from : min(amount, from)` with `self.Add(+x)`, `from.Add(-x)`; skipped when `from` lacks the kind.
- [O] **RoundTo(step)** 0x4b1c20: `inv = f32(1/step)`; `x = v*inv` (unrounded); `n = trunc(x + 0.5)` if `x > 0` else `trunc(x - 0.5)` (_ftol2); `Set(f32(n*step))`.
- [O] Shared keepers: zero 0x4b1d50 (both kinds present, 0), max 0x4b1cf0 (both present, FLT_MAX); money-only constructor 0x4b1db0 (copy of zero with money set); default constructor 0x4b1430 (nothing present).
- [O] Loading: `Load` (0x4b1f60) reads amounts only, in two forms: `{values N {"money" 50} ...}` plus optional `{id N}`, or a flat `"money" 50 ...` list (with `id`). Present flags come from elsewhere: the `treasures` extender's `{allowed "money"}` (0x7253a0) or a DDA Cost block. **DDA Cost** (0x4b19a0, sublevel "Cost"): per kind a bool node named after the kind (`{money}`) sets the present flag; when set, `"count money"` (f32) is stored through Set.
- [O] The `treasures` extender (`Game::TreasureKeeperExtender`, vtable 0x8bfe18, name "treasures" 0x7255d0) is used only by the 3 chest defs; units keep gold on cash cards (taxes section), not here.

Rust: `treasure.rs` (`Treasure`, trait `Keeper` for the Set/Add override, `pay`, `add_all`, `take`, `rounded_to`, `load_values`, `load_dda_cost`).

REA evidence: exe-decomp 0x4b1070.c, 0x4b1130.c, 0x4b1150.c, 0x4b1170.c, 0x4b1220.c, 0x4b1280.c, 0x4b1380.c, 0x4b13d0.c, 0x4b13f0.c, 0x4b1430.c (layout +4/+8, +0xc/+0x10, flags +0x14/+0x15, id +0x18 = DAT_009b4e70), 0x4b1860.c, 0x4b18c0.c, 0x4b1920.c, 0x4b1cf0.c, 0x4b1d50.c, 0x4b1db0.c, 0x4b1e20.c; RoundTo asm ev_771b116ca61590926f0b4f37dbaa90f18d896825395caae80a386b3b11b9af6b (`fld1; fdiv step`, 0.5 at 0x880130, `test ah,5; jp`, _ftol2, Set 0x4b1070); vtable 0x88ccc8 read_bytes ev_988a08a1e5484910b96addd2de0145874f79b23058c7428df7a1b53fefb7fcba (slots 1-4 = 0x4b1f60, 0x4b1700, 0x4b1130, 0x4b1150); Kingdom vtable 0x8ae834 ev_e43944048094dc598e9dca448e23e9ef814fa360b769d06220f0bdf7ffc572b3 (slots 3/4 = 0x656320/0x6563a0); Cost vtable 0x881b8c ev_107ab748e40e6ffac07f46adfd0b79f3219131dbff4843d4c25877a8edb63ad7 (slots 3/4 = 0x4b1130/0x4b1150); names 0x88cc48 ev_b22b1e80ee7a5829d20e1252b05e4d081bf1b2bb90441dfdcb9cea5cb291a08e ("money" ev_5994a38cc282fcde2f71dfa6061da9827b5da47ece0d49570305012e4573c1b1, "wood" ev_93f281ccce9d7c306865f9537d062d9af01014e634e7dd0ee455d2b2fc95c98b); 0x9b4e70 = -1 ev_dfceae39f3374f77cc215963270230349e8c6b7146893b6b953d5fb0a62729fb. The "NaN passes" remarks follow the x87 compare shapes and are not visible in the pseudocode.

### 7.2 Shops and commodities (`Game::Trading`)

#### 7.2.1 Loading `set/trading/shops.set` [O]
- `LoadGlobalTradingSettings` 0x587940 (wrapper 0x588070, path 0x57b390) clears the `ShopsVector` and runs the generic DDA vector loader (`xDda::xService::Load`, dda.dll) over the whole file. Two mounted paks carry the file: the base game's copy (32 shops, 269 commodities) and the expansion copy (65 shops, 549 commodities, 111,472 bytes). The expansion copy replaces the base one (the VFS mount order of formats.md); there is no merge for .set files [I].
- Each top-level node is a `Game::Trading::Shop` (DDA 0x44d470): `entity_id` (+0x26c, the selling building entity), `version` (+0xc), and 15 price lists at +0x230, one per commodity type. The sections are looked up by name (`xDda::SublevelBegin`), in enum order, so file order of sections is irrelevant; commodities keep file order. Sections are read only when the DDA context mode is 0x30 or 0x40; mode '@' (0x40) also validates every commodity (vtable +0x24, logs "... in commodity ..." 0x44bc50).
- **Commodity types** (table 0x89db70): units 0, buildings 1, unit_upgrade 2, inventions 3, temporary_action 4, lord 5, potions 6, weapon 7, rest 8, experience 9, armour 10, actions 11, elixir 12, artefact 13, enchant 14.
- **Versions** (`xIo::xRepository::FolderType`, table 0x89c2f8): original 0, expansion_1..3 = 1..3, paypack_1..4 = 4..7. Commodity version at Commodity+4 (DDA 0x58cf10).
- **Base commodity** (`Commodity`, vtable 0x89dbfc): version +4, Cost keeper +0x5c (DDA Cost block), "Production time" f32 +0xa4 (getter slot 5 0x58c610), back pointer to the shop +0x110 (set by the shop loader).
- **Fields per type** (as in the shipped file): buildings: Cost, Entity, "Max count", "Max upgrade", Prerequesities {gold}{"heroes count"}{buildings "a b"}, "Upgrades prerequsity" {"N" {buildings x}}; units: Cost, Entity, "Max count", "Production time", {"Need population points"} flag, {buildings x}; unit_upgrade: "Base entity", "Target entity"; inventions: invention, prerequsity {"Buildings count" {building b}{count n}} / {buildings x}; actions/enchant/potions(Bottle)/elixir/artefact: name, "Production time", Cost, Prerequesities {invention}; weapon/armour: name, "Production time", Prerequesities {invention} (no Cost: the price comes from the item definition, GetCost 0x43fca0 / 0x4484d0); temporary_action: Action, "Production time", Cost, "Work time", "Pets cast count", FXName; rest: optional Cost, "Healing time", "Resting time". No shipped shop sells `lord` or `experience`.
- **Shipped counts** (install test): 65 shops (versions: original 37, expansion_3 18, paypack_2 4, paypack_1 2, expansion_2 2, expansion_1 1, paypack_3 1); commodities: buildings 42, units 26, unit_upgrade 11, inventions 164, temporary_action 3, potions 4, weapon 93, rest 34 (6 without Cost), armour 93, actions 56, elixir 15, artefact 6, enchant 2. Every Cost block has `{money}`.
- [U] Seven entries are written `{## "name" ...}` (ice mage staff 2, fatherfrost weapons 1-3 and armour 1-3). The SDL head is `##`; whether io.dll's reader treats `##` as a disabled entry is not traced. The Rust loader keeps them named `##` with the quoted name aside.
- [U] How a mission selects shops/commodities by version (`ShopVersionSelector` DDA 0x57b030, `ShopsFilter` 0x57a3a0, mission "shops" data 0x587510 "> while loading shops mission data", `RemoveInvalidShops` inside 0x588070's range) was not traced.

#### 7.2.2 Prices (GetCost, vtable slot 6) [O]
- **Checked at run time** (8.0): 25 building prices (10 first of their kind, 15 raised) match `prices::building_cost`, and 40 Pay calls (11 paid by the kingdom) match `treasure::pay`.
- Base (0x58c620): a copy of the shops.set Cost (+0x5c).
- **Buildings** (0x4ce130): `n` = number of buildings of the same entity the buying kingdom already owns (registry 0x538110); `n` times `cost += f32(cost * f32(1/m2BuildingCostChangeCoefficient))` (Scale then AddAll); then RoundTo(10). With the shipped coefficient 2.0 each owned building raises the price by half (150, 230, 340, ...); the default 1.0 would double it.
- **Unit upgrade** (0x4cd430): the recruit cost of the target entity (first `units` commodity for that entity in the mission's shops, 0x449670, else the zero keeper), then `Scale(f32(m2UpgradeCostCoefficient_1))` and `Scale(f32((level-1)*m2UpgradeCostCoefficient_2 + 1))`, level = the unit's Level +0x1c; without a unit the plain recruit cost. This matches the .con comment `cost = base*k1*(1 + k2*(level-1))`, with two f32 roundings.
- **Resurrection** (0x5a5380): same two-step scaling with m2ResurrectCostCoefficient_1/_2 (details in the rewards section).
- **Lord** (0x444000; console version 0x4d9940 used by the UI check): money only, `f32(((level-1)*k2 + 1)*k1*m)`, `m` the recruit money, one rounding (commodity copies of k1/k2 at +0x138/+0x168, level at +0x190).
- **Inventions** (0x444bf0): the invention definition's cost (lookup 0x4793c0), zero keeper if none.
- **Party gathering** (0x5b4300, UI 0x5b5180): allowed when `money >= m2PartyGatherCost`, then `Add(money, -cost)`.

#### 7.2.3 Purchase transaction (`EntitySeller` order making 0x582b90, its copies 0x57d390 / 0x57d620 / 0x57d8b0 and the Purchaser's 0x4fe980..0x4ff8e0) [O, R]
The function exists in several identical copies: 0x582b90 (rest and other direct orders), 0x57d390 / 0x57d620 / 0x57d8b0 (called from the queued order action's ctor 0x57cdf0, which the user actions and the Kingdom Bot go through: hero hires and research), and the seven Purchaser copies 0x4fe980 (armour), 0x4fec10 (weapon), 0x4feea0 (action), 0x4ff130 (artefact), 0x4ff3c0 (enchant), 0x4ff650 (potion), 0x4ff8e0 (elixir) that 0x4fb9a0 picks by commodity type. Arguments: commodity tag, type, payer keeper, ?, buying entity.
1. Find the commodity (0x58a8f0) and take its price `GetCost(kingdom)`.
2. The payer pays with the throwing Pay (0x4b13d0): the kingdom treasury for hires and research, the hero's personal cash card (0x718080, card +0x20) for purchases [R].
3. When the order has a **buying entity** (the fifth argument, a hero; `cmp [esp+0x68], 0` at 0x582c65 / 0x57d6f5, asm ev_83ddaa40ab4cc014e51e8ad8df9a0eac4ceed489baa931fab74a51ad6b0447db and ev_cab2e80ff56520ae8319d11796d7da4efb1fd8e4dc6ee931d7762b99907d1759; the decompiler shows it as a test of the type), the seller building's cash machine account 0 (Building +0x7c, vtable +0x18(0)) receives the same price (AddAll 0x4b1380); the tax collector later carries it to the treasury. The kingdom's own orders pass no buyer and credit nothing. (Earlier text here said "every type except units"; the recording disproved it: research orders, type 3, credit nothing either. `prices::pay_order` now takes the buyer flag.)
4. A `TradeOrderWithCallback` is created (0x589400) with the payer keeper id (+0x20) and an order id, and queued in the seller's per-type queue (EntitySeller + type*0xc + 0x24); the first order of a queue starts at once. Production and delivery belong to the buildings part.
- [R] Hero hiring therefore costs the kingdom without crediting the guild; so does research. Path: RecruitHeroUserAction (vt 0x8abc9c ev_a3897e901429062a65156e61da5f7a84d797e3a4663c4dfdb8f3abafb0cc8583, ctor 0x636300, execute slot 3 0x636560) checks with 0x58a9f0 (CanPay of the price) and queues 0x57eec0 -> 0x57edd0 -> order action 0x57cdf0 -> 0x57d390, which pays (stack of the treasury Pay in a Frida probe: 0x57d688 / 0x57d3f8 -> 0x57cfa2 / 0x57cf4b -> 0x57ee2c). [U] For a castle seller, account 0 is the kingdom treasury itself (castle cash machine), which would refund a building bought there; whether building purchases go through this path (or through the separate UI path 0x464510 "Not enough treasure to buy this building") needs a recording.
- [O] UI pre-check (0x461470, "Can't buy hero ... Not enogh treasure."): `kingdom.CanPay(GetCost(kingdom))`, then a user action (0x5aee20 → `Game::ApplyUserAction`) carries the purchase, so it runs in the synced turn.
- [U] Cancel/fail refunds (`TradeOrderCallback` and the Buy*OrderCallback classes) were not traced.

#### 7.2.4 Constants
| Setting | Address | Default | Shipped .con |
|---|---|---|---|
| m2BuildingCostChangeCoefficient | 0xac04c4 | 1.0 | 2.0 |
| m2UpgradeCostCoefficient_1 / _2 | 0xabfad4 / 0xabfb04 | 0.5 / 0.5 | 1 / 0.2 |
| m2LordCostCoefficient_1 / _2 | 0xac0780 / 0xac07b0 | 0.5 / 0.5 | 1 / 0.5 |
| m2ResurrectCostCoefficient_1 / _2 | 0xacc69c / 0xacc6cc | 0.5 / 0.5 | 1 / 0.5 |
| m2PartyGatherCost / Radius | 0xacca68 / 0xacca38 | 150 / 15 | 500 / 15 |
| m2PurchaseMovement_BuyingTime | 0xabf17c | 2.0 | 7.0 |
| m2PurchaseManager_ActionCost | 0xac518c | 2.0 | – |
| m2DefaultUpgradedUnitTreasures | 0xacb5c4 | 100 | 600 |
| building price rounding step | 0x87ff78 | 10.0 | – |

Rust: `trading.rs` (`Shops::load`, `Shop`, `Commodity`, `CommodityKind`, `CommodityType`, `Version`, `Prerequisites`, `unit_cost`), `prices.rs` (`building_cost`, `level_scaled`, `unit_upgrade_cost`, `lord_cost`, `gather_party`, `pay_order`), `consts.rs` (`Settings::{defaults, shipped, load}`).

REA evidence: exe-decomp 0x4ce130.c (count 0x538110(+0x190, kingdom), `Scale(1/coef)` then AddAll, RoundTo(10.0)), 0x4cd430.c (recruit cost 0x449670 of entity +0x188, unit +0x1ac, Level +0x1c), 0x444000.c (+0x190, +0x168, +0x138), 0x444bf0.c, 0x5b4300.c, 0x582b90.c (Pay 0x4b13d0; account via machine vt+0x18(0) and AddAll only when type != 0; 0x589400), 0x58c620.c, 0x44d470.c, 0x587940.c. Defaults (static initialisers, `fld; fstp [setting]`): ev_2c19fca86bdc3c156faad215762cfa8d165120b327f3ca1ab8451551b9fe6d0a / ev_140d445022a949fdb0ecbdac2de7aa1e19f778f36b9d531eb12c59f1dc91ba02 (0xac04c4, fld1 at 0x85eed1), ev_d1791ff17a481b3fb8876e0cc0f96bb8a27aa14b9cee21c699de8ec64a80587d, ev_d8e6e4d47e8af5d6967780cc508965461904df3bbc98b670ed32426c1917c913, ev_bb581f2b5f72859d1618284dbfb2dc51f73500c59ba95d4f26aa05f00137adb5, ev_d4d7b0a3c09838543db5f1579f3fb046b9967a1d2d75fcc72a38058a2caad914, ev_ac4543302192bbc33d1e3bcb525fec444ace21c560a0c96e074797a8860c317b, ev_6327f7aba440bd1be199d531ec8fa6364978d5bb34fab023c5636376d7695ddc (0.5 from 0x880130 ev_4f1e00823c8ae7e926d67d8c676f153494d324a79724dce5627d3bdef423f484), ev_0eacfa26e42a4ac24005de3d4bc3bf6cb0ddbfce480c01e69a1b92b4eca5ab33 (150.0 at 0x897ba0 ev_2763e53c7fef0a86d60d2e1b89d1dc523589be2248cf10cc7de6f85fe2f8704b), ev_40c008ed38d58960643809dc233062bbfeb4dc9b65661c8e9a5e5595e4147189 (15.0 at 0x87ff74), ev_972f67ee7cc255071c7337be7851b7c910c25d5b251d1e1a0c0bbcb9a0cd7bc8 and ev_8d8ad5b95ea218691f69f255ef9102d4d2364a72eb4fe29dc9816da412eb38fc (2.0 at 0x87ff7c), ev_ccc2e43f2d6ac761d4baeb21e98277a0ce65ab97ea34cc1acc83213c5b761cbc (100.0 at 0x880a30 ev_f28407b2360c7848832b7a6df443923055a7d8f9e726c89a61cb31b8208fae49). 0x87ff78 = 10.0 (ev_1408c5619ddd72d10546e856c1846447bb504fa3e84becbd67c26f95645c3e5d) is a shared constant with 51 users (xrefs ev_b7a39a2c705dd1ba0c56d15758162ba929eb0150995740131f4405b294db8161), one of them in 0x4ce130 (ev_10d7aeda1f128def9e456a2e208df90a7d46b73517b7cf0c28cea0f29d427587). Commodity vtable 0x89dbfc ev_277a1c0e2ada11bcd94053dde048cf2db742f0d4244b5321d7f5292939c90521 (slot 2 0x58cf10, 5 0x58c610, 6 0x58c620, 9 0x58c4c0). Type table 0x89db70 holds `{name, id}` pairs, not in id order; the ids give the order above (ev_7b951b3a844939a2d1c6eb54fe629698185e751184ce9d4667bf3640612202c6, ev_5c85fa5ff868272208a4d69d1004e4f66ed077d93271c0969ff3d23a44c71b54). Version table 0x89c2f8 ev_fe731becc1d019f51061e3c1266bd135628942c38e8123793188903d6613835e, ev_92965ae23598101750edd426248fa2cddf12fc426fa63ccdc0f15a0907179556. Party gather payer ESI at 0x5b43b7 ev_9d76417f3ff46eafc5a0c162ac105d36bf2cbccd062021bd2cd1f11bca576b17. In 0x582b90 the price credited to the seller is a second GetCost call made with a different kingdom argument than the paid one (0x40fdf0(owner, 0) vs (owner, arg 5)); whether both give the same price is [unconfirmed].

### 7.3 Taxes and unit purses

Tags: **[O]** observed in the exe (address given), **[I]** inferred, **[U]** unknown.
Code: `economy/cards.rs` (cards, Unit purse), `machine.rs` (cash machines),
`duty.rs` (duty payment, tax collection, limits, taxer scoring, extortion).
Data shapes, counts and known values are checked by the install tests in each module.

#### 7.3.1 The money cycle

1. A unit gains gold through `Unit::AddMoney` 0x718280, which splits it between its two cards [O].
2. Heroes spend the personal card in buildings; the price goes to the **seller building's tax
   account** (add_all 0x4b1380 on machine slot 6 with type 0, in 0x582b90 and its template copies
   0x4fe980..0x4ff8e0) [O]. That is what fills building tax accounts.
3. A taxer collects whole tax accounts that hold at least `min_collect_money` onto its tax card
   (CollectDuty) [O].
4. When the taxer's tax card holds at least `min_duty_money` it pays the whole card into a
   castle or guard tower; their `CastleCashMachine` feeds the kingdom treasury keeper (PayDuty) [O].
5. Caravans pay their tax card at a market, else the castle, and are removed [O].
6. **Heroes never start PayDuty in this build** [O]: HeroBehaviour 0x4e6190 starts PayDutyTask with
   null static params (`push 0` at 0x4e61b1); the target search then has an empty building-class
   list, so no building qualifies. Their `SatietyBarrier` is still read (0x516620) but never leads
   anywhere.
7. **Every rest pays the tax card** [O]: GoSafetyBuildingMovement slot 5 0x514340 (normal mode;
   REA read_function_instructions ev_98f41645ce0d75bf8ffb15e57c3369926816d8502b7ec2009f6d519304718d4c)
   and UndergoTreatmentMovement slot 5 0x4299a0 (vtable 0x883cac, xrefs
   ev_b481eaaf05fdb84e2375fa6676d5258e1bbaa892fe01eef412e3dfffd942f35e) call 0x4f2530, then the
   PayDuty transfer 0x4291d0, then the rest purchase 0x5826b0. So a hero resting in its guild leaves
   its whole tax card in the guild's tax account: guild machines accept their hero class
   (`AcceptableCards {Tax "citizen_taxer" "hero_warrior"}`), and hero tax cards have
   `CanGetFromCard`. Taxers carry that account to the castle. A taxer resting in the castle or a
   guard tower pays whatever it carries, an empty card included. tr-32476 recorded 66 castle
   put_cards in 926 s: 21 of 0, 16 between 30 and 90, and 29 of 100 or more. Only PayDuty, at
   `min_duty_money` 100, explains the last group. The 16 small ones are [U]: neither the taxer
   (it collects whole accounts of 100 or more) nor caravans (the port saw none) account for them.
   The rest purchase 0x5826b0 applies below 95 % health. It buys the first rest the personal card
   (0x718080) affords from commodity list 8, and the order (0x582b90 with the buyer) credits the
   seller's tax account. Port (`ai::inside`, `ai::pay_tax_card`, `ai::buy_rest`): both run when the
   unit enters [I: the game runs them in slot 5]. The rest comes from the building's own enabled
   list [I], and healing comes from the stay.
   The port keeps the two cards as `Ent::tax_gold` and `Ent::gold` (STATE_VERSION 32):
   - GiveMoney (`World::give_money`) splits as 0x718280.
   - The death takes and the steal read both cards (`World::purse`).
   - CollectDuty fills the tax card.
   - Shops charge the personal card.
   - The entity card shows PersonalMoney / TaxMoney from the two.
   - The selection panel's gold box shows their sum: 0x5d3f30 adds card +0x44 and card +0x48
     at 0x5d414c..0x5d4186 and prints the sum at 0x5d4641 [O]. It is not the personal card alone.

#### 7.3.2 Unit extender (`Game::Unit`, 0x60 bytes, ctor 0x716590)

The ctor writes four vtables: 0x8bf228 at +0, 0x8bf1f8 at +8 (the `eExtender` base), 0x8bf1d0 at +0xc and 0x8bf1c8 at +0x10 [O]. MakeInstance 0x718ac0 is slot 3 of 0x8bf1d0; the reader 0x717b40 and the store 0x7178d0 are not vtable slots but are called from small wrappers (0x718b4c, 0x718b81/0x718b93).

| off | field | default | notes |
|---|---|---|---|
| +0x20 | in_building | 0 | keys `in_building`, `inbuilding` |
| +0x21 | can_interact | 1 | |
| +0x24 | sos (f32) | 0.75 (0x3f400000) | read only by Behaviour OnNotify 0x4b6980 |
| +0x28 | lord_id (string) | "" | non-empty: pays duty only at `hall_lords`, skips the class check |
| +0x44 | tax card* | null | `taxcashcard` |
| +0x48 | personal card* | null | `personalcashcard` |
| +0x4c | last_id | | save only |
| +0x50 / +0x58 | building / owner guild links | | save only |

- Reader 0x717b40 [O]: keys lowercased. Each card block builds a fresh card 0x4aa500(type, 0),
  loads it and copies it over the old one (0x716460 / 0x7164f0), so a second block replaces the
  card. Absent keys keep their value. Store 0x7178d0 writes everything except `sos` [O].
  MakeInstance 0x718ac0 copies +0x20/+0x21/+0x24 and both cards [O].
- A def can hold several `Unit` blocks (guard: an empty one, then one with a card); the port
  applies them in order to one unit [I: the engine merges component blocks the same way for
  other extenders].
- Card getters that assert "Cannot find ... cash card" (Unit.cpp): tax 0x717ec0 (line 0x342),
  0x717fa0 (0x34c); personal 0x718080 (0x356), 0x718160 (0x360) [O]. 0x718260 returns the personal
  card's money (used by shops 0x4fb8d0, 0x4fbf00) [O].

##### sos [O]
Behaviour OnNotify 0x4b6980, notify 0x48 (a building calls for help): preconditions Behaviour+0x2c
== 0, 0x461850(owner) true, attacker non-null. If the unit's owner guild is that building it
answers without a draw. Otherwise one synced LCG draw (counter+1, `state*0x7ff8a3ed+0x2aa01d31`),
`r = f32((state>>8) * 2^-24)`, answer (0x4b5b90(1,0,3,attacker)) iff `r < sos` (NaN: no).
Port: `Unit::sos_draw`. It is not a money field.

#### 7.3.3 CashCard (`Game::Utils::CashCard`, vtable 0x88c2d0, 0x3c bytes)

| off | field | data key | notes |
|---|---|---|---|
| +4 | type | | 0 tax, 1 personal (names at 0x9b4bfc, map 0x4aaaa0, exact) |
| +8 | can_get | `CanGetFromCard` | presence sets true; never cleared by Load |
| +9 | can_put | `CanPutToCard` | same |
| +0xc | satiety_barrier f32 | `SatietyBarrier` | |
| +0x10 | classes (tag vector) | `Classes` | list replaced; "" → empty tag |
| +0x20 | TreasureKeeper | `treasurekeeper` | money present, 0; values via 0x4b1f60 |

Ctors 0x4aa500(type, barrier) (flags 0) and 0x4aa5a0(type, barrier, can_get, can_put); Load
0x4aa750, Save 0x4aa330, dtor 0x4aabe0 [O]. Gold is f32 everywhere; every Add stores
`f32(old + delta)`; a negative result is stored and then reported (keeper Set/Add throw) [O,
treasure.rs].

`set/cash_cards.set` is a head-less list of class names; no exe or dll of the install refers to
"cash_cards" (ASCII or UTF-16) [O], so it is a data-side registry; the engine matches classes
only through machine lists. All card classes used by shipped defs are listed in it (install test).

#### 7.3.4 Unit money functions (the API other parts use)

| function | addr | behaviour |
|---|---|---|
| AddMoney(f32 a) | 0x718280 [O] | both cards: each `Add(money, f32(a*0.5))` (0.5 at 0x880130, one `fst`), tax first; one card: it gets `a`; none: false. Plays `loot_coin` at `head_fx_point`. |
| GiveAllTo(keeper) | 0x716400 [O] | `dst.Take(card, all, -1)` for tax then personal; false without cards; no static caller found |
| personal money | 0x718260 [O] | shops compare prices with it |
| upgrade | 0x564720 [O] | new unit: personal card money present and Set to `m2DefaultUpgradedUnitTreasures` (0xacb5c4, default 100, shipped .con 600); lord_id copied |

AddMoney callers [O]: 0x414dc0 (chest gold), 0x4d2fd0 (theft), 0x4e8d70 (caravan income by
distance), 0x597280 (amount / f32(count) to each unit of a list, skips amount <= 0),
0x59a670 (`AddMoney(f32(_ftol2(x)))`, exploration), 0x7185b0 (AddMoney(treasure.money), from
0x726250). Port: `Unit::add_money`, `Unit::give_all_to`, `Unit::personal_money`, card getters.

#### 7.3.5 Cash machines (Building +0x7c)

Base (vtable 0x8845b8): acceptable lists at +4 + type*0x10; loader 0x431b50
`{AcceptableCards {Tax ...} {Personal ...}}` (a type block clears then appends) [O].
Accept 0x431990: any card class in the machine's list for the card's type; no classes → false [O].

| | DefaultCashMachine (0x884538, 0x5c) | CastleCashMachine (0x884578, 0x28) |
|---|---|---|
| ctor | 0x431190: two accounts, money present 0 | 0x4317f0: account_id = 0xffffffff (0x9b4e70) |
| Load | 0x4313d0: `base`, `accounts {tax ..}{personal ..}` | 0x431810: `base`, `accountid` |
| slot 4 is_castle | 0x40a770 false | 0x6e49c0 true |
| slots 5/6 account(type) | 0x431240 / 0x431220 own account | 0x431620 / 0x431610 kingdom treasury keeper by id, any type |
| slot 7 SetOwner | | 0x431680 (from Building OnNotify 0x54b080) |
| slot 8 Put(card, a) | 0x4310d0: `account.Take(card, money, a)`, true | 0x431630: no keeper → false; else treasury.Take, true |
| slot 9 Get(card, a) | 0x431100: account money > 0 (`test ah,0x41`; 0/neg/NaN fail) → `card.Take(account, money, a)`, true | 0x431660 false |

Take semantics (0x4b1170): moves `min(have, a)`, or all when `a < 0`; nothing when the source
lacks the kind [O]. All duty moves use `a = -1.0` (everything).

- BuildingLogic PutCard 0x4319f0(card, a, skip_accept): card.can_get, then (unless skip) accept,
  then slot 8 [O]. GetToCard 0x431a30(card, a): card.can_put and accept, then slot 9 [O].
- SetCashMachine 0x432a10: when a machine exists the new one is cloned keeping the OLD acceptable
  lists; map/save blocks write an empty `base` (`{castlecashmachine {base} {accountid 1}}`,
  `{cashmachine {base} {accounts {tax "money" 0} {personal "money" N}}}`) [O]. Reader 0x548100
  (`cashmachine`, `castlecashmachine`), store 0x543280; asserting getter 0x543cd0 [O].
- Monster lairs and some monster/unique buildings ship a non-zero personal account and no
  accepted classes [O data]. The death prize reads it: the building part 0x5970f0 takes from
  account(0) and then account(1) of the dead building's machine (7.4.5) [O].

#### 7.3.6 PayDuty (unit pays its tax card)

- Start test 0x516620 [O]: threshold = card `SatietyBarrier`, or for class `taxer` (tag 0xacb754,
  test 0x572080) the kingdom's `min_duty_money` (+0x4055c; no kingdom → no task). Starts when
  `money >= threshold` (`fcomp; test ah,1`: below or NaN → no).
- PayDutyStaticParams (0x8907b4): +4 is_die, +8 building class tags [O]. Presets: taxer 0x4e3a50
  {false, castle, tower_guard}; caravan 0x4e8aa0(tag) {true, tag}, tried `market` then `castle`
  (0x4e8cf0; neither → notify 0x4d); heroes 0x4e6190 null [O].
- Target test PayDutyTestFunctor 0x516d30 via 0x516f00 over all buildings [O]: class in list
  (0x571fe0), relation(owner, building) == 3 (0x5575d0), not dead (0x43a5d0 +0x18), not 0x544290,
  not 0x544380 (health < 5% etc.), and: no lord → machine exists and accepts the tax card; lord →
  building is `hall_lords` (0x5724c0, tag 0xacb79c).
- Movement (0x883af0, ctor 0x428e80 is_die 0 / is_complit 1, Load 0x4290a0): on exit 0x429270 →
  0x4291d0: tax card + building machine (either missing → false) → PutCard(card, -1, skip_accept =
  lord_id non-empty). Not is_die: is_complit = !0x5826b0 (rest purchase with the personal card
  when health < 95%, trading part). is_die: unit removed [O]. Port: `duty::pay_duty`.

#### 7.3.7 CollectDuty (taxer collects building tax accounts)

- Functor 0x5106b0 [O]: min = 1.0, replaced by the taxer kingdom's `min_collect_money` (+0x40560);
  card = taxer tax card 0x717fa0.
- Test 0x5109b0 [O]: relation == 3, not `castle` (0x5721c0), not `tower_guard` (0x572280), not dead
  (0x47f8b0), not 0x544290 / 0x544380, not claimed by another taxer (claim tag `taxer`: 0x56b7a0 &&
  !0x56ba50(taxer)), machine exists, accepts the taxer card, account(Tax) exists and `min <= money`.
- Movement (0x883a00, Load 0x428780 `base`/`taxcollection`): slot 5 0x428690: +0x14 =
  GetToCard(taxer tax card 0x717ec0, machine 0x543cd0, -1). Slot 6 0x428850: false → warning
  "Put to taxer card failed." (CollectDutyMovement.cpp:0x47); true → `loot_coin` fx + 0x680820 [O].
  Port: `duty::collect_duty`, `duty::collect_duty_target_ok`.

#### 7.3.8 Kingdom limits and user actions

| field | off | default | save key |
|---|---|---|---|
| min_duty_money | Kingdom +0x4055c | 100.0 (0x42c80000, 3 ctor/reset sites near 0x6566f0) | `min_duty_money` (save 0x656f10, load 0x6568b0) |
| min_collect_money | Kingdom +0x40560 | 100.0 | `min_collect_money` |

`ChangeMinDutyMoneyUserAction` (0x8ae7ec, Apply 0x657370 → +0x4055c) and
`ChangeMinCollectMoneyUserAction` (0x8ae804, Apply 0x6573a0 → +0x40560) [O]: payload f32 then
KingdomDescriptor (Load 0x657310, Save 0x657340); names 0x656060 / 0x656070; senders 0x6561c0 /
0x656270. UI 0x5d9430: `COUNTER_taxer_cap` → duty money, `COUNTER_building_cap` → collect money,
value = atof of the counter text [O]; DDA editor sublevel "taxer properties" 0x655710 [O].
Counter step and limits [U]. No console variable affects taxes (shipped .con checked) [O].

#### 7.3.9 Taxer behaviour and target scoring

- TaxerBehaviour (0x8906d4) decision 0x4e3b70 [O]: owner guild missing or dead → notify 0x4f.
  After a WaitingTask: CollectDuty (0x4e3600), then GoSafetyBuilding (0x4e3650). Then PayDuty
  (0x4e3a50) → CollectDuty → WaitingTask 2.0 (0x4e3560) → GoSafetyBuilding → RandomWalk
  (0x4e3250, 25.0/20.0). Port: `duty::taxer_plan` (first task that starts wins).
- TaxerTargetManager (0x88dfc4, ctor 0x4c03f0, Load 0x4c0560 `allurefactors {dist}{taxes}`, both
  1.0; no shipped def sets them) [O]. Score 0x4c06c0 for PayDuty/CollectDuty targets:
  `money*taxes + f32(-(dist*dist_factor))`, dist = sqrt(dx²+dy²) of entity +0x54/+0x58 (0x4c4590);
  money 0x4c4a80 = 10000.0 if this taxer holds the claim (0x56ba50), else the machine's account(Tax)
  money (castle → treasury), else 0. GoSafety targets score `-(dist*dist_factor)`. Unknown task id:
  error "Udefined task id" [O].

#### 7.3.10 Extortion spell (`CollectMoneyOffPercent {percent}`)

- Loader 0x480b00 [O]: missing `percent` → 0; below 0 → 0; above 100 → 100; NaN kept; at spell +0xd8.
- Cast 0x47f400: only when `1.1920929e-07 < percent` (0x47f4a0) calls 0x47f2f0 with
  `f32(percent * f32 0.01)` (0x881a90) [O].
- 0x47f2f0 / 0x47f0b0 [O]: a temporary tax card 0x4aa5a0(0, 0.0, 1, 1) with classes
  citizen_taxer (0xa135c4), mks_taxer (0xa135c8). Over the entity list: the caster kingdom's castle
  is remembered; other alive, usable buildings with a non-castle machine add their account(Tax)
  money to info[0] (f32 adds) and, unless the preview flag (+8) is set, GetToCard(temp, -1).
  info[1] = f32((1-p)*info[0]). Without preview and with a castle: temp money Set to
  `f32(m - p*m)` and PutCard(temp, -1, false) into the castle → treasury. Without a castle the
  collected money is lost. Port: `duty::extortion*` [I: the list order and the caller-side filters
  are modelled as an input list].

#### 7.3.11 Constants

| constant | value | address |
|---|---|---|
| Unit sos default | 0.75 | ctor 0x716590 |
| AddMoney split | 0.5 | 0x880130 |
| duty "all" amount | -1.0 | 0x882164 |
| min_duty_money / min_collect_money | 100.0 / 100.0 | Kingdom ctors near 0x6566f0 |
| collect min without kingdom | 1.0 | 0x5106b0 |
| claimed target money | 10000.0 | 0x4c4a80 |
| allure factors | 1.0, 1.0 | 0x4c03f0 |
| taxer wait | 2.0 | 0x4e3560 |
| castle account id | -1 | 0x9b4e70 |
| extortion epsilon / percent scale | 1.1920929e-07 / 0.01 | 0x882c74 / 0x881a90 |
| m2DefaultUpgradedUnitTreasures | default 100, shipped .con 600 | 0xacb5c4 |

#### 7.3.12 Unknowns

- Answered: a building's personal account is read by the death prize 0x5970f0 (7.3.5).
- [U] UI counter step/limits for the two caps.
- [U] Whether any hero path other than PayDuty moves the tax half (death/grave code is the rewards part).
- [I] Merging several `Unit` / `Building` blocks of one def in order.

REA evidence (7.3): exe-decomp 0x718280.c (cards +0x44 then +0x48, `a*0.5` to both, keeper +0x20 vt+0x10), 0x716400.c, 0x716590.c (sos 0x3f400000 at +0x24, +0x20/+0x21, cards null) with asm ev_0284f682106005564e1b4a9d30bd65d733abff1a2dc1c2af9b22371a16a011cc (vtables), 0x564720.c, 0x431190.c, 0x431220.c / 0x431240.c (+0x24 + type*0x1c), 0x431610.c / 0x431620.c / 0x431630.c (0x4b17a0), 0x4310d0.c, 0x431100.c, 0x431990.c (+4 + type*0x10, card classes +0x14..+0x18), 0x4319f0.c (can_get +8, vt+0x20), 0x431a30.c (can_put +9, vt+0x24), 0x516620.c (barrier card +0xc, taxer 0x572080 → kingdom +0x4055c, empty list when the static-params cast fails), 0x5106b0.c (1.0, 0x717fa0, +0x40560), 0x4291d0.c, 0x428690.c, 0x428850.c, 0x4c06c0.c (TM +8 dist, +0xc taxes), 0x4c4a80.c (10000.0, machine vt+0x14(0)), 0x47f400.c, 0x47f2f0.c, 0x47f0b0.c (0xa135c4/0xa135c8), 0x480b00.c (`percent` clamp, +0xd8), 0x5970f0.c. Vtables read_bytes: cash machines ev_84bf319f2f1de3097f2635362539ccaa949f62617a2750028e0b4c367ce7f2e4, CashCard 0x88c2d0 ev_15c11ec7212cfbbfa5f0e07ed7cf2a923331b3ee479f7a966f8a237834a54903 (dtor, Load, Save), Unit ev_ee3dfbebc406f7f7c6706a9acd1b817cdedb43519ca980d5773e049327be0d71 / ev_ccaf41a3768f2a3d5e69f6a006cb55c1daebddc682023d65dcfc3ea1e36f6903, TaxerBehaviour 0x8906d4 ev_37745123b1abc0d93e751f3a4a1c7a77b925586852fe534295ad4610047bf75b (0x4e3b70 = slot 16), TaxerTargetManager ev_2b1f963c522807153e38d301ec19cf942bd39e950279357600d9f92153c9425c (Load slot 1, score slot 3), movements 0x883a00 / 0x883af0 ev_2b4242a6978db91dec75bfde7c2174990e3165971e6f17a92b465157f5244765, PayDutyStaticParams ev_9b7f1e8f43fd485f52e6e0bb5c19a5be7ef1f96b07adaffdaad18e2275e4a9ca, user actions ev_b8e525f678645b11e95180a9749710adcb1681b5560453510caa2d966932ba00; card type names 0x9b4bfc ev_31b0b35c70b2ee1ce74ca40ebadf2bb1bb592e2db4ca0425780dc165f122101d / ev_0711b3802a133ed3ff84d8b8aa4e9aed3d3ad77c1a1b77c4f865160d656d7778; constants 0x880130 ev_4f1e00823c8ae7e926d67d8c676f153494d324a79724dce5627d3bdef423f484, 0x882164 ev_54c61c43f723456e4931631cc6fd8e74c543f635ea329f00430eb989c0218578, 0x881a90 ev_0caa70cd220db4a6a859e30eaaa80dd6d52f31679e993b598ca93741866521f2, 0x882c74 ev_4576cf93e7009df70b42b110ed2379c2267a4f2d595b94a22a0d11bbc72a9266; `push 0` at 0x4e61b1 ev_c3e15c11fcf57be66098422b8292130ac92373ee8a49287e1d228383262c711a. The NaN outcomes stated for the start test and Get rest on the x87 flag tests and are not shown by the pseudocode [unconfirmed].

### 7.4 Treasury, income, death and rewards

Code: `economy/kingdom.rs` (treasury), `income.rs` (day, building income,
caravans), `rewards.rs` (death, prize, chests, upgrade gold, resurrection).

Marks: [O] read in the disassembly at the given address, [I] inferred,
[U] unknown. Numbers: x87 at 53 bits, so values stay f64 until a `fstp dword`
store (`st()`); float to int truncates (`fistp` with chop, `_ftol2`).

#### 7.4.1 Kingdom treasury

`Game::Kingdom` (object 0x4056c; TreasureKeeper vtable 0x8ae834 at +0).

| offset | field | notes |
|---|---|---|
| +0 | TreasureKeeper | money/wood f32 + present flags (treasure.rs) |
| +0xf4 | color u32 | default 0xffffffff; .mi int `-9655297` = 0xff6cabff |
| +0xfc | descriptor tag | compared by reservations (0x477d80) |
| +0x4054c | reservable money f32 | [O] see below; not saved, not set by ctor |
| +0x40550..+0x40568 | 0 / 0 / 4 / 100 / 100 / 0 / 0 | +0x4055c min_duty_money, +0x40560 min_collect_money (default 100); +0x40554/+0x40558 count/limit [U] |
| | income bonus % + deadline | 0x656860 set, 0x656820 get |

- [O] **Set 0x656320**(kind, v): `delta = v - old` (unrounded); `+0x4054c =
  f32(delta + acc)` *before* the base Set 0x4b1130; then event 0x6ad07f
  `{kingdom, kind, read-back value, f32(delta)}`.
- [O] **Add 0x6563a0**(kind, d): `acc = f32(d + acc)`; base Add 0x4b1150;
  event `{kingdom, kind, new, d}`. Both update `acc` for **any** kind.
- [O] A negative result still stores (and `acc` keeps the change) but the
  base throws `ENegativeValue`, so no event is sent.
- [O] `+0x4054c` readers: only reservations. GetReservable 0x6560a0 (money
  only), AddReservable 0x656080 (kind ignored). CanReserve 0x477bb0:
  `!(avail < amount)`. Reserve 0x477be0: if `!(amount > avail)` reserve and
  `AddReservable(-amount)`, else reserved = 0. Release 0x477d80: same kingdom
  tag only, skipped when `|r| < 1e-5`, gives back r, r = 0.
- [O] Income bonus: SetIncomeBonus 0x656860(pct, secs): `deadline = now -
  trunc(secs * -1000)`; GetIncomeBonus 0x656820 returns 0 (and clears) once
  `now >= deadline` (unsigned). Set by the cheat atom 0x7250b0 and spell 0x47f400.
- [O] Starting treasury: the mission's `{"kingdoms" {kingdom ...}}` block,
  reader 0x6554f0 → Kingdom ctor 0x656de0 → Load 0x6568b0. Tokens `name`,
  `kingdomdescriptor {kingdomdescriptor "player"} {humanplayer 1}` (the name),
  `kingdomtreasure "money" 2000 "wood" 0 "id" 1` (plain set; "id" is the
  keeper's save id used by `castlecashmachine {accountid 1}`), `color`,
  `defflagcosts` (4 floats), `exist_statue`, `min_duty_money`,
  `min_collect_money`, `moneypercenttime`/`moneypercent` (saves). Multiplayer:
  start gold 0x9b40e4 applied through Set (so an event, delta = gold - file
  value). Block end picks the current player (MP client kingdom or 0x452940;
  error "Can't set current player for game mode...").
- Shipped: 58 missions, 202 kingdoms, e.g. tutorial player 2000, 12_tradepost
  player_kingdom 3000 / enemy 0 / neutral 600 (install test).
- [O] Console: `m2SetKingdomTreasure` (atom vt 0x8996f0, 0x55cc20 →
  0x5587c0 → `SetKingdomTreasureUserAction` ctor 0x55a8e0 →
  Game::ApplyUserAction; execute 0x55bb00: kingdom by name 0x654bb0 else
  "Kingdom not found"; kind via 0x4b1e20, 2 = "Unknown treasure"; set present,
  then the Kingdom's virtual Set). `m2SetKingdomGold` (vt 0x899728 slot 6 0x55cd20 → 0x558840)
  = same with "money". `m2GetKingdomTreasure` (vt 0x899798, 0x55cde0/0x558cb0).
- [O] Errors: `EDublicateKingdom`, `EIndexOutOfRange`, `EKingdomNotFound`
  (0x556b20, thrown by the relation lookup 0x557310). Relations: triangular
  `{relations {diplomacyrelation N}...}` (0x556550); same kingdom = 3; campaign
  player vs enemy 1 (war), neutral 0. Relation test 0x5575d0 needs both
  entities' EntityNationality with a fatherland (+0x2c).

#### 7.4.2 Day and building income

- [O] **DaysCounter** (+0x10 day, +0x14 deadline). Start 0x677940:
  `deadline = now - trunc(f32 m2LongDay * -1000)`. Quant 0x677a90 (game mode
  only, scene+0x504): arm if deadline is 0; when `now >= deadline` clear it,
  `day += 1`, event **0x6ad085 {day}**; re-armed by the next quant. Load
  0x677990: `days_count`, `timer` (missions `{timer -1}`; [I] negative = not
  armed). m2LongDay: default 20.0 (0xad08f8), shipped **45**.
- [O] **TreasuresGenerator** (object 0x28, vt 0x8bfce0): f32 per day at
  +0x20 money / +0x24 wood. .def reader 0x7249d0: `{PerDay "money" 50}` read
  as int → float. DDA 0x724e20 "Per day": negative refused. Store 0x7248a0
  writes non-negative kinds (`{perday "money" 20 "wood" 0}` in maps).
- [O] Day handler 0x724dd0 (event 0x6ad085) → Pay 0x724c00:
  1. skip if owner entity+0xb4 & 0x100 [U meaning];
  2. Death extender alive (+0x18) else nothing (read without null check);
  3. Building extender, else warning "TreasuresGenerator: can't find building";
  4. nothing while under construction (0x544290: +0x74 flag and 0x413300 ext
     +0x208 null);
  5. cash machine Building+0x7c, keeper = its slot 6 (+0x18)(0);
  6. money = `f32(v + (b*v) * f32(0.01))`, b = owner kingdom income bonus %
     (0x724bd0 → 0x724ab0) or 0; wood unscaled; **Add both kinds**, even 0.
- [O] Castle: CastleCashMachine (vt 0x884578) slot 6 = 0x431610 returns the
  keeper named by `accountid` = the kingdom treasury → castle income lands in
  the treasury directly (Kingdom::Add, event). Other buildings:
  DefaultCashMachine (vt 0x884538) 0x431220, own keepers at +0x24 + i*0x1c,
  emptied by tax collectors (taxes part).
- Shipped per day (16 .def): castle 50, mks_castle 50, market 250,
  mks_market 250, magic_bazaar 200, mks_magic_bazaar 200, gnomes_house1/2 50,
  mks_gnomes_house1/2 50, mill 50, mks_mill 50, peasant_house1 50,
  peasant_house2 30, statue_1 0, mks_statue 0. Map instances may override
  (tutorial castle 20).
- The world (`World::new_day`) pays per_day money with the owner kingdom's bonus (`income_with_bonus`, rounded once) and skips buildings under construction; `World::set_income_bonus` sets +0x40564 / +0x40568 for the bonus spell or the `moneypercent` atom (0x7250b0, which looks up the kingdom by name and calls 0x656860) [O static; R: `oracle_shop` replays one SetIncomeBonus from the console atom `m2CheatMoneyGenaratorMulti "player" 50 100000` (vt slot ev_576b19126baaadc0eb983549f05c36026b02ae3a1e998edb6e253a4033ca20d6; deadline `now + 100,000,000`) and 796 daily incomes 0x724c00 that ran with the bonus (70 without), the GetIncomeBonus fields before and after and the keeper Adds bit for bit: `income_with_bonus` then one f32 store].
- [O] No other per-day money: temples and markets earn only through this
  generator and their cash machines. KingdomStatistic 0x676090 counts days and
  positive money deltas (statistics only [I]).

#### 7.4.3 Caravans and observers

- [O] `set/caravans.set` (0x4e8bb0, singleton 0xac4f10): one block of int
  pairs `distance money` (DistInfo +8/+4). Shipped 20 rows 25→200 ... 500→2100.
- [O] CaravanBehaviour (vt 0x890fac) slot 21 = **0x4e8d70**, run on notify
  0x4b, which EntitySpawner (0x68ca70 → 0x68e340) sends right after spawning
  and setting nationality: once per caravan. Game mode only. Target: first
  building in the scene list (0xacad98 +0x38) of the same kingdom (relation 3)
  with class "market", else the first "castle" — list order, not nearest.
  `d = f32(sqrt(dx² + dy²))` (x +0x54, y +0x58; z ignored). Money =
  first row with `d < (float)distance` → `(float)money`, else 0 (no
  interpolation; d ≥ 500 or no target → 0). Paid by `Unit::GiveMoney`
  0x718280 to the caravan (only a tax card, base 100 from unit data → all
  of it), then message 17 to the caravan via 0x679e30 [U].
- Spawn cadence (tradepost .inc, keep_population): `count 1 1`,
  `secCrowdPeriod 135 135`, `crowdMembership "mks_caravan"`: one caravan / 135 s,
  at the door (EntitySpawner 0x68ca70: door point 0x5441b0, the post's nationality).
- Port (`world::caravan`): the post's crowd timer starts at completion [I]; the
  income goes to the new caravan's gold; CaravanBehaviour PayDuty {is_die, market |
  castle} starts at once (the tax card's SatietyBarrier is 0, 0x516620), walks to the
  nearest such building [I: 0x516f00 order], pays (castle and tower into the treasury,
  a market into its tax account) and the caravan is removed. Checked by
  `install_caravan_pays_its_distance_money` (no recording of caravans yet).
- [O] TradepostsObserver (vt 0x8b07a4; handler 0x670430 is slot 0 of its second vtable 0x8b0798): on 0x32e7 (entity deleted)
  for a "tradepost" building spawns "place_tradepost" there with SmartSpawn
  timing 0x567080: +0x18 SpawnTime, +0x1c SpawnDelay, +0x28 = `now -
  trunc(delay * -1000)`. Defaults 5 / 10 (0xad060c / 0xad063c).
  TemplesObserver 0x670830 does the same for temples (5 / 10 at 0xad06a4 /
  0xad06d4; m2TempleZoneMinimalDistanceToCastle 60 at 0xa0eb7c). No gold.

#### 7.4.4 Giving gold to a unit

**Checked at run time** (8.0): 421 GiveMoney calls (both purses before and after, and the result) match `give_money`.

[O] **Unit::GiveMoney 0x718280**(this = Unit, f32 amount): tax card +0x44,
personal card +0x48 (keeper at card+0x20; slot 3 Set, slot 4 Add). None →
false. Both → `Add(money, f32(amount*0.5))` to tax then personal. One → all
to it. FX "loot_coin" at "head_fx_point"; true. 0x7185b0 gives a keeper's money.

#### 7.4.5 Death
- **Checked at run time** (8.0): 85 unit takes match `take_unit_treasures`, and 94 prize splits give `f32(total/n)` to each recipient (408 shares). A death with no Unit gives a unit part of 0 without calling the take.

- [O] Death OnNotify 0x43a420 (UnitDeath 0x553950, BuildingDeath 0x554f40)
  on notify 0x50 (hit with HP ≤ 0, ApplyHit 0x4d2d80) or 0x4d → 0x43a370:
  alive = 0, inventory drop 0x439d30 (4 synced draws per item: angle
  `((u>>8)%360)·0.017453292`, z `(u>>8)%40+50`, y `(u>>8)%20-10`, x
  `(u>>8)%20-10`; items part), then **prize 0x43a220**.
- [O] Kept percent 0x4e30b0: 0 for BuildingDeath, 0 for a UnitDeath without
  `grave_name` (+0x50), else m2Economics_PercentTreasuresForDie (default 20 at
  0xac4d54, shipped 20).
- [O] Prize 0x43a220: nothing for a "tower_guard" building; nothing when the
  dead has an attack flag with entries (the flag pays, 0x5984e0). Recipients
  0x5975e0: sphere radius m2Radius_PresentPrize (default 10 at 0xac4d24,
  shipped **17**) around the dead; class "hero", has Unit, not inside a
  building, relation(dead, hero) == 1 (war), alive. None → nothing taken.
  Else unit part 0x597000 then building part 0x5970f0, each purse losing
  `x = (100 - pct) * v * f32(0.01)` (`Add(money, f32(-x))`, running total
  rounded after each purse); `total = f32(building + unit)`; split 0x597280:
  return if `total <= 0`; `share = f32(total / n)`; GiveMoney(share) to each
  in query order (so each hero's two cards get share/2).
- [O] Attack flag 0x5984e0: `sum = Σ trunc(entry f32 +0x24)` (stride 0x38);
  total = sum for a guard tower, else `f32(building + f32(unit + sum))`.
- [I] With shipped values a dead monster leaves 20% on its cards and gives
  80%; a castle's death gives its whole kingdom treasury (pct 0).
- Port: `World::death_prize` (called from `kill` unless an attack flag paid),
  the unit's two cards (`World::purse`: `Ent::tax_gold` then `Ent::gold`), the def's `grave_name` flag; it had
  given the killing hero the whole purse and left nothing on hero-killed
  corpses, so rogues never found a Theft target [R quest-tp-27504: 54 game
  Theft picks, all on corpses; 0 in the port before].
- [O] SpawnCrowdUserAction apply 0x5622c0 (console `m2SpawnCrowd`): kingdom
  by name (else "Kingdom ... not exist."), count > 0, per unit the stored
  position with, for a count above 1, two synced draws `x += (r>>8)%2500 *
  0.01 - 12.5`, then y alike; LandAltitude; spawn (manager 0); kingdom set
  through 0x65c980. It makes no items: console-spawned hunters on single_01
  carry only their bow and armour [R av2-42708]; the hunter with 2 potions
  of round 11 was another kingdom's unit.

#### 7.4.6 Chests, upgrades, prime cost

- [O] Chest "treasures" (TreasureKeeperExtender vt 0x8bfe18, reader
  0x7253a0: `treasurekeeper`, `allowed`). chest.def: money 50, allowed money.
  LootPickup (vt 0x8bff24, reader 0x7263a0; Open 0x725f70). PickUp 0x726250:
  no strategy → GiveMoney(chest money), chest keeper not drained.
  RandomizerLootPickUp 0x414dc0: draw `r = (u>>8)%100`; armour < A, weapon
  < A+W, elixir < A+W+E, potion < A+W+E+P, else artefact (shipped 10/10/30/43;
  Artefact value unused). Item functions draw next. No item → gold `1 +
  (u>>8) % m2ChestRandomGold` (no draw when 0 → 1; default 0 at 0xa0ee28,
  shipped 100), via GiveMoney.
- [O] Upgrade 0x564720: new unit's personal card: money present, **Set**
  (not Add) to m2DefaultUpgradedUnitTreasures (default 100 at 0xacb5c4,
  shipped 600).
- [O] EntityPrimeCost (vt 0x89b640, +0x18 f32; `{Cost 35.0}` 0x56f0d0; DDA
  "prime cost" 0x56f150; negative refused): AI scoring only (0x4c4620 ←
  0x4c1bc0, 0x4c3f40). 224 .def blocks (chest 300, tradepost 35).

#### 7.4.7 Resurrection

- [O] GraveManager (vt 0x89f57c, handler 0x5a61e0 on 0x6ad130, slot 0 of its second vtable 0x89f56c): phase 7
  non-hero → deleted; hero → kingdom list (max 32, else deleted) and base
  price cached on first death (0x5a5950); phase 3 → removed from the list
  (0x5a4fd0), price kept.
- [O] **Cost 0x5a5380**(out, hero): not a hero → copy of Treasure::max().
  Base = cached (map +0x4b4) or, first time, 0x449670: the trading
  `CommodityUnit` whose +0x190 eId is the hero's RawId, its slot 6 price for
  the hero's kingdom, else zero; cached, then:
  `tmp = base.scaled(k1)`; `factor = f32((L - 1) * k2 + 1)` (L = Level +0x1c
  or 1); `cost = tmp.scaled(factor)`, each kind `f32(v * k)`.
  k1 = m2ResurrectCostCoefficient_1 (default 0.5 at 0xacc69c, shipped 1),
  k2 = _2 (0.5 at 0xacc6cc, shipped 0.5) → shipped `price * (1 + (L-1)/2)`.
- [O] Resurrect 0x5a5e40(hero, payer): can't pay → false; hero not in the
  kingdom's list → false; resurrect (0x553920), pay with no receiver
  (0x4b13d0), health = `f32(max * 0.8)` (0x56d260); true (also true, doing
  nothing, without a record or UnitDeath).
- GraveExtender (graveyard defs, DDA 0x5a7bb0) is an editor tool that adds a
  dead unit to a kingdom; no gold.

#### 7.4.8 Open questions

[U] entity+0xb4 bit 0x100; eQuantTimer save format; message 17 to the
caravan; Kingdom +0x40554/+0x40558; whether the 20% left on a dead hero
is kept through resurrection (cards are not touched by 0x5a5e40); the
exact shape of `_IntersectMain` (sphere vs entity bounds); 0x598480.

REA evidence (7.4): exe-decomp 0x656320.c, 0x6563a0.c (event 0x6ad07f), 0x6560a0.c, 0x656080.c, 0x477bb0.c, 0x477be0.c, 0x477d80.c (tag +0xfc, 1e-05), 0x656860.c / 0x656820.c (+0x40564 deadline, +0x40568 percent; asm ev_36db8aaeb716196a81f94a22ea90f14c88b118fd5199c97c803736514614e51b: unsigned `jc`, clock pointer 0x87d090), 0x677940.c, 0x677a90.c (scene +0x504, +0x10 day, +0x14 deadline, event 0x6ad085), 0x677990.c, 0x724dd0.c (entity +0xb4 bit 0x100), 0x724c00.c, 0x724bd0.c, 0x724ab0.c (`v + b*v*0.01`), 0x4e8d70.c, 0x4e30b0.c, 0x597000.c, 0x5970f0.c, 0x597280.c, 0x5984e0.c (stride 0x38, _ftol2, tower_guard 0x572280), 0x414dc0.c (`%100`, `% m2ChestRandomGold` 0xa0ee28), 0x564720.c, 0x5a5380.c (map end +0x4b8, Level +0x1c or 1), 0x5a5e40.c, 0x55cc20.c, 0x55cd20.c, 0x55cde0.c. Defaults: m2LongDay ev_f64ae3bd1a2ecc97bd6a3f8778f781884b10ad12ec9ae452df0c24fc222f2757 (20.0 at 0x88d8a8 ev_ef0d26b4cec27cbef3d39b7f3d13972105a61dd61aa75625075d32e313bd0acc), PercentTreasuresForDie ev_fe7f21cf19f6f1af3b17bb5f63771eeea26e6c84fb2698144adfc3e0432eac91, Radius_PresentPrize ev_c9c69c3310a68d386074f3afc0e3ea7befbe588831fc363ed116c3b9e1e110e2, ChestRandomGold (int 0) ev_838eb09cacb87837608705bd549fc6a434e66a5cdab13331c94459097bad4388, observer timings ev_6e97dc7f064c60ea709c5f08069fe7eaaa25f7b6dfdc3f3265bd6c9a67e81410, ev_2024401865733e585c2f22d12f79c826aea86d4685cf5d1e4df0f7dcc49b0b56, ev_3a111405e422eaaf592710f051d944fe92cf7a8fb90fdad5ebf551c26997122d, ev_09f077adedb1f5109f9aeeb76cec708dcc33b0e0679211414bb7e44b2f3ba5d1, TempleZone 60 ev_ef912e693e7e8d0d25fb953dc1fec6a82b3f2ff573fb396298abcd61c30794a2 / ev_3e0841fd55463e3fffc6847bb5108ea66d2a37dc22cbf2d543d8ab38e132b101. Vtables: CaravanBehaviour slot 21 = 0x4e8d70 ev_1a17ef6b8fef2599bf9bf0303d863e0db40e865b00a24628ef7338a2146be9e5; TreasuresGenerator ev_c1c0e8f95d7b01385e75ffb3ccdbda2326de38a7b0ce9795e0c743726f743c26 (DDA 0x724e20 slot 2; reader 0x7249d0 called from 0x725090); TreasureKeeperExtender ev_62292d330944254d412360efb23a4608d02f9f5d9d0cb556f03df0de3b075267 (reader 0x7253a0 called from 0x725790); LootPickup ev_4ca8454f8765c83ac68d3c8f60cffe1981933d142c08d069fa0fe56e1d70e531; EntityPrimeCost ev_72f69484e9772777b4c19485abadfa28ef4aa183bba2928fd5f81c40a1151997 (DDA 0x56f150 slot 2; reader 0x56f0d0 called from 0x56f320); GraveManager ev_11d0810027e4d2262abcb8cc7f64403651faf623bcd54d1a49338bd04b66e7db, handler xrefs ev_d9a08c9b94a284b901889bb14c59dea22c1279d741d982f2b873940071ffc8c5; TradepostsObserver ev_516ed3227902b003360856b1abe4415989528982e3b160e0b09185c7bd1422af, handler xrefs ev_8db2b45558200885a31564bedf969a915854e4913b3b47cc26be3e418d0cbf31; console atoms ev_cf792c57a36aa6785529b9aa3b6593a4bd54632d792afc9be26e03325ed78ef8.

### 7.5 Items, inventories and their bonuses

Code: `m2_game::items` (data and rules), `crates/m2/src/world/items.rs` (purchases, potions,
research gate, upgrade bonuses), `Fighter::{items, item_cache, active}` in `fight.rs`.
Labels: **[O]** observed in a live REA call (evidence id given), **[R]** checked against a
recording of the real game, **[I]** inferred, **[U]** not traced. Addresses are Majesty2.exe
VAs; every evidence id below is a live `procedure_pseudo_code` / `xrefs` / `list_documents`
call on Majesty2.exe (sha256 76655838…).

#### 7.5.1 The cache block
- `Game::M2Inventory` (ctor 0x6489d0) registers ten event handlers on its owner; all go to
  0x647e60, which writes the RPG *cache* block: str 0x6ad09a, agi 0x6ad09e, int 0x6ad0a2,
  sta 0x6ad0a6, maxHealth 0x6ad0aa, maxMana 0x6ad0ae and `dps[ch]` 0x6ad0b7, `defence[ch]`
  0x6ad0bc (data `{f32 v, i32 channel}`) are added, `cache = f32(cache + v)`; movement
  0x6ad0b2 and frequencyFactor 0x6ad0c0 are multiplied, `cache = f32(cache * v)`. [O ctor
  ev_1c3975b0e848e743c18fce7b5c71f5c6a3a56b7fc5395fe060388ec0e843be8f, handler
  ev_00419e78385a0d5c4f079a3d7a90398741c9ceba0762d0d9b116c7a0a08ce11a]
- AddItem 0x6483c0 (at most 80 items of a kind) calls the item's vt+0x4c; when that is false,
  0x646710 sends each **non-zero** field of the item's EffectorParams (InventoryItem +0x14,
  ctor 0x646350) as the event above, in block order, then vt+0x44. RemoveItem 0x648640 is
  the mirror: 0x646bb0 sends `-v` for the additive fields and `f32(1 / v)` for movement and
  frequencyFactor. [O 0x646710 ev_77c714116c807bad0940e698b0717be087a164a11d44a4e290e8a1d5d6abb750,
  0x646bb0 ev_05330186d3d3b239cf4beca12797460227a5fa07ae2db760d9556a6bb7a7754c] (`items::apply`)
- The world keeps `item_cache` (the items' sum from a neutral block, movement and ff 1) and
  folds the perks' Skill/Resistance blocks on top of it each quant (`Fighter::refresh_cache`).
  Both reach the same cache in the game, in time order; for the shipped data (integer item
  values) the sum is the same. [I]
- No item in the install has a non-zero maxHealth, maxMana, movement, stat or
  frequencyFactor field (checked over all six `unit_decour.xml` copies), so items never
  change the maximum health; only dps and defence move. [O data]

#### 7.5.2 Item data
- `gamedata/units/unit_decour.xml` (binary TXML, six mounted copies): `Weapons/WeaponGroup
  {name}/Weapon {name, cost, timeDiff, missile, gunsCount, Params}` and `Units/Unit {class,
  UseableWeapons {weapongroup}, Armour/Set {grade, cost, item, Params}, Upgrades/Item}`.
  `Params` is an rpg_params block (loader 0x451700, keys `dps_hth`, `defence_range`...). The
  per-class loader 0x712b20 looks the class up or inserts it (0x716220), then reads
  UseableWeapons 0x712310, Armour 0x712530 -> Set 0x712250 (map keyed by grade) and Upgrades
  0x712610 [O 0x712b20 ev_22f739dfccf457e78125ae4651500589079cd402045015b9b9ca9697b8ed1ffe, 0x712250
  ev_65103a950a0341d056a27ce6c4aa6e3cafc108b588fd130d23552379d12a8803]. The copies are merged in mount order, a later class record extending and a
  later grade replacing the earlier one [O loader shape; R]: copy 0 gives hero_warrior grade
  0 `defence_hth 0`, copy 1 gives 20, and the recorded damage on a warrior needs 20.
  Weapons are keyed by name the same way [I].
- Weapon ctor 0x58e4b0 sets timeDiff (+0x17c) to 1 [decompile-all text only; the live call
  could not be made while another session held the shared REA target]; all 309 shipped
  weapons have `timeDiff 1` [O data]. ComputeHit's divisor is `ff * timeDiff`; the port passes
  the worn weapon's timeDiff. [R: all recorded divisors are 1]
- Def inventories: `{"m2inventory" {allItems {"Weapon" {weapon_name n}} {"Armour" {type class
  grade}}}}` (238 includes: 142 Weapon, 49 Armour, nothing else). The **guard bonuses** are
  these items: `guard` wears `sitizen_guard_halberd_01` (dps_hth 1), `tower_guard`
  `tower_bow` (dps_range 8). [O data; R]
- Bottles: `set/inventory/bottles.set` (`bottle_type` HealthPotion/ManaPotion, `editorname`,
  item `cost`, `effect`; HealthPotion reader 0x6504b0, effect at +0x110). Elixirs, artefacts
  and enchants (`unit_elixirs.xml`, `unit_artefacts.xml`, `unit_enchants.xml`) name perks;
  the port does not carry them. [O data]

#### 7.5.3 Buying (hero purchases)
- **Choice** 0x4fbf00(hero, shop) [O ev_b5873e90961d3e1389720479268512501ac48e52205e5535e9ae434e7867cafd]:
  nothing with an empty purse (0x718260 <= 0); else the Purchaser's needs (§5.5) in order,
  skipping type 0 (money); per type the shop's commodity list of its category (0x58bfe0
  [O ev_0a57b388eddc6022de5d68cd49a0be5863a32d03194c1e9bd4a76a0975337092], refilled by 0x58a000 with the offers whose vt+0x30 availability passes
  [O ev_de7abb2a4c3eba13565f9f7451ec1b749fdc42554e3734eabea091941fe63d19]):
  - armour (category 10): offers whose armour class equals the hero's entity name, priced by
    GetCost 0x4484d0 (the decour grade cost via 0x64a4c0
    [O ev_473f12e32225e13a12d9fadb9276ab3b99c127a5fabe2faff313aeba86519365]), dearer than
    the worn armour's value (0x4fb2b0) and within the purse;
  - weapon (7): offers the hero's class can wield (0x7129d0: the weapon is in one of the
    class's usable groups [O ev_6a2232e8649cc91fe1a628cd1ca943e7e0df2a1657547476abbe17835c4d1a59]),
    priced by GetCost 0x43fca0 (decour `cost`
    [O ev_e8a0d3a872454e9a377e32dc9aa0b17c51584d6a83354402219fa857b755f3e6]), dearer than
    the worn weapon (0x4fa9c0) and within the purse;
  - of those the dearest, ties to the later offer (0x4fad90
    [O ev_f95be987c9a8303379a722f0ac5e248ec8e2b9460c02b6243c3ec97702093fbe], `pick_upgrade`);
  - potion_mana (9) / potion_health (10): the first affordable bottle offer whose prototype
    casts to ManaPotion / HealthPotion;
  - action (3, category 0xb): the first affordable offer that 0x70c7b0 accepts (the
    action is not in the hero's ActionManager yet, 0x70c0c0 == -1, and the action's
    `Units` list names the hero, 0x70f500); the port lists every such action on the def
    switched off and BuyActionOrderCallback (0x585ac0 → ActionManager::Add 0x70d110)
    switches it on [O; R: 94 recorded action choices all have such an offer];
  - artefact (4, 0xd): the first affordable one the hero does not carry yet (Artefact
    +0x114 against the offer's name); enchants (5..8, all 0xe, no 0x431990 gate): the
    first affordable one not carried; elixirs (11..19, 0xc): the first affordable one whose
    type (0x64d930) is `need − 11` [O; R: 37 artefact and 15 enchant choices resolve to
    port items at the recorded shop].
  The gate 0x431990 on the hero's cash card (resource lists intersect) is taken as true for
  money [I]. The purchase task targets the nearest own shop where the choice finds
  something [I: the shop walk order].
- **Payment**: the hero's purse pays, the seller building's cash machine account 0 (the
  world's building `gold`) receives the same price (§7.2.3). [O §7.2.3] The production time
  of the order ("Production time") is not modelled: the item arrives when the visit ends [I].
  A visit buys again after each delivery: every order callback (0x580e30, 0x581130,
  0x5824a0, 0x583250, 0x583ad0, 0x5842d0, 0x5848f0, 0x585290, 0x585ac0) sends the hero
  notify 0x59, PurchaseTask's OnNotify 0x518fe0 answers it with 0x4c5230 (choose 0x4fbf00
  and order 0x4fb9a0 again), and IsDone 0x4c5050 waits for the 7 s deadline and a choice
  that found nothing [O]; the port buys until the choice finds nothing (it bought one item
  per visit).
- **Delivery** BuyWeaponOrderCallback complete 0x580e30
  [O ev_970f7f4ff092b6195139e63478f187e03b2f6235dc211e7495e9fd0b29b1dfde; ctor 0x580bf0
  ev_f2aabc489126ec9b72f5fc1e3758c1bde1e3bfa359aad7897e0f35c792e4277a]: remove the worn
  Weapon (0x648640 [O ev_d925409b14936b934a6e1d33c0387e8d7ef024fa94c51dc7a94401ca2fe0267a]),
  remove every Enchant whose type (+0x11c) is not 8 (static), clone the commodity's weapon
  and AddItem it (0x6483c0 [O ev_bd365409cc3b68fc6e7dc4c92b058167f8090fb16d17f6bb9a9d0b8729c25a28];
  0x646710 is called from 0x648605 inside it
  [O ev_430162c396eb254d5e3fba16af05dafa6827c35564b77bd1df27bc609b7bcbfa]), notify 0x59.
  BuyArmourOrderCallback 0x585290 [O ev_bd7a73a85584221d455a85c4bd4f9a8f47f17e5e8a1e24bf7b755c736811e340;
  ctor 0x585050 ev_9518fa74cde8a86ca16e601be7ce90932c419d1d6d570853b005bd062a6afd43]: remove
  the worn Armour, add the new one, notify 0x58 and 0x59. (`items::equip`; the world has no
  enchants.)
- **Research gate**: every shipped weapon, armour and potion offer needs an invention
  (`{invention swords_1}`...), asked of the selling building's own lab (0x43e420 ->
  0x644840 -> IsInvented 0x644570) [O]: `prerequisites_met(k, Some(shop), ..)` reads
  `World::lab_inventions` (§6.19); a smithy that has not researched Swords_1 itself sells no
  sword even when another smithy of the kingdom has.

#### 7.5.4 Potions
- HealthPotion use 0x6506e0 [O ev_efbf4435f155e02c561268277c7f551afe1821fae31e6700920e213dd457c01a]:
  plays `use_health_potion` at `head_fx_point`, leaves the inventory (0x648640) and calls
  Health::SetValue 0x56d260 with `((cur / max) * 100 + effect) * max * 0.01` (x87 until the
  f32 argument). Both constants are f32 in memory: `fmul [0x880a30]` (100.0) and
  `fmul [0x881a90]` = f32(0.01) = 0.0099999998 (asm
  ev_16942860b21ae3ec7dd384b289d98e9c949ee59d7ecdf2c4538898c4074130d9); the port used the
  double 0.01 and is fixed (`items::potion_health`). The effect is read from the bottle at
  +0x114. ManaPotion use 0x64f900 is the same code on the Mana extender, calling 0x5694d0
  (`World::drink_mana_potion`). [R: 29 drinks (24 health, 5 mana) match the
  SetValue argument and the value after bit for bit; with the double 0.01, 2 of the first 15
  are one ulp off.] Potions bought in a shop carry the bottles.set effect (50 health, 25 mana);
  every potion that reached an inventory outside a purchase (a newly hired hero, after a rest
  order) had effect 0 at +0x114 and drinking it changed nothing [R; their source is not traced].
  Static narrowing [O, exe-decomp]: a HealthPotion is made by the clone 0x650330 (`new 0x118`,
  then vt+0x78 copies the source, effect included) or by the default ctor 0x650bb0 behind the
  factory entry `TrivialConstructorObjectCreator<HealthPotion, Bottle>` (registered by name
  "HealthPotion", 0x650f20), which leaves +0x114 at 0; bottles.set's effect 50 only reaches
  the shop's bottles. So the free potions are made by type name, not from a shop bottle; the
  caller is outside the decompiled ranges (0x4e02c0-0x51ffb0, 0x5a4000-0x690000), and neither
  hero_hunter.def's `m2inventory` nor any .mi or .set names them. They still count: the
  hit reflex asks for help and 0x4e66a0 starts UndergoTreatmentTask only when the hero has no
  HealthPotion. The port gives none [I]. Run kai-tp-3824 (12_trade_posts, Kingdom Bot, 677 game s,
  record_potions.js) [R]: none of the 33 heroes the bot hired carried a potion (each inventory held two
  items, vtables 0x89ddc4 and 0x8ad40c, in list 1), and neither 0x650bb0 nor the clone 0x650330 ran,
  so a hire gives no potions there and the port agrees; a console-spawned hunter (m2SpawnCrowd,
  single_01) carries none either [R av2-42708]; the earlier effect-0 potions are not explained [I].

#### 7.5.5 Upgrade bonuses
- Built 0x53b720 [O ev_41b237b9f37cd8b96897bcf62375b901fd7f27a8e01aa9d5d046be1894896e33]
  applies slot[current - 1] with 0x53b2e0
  [O ev_42a41f3907fd66afd5406c181fd89a57f1825d9253a754761096df9158ecc3f0]: when the
  building has a TreasuresGenerator, `per_day[0] = f32(per_day[0] + money)` (0x724880
  [O ev_b322e8680d9a44709316da0775fa1c8cef07cbc1cbf2f289aa5399b70b73d341]); add_action
  names join the ActionManager (0x70d110), then remove_action names leave it (0x70c900).
  Shipped: castle money 75 / 150, market 125 / 225; tower_guard adds
  `tower_guard_imp_attack` and removes `tower_guard_attack`; tradepost adds
  `tower_guard_attack`. The port appends upgrade-only actions to the def's action list
  switched off (`DefData::actions_on`) and flips `Fighter::active` when the level is built
  (`World::upgrade_built`, called from construction). [O; world test
  `install_upgrades_add_actions_and_income`; R: 4 per-day adds 0x724880(kind 0, f32 money)
  recorded after the Kingdom Bot's upgrades (castle 50 + 75 = 125, 125 + 150 = 275; market 250 + 125 = 375, 375 + 225 = 600)
  match `f32(per_day + money)`, each amount an upgrade slot's `money` in the defs]

#### 7.5.6 Checked against the real game
`crates/m2-game/tests/oracle_items.rs` (`M2_COMBAT_RECORDING`) replays the five combat
recordings with every unit wearing its def items: **1873 hits match raw damage and damage
bit for bit** (before: 1277), including all 382 guard, guard_veteran and tower_guard hits and
all 236 hits on armoured heroes. The other 22 hits lack the attacker's random stat block in
the record (five heroes of `combat2-14432` never seen again; not recoverable).
A second run (`combat4a/4b-55792`, docs/simulation.md 4.9) records the cache blocks: of
7568 cache reads (attacker and target of each hit), the def items give the recorded cache
bit for bit in 7478; 85 hero reads differ by purchases, perks or spells and 5 monster
reads by a spell (a slow scaling movement to 0.2, a curse taking 10 defence). With the recorded caches all 3784 hits of that run match. [R]
Defs that still `(include ...)` their extenders (expansion heroes such as
hero_ice_mage and hero_death_knight) are now expanded the way io.dll's
`eReader::ProcessControlBlock` 0x10019390 / `Include` 0x10019320 does
(`m2_def::expand_includes`; [O io.dll decompile-all]); before, those heroes had no
classes, items or Level block, so the port took them for non-heroes (their magic hits
differed by the hero dps factor).

`crates/m2-game/tests/oracle_shop.rs` (`M2_SHOP_RECORDING`, recorder
`tools/oracle/record_shop.js`) replays a hidden single_01 game with the Kingdom Bot building,
hiring and researching (`m2SetPlayerGold`, `m2KingdomAI 1`, `m2SetGameSpeed 4`) and rats
spawned for the heroes to earn gold. Everything matched bit for bit once the two fixes above
were in (seller credit by buyer, f32 0.01 in potions); the counts are in 8.0. Every hero order
logs the hero, the commodity tag, the payer card and the shop account before and after: the
price is the shops.set cost (potions 20, actions 5, artefacts 300, enchants 100) or the
decour weapon / armour cost, the purse loses it and the shop's account 0 gains it. The Purchaser's needs order (0x4fbce0) is re-sorted
with `Purchaser::sort_needs` and the hero's PurchaseManager from the defs and matches every
call. Not checked: which weapon / armour / offer the hero picks (0x4fad90 and the 0x4fbf00
cases; the recorder logs the choice but the test does not re-run it) and the delivery
callbacks; they remain [O] only.

#### 7.5.7 Perk items: artefacts, elixirs, enchants

Items whose only effect is a perk (perks.xml, §6). `gamedata/units/unit_artefacts.xml`,
`unit_elixirs.xml` and `unit_enchants.xml` map each item name to its perk (and elixir /
enchant type); `m2_game::items::PerkItems` loads them.

- **Artefact** (Game::Artefact vt 0x8ad5b4, ctor 0x64c9d0 [O asm
  ev_f2c104f7b9f373a897073268964bfa95cbee8e728daf39eb6e3c66e43b1be9ab, vtable
  ev_c53d806b2fa35d053e09b7382ca3b6aa40aad575001c0a841247b7c7fdda085a]): +0x114 name, +0x118
  perk. Activate vt[10] 0x64d380: PerkExt::Add 0x66dfc0 (permanent perk on the owner);
  Deactivate vt[11] 0x64d400: PerkExt::Remove 0x66d9f0. The commodity tag is `sell_`
  [+ `mks_`] + name (0x64d280). Shipped: regeneration (+2 health every 2 s), protection
  (+3 resistances), imp protection (+10), teleportation (perk health_p250).
- **Elixir** (vt 0x8ad88c, ctor 0x64d960, base Bottle 0x652530 [O asm
  ev_35714b80bedf32eccea731c44e8ace8ae4c62f5f0791788f8a8dc0110ed72017]): +0x114 perk, +0x118
  type (table 0x8ad800, §3.7). Usable 0x64dcc0 = its perk is not active (0x66c6e0); Use
  vt[10] 0x64e0e0 [O read_bytes ev_ca8817de695b5fb1295fef88558017bf83a846058f2d615014856d8ddc8b5356]:
  PerkExt::Add, `use_elexir` at `head_fx_point`, leaves the inventory (0x648640). When:
  §3.7 (periodic 3/4/5/7, on hit 0/1/2, magic threat 5) and speed (6) at task starts —
  ExploreQuest OnStart 0x504ab0 after a draw `u <= 0.75`, AttackQuest 0x5066d0 always,
  SearchAdventure 0x51dbd0 after `u <= 0.5`. The port drinks the first usable elixir of a
  wanted type in inventory order (`World::use_elixir`) [O; the fx is not played: I].
- **Enchant** (vt 0x89204c, ctor 0x4f8e50 [O asm
  ev_121d42221242011341c2478f6fa047032c609fd29097df421cc4623a1e9b81c9, vtable
  ev_3644a1e254a25cbad40a0bee2ba1bd4fb2e00616efa876e9e42e5d3340550a13]): +0x114 name, +0x118
  perk, +0x11c type 5 help / 6 buff / 7 attack / 8 static. Activate 0x4f95d0: 5 and 6
  nothing; 7 attaches the perk to the worn Weapon (StackArray<5> at +0x184, 0x4f9c90); 8
  PerkExt::Add on the owner. Deactivate 0x4f9720 mirrors it. A hit (0x4a3820 → 0x4a2010
  [O callers ev_799fe5453f8878226b47b42d65a125e762971306a5bbba9a26c62d372ee254c6]) of a
  harm action (static +0x1c == 0) appends each weapon perk the action does not already add
  as an addPerk effect while it has fewer than 8. A new weapon removes every non-static
  enchant (0x580e30, chests 0x414330). Shipped: poison (attack, -1 health a second for
  20 s) and weapon attack (static, +5 skills).
- **Delivery**: enchant 0x583250 (new Enchant, AddItem, Activate), elixir 0x583ad0 (new
  Elixir, AddItem only), action 0x585ac0. Script: `Unit artefact` 0x47c530 / 0x47c5a0,
  `Unit elixir` 0x6a9f80 (§ missions).
- **Chests** (0x414dc0 shares, §7.4): elixir 0x414050 — needs 11..19 except 18 whose
  Purchaser level is below 3 are the candidates (none: nothing, no draw), one draw picks the
  need; when the Purchaser wants more of it (0x4fb180) a second draw picks one of the
  elixirs of that type (unit_elixirs order), added unused. Artefact 0x414880 — every shop's
  artefact offers of version 0 (0x4159e0, at most 64), one draw picks one, nothing if
  already carried, else added and activated (0x47c530), free. Weapon 0x414330 — grade
  draw by m2RandomChestWeapon1/2Possibility (50 / 30) gives g + 1; the worn weapon whose
  name's last character reads below it is replaced by the same name ending in g + 1 when
  the decour has it [O exe-decomp 0x414050.c, 0x414880.c, 0x414330.c, 0x4159e0.c; live
  callees 0x414050 ev_98d4246c3b03e98c82aa36e4a3a5fae354039727d1785227991604163182e80f,
  0x414880 ev_3af88bb2944aca5c856efc51af02b40f5024d091fe1edacce286a1b8ebf21ea5, 0x414330
  ev_84e495db6a1b43a44fc7c0ef249dba2ca1f1addd4b006526cf6599dd4990126e].

Port: `Item::{Artefact, Elixir, Enchant}` (save STATE_VERSION 14); carried perks are added
by `World::give_item` and removed with the item; `fight::apply_hit` adds weapon perks.
Not modelled: Speed perk blocks on movement [U], the use fx, `help`/`buff` enchants (no
shipped one).

#### 7.5.8 Open questions
- [R] The purchase choices of the shop recording all resolve (oracle_perk_items: 94
  action, 37 artefact, 15 enchant choices; 40 artefacts, 15 enchants, 13 elixirs added to
  inventories). Which offer a hero picks among several and the drink order were not
  recorded [U].
- [U] HeroBehaviour's buy cadence and which shop it walks to first (the port takes the nearest
  own shop with an offer).
- [I] Weapons merged by name across decour copies (no conflicting weapon in the install).
- [U] Whether item maxHealth changes would SetMax (no shipped item has one).

## 8. Runtime recordings

This section says what to record, where, and what the Rust code predicts; 8.0 says what has been recorded and checked. Conventions for every item:

- Addresses are Majesty2.exe VAs for image base 0x400000; a recorder rebases them with the module base. Hooks only read memory (Frida `Interceptor.attach`).
- Floats are logged as raw u32 bits, so f32 results can be compared bit for bit.
- The synced generator is `xRnd::randomizer` (pointer at IAT 0x87d0d0: +0 state, +4 counter); log state and counter at every hook so the draw order can be replayed. The game clock is `eQuantImpl::current` (pointer at 0x87d090). The exe-decomp pseudocode calls these two pointers `randomizer_exref` and `current_exref` (e.g. 0x414dc0.c, 0x656820.c with asm ev_36db8aaeb716196a81f94a22ea90f14c88b118fd5199c97c803736514614e51b reading [0x87d090]); the gembase symbol names behind them are not shown by REA [unconfirmed].
- Output goes to `<tmp>/m2oracle-<pid>-<area>.jsonl`, like the other recorders in `tools/oracle`.
- Recorders: `tools/oracle/record_behaviour.js` (8.1), `record_tasks.js` (8.2), `record_targets.js` (8.3), `record_areas.js` (section 2), `record_buildings.js` and `record_finder.js` (8.4), `record_economy.js` (8.5). The `tests/oracle_*.rs` of m2-game replay them (tools/oracle/README.md). Items without a recorder list hook points only.

### 8.0 Results

Recorded on single_01 in one hidden game (Majesty2.exe at its image base, scene.dll relocated) with heroes, rats and skeletons spawned by console, then with the Kingdom Bot (`m2KingdomAI 1`, after `m2SetPlayerGold 20000`) building, hiring and placing flags. Every check is to the bit (f32 bits, generator state and counter); nothing disagreed, so no m2-game code changed.

| Area | Test (env var) | Checked | Not reached |
|---|---|---|---|
| Behaviours (3.4, 3.6, 3.10) | `oracle_behaviour` (`M2_BEHAVIOUR_RECORDING`) | 45 first deadlines; 57,421 cadence draws and deadlines, ask periods and updates; 57,376 ask timers; 82 crazy draws; 123 motive counts; 4 safety entries | SOS draws (none recorded); a passing crazy draw; speeds other than 1 |
| Task choice (4.1.3) | `oracle_tasks` (`M2_TASKS_RECORDING`) | 2,242 sorts, 1,558 walks with the skip, 729 ChooseBest | |
| Target allure (5.2, 5.3) | `oracle_targets` (`M2_TARGETS_RECORDING`, files joined by `;`) | 834 hero, 1,628 hero-monster, 141 peasant and 250 taxer scores; 134 managers' factors against the defs | scores whose inputs are not logged (flags, casting, purchases, theft with statues and health): 1,953 |
| Flag quests (5.4.4) | `oracle_targets` (`M2_TARGETS_RECORDING`) | second run (Kingdom Bot placing flags): 1,021 AttackQuest / ProtectQuest / ExploreQuest scores with the reward inputs (prize, heroes + 1, divisor, reward value, statue factor), 27 attack, 142 protect and 852 explore reward values; 33 Order::AddHero, 23 RemoveHero | the MakeOffer path tests; which quest a hero then starts (only the joins are logged) |
| Prizes and gold (5.4.3, 7.4.4, 7.4.5) | `oracle_targets` | 1 flag payout, 94 splits, 85 takes, 421 GiveMoney | protect and explore payouts; building cash machine takes |
| Areas (2) | `oracle_areas` (`M2_AREAS_RECORDING`) | 1,485 area costs, 148,514 sums | calls with a walker entity; class flags |
| Abilities (4.3.5) | `oracle_abilities` (`M2_ABILITIES_RECORDING`) | run 7140 (single_01, Kingdom Bot, crowds of rats, priests and rogues, 536 game s): 5,035 tower targets = the first living entity of the sensor's enemy list; 2,714 tower retries ≥ 800 ms after an empty gather (most 810–1010 ms, by the quant length); 202 HealEntity hand-overs in mode 1 at ≤ 90 % health (max exactly 90.0 %); 18 BuffEntity hand-overs in mode 2 (warrior and mage self-buffs); 134 Execute mana spends `mana − cost` to the bit (hero_cleric heals, cost 15; closes the mana-spending gap of 6.19); 14 steals, all from corpses (ratman 5, zombie 10, guard skeleton 15, a fallen fellow rogue 25), one GiveMoney each | building thefts (none chosen: the `unit ×7` theft relation), heal amounts (applied when the missile lands, not logged), AoE heals, summons |
| Summons (4.3.5) | – (scratchpad analysis of `actions-43508.jsonl`) | run 43508 (single_01, Kingdom Bot, guilds spawned by console, 627 game s): 6 self-target `darkpriest_summon_skeleton` summons by two player dark priests, three each (cap 3), 23.5–23.8 s apart (cooldown 20 s), pet on the summoner's spot, none while the cap was full; skeletons alive ≥ 300 s | the magic tower activation, recorded later in run 52084 (gaps.md row 155: start, fx and add at 97.95 s, re-buy refused, removed after 224.99 s); the jailer test 0x449ef0 (two samples only, see below). The `Cannot find 'Building' extender` crash at ~133 s in runs 41288 / 41912 / 59148 / 31792 / 27872 was the recorder's own Frida hook inside 0x449ef0 (0x449f86), not the game: run 43700 ran 4590 game s without it |
| Summons II (4.3.5) | – (scratchpad analysis of `m2oracle-43700-*` / `m2oracle-24064-*`) | run 43700 (single_01, two `hero_darkpriest` spawned by console, experience given, 4590 game s): cooldown stamped at Execute (summon + 20000 ms), cast 3.5 s, lich once per priest after level 10; run 24064 (campaign_exp_03 mission 10, game 3 data, Kingdom Bot, 456 game s): greater werewolf cap 4, cooldown 30 s from the summon, 4.94 s cast; port moved the mana spend and cooldown to `release` (fight.rs), test `install_greater_werewolf_summons_wolves` checks the stamp | – (heal amounts checked against runs 43508 / 44092, test `heals_match_recorded_casters`; the lich offset is engine-side SetPlacement) |
| Building health (6.5) | `oracle_buildings` (`M2_BUILDINGS_RECORDING`, `;`) | 19,337 calls with their draws, 18,004 with the direction | fire-threshold draws (8.4 item 4) |
| Place finder (6.11) | `oracle_finder` (`M2_FINDER_RECORDING`) | 21 requests and shuffles, 2,998 place tests, 20 deliveries, the table build | a search that runs off the table |
| Prices and Pay (7.2) | `oracle_economy` (`M2_ECONOMY_RECORDING`) | 25 building prices, 40 payments | taxes and duty (8.5.2), income and days (8.5.3) |
| Duty, taxes, days, income (7.3.5-7.3.7, 8.5.2, 8.5.3) | `oracle_duty` (`M2_DUTY_RECORDING`) | 537 duty payments through BuildingLogic 0x4319f0 (238 into the castle treasury, 206 into building accounts, 93 refused); 777 tax collections 0x431a30 (283 collected, 494 refused); 46 day-counter steps 0x677a90; 256 daily incomes 0x724c00 with the keeper Adds (233 building accounts, 23 the kingdom) | income with a kingdom bonus (all 256 had none) |
| Protect and explore bounties (5.4.3, 7.4.4) | `oracle_flags` (`M2_FLAGS_RECORDING`) | 11 protect day ticks 0x597d10 (per-day share, split 0x597280 among 1 to 9 heroes, prize left, days), 3 of them the last day; 7 explore rewards 0x59a670 and 4 repeated completions | a protect day with no hero on guard after the split fix (one earlier run had one; it kept the prize) |
| Repairs, fires, upgrades (6.5, 6.7, 8.4) | `oracle_repair` (`M2_REPAIR_RECORDING`) | 14,441 Health Adds 0x443070 (6,849 peasant repair amounts, 117 locked); 35,989 magic-construction stores; 30,797 fire-threshold calls 0x547320 (92 starts, 40 stops, 9,303 clears); 11 upgrade starts 0x53bcf0 | 12 Adds where a hero drank a potion inside the damage event (skipped); the draws inside a fire start (none of the 92 drew) |
| Hiring (6.18, 7.2.3, 8.4.3) | `oracle_hire` (`M2_HIRE_RECORDING`) | 9 hero hires 0x5862a0 against shops.set (cost, time); 1,248 trade progress steps 0x44b000; 324 placements 0x421ac0 (facing, draws, 76 pushed out, whole placement) | (the hero price payment: see oracle_shop below; hires go through 0x57d390, not 0x582b90); progress steps of commodities with another time getter (8,006, vt+0x14 = 0x444bd0) |
| Shop, potions, hire fee, upgrade income, income bonus (7.2.3, 7.4.1, 7.5.4-7.5.6) | `oracle_shop` (`M2_SHOP_RECORDING`) | 52 paid hero hires (Kingdom Bot, 0x57d390: 100-700 = shops.set cost, treasury paid, guild not credited); 38 research orders (0x57d620, invention price, nothing credited); 87 rest orders; hero purchases with the purse and shop account bit for bit: 289 potions, 94 actions, 43 armour, 41 weapons, 37 artefacts, 15 enchants; 12,433 Purchaser needs orders (`sort_needs`); 29 potion drinks (24 health, 5 mana); 1 income bonus set and 796 daily incomes with the 50 % bonus (70 without); 4 upgrade per-day adds | which offer a hero picks; delivery callbacks; 57 early incomes and 82 early orders lack fields added later |
| Walker area cost (2) | `record_areas.js` walker mode | none: no walker call in a running mission (docs/simulation.md 3.6) | all of it |
| Network edits (docs/simulation.md 3.5) | `oracle_netedit` in m2-sim (`M2_NETEDIT_RECORDING`, `;`) | 1,442 obstacle inserts, 992 removals, 68 queue applies, 37 terrain changes, 176 block rebuilds (whole network); walker probes: 0 of 1,746 area costs with a walker | the cached box of actor polygons (14 ranges taken from the record); what re-inserts map zones in play |

Notes from the runs:

- The allure globals (0x9b5384, 0x9b5410) hold 1.0 until 0x4c12f0 loads them at the first evaluation; a snapshot taken earlier is stale. Loaded: hero 0.1, 1.0, 30.0, 20.0, 2.0, 1.5, 1.0, 1.0, 0, 0; monster 0.1, 2.0, 0, 0.
- A behaviour object's address is reused by later entities, so a replay keys its state by the first-deadline event, not by address alone.
- None of the 1,485 area records had a walker entity, so the walker paths of `area_cost` are checked against the asm only.
- Second pass (duty, bounties, repairs, hiring): everything matched the existing Rust code except the fire thresholds of 0x547320, which had no model; `buildings::building::fire_change` now implements them and matches all 30,797 recorded calls. Frida's `returnAddress` is wrong for an entry hooked by more than one loaded script, so those recorders match nested calls by the call running on the thread.
- A protect day pays `trunc(prize) / days` (int) and leaves `trunc(trunc(prize) - per)`; the Kingdom Bot also changes a bounty between days, so a tick has to be read from its own entry state.

### 8.1 Behaviours

Purpose: confirm the draw order and the exact float results of section 3
with a read-only recorder (`tools/oracle/record_behaviour.js`, run: see 8.0). All
addresses are Majesty2.exe VAs (image base 0x400000; rebase with the
module base). Floats are logged as u32 bits.

Common reads:

- now = `*(u32*)(*(u32*)0x87d090)` (eQuantImpl::current, game ms).
- LCG: `R = *(u32*)(*(u32*)0x87d0d0)` (eRandomizer*); state = `*(u32*)R`,
  counter = `*(u32*)(R+4)`. The next draw is
  `r = ((state·0x7ff8a3ed + 0x2aa01d31) mod 2³²) >> 8`.
- Settings: f32 bits at 0xabed1c (UpdatePeriod), 0xabed4c
  (UpdateFrequency), 0xabedac (HeroAskPeriod), 0xabeddc (SafetyTimer);
  byte 0xabee0c (m2AIFix1).

#### Hooks

| # | Address | Instruction (bytes) | Registers | Log |
|---|---|---|---|---|
| H1 | 0x4b6aac | `fld dword [0xabed1c]` (6) | esi = Behaviour | this, now, state, counter, +0x60, +0x64 |
| H2 | 0x4b6b13 | `call 0x420760` (5) | esi = Behaviour, ecx = esi+0x44, `[esp]` = secs | this, secs bits |
| H3 | 0x4b68c5 | `mov edx, [0x87d0d0]` (6) | esi = Behaviour | this, now, +0x44, +0x31 byte, state, counter |
| H4 | 0x4b6780 | `mov eax, fs:[0]` (6) | ecx = Behaviour | this, now, counter (update start) |
| H5 | 0x4b63fe | `mov eax, [0x87d0d0]` (5) | esi = Behaviour | this, now, state, counter, +0x48/+0x4c/+0x50, +0x34, +0x40 |
| H6 | 0x4e64b2 | `push 0x81e473` (5) | ecx = HeroBehaviour (thiscall, untouched) | this, +0x230 bits, state, counter (crazy check entry; its draw is at 0x4e64c8, `mov eax,[0x87d0d0]`, 5 bytes) |
| H7 | 0x4b6e6b | `mov edx, [0x87d0d0]` (6) | edi = Unit extender | edi, `[edi+0x24]` bits (sos), state, counter |
| H8 | 0x4f1320 | entry: `push ecx; push esi; mov esi, ecx` (1+1+2) | ecx = Motivator | before/after: +0x18, +0x20/+0x24, +0x28/+0x2c, +0x34/+0x48 bits (values), +0x58/+0x59, +0x5c/+0x60 bits |
| H9 | 0x4b6290 | `mov eax, fs:[0]` (6) | ecx = Behaviour | enter safety: this, now, +0x34, +0x35, +0x64; on leave +0x34, +0x40 |

H8 has no 5-byte instruction at the entry; Frida's Interceptor relocates
the first instructions. Ghidra has no function at 0x4f1320; its only
incoming reference is the tail `jmp` at 0x4f14a9 in 0x4f1470 [O], so no
branch targets the prologue and 0x4f1470's entry is an alternative hook
(it does not get control back).

#### Predictions

- **H1 → H2**: counter +1 between them. With r from H1's state:
  `secs = num::first_update_secs(P, r)`, bit-exact. At P = 0.1f:
  r = 0 → 0x3e75c290; r = 0x800000 → 0x3f19999a; r = 0xffffff →
  0x3f75c28f. The next H3 for this object sees `+0x44 = now +
  trunc(secs·1000)` (240..959 ms later).
- **H1 then the elixir poll**: the counter advances by exactly 2 over the
  first quant when nothing is forced (H1's draw plus the elixir random
  start), and by 1 more if the cadence fires (only with +0x31 set).
- **H3**: here the gate has passed (forced, or now ≥ +0x44 ≠ 0). The
  update runs (H4 follows in the same quant) iff `r·2⁻²⁴ ≤ F`; with the
  default F = 1.0 always. After it the next H3 sees `+0x44 = now +
  num::update_delay_ms(P, speed)`: 100 ms at speed 1 with m2AIFix1 = 1
  (read the speed from `eQuantControl` to check other speeds; e.g. 0.11
  → 11 ms).
- **H5** (only when +0x64 = 1, everyday): counter +1 for the ask jitter;
  `period = f32((r·2⁻²⁵ + 1)·H)` ∈ [30, 45] at H = 30. If +0x50 was 0
  before, one more draw follows (random start), and +0x50 becomes
  non-zero.
- **Per update** (H4 to the next H3 of the same object): counter delta =
  1 (H5) + [1 if +0x50 was 0] + [1 if +0x34, +0x40 ≠ 0, now ≥ +0x40 and
  +0x4c was 0] + [1 for H6's draw when a hero StartWork passes PayDuty] +
  draws inside the task's Process (tasks scope). Golem objects (+0x64 =
  0) have no H5.
- **H6**: the draw happens even when +0x230 = 0xbf800000 (−1.0). An
  attack is tried iff `r·2⁻²⁴ ≤ crazy` (never at −1, ~20% at 0.2).
- **H7**: only for buildings other than the owner's home; react iff
  `r·2⁻²⁴ ≤ sos` (f32 at edi+0x24, def key `sos`). No H7 when the
  building is the home (no draw).
- **H8**: when max_tasks[cur] > 0: counter +1; with refresh on, the value
  becomes `f32((100f/max)·factor + value)` clamped to [min, max]; when it
  reaches max, counter and value reset to 0 and the motive flips. Check
  with `motivator::Motivator::task_done`.
- **H9**: returns at once when +0x35 = 1, +0x64 = 0 or the owner is
  fearless; else after it +0x34 = 1 and `+0x40 = now + trunc(5.0·1000)` =
  now + 5000 at the default.

#### What it settles

The draw counts per quant/update (§3.10), the exact first-deadline
bits (§3.4.1), the speed factor source (§3.4.2), the ask jitter (§3.4.3), the
crazy draw on every hero StartWork past PayDuty, the SOS draw rule and
the motive counting with f32 rounding (§3.6).

REA evidence (8.1 hooks): inspect_native_instruction / procedure_assembly ev_262ec83f6d57cdf809ae788684d40cc6e0b3db5fc3c22040f59b4a142d737366 (H1), ev_e2f35aebcf8027f42551f1cbc14de9c55b9087ccaba6da3e71627577370008f3 (H2), ev_12c7645405f626bbe8c87fbddba88238b063d205e208bbce56e9b0b50ab4a7d1 (H3, in 0x4b68a0; a `jz` target), ev_157ad35bcaf7eff321a59786c52489443c073e9b40461d7d6f95ed0355321bd7 (H4), ev_61cb4f6a7e4cb39b9e6571560a26dbd4c7127350c62643b68a54875216c07fe1 (H5, in 0x4b63f0), ev_78a6d80a8cbca4b9507f17eb97191da63513d3db1c6a6825f2e18f116f1dc50a / ev_881e48cea8aeb1f0ec9e080d03ff61c01791af7abaa52a45c887669e1f422410 (H6, in 0x4e64b0), ev_2ec210675c6b122fcda941e97d5a3a7fa3657230c48e304763cadf1a017493cd / ev_11ce5e5df3d46b20f1750c3bc027e261e524434203f269d273c8d3e0d6885d3e / ev_bbdc6aacb025751f6a3ae647b293b0853154496aedec02f8cd295f34417b64d6 (H7: a jump target; EDI set at 0x4b6d86, [edi+0x24] read at 0x4b6ea6/0x4b6eca), ev_2186203a707c7798fb3b9e1ad3fc25603d6d2ec52a2d6cf0faff2268d81f5dc0 / ev_33873f814fd1ab04868b3ae30f78200bffd8535d6752c7e846ff9ea8acf8b555 / ev_e191db771f93b579759244c47fed0eb8933fa31471d1569b3813526e1f040304 (H8 and the tail jump), ev_12c4bcb7964a8a9fb4d554660e7688546a671e5ef9e3d7671444630296eaf51a (H9); SafetyTimer 0xabeddc xrefs ev_07abf69033b610f4ee07ad1c14449e0515e7696e04a742c9fa31ad9671ec98e4 (0x4b63c6). H3 and H7 are branch targets; a trampoline there is fine because the hooked instruction itself is moved, not split.

### 8.2 Tasks

Nothing here was run. Each item: function, where to hook, what to read, and
what `m2_game::tasks` predicts. `this` = ECX at entry (thiscall). RNG =
gembase `xRnd::randomizer` (pointer at 0x87d0d0 → object; +0 state, +4
counter). Clock = `eQuantImpl::current` (pointer at 0x87d090).

#### 8.2.1 Selection order (priority 1)

1. **Candidate sort 0x427a70** (cdecl: begin, end, count, pred).
   Entry: dump the 8-byte pairs `[f32 score, u32 candidate]` from begin to end.
   Exit (hook the `ret` or the call's return in 0x426f90): dump again.
   Predict: `sort::msvc_sort_desc` on the entry array gives the exit array,
   including the order of equal scores when count > 32 (rare; force it with
   many loot piles or flags).
2. **Skip rule 0x4270ef** (in 0x426f90): log `[esi+ebp*8]` (score) and whether
   the jump at 0x4270f9 is taken. Predict: taken iff slot 16 is true and the
   score is not > 0 (NaN included).
3. **ChooseBest 0x427c40** (cdecl: out, vector*, &index): at return read
   `*index` and the offer score (`*(f32*)(*out + 4)`). Predict: the first entry
   with the strictly highest score (hero list order AttackQuest, ProtectQuest,
   ExploreQuest, Theft, Casting, CollectLoot, AttackEntity).
4. **Start 0x426bf0 / Stop 0x426a60**: log `this` type name (vtable slot 4)
   and `[this+0x38]` before/after. Predict: Stop leaves active 0 and status 0;
   a failed Validate still starts.

#### 8.2.2 RNG consumers (exact values)

5. **Disc point 0x411dd0** (cdecl: out, {cx, cy, R}): RNG state at entry and
   exit, inputs, `*out`. Predict `geom::disc_point(state)`; counter + 2.
   Watch the f32 results of fsincos (0x411e59) against Rust's cos/sin for a
   few hundred calls (expected identical; any mismatch is a 1-ulp double
   rounding case).
6. **Vec2::I**: read the 2 floats at the address in 0x87d1c0
   (geometry.dll `?I@Vec2@@2U1@B`). Predict (1, 0).
7. **SearchAdventure OnStart 0x51dbd0**: RNG counter at entry/exit (predict
   +3), owner pos, Behaviour ext radii (+0x70 → +0x60/+0x64), the walk target
   (WalkTask +0x40/+0x44 at this+0x40), whether an elixir is used (branch at
   0x51dcd9 not taken = drink). Predict `wander::SearchAdventureTask::on_start`.
8. **Periodic catch-up 0x48f760** called from 0x51db41 (this = task+0x3c):
   after a hero returns from a long building visit, log `[ecx]` and the return
   value on consecutive calls. Predict: fires on every update until the
   deadline passes the clock, +500 ms per fire, no draw.
9. **ExploreQuest OnStart** draw at 0x504afb: the u value and the elixir
   decision (u <= 0.75).
10. **GuardPoint 0x56e280** (this = GuardPoint ext): `[this+0x18..+0x24]`,
    RNG before/after, the 3 output points; then the reverse draw in 0x527d50.
    Predict `misc::guard_route` (counter +2 with default radii).
11. **ProtectEntity** Activate and OnStart: one draw each; `[this+0x3c]`
    = (raw>>8)&1.

#### 8.2.3 Task timing

12. **Pursue Process 0x5080e0**: per call log owner pos, target pos,
    `[this+0x64/0x68]` (last) and whether 0x5081e3 (StartWalk) is reached.
    Predict `PursueTask::process`. With the shipped `.con` the deadline
    `[this+0xd8]` is Activate time + 10000.
13. **Sleep** (monster): notify 0x37 events with tag and argument, `[this+0x3c]`,
    `[this+0x40]`, `[this+0x44]`. Predict: stand 2000 ms, sleep 220000 ms.
14. **Repair 0x51bdfb** (call 0x443070): the f32 argument per call. Predict
    `quant delta · 45`; building health rises by that each update until max.
15. **GoSafetyBuildingMovement OnEnter 0x514340** for a hero: `[this+0x20]`
    − now. Predict 7000 (heroes' `.sleep_in_guild`).
16. **PurchaseMovement OnEnter 0x4c52f0**: deadline − now = 7000.

#### 8.2.4 Open questions to answer while recording

- Which code sets GoSafetyBuildingMovement +0x14 (heal-to-full + 450 s mode)
  and what happens at the +0x24 deadline (IsDone 0x514450).
- Hunting/Search reaction with no attack path (0x4f8900 false): does the
  task stop its walk?
- AttackEntity's 2.0 s periodic (+0x184, 0x50c7e9): confirm it is never
  re-zeroed (only one draw per task object lifetime) and count its fires
  right after a restart (catch-up).

REA evidence (8.2): 0x426f90 asm ev_43aefa33aa1d8d100734a58d75a665650cde7b544200397268066aee62d103c3 (0x4270ef `fldz` then `fcomp [esi+ebp*8]`, 0x4270f9 `jp`, 0x4270ce `call 0x427a70`); 0x411e59 fsincos ev_bee12d07778f106ad20dd98a31feca747483194b29d4680cd915f04a22fc9e8a; 0x51dcd9 ev_077f30290998b523b031962c4fcc4d227fc603a436d06a848b286a114a7f0436; 0x51db41 ev_a569b79ae20153bf35c8f72a1f453bb51190105f6b4fcb823b23e730257c20e6; 0x504afb (`mov edx,[0x87d0d0]`) ev_215899d6f7d8170b31c5ae00304dcf72b8147588296145717ffc7e52e39f8694; 0x5081e3 (`call 0x507fe0`; the StartWalk name is [unconfirmed]) ev_0b3f1570efa7a12063c889b9331f7a5339579bdc3447ad91903283465b6aca67; 0x51bdfb ev_1aaf6dcfd7997262a5d54e7716a14620035525a5355602b464446f2d9bc2b347; 0x50c7e9 (`call 0x48f760`) ev_062bf2f9d7d30fed2d97350339fff228960d1e471a84c842b3b6edd39dd1ae30; GoSafetyBuildingMovement +0x20 deadline at 0x5143f7/0x51440a ev_d6a0a160b6981a094add4392c08fd5b26bbd3e8ed8d72f6595c98d8d963e785e; exe-decomp 0x427a70.c, 0x427c40.c, 0x426bf0.c, 0x426a60.c, 0x56e280.c, 0x527d50.c, 0x514450.c, 0x4c52f0.c. Vec2::I at 0x87d1c0 and the Sleep item have no REA check [unconfirmed].

### 8.3 Targets, bounties, purchases and perception

All addresses are VAs in Majesty2.exe; the image base is assumed to be 0x400000, and `tools/oracle/record_targets.js` rebases. Floats are recorded as raw u32 bits. The recorder (it only reads memory and has not been run) covers items 1 and 3–7.

Hook points:
- "Hook" names an instruction of 5 bytes or more, or a 5-byte run that Frida can relocate.
- For a function entry, `Interceptor.attach` relocates the prologue itself.

#### 8.3.1 Candidate allure, the stored score

- **Hook:** 0x427056 in Task::Evaluate (0x426f90). This is a 5-byte run: `test esi,esi` (2 bytes) + `mov eax,[ebp]` (3 bytes). It sits right after `fstp dword [esp+0x1c]` at 0x427052.
- **Read:**
  - `[esp+0x14]` = target manager (vt 0x88e330 hero, 0x88e448 hero-monster);
  - `[esp+0x18]` = task id C string;
  - `[esp+0x1c]` = f32 score;
  - `[ebp]` = candidate entity;
  - TM+4 = owner;
  - positions at entity +0x54 / +0x58.
- **Predict:** the scores in §5.2.3. For a beastmaster (cl_dist 3, cl_danger 1) on `AttackEntityTask` against a monster at horizontal distance D, with prime cost G, hero level L and safety value v at the monster's cell:

  `score = st((−(0.1f·3)·st(D) + st(−max(st(30·st(−min(v,0))/L) − 20, 0))) + st(G/(L+5)))`

- **Also confirm:**
  - with ≤ 32 candidates, equal scores keep the gather order;
  - CastingTask always scores 50.0 (bits 0x42480000);
  - GoSafetyBuilding scores `−0.1f·cl_dist·st(D)` (unrounded until this store).

#### 8.3.2 Ranking and the first pick

- **Hook:** 0x4270ce (`call 0x427a70`, 5 bytes).
  - `[esp]`/`[esp+4]` hold the pair range, depending on the call shape [U]. Read the 8-byte pairs `{f32, entity}` before the call, and again at 0x4270e9 afterwards.
- **Predict:** sorted descending.
  - Pairs with allure ≤ 0 are skipped only for the 0x6e49c0 prototypes.
  - The created task's allure is the pair's value (`fld [esi+ebp*8]` at 0x4270ff, passed to vt[21]).

#### 8.3.3 Danger term internals

- **Hook:** 0x4c1d94 (`call 0x4c12f0`, 5 bytes). Read `[esp+4]` = int level and `[esp+0xc]` = st(danger).
- **Hook:** 0x4c1da8 (`call 0x4c12f0`). Read `[esp+0xc]` = `t = st(danger_1·danger/level)`.
- **Predict:**
  - danger = −(safety value) when the value is negative, else 0;
  - `t = st(30·danger/L)`;
  - the term is `−st(t − 20)` when `t > 20`, else −0.0.
- **Confirm:** a hero standing in its own territory, with only friends near, has danger 0. Danger rises around enemy lairs and towers with no emitters. Level is −1 for entities without a Level extender.

#### 8.3.4 Bounty payout on death

- **Hook:** 0x598556 (`call 0x5975e0`, 5 bytes). Read `[esp]` = flagged entity and `[esp+0x1c]` = f32 `total`.
  - **Predict:** `total = st(Σ trunc(prize))` over every kingdom's attack order on that entity.
- **Hook:** 0x5985c3 (`call 0x597280`, 5 bytes). Read `[esp]` = recipient vector (begin +4, end +8) and `[esp+4]` = f32 amount.
  - **Predict:**
    - n = the heroes within 17 (m2Radius_PresentPrize) that are enemies of the target, alive and outside buildings;
    - amount = `total` for a `tower_guard` building, else `st(B + st(U + total))`;
    - U is 80% of a dying monster's purse when its death leaves a grave, else 100%;
    - B is the building treasury;
    - each hero gets `st(amount/n)`.
- **Confirm:** heroes do NOT get the target's own purse from this path when it is a tower guard.
- **Confirm:** after the death every order on the flag is gone, and the treasury is not refunded.

#### 8.3.5 Protect order per day

- **Function:** 0x597d10 (vt[12]; prologue relocated by Frida). It runs on the new-day event 0x6ad085 (`m2LongDay` 45 s).
- **Predict:** for an order of P gold placed with 5 days left:
  - the guards near the entity share `trunc(P)/5` (int) on each day they are present;
  - the prize drops by that amount only on days someone was present;
  - after 5 days the order is removed and the rest is lost.
- **Read:** the order info at Order+0x1c (+4 days, +8 prize) before and after.

#### 8.3.6 Purchase needs and shares

- **Function:** 0x4fbce0 (ecx = Purchaser, `[esp+4]` = out vector).
  - On leave, read the pairs `{f32 deficit, i32 type}`, the levels (+4), limits (+0x58) and desired shares (+0xac, 21 each).
  - **Predict:** the beastmaster's desired shares (levels armour high, weapon high, action max, artefact max, enchant_attack high, enchant_static medium, potion_health max 5, antipoison medium 3, accuracy, melee/range/magic protection and speed lower 3, the rest min) are `st(w/Σw)` with `Σw = 0.75+0.75+1+1+0.75+0.5+1+0.5+0.25·5 = 7.5`. Weapon, for example, gets `st((1/7.5)·0.75)`, with `1/7.5` left unrounded.
  - The order: max-level types first (action, artefact, potion_health in deficit order), then high, and so on. Limit-reached types show as `(0, 20)`.
- **Function:** 0x4fb8d0 (returns the 21-float vector in eax).
  - **Predict:** `[0] = gold`, `[3] = 2.0`, `[1]`/`[2]` = armour/weapon value, potion and elixir slots = the summed bottle prices, all normalised by their sum.
- **Confirm:**
  - the source of the bottle value (0x4b1120 on which object) [U];
  - the armour value 0x4fb2b0 against the shop price.

#### 8.3.7 Safety field

- **Function:** 0x500830 (ecx = field; args kingdom, pos ptr, r, power, own_only).
  - **Predict:**
    - W/H are the map clip size;
    - `cw = st(W/32)`;
    - hero emitters: `power = 15 + level` (beastmaster), r = 10, own = 0;
    - fear flags: `power = st(trunc(prize)·0.1·−1)`, r = 20, own = 1.
  - Read a grid after a rebuild (field+0x14 list, node +0x18 rows) to check the square inclusive box `trunc((W/2+x)/cw ± r/cw)`.
- **Function:** 0x501160 (quant).
  - **Predict:** a rebuild every 2.0 s (m2SafetyField_UpdatePeriod). The first poll consumes one synced LCG draw.
- **Confirm:** the order of emitters within one rebuild (event router order) [U].

#### 8.3.8 Sensor lists

- **Function:** 0x52a750 (ecx = sensor). On leave, read lists +0x54/+0x58 (ally), +0x6c (enemy), +0x84 (neutral), +0x9c (fellow), and +0xa8 ViewRadius.
- **Predict:**
  - refreshes every 0.5 s per unit;
  - the enemy list holds units first (kingdom order), then buildings;
  - the fellow list includes the unit itself;
  - strict `<` on the radius;
  - nothing at all while the owner is dead.

#### 8.3.9 Not hookable from here

- The explore flag's cost and days (SetExploreFlagAction 0x5957d0, not read).
- ~~Who appends to `Order::heroes`.~~ Answered: the quests' OnStart (Order::AddHero 0x450900) and OnStop (RemoveHero 0x4507c0), 5.4.4.
- The order in which 0x5975e0 returns heroes.

These are listed as open in §5.10.

REA evidence (8.3): 0x427052/0x427056/0x4270e9 (`call eax`, 2 bytes)/0x4270ff in ev_43aefa33aa1d8d100734a58d75a665650cde7b544200397268066aee62d103c3; 0x4c1d94 ev_3079c10c304f96305dc604912f9eceb6d88b1198f115e8ff0917e44390895937, 0x4c1da8 ev_c5e36f990a434155a0e9f5756e2d87a73e71be6d3b306cd4387ac56747882167; 0x598556 ev_b2ead6c807b63fcbce8c9fc5da93315f1da6f16b752e257f3c52520d525046d4, 0x5985c3 ev_ce8a694b82327bb5033642bb8f4d5978fa39faf590c52fce40131d582eac243f; exe-decomp 0x5984e0.c, 0x597280.c, 0x597d10.c, 0x4fbce0.c (+0x58, +0xac, 21 floats), 0x4fb8d0.c, 0x4b1120.c, 0x4fb2b0.c, 0x500830.c (field +0x14), 0x501160.c, 0x52a750.c, 0x5957d0.c. The sensor list offsets (+0x54 ... +0xa8), the share weights and the safety-field constants are predictions, not checked against the code here [unconfirmed].

### 8.4 Buildings

What to record in a running game to check the Rust
models. Each item lists the hook, what to log, and which Rust function predicts it. The
guards, spawn and hire items follow in 8.4.1 to 8.4.3.

1. **Construction rate.** Hook Health.Add 0x443070 when called from RepairBuildingTask
   (return address inside 0x51bb70). Log the f32 argument, the health value before and after,
   max, and `*delta` (gembase `eQuantImpl::delta`). Expect the argument to be
   `building::repair_amount(delta)` bit for bit, and the new value to equal
   `ValueBounds::add`. Do the same with 2 and 3 peasants on one building: one Add per peasant
   per quant.
2. **Magic construction.** Build a mage guild and break at 0x549b37 (SetValue 0x56d260). Log
   the value pushed and the old value. Expect `old + magic_construction_amount(delta)`,
   clamped, every quant until max, including while peasants also repair.
3. **Health-percent draws.** Hook 0x542f80 entry and exit. Log the randomizer state and its
   counter (`*randomizer_exref`, words 0 and 1) before and after, the f32 argument, the
   vector in and out, and `+0xc0` of the extender (ECX). Expect +3 on the counter for each
   call with a zero vector, and the direction from `building::piece_direction`. Count the
   calls per quant during construction: one per building whose percent moved by >= 1e-6.
4. **Fire-threshold draws.** Hook 0x71bcc0 and log the counter change and the caller chain
   while a building burns through 75 / 50 / 25 %. This answers whether 0x547320 draws.
   Done with `record_repair.js` (8.0): starts and stops match `fire_change`; the 92 starts
   recorded made no draw.
5. **State codes.** Hook the return of 0x5448e0 and notify 0x5d sends from 0x549820. Log
   in_build (+0x74), the upgrade level (Upgrades+0x208), the health percent, and old/new.
   Expect `building::building_state`.
6. **can_attack.** Log +0x75 and the health percent at 0x54b110 while a new building is being
   built. Expect the flag to switch on the first quant with percent > 12.
7. **SOS.** Attack a guild with heroes inside. Log +0xfc after each hit with an attacker, the
   health percent, and whether the loop at 0x54b18b runs. Expect firing on even hit counts
   while the percent is below 50, and ProtectEntityTask arguments (10.200001, 12, 12).
8. **Upgrade.** Upgrade the castle once. Log at 0x53bcf0: health max before and after,
   value, +0x204, +0x208. At 0x544420: in_build cleared, then the slot applied at 0x53b2e0
   (money 75). Then event 0x6ad114 from 0x53af10 on the first infrequent tick with the
   building Ready. Expect `Upgrades::start_next`, `on_built` and `infrequent` in that order.
   Also log the randomizer counter across 0x432390 (draws only for entities pushed with a
   direction shorter than 0.01).
9. **Brownie.** Log Building+0x30 (mood) and +0x40 (factor) each quant on a damaged building,
   and around each repair step (0x543c70 with its second argument). Expect `Brownie::quant` /
   `on_repair`.
10. **Grass draws.** Hook the draw inside 0x545980 and count them per building spawn, with the
    construct box (0x42ffe0 output) and the grass cell size (manager +0x10). This gives the
    data to model the margin-ring cell count, and the asm at the draw gives the compare.

#### 8.4.1 Guards

1. Patrol points, GuardPoint 0x56e280 (thiscall, ecx = GuardPoint ext, [esp+4] = out vector).
   - Entry: read ecx+0x18/+0x1c/+0x20/+0x24 (f32 bits), owner position (Owner() entity +0x54/+0x58),
     synced RNG state/counter (*0x87d0d0 -> [0],[4]).
   - Hook 0x56e2e3 (`test edx, edx`, 2 bytes; use 0x56e2e5 `mov [esp+0x14], edx`, 4 bytes, or the entry):
     edx = k. Predicted: `k = r24 % trunc(guard - zone)`, no draw when that is 0.
   - At return 0x56e3c8 (or 0x56e3d6): out vector begin (eax+4) holds 3 Vec2 f32; ecx-object +0x1c is
     the new start angle. Prediction: `GuardPoint::patrol_points` (castle 15/20, seed 1 at owner
     (100,200): bits 0x42e60000,0x43480000 / 0x42b90000,0x4354fd8a / 0x42b90000,0x433b0276; start 144).
2. Guard direction draw 0x527dfc (GuardTask start): after 0x527e28 the state's bit 0x100 decides the
   reversed walk (`patrol_reversed`). One draw per GuardTask start, right after 1.
3. Defence radius test 0x527172 (fsqrt): at 0x527174 st0 = distance, [esp+8] = guard radius (at
   0x527172 st0 is still the squared distance; at 0x52717e st0 already holds the radius); branch
   taken (0x527181 jne) = no defence. Predicted `within_guard_radius` (inclusive).
4. Sewers count 0x53cdd0 (args [esp+4] Vec2*, [esp+8] r): esi at 0x53ce2c / 0x53ce36 = count (both are `mov eax, esi`);
   predicted `SewersRegistry::count_within` (strict, entry z squared). Entries: 0xacae34..0xacae38.
5. Dead heroes: GraveManager 0x5a48b0 (ecx = manager, [esp+4] = KingdomDescriptor*): eax = count.
   Hook 0x686f20 (`test eax, eax` after the call in DeadHeroesPrerequsity 0x686d40) to log count with
   prerequisite min/max at [ebx+8]/[ebx+0xc] and the result eax at 0x686f55. Predicted: count = heroes
   at UnitDeath phase 7 minus those resurrected (phase 3), max 32; result `min <= count < max`.
6. Grave events: handler 0x5a61e0, event data [eax]=unit, [eax+4]=phase after `eEvent::Data`; log the
   phase-7 non-hero deletes and the list count (manager +0x10 kingdoms, entry +0x10 units).
7. Kingdom bot (only with console m2KingdomAI 1): 0x674ad2 (`shr eax, 8`) eax = new std state, r24 = eax at 0x674ad5 (`r24 % 10` = case);
   0x6729c7 edx = deadline. The bot's draws use the std randomizer (*0x87d07c), so the synced counter
   (*0x87d0d0 [4]) must not move during 0x674a00 except through actions the bot triggers.

No recorder is drafted; the hooks above follow the `record_path.js` conventions:
floats as raw u32 bits, output <tmp>/m2oracle-<pid>-guards.jsonl.

#### 8.4.2 Spawning

Items 1, 2 and 6 are recorded by `tools/oracle/record_finder.js` (see 8.0); items 3, 4, 5 and 7 are not.

1. **Spiral table.**
   - In a fresh process, hook 0x685bf4, where the table build ends and before the first shuffle.
   - Dump 0xad0bf8: a u32 count followed by 1936 pairs of (i32 dx, i32 dy).
   - Compare with `SpiralTable::build()` cell by cell.
2. **Shuffle draws.**
   - Read the LCG counter (`*xRnd::randomizer`+4) on entry to and exit from 0x6859b0.
   - Expect +1932 when the request goes to queue A.
   - Dump 0xad0bf8 after the shuffle, then compare with `shuffle(3.0, rng)` started from the same LCG state.
3. **Timers.**
   - Lair: at 0x68bbf0, log entry and exit of +0x24 (timer), +0x44 (first_execute) and the size of the spawned vector (+0x34..+0x38).
   - City: at 0x68f840, log entry and exit of +0x28.
   - Log `eQuantImpl::delta` alongside both.
4. **Count.** Log the out-parameter of 0x687d40 and the LCG counter around it.
5. **City value.**
   - Capture ST0 when 0x538690 returns.
   - Also dump the BuildingObserver list (SE 0xacad98, +0x38..+0x3c) with each entry's Building+0x24, Upgrades+0x208 and slot values.
   - Compare with `city_value()`.
6. **Finder.**
   - Log the arguments of 0x6852a0 (raw, origin, Remoutness, Rand turn).
   - Log the position each callback 0x68fe30 receives, and the quant number.
   - Log the rotation angle stored at 0x49e43f.
7. **Owner killed.** Log the draw at 0x68a982 and how many units 0x680ed0 spawns.

#### 8.4.3 Hiring and production

Breakpoint/hook sites a later recording session can use to check the port. Log game ms and the RNG state (xRnd randomizer: [eax] state, [eax+4] counter) at each site.

| Site | What to log | Checks |
|---|---|---|
| 0x421b93 (6-byte mov) | entity, pos, origin, RNG state before; dir at 0x421c1d | `production::spawn_direction`, draw order |
| 0x421c73 (call push-out) | step, p before; p after at 0x421c78 | `push_out`, iteration count, mover size 0x4213d0 |
| 0x44b000 entry/exit | order +0x1c before/after, dt, commodity time | `trade_progress_step` |
| 0x5890b0 | progress at callback | completion at >= 1 |
| 0x589810 | seller, list index, front name | one finish per list per quant, Health gate 0x589910 |
| 0x57df70 | queue key, front uid, IsDone result | PM lag of one quant [R] (`record_pmlag.js`) |
| 0x53ec48 (call 0x68d010) | type, delay | 15 s + 2 s shared delay |
| 0x68e751 | scheduled time vs now | `timers::set` |
| 0x68ca70 | type, door point, spawned entity | spawner draws via 0x421ac0 |
| 0x564742 | elapsed, delay | DelayedUnitUpgrade timer |
| 0x5658b0 | elapsed, life | holder expiry and rounding case |
| 0x478300 | Inventor +0x10, time | `inventor_step` |
| 0x642b50 | lab front, progress | front-only research |
| 0x418860 | max, reserved, vector size | population free incl. NULL slots |
| 0x5479b0 | guild, unit, list size | Building AddUnit dedupe + notify 0x5f |

No recorder is drafted (a later `record_hire.js` would log the hooks above as JSON lines).

REA evidence (8.4): GuardPoint 0x56e280 asm ev_f1fb4ecfbda6112e207d70423b5f6000359389a1e2b5b3dbfe0a07e5b2703c8e (0x56e2e3, 0x56e2e5, returns 0x56e3c8/0x56e3d6); 0x527dfc/0x527e28 ev_25f15212eb6d76e28fb9fd3fb8f136bb71e774183b23d5fe7d697bbccb0ab4db; radius test ev_d70a49aaf25b1059a567591c6826a6b4681926ae7367de0fbb1f398d4150676a; sewers ev_5246d7df29339f951a5bb011917ab5fa5249338a248987016d75f690f6e1b407; 0x686f20/0x686f55 ev_65bb036d8976d99bb255ea680390927fefb435851c40e800e6a5a8c338d671d7; 0x5a48b0 ev_3324e1b8ea07358c3c9172730e70f645953ca9861e8efb72c511923b77a49704; kingdom bot ev_1d31899befa96db726d257d4343487ab17438f05dc8a725d8c851f36c8055004 / ev_8670d2bba4491833bfeb32d2e26abd808dfc75d63a74909f4096b0b9bf5e0c5e (std randomizer 0x87d07c), 0x6729c7 ev_5caa41986855d05a06f24cf1f21303d43b61510a6a257f8388a474bfe6f8119d; spiral table end 0x685bf4 ev_aab17cb923ab18d46adb9b91b0df030013e0f6972351c7b0b6e8ca22875b7231; 0x68a982 ev_36681a0f8d4c609c14eef89918a3c24f2f1d21e0878eb539377e570a42bbfb0; 0x49e43f ev_fbc5e1b0cf00be96017ecbfefc55f8fb3b3d72f15ae913a3eea7cc7f2199bee8; 0x421b93/0x421c1d/0x421c73 ev_d5f3b07a49a526c1fa360e924a61bd4997cf994a8b2f7e0698a2826570012d74, ev_5e428318e56ff07352c7d63b5fabc4a570891e97a4c2e00b154e1d40554ab632; 0x53ec48 ev_44529bba48d6d2a02c5b03806c2e16d08686481dd307d38fed2cfd5dd11db065; 0x68e751 ev_8b1ee560402b6f294b52845ac57b4b1db0d7aa56bd00da18ca4538b5468936fb; 0x564742 ev_8358be746c468d9c3e487a2cd69980aa93cafaa88c024fa268e6818ac2b37c1d; 0x549b37 ev_3ca692a4658689293144312a023ba419ce28bc2ca02f6e609228de8c33f2ef8f; 0x54b110 ev_2bc22b235d4a5c5989fa06e9d2cda6b3cc2e446fad70e151501b3c23f24dc518; 0x54b18b (entry of the SOS block; the loop is 0x54b1be-0x54b57e) ev_74498b1038ab2f1af2233d55c08add5e66af9dca6883d0afe6836dc6c01811c5, ev_f35d44a725bb650376252ff18c0bbab5bd294a5645be5aab941b91864d3908a8; 0x589910 ev_c9a255c27000c84e131177f859286b028be993d85f33d4be9ea7619aa88b8116, ev_79f82cf8679523cd492e2386e9a5e6c9e46a5a955f847f2dfd19bb6a234fea9d; exe-decomp 0x542f80.c, 0x71bcc0.c, 0x547320.c, 0x5448e0.c, 0x549820.c, 0x544420.c, 0x53b2e0.c, 0x53af10.c, 0x432390.c, 0x543c70.c, 0x545980.c, 0x53bcf0.c, 0x6852a0.c, 0x6859b0.c, 0x68fe30.c, 0x687d40.c, 0x680ed0.c, 0x538690.c, 0x68bbf0.c, 0x68f840.c, 0x68ca70.c, 0x5658b0.c, 0x478300.c, 0x642b50.c, 0x418860.c, 0x5479b0.c, 0x44b000.c, 0x5890b0.c, 0x589810.c, 0x57df70.c. Not checked against the code [unconfirmed]: the upgrade slot "money 75" (0x53b2e0), the +1932 shuffle count, the 15 s + 2 s shared delay, max 32 graves.

### 8.5 Economy

What must be confirmed in the running game, per part. Hooks read memory only (Frida `Interceptor.attach`); floats are logged as raw u32 bits; output `<tmp>/m2oracle-<pid>-economy.jsonl`. Settings in force are the shipped .con values unless stated. Function entries below start with `push -1; push imm32` (2 + 5 bytes, relocatable by Frida) unless noted.

#### 8.5.1 Treasure keepers and trading

1. **Pay** 0x4b1280 (entry `mov eax, fs:[0]`, 6 bytes; thiscall). On enter read ECX (payer keeper): +4 money, +0x14 present; [esp+4] cost keeper: +4, +0x14; [esp+8] receiver; [esp+0xc] throw flag. On leave AL = paid. Predict: paid iff the cost money <= payer money (when the cost money > 0); payer money afterwards `f32(old - cost)`, receiver `f32(old + cost)`.
2. **Building price** 0x4ce130 (CommodityBuilding::GetCost, thiscall; [esp+4] out keeper, [esp+8] kingdom). On leave read out +4. Predict with `prices::building_cost(shops.set cost, owned count, 2.0)`: tower_guard 150 / 230 / 340 for 0 / 1 / 2 owned towers; tavern 250 then 380 (375 rounds to 380). Also log the count the registry returns (call at 0x4ce180 → EAX at 0x4ce185) to confirm which buildings count (finished only, or also under construction).
3. **Upgrade price** 0x4cd430 ([esp+4] out, [esp+8] kingdom; the unit pointer at ECX+0x1ac). Read out +4 on leave and the unit's Level +0x1c. Predict `f32(f32(recruit*1) * f32((L-1)*0.2 + 1))` with recruit = the target entity's `units` Cost (e.g. a level 6 hero → x2).
4. **Lord price** 0x444000 / UI check 0x4d9940: read ECX+0x190 (level), +0x138 / +0x168 (k1/k2 copies) and the result; predict `f32(((L-1)*0.5 + 1)*1*m)`. No shipped shop sells lords, so this may never fire.
5. **Order making** 0x582b90 (and copies 0x4fe980..0x4ff8e0, thiscall on EntitySeller): [esp+4] commodity id, [esp+8] commodity type, [esp+0x14] kingdom. Log the type, the price (log Pay 0x4b13d0 calls inside), and the seller building's cash machine account 0 money before/after (Building extender +0x7c → vtable +0x18(0) keeper +4). Predict: account 0 rises by the price for every type except 0 (units). **Key open question**: buy a building at the castle and check whether the kingdom treasury is debited once (expected) or refunded (castle account 0 is the treasury); also log 0x464510 to see which path the build menu uses.
6. **Party gathering** 0x5b4300: at 0x5b43b7 (`fld dword [0xacca68]`, 6 bytes) read ESI (payer keeper) +4; predict the money drops by exactly 500.
7. **shops.set** at load: hook 0x587940 leave and walk the ShopsVector (`xDda::eGenericVector::Items`) to count shops (65) and the 15 lists per shop (+0x230), to confirm the loader and the fate of the seven `{## "..."}` entries (are they present under the name `##`?).
8. **Building rounding** 0x4b1c20: [esp+8] source keeper, [esp+0xc] step (expect 10.0 = 0x41200000); out keeper on leave. Predict values from `Treasure::rounded_to`.

#### 8.5.2 Taxes and unit purses

All functions are `thiscall` (ecx = this). f32 args are pushed as dwords. Gold is f32 at the
card keeper value (card +0x20 keeper, money = kind 0). Read `[unit_ext+0x44]` / `[+0x48]` for the
card pointers. Hook at the function entry (Interceptor.attach relocates short prologues); where a
5-byte instruction inside the function is better, it is named. Entry bytes: see the table at the end.

| # | what | address / hook | read | predicted |
|---|---|---|---|---|
| 1 | AddMoney | 0x718280 entry | ecx = Unit ext; [esp+4] f32 amount; tax/personal card money before and on return | each card += f32(amount*0.5) when both cards; one card += amount; al = 0 without cards |
| 2 | PayDuty transfer | 0x4291d0 entry (called from 0x429270) | unit tax card money, building machine (+0x7c) vtable, account(Tax) money, lord_id length at unit ext +0x28 | card → 0; default machine tax account += card money; castle: kingdom treasury += card money |
| 3 | PayDuty start test | 0x516620 entry | owner class `taxer`?, tax card money, barrier (+0xc), Kingdom +0x4055c | task only when money >= threshold (hero: barrier; taxer: 100 unless changed) |
| 4 | PayDuty target test | 0x516d30 | functor +0xc..+0x18 class list (empty for heroes), +0x1c card | heroes: list empty, never true |
| 5 | CollectDuty test | 0x5109b0 | functor +0xc min (100 or kingdom value), +0x10 card, building account(Tax) money | true only when min <= money |
| 6 | CollectDuty transfer | 0x428690 entry; result at movement +0x14 | taxer tax card money before/after, machine tax account | card += whole account, account → 0; result 0 when the account is 0 (then 0x428850 logs "Put to taxer card failed.") |
| 7 | Default Put / Get | 0x4310d0 / 0x431100 | [esp+4] card*, [esp+8] f32 amount (-1.0 for duty) | Put always 1; Get 0 when account money <= 0 |
| 8 | Castle Put | 0x431630 | castle machine +0x24 account id, treasury keeper money | treasury += card money; 0 when the id has no keeper |
| 9 | Limits | 0x657370 / 0x6573a0 (Apply) | action +4 f32; Kingdom +0x4055c / +0x40560 after | stored as given |
| 10 | Taxer score | 0x4c06c0 | returned st0, target money (0x4c4a80 st0), dist (0x4c4590 st0) | money*1.0 - f32(dist); 10000 for the claimed building |
| 11 | Extortion | call at 0x47f51a (5 bytes, `call 0x47f2f0`) | [esp] f32 fraction, spell +0xd8 percent | fraction = f32(percent * f32 0.01); called only for percent > 1.1920929e-07 (gate 0x47f4a0) |
| 12 | Extortion payout | 0x47f2f0 entry and return | castle treasury before/after, building tax accounts | treasury += f32(m - p*m) of the collected m; accounts of buildings accepting taxers → 0 |
| 13 | sos draw | Behaviour OnNotify 0x4b6980, notify 0x48 | Unit ext +0x24 sos, LCG state before/after | one draw unless the caller is the own guild; answer iff f32((state>>8)/2^24) < sos |
| 14 | Upgrade money | 0x564720 | new unit personal card money | = m2DefaultUpgradedUnitTreasures (600 with the shipped .con) |

Scenario: one warrior guild, one taxer. Buy a potion with a hero (price P) → guild tax account
+= P (#7 not hit; purchase uses add_all 0x4b1380). Wait until the account >= 100 → #5 true, #6
moves P to the taxer card. When the taxer card >= 100 → #3 true for the taxer, #2 pays into the
castle (#8), treasury += card. A hero with tax card >= its barrier hits #3 and #4 but never pays.

##### Hook points (checked with REA on Majesty2.exe)

At the entry `[esp+4]` is the first argument; at a later point add 4 per push executed before it.

| function | entry instructions (bytes) | hook at | args there |
|---|---|---|---|
| 0x718280 AddMoney | mov eax, fs:[0] (6) | 0x718280 | ecx = Unit ext, [esp+4] f32 amount |
| 0x4291d0 PayDuty transfer | push ecx (1), mov eax,[esp+8] (4), push esi, push edi | entry with relocation (no 5-byte instruction before 0x4291d8) | ecx = movement; [esp+4] arg 1 = the unit (0x429480 → card +0x44), [esp+8] arg 2 = the building (0x429590 → machine +0x7c) |
| 0x428690 CollectDuty transfer | mov eax,[esp+4] (4), push esi, push edi, push eax | entry with relocation, or 0x428699 | ecx = movement; result byte at movement +0x14 after return |
| 0x4310d0 Default Put | mov edx,[ecx] (2), push esi (1), mov esi,[esp+8] (4) | entry with relocation (linear prologue) | ecx = machine, [esp+4] card*, [esp+8] f32 |
| 0x431100 Default Get | mov edx,[ecx] (2), push esi, push edi, mov edi,[esp+0xc] (4) | entry with relocation | same |
| 0x431630 Castle Put | add ecx,0x24 (3), call 0x4b17a0 (5) | 0x431633 | ecx = machine+0x24 (account id), [esp+4] card*, [esp+8] f32 |
| 0x516620 PayDuty start | push -1 (2), push imm32 (5) | 0x516622 | [esp+8] first arg |
| 0x516d30 PayDuty target | push ebx (1), mov ebx,[esp+8] (4), ... | 0x516d3a (a 6-byte `jz rel32` on `test ebx,ebx`; the trampoline must relocate it) | ebx = building |
| 0x5109b0 CollectDuty target | push -1 (2), push imm32 (5) | 0x5109b2 | [esp+8] building |
| 0x657370 / 0x6573a0 Apply | push esi (1), push 0xacfeec (5) | 0x657371 / 0x6573a1 | ecx = action (+4 f32 value) |
| 0x47f2f0 extortion | push -1 (2), push imm32 (5) | 0x47f2f2 | [esp+8] f32 fraction |
| 0x4c06c0 taxer score | push -1 (2), push imm32 (5) | 0x4c06c2 | score in st0 on return |
| 0x4b6980 Behaviour OnNotify | mov eax, fs:[0] (6) | 0x4b6980 | filter notify 0x48 |
| 0x564720 upgrade | push -1 (2), push imm32 (5) | 0x564722 | new unit personal money after return |

#### 8.5.3 Treasury, income, death and rewards

All hooks are at function entry unless noted (thiscall: ECX = this, args
from [esp+4] at entry). "5-byte" names the first whole instruction of at
least 5 bytes, or the run of whole instructions a trampoline must move.
Predictions use the shipped `m2gameconst.con` (m2LongDay 45,
m2Radius_PresentPrize 17, PercentTreasuresForDie 20, ResurrectCost k1 1 /
k2 0.5, DefaultUpgradedUnitTreasures 600, ChestRandomGold 100).

| what | address | hook | read | predicted |
|---|---|---|---|---|
| Kingdom::Add | 0x6563a0 | `sub esp,0x18` + `fld [esp+0x20]` (7 bytes) | ECX kingdom, [esp+4] kind, [esp+8] f32 d; after return: kingdom+4 money, +0x4054c | castle day: d = 50 (kind 0) then 0 (kind 1); +0x4054c moves by d |
| Kingdom::Set | 0x656320 | `sub esp,0x18` `push esi` `push edi` (5 bytes) | ECX, [esp+4] kind, [esp+8] f32 value | console `m2SetKingdomGold`; event delta = new - old |
| event 0x6ad07f | (sent at end of the two above) | | {kingdom, kind, new, delta} | one per Set/Add, none when the result is negative |
| DaysCounter quant | 0x677a90 | `mov eax,[0x87d794]` (5 bytes) | ECX counter: +0x10 day, +0x14 deadline | deadline = arm time + 45000; day +1 at the first quant ≥ deadline, re-armed next quant |
| TreasuresGenerator::Pay | 0x724c00 | `push 0x846a54` at 0x724c02 (5 bytes); keeper Add call 0x724d03 (virtual: `call eax`, 2 bytes, vt+0x10, this = EDI, args kind ESI and f32) | ECX generator: +0x20 money/day, +0x24 wood/day | castle 50 → kingdom treasury; market 250 → its cash machine keeper; nothing while under construction |
| Unit::GiveMoney | 0x718280 | `mov eax,fs:[0]` (6 bytes) | ECX Unit, [esp+4] f32 amount; Unit+0x44 tax card, +0x48 personal card (keeper money at card+0x20+4) | two cards → each +amount/2; caravan (tax card only) +full |
| caravan money | 0x4e8d70 | `mov eax,[0x87d794]` (5 bytes); distance f32 store 0x4e8e8b, GiveMoney call 0x4e8ed9 | ECX behaviour (kept in EBX); at the call ECX = caravan Unit, [esp] = f32 money | money = 200 + 100*floor(d/25) for d < 500, else 0; d = 2D distance to the first own market (else castle) |
| death keep % | 0x4e30b0 | `push esi` `mov esi,[esp+8]` (5 bytes), ST0 on return | [esp+4] dead entity (cdecl) | 20.0 for heroes/monsters with a grave, 0 for buildings |
| unit take | 0x597000 | `push ecx` `fldz` `push esi` `mov esi,[esp+0xc]` (8 bytes) / ST0 on return | [esp+4] dead entity | 80% of tax + personal money, e.g. 100 + 50 → 120 |
| prize split | 0x597280 | `fldz` `fld [esp+8]` (6 bytes) | [esp+4] recipient vector, [esp+8] f32 total | share = f32(total/n); heroes inside radius 17, at war with the dead |
| death prize | 0x43a220 | `mov eax,fs:[0]` (6 bytes) | ECX Death extender | no take when no hero is in range; nothing for tower_guard or a flagged target |
| chest roll | 0x414dc0 | `mov eax,fs:[0]` (6 bytes); Lcg state before/after | strategy, [esp+4] hero, [esp+8] chest | draw 1 `(u>>8)%100`: <10 armour, <20 weapon, <50 elixir, <93 potion, else artefact; gold 1..100 only when no item |
| upgrade gold | 0x564720 | `push 0x82641c` at 0x564722 (5 bytes); present flag set by `call 0x4b0fe0` at 0x564aa3, then `fld [0xacb5c4]` at 0x564aa8 and the virtual Set (card keeper vt+0xc) right after | stack args: new and old entity [I] | personal card money == 600 exactly (set, not add) |
| resurrect cost | 0x5a5380 | `push 0x82b14c` at 0x5a5382 (5 bytes); factor `fstp` 0x5a546f; out Treasure after return | [esp+4] out, [esp+8] hero | trading price P (frozen at first death) * (1 + 0.5 (L-1)); level 5 → 3P |
| resurrect | 0x5a5e40 | `push 0x82b22e` at 0x5a5e42 (5 bytes) | [esp+4] hero, [esp+8] payer | payer money - cost; hero health = f32(max * 0.8) |

Checks worth one session each:
1. Day length: log `now` at each 0x6ad085; expect gaps of 45000 ms plus the
   firing quant's overshoot plus one quant.
2. Kill a monster carrying gold next to 1, 2 and 3 heroes; compare the
   cards before/after with the split above; also kill one with no hero within
   17 to see nothing taken.
3. Spawn caravans at known distances (0-500) and read their tax card.
4. Resurrect a hero after changing its shop price; the old price stays.

REA evidence (8.5): entry/hook bytes ev_cc51a391bb15705360e2f945ee122afd03d5ee8ab580cc8438e812f0a10290a0 (0x4b1280), ev_b524e72549e5ba4a4dcd9cce8ad638ee7dbc1aa32158bbaf4e022d983299dad9 (0x718280), ev_81703229616636267536baf9e1013538eeb7a89bbf7d474cc9ef90f8362f8594 (0x4b6980), ev_97159dd6026991e53a8a5c93e0f3ea4209be0753b0a7d03dafbf1f3d4f0101d4 (0x43a220), ev_4e42898356b8edac7c023b1a0d1a7b3b17cb3db101117b23cd674ab30d8603d8 (0x414dc0), ev_100a7a4a5e1869e0e420091e8c40d1bf31ab33ca3cf6162f6f36af273c2fca6c (0x4291d0), ev_13832cbcd14b8c35826585f41bebf14cf055f96cd46f86302f4da7130eae10a8 (0x428690), ev_84172dd3c5e6272c689b4c8eff5b435fa0163e75a11864f6170bb9ae70f6762b (0x4310d0), ev_3ff88c290ad51fb0fb86b0d2d72c3face322fd6c4187420939a0c447fb78bb3a (0x431100), ev_38334177e54f1710a95529f9d438f8b942528e6d46116eb64895dbe69561bbe3 (0x431630), ev_ea3d870f85eb33616d600409a6e2eb49049f7bf2883320ae9cf61d6c627d95b8 (0x516620), ev_915dc4ebcc6959b906ef01dffcf79a3d83ab9f4d2b6e70a6386acc97bcfc843c (0x5109b0), ev_8e9640de468b648ac8458cb5e65a31f3c07a9d4548a871508cddc1e30490860c (0x47f2f0), ev_f5667988c22d546e78f6ba853897fa9210ba484001bd5d07dd03697ef14965a1 (0x4c06c0), ev_4cc1e98c9776b3f6c7be8dc798a87f796cb78572fd4893475a9b1306167485be (0x564720), ev_64d17ed0d303dae75a4d063c5a79a88bccd39e66ea5e9998434045155b0c5666 (0x516d30), ev_d80410d9026ad4e383b1950931309f0aa2509e7403aa6feda4fc8ea5120197f2 / ev_3f4e3e0a26ca449483ec2751cc9ed05df7a0b9cf52a102e416e477c14c6c739b (0x657370/0x6573a0), ev_4796ac14efab50151cafe4c7103b1e1006f338d97d94e32f7b1c680c2a402970 (0x6563a0), ev_73dc600d5bb93134788f13721722c918bb48f5a025ae39a77faaa5b13d16d870 (0x656320), ev_ad03b354d409401f9ba383013230477cacd6a5336311f920ac580a0321e2fc53 (0x677a90), ev_f7c601ec09c2780e396f33ec7c67a59a7b938b80a6e28c731da1edcff5b8932a (0x724c02), ev_0d83f5da21cb0bf7189bba08b13bfba25678924f060d19df13297de7fd897962 / ev_8ae5d6d7c78502ca57d2f2631be81e6adc065ea2ada1c41996f578e8a8547987 (0x724d03), ev_8a83c7bcb8244f1481414b05a062a7614f3f3665801974ce5fa2a243c28fd657 / ev_5b2eaa19048118a64f8e408126e47ccd24026ecb4d3bf5b6c8d6f643bf2c389e / ev_09f1646fe9bb92ff0c86802169e1df61c465e825a9a4dec79d9f9387b1463c45 (0x4e8d70, 0x4e8e8b, 0x4e8ed9), ev_98ec4e4398bf6d0d4d6733718f978ef497f0fcbbc5498269b93c5b53a63688b7 (0x4e30b0), ev_979f1cb2cdfd4985da74b12ac59eb6f39e19c33f444a88661f122d3b057ca1d5 (0x597000), ev_fb2b961847a554ceab8a056f302478c7021c58828a8a95347d16d41973285ca7 (0x597280), ev_d112d8ffda88f0c418c22e9e6e1bdcf68a67ae6c0b04648e9de10892e7130207 / ev_431a13b3b47899fd91113b88a3780d4d113b078af1fc9f8ce63684bc0c3fd6fb (0x564aa3/0x564aa8), ev_1ab2af876294fecb09106392f4ec131b39eae12eb73079de8113d1b2da5ed39d / ev_66a2870b84f7f0b40065711a479ef53485211db0923341854bc8598f7de11b2b (0x5a5382, 0x5a546f), ev_b8e8a9b8c67b8d5b9f335d9d22720869fd2850ca047a082449b052273498093e (0x5a5e42), ev_3a11ca804b4df9ae767bb22a674afb7994fcc8a109d84a5362d0a2d3239d1d7f (0x47f51a), ev_9eb466488fc28d14aadbc84ff3e2cbe96289d6c3a5102f74a472f6d6253cd8c4 / ev_b39c6b160941a7b150359787c6d14eb5d4e4cebc9baa6ba44722439d888eab30 (0x47f4a0: `fcomp [esi+0xd8]` with the epsilon loaded at 0x47f474; a jump target), ev_04614d53194e08aa1193e09ff73ac024b508552898ae35e2c1332f1dd4dc3d8c (0x4ce180 `call 0x538110`); exe-decomp 0x4291d0.c, 0x564720.c, 0x4b0fe0.c. Predicted values in the tables are oracle targets, not RE claims.

