# Simulation

How the Majesty 2 (Ino-Co GEM engine, MSVC8 x86) simulation advances, per subsystem: tick, movement, pathfinding, combat and animation timing. Every statement below survived an adversarial verification pass against the shipped binaries. Refuted claims were dropped and corrected values replaced the originals.

## Conventions

- **[O] observed:** seen in disassembly or shipped data, with an address given. **[I] inferred:** follows from observed code but was not seen directly or run. **[U] unknown:** not determined.
- Addresses with no module prefix are in `Majesty2.exe` (image base 0x400000, no symbols). Others are prefixed `scene`, `app`, `base`, `gembase`, `geometry`, `render` or `Multiplayer`.
- `pf.dll` is the **xParticleFlow** particle system, not a pathfinder. All unit pathing is `xPather` in `scene.dll` [O].
- **Numerics.** The x87 FPU evaluates intermediates in extended precision and stores to f32 at `fstp dword`. Float-to-int conversion always truncates toward zero (`_ftol2`/`_ftol2_sse`, or `fistp` with RC=chop) [O exe 0x7f3840, scene 0x1010ebc0, Multiplayer 0x10067d00]. To be faithful, evaluate in f64 and round to f32 exactly where the engine stores.
- **"Notify" vs "event".** A notify (`eNotify`) is sent to one entity's extenders. An event (`eEvent`) goes through the global or scene router.

---

## 1. Tick (main loop, clock, speed, pause, ordering)

> **Checked against the running game.** 1,000 quants recorded on single_01 (`tools/oracle`, `crates/m2-sim/tests/oracle_tick.json`) match `m2_sim::clock` exactly, including the 33 ms to 32 ms x87 quirk.

### 1.1 Model

- **Timestep [O].** The simulation uses a variable timestep in integer milliseconds. Each rendered frame runs at most one quant (`NextQuant`). There is no accumulator and no catch-up loop.
  - `app` `eApplication::Run` 0x10013730 calls `Init` (vt+0x20), loops while `Working` (vt+0x24) returns true, then calls `Done` (vt+0x28).
  - The `Game::Application` vtable is 0x88025c: `Init` 0x403ea0, `Working` 0x403660, `Done` 0x4038f0, `Quant` 0x403560. It does not override `RenderScreen` (`app` 0x100149b0).
- **Clock globals [O].** Systems never receive dt as a parameter. They read three globals:
  - `eQuantImpl::current`: u32 game ms (exe IAT 0x87d090, 129 references).
  - `eQuantImpl::delta`: f32 seconds (IAT 0x87d0c8, 52 references; gembase data init 0.001 at 0x1001d6d0).
  - `eQuantImpl::inside`: bool.
- **Determinism [I].** The deterministic simulation is a function of:
  - the sequence of per-frame quant lengths,
  - speed and pause events,
  - user actions keyed by turn,
  - the order of synced RNG draws.

### 1.2 Host clock (base.dll) [O]

- `Current()` = `rdtsc` (0x10002ec0). It is calibrated against QPC over at least 100 ms, with `Sleep(100)` and retry if shorter (`EndInit` 0x10011330). The result is `tickPerMSec` at 0x1001e208.
- `ToMs(t) = f32(t*10000/tpm) * 1e-4f` (0x10002f40).
- `ToSecond(t) = f32(t*100000/tpm) * 1e-8f` (0x10002f00).
- `FromSecond(s) = trunc0(f32(s*1000f)) as i64 * tpm` (0x10002f80). It has whole-millisecond granularity.

### 1.3 Host frame: `Game::Application::Working` 0x403660 [O]

1. If the quit flag at `this+0x14` is set, return false.
2. KickScreenSaver; pump messages; send event 0x13 (window focus).
3. `xUi::Update`, `xHid::Update`, `xConsole::Update`.
4. Read `t0 = Current()`, then `elapsed = Current() - last`. The statics are at 0xa0e820/24 with guard 0xa0e828; on the first frame `last = Current()`.
5. If `elapsed != 0`, call `eScheduler::CheckUp(elapsed)`.
6. `ms = clamp(trunc(ToMs(elapsed)), 1, 100)`, clamped at 0x403790/0x403798.
7. Call `this->Quant(ms)` (vt+0x2c at 0x4037d4).
8. Set `last = t0`. The fraction of a millisecond is discarded and never carried.
9. Run a debug MP sync-dump ring (0x403490). It is active only with debug bytes 0xa0e818/0x9af21e set, a scene present and MP initialised.
10. Render, gated by window state (helpers 0x405290, 0x4052c0).
11. Start the io cache thread once.

There is no `Sleep` in this override; the base `Working` 0x10013b70 does call `Sleep(3)`. `pro_sleepRender` (`app` 0x10031df0, default 0) is a busy-wait measured from after `Present`, so it is not a frame cap. `r_waitForRenderDone` (0x10031e20) optionally waits on a render-done query.

Consequences of the truncation [I]:
- At 60 Hz only 16 of every 16.67 ms are simulated, about 0.96x real time.
- Frames longer than 70 ms (below about 14 fps) lose time.

### 1.4 `Game::Application::Quant(ms)` 0x403560 [O]

```
q = Multiplayer::Update(ms, real_dt /*this+0x8c, Init sets 0.02*/)  // SP: returns ms unchanged
if q <= 0 { return }                    // MP stall: whole tick skipped (0x403587)
if this+0x90 == 0 { this+0x90 = Current() }
q = min(q, 70)                          // cmp edi,0x46 at 0x4035ad
if scene && Paused() { scene.E_Get("sound")->Quant() }   // helper 0x4030c0
app::eApplication::Quant(q)             // 0x10013a40
send(0x6ad000, f32(q*0.001f))           // the only sender of 0x6ad000
now = Current(); if !Paused { real_dt = ToSecond(now - this+0x90) }; this+0x90 = now
```

### 1.5 `app` `eApplication::Quant(q)` 0x10013a40 [O]

```
qc = SE_Find(eQuantControl)            // None when there is no scene
if qc { qc.DeltaQuants(q) }
xUi::Update()                          // second UI update this frame
if qc { qc.InsideQuantPush(true) }     // synced RNG + default FPU control word
send(0x3309, &q)                       // every frame, even when paused
send(0x2722, &q)                       // sound tick, every frame
if qc { if !qc.Paused() { qc.NextQuant() }; qc.InsideQuantPop() }
if xSceneControl::Current() { UpdateCamera(false) }
```

- Simulation reads `current` as the **start-of-tick** value, because `NextQuant` advances it afterwards in the same call.
- Events 0x3309 and 0x2722 run inside the synced context, but only when a scene exists.

### 1.6 `eQuantControl` (per-scene extender) [O]

**Layout:**

| Offset | Field |
|---|---|
| +0x10 | inside-quant `vector<bool>` stack |
| +0x24 | vector of 16-byte speed entries `{target, rate, steps, id}` |
| +0x34 | `std::set` of pause ids (size at +0x3c) |
| +0x40 | time (u32 ms) |
| +0x44 | `speedScale` = 1.0 |
| +0x48 | `quantMs` = 1 |

- The ctor 0x100ca010 ends with `QuantReset` 0x100c9ab0: time = current = 0, and for every `eQuantCounter` it copies +4 into +8.
- `QuantInfo` = {0,0}, so the extender buckets never quant it; only `app Quant` drives it.

**`DeltaQuants(ms)`** (`scene` 0x100c9a40):

```
q = clamp(trunc(ms as f64 * speedScale as f64), 1, 1000); this+0x48 = q
delta = f32(q as f64 * f32(0.001) as f64)      // 0.001f = 0x3A83126F; exact product, one f32 rounding
```

It uses the **current ramped** `speedScale` (+0x44), not `Speed()`.

**`NextQuant`** (`scene` 0x100c9de0):

```
SpeedUpdate()
time += trunc_chop(delta * 1000.0f)            // fistp with RC|=0xc00
current = time
send(0x3308)                                   // payload pointer is junk: handlers must not read it
```

**Time-advance quirk.**
- [O numerics] In 53- or 64-bit x87 precision, `trunc(f32(q*0.001f)*1000) == q-1` for q in {33, 66, 132, 147, 257, 264, 294, 505, 514, 528, 551, 565, 588}. At 24-bit precision there is no mismatch.
- [I, strong static evidence] The engine runs at 53-bit precision during quants:
  - The CRT sets PC53 (`_controlfp_s(0x10000,0x30000)` at 0x7f3d64).
  - `render.dll` creates the device with `D3DCREATE_FPU_PRESERVE` (0x10056e83), after `eApplication::Init` captures the control word (`xFpu::Init`, base 0x1000f7e0, stored at 0x1001e9d0).
  - `xFpu::SetDefaultState` (0x1000f7c0) runs on every transition of the inside-quant stack to true.
  - So a 33 ms quant has `delta = 0.033` but advances game time by 32 ms. The control word was never read at runtime.

### 1.7 Speed stack [O]

- **`BeginSpeed(id, target, steps)`** (0x100ca110):
  - No-op if `xScene::eState::Multiplayer()` (byte 0x101b1822 = state 0x101b181c +6).
  - Otherwise find or push the entry for `id` and set target and steps.
  - If paused, `speedScale = target` immediately.
  - If the entry is the back of the stack, call `SpeedCalculate`.
- **`SpeedCalculate`** (0x100c9b80): `back.rate = (back.target - speedScale) / back.steps`, then event 0x32f4.
- **`EndSpeed(id)`** (0x100c9f90): if `id` is the back, pop it and call `SpeedCalculate`; otherwise erase the entry. An empty stack keeps the last `speedScale`.
- **`Speed()`** (0x100c9af0) = `back.target`, or 1.0 if the stack is empty.
- `ResetSpeed` (0x100ca2a0) has no callers anywhere.
- **`SpeedUpdate`** (0x100c9bd0), called once per unpaused quant before the time advance:
  - Returns if paused, if the stack is empty, or if `|s - target| <= 1e-5`.
  - Otherwise `s += rate`, clamped to the target in the direction of `rate` (thresholds ±1e-5).
  - Sends event 0x32f5. When the target is reached it calls 0x100c9a00, which sends event 0x32f4.
  - `steps` is a number of quants.
- **Latency [I from O order].** `DeltaQuants` runs before `NextQuant`/`SpeedUpdate`, so a speed change is first used on the next frame. If paused, it applies immediately.
- **Quantization [I].** At low frame times the speed setting is quantized: `ms*speed < 1` clamps to 1. For example, 0.2x at 3 ms frames runs at 0.33x.
- **The simulation is not speed-invariant [O].** With `m2AIFix1` (byte 0xabee0c, default 1; static init 0x85dd40), the AI Behaviour period is `trunc(Speed() * 0.1 * 1000)` game ms (`m2Behaviour_UpdatePeriod` 0.1 at 0xabed1c). See section 1.12.
- `gembase` `eQuantSpeeds` (3.6/1.8/1.0/0.5/0.3) is unused: no module imports it [O].

### 1.8 Pause [O]

- Pause is a set of owner ids; `Paused()` = the set is non-empty (0x1009da60).
- `BeginPause(id)` (0x100c9e50) sends event 0x331b(true) on the empty-to-non-empty transition.
- `EndPause(id)` (0x100c9b20) sends event 0x331b(false) only if it erased an id and the set became empty.
- **While paused:**
  - `DeltaQuants` still runs.
  - Events 0x3309 and 0x2722 still fire.
  - There is no time advance, no ramp and no scene quant.
  - Only the `"sound"` scene extender is quanted directly.
- **Owners of pause ids:**
  - `GameSpeedSwitcher` (zero-speed pause and user toggle via `ToggleGamePauseAction`, vtable 0x8a1a30).
  - The `GamePauser` mixin on modal windows (vtable 0x8893d4; no-op in MP).
  - The MP GameClient.

**UI speeds [O]** (`game_window.xml` `COUNTER_game_speed`): 0.2x, 0.5x, 1x, 2x, 5x. `GameSpeedSwitcher` (vtable 0x8a9378) fields:

| Offset | Field |
|---|---|
| +4 | user pause |
| +5 | zero-speed pause |
| +6 | reset armed |
| +8 | script speed (init -1.0) |

- **`OnCounterChanged`** (0x5cb920):
  - Value below 1e-5: `BeginPause(sw)`.
  - Otherwise: `EndPause(sw)` (unless the user pause is set), then `BeginSpeed(sw, v, 1.0)`.
- **`SetSpeed`** (0x5cb880) is called by scripts only for s > 0 (callers 0x551d70, 0x6e7b50, 0x6e7eb0).
- **`Reset`** (0x5cb3c0) runs on event 0x3302 from `eScene::Destroy`: when armed and not in MP, it calls `EndPause` and `EndSpeed`.
- [U] Whether the XML default `0.2x` is applied at start.

### 1.9 Event routing and per-quant order [O]

**`eEventRouter`** (`base` `Process` 0x10012750) keeps a map from event id to a handler vector.
- It dispatches over a count captured at entry and skips null slots.
- It compacts the vector (stable) only at depth 1 and only if a null was seen.
- It then **recurses into child routers**.
- `Add` appends if the handler is absent. `Remove` nulls the slot, so re-adding later appends at the end.
- The scene router (`eScene::the+0x10`) is a child of the global router (`AddRouter` at `scene` 0x1009cbe7).
- `xScene::eEventable` objects (`eScene`, scene extenders) use the scene router. `Game::` and `app.dll` classes use the global router.

**Order of 0x3308 handlers inside one `NextQuant`:**

1. `Game::Application`, registered at 0x4043f5, runs `Multiplayer::UpdateInQuant`.
   - In MP it executes and frees the queued user actions keyed -1, then those keyed by the current turn.
   - In SP it does nothing; SP actions execute immediately in UI context (`Multiplayer` 0x1000af80 → 0x100208d0).
2. `Game::InfrequentQuantManager` game-time sections. The ctor 0x48f570 is called at 0x4049db, later in the same straight-line `Init`.
3. Other global registrants in creation order: `xSceneControl::eSelectionEntity`, `eCameraShaker`, `M2Fogmap`, `AnimPage`, `FogOfWarOpener`, `SpellCastControl`, `MagicPanel`. [I] Their relative order.
4. The scene router's `eScene` handler (`HandleEvent` 0x1009d390):
   - Requants the UID managers at +0x4cc/+0x4e0 (requant when the counter exceeds 0x3FFFFFFF).
   - Then runs `eScene::Quant` (section 1.10).

### 1.10 Scene quant `eScene::Quant` 0x1009d110 [O]

```
bucket(1); entities(NC_QuantBefore = 8); bucket(2); entities(NC_Quant = 9); bucket(3)
if pending_deletes { PurgeDeletes() }
0x1009dde0(this+0x4f4)          // [U] tail
```

- **`bucket(k)`** (0x100ce7f0) calls `ext->Quant()` (vt+0x24, no arguments) for `i < n`, with `n` captured before the loop. There is no null check.
- **`UpdateQuantables`** (0x100cec80):
  - Rebuilds the buckets from each extender's `QuantInfo()` = {order, priority}; order 0 is never quanted.
  - Sorts each bucket with `pred(a,b) = a.prio > b.prio`, i.e. **descending priority**: priority 0 runs before -1.
  - With 32 or fewer entries the sort is an insertion sort, which is stable (registration order for ties). Above 32 entries the introsort is unstable.
- **`entities(id)`** captures the count, skips nulls, and sends notify `{sender 0, id}` to each quantable entity.

**`QuantInfo` values [O]:**

| {order, priority} | Extenders |
|---|---|
| {1,0} (0x542830) | 35 Game classes, including BuildingConstructor, FogManager, HealthManager, KingdomAI, ProductionManager, GraveManager, DaysCounter, PopulationManager, UnitsObserver, Magic::Wands, Sound::AskManager, AI::PartsObserver, Randomizer::RandomizationManager, ScreenFader, TagsCollection; plus `xHelper::eEvents` |
| {1,-1} | Inventions, SpawnProgramCollection, Utility::MainTimersStorage, `xHelper::eTriggers`, **`xBone::eAnimationSystems`** (bone animation) |
| {2,0} | AI::FootFXRender |
| {2,-1} | Quests |
| {3,0} | Ui::SceneBars, Sound::SceneValidListenerInstantSnd, xRender::HiListener, xView::eActiveLights, Game::FogOfWar (via `xFog::eFog::QuantInfo` 0x100ce3b0) |
| {0,0} (not quanted) | default (0x1000e480), M2CursorLoader, M2FlagViewPainter, eQuantControl, base eQuantDistributor |

### 1.11 Entity notifications and quantables [O]

- **`eNotify::Send`** (0x1005a840 → walker 0x1005a6e0):
  - Copies the per-entity, per-notify list of `{u8 ext index, u8 flags}`.
  - Skips entries with `flags&1`, null extenders and the sender.
  - Calls `OnNotify` (vt+0x24) and stops when the notify id has bit 31 set (handled). Removals are deferred.
  - `NotifyFirst`/`Before`/`After` (0x10059cd0/0x10059d20/0x10059d70) reorder the list.
- **Quantable state** (`UpdateQuantUsage` 0x10003db0):
  - Bit 13 of `entity+0xb4` forces not-quantable.
  - Otherwise the mode is bits 17-18: 1 = always, 2 = never, 0 or 3 = automatic (quantable if some extender has an NC 9 entry with flags == 0).
  - On a change of bit 16 it sends event 0x32e8 (the scene adds or removes the entity) and notify 0xa.

### 1.12 Timers and infrequent work [O]

**Timer helpers:**
- One-shot `set(secs)` (0x420760): `d = current + trunc(secs*1000)`.
- Random start (0x48f6d0): `d = current + trunc(r24*p*2^-24*1000)`, drawing from the current (synced) RNG.
- **Periodic** (0x48f760):
  - If `d == 0`: random start, fire immediately.
  - Else if `current >= d`: `d += trunc(p*1000)` from the old deadline (at most one fire per call, no catch-up) and fire.
- HR variant (0x48f920) uses `Current()`/`FromSecond` and the std RNG.

**`Game::InfrequentQuantManager`** (vtable 0x88b0b4, stored at `App+0x58`):
- It keeps two section lists:
  - game-time, ticked on 0x3308, so only unpaused quants;
  - real-time, ticked on 0x3309, so every frame.
- **`Subscribe(sub, interval, rt)`** (0x48f450) reuses a section with `|interval-x| < 1e-6` and `0 < count < 16`.
- **Each tick:** delete sections with count 0, then fire due sections. Subscribers are called in **reverse** array order.
- **Event 0x3305**, sent by `eScene::Init` 0x1009d721 inside the synced context, sets every section's game-ms deadline to `current` in both lists. It does not reset HR deadlines.
- **Game-time subscribers:**
  - `AI::Vision::Sensor` every 0.5 s (0x52a9b0).
  - `KeepPopulation` every 1.5 s (0x53e780/0x53e700).
  - [O] `Game::Upgrades` every 0.5 s (0x53bcf0/0x53be00 call `Subscribe(this+0x18, [0x880130] = 0.5, rt 0)` 0x48f450 on the manager from 0x48ee60; MCP procedure_assembly ev_04e463a37425bf231af4a4da0dbb6f3625b075da7554f95d8c78f8b58726b47d).
- **Real-time subscribers:** UI only.

**AI Behaviour cadence** (0x4b68a0, from `Behaviour::OnNotify` 0x4b6980 on NC 9, only when the owner is valid and `scene+0x504` GameMode is set):
- **First quant:** `d44 = set(s)` with one synced draw (0x4b6aac-0x4b6b13): `p = UpdatePeriod*4`, `s = f32(((p - -p)*r24*c - p*0.9f) + p*1.5)`, `c` = f32 5.3644179e-08 (0x88d7c8), `0.9f` = f32 0.9 (0x88ba54), in that x87 order. About `0.24 + 0.72*u01()`, but that shortcut is a millisecond off for 149 of the 2^24 draws (r24 = 0 gives 240 ms, not 239). The quant does not stop there.
- **Every quant, after that:** the elixir periodic timer `+0x48` (`m2Behaviour_UseElixirPeriod` 0xabed7c, 10.0 s) is polled, and its first poll draws; then the cadence runs in the same quant.
- **Cadence:** proceed only if forced (`+0x31`), or `d44 != 0 && current >= d44`.
- **Always draw** one synced LCG value: `u = (s>>8)*2^-24`. Continue only if `u <= m2Behavoiur_UpdateFrequency` (0xabed4c, default 1.0). With the default the gate always passes, but the draw is still consumed.
- On pass: update, then `d44 = current + trunc((AIFix1 ? Speed() : 1.0) * 0.1 * 1000)`, `Speed()` being the scene's game speed (`eQuantControl::Speed`), not the unit's.
- The full quant (alive, game-mode and lock gates, the strategy start before the first draw, the GuardTower part) is in docs/gameplay.md, section 3.
- Other statics: `m2Behaviour_HeroAskPeriod` 30.0, `Behaviour_SafetyTimer` 5.0.

### 1.13 RNG and FPU context [O]

- **`InsideQuantChanged`** (`scene` 0x100c9d80), on a change of the stack top:
  - top == true: `xRnd::randomizer = &synced` and `xFpu::SetDefaultState()`;
  - otherwise `randomizer = &std`.
- `RenderScreen` pushes `false` around rendering, so render uses the std RNG.
- **LCG** (gembase 0x100023b0; globals: randomizer 0x1001d6c4, std 0x1001dc0c, synced 0x1001dc14):
  - `s = s*0x7FF8A3ED + 0x2AA01D31` (u32 wrap); `counter(+4) += 1`; `r24 = s >> 8`.
  - Inline uses take `u01 = r24 * 2^-24`.
  - `eRandomParameter::Value = base + ((r24 - 2^23) + 0.5) * spread * 2^-23` (or `base` if spread == 0).
- **Known synced consumers:**
  - Behaviour gate and first deadline.
  - Infrequent game-section random phase.
  - `RandomParameter`.
  - Weighted `AnimName` pick (section 5.6).
  - Knockback force (section 4.7).
  - The pathing BSP build (section 3.4).
  - `scene` 0x100ee4c0 (random point in a disc, 2 draws).
  - Pathing escape points.
- [U] Whether any 0x3309 or 0x2722 handler draws from the synced RNG. Those handlers run every frame, including paused frames.

### 1.14 Save, load and priming [O]

- **`Store`** (`scene` 0x100c9ce0) runs only in GameMode.
  - Writes `'quant'` = time (u32).
  - Writes `'speed'` only if a speed entry with `id == eQuantControl` exists; only `Load` creates one, so the UI switcher's speed is never saved.
- **`Load`** (0x100ca1a0): `time = current = 'quant'`, then `BeginSpeed(self, speed, 20.0)` (a 20-quant ramp; no-op in MP). It does not touch the pause set, the speed stack, delta or +0x48.
- **Priming quant** after loading (`Game::DefaultSceneLoad` 0x412990 and `Game::SyncRestoreSceneLoad` 0x412a50, flag 0x20):
  - A dead store `delta = 0.05` is followed by `DeltaQuants(10)`, so delta = `clamp(trunc(10*speedScale),1,1000)*0.001`.
  - `eManager::Process` (0x100bf6f1) sets `scene+0x504 = 1` (calling `scene` vt+0x20 if it was not 1).
  - It then runs `InsideQuantPush(true)`, `NextQuant()` (even if paused), event 0x3309 (junk payload) and `InsideQuantPop()`. No 0x2722 or 0x6ad000 is sent.

### 1.15 Multiplayer lockstep (server-authoritative; 1 turn = 1 quant) [O]

**Console statics** (`Multiplayer` 0x1006d960-0x1006da50):

| Variable | Default |
|---|---|
| `m2TimeBetweenQuantReports` | 0.1 |
| `m2QuantSmoothFactor` | 0.015 |
| `m2TimeBetweenQuantCommands` | 0.05 |
| `m2MaxTimeDiffereceBetweenClients` | 2.5 |

**Client update, per frame** (0x10007fd0):
- **Stats** (0x10007a40) are a block average, not a sliding window:
  ```
  max = max(max, dt)
  if cnt >= 15 { avg = (sum - max)/(cnt - 1); sum = avg; cnt = 1; max = 0 }
  sum += dt; cnt += 1
  ```
  The seeds are cnt 12, sum 0.24, avg 0.02.
- **Every 0.1 s** it sends msg 0x14 `{turn N, clamp(avg, 0.0075, 0.2), stall ratio}`. The stall accounting resets every 7 s.
- If the server pause (+0x14, msg 0x17) or lag wait (+0x15, msg 0x20) flag is set: `BeginPause(client)` and return.
- **Interval smoothing:** `ival += (target_ival - ival)*0.015`.
- **Deque** of (turn, quant):
  - error if `front.turn < N`;
  - `quant = front.q` if `quant == 0` or `front.turn == N`;
  - pop when `front.turn == N`.
- **Advance** if the deque is non-empty, `quant != 0` and `now - last >= ival`:
  - `EndPause`, `N += 1`.
  - Every 30 turns send msg 0x16 `{synced RNG draw counter (not the state), scene CRC}`.
- **Otherwise:** run the 2.5 s timeout check (event 0x6c56c9) and `BeginPause`.
- **Return value:** 1 if `quant == 0`, else `min(trunc(quant*1000), 200)`.

**Client receive, msg 0x0E** (0x10008540):
- `rx = now`; `target_ival = info_ms * 0.001`.
- If `N <= turn`, push (turn, quant) and register the actions for that turn. Otherwise the decoded actions leak.

**Server issue, every 0.05 s while not paused** (0x10009f00 → 0x10009930):
- `ref` = the client with the minimum n; ties go to the larger ft.
- Latency adaptation is always on after the first report:
  ```
  lat = maxStall > 0.04 ? min(lat + 0.005, 0.4) : lat - 0.003
  lat = max(lat, -1)
  ```
- Target turn:
  ```
  T = min(trunc(maxN + (((lat + 0.05) + 1.0) + maxFT)/minFT), last + 10)
  ```
- If `T > last`: send to each client msg 0x0E `{info = ref ? 0 : trunc(budget/(T - n_i)*650), actions, T, ref.ft}`, with `budget = (T - ref.n)*ref.ft`.
- Lag: a client lags if `(n_i - ref.n)*maxFT > 2.5`, or if another client has been silent for more than 2.5 s. Msg 0x20 is sent only after the state has persisted 3.5 s.
- The server starts paused. Its first update sends msg 0x18, which clients echo.
- On msg 0x17 (pause) the server sets its paused flag, issues once more if pausing, and forwards 0x17 to all clients.

**Effective MP step [I]:** between 7 and 70 ms, identical on all peers. `speedScale` stays 1.0 because `BeginSpeed` is gated in MP. The q-1 time quirk still applies.

### 1.16 Open tick questions

- [U] The `eScene::Quant` tail 0x1009dde0.
- [U] The runtime x87 precision control word (PC53 is [I]).
- [U] The relative order of the later global 0x3308 registrants.
- [U] Synced-RNG use in 0x3309/0x2722 handlers.
- [U] The consumers of 0x6ad000.
- [U] `eQuantCounter`'s purpose.

---

## 2. Movement (`Game::AI::FootMover`, `PathHandle`, `xLocomotion`)

### 2.1 Definition and instance [O]

- Factory 0x4ed040 allocates 0x9c bytes; ctor 0x4eca80; base `eIMover` ctor 0x421530.

| Offset | Field |
|---|---|
| +0x14 | owner |
| +0x1c | `eProfile*` (null) |
| +0x20 | avoid participant = 1 |
| +0x24/25/26 | bytes 1/0/0 [U meaning] |
| +0x28 | UID manager (10 slots) |
| +0x48 | handle vector |
| +0x58 | `speed[3]` = 1.0 |
| +0x64 | `angleSpeed` = 45.0 deg/s |
| +0x68 | rMin |
| +0x6c | R |
| +0x70 | `stepLength` = 1.0 |
| +0x74 | `curSpeed`: **not initialised until NC_Spawn** |
| +0x78 | mode |
| +0x7c | FootAnimFoot |
| +0x90 | isMoving |
| +0x91 | disabled (`freezed`) |
| +0x94 | footfx |

- **Speed mode enum** (table 0xac4f6c): WALK=0, RUN=1, SLOW=2. Example: guard `.def` `{speed 2.5 3.0 1.5}{angleSpeed 300}{stepLength 2}`.
- **Effective speed:** `curSpeed = speed[mode] * SpeedProperty.factor` (0x4ebd30). The factor is 1.0 when the entity has no `.speed_property`; there is no bounds check on mode. It is recomputed by `SetSpeedMode` (vt26 0x4eb440), `NC_Spawn` and every Apply/RemoveSpeedFactor. The SDL `movemode` load and the DDA load do **not** recompute it.
- **Mode policy.** Only 5 call sites set a mode:
  - RUN at 0x4b3dd6 and 0x4b63a8, each after StopAll (FIGHT/PANIC [I labels]).
  - WALK at 0x4b3ec5 (after StopAll), 0x4b3582 and 0x4b35f2.
  - No code selects SLOW.
- **Turning radii** (0x4eb460; no guard for `angleSpeed >= 360`):
  ```
  R = stepLength / (2 sin(angleSpeed * 0.008726646))
  rMin = 0.25 R
  ```
  Defaults give (0.3266407, 1.3065630); the guard gives (0.5, 2.0). Radii are recomputed on DDA load and on `NC_Spawn` only, not on savegame load. `stepLength` is used **only** here: it never affects movement speed or animation rate.
- **No acceleration [O].** Motion starts and stops at full `curSpeed`.

### 2.2 Speed buffs [O]

- **`SpeedProperty`** (`speed_property`, factory 0x4eb050) fields: `+8 isMoving`, `+0xc factor = 1.0`, `+0x10 lastAnimSpeed = 0`.
- **`ApplySpeedFactor(f)`** (0x4eadc0) does `factor *= f`; **`Remove`** (0x4eae60) does `factor /= f`. If `|factor-1| <= 0.01`, factor snaps to exactly 1.0. Then `SpeedChanged` runs. Both are no-ops without the property.
- **`SpeedFactor`** helper: `is_lock = 1` means not applied. `Apply` 0x4eaf00 multiplies via `ApplySpeedFactor`; `Remove` 0x4eaf30 divides via `RemoveSpeedFactor`.
- **Sources:**
  - Effect `speed` (0x48a100) also scales an unidentified second stat [U].
  - Effect `roots` (0x48a170) uses factor 0.001.
  - Party members: a SpeedFactor of 1.5 is applied when the 2-D distance to the party anchor is >= 15 and removed when it is <= 10, checked by the periodic timer `m2Party_UpdatePeriod` = 0.8 s (0x4c00e0). [O] The anchor is the leader: 0x4c00e0 takes it from 0x423a10 and warns "Party leader not found" when there is none (MCP procedure_pseudo_code ev_c0fbae6d52cd079cb0d7db5781d3b91096925e4bf1adc327ff1c88355655988c).

### 2.3 Per-quant order: `FootMover` NC_Quant → `Tick` 0x4ebb90 [O]

```
anim.tick()                         // FootAnimFoot: idle timer, can_move refresh
old = entity.pos                    // captured AFTER anim.tick
isMoving = false
for h in handles { h.Update(); isMoving |= h.state in {ROTATE, MOVE} }
if real SpeedProperty { prop.isMoving = isMoving }
footfx(entity, old, new, isMoving)  // 0x4e99a0: water-splash footsteps (accumulates the SQUARED planar step)
then uid.Quant()
```

- **`NC_GetVelocity`** (0x26) returns a **per-quant displacement**: `isMoving ? row0 * (curSpeed * delta) : 0`.
- **`StopAll`** (vt25 0x4ebef0) sets every command to STOP and **tail-jumps into `Tick`**, which is a synchronous extra quant in which active handles FAIL. Callers include `SetDisabled(true)` and the mode transitions above.

### 2.4 PathHandle state machine [O]

- Size 0x1358.
- **Enums:**
  - state (+0) and command (+4): STOP 0, ROTATE 1, MOVE 2.
  - phase (+8): only 0 and 2 are ever assigned.
  - status (+0x68): 2 found, 4 not found, 8 moving, 0x10 done, 0x20 failed. Bits 2 and 4 are sticky.
- **Other fields:**
  - `dest` +0x6c.
  - `orient` +0x74, a look-at **point**. The ctor sets `Vec2::ID` = (1,1).
  - `arriveRadius` +0x7c = -1 (disabled).
  - `restored` +0x80 = 1; `repathRequest` +0x81.
  - `repathCount` +0x88.
  - Lookahead at +0x8c.
- **`Done`** = `(status & ~0x28) | 0x10` (this also clears FAILED). **`Fail`** = `anim.stop`, then `(status & ~0x18) | 0x20`. Both zero command, state, phase and repathCount.
- **`Update`** (0x4bd150):
  - Return if the entity is null.
  - Fail if `(state != STOP && command == STOP)` or `repathCount >= m2PathStruckCount (5)`.
  - Otherwise `Rotate`, and `Move` if `Rotate` did not apply.
- `Move` (vt21 0x4eba20; refused when disabled), `Rotate` (vt23) and `Stop` (vt24) set the command and call `Update` synchronously.
- **`Move`** (0x4bc9d0):
  - If `repathRequest`: run the FindPath wrapper.
  - If `state == STOP` or `repathRequest`: `BuildLocomotion`.
  - Clear `repathRequest`.
  - If the command is MOVE: `MoveStep`.
- **`MoveStep`** (0x4bbbc0):
  - `step = angleSpeed * dt * 0.017453292`; `needTurn = |headingErr| > step`.
  - **Phase 0** is a motionless arming quant: state = MOVE, phase = 2, set moving, repathCount = 0.
  - If `!anim.ready`: `anim.start()` and return.
  - If not on a segment and `needTurn`: `RotateStep`.
  - Otherwise `FollowPath`, then check arrival: `cont && arriveRadius > 0.1 && d2(pos.xy, dest) < r^2` (strict).
  - On `IsEnd` or arrival: `anim.stop()` and `Done`. Phase is then 0.
- **`Rotate`** (0x4bbfe0) targets `normalize(orient - pos)` (fallback (1,0)) and needs `|err| > 1°`.
- **Heading** (0x4bba00, 0x4bb8b0):
  - The target is the start tangent of `seg+1` when at a CORNER or STOP. Quirk [O]: at `t = 0` of a CORNER segment j > 0 it uses seg j+1.
  - `err = wrap(atan2(target) - atan2(fwd))` with a single ±2π correction.
  - **`RotateStep`** clamps `err` to ±step.
- **`FollowPath`** (0x4baa50):
  ```
  side = row1 (up x forward); n = LandNormal(pos.xy)
  c = n.y*side.x - n.x*side.y                        // = -(n_xy . fwd_xy) when up = +Z
  d = sign(v) * sqrt(v² - (c v)²) * dt
  ctl.MoveToEnd(d)                                   // passes through CORNER/STOP; overshoot at the path end is discarded
  fwd = snap to the tangent                          // no rate limit while following
  newPos = (P + offset, z = 0)
  if obstacle check blocks (seg, t): repathCount++; repathRequest = 1; return   // unit not placed, controller already advanced
  SetPlacement(newPos, fwd)
  avoidance (if m2PathMode != 2)
  repathCount = 0
  ```
  [I] As a result, turning in place happens almost only at path start and after repaths.
- **Implemented** in `crates/m2-sim/src/curve.rs` (`Controller`, `follow_step`, `heading_change`) [O]. Checked against 30,000 recorded FollowPath steps bit for bit (distance, controller, path point, tangent, turn, forward, position); a 2,234-step sample is in `tests/oracle_follow.json`. Rounding notes:
  - `MoveToEdge` keeps `t*len` and `d + t*len` in registers; `t`, `dist` and the remaining `d` are stored as f32.
  - `fpatan` ignores the precision control, so the two headings carry 64 bits; the turn is computed as one atan2 of the cross and dot products, then wrapped by the f32 2π.
  - The rotated forward vector is stored f32, then `SetPlacement` (scene 0x10004da0) re-orthonormalises it against +Z: `fwd * (1/sqrt(x²+y²))`.
- **Arrival:** the unit rests at the path end plus the avoidance offset, not exactly at `dest`.

### 2.5 FindPath and locomotion build [O]

- **FindPath wrapper** (0x4bc750):
  - `ClearPaths`, then `FindPath`, then `status |= found ? 2 : 4`.
  - If moving: found → `repathRequest = 1`; not found → `Fail`.
  - A repath that finds nothing while moving still ends DONE, because `BuildLocomotion` hits an invalid path and calls `Done`, which clears FAILED.
- **`FindPath`** (0x4bc0c0):
  - No profile → no path.
  - `m2PathMode == 2` → straight path `[target(0), from(0)]`.
  - If `n < 1` and the position is not blocked → normal search 0x4bef60.
  - Otherwise:
    - if `n > 1`: `arriveRadius = max(arriveRadius, 1.3^(n+1)*profile.radius)` and clear the exact bit;
    - escape search 0x4bb910 with `(2n, 5)`, retried with `(5, 5)` if invalid.
  - A 2-point path shorter than 0.1 gets `dest` inserted.
  - **Escape point:** LCG draw, `radius = ((x>>8)*2^-25 + 0.5)*1.7^k*r`, `angle = (x>>8)*2π/2^24`.
  - **Escape search** 0x4bb910 `(k, tries)` [O, rest-b 0x4bb910/0x4bae00]: up to `tries` points from the synced generator (two draws each, distance then angle), the first not blocked (`IsPositionBlocked`). Found: a straight leg from the position to it, then the normal search 0x4bef60 from it, attached. Not found: the normal search from the position. `n` is repathCount (+0x88); the 5 is `m2PathStruckCount` (0xabeed0).
  - **Port** (`nav.rs escape_path`): a fresh walk (n = 0) from a blocked spot runs `(0, 5)` then `(5, 5)`; repaths after a blocked step (n > 0, arrive radius growth) are not modelled. Before, a unit inside a building footprint never found a path (a 12_trade_posts cleric next to a guard tower re-chose Casting every quant for 9 minutes).
- **`BuildLocomotion`** (0x4bc8a0/0x4bc460):
  - An invalid path or length <= 0.1 → `ClearPaths` + `Done`.
  - `|pos - start|^2 >= 0.1` or controller total <= 0.1 → `ClearPaths` + FAILED (no `anim.stop`).
  - Curve mode (`m2PathMode` 0): `useDir = repathCount == 0 && angle(w, fwd) < m2PathMaxAngle (90°)`, then the `eCurveBuilder(pts, rMin, R)` pipeline.

### 2.6 Curve builder, trajectories, controller (scene.dll) [O]

Implemented in `crates/m2-sim/src/curve.rs`; rotors (built and cleaned), lines, arcs, flags and stop distances match 283 recorded curves (930 segments) bit for bit (`tests/oracle_curve.rs`). Rotor radii are computed unrounded and stored as f32; the centre uses the unrounded radius. The passability check (0x10106030) runs on every walk's curve: each arc with a radius and each connecting line is costed by `xPather::PassageCost` over the trajectory from 0 to 1 (`m2_sim::cost::passage`, one synced draw per sample) with the terrain grid and the walker's tables, and the areas the steps meet (`xSpatial::eArea::Intersect` of the step's segment, 0x100eec10; `Nav::meets_area`). [I: the areas are the obstacle outlines before inflation, rounded corners left out, and units' areas are not kept; the walker's profile is the network's.] Not yet checked against the game.

**Rotors** (`eCurveBuilder`):
- Radius: `r = level < 0 ? 0 : rMin + level*0.2*(R - rMin)`. Interior rotors start at level 5. End rotors start at level 5 only with a direction (FootMover sets only the start direction).
- Clamp neighbours: start rotor `pts[1]`; interior rotor `pts[i]` and `pts[i+2]`; end rotor `pts[n-2]`.
- Tangents use the unit-normal solver `n·d = -k`.
- **`CleanRotors`** lowers failing rotors and their neighbours until stable.
- **`CheckPassability`** (cost >= 100000) tests arcs and connecting lines. A blocked line collapses **both** neighbouring rotors to level -1.
- **`Create`** splits arcs at each waypoint, so the curve passes through every waypoint.

**Trajectories:**
- `eLine`: degenerate case `dir = (1,0)`, `len = 0`; `pos(t) = a + (b-a)t`.
- `eArc`: angles rounded to f32; `pos(t) = c + r(cos, sin)(a0 + t*sweep)`.
- `GetTangent` applies facing modes 0..3.

**`ePath::Build`** (0x101068a0):
- `seg0` gets CORNER.
- A facing change sets STOP.
- If `tan_i(1)·tan_{i+1}(0) < f32(cos 0.005)` (strict): seg i gets STOP and seg i+1 gets CORNER.
- The last segment gets STOP.

**Controller:**
- `MoveToEdge` (0x10106af0): forward for `d >= 0`; clamps at the end with `t = 1` and the overshoot dropped.
- `IsStop`/`IsCorner` use exact compares; `IsEnd` = `seg+1 >= count && t >= 1`.

**Obstacle lookahead** (0x41f040-0x41f750):
- Maps controller `(seg, t)` back onto the original polyline through two StackArray<300> interval tables (denominator floor 1.1920929e-7).
- Tests `IsPositionBlocked(eHandle(profile) | flag 2)`.
- Returns the world origin if the tables mismatch. The binary search is unguarded, so a NaN never terminates.

### 2.7 Avoidance (0x41f760) [O]

- `rS` = profile radius; a null profile gets the eProfiles **default** profile.
- Query: a 2-D circle `eArea` of radius 2.0, mask 0x80, with self excluded explicitly. Only movers with `+0x20` set count.
- **Static neighbour** hit by the swept segment, with `d^2 <= (rS + rE)^2` (inclusive; `rE` falls back to 1e-4):
  - The push direction is perpendicular to the motion, with a sign test. If there was no motion (exact equality), it points toward the neighbour with no sign test.
  - The neighbour moves by `push*dt` if that spot is not blocked.
  - `offset -= push*dt` always.
- **Moving neighbour:** `rep += dir(new - E) * rS / max(L, 0.1)`.
- If `rep ≈ 0`: `rep -= u` if `L > 2rS`, else `rep -= u*sqrt(L/2rS)`.
- Clamp `|rep| <= 4`; `offset += rep*dt`; clamp `|offset| <= 4rS`.
- **Rounding [O, checked against 1,565 recorded calls bit for bit]:** `rep` lives in a stack slot (f32) and in registers. A moving neighbour adds to the stored value; a standing neighbour reloads it, so the final `rep` is unrounded only if the last neighbour was moving. The moving divisor is `f32(L)` (or f32 0.1). The push is applied unrounded to the neighbour but subtracted from the offset as f32. The 4 rS cap is computed from the unrounded new offset. Constants 1e-5 and 0.1 are f32.

### 2.8 Placement (scene `SetPlacement` 0x10003c80) [O]

- Sends notify 0x1d first, so an extender may override the matrix.
- Otherwise the mode is `entity+0xb4` bits 9..11:

| Mode | z | Up |
|---|---|---|
| 0 | kept | — |
| 1 | LandAltitude | +Z |
| 2 | 0 | — |
| 3 | WaterAltitude | — |
| 4 | LandAltitude | LandNormal |
| 5-7 | position only | rotation unset |

- [U] Which mode units use. This decides the slope-factor axis.

### 2.9 FootAnimFoot (animation gate) [O]

- Fields: `+4 can_move`, `+0xc idle_at_ms`, `+0x10 last_sync`. It receives notify 0x37 sync tags MOVE_RESUME and MOVE_PAUSE.
- `can_move = last_sync == MOVE_RESUME && current state has enabled tag 'move'`. It is recomputed at the start of every FootMover quant.
- **Gated move step:** sends request `'move'` (notify 0x36) every tick unless the **next** path state (`fsm+0x48` back) already has `'move'`.
- **Move end** (0x420320): if `last_sync == MOVE_RESUME` and the next state is not idle, `idle_at = current + 300`.
- **Expiry** (0x420540): request `'idle'` unless both the current and next states are idle.

### 2.10 Open movement questions

- [U] The second stat scaled by the `speed` effect.
- [U] The placement mode used by units.
- [U] `m2PathMode` modes 0 vs 1 (read at 0x4baba6/0x4bac7c/0x4bc593).
- [U] The eHandle `flag byte+9 |= 2` semantics.

---

## 3. Pathfinding (`xPather`, scene.dll)

### 3.1 Profiles and data [O]

- **`eProfile`** (0xe0 bytes, ctor 0x10102960):

| Offset | Field |
|---|---|
| +0 | linearpath |
| +1 | ignoreworldbound |
| +4 | radius (1.5) |
| +8 | priority |
| +0xc | blockers |
| +0x2c | hasNetwork |
| +0x2d | slot (-1) |
| +0x30 | `eNetwork*` |
| +0x50 | obstacle costs |
| +0x60 | `slope[16]` (default 0) |
| +0xa0 | `terrain[16]` (default -1) |

- **Parser quirks (0x10102a50):**
  - `from` is valid only as the first token.
  - `obstacles` fills with INF; a default replaces the fill unconverted.
  - A per-entry cost < 0 becomes INF.
  - An unknown obstacle name raises an error and writes index 255 (out of bounds).
  - An unknown terrain name maps to index 0.
- **Slope curve** (0x100d2740): sampled at `i*5.625°`. Below the first point → first y; past the last point → -1; empty curve → all -1.
- **Shipped profiles:** 7, each alone in its own network (slot 0), priority 1.
  - obstacles: nothing 0; fly_over/no_pass/destructable INF (destructable = 1 for the DESTROYER profiles).
  - terrains: ground 0, shallow_water 1.5, others -1.
  - slope samples: `[0,0,0,0,0,1.25, -1 x10]`.
  - No profile sets blockers, linearpath or ignoreworldbound.
- **Ids:**
  - obstacles.set: nothing 0, fly_over 1, destructable 2, no_pass 3; 0xFF = none.
  - pp types 0..5 are hard-coded in scene (0x100a6da0); fly_over = 6 comes from `land_pp_types+.set` [I merge order].
- **`eHandle`** (Init 0x100f3980): `slot = profile+0x2d`; flags `bit0 = use blockers`; a null profile becomes `eProfiles[0]`. `Clip` clamps to `[min, max-1.0]` and returns whether the point changed.

### 3.2 Heightfield [O]

- **Cell** = `{i16 height cm, u16 bits}`:
  - bits 0..3: pp type;
  - bits 4..10: land type (visual);
  - bits 11..14: slope level;
  - bit 15: no-data.
- Node mapping: `trunc0((p + off)/cell)`, with `off` at `hm+0x24/+0x28`. `hm+0x2c` = min height, `+0x30` = max. Every shipped map is HMAP v2 with 0.5 m cells.
- **Slope level** (`BuildNormals` 0x100b41f0):
  - Least-squares plane over 9 samples at ±3 cells (Cramer; fails if `|det| < 1e-5`).
  - `level = clamp(trunc(acos(nz) * 10.1859), 0, 15)`, i.e. 5.625° per level.
- No navigation data ships; the network is built at load from the heightmap and obstacle zones.

### 3.3 Obstacles [O]

- **Sources:** `.mdl` obstacle zones. Otherwise volumes give an OBB if its area is smaller than the circle's, else a circle. The class id comes from `obstacleid`/`ObstacleSelect` (`eZones+0xde`).
- **Per-network insert** (0x100f9fa0):
  - `cost[s] = profile[s].obstacleCost(id)`.
  - Skip if id == 0xFF or max cost == 0.
  - `unit` = `owner+0xb7 bit0 && slot >= 0`.
- **Inflation** by `R' = shape.radius + net.r`, with `net.r = maxRadius + 0.005` (0x100f7170):

| Shape | Inflated form |
|---|---|
| Circle | `trunc(5 + R')` vertices on radius `R'/cos(π/n)` |
| OBB | extents + R |
| Box | min - R, max + R |
| Polygon | mitre if `c >= 0.6`, else bevel |
| Capsule | k = `(trunc(1.3333R') + 4)/2 - 1`; caps of k+3 vertices |

- Polygons must be CCW. Edges of **every** obstacle are registered per block.
- **Terrain quadtree** (0x100faca0 → 0x100f9b90):
  - Leaf cost per slot: `T = terrain[pp]`; `S = pp in {4,5} ? 0 : slope[level]`; `cost = (T < 0 || S < 0) ? INF : 1 + T + S`.
  - A leaf is emitted only if `|max - 1| > 1e-5`. Uniform children merge; the root's uniform flag is discarded.
  - Regions are inserted as owned boxes.
  - The cells come from the land's working heightmap: eLand::UpdateHeightmap (0x100a4560) fills it with the zero cell and copies the loaded map in with eHeightmap::Include (0x100b5e70), which skips source samples at index width - 1 / height - 1, so the last column and row are height 0, type undef (with their slopes, the outer 4 samples on those sides are impassable). Types are the `MAP0` names through EnumPP (undef 0, ground 1, no_pass 2, shallow_water 3, water 4, deep_water 5, fly_over 6); slope levels from BuildNormals (0x100b41f0: least-squares plane through 9 samples at ±3/±2, level = trunc(acos(nz) · 10.18592), 0..15).
  - Building ground (exe 0x53d190 → 0x54e8b0, once per building on notify 7 of extender 0x53d810): inside the `build_area` OBB the land goes to the building's z; outside, at `d = max(|lx| - hx, |ly| - hy)`, `f = d / max(max(hx, hy)/2, 3)`, a vertex moves to `(1-f)·z + f·h` while `f < 1`; then UpdateHeightmap and `xNetwork::OnLandscapeChanged` over the OBB box (half sizes × 1.5, widened by 3 cells). Port: `Field::flatten` on the samples [I], `Field::relandscape` re-inserts the owned regions over the changed samples (±3 for the slopes) clipped to the rectangle they covered [I].
  - Implemented in `m2_sim::terrain`; `world::nav` inserts the regions after the entity obstacles. [R] single_01 (oracle_pnet): with the map's buildings flattened, 5534 regions to 5520; the 5442 with the game's rectangle are the same boxes bit for bit; 111 of 482804 samples (128 unflattened) have another cost, all within 0.2 of a slope-level boundary (cause not found).
- [R] The effective cost multiplier inside emitted terrain is `2 + T + S`, versus 1 on plain ground: node finalise 0x100f5820 starts each slot factor at 1.0 and adds the cost (`1 + T + S`) of every containing obstacle, capped at 100000 (REA CLI decompile ev_da2e6a7959a6a844123a804901443d98c1d1b03276f16e23d8bd30c75ccd760f), and `oracle_pnet` compares every node factor bit for bit. Shipped values: 3.25 at 28-34°, 3.5 for shallow water.

### 3.4 Network build (event 0x3305) [O]

- One `eNetwork` per distinct network name, in sorted order.
- Profile assignment needs `hasNetwork`. At a count of 8 the warning `Too many profiles` fires and the loop stops; a 9th or later profile keeps slot -1, which means the grid fallback.
- Blocks are `g_pnetGridSize` = 10 m.
- **`Build`** (0x100faee0), per block:
  1. **Segments:** a copy of the block's edges of **all** obstacles. Geometry obstacles (`!unit && min cost >= INF`) only **clip** the others (0x100f40a0; [R] removes the part inside: REA CLI procedure-references on scene.dll ev_203f594aff53939f13cb9632cb0dc82791379b462d31710decb340464accb363 gives the body 0x100f40a0..0x100f47ad and the one caller 0x100f8bc0, and `m2_sim::pnet` `clip_outside` keeps the outside pieces and rebuilds the recorded networks exactly (`oracle_pnet`)).
  2. **BSP** (0x100ffb10):
     - With more than 7 segments, try 4 random candidates from the **global** LCG; otherwise try all.
     - Score = `|neg - pos| + 2*splits`, strict <. `pick` starts at absolute index 0.
     - Classify with mutable eps 0.01; collinear segments are dropped.
     - Edge `{a = u.y, b = -u.x, c}`.
  3. **Leaves:** each leaf is a node (LIFO free list). An empty block gets a dummy segment with one node.
  4. **Internal portals:** interval sweep with eps 0.01 (0x100f8150). Border portals come from 0x100f8510 [U internals].
  5. **Node finalise** (0x100f5820):
     - `center` = length-weighted mean of portal midpoints. If the total length is <= 1e-5 the node is skipped (center (0,0), factor 1).
     - `factor[s] = 1 + Σ cost[s]` over block obstacles containing the center, capped at INF. The disabled bit is **not** checked at build.
     - Unit-only INF sets `bit30`.
  6. **Portal cost** (0x100f4e50):
     - INF if either factor >= INF.
     - Otherwise `|X - cA|*fA + |cB - X|*fB`, with `X = P + clamp(t, 0.05, 0.95)*D`. A parallel case gives `t = 0`, which clamps to 0.05.
- **Implemented:** `m2-sim::pnet` builds the whole network from the registered obstacles and block edges. It matches the game bit for bit on all 7 networks of single_01 (every BSP node, node id, centre, factor, portal segment and cost), recorded with `tools/oracle/record_pnet.js`.
- Details settled by that check [O]:
  - Clipping by a geometry obstacle (0x100f40a0) keeps the parts **outside** the polygon: up to two pieces, from at most two edge crossings; a collinear overlap keeps only the parts past the edge ends, and only when the obstacle index is above the segment owner's.
  - Leaves get node ids in tree-node order, the negative child before the positive one.
  - Internal portals (0x100f8780) run from the last tree node to the first. Each splitting line is extended 1.5 blocks either side of the block centre (0x100f48e0), clipped to the block square (0x100f3ff0) and to the node's own region by walking up its parents (0x100f47c0), split down both subtrees into leaf intervals (0x100ff6c0), sorted by start with MSVC `std::sort`, and swept.
  - Border portals (0x100f8510) use the right and top block edges against the neighbour's tree.
- [R] 0x3305 is sent inside `InsideQuantPush(true)`, so the BSP consumes the **synced** RNG: 0x100ffb10 reads the import slot 0x10119534 at 0x100ffb64 (REA CLI procedure-references ev_564694c356117091fdd67d0a201477030d6883b0ed76f3cf380a1417b326888b), which scene-decomp names `randomizer_exref` (gembase `xRnd::randomizer`), and steps its LCG `s*0x7ff8a3ed+0x2aa01d31`; `oracle_pnet`, seeded from the recorded randomizer state, rebuilds the recorded networks exactly. The node layout therefore depends on the RNG state at load, and later random sequences depend on map geometry.

### 3.5 Dynamic updates [O]

Labels in this section: **observed** = read in REA (live MCP call, its
Evidence id given); **oracle-checked** = also replayed against a recording of
the real game; **[unconfirmed]** = inferred, not seen.

- **Entity zones become obstacles** through `eZones::OnPnetInside`
  (scene 0x10096db0, observed: REA pseudocode ev_148ab6cc…): with the
  zones' "in network" bit (`eZones+0xdf` bit 0) set, every zone with flag
  0x40 and an enabled bit is cloned and inserted with
  `xNetwork::InsertObstacle`; with the bit clear each zone's obstacle is
  removed and its clone freed. The bit is set by `OnStationary` (scene
  0x10096f90) for zones marked stationary (bit 0x10) and by `PnetInside`
  (0x10096f50); `UpdatePnet` (0x100971b0) removes and re-inserts.
  Buildings are stationary from placement (below); units never insert
  (below).
- **`xNetwork::InsertObstacle`** (0x100fab60, observed: ev_89b629f8…) runs
  the per-network insert 0x100f9fa0 (observed: ev_6857d6a4…) on every
  network and, when it returns an index, queues that obstacle's block
  rectangle `{x0, y0, x1, y1}` on the network's rebuild queue (`net+0xe4`,
  16-byte entries). 0x100f9fa0 sets obstacle flag bit 1 ("unit") for a
  unit's zone (owner `+0xb7` bit 0) after the shape insert 0x100f96f0.
  Terrain regions (id -1, owned boxes) go straight to 0x100f96f0 from the
  landscape change 0x100fa1c0 (observed: ev_200a49c8…) and are not queued
  by the insert. **Oracle-checked.**
- **`xNetwork::RemoveObstacle`** (0x100f7f80 → per network 0x100f7c80,
  observed: ev_6b55065d…, ev_f1d346d9…): over the obstacle's block range,
  rows outer, columns inner, erase the first occurrence of the index from
  the block's obstacle list and, if the block's edge list is not empty,
  remove (order kept) its edges owned by the obstacle; queue the block
  rectangle; clear the vertices and owned shape, `flags &= 0xf0`, zero the
  costs, the shape pointer and the block range (the box stays); push the
  index on the obstacle free list (`net+0xb8`, reused last first).
  **Oracle-checked.**
- **Applying the queue** (0x100faa90, observed: ev_974a5b26…) at the start
  of each network query: if the landscape queue (`net+0xf8`) is not empty,
  0x100fa1c0 re-inserts the changed terrain regions first; then, with more
  than one rectangle queued, 0x100f6860 (observed: ev_adcc92a9…) drops each
  rectangle that another live one contains (`a.x0 <= b.x0`,
  `a.y0 <= b.y0`, `b.x1 <= a.x1`, `b.y1 <= a.y1`; of two equal ones the
  later goes), keeping the order of the rest; each remaining rectangle is
  rebuilt in order (0x100f9210, `Network::rebuild`); the queue is cleared.
  **Oracle-checked.**
- **OBB inflation** (0x100f7170, eObb2 branch, observed: REA assembly
  ev_b942ebe9…): the extents grow by R; the four corner products are
  stored to f32 but the first corner is summed from the unrounded x87
  registers. **Oracle-checked** (the first units' OBB zones match to the
  bit only this way).
- **Implemented** in `m2-sim::pnet`: `Network::insert_obstacle` (insert and
  queue), `remove_obstacle`, `merge_pending`, `apply_pending`, OBB shapes;
  `pending` is part of the network and of the save.
  `tests/oracle_netedit.rs` (`M2_NETEDIT_RECORDING`, recorder
  `tools/oracle/record_netedit.js`) replays a 6.6-minute single_01 run with
  the Kingdom Bot, 12 + 12 rats, 8 ratmen and 6 warriors on all 7
  networks: 1,442 inserts (verts, box, block range, flags, index and free
  list each compared), 992 removals (record, free list, block obstacle and
  edge lists after each; the queue after 539 of them), 68 queue applies,
  37 terrain changes and 176 block rebuilds with the whole network compared
  after each, all bit for bit.
- [O] The block range of an obstacle comes from the box that the intersector `Construct` (0x100ac0d0) makes of the zone's bounding object, widened by the cell scale (+0x20), not from the polygon's vertices, which 0x100f7170 collects separately (obstacle add 0x100f96f0, REA CLI decompile ev_c8a71d2ce9d223ef621934d7870072eb0ecedd4ad2c652bfcac65c24177d1d69). [R] For an **actor's** polygon zone that box is the `eBoundingTemplate<ePolygon2>`'s cached one, not the polygon's own: 14
  actor inserts had a range other than the polygon box gives, so the replay
  takes it from the record. Building zones all match.
- **Which entities are network obstacles, and the "unit" bit.**
  - [O] `eZones::Spawn` (scene 0x100981c0, REA ev_2b047c87…): an entity
    that is not quanted (`eEntity+0xb4` bit 16, set by `UpdateQuantUsage`
    0x10003db0) is marked stationary (`eZones+0xdf` bit 0x10) at once and
    `OnStationary` (0x10096f90) puts its obstacle zones into the networks.
    A quanted one becomes stationary in `eZones::Quant` (0x10097d70,
    ev_031f5225…) once its placement stamp (`eEntity+0xac`) has stayed the
    same for more than 0.1 s of quant time. A placement change (notify
    0x1c, `NC_Placement`, `eZones::OnNotify` 0x10098cd0, ev_495f98c7…)
    removes the obstacles; a non-quanted entity puts them back at once, a
    quanted one drops the stationary bit and waits again. Notify 10 (quant
    usage changed) and 0xe (enable) toggle the same way.
  - [O] Every zone set gets an obstacle zone: from the model's `obstacle`
    zones, else built from the volumes (`ConstructObstacle` 0x10097e60).
    Its class is `eZones+0xde`, chosen by the def's `ObstacleID`
    (`ObstacleSelect` 0x10097300, ev_07510389…); without one it stays 0xFF,
    and the per-network insert 0x100f9fa0 skips class 0xFF (ev_6857d6a4…)
    and classes whose profile costs are all 0.
  - [O] No creature def has an `ObstacleID` in its `zones` (heroes,
    peasants, guards, monsters: only `body` and `Collider`), so **units
    never enter the path network**. Buildings have `ObstacleID fly_over`.
  - [O] The "unit" bit (obstacle flags bit 1) is set by 0x100f9fa0 when the
    owner is an **actor** (`eEntity+0xb7` bit 0, set by `SetupActor`
    0x10003580, ev_9fadd7bb…, for defs with an `actor` node) and the
    eHandle of the entity has a profile slot. Every building def is an
    actor, as are the creatures.
  - [R] In the 6.6-minute recording all 399 play-time inserts by actors
    were building zones (357 polygons, 42 OBBs, none smaller than 2.3 m;
    no circles, which is what a creature's volume would give) and all got
    the unit bit; the 308 by non-actors did not. The map-load obstacles
    (250 impassable ones on the first network) have no unit bit, and 37
    later re-inserts of map zones by non-actors kept it clear.
  - In a rebuild a unit-bit obstacle does not clip other segments
    (0x100f8bc0) and a node it blocks gets `bit30` (0x100f5820,
    ev_da2e6a79…); it still prices the node impassable. [R] (the 176
    rebuilds match with the bit set this way.)
  - **Port**: `DefData::actor`; `Nav::insert(.., actor)` sets the bit for
    a building raised in play (spawned, upgraded); map-load obstacles keep
    it clear. Units raise nothing. Moving units keep apart by local
    avoidance (2.7), as in the game.
  - [I] Buildings in the port are raised at spawn; a quanted building in
    the game would be 0.1-0.2 s later. [U] what re-inserts map zones
    during play (the recording shows remove/insert pairs of the same zone,
    each queuing a rebuild that draws from the synced RNG); the port does
    not repeat them.
- **`PnetDisableObstacle`** (0x10096e60) has four preconditions. 0x100f5c90 **sets** the disabled flag (it does not toggle). It recomputes factors (over non-disabled obstacles) and portal costs of nodes whose center lies inside, but not `bit30` and not the BSP.
- A mover's own obstacle is disabled during its own search (0x10100080).
- **The port** (`crates/m2/src/world`): a building raises its outline zones
  (unnamed ones and the highest `_lN` at or below its level) as obstacles
  when it is spawned (bought, placed by script) and swaps them on upgrade;
  map buildings get the indices the map load gave them. A destroyed
  building's obstacles are removed at once (exe 0x547eb0, observed:
  ev_4c600b6e…, calls `eZones::UpdateAreas` and `UpdatePnet` with the zones
  disabled). The queue is applied with the world RNG at the start of the
  next quant, not at the next query: **[unconfirmed]** timing, the same
  order for every peer, so lockstep holds. Zones are placed with the
  building's facing as `pos + x*fwd + y*side` [unconfirmed]. The edited
  network is saved whole (`STATE_VERSION` 3).

### 3.6 Queries [O]

- **`ePointTask::GetPath`** (0x10103800):
  - End adjust applies only with blockers (dead with shipped data).
  - `c = EvaluateCost`. If `linearpath || c <= 1.5*|target - from|`, return the 2-point path.
  - Otherwise `GetFullPath`: the network if `slot >= 0`, else the eGrider grid (unused with shipped data [I]).
- **Exe smart tasks** (`ePointSmart` 0x4beb00, `ePointExactSmart` 0x4bec70) always pass `allowPartial = 1`. Their 0.01 write is dead.
- **Network `GetPath`** (0x101007a0):
  - If `Clip(from)` reports outside, return with no path, **before** `apply_pending`.
  - Locate start and goal (if either fails the original crashes; return no path).
  - A* with `best = 1e38`.
  - **Partial result:** with `np` = closest point on `found` (nudged 1% toward the center):
    - if `d3 < d2 + 4r && d2 < 10r`: path to `from`;
    - else if `d2 < d1`: path to `np`;
    - else: no path.
- **A*** (0x100f5fa0):
  - Stamp wraps at 1000; global binary heap.
  - Accept a neighbour only if `ng < g` (strict) and it is inside the bounds (inclusive).
  - `f = g + |center - goal.center|`; closed nodes may reopen.
  - `IsReached`: `node == goal`, or track the best `d²` to `to`; stop when `task.maxCost < g`.
- **`BuildPath`** (0x10100130):
  - Gates in destination-first order.
  - Forward then backward relaxation with `t` clamped to [0.05, 0.95].
  - Costs accumulate from the start using the factor of the node holding the following segment.
  - A geometric shortcut pass runs afterwards; costs are not recomputed.
  - **Waypoints are ordered destination first, start last.**
- **`EvaluateCost`** (0x100ef550):
  - Strict clip → INF.
  - Swept-circle passage sum, scanning zones last to first.
  - Plus a terrain DDA integral of `(1+T+S)*len` (no water exemption) in 0.5 m sub-steps, in the same accumulator.
  - Any total >= 1e5 returns exactly 1e5.
- **`PassageCost`** (0x100ee9f0) returns 0 for:
  - the mover's own entity;
  - id 0xFF;
  - an uplinked child;
  - a moving unit with 3-D `d² >= 0.25`;
  - a group-mask hit with `Relation != 2`;
  - `ignoreMask` hits.

  It returns INF for blockers. Otherwise it returns `ObstacleCost`.
- **Implemented** in `m2-sim::pquery` (clip, point lookup, A*, `IsReached`, partial result, `BuildPath` with relaxation, costs and shortcut). `tests/oracle_path.rs` checks it against path queries recorded on single_01 (tools/oracle/record_path.js): every query made before the first network edit matches bit for bit (clipped ends, found node, best distance, every gate's node, segment, `t` and cost). Block rebuilds after obstacle and terrain changes (`Network::rebuild`, 0x100f9210, with node and portal free lists reused last first) are implemented and match too: a 5-minute recording replays 4 rebuilds (whole network state compared after each) and all 141 queries. Obstacle disables (0x100f5c90) are not modelled yet.

Obstacle insertion (0x100f96f0 with inflation 0x100f7170 and edge
registration 0x100f6fa0) is implemented as `Network::insert_shape` for the
box and polygon shapes the map loader uses. Replaying all 40,390 inserts of a
map load into empty networks gives the same obstacles, block edges and block
obstacle lists as the game, and the seven resulting networks equal the
recorded build input (tests/oracle_obstacles.rs, recorder
tools/oracle/record_obstacles.js).

Terrain passage cost (pp_cost.cpp: the `eAccurateCostIntegrator` walk
0x100ee5a0 and the terrain samples of `eLinearPath::EvaluateCost`
0x100ef550) is implemented in `m2_sim::cost`. 3,985 recorded walks (5,483
samples) during play match to the bit (tests/oracle_cost.rs, recorder
tools/oracle/record_cost.js). The area part of EvaluateCost, other entities'
obstacle areas, is an input to the walk and belongs with the entity model.

Passage cost along a curve trajectory (`xPather::PassageCost` over an
`xTrajectory::eBasic`, 0x100ef890, with the `eAreaCostIntegrator` step
0x100eec10) is `m2_sim::cost::passage`. It draws one game random number per
sample, so it matters for multiplayer sync. 1,161 recorded calls (19,307
samples) match, generator state included (tests/oracle_passage.rs, recorder
tools/oracle/record_passage.js); area costs are again an input.
The look-ahead variant over a locomotion controller (0x100efa40) is
written as `m2_sim::cost::passage_ahead` with its recorder
(tools/oracle/record_ahead.js), but the shipped game never calls it: its only
caller in Majesty2.exe (0x4ba750) is itself unreferenced, so it stays
unchecked.

Area cost with a walking unit (units blocking each other, the
`PassageCost` rules above that look at the mover's own entity and at moving
units) only applies when the eHandle carries an entity. In scene.dll that
happens on the walker paths `xPather::ePath::IsPassable` (0x10101de0, the
path's handle at +0x14), `eCarPathBuilder::IsPassable` (0x10104250),
`eCarPathBuilder::Try` (0x101047f0) and `TrySpline` (0x101045d0); the
other callers of the area sum 0x100eeb30 pass an empty handle. On single_01
with the Kingdom Bot running and about 100 units moving, none of these four
was called in 30 s, and none of 2,535 area sums, 62 per-area costs and 223
trajectory passage costs in 20 s had an entity in its handle (REA Frida
probes on the live game). So in the shipped game the walker parts of
`PassageCost` are not reached in normal play, and m2-sim's cost code
(which treats the walker as an input) is not checked against them. [O]

A second, longer run (oracle-checked, `record_netedit.js` probes, 6.6
minutes on single_01 with the Kingdom Bot, 12 + 12 rats and 8 ratmen
crowding the 6 warriors and the castle gate) confirms it: 0 of 1,746
per-area costs had a walker entity and the four walker paths were never
called. The only `eHandle(eEntity*)` constructions (scene 0x100f3a60, 399
calls) came from inside the per-network obstacle insert 0x100f9fa0 (return
scene+0xfa10d), where it reads the unit flag. Majesty2.exe imports only the
`eHandle(eProfile const*)` constructor (REA search_strings ev_dd769b7c…).
So units do not avoid each other through the walker area cost, nor
through the path network (no creature has an obstacle class, 3.5): they
steer around each other locally (2.7).

### 3.7 Open pathfinding questions

- Resolved: border portals, the cell-segment helpers, clipping in 0x100f40a0 and leaf id order (section 3.4).
- [U] Node flags bit 31 is left uninitialised by the game (stack data); the Rust build leaves it 0.
- [U] Incremental rebuild internals.
- [U] Exact and area goal tests.
- [U] The swept-shape geometry.
- [U] Who answers notify 0x2b.
- [U] The source of the world clip rect.
- Uses of `bit30`: set on nodes blocked only by unit obstacles (3.5).

---

## 4. Combat

### 4.0 Data loading prerequisite [O]

Gamedata XMLs are **merged** across mounted paks, not last-wins (`FileSystem::XMLFileMerger`; table `g_MergeFileInfo` at 0x8c1b58).
- The merged files include `rpg_params`, `unit_actions`, `action_effects`, `perks`, `unit_decour`, `spells`, `ask` and `snd_*`.
- Generic merge (0x730330) appends root attributes and children. `rpg_params` (0x730350) merges per Heroes/Citizens/Monsters/Buildings section.
- The DLC paks (`resource_pp_01..03`) ship partial files; for example their `perks.xml` copies are root-only.
- A copy merges only when its mount's FolderType is not 0 (io.dll `xRepository` 0x10012250 passes it to NeedFileMerge 0x7309c0); otherwise it replaces the earlier copy [O]. MountDefault gives FolderType 0 to everything but the DLC paks (4..7), MountExpansion its paks and sound folders the edition number, so `resource_patch.pak` replaces `resource.pak`'s copy (`Vfs::read_merged`). The port's loaders let a later row of a name win, so only rows found in `resource.pak` alone changed: cut goblin / ice-mage rows, now gone as in the game.
- Any data count from a last-wins view is invalid.

### 4.1 RPG stats [O]

- **`RPGParams`** (0x68 bytes, loader 0x451700):

| Offset | Field |
|---|---|
| +0..+0x14 | str, agi, int, sta, maxHealth, maxMana |
| +0x18 | movement (1) |
| +0x1c | `dps[3]` |
| +0x28 | `defence[3]` |
| +0x34 | frequencyFactor (1) |
| +0x38 | Angle block, stored in radians |
| +0x4c | Distance block |
| +0x60/+0x64 | min/max distance |

  - Each block holds `{h2hDa, h2hDe, dstDa, dstDe}`; if a block is present, all four keys are required.
  - Default Angle = {1,2,10,15}°, default Distance = {1,2,10,15}.
- **Channels:** 0 melee, 1 missile, 2 magic. Any unknown skill string maps to melee.
- **Getters** (RPG interface at `RPG+0x18`): `stat = cache + rnd + base`.
- **Level multipliers:**
  ```
  Lhp = hero ? f32((level+2) * 1.2f) : 1    // m2ManaAndHealthGrowLevelFactor, f32 1.2 stored at 0xad0510
  Ld  = hero ? f32((level+5) * 0.07f) : 1   // m2DPSGrowLevelFactor, f32 0.07 stored at 0xad0540
  ```
  Both factors are f32 statics and the product is stored to an f32 local before use
  (REA objdump listing of 0x66ca40 / 0x66cb40, evidence ev_ce719e94…).
- **Formulas:**
  ```
  maxHealth = (base.maxHealth + base.sta + rnd.sta) * Lhp + (cache.maxHealth + cache.sta)     // 0x66ca40
  maxMana   = (base.maxMana + base.int + rnd.int) * Lhp + (cache.maxMana + cache.int)         // 0x66cac0
  dps(i)    = max_strict(m2MinDPS = 1.0, f32((base.dps[i] + base.stat_i + rnd.stat_i) * Ld + cache.dps[i] + cache.stat_i))
              // 0x66cb40; stat_i = [str, agi, int][i]
  defence(i) = v >= 0 ? v : 0, with v = base.def[i] + cache.def[i]                           // NaN → 0
  movement = cache * base;  ff = cache * base
  ```
- **Cache aggregation** (0x647e60): additive for stats, HP and mana; multiplicative for movement and ff. Perk Skill/Resistance blocks add to or subtract from `dps[i]`/`defence[i]`.
- **Tunable:** `m2LevelUpSpeed` is 1.0 in code; the shipped `m2gameconst.con` sets 6 ([I] how the `.con` is applied).

### 4.2 Hit computation [O]

- **`ComputeHit`** (0x4d2730). It returns untouched unless both entities have RPG and Level and `1e-6 < divisor` (NaN passes):
  ```
  raw = f32(ff * f32(dps(skill)) * skill_mod / divisor)        // 0x4d2878..0x4d28a1: dps stored, ff in st(0)
  dmg = f32((55/(def(skill) + 50f) - 0.1f) * raw)              // 50 and 0.1 are f32 consts 0x882b6c, 0x882d90
  exp = f32(((A + 1) * m2LevelUpSpeed) * max(1, (tl - al) * 0.1f + 1))   // 0x4d28d9..0x4d2921
  ```
  The results go to the out block: +0xb4 exp, +0xb8 dmg, +0xbc raw. The 0.1 is the f32
  constant (0.100000001490116), not the double; using the double breaks the bit match.
- **The animation term A** (0x530c80 → 0x4c8250 → animator vt+0x18 in scene.dll): the attacker's current WorkState clip `Duration(entry.speed)` = `frames / fps / entry.speed`, where `fps = f32(50 * binary speed)`, returned in st(0) with **no f32 rounding** of the quotient. Checked bit for bit on 956 recorded hits (rats: entry speed 1; ratmen: 1.2; heroes: 1.5). It is 0 for blend or plain animations and when there is no AnimationsFSM. Rust: `m2_sim::combat::clip_duration`.
- **In `Execute`**, `divisor = ff * weapon.timeDiff` (timeDiff 1 if there is no weapon), so ff cancels. Every shipped weapon has `timeDiff = 1`, giving `raw = dps * skill_mod`.
- **No randomness in hit resolution:** no miss, no crit, no variance. The only RNG in combat is the knockback force.
- **`BuildHits`** (0x4a2960):
  - Stops silently at 30 hits.
  - Skips targets that have Death with `alive == 0`; targets with no Death component are included.
  - Requires at least one effect and a passing Filter.
  - Heal: `dmg = -raw`, so heals ignore defence.

### 4.3 ApplyHit and Health [O]

- **`ApplyHit`** (0x4d2d80):
  1. Reject if there is no target, `|dmg| < 1e-5`, the target is in a building, or it is not alive.
  2. Grant the archer `AddExperience(exp)` **before** the HP change; this also happens on heals.
  3. Play hit FX if `dmg > 0`.
  4. `Health.Add(-dmg)`; event 0x6ad00a.
  5. `pct = hasMax ? dmg/max*100 : dmg`.
  6. Send notify 0x47 `{attacker, pct}` if `hp > 0`, otherwise notify 0x50 `{attacker, pct}` and event 0x6ad00b.
  7. Call 0x679830(target, 8, attacker): [O, corrected] a sound cue only. It calls 0x4e21f0, which for event 8 builds a `Game::Sound::SoundDesc` (0x67a260) and plays it at the target position (0x67a800); no game state changes (MCP procedure_callees ev_dd95c5bfdb49900110e7e88f0816b472057a7312f5a9b43c0e9900e4f7d72c74).
- **`Health.SetValue(v, force)`** (0x56d260):
  - Locks (+0x2d/+0x2e) block it unless `force`.
  - No change if `v == value`.
  - Otherwise `delta = v - old`, `value = clamp(v)`, event 0x6ad122. `Add` passes the clamped value.
- **Death:** notify 0x50 or 0x4d clears alive. Notify 0x47 with `pct > 0` and an attacker sends notify 0x4a (call for help) to all group members, the victim included.

### 4.4 Effects [O]

- **Parse order is fixed:** implicit Damage (for attack/heal), taunt, theft, healSelf, knockback, addPerk, removePerk, addPerkSelf, then only the first Summon. At most 8 effects.
- **Apply** (0x4a8e30):
  - Returns false if the target is dead or in a building.
  - A Knockback effect runs first. If it returns true, the other effects are **deferred** until landing.
  - Otherwise all effects run in order and their results are OR-ed.
- **Handlers:**
  - **HealSelf:** copies the hit, retargets it to the archer with `dmg = -|v*raw|`, and calls ApplyHit, so the exp is granted again.
  - **Taunt:** needs `Test('test_taunt')`, then pushes `AttackEntityTask`.
  - **Theft:** takes both purses or treasuries.
  - **Summon:** at most 3 per application. Direction uses `(dx, 0, dz)` in a Z-up world (fallback `Vec3::K`).
  - **AddPerk/RemovePerk/AddPerkSelf:** as named.
- Harm actions add weapon enchant AddPerk effects (0x4a2010).

### 4.5 Execute, selection, ActionManager, Attacker [O]

- **`Execute`** (0x4a3820):
  1. Prune pets.
  2. Build targets: AoE gather if `aoe_radius > 0` (strict 2-D test), else `[target]`.
  3. `BuildHits`.
  4. Ranged: spawn missiles. Melee: `apply_hits`, then pets are added up to 10.
  5. Spend mana if `cost > 1e-6` and a Mana component exists, even with zero hits.
  6. `cooldown_end = now + trunc(cd*1000)`.
  7. Return true.
- **`CanUse`** (0x4a2780) checks, in order:
  1. cooldown;
  2. mana;
  3. `minUnitLevel`;
  4. summon caps;
  5. heal-full;
  6. RPG block counter;
  7. buff already present;
  8. melee trim distance;
  9. groups and filter.
- **Score** = `dps * skill_mod * effectCount`, times 1.5 with AoE.
- **Choice** (0x52bbc0) [T]: strictly the highest score, starting from best = -0.5.
- **`ActionManager`** (0x70d1f0/0x70cc70) phases: 0 idle, 1 started, 2 applying, 3 applied.
  - Start sends notify 0x36 with the animation tag.
  - The `'ATTACK'` marker via notify 0x37: type 0 → EnterApply; type 1 → cancel; type 2 → Finish.
  - Notify 0x38 `'ATTACK'` with flag 0 → Apply (`Execute`).
  - Watchdog: 10 s of game time in phase 1.
  - [I] There is no fixed attack interval: cadence is animation timing plus AI latency.
- **`Attacker`** (0x52c170):
  - Same team: start immediately.
  - `edge = |tp - owner|_2D - rsum`.
  - `maxRange = ranged ? dstDe + rsum : avg h2hDe + rsum`; if exceeded → approach.
  - Facing limit: `ranged ? Angle.h2hDe : Angle.dstDe` (**swapped** relative to the names, [O]). `!(angle < limit)` → turn. A NaN angle passes.

### 4.6 Missiles [O]

- **Trajectory** (0x723420):
  ```
  d2 = |aim.xy - start.xy|²;  k = 0.01 * d2^0.04;  slope = (k*d2 + Δz)/sqrt(d2)
  z(s) = start.z + slope*s - k*s²
  ```
- The aim is re-taken every tick (homing; buildings are aimed at their position).
- **Update** (0x7234d0): arrive if `dt*velocity > dist2D` or the pre-move `z >= 200`. On arrival, apply the hits snapshotted at launch, then delete the missile. The default velocity is 13.

### 4.7 Knockback [O]

- Requires an idle Knockback component and `Test('test_knockback')` (when the target has an RPG).
- **Force:** `300 + (s>>8)*2.9802322e-05`, in [300, 800).
- **Direction:** `normalize(n.x, n.y, 1)`.
- **Start** (0x70a9c0; it can fail and return false):
  - Stores the hit minus the knockback effect.
  - Floors `Health.min` and `Mana.min` at their current values (no loss in flight).
  - Locks Level.
- **End** (0x70b100): restores the mins, applies the stored hit and unlocks Level.
- **`Test`** (0x66c620): perk definitions come from the merged `perks.xml`. `resource_patch` defines `test_knockback`/`test_taunt`. A missing definition makes Test false.

### 4.8 Level [O]

- Level extender layout: +0x18 max level, +0x1c level, +0x24 experience, thresholds at +0x2c, +0x1c4 lock (set by knockback).
- `SetMaxLevel` (0x56a890) generates `P[i] = 2(i+4)² + 50` for i = 2..max (max < 101); it returns early when locked or when max > 100.
- **`AddExperience`** (0x56a460): nothing while locked or at the max level; else `exp = f32(exp + e)` and `CheckLevelUp`.
- Leaving level L costs `P[L+1]` (elements start at +0x2c).
- **`CheckLevelUp`** (0x56a160):
  - Loops while `exp >= P[level+1]`.
  - On reaching max: `exp = 0`.
  - Otherwise subtracts the threshold (`exp = f32(exp - P)`).
  - Notifies only once at the end (notify 0x35 and event 0x6ad125; intermediate levels are silent).
- `Health` handles notify 7/0x35 (OnNotify 0x56d7a0) with `SetMax(maxHealth)` (0x56d5b0), keeping the ratio: `r = f32(cur/max)`, `cur = f32(r * newmax)`. Buildings skip it (the Building extender, index 0x4131a0, is present).
- Level OnNotify 0x56af00: on 7/0x35 0x56a5b0 unlocks the def's per-level content; with the level-up flag it plays the FX (0x56ab20) and the trigger 0x680820.
- There is no separate kill bonus: the only experience is the per-hit `exp` of ComputeHit, also for hits on buildings.
- Health has no regeneration quant. HP comes back through perks (RPGModule quant 9 → perk quant 0x48ade0; e.g. `perk_regeneration` period 2, HealthChange 2), healing actions, and rest in buildings: CommodityRest (vt 0x885924, slot 4 = 0x442bd0) adds `f32((max / healingTime) * delta)` per quant while inside.
- GoSafetyBuildingMovement (vt 0x894064): OnEnter 0x514340 waits `sleep_in_guild` (default 10 s, 0x41200000) for heroes; IsDone 0x514450 keeps a hero inside while `cur < max`.

### 4.8a Attacking buildings [O]

- AttackEntityTask's gather 0x50ceb0 builds `AttackEntityTestFunctor` (ctor 0x50d180; vtable 0x8938ec holds only the destructor 0x521080, REA objdump of .rdata, evidence ev_a4ead020…) and runs 0x50d520 over the Sensor's enemy list (+0x6c..+0x70; with is_crazy, allies +0x54 and fellows +0x9c). The sensor's EnemyVisor lists units **and buildings** of relation 1.
- 0x50d520 keeps a candidate when it is not the owner, alive (0x43b6e0: Death extender index 0x43a5d0, +0x18), Unit +0x21 `can_interact` set when it has a Unit (0x415590; this is not `in_building`, which is +0x20, gameplay.md 7.3.2 [O, exe-decomp 0x50d520.c]), and, if it has a Building extender (0x413200, index 0x4131a0), its `can_attack` byte +0x75 is set; is_crazy also needs 0x70c000; the fog test 0x59bf20 must say visible.
- `can_attack` is set once the building's health percent is strictly above `m2Building_CanBeAttacked` (12 shipped) and never cleared (Building notify 9, 0x54b0f4).
- Buildings have RPG rows (`<Buildings>` in rpg_params, e.g. guild_hunter maxHealth 450, no defence) and `{"Health" {value_new {rpg_building}}}`, so a hit on a building is the same ComputeHit/ApplyHit with defence 0 (recorded rat → castle and rat → peasant_house1 hits match bit for bit).
- Destruction: health 0 → BuildingDeath (vt 0x8988d0) / 0x547eb0; the units inside come out. Observed (REA ev_4c600b6e…): zones with flag 0x40 are disabled and `eZones::UpdateAreas`/`UpdatePnet` run, so the building stops blocking at once (port: `World::kill`); fire FX 0x547320(100, 0); a structure with no `+0xa4` is deleted now, otherwise `SoftDeleter` (0x745080 → 0x744ff0, ev_6dee04e4…) deletes it after 6.0 s, its soft link `+0xe8` likewise. The ruin seen in those 6 s: the port draws the building's pieces fallen and fading (`models.rs`, `pieces::fall` at 100 % damage) and hides the static draw [unconfirmed: which model the game shows].

### 4.9 Oracle verification

`tools/oracle/record_combat.js` hooks ComputeHit 0x4d2730, ApplyHit 0x4d2d80,
AddExperience 0x56a460, Health::SetMax 0x56d5b0 and Health::SetValue 0x56d260
(with the random stat block of both sides, RPGModule index 0xa12ff0, interface
+0xec). `crates/m2-game/tests/oracle_combat.rs` (`M2_COMBAT_RECORDING`, files joined by
`;`) replays them. On a run with heroes (warrior, marksman, mage, paladin, cleric,
rogue), rats, greater rats, ratmen, skeletons, guards and buildings:

- 956 hits: raw, damage and experience bit for bit (attacker and target levels and
  random blocks from the recording, cache block zero).
- 342 hits by guards and tower guards and 31 hits on heroes differ by the cache block
  (guards' dps is base + 1, heroes' defence includes items); the cache is not recorded.
  `oracle_items.rs` replays the same files with each unit's def items in the cache
  (gameplay.md §7.5): 1873 of 1895 hits match; the 22 others lack a recorded random block.
- 1328 AddExperience calls (level, experience, level ups) and 80 SetMax calls bit for
  bit; 23 of the SetMax arguments are the hero maxHealth formula at the new level.
- 23020 Health::SetValue calls (clamp) bit for bit.

The recorder now also logs each spawn roll (`roll`: 0x66c840 with the generator
before and after) and both sides' cache blocks (`ac`/`tc`, RPGModule +0x30; `as`/`ts`,
the second EffectorParams block at +0x98, which stayed neutral in every record). A
second hidden run on single_01 (pid 55792: Kingdom Bot, 15 hero classes including the
expansion heroes, rats, ratmen, wolves, bears, skeletons, archer skeletons, zombies,
ghosts; recordings `combat4a/4b-55792.jsonl`) gives [R]:

- **61 of 61 spawn rolls** bit for bit, generator state and counter after the four
  draws included; every rolled base is the def's rpg_params row, and every later hit
  carries the rolled block (1693 hits).
- **3784 of 3784 hits** with both cache blocks recorded: raw, damage and experience
  bit for bit (melee 3181, missile 349, magic 254; heroes with bought items, perks and
  spells, slowed or cursed monsters). The 504 hits of the first part of the run were
  recorded before the cache offset was fixed; with def items (`oracle_items.rs`) all
  504 match. With def items alone 3734 of the 3784 later hits match; the 50 others are
  hero hits whose recorded caches show purchases or buffs (and match with them).
- Over all four recordings (6183 hits) every hit is checked except the 22 of
  `combat2-14432` whose attacker's random block was never recorded (five heroes that
  do not appear again; 414 hits of that run take the block of the same entity from
  `combat3-14432`).
- SetMax on a building (6 upgrade calls) keeps the value: the owner has a Building
  extender (index 0x4131a0), so 0x56d5b0 only stores the maximum and re-clamps the
  value (0x442f50) [O REA read_function_instructions
  ev_92d2e2cd45de0d5781345240ac0ecc2b0947626e3a026571471ccd339ccd6759; R]; other
  owners keep `f32(value / max)` (`Health::set_max_building` / `set_max`).

### 4.10 Port in the playable game (`crates/m2/src/world/fight.rs`)

- Each entity carries a `Fighter`: RPG blocks (`m2_game::combat::rpg_of`; a hero
  created by `spawn_unit_at` rolls its random block, section 4.12, map-placed units keep
  it zero [I]), Level (def `Level` block), perks, per-action cooldowns, the swing in
  progress, and `can_attack` for buildings.
- A fight chooses the action like 0x52bbc0 (score 0x4a2670, strictly highest from -0.5)
  among harm actions that target enemies, are off cooldown, within `minUnitLevel`, whose
  mana cost the unit's Mana holds (0x4a2190, gameplay.md §6.19) and are in reach (h2hDa / dstDa edge to edge). The clip of the action's
  FSM tag (`action_effects.xml` `animation`) times the hit at its first `ATTACK` frame
  and frees the unit at its end, so the cadence is the clip: the next swing starts in the
  quant the clip ends, timed from the clip's end, not from the quant [R: game hit intervals
  on single_03 (16180) are the clip lengths plus 0-130 ms: serpent 2290 ms median for a
  2.200 s clip, skeleton 2236 for clips averaging 2.256 s, guard 1857 for 1.730 s].
  The game picks among the clips of a `{random}` work state at random; the port takes them
  in turn [I: whether that draw is synced is not read].
- Ranged actions fly a missile at `missile_velocity` and apply the hit on landing.
- ComputeHit/ApplyHit as above with `m2LevelUpSpeed` 6; level ups re-read the RPG blocks
  and SetMax keeping the ratio (`Event::LevelUp`). AddPerk effects start perks;
  periodic HealthChange blocks tick per period [I first tick one period in]; Skill and
  Resistance blocks are added to the items' cache block (gameplay.md §7.5.1), and the
  worn weapon's timeDiff divides the raw damage.
- Sensor radius is the def's `m2sensor` ViewRadius. Heroes in GoSafetyBuilding stay
  inside until healed, healing at the shops' rest `Healing time` rate.
- Annihilation quests ("All tagged", e.g. single_01 `destroy_roug_houses`) are won when
  no living entity carries the tag; their victory reactions run (`Event::QuestDone`).

### 4.11 Open combat questions

- [O] Target choice follows Evaluate (gameplay.md 5.1, 4.3.5): the sensor list in gather order, ranked by the unit's target manager (hero or hero-monster), scores ≤ 0 skipped; units without a manager (towers, guards) take the first candidate. Port: `world::ability::attack_target`.
- [O] Attacker range (4.5): a ranged action reaches `dstDe`, a melee one the mean of both `h2hDe` (0x4f7ea0); the `Da` values are where the unit walks to. Port: `World::max_reach` (guard towers have Da ≈ 0.0003 and dstDe 17).
- [I] Where a hero's four spawn-roll draws fall among the other synced draws of a hire
  (the roll itself is recording-checked, section 4.12).
- The NameExtender's personal-name draws (one to three per hero, one per tavern; hud.md
  "Personal names") come on the same notify 7; the port makes them just before the roll [I].
- [I] Heroes placed by a map (not spawned) keep a zero random block in the port; a save
  carrying `unitclassrandomization` clears the module's roll flag (0x66cc40) so a
  loaded hero keeps its saved block [O].
- [R] Mana use by actions: Execute (0x4a3820) spends the cost through 0x4a4640(−cost); 134 recorded spends match `mana − cost` to the bit (gameplay.md 8.0, run 7140). Heal and buff actions are chosen by HealEntity / BuffEntity (gameplay.md 4.3.5).
- [unconfirmed] The ruin's look for its 6 s (section 4.8a); the port shows the fallen pieces.

- [O] Relation codes 2 vs 3: the relation enum is read by 0x556760: `neutral` 0, `enemy` 1, `ally` 2, `same` 3 (MCP procedure_pseudo_code ev_710548070539691e5dffeeb6fdb627193ee9984f87dc906f0bbc8690a5c38200). 2 is an allied kingdom, 3 the same kingdom.

### 4.12 The spawn stat roll

- RPGModule's ctor 0x66d700 sets the roll flag +0x1a4; notify 7 (0x66da70) calls
  0x66d5a0, which, while the flag is set and the owner passes the class test 0x572060,
  clears it, calls 0x66c840(module +0x104, *(module +0x100)) and sends notify 0x35 (the
  maximum health and mana are re-read keeping their ratio). [O exe decompile-all
  0x66d5a0, 0x66da70, 0x66d700; callers of 0x66c840 are 0x66d5a0 and 0x4ae6d0, REA
  procedure_callers ev_67642fcfe76eab57b6453a80cadaf01d6f7e77cb4d9d4e932516bde671052976]
- 0x66c840(dst, base) makes four synced draws in the order agility, strength, stamina,
  intellect. Each is `r = (state >> 8) % 11 - 5` (the `mul 0xba2e8ba3; shr 3` divide by
  11), and the stat is `max(r, _ftol2(1.0 - base))`, stored as f32: the block lies in
  -5..5 and keeps `base + rnd >= 1`. [O REA read_function_instructions
  ev_95428aab7f038da905087840b085107a33a64c449f54ca8e96f37c71cc7a6234; 0x7f3840 is the
  CRT float-to-int helper (decompile-all text, REA address_name
  ev_200355acb6367699788975f0c174e82764412b679f29a00337b32b72f5e8dc76); R: 61 of 61
  recorded rolls] Port: `m2_sim::combat::roll_random_stats`, called by the world when
  it spawns a hero (`roll_spawn_stats` in `crates/m2/src/world/mod.rs`).
- Only heroes roll [R: every recorded roll was a `hero_*` unit, every other unit's block
  is zero; I: the class tag at 0xacb734 read as `hero`]. The block lives at RPGModule
  +0x104 (interface +0xec): str, agi, int, sta, then the rest of a 14-float block.
- RPGModule layout used by the recorder [R]: +0x28 an EffectorParams (vtables at +0x28
  and +0x2c) whose first block at +0x30 is the cache (guard_veteran's halberd dps_hth 1
  at +0x4c, hero_dwarf's armour defences 20/30/30 at +0x58..+0x60) and whose second block
  at +0x98 stayed neutral; +0x100 the rpg_params row; +0x104 the random block.
- [U] The `speed` effect's second stat.
- [U] The spell damage path (outside UnitAction).
- [U] Mana regeneration.
- [U] The remaining perk block types.
- [U] The listeners of the HP events.

---

## 5. Animation timing and FSM

### 5.1 Clock and order

- Animation runs on **game time** [O]. `eStateAnimator` and `eBlendAnimator` advance by `eQuantImpl::delta`; nothing advances while paused.
- [I] Per-quant order, from observed bucket and notify order:
  1. `xBone::eAnimationSystems` (scene bucket 1, priority -1) quants every animation system, after the priority-0 extenders of bucket 1.
  2. Entity NC_Quant (notify 9) runs **AnimationsFSM** (frame events, speed scaling, deferred requests) and **FootMover**.
- Render-time `CommitAnimation` (`app` 0x10014a49) only commits poses.

### 5.2 Clip playback rate [O]

- `fps = 50.0 * S` (loader tail `scene` 0x100204f7; the ctor sets S = 1.0).
- Shipped data: 2611 of 2675 binary clips use `{speed 0.6}` = 30 fps. All 130 `anim.inc` files use 0.6. 64 `.def` clips differ (0.2 to 1.0; one has no speed and runs at 50 fps).
- `duration{frames N}` gives `S = (L+1)/N`; `duration{percent P}` gives `S = P*0.01`.
- `L = FRMS count - 1`.
- `Duration(mul) = (L+1)/(fps*mul)` (0x100206d0).
- `autostart` clips (56, all in `.def` files) loop at `START|LOOP` speed 1.0.
- Smoothing, `movement` (root motion) and `dynamicspeed` are unused by shipped data.

### 5.3 `eStateAnimator` [O]

- **`Quant`** (0x1001f190):
  ```
  if speed == 0 { return 3 }
  saved = speed; Apply()
  if frame < 0 || frame > L { STOP }                 // tests the PRE-advance frame
  else { frame += fps * delta * speed }
  if stopped { looped ? (START|NO_SMOOTH|LOOP at saved; return 2) : return 0 }
  return 1
  ```
  A looped restart begins at exactly frame 0 and drops the overshoot.
- **START** (0x1001f920):
  - `|v| < 1e-5` gives a warning, returns false, and `NotifyEnd` is sent at once.
  - Forward starts at frame 0; reverse starts at L.
  - **`Quant` runs immediately inside START.**
- **SET_SPEED** applies only while running.
- **`Apply`** walks keys and processes each key once (bone visibility entries). Interpolation `t = (frame - k0)/(k1 - k0)`; slerp and lerp of carried-forward poses.
- [I] **End timing:** at a constant step `s = fps*dt*speed`, the end is detected on tick `floor(L/s) + 1` after start.

### 5.4 Blend ("pose") animator [O]

- **START:** `duration = ANM_TIME ? value : 0.001`.
- **Capture:** if the source is already close (translation < 0.5, angle < 0.1 rad), the duration is forced to 0.001 and the blend completes inside START.
- **`Quant`:** `time += delta`; linear weight `clamp(time/duration)`; finished when `time >= duration`.
- The frame getter returns `time` in seconds.

### 5.5 `eAnimationSystem` [O]

- **`Quant`** (0x10023a90): status 0 or 2 → `NotifyEnd(tag, id)` sends `NS_AnimationEnd` synchronously. Afterwards it deletes animators that are inactive and not resumable.
- **`Operation`** creates animators on demand. Failure → synchronous `NotifyEnd`. Instanced skeletons get `ANM_SIMULATE`: time advances but there is no pose output.

### 5.6 FSM WorkState (`AnimationsFSM`) [O]

- **`StateWork`** keys:
  - `pose`, `looped`, `random`, `SyncNotifyStart`/`Finish`;
  - up to 5 `AnimName {speed, count, frame i TAG}` entries, each with up to 15 events.
- **Random pick** (0x4c87b0): synced LCG, `r = ((s>>8) % 100) * 0.01`; the first entry with `r <= cum` wins. `count` is a weight. Without `{random}` the first entry is always used.
- **`StartAnim`** (0x4c8930) calls `Start(tag, START | (pose ? TIME : 0), entry.speed, POSE_FINISHED)`:
  - For pose states, `speed` is the blend duration in seconds (e.g. `pose_to_walk` 0.25 s).
  - For clip states it is the animator speed multiplier.
  - An active animator holds the FSM thread `tread_pose`.
- **Enter:** set the WorkState, send SyncStart (notify 0x37, value 0), then `StartAnim`.
- **Exit:** stop the animation (interrupted), clear the WorkState, send SyncFinish (notify 0x37, value 1).
- **Frame events:** `round_half_away(frame) >= event.frame` fires notify 0x38 `{tag, interrupted}`. At the end, everything flushes; `{frame -1}` events fire as notify 0x37 with value 2.
- **On `NS_AnimationEnd`** (event `POSE_FINISHED`): `ThreadStop`, flush, and if looped and not interrupted, `StartAnim` again in the same tick. The FSM never passes `ANM_LOOP`.
- **Walk scaling, every tick:** with a real SpeedProperty that is moving and `|factor - 1| > 1e-5`, `speed = entry.speed * factor * m2Animation_MoveFactor (0.75)`. `SetSpeed` is called if the value changed by more than 1e-5. There is a discontinuity at a factor of exactly 1.0.
- **Example:** guard walk = 50 * 0.6 * 1.3 = 39 fps, independent of gait speed.

### 5.7 eFsm core [O]

- **Phases:** 0 enter → 1 wait for threads → 2 in state → 3 exit → 4 wait → 5 next. `Quant` loops while transitioning.
- `OnStateChange` clears the thread list before calling the hook.
- **Requests** (notify 0x36) are deferred to the next NC_Quant (byte 0x9b89ca = 1; the latest tag wins).
- **`HandleRequest`:**
  - BFS from the current state to the nearest enabled state carrying the tag. Successors come from `from` lines, are visited last to first, and are filtered by the +0x44 list.
  - The current state re-enters if it matches.
  - Then `StartPath` and an immediate `Quant`.
- **Subsets** (notify 0x39): `enabled` = the last matching rule; untagged states stay enabled.
- [I] The gated FootMover re-sends `'move'` every tick, which can cut `pose_to_*` blends short.

### 5.8 Open animation questions

- [U] `dynamicspeed` integration.
- [U] `uv` animations.
- [U] eFsm `CanStart` and Request priority semantics.
- [U] The source keyword for the +0x44 filter list.

---

## 6. Per-quant order summary

Order inside one `NextQuant`. [O] except where marked [I].

1. `SpeedUpdate`; `time += trunc(delta*1000)`; `current = time`.
2. Event 0x3308, global router:
   1. MP `UpdateInQuant` (user actions for this turn).
   2. InfrequentQuantManager game sections (Vision 0.5 s, KeepPopulation 1.5 s, Upgrades 0.5 s [O, 1.12]).
   3. Other global handlers [I order].
3. Event 0x3308, scene router → `eScene`:
   1. UID requant.
   2. Bucket 1, priority 0: Game managers.
   3. Bucket 1, priority -1: triggers, timers storage, Inventions, spawns, **bone animation**.
   4. NC 8 to all quantables.
   5. Bucket 2: FootFXRender, then Quests.
   6. **NC 9 to all quantables**: Behaviour (AI cadence), FootMover (locomotion), AnimationsFSM (FSM, events, deferred requests), ActionManager watchdog, Missile flight, Death, and others. Within an entity, the order follows the notify subscription list [I].
   7. Bucket 3: FogOfWar, SceneBars, lights.
   8. Purge deletes.
   9. Tail 0x1009dde0 [U].

Before `NextQuant`, still inside the synced context, events 0x3309 and 0x2722 have already fired (real-time infrequent timers, sound) — every frame, paused or not.

---

## 7. Implementation plan for the `m2-sim` crate

Order chosen so each step is testable against the constants and formulas above before the next one depends on it.

1. **`num` module.**
   - Helpers: f64 evaluation with f32 stores, `trunc0`, `round_half_away`.
   - The x87 time-advance quirk, with a unit test over q = 1..1000 for the 13-value set.
   - `Lcg { state, counter }` with synced and std instances, and an explicit `&mut` RNG handle passed to simulation code.
2. **`clock` module.**
   - `QuantControl`: delta/time, speed stack with per-quant ramp, pause set, inside stack.
   - Two drivers:
     - **(a) Faithful:** consumes a recorded `Vec<i32>` of frame ms and applies the clamps: [1,100], then <= 70, then ×speed into [1,1000].
     - **(b) Fixed q:** prefer 25, 40 or 50 ms; avoid 33 and 66.
   - Save/load fields and the priming quant.
3. **`sched` module.**
   - Explicit, fixed phase list reproducing section 6.
   - Scene extender buckets with stable descending-priority sort.
   - Entity notify lists (skip flags & 1 and the sender; stop on handled).
   - Quantable modes.
   - Event payloads never read for 0x3308/0x32f4/0x32f5.
4. **`timers` module.**
   - `set` / `start` / `periodic` (no catch-up) and the HR variant.
   - InfrequentQuantManager: shared sections, reverse fire order, 0x3305 reset.
5. **Data prerequisites** (in the data crate).
   - The XMLFileMerger-equivalent layered merge, with per-file merge rules.
   - Typed loaders: `rpg_params`, `unit_actions` (fixed effect order, required keys, enum fallbacks), `action_effects`, `perks`, `unit_decour`, `pp_profiles.set` (parser quirks), `obstacles.set`, `land_pp_types`.
   - FSM `StateWork` and `anim.inc`/`.def` clip parameters.
   - **Gate:** no gameplay numbers ship in the repo; everything loads from the user's install.
6. **`terrain` module.** Heightmap cell decode, the node/world mapping, slope level via the plane fit, `LandNormal`, and the placement modes.
7. **`pather` network.**
   - Obstacle insertion and inflation.
   - Terrain quadtree.
   - Segment clipping (start with an [I] inside-removal, behind a flag).
   - BSP built from the synced RNG; leaves and nodes; internal portals (and border portals once 0x100f8510 is traced).
   - Node factors and portal costs.
   - **Tests:** determinism given a seed, and factor values 1 / 3.25 / 3.5.
8. **`pather` queries.**
   - `EvaluateCost` (DDA integrator), `PassageCost`.
   - The linear-acceptance task.
   - Network goal: A*, partial-path rules, `BuildPath` (relaxation, costs, shortcut, destination-first output).
   - Dynamic enable/disable.
   - Lazy dirty-rect rebuild (initially a full rebuild of affected blocks).
   - The grid fallback last, since shipped data never reaches it.
9. **`loco` module.**
   - Trajectories (`eLine`, `eArc`, facing modes), `ePath::Build` flags, the Controller, `eCurveBuilder` (rotors, tangents, clean, passability, create).
   - Obstacle lookahead.
   - `FootMover` + `PathHandle` (`Update` / `Move` / `MoveStep` / `Rotate` / `FollowPath`, FindPath wrapper with escape search, repath and struck count), avoidance, `SpeedProperty` buffs.
   - **Test vectors:** radii, 60 fps turn step 0.0837758 rad, walk 0.04 m per quant.
10. **`anim` module.**
    - `StateAnimator` (immediate quant on START, pre-advance end test, looped restart), `BlendAnimator`, `AnimationSystem` with synchronous `NotifyEnd`.
    - WorkState (weighted pick on the synced RNG, frame events, flush rules, looped restart, walk speed scaling ×0.75).
    - `eFsm` (phases, threads, deferred requests, BFS, subsets).
    - `FootAnimFoot` gate and timers.
    - Pose output can stay stubbed: the simulation needs only frame/time, durations and events.
11. **`combat` module.**
    - RPG stat formulas, Level (generated thresholds), Health (locks, clamp, events).
    - `ComputeHit` (exp term A from the animation duration), `BuildHits`, `ApplyHit`.
    - Effects in fixed order, with knockback deferral and the HP/mana floor.
    - `Execute` (AoE gather, enchants, mana, cooldown), missiles, `CanUse` / score / choice, `ActionManager` marker flow and watchdog.
    - `Attacker` range and facing (swapped angle limits), perk `Test`.
12. **AI cadence hooks.** Behaviour first deadline, update gate with its synced draw, speed coupling under `m2AIFix1`. Vision and KeepPopulation via the infrequent manager.
13. **Multiplayer lockstep** (optional, last).
    - Client stats and turn deque, server issue formula, pause forwarding, 0x16 desync check (RNG draw counter + CRC).
    - Kept behind a trait so single player runs actions immediately.
14. **Validation.**
    - Golden tests for every constant and formula cited here.
    - Replay determinism: same q sequence + seed + actions gives the same RNG counter and state hash.
    - An open-questions ledger: every [U] item becomes a tracked issue with its address, resolved before claiming parity.

---

Return note: the relayed question was whether the native rebuild is finished. This step produced only the simulation spec above. It identifies the gaps that block "100%": the [U] items in sections 1.16, 2.10, 3.7, 4.9 and 5.8, plus implementing the plan above. Nothing in `D:\m2native` was edited.