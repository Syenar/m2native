# Gameplay

What heroes, monsters and citizens decide, how buildings are built, upgraded and hire, and how gold moves: the native `Game::` code in `Majesty2.exe`, reimplemented in `crates/m2-game`. The simulation underneath (tick, movement, pathfinding, combat, animation timing) is in [simulation.md](simulation.md); the class list is in [classes.md](classes.md) and the recovered `.def` field names per class are in [components.md](components.md).

## Conventions

- Same as simulation.md: **[O] observed** in disassembly or shipped data, with an address; **[I] inferred** from observed code but not seen directly or run; **[U] unknown**. Addresses without a module prefix are in `Majesty2.exe` (image base 0x400000).
- Numbers that come from the player's install (definitions, `.set` files, console scripts) are read at run time and are not repeated here beyond examples. Constants compiled into the exe are given with their address.
- **Checked against the running game:** nothing in this file yet. Section "Runtime recordings" lists what to record for each part.

---

## 1. Console settings

- **Registration [O].** Majesty2.exe's static initializers build 189 `xSet::eAbstract` objects (constructor base.dll `xSet::eAbstract::eAbstract(name, type_info)`, called through 0x87ccb8) and store each default right after the call. The value lives at object +0x2c; game code reads that global directly (`_DAT_<addr>`). Types by `type_info`: float 0x9afc68 (113), bool 0x9af180 (51), int 0x9af18c (25).
  - 166 of them are `m2*` settings; the others are camera (`cam_*`), video and `Behaviour_SafetyTimer` (0xabeddc, 5.0).
  - The full table with addresses and defaults is `m2_game::consts::SETTINGS`.
- **Start-up scripts [O data, I order].** `interface/cs/startup.con` and `m2startup.con` run console lines `name value` and `exec "file"` (`interface/cs/<file>.con`). Every gameplay change the shipped game makes is in `m2gameconst.con`; the other scripts set only camera, video, minimap and HP-bar settings. Script names that no `xSet` object matches (`m2TimeBetweenQuantCommands`, `m2QuantSmoothFactor`, `m2MagicPanelColor`, ...) are network or vector/string settings registered elsewhere [U].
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
- [I] The collider mask test is implemented by tag name (a collider "collides with" another if its `collideWith` tags contain the other's `colliderId`); the tag-to-bit numbering was not traced.
- [U] Which entities set +0xb7 bit 0 and the zones +0xdf bit 4 (stationary); both are inputs.

