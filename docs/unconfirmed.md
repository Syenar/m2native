# Unconfirmed and inferred details: ledger

This file tracks every detail in the docs that is still tagged `[unconfirmed]` or `[I]` (inferred), and the ones that were
checked with REA on branch `par/confirm`. Line numbers are from that branch. The evidence ids are
REA MCP results on Majesty2.exe (sha256 76655838...); `exe-decomp` / `base-decomp` refer to the REA decompile-all
output. Rebuild the open list with a grep for `[unconfirmed]` and `[I]` over `docs/`.

## Checked in this pass

| doc:line (at check time) | outcome | evidence | note |
|---|---|---|---|
| docs/gameplay.md:22 | confirmed [O] | ev_89853deeea24105509ebcb1c1d51bc0e4378bb2d496d3d9c0a080b6a0572aea1 | inspect_pe_imports: IAT RVA 0x47ccb8 = base.dll ??0eAbstract@xSet@@QAE@PBDPBVtype_info@@@Z |
| docs/gameplay.md:810 | confirmed [O] | ev_7cf9501330352c72b1b26cdc7f788f124319a18b032bc1d35c9c45c4bc905fa1 | 0x4f1470: max_tasks < 1 -> return before counter++ and 0x4f1220; 0x4f1380 same `0 < max` gate; port motivator.rs already does nothing for <=0 |
| docs/gameplay.md:1065 | confirmed [O] | ev_c3d5d3aee4124495fb93eab8c6e11596941295c81a6aa6365ad3f9927f0146eb,ev_26f0cf5df8ebece6f8da6ea5e04c394791072be7cef996272c2eb9387fe25b24 | 0xac838c only written by init FSTP 0x861c45: never read |
| docs/gameplay.md:1127 | confirmed [O] | (same) | 0xac838c no reader |
| docs/gameplay.md:1196 | confirmed [O] | ev_b08058f09115b16f1a94d68c498f377205f2dea7a01e5471daf8823295c5b692 | vt15 = 0x4e77f0 returns +0x1e4 |
| docs/gameplay.md:1446 | confirmed [O] | ev_b08058f09115b16f1a94d68c498f377205f2dea7a01e5471daf8823295c5b692 | vt14 = 0x4e77e0 returns +0x90 |
| docs/gameplay.md:1672 | confirmed [O] | ev_bd90a37a(prior full check) | compiled column matches consts::SETTINGS (scripted compare) |
| docs/gameplay.md:2206 | confirmed [O] | ev_bd90a37a(prior) | KingdomAI defaults |
| docs/gameplay.md:2439 | confirmed [O] | ev_077ce3a7,ev_07a2ba9c,ev_35e9979c | BSPF defaults; cell size 3.0 reread |
| docs/simulation.md:263 | confirmed [O] | ev_04e463a37425bf231af4a4da0dbb6f3625b075da7554f95d8c78f8b58726b47d | Upgrades subscribe 0.5 game-time |
| docs/simulation.md:1259 | confirmed [O] | (same) |  |
| docs/simulation.md:420 | confirmed [O] | ev_c0fbae6d52cd079cb0d7db5781d3b91096925e4bf1adc327ff1c88355655988c | anchor = party leader 0x423a10 |
| docs/simulation.md:1002 | corrected | ev_dd95c5bfdb49900110e7e88f0816b472057a7312f5a9b43c0e9900e4f7d72c74 | 0x679830 is a sound cue (doc fix, port unaffected) |
| docs/gameplay.md:1207 | confirmed [O] | ev_6b4afb3a6dba7d59d0754dfbd1f9a7b59d93504f4ddbbfdde643a4e9eb0f685f | cl_building unread |
| docs/gameplay.md:1208 | confirmed [O] | (same) | cl_research unread |
| docs/gameplay.md:1639 | confirmed [O] | (same) |  |
| docs/gameplay.md:194 | corrected | ev_e4f45d830a3f79e58202d7222fbe1d60e9ef93b134c07935d1874b814e30a44a | keys skipped not used (doc fix; port already ignores) |
| docs/gameplay.md:252 | confirmed [O] | ev_85735fec204ad103e3146b85beb69118b281eda414481c5d39225501884c9aac | only caller 0x4b63f0 timer path |
| docs/gameplay.md:825 | confirmed [O] | ev_ef161f5f,ev_a5de6f37 | ProtectEntity vt 0x89442c slot9/22 |
| docs/gameplay.md:845 | confirmed [O] | ev_fc18f7c6,ev_6e4f21e3 | RandomWalk OnStart 0x507850 stores owner pos |
| docs/gameplay.md:948 | confirmed [O] | ev_e0b61c20bb520fdf29ef0a6977444f439905d5ca842f8f4a87667fe87bf54e03 | switch only on path found |
| docs/gameplay.md:1374 | confirmed [O] | exe-decomp 0x5975e0 + ev_cc1e5390 (same function region) | in_building +0x20 |
| docs/gameplay.md:1376 | confirmed [O] | ev_cc1e539028dc0f6a562efb5a3080c69381f5e18660e7645f6ac248aaee1552df | tag "hero" |
| docs/simulation.md:1100 | corrected (wording) | exe-decomp 0x50d520 | +0x21 is can_interact, not in_building (untagged wording fix) |
| docs/missions.md:118 | confirmed [O] | ev_3f09fcbab6c3e660f57011fd9b1de98f653e078bf1333ec23ec66379fb8da6e7 | << = less than; port compare() matches |
| docs/gameplay.md:2903 | still open [U] | ev_83ddaa40ab4cc014e51e8ad8df9a0eac4ceed489baa931fab74a51ad6b0447db | hire not via 0x582b90 in recordings; RecruitHeroUserAction path untraced |
| docs/gameplay.md:2281 | confirmed [O] | ev_89853dee + base-decomp 0x1000cbc0 | atoi (hex prefix) |
| docs/gameplay.md:2328 | confirmed [O] | ev_90bd72018baa429972c80cd78ca5e348bcdf540615181940278a17de088e73eb | 0x6ad106 unconditional |
| docs/gameplay.md:2649 | confirmed [O] | ev_a289a48a5f265927dbe43030e14c98110e094e4d090770f4265ce771e009732b | no string |
| docs/gameplay.md:2209 | confirmed [O] | ev_71054807 | relation enum |
| docs/simulation.md:1153 | confirmed [O] | ev_71054807 | relation enum |
| docs/simulation.md:672 | recorded [R] | ev_203f594aff53939f13cb9632cb0dc82791379b462d31710decb340464accb363 + oracle_pnet | clip keeps outside |
| docs/simulation.md:693 | recorded [R] | ev_564694c356117091fdd67d0a201477030d6883b0ed76f3cf380a1417b326888b + oracle_pnet | BSP reads synced randomizer |

No code change was needed: each correction was in the docs only, and the port already behaved as the exe does.

## Still open

Why the items are still open, by area:

- **render/, video, audio, ui** (cosmetic): the code is in render.dll, video.dll, mss.dll and the UI module. Each one needs its own REA
  target. The shared MCP session holds Majesty2.exe, and a cold REA CLI import costs about 11 minutes per call, so these
  were left for later. They do not affect gameplay outcomes.
- **simulation.md, scene-side items** (colliders, BSP, path cost): the code is in scene.dll. The bit-exact oracle tests
  (`oracle_pnet`, `oracle_cost`) already match the recordings, so these are effectively [R], but the docs keep the tag
  until a live scene.dll REA call is recorded.
- **gameplay.md**: the rest are consequences of observed code that only a run can show (orphan orders, PM lag, preview
  flag owner, rounding-only removals, the hero-hire payer through `RecruitHeroUserAction`), or port approximations that
  are kept on purpose.
- **skipped**: rows under 6.19, 7.4.2 and 7.5 belong to other agents and were not touched.

| doc:line | section | tag | status | text |
|---|---|---|---|---|
| docs/audio.md:63 | The original stack | unconfirmed | open | - **mss.dll** is a thin `eProviderMSS` over Miles. It never calls reverb, velocity/Doppler or master volume functions. It opens the driver with `AIL_open_dig... |
| docs/audio.md:362 | Miles 3-D maths (`miles.rs`, `mixer.rs`) | unconfirmed | open | is hidden by the decompiler; "a^P" is [unconfirmed]. |
| docs/audio.md:412 | Music (`music.rs`) | unconfirmed | open | 0x9b43a4 string (".mp3") is [unconfirmed]: it is set at run time and REA |
| docs/gameplay.md:118 | 2. Entity areas (pather input) | I | open | - [I] The collider mask test is implemented by tag name (a collider "collides with" another if its `collideWith` tags contain the other's `colliderId`); the ... |
| docs/gameplay.md:179 | 3.1.1 `Game::AI::Behaviour` (base extender) | I | open | [I]. |
| docs/gameplay.md:479 | 3.6 Motive counting (Motivator) [O] | unconfirmed | open | REA evidence (3.6): exe-decomp 0x4f1470.c (max_tasks +0x20 ≤ 0 → return, counter +0x28 += 1, refresh +0x58 → 0x442f50, then 0x4f1220), 0x4f1380.c (`factor·10... |
| docs/gameplay.md:500 | 3.7 Reactions and notifies | I | open | \| 0x46 magic threat [I] \| \| none \| first usable elixir of type 5 \| |
| docs/gameplay.md:543 | 3.8 Safety and attack mode [O] | unconfirmed | open | REA evidence (3.8): exe-decomp 0x4b6290.c (+0x35, +0x64 = 0 golem, 0x66c0e0, alive, stop, tag 0xa0f6cc with notify 0x39, Mover vt+0x64 and vt+0x68, 0x4b5a90,... |
| docs/gameplay.md:585 | 3.9 Class decisions [O] | unconfirmed | open | REA evidence (3.9): every address in this section is a function entry in exe-decomp. Bodies read: 0x4e64b0.c (draw, `u ≤ +0x230`, AttackEntity with (1, 1, 0)... |
| docs/gameplay.md:605 | 3.10 Synced draws, in order | unconfirmed | open | REA evidence (3.10): the draw sites lie inside the stated functions per the exe-decomp index: 0x4b6ab2 and 0x4b6e6b in 0x4b6980, 0x4b68c5 in 0x4b68a0, 0x4b63... |
| docs/gameplay.md:627 | 3.11 Calls into other scopes | unconfirmed | open | REA evidence (3.11): all addresses here are function entries in exe-decomp; 0x512b70.c and 0x4e8d70.c were read (see 3.7, 3.9), 0x4e87e0.c reads each caravan... |
| docs/gameplay.md:1155 | 4.6 Not covered / open | unconfirmed | open | REA evidence (4.5, 4.6): no new addresses in 4.5 (install data only). The open items in 4.6 were not checked further; their addresses exist as function entri... |
| docs/gameplay.md:1178 | 5.1 How a task picks its target | unconfirmed | open | - If vt[16] (+0x40) is true and `allure <= 0`, the candidate is skipped. A NaN allure is skipped too (the test is `fcomp`, `test ah,5`). Only the 0x6e49c0 pr... |
| docs/gameplay.md:1331 | 5.4.1 Objects [O] | I | open | **OrderFlag** extender (index getter 0x429370): an attack vector at obj+0x24 and a protect vector at obj+0x34, one order per kingdom. Flag+8 is UI-only (loca... |
| docs/gameplay.md:1412 | 5.4.3 Paying out [O] | unconfirmed | open | **FlagsObserver** (scene extender "FlagsObserver" @0xacc3e4, vt 0x89e5a4, handler 0x596a00). The handler uses this+0x18 / +0x30 / +0x48; the offsets below as... |
| docs/gameplay.md:1429 | 5.4.4 Heroes and flags in the world (`crates/m2/src/world/qu | I | open | - Pick [O, 4.1.3; R for the sort and ChooseBest in `oracle_tasks`]: per kind the candidates sorted by score (desc), scores <= 0 and NaN skipped (vt[16] is 0x... |
| docs/gameplay.md:1433 | 5.4.4 Heroes and flags in the world (`crates/m2/src/world/qu | I | open | - OnStart (0x5066d0 / 0x5031c0 / 0x504ab0) finds the hero kingdom's order and calls Order::AddHero 0x450900, which does nothing when the hero is already list... |
| docs/gameplay.md:1435 | 5.4.4 Heroes and flags in the world (`crates/m2/src/world/qu | I | open | - AttackQuest Process 0x506610 [O]: done when the target is gone or inside a building, or the kingdom's attack order on it is gone; otherwise attack it (Atta... |
| docs/gameplay.md:1436 | 5.4.4 Heroes and flags in the world (`crates/m2/src/world/qu | I | open | - ProtectQuest Process 0x502b90 [O]: done when the target is gone or the protect order is gone; ProtectEntity 0x518300 keeps the hero in the ring `[0.85 r, r... |
| docs/gameplay.md:1440 | 5.4.4 Heroes and flags in the world (`crates/m2/src/world/qu | I | open | - Attack: on the target's death every kingdom's attack orders are pooled, the target's gold is taken into the pool (unless `tower_guard`), and the pool is sp... |
| docs/gameplay.md:1468 | 5.5 Purchases [O] | I | open | The loader's normalisation is assumed to be the same idiom [I]. |
| docs/gameplay.md:1532 | 5.6 Sensor (`m2sensor`) [O] | unconfirmed | open | REA evidence (§5.6): exe-decomp 0x52a690.c (+0xa8 = 100, +0xac = 0.5), 0x52b7b0.c (new 0xb0), 0x52b860.c, 0x52aba0.c, 0x52a3d0.c, 0x52b730.c, 0x52a840.c, 0x5... |
| docs/gameplay.md:1905 | 6.8 Grass removal at construction (0x545980): synced draws | I | open | value on the stack (0.5, [I]: Ghidra shows 0.5 kept on the x87 stack through the loop) is |
| docs/gameplay.md:2101 | Guard point (`Game::GuardPoint`, vt 0x89b4a4, size 0x38) | I | open | - Data [O, install test]: 37 nodes in 36 defs (logovo_bear has two identical nodes; [I] both load into |
| docs/gameplay.md:2116 | Jailer (`Game::Jailer`, eExtender at +8, vt 0x89b1dc, size 0 | I | open | ([I] a hero in one kingdom's castle could join another kingdom's guild). |
| docs/gameplay.md:2134 | Sewers (`Game::Sewers`, vt 0x896f50, size 0x4c; a Game::Guil | I | open | +0xb4 has bit 0x100 ([I] preview entities); removed in dtor; notify 9 compacts dead links of the list |
| docs/gameplay.md:2143 | Sewers (`Game::Sewers`, vt 0x896f50, size 0x4c; a Game::Guil | I | open | "model not found". [U] who sends GotoNextUpgrade to sewers. [I] the new entity's own NC_Spawn may run |
| docs/gameplay.md:2267 | Global program DB [O] | I | open | - **Lookup.** By name, through 0x6888c0. I assume the match is exact [I]. |
| docs/gameplay.md:2523 | Order flow after the order is accepted (production.rs) | I | open | - If the queue is full, the request is deleted but the trade order is left placed. [I] That orphan order still completes. |
| docs/gameplay.md:2534 | Order flow after the order is accepted (production.rs) | I | open | - [I] The PM is a scene manager, so it sees a completion one quant after the seller. |
| docs/gameplay.md:2578 | Guild unit lists (residents.rs) [O] | I | open | - No compaction of guild lists was found [I]. |
| docs/gameplay.md:2602 | KeepPopulation [O] | I | open | - A due entry (time != 0 and time <= now) gets time 0. When enabled it is spawned with 0x68ca70 and erased. When disabled it stays and keeps counting as pend... |
| docs/gameplay.md:2630 | DelayedUnitUpgrade and TemporaryActionHolder (upgrade.rs) [O | I | open | - **Update 0x5658b0:** elapsed = f32(sum). If sum >= life, the action is removed (0x70c900) and the fx deleted. Then 0x5663d0 drops records with life <= elap... |
| docs/gameplay.md:2648 | Research (research.rs) [O] | I | open | - The trade order and the Inventor run side by side [I]. |
| docs/gameplay.md:2765 | Casting | I | skipped (other agent: 6.19/7.5/7.4.2) | grave 2 or 3. [I] The port codes 3 own kingdom, 1 at war, 0 otherwise. |
| docs/gameplay.md:2781 | Casting | I | skipped (other agent: 6.19/7.5/7.4.2) | `liveTime` [I]); `BldMoneyPercentMulti` with a cooldown calls 0x656860 |
| docs/gameplay.md:2788 | Casting | I | skipped (other agent: 6.19/7.5/7.4.2) | alive or 0x50 dead. [I] Buildings without RPG blocks in the port take |
| docs/gameplay.md:2795 | Casting | I | skipped (other agent: 6.19/7.5/7.4.2) | duration (0 for a duration at or below 1.19e-7). [I] The game's manager |
| docs/gameplay.md:2797 | Casting | I | skipped (other agent: 6.19/7.5/7.4.2) | 10. [I] A spell is offered when its `invention` is researched and its |
| docs/gameplay.md:2800 | Casting | I | skipped (other agent: 6.19/7.5/7.4.2) | Spell icons use the `BUT_<icon>` textures [I]. |
| docs/gameplay.md:2805 | Research in the world | I | skipped (other agent: 6.19/7.5/7.4.2) | (shops.set `inventions`), and hidden once invented [I]; active when |
| docs/gameplay.md:2808 | Research in the world | I | skipped (other agent: 6.19/7.5/7.4.2) | price (`Cost money`) is paid at the order [I]; the front of the |
| docs/gameplay.md:2813 | Research in the world | I | skipped (other agent: 6.19/7.5/7.4.2) | `{invention}` prerequisites. [I] Inventions are per kingdom, not per |
| docs/gameplay.md:2834 | Hero mana (Game::Mana, vt 0x89af5c) | I | skipped (other agent: 6.19/7.5/7.4.2) | ([I] the HealthPotion rule 0x6506e0 on the Mana bounds; the ManaPotion |
| docs/gameplay.md:2878 | 7.2.1 Loading `set/trading/shops.set` [O] | I | open | - `LoadGlobalTradingSettings` 0x587940 (wrapper 0x588070, path 0x57b390) clears the `ShopsVector` and runs the generic DDA vector loader (`xDda::xService::Lo... |
| docs/gameplay.md:2900 | 7.2.3 Purchase transaction (`EntitySeller` order making 0x58 | I | open | 2. The payer pays with the throwing Pay (0x4b13d0) [O]; the payer keeper is lost in the decompile (ECX): heroes pay from their personal card (taxes section, ... |
| docs/gameplay.md:2903 | 7.2.3 Purchase transaction (`EntitySeller` order making 0x58 | I | open | - [I] Hero hiring therefore costs the kingdom without crediting the guild. Checked against the hire recordings (pid 35784, 46 Kingdom Bot hires): none of the... |
| docs/gameplay.md:2922 | 7.2.4 Constants | unconfirmed | open | REA evidence: exe-decomp 0x4ce130.c (count 0x538110(+0x190, kingdom), `Scale(1/coef)` then AddAll, RoundTo(10.0)), 0x4cd430.c (recruit cost 0x449670 of entit... |
| docs/gameplay.md:3134 | 7.3.12 Unknowns | I | open | - [I] Merging several `Unit` / `Building` blocks of one def in order. |
| docs/gameplay.md:3136 | 7.3.12 Unknowns | unconfirmed | open | REA evidence (7.3): exe-decomp 0x718280.c (cards +0x44 then +0x48, `a*0.5` to both, keeper +0x20 vt+0x10), 0x716400.c, 0x716590.c (sos 0x3f400000 at +0x24, +... |
| docs/gameplay.md:3205 | 7.4.2 Day and building income | I | skipped (other agent: 6.19/7.5/7.4.2) | 0x677990: `days_count`, `timer` (missions `{timer -1}`; [I] negative = not |
| docs/gameplay.md:3233 | 7.4.2 Day and building income | I | skipped (other agent: 6.19/7.5/7.4.2) | positive money deltas (statistics only [I]). |
| docs/gameplay.md:3290 | 7.4.5 Death | I | open | - [I] With shipped values a dead monster leaves 20% on its cards and gives |
| docs/gameplay.md:3367 | 7.5.1 The cache block | I | skipped (other agent: 6.19/7.5/7.4.2) | values) the sum is the same. [I] |
| docs/gameplay.md:3383 | 7.5.2 Item data | I | skipped (other agent: 6.19/7.5/7.4.2) | Weapons are keyed by name the same way [I]. |
| docs/gameplay.md:3418 | 7.5.3 Buying (hero purchases) | I | skipped (other agent: 6.19/7.5/7.4.2) | money [I]. The purchase task targets the nearest own shop where the choice finds |
| docs/gameplay.md:3422 | 7.5.3 Buying (hero purchases) | I | skipped (other agent: 6.19/7.5/7.4.2) | of the order ("Production time") is not modelled: the item arrives when the visit ends [I]. |
| docs/gameplay.md:3445 | 7.5.4 Potions | I | skipped (other agent: 6.19/7.5/7.4.2) | rule on the Mana bounds ([I], `World::drink_mana_potion`, see §6.19). |
| docs/gameplay.md:3473 | 7.5.7 Open questions | I | skipped (other agent: 6.19/7.5/7.4.2) | - [I] Weapons merged by name across decour copies (no conflicting weapon in the install). |
| docs/gameplay.md:3482 | 8. Runtime recordings | unconfirmed | open | - The synced generator is `xRnd::randomizer` (pointer at IAT 0x87d0d0: +0 state, +4 counter); log state and counter at every hook so the draw order can be re... |
| docs/gameplay.md:3675 | 8.2.4 Open questions to answer while recording | unconfirmed | open | REA evidence (8.2): 0x426f90 asm ev_43aefa33aa1d8d100734a58d75a665650cde7b544200397268066aee62d103c3 (0x4270ef `fldz` then `fcomp [esi+ebp*8]`, 0x4270f9 `jp`... |
| docs/gameplay.md:3788 | 8.3.9 Not hookable from here | unconfirmed | open | REA evidence (8.3): 0x427052/0x427056/0x4270e9 (`call eax`, 2 bytes)/0x4270ff in ev_43aefa33aa1d8d100734a58d75a665650cde7b544200397268066aee62d103c3; 0x4c1d9... |
| docs/gameplay.md:3903 | 8.4.3 Hiring and production | I | open | \| 0x57df70 \| queue key, front uid, IsDone result \| PM lag of one quant [I] \| |
| docs/gameplay.md:3916 | 8.4.3 Hiring and production | unconfirmed | open | REA evidence (8.4): GuardPoint 0x56e280 asm ev_f1fb4ecfbda6112e207d70423b5f6000359389a1e2b5b3dbfe0a07e5b2703c8e (0x56e2e3, 0x56e2e5, returns 0x56e3c8/0x56e3d... |
| docs/gameplay.md:4006 | 8.5.3 Treasury, income, death and rewards | I | open | \| upgrade gold \| 0x564720 \| `push 0x82641c` at 0x564722 (5 bytes); present flag set by `call 0x4b0fe0` at 0x564aa3, then `fld [0xacb5c4]` at 0x564aa8 and ... |
| docs/missions.md:94 | 3. Quests (`Game::SC_Quest`) [O] | I | open | one, so it never fails. [I] Under the empty-is-true rule of 0x6664f0 such a |
| docs/missions.md:103 | 4. Terms (conditions) | I | open | \| `Mission start` \| true once the mission runs \| [I] event 0x331e \| |
| docs/missions.md:105 | 4. Terms (conditions) | I | open | \| `Trigger complete {trigger}` \| the trigger is on \| [I] \| |
| docs/missions.md:109 | 4. Terms (conditions) | I | open | \| `Arrival {Observe type ...} {zone} {count}` \| Player unit / Tagged entity / Entity model in the zone, at least `count` \| tagged 0x6faea0 [O]; others [I] \| |
| docs/missions.md:111 | 4. Terms (conditions) | I | open | \| `Building exist {kingdom} {building} {count} {operation} {zone} {completely_built}` \| count of the kingdom's buildings compared with `count` \| [I] \| |
| docs/missions.md:112 | 4. Terms (conditions) | I | open | \| `Tags count`, `Check health`, `Check player gold`, `Counter {type raw}` \| counts compared with `Operation` \| [I] \| |
| docs/missions.md:113 | 4. Terms (conditions) | I | open | \| `Counter {type days} {count} {current}` \| days since first checked + `current` ≥ `count` \| [I] \| |
| docs/missions.md:115 | 4. Terms (conditions) | I | open | \| `Randomization`, `Autolaunch` \| true \| [I] \| |
| docs/play.md:139 | Building, hiring and flags | I | open | ([I]: the helper is a virtual call, 0x43f030); inventions are never |
| docs/play.md:169 | Building, hiring and flags | I | open | those ordered reach `Max count` ([I]), or short of gold. The price is paid |
| docs/play.md:205 | Not yet, or simplified | I | open | prog` on a building without a spawner gives it one ([I]: the rogue houses' |
| docs/render/buildings.md:258 | Open | unconfirmed | open | first quant (scene.dll's notify lists), not read here [unconfirmed]. m2native assumes the steady state |
| docs/render/camera.md:145 | Water reflection camera | unconfirmed | open | (0, 0, 1, −w) assumes the imported `K` is +Z [unconfirmed]. |
| docs/render/camera.md:251 | Settings: engine default → camera.con | unconfirmed | open | `invert_mouse_wheel`, whose initial value was not read [unconfirmed]. app.dll registers |
| docs/render/camera.md:289 | Port | unconfirmed | open | the eye and takes \|eye − dest\|·0.01·`cam_mapShuffleTime` (the time unit [unconfirmed]), |
| docs/render/effects.md:7 | Effects | I | open | not run); [I] marks an inference, [?] an open point. ps.dll (`particle_system`) is left out: |
| docs/render/effects.md:26 | Data | I | open | of land_fx/firefly.def is disabled. Key names are matched case-insensitively [I]. |
| docs/render/effects.md:38 | Data | unconfirmed | open | [I]; absolute names stay. `<name>.ebm` is read if present, else `<name>.dds` [unconfirmed]. |
| docs/render/effects.md:53 | Lifetime (scene FUN_1006aaf0) | I | open | i.e. every spawned fx [I]) and the view walk FUN_1006b340 (through FUN_1006b430) passes. The walk visits the bone's |
| docs/render/effects.md:58 | Lifetime (scene FUN_1006aaf0) | unconfirmed | open | Particles sit in a global pool (40000 [unconfirmed], g_PFMaxParticles) and finish their own |
| docs/render/effects.md:59 | Lifetime (scene FUN_1006aaf0) | I | open | lives after the entity is deleted [I]. When the pool is full a new particle frees a random live |
| docs/render/effects.md:73 | Lifetime (scene FUN_1006aaf0) | unconfirmed | open | not tied to its name with REA [unconfirmed]. |
| docs/render/effects.md:113 | Particle flows | I | open | the tick (position correction; the exact fractions are [I]). An opacity byte from the |
| docs/render/effects.md:142 | Particle flows | I | open | sampled vectors (0x10002680, 0x10002930; `from` 0 when absent [I]). |
| docs/render/effects.md:152 | Particle flows | unconfirmed | open | formulas were not re-read one by one in this audit [unconfirmed]. |
| docs/render/effects.md:168 | Paint | unconfirmed | open | center_axis) times 0.05, UVs inset by half a texel [unconfirmed], strip order (x0,y0) (x0,y1) (x1,y0) |
| docs/render/effects.md:175 | Paint | unconfirmed | open | floor). Default layer: alpha when blend ≥ BLEND, else entity [unconfirmed]. The sprite batch |
| docs/render/effects.md:177 | Paint | I | open | [I]. **shape.skeleton** (0x1000d8f0, Paint 0x1000e1d0) draws one instance of |
| docs/render/effects.md:217 | Sprites and animators (render.dll) | unconfirmed | open | 0x100656fc–0x10065778). The `.ebm` keys and bitmap flag bits were not re-read [unconfirmed]. |
| docs/render/effects.md:228 | Sprite views and decals (scene.dll) | I | open | billboard [I]. Corner = (c·M_anim)·O·W_R + W_T. View |
| docs/render/effects.md:231 | Sprite views and decals (scene.dll) | unconfirmed | open | (s>>8) mod 2^32−1 [unconfirmed]; `asyncstart` bitmaps start at a random phase [unconfirmed]. |
| docs/render/fog.md:19 | Two kinds of map (traced) | unconfirmed | open | 0x4d41f0, starts the block that forces `map_size` 0x100), A8R8G8B8 [unconfirmed] targets |
| docs/render/fog.md:23 | Two kinds of map (traced) | unconfirmed | open | at 0x100d0b52); row 0 is min y [unconfirmed]. It is never saved (FogOfWar's StoreTo |
| docs/render/fog.md:48 | Render map, every frame (traced `render:` 0x1003f120, seen ` | unconfirmed | open | clamp sampling, one pixel shader per direction; horizontal first [unconfirmed]) |
| docs/render/fog.md:155 | FogVisor (traced) | unconfirmed | open | is set and passes a descriptor test (meaning [unconfirmed]). Openers (spells, explore flags) add a disc for about two quants |
| docs/render/fog.md:156 | FogVisor (traced) | unconfirmed | open | (0x3308, eQuantControl::NextQuant) [unconfirmed]. Inferred: `instant` is cleared every |
| docs/render/fog.md:189 | Entities (traced UsingFog 0x59bba0, VisibleByUser 0x59ba70) | unconfirmed | open | Which flexible-flag bits are always_fog_visible and not_fogable [unconfirmed]: the code |
| docs/render/fog.md:219 | Exploring while playing (traced, REA) | unconfirmed | open | and NC_Dda; notify 0x1c runs Explore (0x59b090); 9 (taken to be NC_Quant [unconfirmed]) |
| docs/render/land.md:32 | Land (traced) | unconfirmed | open | [unconfirmed] are not spelled out there. |
| docs/render/land.md:248 | Water (traced, summary; shading in `materials.md`) | unconfirmed | open | re-checked here [unconfirmed]. |
| docs/render/land.md:255 | Sky (traced, summary) | unconfirmed | open | [unconfirmed]: 114 vertices, 224 triangles, an |
| docs/render/materials.md:55 | Frame order and layers (traced) | unconfirmed | open | groundstatic, grounddecal, grounddynamic, alpha, alphazwrite) and the sort orders are [unconfirmed]: their |
| docs/render/materials.md:115 | Materials (traced) | unconfirmed | open | \| blend (0x10065edc) \| `diffuse1` → slot 1 \| twotex_ps \| TWO_TEX; forced opaque with two textures [unconfirmed] \| |
| docs/render/materials.md:116 | Materials (traced) | unconfirmed | open | \| multiply \| `diffuse1`, `modulate2x` → MOD2X \| twotex_ps \| `r_noLightmapMtl` drops MOD2X [unconfirmed]; unused \| |
| docs/render/materials.md:117 | Materials (traced) | unconfirmed | open | \| morph \| `diffuse1`; `.def` `morph.k` → +0x34; prim+0x62 = round(255 - 255·clamp01(k)) [unconfirmed] \| twotex_ps, PS c30 = that/255 (0x1001fae0) \| unuse... |
| docs/render/materials.md:121 | Materials (traced) | unconfirmed | open | \| water (0x100674a4) \| `simple` slot 0, `environment` slot 1, `bumpvolume` slot 2, `color` (DGREEN), `specularpower` (0), `period` (2.0), `reflectionmin` (... |
| docs/render/materials.md:123 | Materials (traced) | unconfirmed | open | \| silhouette, highlight (`features: 0x10038530, 0x10038550` [unconfirmed], not function starts in features-decomp) \| none \| silhouette_ps (TEXTURED, HAZE)... |
| docs/render/materials.md:141 | Shader defines and maths | unconfirmed | open | NAME, eInt → NAME=v, eEnum its text; `@` names are not emitted [unconfirmed]) and a per-pass byte |
| docs/render/materials.md:150 | Shader defines and maths | unconfirmed | open | \| COMPRESSED_NORMAL, UV_FROM_POSITION \| group meshes; decals [unconfirmed] \| |
| docs/render/materials.md:205 | Per-draw constants (traced) | unconfirmed | open | \| c20, c21 \| decal tangent [unconfirmed]; water phase (frac(t/period), 1, 1, 1) \| c30 \| morph \| |
| docs/render/materials.md:234 | Lighting (traced) | unconfirmed | open | [unconfirmed]), 0x10059e70.c (pass 0 PS c1 = ambient × desc +0x54), 0x1003f920.c (desc0, desc1 from desc2 with |
| docs/render/materials.md:235 | Lighting (traced) | unconfirmed | open | h = 0x100a5264; its default 2 [unconfirmed]: the only write, 0x10061170, is an x87 store, |
| docs/render/materials.md:260 | Haze (traced) | unconfirmed | open | 0x10092f50 = 1.0). `r_hazeBoundaryDistance` (0x101b1a3c) 25 is [unconfirmed]: its only write, |
| docs/render/materials.md:285 | Environment presets (`scene:`, traced) | unconfirmed | open | colour, start, end; light direction and colours) and the thunder behaviour are [unconfirmed]: their constructors and |
| docs/render/materials.md:303 | Water reflection (traced; how s5 is filled) | unconfirmed | open | does, reflection camera with bias 0, MSAA off [unconfirmed], user clip plane 0 = the water plane in |
| docs/render/materials.md:324 | Texture sampling and colour space (traced) | unconfirmed | open | sky; water s3 WRAP [unconfirmed]; fog map s10 linear CLAMP without mips. |
| docs/render/materials.md:326 | Texture sampling and colour space (traced) | unconfirmed | open | brightness and contrast go through SetDeviceGammaRamp [unconfirmed]. Use non-sRGB formats to match. |
| docs/render/materials.md:338 | Glow, bloom and fog of war (traced) | unconfirmed | open | `r_bloomScale` 4 are [unconfirmed]. |
| docs/render/shadows.md:62 | Types and defaults (traced) | unconfirmed | open | exported is not checked [unconfirmed]; render-decomp has no users of either. |
| docs/render/shadows.md:70 | Frame flow (traced) | unconfirmed | open | test, bias 1.0, WATER_REFLECTION only [unconfirmed]) is enabled (0x100474a0: type > 0 and the |
| docs/render/shadows.md:71 | Frame flow (traced) | unconfirmed | open | L_SHADOW operation's byte +4 clear; that 0x10046540 is gated by it is [unconfirmed], both are |
| docs/render/shadows.md:74 | Frame flow (traced) | unconfirmed | open | [unconfirmed], class id 0x100a5b20), which compiles `shadow/sm` with OPAQUE, SMOOTH, |
| docs/render/shadows.md:93 | Light camera (traced) | unconfirmed | open | light camera 0x100a5868 keeps the constructor's fov 0 is [unconfirmed] (its construction is |
| docs/render/shadows.md:135 | Map and caster pass (traced) | unconfirmed | open | [unconfirmed]), c88 = texel-length matrix. Cull per primitive as in the main pass; the |
| docs/render/shadows.md:166 | Casters and receivers (traced) | unconfirmed | open | [unconfirmed]. |
| docs/saves.md:193 | 4. Mission list | I | open | m2 (`missions.rs`, `dialogs.rs`): the same scan, sorted [I], then the shop |
| docs/saves.md:232 | 5. Campaigns | I | open | done on reaching the map. A won level counts as bronze [I]; medals by |
| docs/simulation.md:28 | 1.1 Model | I | open | - **Determinism [I].** The deterministic simulation is a function of: |
| docs/simulation.md:57 | 1.3 Host frame: `Game::Application::Working` 0x403660 [O] | I | open | Consequences of the truncation [I]: |
| docs/simulation.md:149 | 1.7 Speed stack [O] | I | open | - **Quantization [I].** At low frame times the speed setting is quantized: `ms*speed < 1` clamps to 1. For example, 0.2x at 3 ms frames runs at 0.33x. |
| docs/simulation.md:200 | 1.9 Event routing and per-quant order [O] | I | open | 3. Other global registrants in creation order: `xSceneControl::eSelectionEntity`, `eCameraShaker`, `M2Fogmap`, `AnimPage`, `FogOfWarOpener`, `SpellCastContro... |
| docs/simulation.md:359 | 1.15 Multiplayer lockstep (server-authoritative; 1 turn = 1  | I | open | **Effective MP step [I]:** between 7 and 70 ms, identical on all peers. `speedScale` stays 1.0 because `BeginSpeed` is gated in MP. The q-1 time quirk still ... |
| docs/simulation.md:364 | 1.16 Open tick questions | I | open | - [U] The runtime x87 precision control word (PC53 is [I]). |
| docs/simulation.md:487 | 2.4 PathHandle state machine [O] | I | open | [I] As a result, turning in place happens almost only at path start and after repaths. |
| docs/simulation.md:664 | 3.3 Obstacles [O] | I | open | - [I] The effective cost multiplier inside emitted terrain is `2 + T + S`, versus 1 on plain ground. Shipped values: 3.25 at 28-34°, 3.5 for shallow water. |
| docs/simulation.md:699 | 3.5 Dynamic updates [O] | unconfirmed | open | the real game; **[unconfirmed]** = inferred, not seen. |
| docs/simulation.md:754 | 3.5 Dynamic updates [O] | unconfirmed | open | - [unconfirmed] The block range of an **actor's** polygon zone comes from the |
| docs/simulation.md:798 | 3.5 Dynamic updates [O] | I | open | - [I] Buildings in the port are raised at spawn; a quanted building in |
| docs/simulation.md:812 | 3.5 Dynamic updates [O] | unconfirmed | open | next quant, not at the next query: **[unconfirmed]** timing, the same |
| docs/simulation.md:814 | 3.5 Dynamic updates [O] | unconfirmed | open | building's facing as `pos + x*fwd + y*side` [unconfirmed]. The edited |
| docs/simulation.md:822 | 3.6 Queries [O] | I | open | - Otherwise `GetFullPath`: the network if `slot >= 0`, else the eGrider grid (unused with shipped data [I]). |
| docs/simulation.md:972 | 4.1 RPG stats [O] | I | open | - **Tunable:** `m2LevelUpSpeed` is 1.0 in code; the shipped `m2gameconst.con` sets 6 ([I] how the `.con` is applied). |
| docs/simulation.md:1051 | 4.5 Execute, selection, ActionManager, Attacker [O] | I | open | - [I] There is no fixed attack interval: cadence is animation timing plus AI latency. |
| docs/simulation.md:1127 | 4.10 Port in the playable game (`crates/m2/src/world/fight.r | I | open | zero [I]), Level (def `Level` block), perks, per-action cooldowns, the swing in |
| docs/simulation.md:1147 | 4.11 Open combat questions | I | open | - [I] Target choice in the port is the nearest attackable enemy, not the allure order. |
| docs/simulation.md:1151 | 4.11 Open combat questions | unconfirmed | open | - [unconfirmed] The ruin's look for its 6 s (section 4.8a); the port shows the fallen pieces. |
| docs/simulation.md:1167 | 5.1 Clock and order | I | open | - [I] Per-quant order, from observed bucket and notify order: |
| docs/simulation.md:1200 | 5.3 `eStateAnimator` [O] | I | open | - [I] **End timing:** at a constant step `s = fps*dt*speed`, the end is detected on tick `floor(L/s) + 1` after start. |
| docs/simulation.md:1241 | 5.7 eFsm core [O] | I | open | - [I] The gated FootMover re-sends `'move'` every tick, which can cut `pose_to_*` blends short. |
| docs/simulation.md:1254 | 6. Per-quant order summary | I | open | Order inside one `NextQuant`. [O] except where marked [I]. |
| docs/simulation.md:1267 | 6. Per-quant order summary | I | open | 6. **NC 9 to all quantables**: Behaviour (AI cadence), FootMover (locomotion), AnimationsFSM (FSM, events, deferred requests), ActionManager watchdog, Missil... |
| docs/simulation.md:1308 | 7. Implementation plan for the `m2-sim` crate | I | open | - Segment clipping (start with an [I] inside-removal, behind a flag). |
| docs/ui.md:29 | Where the interface lives | unconfirmed | open | [unconfirmed]. (The exe itself also links `xUi` classes, such as |
| docs/ui.md:158 | Layout | unconfirmed | open | borders grow it (inferred from the property names) [unconfirmed]. |
| docs/ui.md:227 | Drawing | unconfirmed | open | of a paragraph"; that is inferred [unconfirmed]. |
| docs/ui.md:364 | Dynamic menus: the action panel | I | open | ([I] CheckRecruitAction: 0x602860 finds and prices a commodity of the |
| docs/video.md:70 | What ships | unconfirmed | open | Campaign::Load is not shown by REA names [unconfirmed]. |
| docs/video.md:100 | rk_theora.dll | unconfirmed | open | - a gamma setter the game never calls [unconfirmed] |
| docs/video.md:126 | rk_theora.dll | unconfirmed | open | function behind a dispatch table and was not traced [unconfirmed]. |
| docs/video.md:221 | Picture | unconfirmed | open | which the game does not do [unconfirmed]. Both are created in 0x1000f560. |
| docs/video.md:280 | Sound | unconfirmed | open | checked against the control word [unconfirmed]. |
| docs/video.md:315 | Timing | unconfirmed | open | there without advancing it is libtheora 1.0 behaviour [unconfirmed]. |
| docs/video.md:445 | VideoPlayList | unconfirmed | open | to 0xac0600 and 0xac0630 here [unconfirmed]. |
| docs/video.md:598 | Not done | unconfirmed | open | REA does not even find a procedure there [unconfirmed]. |
