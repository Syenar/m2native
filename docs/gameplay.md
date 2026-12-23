# Gameplay

What heroes, monsters and citizens decide, how buildings are built, upgraded and hire, and how gold moves: the native `Game::` code in `Majesty2.exe`, reimplemented in `crates/m2-game`. The simulation underneath (tick, movement, pathfinding, combat, animation timing) is in [simulation.md](simulation.md); the class list is in [classes.md](classes.md) and the recovered `.def` field names per class are in [components.md](components.md).

## Conventions

- Same as simulation.md: **[O] observed** in disassembly or shipped data, with an address; **[I] inferred** from observed code but not seen directly or run; **[U] unknown**. Addresses without a module prefix are in `Majesty2.exe` (image base 0x400000).
- Numbers that come from the player's install (definitions, `.set` files, console scripts) are read at run time and are not repeated here beyond examples. Constants compiled into the exe are given with their address.
- **Checked against the running game:** the behaviour timers and motive counting (3.4, 3.6), task choice (4.1.3), target allure (5.2, 5.3), the flag and death prizes and GiveMoney (5.4.3, 7.4.4, 7.4.5), the per-area passage cost without a walker (2), the building piece direction (6.5), the place finder (6.11), Pay and building prices (7.2.2), duty, tax collection, the day counter and daily income (7.3, 8.5), protect and explore bounties (5.4.3), repairs, fire thresholds and upgrade starts (6.5, 6.7), hero hire cost and time, trade progress and spawn placement (6.18). Each such section says so; 8.0 lists the recordings and what they did not reach.
- **Checked twice against the asm:** the per-area passage cost (section 2), the behaviour first deadline and cadence (3.4), task evaluation, sorting and choice with the slot-16 skip (4.1.3), hero allure (5.2), the attack bounty amounts (5.4.3), building cost and daily income (7.2.2, 7.4.2) and the building health pipeline (6.5) were each read a second time by someone who had not written them; the corrections that came out of it are in the code and the text.

---

## 1. Console settings

- **Registration [O].** Majesty2.exe's static initializers build 189 `xSet::eAbstract` objects (constructor base.dll `xSet::eAbstract::eAbstract(name, type_info)`, called through 0x87ccb8) and store each default right after the call. The value lives at object +0x2c; game code reads that global directly. Types by `type_info`: float 0x9afc68 (113), bool 0x9af180 (51), int 0x9af18c (25).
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
- **Checked at run time** (8.0, `tests/oracle_areas.rs`): 1,485 area costs and 148,514 sums recorded on single_01 match `passage::area_cost` and `areas_cost` to the bit, blockages included. Every recorded call had no walker entity (handle +0 = 0) and a class the profile prices, so the walker rules of step 2 and the class flags of step 3 were not reached.
- [I] The collider mask test is implemented by tag name (a collider "collides with" another if its `collideWith` tags contain the other's `colliderId`); the tag-to-bit numbering was not traced.
- [U] Which entities set +0xb7 bit 0 and the zones +0xdf bit 4 (stationary); both are inputs.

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
| GuardBehaviour | 0x890e94 | 0x90 | (`secperiod`, `timernewguardpoint` are read, used by PatrolTask [I]) | 0x4e84e0 |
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
so a def with an SMM modifier could never leave by the exit timer [I]. The HealthReflex ctor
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

#### 3.1.5 Behaviour properties

`.sleep_in_guild` (reader 0x513cb0; 31 components, exactly the heroes),
`.emotiocons` (EmotionsManager 0x4ed9b0, 33, cosmetic), `.citizen_options`
(0x63ff30/0x63fc10, 4: icon, localize, hide_for_enemies, entityes). Loaded
and typed; their consumers (SleepTask, the UI) are outside this scope.
`set/caravans.set` (0x4e87e0): 20 rows (dist, money), read +8 then +4 [O].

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
   party); then Unit 0x716950; then **continue** with this quant. [O] The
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

### 3.12 Unknowns

- [U] 0x44a180 and its +0x18 (what holds the lock); Unit 0x716950.
- [U] Mover vt+0x64/vt+0x68 meaning and the attack-mode argument.
- [U] 0x7172c0 (the hero home-check override).
- [U] Senders of notify 0x30 and 0x46.
- [U] Readers of use_speed_elixir (+0x36).
- [U] HealthReflex default health_percent (uninitialised).
- [U] Whether the hero potion handler filters the event entity.
- CommuteValue and EmotionsManager are loaded but not simulated (cosmetic
  or unused here).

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
| 3 | CopyFrom (base copies +0x34/+0x38) | 0x4267c0 |
| 4, 5 | type name `char*` ("AttackEntityTask"), compared **by pointer** | |
| 6 | loc key `#ai_<Type>` | |
| 7 | image `IMG_<Type>` or "" | 0x4273c0 |
| 8 | Validate | |
| 9 | Activate(StaticParams*, Success* offer) | |
| 10 | SetDynamicParams | |
| 11 | Process → status (stored at +0x38) | |
| 12 | CanInterrupt | 0x7f37c4 |
| 13 | OnNotify (most forward to their sub-task first) | |
| 14 | Succeeded (behaviour counts it for the motivator) | |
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
- [O] TaskManager::SetCurrentTask 0x427d00 (asserts the new task exists and
  is inactive): current = new, Start(new).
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

- [O] `{"Motivator" {max_tasks {work N} {relaxation N}}}` (handler 0x4f18d0,
  "Max tasks", "Task counters"). Heroes in the install: work 8–15, relaxation
  3–5 (beastmaster 12/3); peasants and taxers −1 ([I] no limit). The counter is
  increased when a finished task reports Succeeded (behaviour 0x4f1470; not for
  AttackEntity under the relaxation motive); the motive switch itself is in
  §3.

#### 4.1.6 RNG draws made by tasks

| where | draws | what |
|---|---|---|
| Periodic 0x48f760 first poll (deadline 0) | 1 | random start: now + trunc(r24·period·2^-24·1000); then fires |
| disc point 0x411dd0 | 2 | radius, angle |
| ring point (RandomWalk 0x5076b0, Hunting 0x515710, SearchAdventure 0x51da00) | 2 | via disc point |
| SearchAdventure OnStart 0x51dbd0 | 2 + 1 | ring point, then elixir roll `u <= 0.5` (unconditional) |
| ExploreQuest OnStart | 1 | elixir roll `u <= 0.75` |
| ProtectEntity Activate / OnStart | 1 / 1 | side bit `(raw>>8)&1`; start angle `(raw>>8)%360` degrees |
| GuardPoint 0x56e280 | 0 or 1 | `(raw>>8) % trunc(guard−zone)` when that is non-zero |
| Guard OnStart 0x527d50 | +1 | reverse the 3 points when `raw & 0x100` |
| AttackEntity Process 0x50c7e9 | 1 on first poll | Periodic 2.0 s at +0x184, polled every update while the target exists and +0x17c is clear; zeroed only by the ctor (stale-deadline catch-up after restarts) |
| UseBuilding Process 0x522e6c | 1 on first poll | Periodic 0.2 s at +0xac (abort check), zeroed only by the ctor |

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
  (+0xa8/+0xac, [I] the owner position), radii +0xb0/+0xb4; SearchAdventure:
  radii from Behaviour ext +0x70 → +0x60/+0x64, ordered (tie keeps the first
  as min).
- [O] Timers: `deadline = now − ROUND(secs·−1000)` with the control word set
  to chop (0x420760, 0x48f760): `now + trunc(secs·1000)` (m2_sim::timers::set).
  Deadline 0 = unset; checks are `deadline != 0 && now >= deadline`.
- [O] Health percent `cur/max·100` (Health ext +0x1c/+0x24) in f64;
  "full" = `max <= cur`.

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
| RotateTask | 0x894854 | 0x51c8f0 | n | 1 | 0 |
| SearchAdventureTask | 0x894914 | 0x51d8f0 | n | 1 | 0x51d570 |
| SleepTask | 0x894a5c | 0x51e750 | n | 1 | 0x51e630 |
| StationaryAttackTask | 0x894b8c | 0x51f130 | y | 1 | 0 |
| TheftTask | 0x894cb4 | 0x520020 | y | 1 | 0 |
| UndergoTreatmentTask | 0x894dd4 | 0x521400 | y | 0 | 0x521cf0 |
| UseBuildingTask | 0x894f3c | [U] | n | 1 | 0 |
| WaitingTask | 0x8950ac | 0x5237d0 | n | 1 | 0 |
| WalkTask | 0x89516c | 0x523d10 | n | 1 | 0 |
| WaypointBoldTask | 0x895224 | 0x525780 | n | 1 | 0x524db0 |
| WaypointTimidTask | 0x8953dc | 0x525ef0 | n | 1 | 1 |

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
  "AttackEntityTask"); always 1. [I] no switch when no path is found.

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
  0.2 s abort check (→ done; failed when the building is gone or 0x44a1c0),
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
- [O] GoSafetyBuildingTask (+0x3c stay, +0x40 UseBuilding, +0x100
  GoSafetyBuildingMovement 0x894064). Params +4 to_castle, +5 stay.
  Candidates 0x512bc0: to_castle → first own castle in building-observer
  order; peasant → its home; else GoSafetyBuildingTestFunctor (0x718080) over
  the building observer (scene ext 0xacad98). Reaction 0x512b70: stay or no
  entity → 1; health% < `m2GoSafetyBuilding_OnDamage_Health` (50) → 1; else 0.
  Movement OnEnter 0x514340 (normal mode): a hero stays `.sleep_in_guild
  {time}` (heroes 7 s, default 10 s) at movement +0x20. Other mode (+0x14):
  hero healed to full and +0x24 = now + `m2GoSafetyBuildingMovement_DeleteTime`
  (450) — [U] who sets +0x14 and what the deadline does.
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
- [O] ProtectEntityTask: draws listed in 1.6; Process 0x518300 [U] (helpers
  0x517280, 0x5171e0, 0x5175d0, 0x5179c0, 0x517910, 0x517120, 0x518270,
  0x5171a0 not read); settings `m2ProtectEntityTask_UpdateTime` 0.6,
  `DeltaDistance` 5.
- [O] RepairBuildingTask (peasants; +0x2cc building, +0x44 repairing, +0x48
  Walk, +0xb4 Rotate): walk, turn, then **every update** while the building
  exists, is alive (0x461850) and `max > cur`:
  `health += f32(eQuantImpl::delta · m2Repair_Speed)` (0xac8f2c, default 1,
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
- CollectDuty / PayDuty / Purchase buying: §7.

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
   - If vt[16] (+0x40) is true and `allure <= 0`, the candidate is skipped. Only the 0x6e49c0 prototypes return true; Buff/Heal (0x40a770), PurchaseTask (0x518e50) and 0x50a600 / 0x511ae0 / 0x511900 / 0x515de0 / 0x521590 return false.
   - Otherwise vt[21] (+0x54) tries to create the task, and the first success wins.

Across task kinds, `ChooseBest` (0x427c40) keeps the strictly greatest allure (task+4); on a tie the earlier task stays [O].

Task ids are compared by pointer identity with the string literals: "AttackQuest" @0x88e1e0, "ProtectQuest" @0x88e1ec, "ExploreQuest" @0x88e1fc, "TheftTask" @0x88e1a8, "AttackEntityTask" @0x88cdd4, "AttackEntityInZoneTask" @0x88cde8, "CollectLootTask" @0x88e1d0, "PayDutyTask" @0x88dfa4, "PurchaseTask" @0x88e1c0, "UndergoTreatmentTask" @0x88e190, "CastingTask" @0x88e1b4, "BuffEntityTask" @0x88e180, "HealEntityTask" @0x88e170, "GoSafetyBuildingTask" @0x88ce20, "GoSafetyBuildingFearTask" @0x88ce38 [O].

Code: `allure::rank`, `allure::choose_best`, `allure::NO_MANAGER_ALLURE`.

#### 5.1.1 Sort order

MSVC 8 introsort (`_ISORT_MAX` 32):
- With 32 candidates or fewer, the sort is the stable `_Insertion_sort` (0x427990), so equal allures keep the gather order [O].
- Larger lists are partitioned (0x4276c0; median of 3, or a ninther above 40 elements). That step is not stable, and ties come out in partition order. The heap fallback is 0x427940 / 0x427a10 [O].

`sort::msvc_sort` and `sort::insertion_sort` reproduce both paths.

### 5.2 HeroTargetManager

`Game::AI::HeroTargetManager`: vt 0x88e330, base ctor 0x4c45f0, ctor 0x4c2c20, loader 0x4c13d0. It is embedded in `HeroBehaviour` (vt 0x890bf8) at +0x1e4 and returned by vt15. Its owner is at +4 (set by 0x4e5e00) [O].

| Offset | Field (def key in `AllureFactors`) | Default |
|---|---|---|
| +8 | `cl_dist` | 1.0 |
| +0xc | `cl_danger` | 1.0 |
| +0x10 | `cl_flag_attack` | 1.0 |
| +0x14 | `cl_flag_protect` | 1.0 |
| +0x18 | `cl_flag_explore` | 1.0 |
| +0x1c | `cl_loot` | 1.0 |
| +0x20 | `cl_theft` | 1.0 |
| +0x24 | `cl_building` | 1.0 (loaded; no formula reads it [I]) |
| +0x28 | `cl_research` | 1.0 (loaded; no formula reads it [I]) |
| +0x30 | `loot_relations` std::map (size +0x34) | empty |
| +0x3c | `theft_relations` std::map (size +0x40) | empty |

Loader details [O]:
- Inside `AllureFactors`, the loader skips the keys `dist`, `loot`, `danger_1`, `danger_2`, `flag_attack`, `flag_protect`, `flag_explore`, `building`, `research`, `ord_flag` and `cl_ord_flag`, and the block `relations`.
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
- with Unit+0x18 == 0, i.e. not inside a building [I];
- alive (UnitDeath+0x18 ≠ 0).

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

**FlagsObserver** (scene extender "FlagsObserver" @0xacc3e4, vt 0x89e5a4, handler 0x596a00):
- fear list obj+0x20 (0x6ad151 add, 0x6ad152 remove);
- order flags obj+0x38 (0x6ad154 / 0x6ad155);
- explore list obj+0x50 (0x6ad157 / 0x6ad158).

Code: `flags::{OrderInfo, Order, OrderFlag, FearFlag, ExploreFlag, FlagsObserver, Treasury, add_rule, can_place_order, can_place_flag, gold_taken, split, attack_payout, protect_day_tick, guard_radius}`.

### 5.5 Purchases [O]

`Game::AI::Purchaser` (vt 0x892350, ctor 0x4fae70, loader 0x4fa780) sits in HeroBehaviour+0x90 and is returned by vt14. Its arrays have 21 slots; slot 20 means "none".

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

### 5.7 Safety field [O]

`Game::AI::SafetyField` is a scene extender ("safety_field" @0xac51c4; vt 0x892a4c, factory 0x501e10, 0x3c bytes, ctor 0x500c40).

| Offset | Field | Default / source |
|---|---|---|
| +0x14 | std::list of kingdom grids | |
| +0x1c | nx | 32.0 |
| +0x20 | ny | 32.0 |
| +0x24 | cw | 1.0 |
| +0x28 | ch | 1.0 |
| +0x2c | W | set at init |
| +0x30 | H | set at init |
| +0x34 | initialised | |
| +0x38 | timer | |

- The .mi block `safety_field` (loader 0x4ffef0) has `widthresolution`, `heightresolution`, `widthcellspacing` and `heightcellspacing`. All 58 shipped maps use 32×32; the spacing values (e.g. 7.78625) are overwritten at init.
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

Code: `safety::{SafetyField, SafetyFieldDef, SafetyEmitter}`.

### 5.8 Settings used here

The value is at object+0x2c.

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
- [I] `cl_building`, `cl_research`, `building` and `research` are loaded but read by no formula found.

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
| m2Repair_Speed | 0xac8f2c | 1.0 | 45 | RepairBuildingTask 0x51bdf4 |
| m2MagicRepair_Speed | 0xacb19c | 30.0 | 15 | Building quant 0x549af5 |
| m2Repair_DeltaMood | 0xacb16c | 50.0 | 20 | 0x543c50, 0x543c89 |
| m2Building_CanBeAttacked | 0xacb1cc | 30.0 | 12.0 | Building notify 9, 0x54b103 |
| m2BuildingSOS | 0xacb07c | 50.0 | 50 | 0x54b17a |
| m2BuildingSOSTime | 0xacb0ac | 20.0 | 12 | 0x54b4db |
| m2BuildingSOSCounter | 0xacb0dc | 2 | 2 | `idiv` at 0x54b147 |
| m2BuildingsDistance | 0xabf310 | 1.5 | 0.8 | placement 0x4c9d30, 0x4ca090 |
| m2SpecialBuildingZoneWidening | 0xabf370 | 1.0 | 1.4 | no reader found (init 0x85e703) |
| m2UnitUpgradeDelay | 0xacba5c | 1.0 | 0.5 | 0x5817c0 (hire) |
| m2Brownie_UnhappyTime | 0xabf2dc | 60.0 | - | Brownie quant 0x4c91b3 |
| m2GrassRemoveAreaScale | 0xacb10c | 0.5 | - | 0x545980 |
| m2GrassRemoveProb | 0xacb13c | 30.0 | - | 0x545980 |
| m2DefaultUpgradedUnitTreasures | 0xacb5c4 | 100 | 600 | economy |

`BuildingSettings::default()` uses the shipped values; `compiled()` uses the exe defaults.
The spawn finder has its own settings struct (`spawn::finder::FinderSettings`).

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
   repairing peasant adds `f32(delta * m2Repair_Speed)` per quant through Health.Add
   (0x443070: f32(value + amount), then the clamped store 0x442f50), as long as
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

### 6.4 Building state (0x5448e0) and notify 0x5d

The tests run in this order [O]: in_build and level > 0 -> 4 Upgrading; !in_build and
hp >= 95 -> 0 Ready; in_build -> 1 Constructing; 5 <= hp < 95 -> 2 Damaged; hp < 5 -> 3
Ruined; otherwise 5 (NaN health). The quant 0x549820 compares the new state with +0x50. On a
change it sends notify 0x5d {old, new} to the owner and to the entities of two lists of
another extender (index 0x429310, lists +0x24 / +0x3c), stores +0x50, and starts effects for
states 1 and 4 (0x5431f0). `building::building_state`.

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

### 6.6 Attackability, SOS, hits

- Notify 9 (quant), 0x54b0f4 [O]: `can_attack` becomes true once health percent is strictly
  above m2Building_CanBeAttacked (12 %), and never resets. Then the quant 0x549820 runs.
- Notify 0x47 (hit), 0x54b120 [O]: 0x548fc0 handles the hit (effects at the hit position;
  the health pipeline gets the hit direction, so it makes no draws when that direction is
  non-zero). If the hit had an attacker, `hits += 1`. When `hits % m2BuildingSOSCounter == 0`
  (C remainder; the game would divide by zero with 0) and health percent is below
  m2BuildingSOS (or NaN), the SOS runs over the units inside the building (list at extender
  0x4d3550, +0x9c..+0xa0). Depending on each unit's relation to the building's guild, it
  either gets the tag "test_fearless" and a perk (0x66dfc0, notify 0x54b9d0; console text
  "Ferlesses unit in building") so it leaves and fights, or gets a ProtectEntityTask with
  arguments (f32 bits 0x41233334 = 10.200001, 12.0, m2BuildingSOSTime) [O order, I meaning].
  `building::SosCounter`, `sos_protect_task_args`.
- Destruction: BuildingDeath (vt 0x8988d0) and 0x547eb0 [O names only; not traced further].

### 6.7 Upgrades (module `upgrades`)

The def form is `{"Upgrades" {available {slot}...} {currentupgrade n} {max_upgrade n}}`.
Slot keys: cost (resource/amount pairs), money, health (<= 1e-6 loads as 0),
building_value, add_action, remove_action (loader 0x53b800, slot reader 0x53afc0) [O]. At
most 5 slots. In the install, 97 defs have an Upgrades node: 61 are empty, 17 have 1 slot,
19 have 2 and 1 has 3; all slots together hold 10 add/remove actions. Castle: money 75 /
150, health +1000 / +1500, building_value 1 / 1, cost money 2000 / 4000.

- **Max level** 0x53bb40: `max_upgrade` if it is not -1 (capped at the slot count); else,
  if the scene's UpgradesLimitations extender (0xacadcc; 0x53ca40 / 0x53cad0) gives a limit
  L, `min(slots, L - 1)`; else the slot count. [O]
- **Check** 0x53bc70 / 0x53b180 [O]: at max -> 1; not ready while the pay flag +0x20c is set
  -> 5; owner without kingdom -> 2; cannot afford (0x4b1220) -> 3; event 0x6ad115 vetoed ->
  4; else 0.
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
  (0x70d110) and remove_action (0x70c900). [O]
- **Announce** 0x53af10 (infrequent slot 1 of vt 0x896d54): once the building is Ready, it
  sets announced = 1, raises event 0x6ad114 {building, level} and unsubscribes
  (0x48f100). [O]
- NC_Spawn of Upgrades (0x53b6d0, notify 7) re-applies the `_l<level>` zones (0x53ade0). [O]
- **Building value** 0x543a90 (from the spawn code, §6.17): Building+0x24 plus the
  building_value of every slot below the current level, summed without rounding.
  `Upgrades::building_value`. The city value 0x538690 adds these into an f32 over the
  BuildingObserver list (`spawn::prereq::city_value`).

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
  pass 100 while repairs continue. Who reads the mood is [U]. `building::Brownie`.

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
  owner building): occupants FIRST to LAST, no stop; each hero the building can take (0x449ef0: hire
  list contains its type and, when Building +0xb0 is set, >= 1 free slot) gets notify 0x56, then that
  building as owner (0x716fc0). [O] 0x449ef0 has no kingdom check and every castle gets the event
  ([I] a hero in one kingdom's castle could join another kingdom's guild).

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
  "model not found". [U] who sends GotoNextUpgrade to sewers. [I] the new entity's own NC_Spawn may run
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
  Building cases loop over the scene building list (0xacad98) in order, own only (0x557550 relation
  code 3), stopping at the first success.
- [O] Build pick 0x673700: counts own markets, taverns, smithies, guilds, towers (tower_guard or
  tower_magic); up to 10 std draws over the castle's build list; normal items: no market -> market only;
  < 2 guilds -> guild only; no 2nd tavern/smithy; tower only while towers < guilds. Special-place items
  (class bit 0xabf2e0) need a free special zone (0x672a50). After 10 refusals the last draw is used.
  Then check 0x603330 == 2, place finder 0x6852a0 around the castle, radius 5.0.
- [O] Research/hire: one draw over the list (kinds 3/0 of 0x58bfe0) per building tried. Upgrade: no draw.
  Resurrect: graveyards from the sewers list, dead heroes in order, price < gold (strict) and an own
  building still takes the type (0x5a51f0); no draw.
- [O] Flag 0x674970: gold (kingdom +4) < 100 -> nothing; else draw `r24 % 3`: attack (0x674060,
  type 0), defence (0x674320, type 1), explore (0x6726d0, type 3). Reward (kingdom +0x4053c + 4*type):
  < 100 -> 100; kept if 2r <= gold <= 5r; else gold <= 4000 ? gold*0.5 : 2000. Attack target: first
  entity of registry 0xb41cfc with relation 1 or failing the fog test (vt+0x68); defence: first own
  entity; explore: random point. Random point 0x6725f0: two draws, `x = trunc((u1-0.5)*trunc(W))`,
  `y = trunc((u2-0.5)*trunc(H))`, centred on 0 (not on the clipper centre).
- [O] Spell 0x6745c0: draw over the local kingdom's spells; unit target, or two more draws for an area
  spell. [U] the meaning of relation codes 1 and 3 beyond "3 = own" [I].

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

- **`count` parsing.** The string is split at the first space, and each half goes through an atoi-style parse [I].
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
- Membership changes on event 0x6ad106 (add) and 0x6ad10c (remove), handled by 0x538a80. Add is sent by 0x547850 at placement, so buildings under construction count [I].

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
   - [I] The PM is a scene manager, so it sees a completion one quant after the seller.
6. **Cancel 0x57e5f0** [O]: seller cancel 0x58a710 (commodity vt[15] release, economy refund 0x4b17a0/0x4b1380), then erase 0x57ff40, then 0x6ad185. The request dtor does not cancel the order.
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
  - A due entry (time != 0 and time <= now) gets time 0. When enabled it is spawned with 0x68ca70 and erased. When disabled it stays and keeps counting as pending for ever [I].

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
- invention_actions.set: no reference to it was found in the exe [I].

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

## 7. Economy

How gold moves in Majesty 2, traced from Majesty2.exe. Conventions as in docs/simulation.md: **[O]** observed in the disassembly or shipped data (with address), **[I]** inferred, **[U]** unknown. Amounts are `Game::TreasureKeeper` f32 values; every Set/Add rounds to f32 and intermediates of one expression stay in x87 registers. Code: `m2_game::economy`.

The money cycle in one paragraph [O]: the kingdom treasury pays for buildings, hires and services (§7.2); shop sales other than hires credit the selling building's tax account; heroes earn gold from kills, loot and caravans through `Unit::GiveMoney` 0x718280, half to each cash card (§7.3, §7.4); a tax collector empties building tax accounts above `min_collect_money` and pays its card into a castle or guard tower once it holds `min_duty_money`, which lands in the treasury (§7.3); buildings with a TreasuresGenerator add their per-day income to their cash machine, the castle's straight into the treasury (§7.4). Heroes never pay duty themselves in this build (§7.3).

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

#### 7.2.3 Purchase transaction (`EntitySeller` order making 0x582b90 and its template copies 0x4fe980..0x4ff8e0) [O]
1. Find the commodity (0x58a8f0) and take its price `GetCost(kingdom)`.
2. The payer pays with the throwing Pay (0x4b13d0) [O]; the payer keeper is lost in the decompile (ECX): heroes pay from their personal card (taxes section, [O] there), the kingdom from its treasury [I].
3. For every commodity type except `units` (hero hiring), the seller building's cash machine account 0 (Building +0x7c, vtable +0x18(0)) receives the same price (AddAll 0x4b1380); the tax collector later carries it to the treasury.
4. A `TradeOrderWithCallback` is created (0x589400) with the payer keeper id (+0x20) and an order id, and queued in the seller's per-type queue (EntitySeller + type*0xc + 0x24); the first order of a queue starts at once. Production and delivery belong to the buildings part.
- [I] Hero hiring therefore costs the kingdom without crediting the guild. [U] For a castle seller, account 0 is the kingdom treasury itself (castle cash machine), which would refund a building bought there; whether building purchases go through this path (or through the separate UI path 0x464510 "Not enough treasure to buy this building") needs a recording.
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
6. **Heroes never pay duty in this build** [O]: HeroBehaviour 0x4e6190 starts PayDutyTask with
   null static params (`push 0` at 0x4e61b1); the target search then has an empty building-class
   list, so no building qualifies. The hero's tax half accumulates and is only moved by other code
   (death, theft, upgrade). Their `SatietyBarrier` is still read (0x516620) but never leads anywhere.

#### 7.3.2 Unit extender (`Game::Unit`, vtable 0x8bf1f8, 0x60 bytes, ctor 0x716590)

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
  accepted classes [O data]. No reader of a building's personal account was found in my scope
  [U: probably the lair-destroyed reward, rewards part].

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

- [U] Who reads a building's personal account (lairs ship money there); likely rewards.
- [U] UI counter step/limits for the two caps.
- [U] Whether any hero path other than PayDuty moves the tax half (death/grave code is the rewards part).
- [I] Merging several `Unit` / `Building` blocks of one def in order.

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
  then the Kingdom's virtual Set). `m2SetKingdomGold` (vt 0x899728, 0x558840)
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
  `secCrowdPeriod 135 135`, `crowdMembership "caravan"`: one caravan / 135 s.
- [O] TradepostsObserver (vt 0x8b07a4, 0x670430): on 0x32e7 (entity deleted)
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

- [O] GraveManager (vt 0x89f57c, handler 0x5a61e0 on 0x6ad130): phase 7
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

## 8. Runtime recordings

This section says what to record, where, and what the Rust code predicts; 8.0 says what has been recorded and checked. Conventions for every item:

- Addresses are Majesty2.exe VAs for image base 0x400000; a recorder rebases them with the module base. Hooks only read memory (Frida `Interceptor.attach`).
- Floats are logged as raw u32 bits, so f32 results can be compared bit for bit.
- The synced generator is `xRnd::randomizer` (pointer at IAT 0x87d0d0: +0 state, +4 counter); log state and counter at every hook so the draw order can be replayed. The game clock is `eQuantImpl::current` (pointer at 0x87d090).
- Output goes to `<tmp>/m2oracle-<pid>-<area>.jsonl`, like the other recorders in `tools/oracle`.
- Recorders: `tools/oracle/record_behaviour.js` (8.1), `record_tasks.js` (8.2), `record_targets.js` (8.3), `record_areas.js` (section 2), `record_buildings.js` and `record_finder.js` (8.4), `record_economy.js` (8.5). The `tests/oracle_*.rs` of m2-game replay them (tools/oracle/README.md). Items without a recorder list hook points only.

### 8.0 Results

Recorded on single_01 in one hidden game (Majesty2.exe at its image base, scene.dll relocated) with heroes, rats and skeletons spawned by console, then with the Kingdom Bot (`m2KingdomAI 1`, after `m2SetPlayerGold 20000`) building, hiring and placing flags. Every check is to the bit (f32 bits, generator state and counter); nothing disagreed, so no m2-game code changed.

| Area | Test (env var) | Checked | Not reached |
|---|---|---|---|
| Behaviours (3.4, 3.6, 3.10) | `oracle_behaviour` (`M2_BEHAVIOUR_RECORDING`) | 45 first deadlines; 57,421 cadence draws and deadlines, ask periods and updates; 57,376 ask timers; 82 crazy draws; 123 motive counts; 4 safety entries | SOS draws (none recorded); a passing crazy draw; speeds other than 1 |
| Task choice (4.1.3) | `oracle_tasks` (`M2_TASKS_RECORDING`) | 2,242 sorts, 1,558 walks with the skip, 729 ChooseBest | |
| Target allure (5.2, 5.3) | `oracle_targets` (`M2_TARGETS_RECORDING`, files joined by `;`) | 834 hero, 1,628 hero-monster, 141 peasant and 250 taxer scores; 134 managers' factors against the defs | scores whose inputs are not logged (flags, casting, purchases, theft with statues and health): 1,953 |
| Prizes and gold (5.4.3, 7.4.4, 7.4.5) | `oracle_targets` | 1 flag payout, 94 splits, 85 takes, 421 GiveMoney | protect and explore payouts; building cash machine takes |
| Areas (2) | `oracle_areas` (`M2_AREAS_RECORDING`) | 1,485 area costs, 148,514 sums | calls with a walker entity; class flags |
| Building health (6.5) | `oracle_buildings` (`M2_BUILDINGS_RECORDING`, `;`) | 19,337 calls with their draws, 18,004 with the direction | fire-threshold draws (8.4 item 4) |
| Place finder (6.11) | `oracle_finder` (`M2_FINDER_RECORDING`) | 21 requests and shuffles, 2,998 place tests, 20 deliveries, the table build | a search that runs off the table |
| Prices and Pay (7.2) | `oracle_economy` (`M2_ECONOMY_RECORDING`) | 25 building prices, 40 payments | taxes and duty (8.5.2), income and days (8.5.3) |
| Duty, taxes, days, income (7.3.5-7.3.7, 8.5.2, 8.5.3) | `oracle_duty` (`M2_DUTY_RECORDING`) | 537 duty payments through BuildingLogic 0x4319f0 (238 into the castle treasury, 206 into building accounts, 93 refused); 777 tax collections 0x431a30 (283 collected, 494 refused); 46 day-counter steps 0x677a90; 256 daily incomes 0x724c00 with the keeper Adds (233 building accounts, 23 the kingdom) | income with a kingdom bonus (all 256 had none) |
| Protect and explore bounties (5.4.3, 7.4.4) | `oracle_flags` (`M2_FLAGS_RECORDING`) | 11 protect day ticks 0x597d10 (per-day share, split 0x597280 among 1 to 9 heroes, prize left, days), 3 of them the last day; 7 explore rewards 0x59a670 and 4 repeated completions | a protect day with no hero on guard after the split fix (one earlier run had one; it kept the prize) |
| Repairs, fires, upgrades (6.5, 6.7, 8.4) | `oracle_repair` (`M2_REPAIR_RECORDING`) | 14,441 Health Adds 0x443070 (6,849 peasant repair amounts, 117 locked); 35,989 magic-construction stores; 30,797 fire-threshold calls 0x547320 (92 starts, 40 stops, 9,303 clears); 11 upgrade starts 0x53bcf0 | 12 Adds where a hero drank a potion inside the damage event (skipped); the draws inside a fire start (none of the 92 drew) |
| Hiring (6.18, 7.2.3, 8.4.3) | `oracle_hire` (`M2_HIRE_RECORDING`) | 9 hero hires 0x5862a0 against shops.set (cost, time); 1,248 trade progress steps 0x44b000; 324 placements 0x421ac0 (facing, draws, 76 pushed out, whole placement) | the hero price payment (the 31 orders through 0x582b90 were all free); progress steps of commodities with another time getter (8,006, vt+0x14 = 0x444bd0) |
| Walker area cost (2) | `record_areas.js` walker mode | none: no walker call in a running mission (docs/simulation.md 3.6) | all of it |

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
the first instructions (no branch targets them [I]). Its caller 0x4f1470
is an alternative.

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
- Who appends to `Order::heroes`.
- The order in which 0x5975e0 returns heroes.

These are listed as open in §5.10.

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
3. Defence radius test 0x527172 (fsqrt) / 0x52717e: st0 = distance, [esp+8] = guard radius; branch
   taken (0x527181 jne) = no defence. Predicted `within_guard_radius` (inclusive).
4. Sewers count 0x53cdd0 (args [esp+4] Vec2*, [esp+8] r): eax at 0x53ce2c / 0x53ce36 = count;
   predicted `SewersRegistry::count_within` (strict, entry z squared). Entries: 0xacae34..0xacae38.
5. Dead heroes: GraveManager 0x5a48b0 (ecx = manager, [esp+4] = KingdomDescriptor*): eax = count.
   Hook 0x686f20 (`test eax, eax` after the call in DeadHeroesPrerequsity 0x686d40) to log count with
   prerequisite min/max at [ebx+8]/[ebx+0xc] and the result eax at 0x686f55. Predicted: count = heroes
   at UnitDeath phase 7 minus those resurrected (phase 3), max 32; result `min <= count < max`.
6. Grave events: handler 0x5a61e0, event data [eax]=unit, [eax+4]=phase after `eEvent::Data`; log the
   phase-7 non-hero deletes and the list count (manager +0x10 kingdoms, entry +0x10 units).
7. Kingdom bot (only with console m2KingdomAI 1): 0x674ad2 eax = std r24 (`r24 % 10` = case);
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
| 0x57df70 | queue key, front uid, IsDone result | PM lag of one quant [I] |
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

##### Hook points (checked with capstone on Majesty2.exe)

At the entry `[esp+4]` is the first argument; at a later point add 4 per push executed before it.

| function | entry instructions (bytes) | hook at | args there |
|---|---|---|---|
| 0x718280 AddMoney | mov eax, fs:[0] (6) | 0x718280 | ecx = Unit ext, [esp+4] f32 amount |
| 0x4291d0 PayDuty transfer | push ecx (1), mov eax,[esp+8] (4), push esi, push edi | entry with relocation (no 5-byte instruction before 0x4291d8) | ecx = movement; [esp+4] arg 1 (which of unit/building it is: [U]) |
| 0x428690 CollectDuty transfer | mov eax,[esp+4] (4), push esi, push edi, push eax | entry with relocation, or 0x428699 | ecx = movement; result byte at movement +0x14 after return |
| 0x4310d0 Default Put | mov edx,[ecx] (2), push esi (1), mov esi,[esp+8] (4) | entry with relocation (linear prologue) | ecx = machine, [esp+4] card*, [esp+8] f32 |
| 0x431100 Default Get | mov edx,[ecx] (2), push esi, push edi, mov edi,[esp+0xc] (4) | entry with relocation | same |
| 0x431630 Castle Put | add ecx,0x24 (3), call 0x4b17a0 (5) | 0x431633 | ecx = machine+0x24 (account id), [esp+4] card*, [esp+8] f32 |
| 0x516620 PayDuty start | push -1 (2), push imm32 (5) | 0x516622 | [esp+8] first arg |
| 0x516d30 PayDuty target | push ebx (1), mov ebx,[esp+8] (4), ... | 0x516d3a | ebx = building |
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
| TreasuresGenerator::Pay | 0x724c00 | `push 0x846a54` at 0x724c02 (5 bytes); keeper Add call 0x724d03 | ECX generator: +0x20 money/day, +0x24 wood/day | castle 50 → kingdom treasury; market 250 → its cash machine keeper; nothing while under construction |
| Unit::GiveMoney | 0x718280 | `mov eax,fs:[0]` (6 bytes) | ECX Unit, [esp+4] f32 amount; Unit+0x44 tax card, +0x48 personal card (keeper money at card+0x20+4) | two cards → each +amount/2; caravan (tax card only) +full |
| caravan money | 0x4e8d70 | `mov eax,[0x87d794]` (5 bytes); distance f32 store 0x4e8e8b, GiveMoney call 0x4e8ed9 | ECX behaviour (kept in EBX); at the call ECX = caravan Unit, [esp] = f32 money | money = 200 + 100*floor(d/25) for d < 500, else 0; d = 2D distance to the first own market (else castle) |
| death keep % | 0x4e30b0 | `push esi` `mov esi,[esp+8]` (5 bytes), ST0 on return | [esp+4] dead entity (cdecl) | 20.0 for heroes/monsters with a grave, 0 for buildings |
| unit take | 0x597000 | `push ecx` `fldz` `push esi` `mov esi,[esp+0xc]` (8 bytes) / ST0 on return | [esp+4] dead entity | 80% of tax + personal money, e.g. 100 + 50 → 120 |
| prize split | 0x597280 | `fldz` `fld [esp+8]` (6 bytes) | [esp+4] recipient vector, [esp+8] f32 total | share = f32(total/n); heroes inside radius 17, at war with the dead |
| death prize | 0x43a220 | `mov eax,fs:[0]` (6 bytes) | ECX Death extender | no take when no hero is in range; nothing for tower_guard or a flagged target |
| chest roll | 0x414dc0 | `mov eax,fs:[0]` (6 bytes); Lcg state before/after | strategy, [esp+4] hero, [esp+8] chest | draw 1 `(u>>8)%100`: <10 armour, <20 weapon, <50 elixir, <93 potion, else artefact; gold 1..100 only when no item |
| upgrade gold | 0x564720 | `push 0x82641c` at 0x564722 (5 bytes); the Set call 0x564aa8 | stack args: new and old entity [I] | personal card money == 600 exactly (set, not add) |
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
