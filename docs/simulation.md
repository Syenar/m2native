# Simulation

Traced from the shipped binaries with REA and capstone by one reverse-engineering agent per subsystem.
Each claim is labelled **observed** (seen in code or data), **inferred**, or **unknown**, and cites addresses.

Verification status: the animation-timing trace was re-checked by a second, adversarial agent (its corrections are applied below). The other four traces have not yet had that independent check, so treat them as provisional until the differential oracle (values recorded from the running game) or a second pass confirms them.

## Update loop and simulation tick

> **Checked against the running game.** 1,000 quants recorded on
> single_01 (`tools/oracle`, `crates/m2-sim/tests/oracle_tick.json`) match
> `m2_sim::clock` exactly. That includes the inferred x87 quirk: every 33 ms
> quant advanced game time by 32 ms.

_Scope: Main loop and simulation tick: xApp::eApplication / Game::Application frame loop, xScene::eQuantControl (time, delta, speed stack, pause set, inside-quant context), the eScene quant phases and extender ordering, how dt reaches extenders, Game::InfrequentQuantManager, game-speed UI, and Multiplayer.dll server-authoritative lockstep_

**Provisional** (single trace).

### Spec

M2-SIM TICK LOOP SPEC (clean-room, from Majesty2.exe + app/scene/gembase/base/Multiplayer DLLs)

0. MODEL
- The original uses a variable timestep in integer milliseconds. Each rendered frame runs at most one simulation quant. Systems never receive dt as a parameter; they read a shared clock (eQuantImpl::current u32 ms, eQuantImpl::delta f32 s, eQuantImpl::inside bool). In Rust, pass &QuantClock (inside a SimCtx) to every system.
- The deterministic simulation is a pure function of the sequence of per-frame quant lengths q (i32 ms), the speed-stack and pause events, and the user actions keyed by turn. The wall clock belongs only to the host.

1. STATE
struct QuantClock { time_ms: u32 /*eQuantControl+0x40 == eQuantImpl::current*/, delta_s: f32 /*eQuantImpl::delta*/, quant_ms: i32 /*+0x48*/, inside: bool }
struct SpeedEntry { target: f32, rate: f32, steps: f32, id: OwnerId }
struct QuantControl { clock: QuantClock, speed_scale: f32 /*init 1.0*/, speeds: Vec<SpeedEntry> /*back = active*/, pauses: BTreeSet<OwnerId>, inside_stack: Vec<bool> }
QuantControl::new(): time_ms = 0, current = 0, speed_scale = 1.0, quant_ms = 1 (QuantReset). One instance per scene.

2. HOST FRAME (not deterministic)
frame():
  if last == 0 { last = now() }                              // first frame => ms = 1
  let t0 = now(); let elapsed = now() - last;
  let ms = (elapsed_ms_f32(elapsed) as f64).trunc().clamp(1, 100) as i32;   // ToMs returns f32; _ftol2 truncates
  app_quant(ms);
  last = t0;                                                 // t0 was read BEFORE the quant, so quant and render time count toward the next frame
  render();                                                  // inside_push(false): std RNG; CommitAnimation; UI; Present
  // No sleep and no fps cap (pro_sleepRender = 0).

3. app_quant(ms):
  let mut q = if mp_active { mp.update(ms, real_dt) } else { ms };
  if q <= 0 { return; }
  q = q.min(70);
  if qc.paused() { scene.extender("sound").quant(); }
  qc.delta_quants(q);
  ui_update();
  qc.inside_push(true);                 // synced RNG; FPU default control word
  emit(EV_FRAME_3309, q);               // every frame, even paused: real-time infrequent timers, UI
  emit(EV_SOUND_2722, q);
  if !qc.paused() { qc.next_quant(); }
  qc.inside_pop();
  camera_update();
  emit(EV_FRAME_DT_6AD000, q as f32 * 0.001f32);
  let now2 = now(); if !qc.paused() { real_dt = secs_f32(now2 - last_quant_ts); } last_quant_ts = now2;  // real_dt feeds MP stats

4. delta_quants(ms):
  let q = ((ms as f64 * self.speed_scale as f64).trunc() as i32).clamp(1, 1000);
  self.clock.quant_ms = q;
  self.clock.delta_s = q as f32 * 0.001f32;          // 0.001f32 == 0x3A83126F; one f32 rounding, same as x87 fstp

5. next_quant():
  self.speed_update();
  let adv = ((self.clock.delta_s as f64) * 1000.0).trunc() as u32;   // exact product, then chop
  // adv == q-1 for q in {33,66,132,147,257,264,294,505,514,528,551,565,588} (x87 PC53/64 behaviour; reproduce it)
  self.clock.time_ms = self.clock.time_ms.wrapping_add(adv);
  emit(EV_NEXT_QUANT_3308);   // handlers run in registration order:
    (1) mp.update_in_quant(): if MP: run+drop actions keyed -1, then actions keyed client.turn_n (key -1 is MP-only too)
    (2) scene: uid_managers.quant() (counter++, requant when > 0x3FFFFFFF); scene.quant()
    (3) later registrants in creation order: InfrequentQuantManager game-time sections, M2Fogmap, AnimPage, FogOfWarOpener, UI SpellCastControl/MagicPanel
  Recommendation: make this order an explicit, fixed phase list in m2-sim (MP actions -> scene -> infrequent timers -> others).

6. scene.quant():
  (debug busy-wait if dbg var > 0: skip)
  for i in 0..n1 { bucket1[i].quant() }           // n captured before each loop; extenders added mid-loop do not run this quant
  for e in quantables { e.notify(NC_QUANT_BEFORE = 8) }
  for i in 0..n2 { bucket2[i].quant() }
  for e in quantables { e.notify(NC_QUANT = 9) }
  for i in 0..n3 { bucket3[i].quant() }
  if pending_deletes { purge_deletes() }
  unidentified tail 0x1009dde0(this+0x4f4)
 update_quantables(): (order, prio) = ext.quant_info(); order 0 is never quanted; each bucket is sorted by (order, prio). The original uses std::sort; with 32 or fewer entries it is an insertion sort, which is stable, so use a stable sort and keep registration order for ties.
 quant_info table: default (0,0). (1,0): BuildingConstructor, AutofogZones, BuildingSpawnEffects, BuildingSpawnPlaceFinder, DaysCounter, EntityOpacityHelper, FogManager, GameGUIExtender, GameStatistic, GraveManager, HealthManager, KingdomAI, ProductionManager, ProhibitedBuildingsNations, QuestBannerManager, Magic::Wands, SafetyField, Sound::AskManager, AI::PartsObserver, RandomizerFlagPaintersEnabler, xHelper::eEvents. (1,-1): Inventions, SpawnProgramCollection, xHelper::eTriggers. (2,0): AI::FootFXRender. (2,-1): Quests. (3,0): Ui::SceneBars, Sound::SceneValidListenerInstantSnd, xView::eActiveLights. Whether priority sorts ascending or descending is OPEN.
 entity notify: per entity, per notify id, an ordered list of (ext_index, flags). Skip flags&1 and the sender. Call ext.on_notify(&mut n). Stop when n.handled (bit 31).
 quantables: entity mode (bits 17-18 of +0xb4): 0 auto (quantable iff some extender subscribes to NC_QUANT), 1 always, 2 never.
 All systems read ctx.clock.delta_s and ctx.clock.time_ms. Timers store absolute deadlines in game ms.

7. SPEED
begin_speed(id, target, steps): if scene_state.multiplayer { return }
  let i = find(id).unwrap_or_else(|| push(SpeedEntry{id, ..})); e.target = target; e.steps = steps;
  if self.paused() { self.speed_scale = target }  if i == back { speed_calculate() }
speed_calculate(): if let Some(b) = back { b.rate = (b.target - speed_scale) / b.steps; emit(0x32F4) }
speed_update(): if paused || speeds.is_empty() { return } let b = back;
  if (speed_scale - b.target).abs() <= 1e-5 { return }
  let mut s = speed_scale + b.rate;
  if b.rate < -1e-5 { if s < b.target { s = b.target } } else if b.rate > 1e-5 { if s > b.target { s = b.target } } else if s < b.target { s = b.target }
  speed_scale = s; emit(0x32F5); if (s - b.target).abs() <= 1e-5 { emit(0x32F4) /*reached*/ }
end_speed(id): if back.id == id { pop(); speed_calculate() } else { remove(id) }   // an empty stack keeps the last speed_scale
speed() = back.target or 1.0. steps = number of quants for a linear ramp.
UI (GameSpeedSwitcher): values [0.2, 0.5, 1, 2, 5] -> begin_speed(SWITCHER, v, 1.0); v < 1e-5 -> begin_pause(SWITCHER). TogglePause, GamePauser and Reset (event 0x3302) are no-ops in MP. Script SC_SetGameSpeed calls SetSpeed only for s > 0.
Latency: the new scale is reached in the next unpaused next_quant and used by delta_quants on the following frame. It applies immediately if paused.
AI coupling: when m2AIFix1 (default true), the Behaviour update period in game ms = trunc(speed() * 0.1 * 1000) (m2Behaviour_UpdatePeriod = 0.1).

8. PAUSE
begin_pause(id): let was = pauses.is_empty(); pauses.insert(id); if was { emit(0x331B, true) }
end_pause(id): if pauses.remove(&id) && pauses.is_empty() { emit(0x331B, false) }
paused() = !pauses.is_empty(). Owners: UI pauser, speed switcher (0x), MP client.
While paused: delta_s is still recomputed; 0x3309 and 0x2722 still fire; no time advance, ramp or scene quant; the 'sound' extender is quanted directly.

9. RNG / FPU CONTEXT
inside_push(b) / inside_pop(): top == true -> rng = SYNCED, FPU = startup control word; otherwise rng = STD. clock.inside = top (false if empty).
Rust: give sim code only the synced RNG (an explicit &mut handle) and UI/render a separate one. Note that 0x3309 and 0x2722 handlers run inside the synced context.
LCG: s = s.wrapping_mul(0x7FF8A3ED).wrapping_add(0x2AA01D31); count += 1; r24 = s >> 8; uniform01 = r24 as f32 * 2^-24 (5.96046e-8).
RandomParameter: base + ((r24 as f32 - 2^23) + 0.5) * spread * 2^-23, or base if spread == 0.

10. INFREQUENT TIMERS
subscribe(sub, interval_s: f32, realtime: bool) -> bool: false if already subscribed. Pick the list (game or rt). Reuse a section with |interval - x| < 1e-6 and 0 < count < 16, otherwise create one; push sub (max 16).
tick_game_list() on 0x3308 and tick_rt_list() on 0x3309: first delete sections with count == 0, then for each section:
  game: if next == 0 { next = current + trunc(r24 as f32 * interval * 2^-24 * 1000) /*synced rng*/; fire }
        else if current >= next { next += trunc(interval * 1000); fire }      // at most one fire per quant; next can lag behind
  rt: same with HR time (FromSecond) and the STD rng.
  fire: for s in subs.iter().rev() { s.on_infrequent() }
event 0x3305: every section's next = current.
Known game-time users: Vision::Sensor 0.5 s, KeepPopulation 1.5 s, unknown extender 0x53bcf0 0.5 s.

11. SAVE/LOAD
save: 'quant' = time_ms (u32); 'speed' = target of the speed entry whose id == QuantControl itself (if any), GameMode only.
load: time_ms = current = v; begin_speed(SELF, speed, 20.0).
After load, the loader calls delta_quants(10), then inside_push(true), next_quant(), emit(0x3309), inside_pop() (one priming quant).

12. MULTIPLAYER LOCKSTEP (server-authoritative; 1 turn = 1 quant)
client.update(ms, real_dt) -> i32:
  stats: 15-sample window of real_dt, drop the max, average -> ft_avg (init 0.02).
  every 0.1 s: send 0x14 { info: turn_n, ft: clamp(ft_avg, 0.0075, 0.2), stall_ratio } (stall/total accounting resets every 7 s).
  interval += (target_interval - interval) * 0.015 (interval init 0.02).
  front of deque (turn_limit, quant): pop when front.turn == turn_n; quant = front.quant (exact pop/read order is OPEN).
  if !deque.is_empty() && quant != 0 && now - last_turn >= interval { end_pause(CLIENT); turn_n += 1; if turn_n % 30 == 0 { send 0x16 { synced rng state, scene crc } } }
  else { timeout_check(2.5 s); begin_pause(CLIENT) }
  return if quant == 0 { 1 } else { min(trunc(quant * 1000), 200) }      // app then clamps to <= 70; speed is fixed at 1.0 in MP
client.on_0x0E(info_ms, actions, turn: i32, quant: f32): target_interval = info_ms * 0.001; if turn_n <= turn { deque.push((turn, quant)); actions_by_turn[turn].extend(actions) }
update_in_quant() (inside next_quant, before scene.quant): execute+drop actions[-1], then actions[turn_n].
server, every 0.05 s real time while !paused:
  maxN = max n; minFT = min ft; maxFT = max ft; maxStall = max stall; ref = argmin n (tie -> larger ft)
  if adapt { lat = if maxStall > 0.04 { (lat + 0.005).min(0.4) } else { lat - 0.003 } } lat = lat.max(-1.0)
  target = trunc(maxN as f32 + (1.0 + lat + 0.05 + maxFT) / minFT); target = min(target, last_sent + 10)
  budget = (target - ref.n) * ref.ft
  per client: info_ms = if ref { 0 } else { trunc(budget / (target - n) * 650) }; send 0x0E { info_ms, pending actions, target, ref.ft }
  lag report if (n - ref.n) * maxFT > 2.5
pause: client sends 0x17 { paused: bool, my_id }; the server sets its paused flag, issues once more, then stops issuing.

13. M2-SIM MODES
(a) Faithful: drive with a recorded or generated Vec<i32> of q and apply sections 3-5 exactly, including the clamps (1..100, then <= 70, then speed and 1..1000) and the q-1 time quirk.
(b) Fixed step (headless/tests): constant q. Prefer a q outside the quirk set (25, 40 or 50 ms; avoid 33 and 66). To emulate UI speed s, set q_eff = clamp(trunc(q * s), 1, 1000), and remember the AI behaviour period scales with speed().
Determinism: use f64 for the x87 exact products (ms*speed, delta*1000) and truncate toward zero; store f32 wherever the engine stores f32 (delta, speed_scale, rates).

### Findings

* **observed**: The top-level loop uses a variable timestep: eApplication::Run calls Init(), then loops while Working() returns true, then calls Done(). Each Working() call makes exactly one Quant(ms) call, and each Quant makes at most one simulation step (NextQuant). There is no fixed-step accumulator and no catch-up loop.  
  _Evidence:_ app.dll Run 0x10013730 calls vt+0x20, vt+0x24 and vt+0x28. Game::Application vtable 0x88025c: Init 0x403ea0, Working 0x403660, Done 0x4038f0, Quant 0x403560. Working calls vt+0x2c once at 0x4037d4. app.dll eApplication::Quant 0x10013a40 calls NextQuant at most once.
* **observed**: Per-frame order in Game::Application::Working: (1) return false if the quit flag this+0x14 is set; (2) KickScreenSaver and ProcessMessages; (3) event 0x13 carrying a window-focus bool; (4) xUi::Update, xHid::Update, xConsole::Update; (5) measure elapsed real time; (6) eScheduler::CheckUp(elapsed) if elapsed != 0; (7) ms = clamp(_ftol2(eHRTimeImpl::ToMs(elapsed)), 1, 100); (8) this->Quant(ms); (9) last = the timestamp read before the Quant; (10) 0x403490 writes an MP sync-dump ring (eSyncer 0xa0e758, 32 entries); (11) RenderScreen (vt+0x14) when the window is visible; (12) one-time start of the io cache thread. The game override never calls Sleep.  
  _Evidence:_ exe 0x403660-0x403845. Static last at 0xa0e820/0xa0e824 with guard 0xa0e828. On the first frame last=Current(), so ms=1. ToMs call at 0x4037a0, _ftol2 at 0x4037a9, clamp constants 1 and 0x64 at 0x403790/0x403798, call [edx+0x2c] at 0x4037d4, last=edi:ebx at 0x4037d8.
* **observed**: The real-time clock eHRTimeImpl::Current is rdtsc. At startup it is calibrated against QueryPerformanceCounter over at least 100 ms (Sleep(100) and retry if shorter), producing tickPerMSec. ToMs(t) = (t*10000/tickPerMSec)*0.0001f, ToSecond(t) = (t*100000/tickPerMSec)*1e-8f, FromSecond(s) converts via s*1000.0f.  
  _Evidence:_ base.dll Current 0x10002ec0 (rdtsc), BeginInit 0x100113d0, EndInit 0x10011330 (QPC/QPF, cmp ecx,0x64, Sleep 0x64, recursion), ToSecond 0x10002f00, ToMs 0x10002f40, FromSecond 0x10002f80, tickPerMSec 0x1001e208.
* **observed**: Game::Application::Quant(ms) runs these steps in order: q = Multiplayer::Update(ms, realDt=this+0x8c); return if q <= 0; on first use, this+0x90 = Current(); q = min(q, 70); if paused and a scene exists, call the scene extender 'sound'->Quant() (vt+0x24) directly; xApp::eApplication::Quant(q); send event 0x6ad000 with float q*0.001f. If not paused, this+0x8c = ToSecond(now - this+0x90); this+0x90 = now is set in all cases. So the effective per-frame cap is 70 ms; the 100 ms cap in Working is superseded.  
  _Evidence:_ exe 0x403560-0x403652: call [0x87c858] Multiplayer::Update, cmp edi,0x46, call 0x4030c0 (helper at 0x4030c0-0x403107 pushes the string 'sound' at 0x87ff14, E_Get, jmp [edx+0x24]), call app Quant [0x87cc6c], fmul 0.001 at 0x880134, push 0x6ad000, Paused check at 0x403615, ToSecond stored to +0x8c.
* **observed**: In single player, Multiplayer::Update returns ms unchanged. With a GameClient service (type 4) present, it returns 1 if the client's current turn quant (+0x20) is 0, otherwise min(trunc(quant_s*1000), 200).  
  _Evidence:_ Multiplayer.dll Update 0x1000c730. Service list 0x10093208; FindService type 4. Return helper 0x1000d650. _ftol2 0x10067d00.
* **observed**: xApp::eApplication::Quant(int ms) runs: qc = SE_Find(eQuantControl); qc->DeltaQuants(ms); xUi::Update(); qc->InsideQuantPush(true); event 0x3309(&ms); event 0x2722(&ms); if (!qc->Paused()) qc->NextQuant(); qc->InsideQuantPop(); then xSceneControl UpdateCamera(false). Events 0x3309 and 0x2722 fire every frame even while paused, and they run inside the synced-RNG context.  
  _Evidence:_ app.dll 0x10013a40 (decoded earlier in this session); scene.dll InsideQuantPush 0x100ca2c0, InsideQuantPop 0x100ca0c0.
* **observed**: DeltaQuants(ms): q = clamp(_ftol2(ms * speedScale), 1, 1000), where the product is exact on x87 and truncated; this+0x48 = q; eQuantImpl::delta = (float)(q * 0.001f), with 0.001f = 0x3A83126F rounded once at fstp. delta is in seconds (f32).  
  _Evidence:_ scene.dll 0x100c9a40: fild ms; fmul [esi+0x44]; call 0x1010ebc0 (_ftol2); clamp to 1/0x3e8; fild q; fmul [0x101abb30]; fstp [gembase delta 0x1001d6d0].
* **observed**: NextQuant runs: SpeedUpdate(); time(+0x40) += trunc(delta * 1000.0f) using fistp with RC=chop; eQuantImpl::current = time (u32 ms); then event 0x3308 is sent. Game time therefore advances by trunc(delta*1000), not by q.  
  _Evidence:_ scene.dll 0x100c9de0: call SpeedUpdate 0x100c9bd0; fld [delta]; fmul [0x1011b574]=1000.0f; or eax,0xc00; fistp; add [esi+0x40]; mov [current]; push 0x3308; eEvent::Send.
* **inferred**: Numerical consequence: in x87 53- or 64-bit precision, trunc(f32(q*0.001f)*1000) == q-1 for q in {33, 66, 132, 147, 257, 264, 294, 505, 514, 528, 551, 565, 588}. At 24-bit precision there is no mismatch. NextQuant runs right after xFpu::SetDefaultState, which restores the control word captured at app Init (presumably the process default, PC=53). So in the original, a 33 ms quant advances game time by 32 ms while delta is 0.033 s.  
  _Evidence:_ Computed in Python for all q from 1 to 1000 with f32 rounding at the store and an exact product. The control-word value at xFpu::Init (base 0x1000f7e0, stored at 0x1001e9d0) was not observed at runtime.
* **observed**: All float-to-int helpers are MSVC _ftol2/_ftol2_sse, which truncate toward zero (cvttsd2si when SSE2 is available, otherwise an fistp-based path).  
  _Evidence:_ exe 0x7f3840 (flag 0xb87c6c), scene 0x1010ebc0 (flag 0x101b2888), Multiplayer 0x10067d00 (flag 0x100ab430): each does cmp [sse2flag],0 then cvttsd2si.
* **observed**: FPU policy: xFpu::Init saves _control87(0,0) in eApplication::Init, after SetupSkipExts/SetupSkipFolders and before GlobalCreate('app.start'). xFpu::SetDefaultState = _control87(saved, 0xFFFFFFFF) and runs at every inside-quant(true) transition. render.dll also saves and restores the control word around IDirect3DDevice9::Reset.  
  _Evidence:_ base.dll Init 0x1000f7e0, SetDefaultState 0x1000f7c0, SetState 0x1000f7a0. app.dll 0x100139f2 calls Init. scene.dll 0x100c9da2 calls SetDefaultState. render.dll 0x100570a5 (GetStatus) / 0x100570f8 (SetState) around a vt+0x40 call that checks D3DERR_DEVICELOST/NOTRESET.
* **observed**: eQuantControl layout: +0x10 inside-quant bool stack; +0x24 vector of 16-byte speed entries {target f32, rate f32, steps f32, id}; +0x34 std::set of pause ids (size at +0x3c); +0x40 time in ms (u32); +0x44 speedScale = 1.0; +0x48 quantMs = 1. The ctor ends with QuantReset, which sets time = 0, eQuantImpl::current = 0, and for every registered eQuantCounter copies +4 into +8. eQuantControl is a per-scene extender.  
  _Evidence:_ scene.dll ctor 0x100ca010 (fld1 to +0x44, +0x48=1, call 0x100c9ab0), QuantReset 0x100c9ab0, dtor 0x100c9ec0 also calls QuantReset.
* **observed**: Pause is a set of owner ids. Paused() = set non-empty. BeginPause(id) inserts and sends event 0x331b(true) on the empty-to-non-empty transition. EndPause(id) erases and sends 0x331b(false) when the set becomes empty. While paused: DeltaQuants still updates delta; 0x3309 and 0x2722 still fire; there is no time advance, no SpeedUpdate, no 0x3308 and no scene quant; only the 'sound' scene extender is quanted (directly from exe 0x4030c0).  
  _Evidence:_ scene.dll Paused 0x1009da60, BeginPause 0x100c9e50, EndPause 0x100c9b20. app.dll 0x10013a40 Paused gate. SpeedUpdate 0x100c9bd0 returns early if [ecx+0x3c] != 0.
* **observed**: Speed stack. BeginSpeed(id, target, steps): no-op if xScene::state.Multiplayer(); otherwise find or push the entry for id, set target and steps, set speedScale = target immediately if paused, and call SpeedCalculate if the entry is the back. SpeedCalculate: if non-empty, back.rate = (back.target - speedScale)/back.steps, then event 0x32f4. EndSpeed(id): if it is the back, pop and SpeedCalculate; otherwise erase. Speed() = back.target, or 1.0 if empty. SpeedScale() = +0x44. ResetSpeed = BeginSpeed(this, 1.0, 1.0); nothing in the exe or scene.dll calls it.  
  _Evidence:_ scene.dll BeginSpeed 0x100ca110 (gate byte 0x101b1822), SpeedCalculate 0x100c9b80, EndSpeed 0x100c9f90, Speed 0x100c9af0, SpeedScale 0x1009c3f0, ResetSpeed 0x100ca2a0 (no xrefs; exe imports only Begin/EndSpeed/Speed).
* **observed**: SpeedUpdate (once per unpaused quant, before the time advance) does nothing if paused, if the stack is empty, or if |s - target| <= 1e-5. Otherwise s' = s + rate. If rate < -1e-5, s' = max(s', target); if rate > 1e-5, s' = min(s', target); if |rate| <= 1e-5 and s' < target, s' = target. Then speedScale = s' and event 0x32f5. If |s' - target| <= 1e-5, it calls 0x100c9a00 (target reached, event 0x32f4). An empty stack leaves speedScale at its last value; it is not reset to 1.0.  
  _Evidence:_ scene.dll 0x100c9bd0-0x100c9ca9: constants 1e-5 at 0x101236f8 and -1e-5 at 0x1011bd74, push 0x32f5, call 0x100c9a00. SpeedCalculate 0x100c9b80 returns early on an empty vector.
* **observed**: A speed change has one frame of latency. DeltaQuants (which uses speedScale) runs before NextQuant/SpeedUpdate, so with steps=1 the new scale is reached during the first unpaused NextQuant and is first used by the next frame's DeltaQuants. If paused, BeginSpeed applies the scale immediately.  
  _Evidence:_ Order in app.dll 0x10013a40 (DeltaQuants, then NextQuant); NextQuant calls SpeedUpdate first; BeginSpeed has a paused branch.
* **observed**: The speed gate byte 0x101b1822 is xScene::eState::Multiplayer() (state at 0x101b181c, field +6). Game speed therefore cannot change in multiplayer, and MP runs at speedScale 1.0 (a fresh eQuantControl per scene).  
  _Evidence:_ scene.dll ?Multiplayer@eState@xScene@@QBE_NXZ at 0x10003060 is 'mov al,[ecx+6]'. Static init 0x10114720 clears 0x101b1820-0x101b1829. BeginSpeed tests 0x101b1822 at 0x100ca115. Stage int at +8 (Ready==1, Loading==2).
* **observed**: UI game speeds are 0.2x, 0.5x, 1x, 2x and 5x (game_window.xml COUNTER_game_speed s_counter_values, hint #uiSpeedChange). GameSpeedSwitcher: OnCounterChanged parses digits and '.' with atof. A value below 1e-5 calls BeginPause(switcher) (zero-speed pause); otherwise it calls EndPause (unless the user pause +4 is active) and BeginSpeed(switcher, v, 1.0). SetSpeed(s) sets +8 = s, calls BeginSpeed(switcher, s, 1.0) and updates the counter text with suffix 'x'. TogglePause is a no-op in MP. Reset (on event 0x3302) calls EndPause/EndSpeed only when not in MP. Callers of SetSpeed: script SC_SetGameSpeed (only for s > 0) and script functions.  
  _Evidence:_ exe vtable 0x8a9378, ctor inline at 0x624995 (+8 = -1.0 from 0x882164), OnCounterChanged 0x5cb920, filter 0x5cb400, SetSpeed 0x5cb880, re-apply 0x5cb8d0, TogglePause 0x5cb380, Reset 0x5cb3c0 (handler 0x625060). BeginSpeed IAT 0x87d8e4 refs at 0x5cb8ac, 0x5cb904, 0x5cba2a. EndSpeed IAT 0x87d8e8 ref at 0x5cb3f5. SetSpeed callers 0x6e7b50, 0x6e7eb5, 0x551d70, 0x551da0, 0x5528a0. The m2tool expansions 0-3 XML has 'COUNTER_game_speed' around line 1596/1636.
* **observed**: Game::Ui::GamePauser pauses (0x476270) and unpauses (0x4762c0) through BeginPause/EndPause, and both are no-ops in MP. BUT_pause_big fires ToggleGamePauseAction.  
  _Evidence:_ exe vtable 0x8893d4, ctor 0x4761d0. game_window.xml BUT_pause_big uses MT_MOUSELCLICK to trigger ToggleGamePauseAction.
* **observed**: Game speed changes AI cadence. When m2AIFix1 is set (byte 0xabee0c, default 1), the AI Behaviour update deadline is current + trunc(Speed() * m2Behaviour_UpdatePeriod * 1000), with m2Behaviour_UpdatePeriod = 0.1 s (float 0xabed1c). At 5x, behaviours update every 500 game-ms. The simulation is therefore not invariant to the speed setting.  
  _Evidence:_ exe 0x4b68a0-0x4b6977 (Speed() IAT 0x87dc58 at 0x4b692e, fmul [0xabed1c], fmul -1000, fistp chop, stored to +0x44). Static inits 0x85dd50 ('m2AIFix1' = 1) and 0x85dbc0 ('m2Behaviour_UpdatePeriod' = 0.1). Called from Game::AI::Behaviour::OnNotify 0x4b6980.
* **observed**: Save/load: Store writes block 'quant' = time ms (u32), plus block 'speed' = the target of the speed entry whose id is the eQuantControl itself, if any, and only in GameMode. Load sets time and eQuantImpl::current from 'quant' and calls BeginSpeed(this, speed, 20.0), a 20-quant ramp that is a no-op in MP.  
  _Evidence:_ scene.dll Store 0x100c9ce0 (strings 'quant' 0x10123704, 'speed' 0x1011bf64), Load 0x100ca1a0 (float 20.0 at 0x1011fe90, call BeginSpeed at 0x100ca26e).
* **observed**: After a load, a priming quant runs. The exe loaders call DeltaQuants(10) (after a dead store delta=0.05), then eManager::Process with flag 0x20 runs InsideQuantPush(1), NextQuant, event 0x3309, InsideQuantPop.  
  _Evidence:_ exe 0x4129a0 and 0x412a50 (table 0x8819c0-0x8819d0; 0.05 at 0x8819dc). scene.dll eManager::Process 0x100bf550. QuantReset wrapper 0x412950.
* **observed**: The inside-quant context selects the RNG and the FPU state. If the top of the stack is true: xRnd::randomizer = &xRnd::synced and xFpu::SetDefaultState(). Otherwise randomizer = &xRnd::std. eQuantImpl::inside = top, or false when the stack is empty. RenderScreen pushes InsideQuant(false) around rendering, so the std RNG is used during render; it also calls xBone::CommitAnimation, xUi::Render, scene render and Present.  
  _Evidence:_ scene.dll InsideQuantChanged 0x100c9d80. app.dll RenderScreen 0x100149b0 (InsideQuantPush with arg 0 at 0x10014a3b, CommitAnimation 0x10014a49, Present 0x10014a79, InsideQuantPop 0x10014b4a).
* **observed**: The randomizer is an LCG: state = state*0x7FF8A3ED + 0x2AA01D31 (u32 wrap); counter(+4) += 1; output = state >> 8 (24 bits). eRandomParameter::Value = base + ((r - 2^23) + 0.5) * spread * 2^-23 when spread != 0.  
  _Evidence:_ gembase eRandomParameter::Value 0x100023b0. Inline copies in exe at 0x48f6d0, 0x48f960 and 0x4b6ab7. Globals: randomizer 0x1001d6c4, std 0x1001dc0c, synced 0x1001dc14.
* **observed**: Event dispatch order is registration order. eEventRouter keeps map<eventId, vector<eEventable*>>. Add appends if the handler is not already present. Process iterates forward over a count captured at entry and calls HandleEvent (vt+4). Removals during dispatch null the slot, and the vector is compacted after the outermost dispatch.  
  _Evidence:_ base.dll eEvent::Send 0x10010430 (global router 0x1001ee20), Process 0x10012750, Add 0x10012980, SetHandler 0x10012c50.
* **inferred**: Handlers for 0x3308 (NextQuant): Game::Application, registered in Application::Init; eScene, registered in eScene::Create on each map load; Game::InfrequentQuantManager; Game::M2Fogmap; Game::Animation::AnimPage; Game::FogOfWarOpener; Ui SpellCastControl; Ui MagicPanel. The Application registers at app init, before any scene exists. Its handler, Multiplayer::UpdateInQuant (which executes the turn's user actions), therefore runs before eScene's scene quant within the same NextQuant.  
  _Evidence:_ push 0x3308 + SetHandler at exe 0x4043f5 (inside 0x403ea0), scene 0x1009c5f8 (eScene::Create 0x1009c5b0), exe 0x48f40a, 0x4d2147, 0x52ef20, 0x59cb12, 0x5ad315, 0x5bcf1c (classes from vtables in the same functions). The order is inferred from registration time.
* **observed**: Multiplayer::UpdateInQuant runs only if the MP service list exists. It executes then deletes (vt+0xc Execute, then scalar dtor) all queued UserActions keyed -1, then, if MP is Initialized and a GameClient exists, those keyed by client.quantPackN (+0x48 = current turn). Each execution logs 'UserAction %1% executed'. In SP it does nothing.  
  _Evidence:_ Multiplayer.dll 0x1000acc0 (cmp [0x10093208],0, jmp 0x10020900 on mgr 0x10099090), 0x10020900-0x10020aa9 (key -1 at [esp+0x20], FindService(4), +0x48).
* **observed**: eScene::HandleEvent(0x3308) first requants the eUIDManagers at +0x4cc and +0x4e0 (counter +0x14 vs maxQuant 0x3FFFFFFF, then RequantTree(0)), then calls eScene::Quant. eScene::Quant runs: an optional debug busy-wait (global 0x101b0f8c > 0); eExtenders::Quant(1); NC_QuantBefore (8) to every quantable entity (vector +0x4f8); Quant(2); NC_Quant (9); Quant(3); PurgeDeletes if +0x4c8; then 0x1009dde0(this+0x4f4).  
  _Evidence:_ scene.dll HandleEvent 0x1009d390 (jump tables 0x1009d4a0/0x1009d4c0), Quant 0x1009d110. gembase eUIDManager::Quant 0x10004f90, maxQuant 0x1001157c = 0x3FFFFFFF.
* **observed**: Scene extender ordering. eExtenders has buckets for orders 1-3 (16-byte vectors at this+0x14, +0x24, +0x34). The all-extenders vector at +4 is order 0, never quanted. Quant(order) calls ext->Quant() (vt+0x24, no arguments) for i < count, with count fixed at loop start. UpdateQuantables clears the buckets, asks each extender for QuantInfo() (vt+0x34) -> {order, priority}, appends to bucket[order] if order != 0, then std::sorts each bucket with a QuantInfo-based comparator (insertion sort when there are 32 or fewer entries).  
  _Evidence:_ scene.dll eExtenders::Quant 0x100ce7f0, UpdateQuantables 0x100cec80, sort 0x100d0270 (cmp eax,0x20), comparator inline 0x100cf350 (calls vt+0x34, jg on [0] and [+4]).
* **observed**: Known QuantInfo values {order, priority}: default eExtender {0,0} (not quanted). Most Game:: scene extenders are {1,0} (0x542830): BuildingConstructor, AutofogZones, BuildingSpawnEffects, BuildingSpawnPlaceFinder, DaysCounter, EntityOpacityHelper, FogManager, GameGUIExtender, GameStatistic, GraveManager, HealthManager, KingdomAI, ProductionManager, ProhibitedBuildingsNations, QuestBannerManager, Magic::Wands, SafetyField, Sound::AskManager, AI::PartsObserver, RandomizerFlagPaintersEnabler. Others: {1,-1} (0x688b40) Inventions and SpawnProgramCollection; xHelper::eTriggers {1,-1}; xHelper::eEvents {1,0}; {2,0} (0x4e9ea0) AI::FootFXRender; {2,-1} (0x6678d0) Quests; {3,0} (0x5789d0) Ui::SceneBars and Sound::SceneValidListenerInstantSnd; xView::eActiveLights {3,0}; {0,0} (0x590560) Magic::M2CursorLoader.  
  _Evidence:_ Vtable slot 13 (+0x34) per class from classes.json RTTI vtables. Bodies: exe 0x542830, 0x688b40, 0x4e9ea0, 0x6678d0, 0x5789d0, 0x590560; scene 0x1000e480, 0x100ce3b0, 0x100bb640, 0x100d4ad0.
* **observed**: dt reaches extenders only through globals, never as a parameter. Scene extenders' Quant() and entity extenders' OnNotify(NC_Quant) read eQuantImpl::delta (f32 seconds) and eQuantImpl::current (u32 game ms). Timers store absolute game-ms deadlines and compare against current. The exe references current 129 times (IAT 0x87d090) and delta 52 times (IAT 0x87d0c8).  
  _Evidence:_ Mangled ?Quant@eExtender@xScene@@UAEXXZ (void(void)). Example Game::AI::FootMover::OnNotify 0x4ebf30: NC 9 calls 0x4ebb90 then eUIDManager::Quant; NC 0x26 (GetVelocity) = speed(+0x74) * [delta] * owner dir(+0x30). Behaviour deadline 0x4b68a0 and quant timer 0x48f760 use current.
* **observed**: Entity notifications. eNotify::Send walks a per-entity, per-notify-id list of 2-byte entries {extender index, flags}. It skips entries with flags&1 and the sending extender, calls ext->OnNotify (vt+0x24), and stops when the notify has bit 31 set (handled). Extenders can order themselves with NotifyFirst/NotifyBefore/NotifyAfter. Quantable mode is in entity +0xb4 bits 17-18: 0 automatic (quantable iff some extender subscribes to NC 9), 1 always, 2 never. UpdateQuantUsage sends event 0x32e8 plus NC_Quantable (0xa).  
  _Evidence:_ scene.dll Send 0x1005a840, then 0x1005a6e0 with callback 0x10059640. NotifyFirst 0x10059cd0, NotifyBefore 0x10059d20, NotifyAfter 0x10059d70. UpdateQuantUsage 0x10003db0. QuantUse 0x10059450.
* **observed**: Game::InfrequentQuantManager keeps two section lists: game-time (+8, ticked on 0x3308, so only on unpaused quants) and real-time (+0x18, ticked on 0x3309, every frame including paused). Subscribe(sub, interval_s, realtime) reuses a section with |interval - x| < 1e-6 and 0 < count < 16, otherwise allocates a 0x60-byte section {f32 interval, bool realtime, u32 nextMs, u64 nextHR, int count, sub[16]}. Each tick first deletes sections with count 0. Game-time tick: if next == 0, next = current + trunc(r24*interval*2^-24*1000) using the current (synced, inside the quant) randomizer, and the section fires immediately; else if current >= next, next += trunc(interval*1000) and it fires. Real-time sections do the same with eHRTime and xRnd::std. Firing calls the subscribers in reverse array order (vt+4). Event 0x3305 sets next = current for all sections.  
  _Evidence:_ exe ctor 0x48f400 (SetHandler 0x3308/0x3309/0x3305), HandleEvent 0x48f390, list tick 0x48f2d0, section tick 0x48f190, quant timer 0x48f760, random-phase init 0x48f6d0, HR timer 0x48f920, Subscribe 0x48f450, StackArray<16> add 0x48f7d0, reset 0x48f030.
* **observed**: Game-time infrequent subscribers: Game::AI::Vision::Sensor every 0.5 s (0x52a9b0); Game::KeepPopulation every 1.5 s (0x53e780); an unidentified extender at 0x53bcf0/0x53bdb0 every 0.5 s. Real-time subscribers are UI, at 0.04, 0.2, 0.5 and 1.0 s.  
  _Evidence:_ Subscribe call sites 0x52aa2c (0.5 at 0x880130, realtime 0), 0x53e74f/0x53e82d (1.5 at 0x883334, 0), 0x53bd43/0x53bee2 (0.5, 0); realtime=1 at 0x5c9dee, 0x5dd90f, 0x5e2a91 (0.04), 0x5e599c (0.2), 0x5f315e, 0x5f3ee2, 0x6239e7, 0x625105, 0x65ec1b.
* **observed**: Bone animation uses eQuantDistributor, a scene extender that runs ApplyChanges, calls vt+0xc on each registered client, then runs ApplyChanges again. xBone::eAnimationSystem::Quant advances its animations, sends NotifyEnd for finished ones, and registers or unregisters itself with the distributor depending on whether it still has active animations. CommitAnimation runs at render time.  
  _Evidence:_ scene.dll eQuantDistributor ctor 0x1000fca0, Quant 0x100caa40, Update 0x100caa80; eAnimationSystem::Quant 0x10023a90; app RenderScreen 0x10014a49.
* **inferred**: Event 0x2722 is a per-frame sound tick: its handlers are Game::Sound classes such as VoiceNotifier and LogLogic. Event 0x6ad000 (float frame seconds, sent after the quant) has 16 senders and consumers that were not traced.  
  _Evidence:_ push 0x2722 at exe 0x495fcc, 0x49c599..0x49c5d7, 0x49d265 (function 0x49d230 references the Sound::VoiceNotifier and LogLogic vtables). push 0x6ad000 sites include 0x4035dd, 0x452e69, 0x4caecc, 0x574edc, 0x63aa9e, 0x726739.
* **observed**: There is no default frame limiter. RenderScreen busy-waits after Present until frame ms >= pro_sleepRender (int 0x10031df0), whose default is 0 (disabled). The base eApplication::Working Sleep(3) is overridden by the game.  
  _Evidence:_ app.dll 0x10014a7f-0x10014aec (fild [0x10031df0], ToMs loop). Static init 0x10018cf0 ('pro_sleepRender' = 0).
* **observed**: MP GameClient, per frame inside Multiplayer::Update: (1) frame-time stats from realDt over a 15-sample window with the max dropped (avg +0x40, init 0.02); (2) every 0.1 s (m2TimeBetweenQuantReports) send msg 0x14 {Info = turn N, avg frame time clamped to [0.0075, 0.2], stall ratio}; (3) smoothed turn interval s18 += (s1c - s18) * 0.015 (m2QuantSmoothFactor; s18 init 0.02); (4) current quant comes from the deque front (turn, quant), popped when front.turn == N; (5) if the queue is non-empty, quant != 0 and now - lastTurn >= s18: EndPause(client), N++, and every 30 turns 0x10007bb0 sends msg 0x16 (synced RNG state + scene CRC); otherwise a timeout check (0x10008ad0, 2.5 s) and BeginPause(client). Stall/total accounting resets every 7 s. Result: at most one turn per frame, and one turn = one NextQuant.  
  _Evidence:_ Multiplayer.dll GameClient ctor 0x10008370 (BeginPause(client)), stats 0x10007a40, update 0x10007fd0, report 0x10007c90, sync 0x10007bb0. Fields +0x18/+0x1c/+0x20/+0x38/+0x3c/+0x40/+0x44/+0x48/+0x78. Console statics 0x1006d960-0x1006da50 (0.1 at 0x10093170, 0.015 at 0x100931a0, 0.05 at 0x100931d0, 2.5 at 0x10093200).
* **observed**: MP client receive, msg 0x0E: Info (ms) * 0.001 becomes the target turn interval s1c; then a list of UserActions (created by factory, loaded through vt+4); then int turn and float quant. If N <= turn, (turn, quant) is pushed to the deque and the actions are registered under key 'turn' (0x10020ac0).  
  _Evidence:_ Multiplayer.dll 0x10008540.
* **observed**: MP server, every 0.05 s of real time unless its paused flag (+0x18) is set, runs 0x10009930 over its clients (n +0x3f0, ft +0x3f4, stall +0x3f8): maxN = max n; minFT = min ft; maxFT = max ft; maxStall = max stall; ref = the client with min n (ties go to the larger ft). If the adapt flag (+0x6c) is set: lat = min(lat + 0.005, 0.4) when maxStall > 0.04, else lat - 0.003; lat = max(lat, -1). target = trunc(maxN + (1.0 + lat + 0.05 + maxFT) / minFT), capped at lastSent + 10. budget = (target - ref.n) * ref.ft. Payload = (target, ref.ft). Per-client Info = 0 for ref, otherwise trunc(budget / (target - n) * 650) ms. Clients with (n - ref.n) * maxFT > 2.5 are reported as lagging (0x10009440).  
  _Evidence:_ Multiplayer.dll server update 0x10009f00 (ToSecond vs [0x100931d0]), issuer 0x10009930: x87 stack decoded at 0x1000999d-0x10009b1c; constants 0.1 at 0x1006eaf8, 0.04 at 0x1006eb78, 0.4 at 0x1006eb74, 0.005 at 0x1006eb70, 0.003 at 0x1006eb6c, 1.0 at 0x10080330, 650 at 0x1006eb68; cap 'add ecx,0xa' at 0x10009aeb.
* **observed**: MP pause is server-mediated. Multiplayer::PauseGame(bool) makes the GameClient send msg 0x17 {Info = pause ? 1 : 0, stream: MySessionClientID}. On the server, the slot-8 setter (0x10009f70) sets paused flag +0x18 and, when the flag is true, issues one final command batch. Server Update then stops issuing commands, so clients run out of turns and BeginPause themselves.  
  _Evidence:_ Multiplayer.dll PauseGame 0x1000b440, then 0x10007e90 (eMessage 0x17). Server vtables 0x1006eeb4 / 0x100700b8 slot 8 = 0x10009f70. Update 0x10009f00 checks [esi+0x18]. Event 0x6c56c9 sender 0x10007e50.
* **inferred**: MP quant length: q_ms = min(trunc(ref.ft*1000), 200), then <= 70 in Application::Quant, then x speedScale (1.0 in MP). Since ft is clamped to [0.0075, 0.2], the MP step is 7-70 ms and is identical for all peers because it is part of the turn command.  
  _Evidence:_ Combination of 0x1000d650, exe 0x4035ad (cmp edi,0x46), report clamp in 0x10007c90, and the BeginSpeed MP gate.
* **observed**: gembase eQuantSpeeds is a separate 5-entry table: very_slow 3.6, slow 1.8, normal 1.0, fast 0.5, very_fast 0.3, with Mode(float) as an exact-match lookup. No module imports it, so it is not the game-speed mechanism.  
  _Evidence:_ gembase ctor 0x1000d0d0 (3.6 at 0x10011bbc, 1.8 at 0x10011bb8, fld1, 0.5 at 0x10011ba4, 0.3 at 0x10011bb4); names 0x10011544..; Mode 0x1000d060/0x1000d0a0; grep of all *.imp.txt found no importer.
* **inferred**: Low frame times quantize the speed setting. Because q = clamp(trunc(ms*speed), 1, 1000), any ms*speed < 1 becomes 1. At 0.2x with 3 ms frames the game runs at 0.33x, and at 0.5x with 1 ms frames at 1x. High frame times slow the game down: each frame is capped at 70 ms (x speed), so the game runs slower than wall-clock below about 14 fps.  
  _Evidence:_ Arithmetic consequence of DeltaQuants 0x100c9a40 and the clamps at 0x403790 and 0x4035ad.
* **unknown**: How fast animation advances (game time vs real time) and the base animation fps were not determined.  
  _Evidence:_ Only eAnimationSystem::Quant (scene 0x10023a90) and render-time CommitAnimation (app 0x10014a49) were examined. The animation clock source was not traced.

### Open questions

* Sort direction of extender priority inside a quant bucket: the comparator in scene.dll 0x100cf350/0x100d0270 uses jg on QuantInfo {order, priority}. Does priority -1 (eTriggers, Inventions, SpawnProgramCollection, Quests) run before or after priority 0?
* The x87 control word captured by xFpu::Init (base.dll, stored at 0x1001e9d0) is assumed to be the process default (PC=53), which produces the q-1 time-advance quirk. If the D3D device were created earlier without FPU_PRESERVE (PC=24), the quirk would disappear. Confirm the order of eScreen::Create (exe 0x4d4b2f path) relative to the eApplication::Init call at exe 0x40427e, or read the value in a live process.
* Exact runtime registration order of the 0x3308 handlers created after app init (eScene::Create re-registers on every map load, versus InfrequentQuantManager, M2Fogmap, AnimPage, FogOfWarOpener, SpellCastControl, MagicPanel). Dispatch follows registration order, so this decides whether infrequent timers run before or after the scene quant.
* Who sends event 0x3305 (resets infrequent timers) and event 0x3302 (GameSpeedSwitcher reset), and which consumers of 0x6ad000 (16 sender sites) and 0x3309 (30+ registration sites) touch simulation state?
* Do any 0x3309 or 0x2722 handlers consume the synced RNG? They run inside the quant context every frame, including paused frames, which would be a replay or MP desync hazard.
* MP client: exact pop-versus-read order of the (turn, quant) deque in Multiplayer.dll 0x10007fd0; the semantics of 0x10008ad0 (2.5 s timeout) and 0x10009060 (server pre-update); which server path handles msg 0x17 and calls the paused setter 0x10009f70; payloads of message types 0x15, 0x16 and 0x20.
* What the eScene::Quant tail call 0x1009dde0(this+0x4f4) does.
* Animation clock source and base fps: eAnimationSystem::Quant via eQuantDistributor versus render-time CommitAnimation. Is the clock game time (eQuantImpl::current) or real time?
* Does Present use vsync (D3DPRESENT_INTERVAL)? This shapes the typical q distribution in faithful replays.
* Implementations of the console and script speed commands m2SetGameSpeed, m2RestoreGameSpeed and sc_set_game_speed (strings at 0x898454, 0x898464 and 0x8bb764). Do they bypass the UI switcher? ResetSpeed has no callers in the exe or scene.dll.
* Purpose of eQuantCounter: QuantReset copies +4 into +8 for every registered instance.
* Is the speed quantization at high fps intended? When ms*speed < 1 it clamps to 1, so 0.2x at 3 ms frames runs at 0.33x. Should m2-sim reproduce it or use fixed q?
* The identity of the extender at exe 0x53bcf0/0x53bdb0 (0.5 s game-time infrequent subscriber), and the period of the second Behaviour timer at +0x48 (float 0xabed7c).

## Unit ground movement

_Scope: Game::AI::FootMover ground locomotion. This covers the FootMover extender and the PathHandle state machine in Majesty2.exe; the xPather::xLocomotion curve builder, ePath and eController in scene.dll; SpeedProperty/SpeedFactor speed buffs; the FootAnimFoot MOVE_PAUSE/MOVE_RESUME animation sync; avoidance; and the obstacle lookahead/repath logic._

**Provisional** (single trace).

### Spec

// FootMover ground locomotion: clean-room spec for m2native (Majesty2.exe + scene.dll)
// Tags: [O] observed in code or data (address given), [I] inferred, [U] unknown.
// Use f32 everywhere: the engine stores every intermediate to f32. Path logic is 2-D (x,y); z comes from entity placement (section 19).

// ============ 0. TIME BASE ============
// dt is eQuantImpl::delta, in seconds. Only scene.dll eQuantControl::DeltaQuants(n) writes it [O 0x100c9a40]:
//     ms = clamp(trunc(n as f32 * speed_scale), 1, 1000);  dt = ms as f32 * 0.001
// speed_scale is eQuantControl+0x44 (1.0 at ctor). The exe calls DeltaQuants(10) at map preparation
// [O 0x412a11, 0x412ad1], right after a dead store dt = 0.05.
// now_ms (eQuantImpl::current) += round(dt*1000) per quant [O 0x100c9de0].
pub const DT: f32 = 0.010;            // [I] normal play
pub const DEG2RAD: f32 = 0.017453292; // [O 0x88da90]

// ============ 1. DEFINITION (.def "Mover.FootMover") ============
#[repr(u32)] #[derive(Clone, Copy)]
pub enum SpeedMode { Walk = 0, Run = 1, Slow = 2 }  // [O enum table 0xac4f6c; -1 = invalid]
pub struct FootMoverDef {
    pub speed: [f32; 3],      // [walk, run, slow] in m/s; default [1.0; 3] [O ctor 0x4eca80]
    pub angle_speed: f32,     // deg/s; default 45.0 [O]
    pub step_length: f32,     // default 1.0; ONLY used for radii [O]
    pub move_mode: SpeedMode, // 'movemode'; default Walk [O]
}
// Example, guard: speed [2.5, 3.0, 1.5], angleSpeed 300, stepLength 2.
// Buffs and animation coupling need the ".speed_property" extender on the entity.

// ============ 2. TURN RADII [O 0x4eb460] ============
pub fn radii(step_length: f32, angle_speed: f32) -> (f32, f32) {  // returns (r_min, r_max)
    let r_max = step_length / (2.0 * (angle_speed * 0.008726646).sin()); // PI/360; no guard [O]
    (0.25 * r_max, r_max)
}
// Defaults: r_max 1.3065630, r_min 0.3266407. Guard: (0.5, 2.0).
// Recomputed on def load (0x4ec230) and on NC_Spawn (notify 7).
// Rotor levels: step = (r_max - r_min) * 0.2; level 5 = r_max; level 0 = r_min; level -1 = sharp corner (r = 0).

// ============ 3. MOVER ============
pub struct FootMover {
    def: FootMoverDef, r_min: f32, r_max: f32,
    cur_speed: f32,             // +0x74
    mode: SpeedMode,            // +0x78
    is_moving: bool,            // +0x90
    disabled: bool,             // +0x91, save token 'freezed'
    avoid_participant: bool,    // eIMover +0x20, default TRUE [O 0x421562]
    profile: Option<Profile>,   // +0x1c; radius() = profile.radius, or 1e-4 if none [O 0x4213d0]
    handles: Vec<PathHandle>,   // ids from a 10-slot UID manager
    anim: FootAnimSync,         // +0x7c, ONE shared by all handles
}
impl FootMover {
    // factor = entity SpeedProperty.factor, or 1.0 if absent
    fn speed_changed(&mut self, factor: f32) {
        self.cur_speed = self.def.speed[self.mode as usize] * factor;
    } // [O 0x4ebd30]
    fn set_speed_mode(&mut self, m: SpeedMode, factor: f32) {
        self.mode = m;
        self.speed_changed(factor);
    } // vt26 [O 0x4eb440]
    fn get_speed(&self, m: SpeedMode) -> f32 { self.def.speed[m as usize] } // vt27, raw [O 0x4ed610]
    fn on_spawn(&mut self, factor: f32) {
        (self.r_min, self.r_max) = radii(self.def.step_length, self.def.angle_speed);
        self.set_speed_mode(self.mode, factor);
        // re-register handle ids
    }
    fn set_disabled(&mut self, v: bool) {
        self.disabled = v;
        if v { self.stop_all(); }
    } // vt28 [O]
    // vt14 status_flags(h): returns 0x24 (NOT_FOUND | FAILED) while disabled. vt21 move(): refused while disabled.
    // NC_GetVelocity (notify 0x26) [O 0x4ebfaa] returns a PER-QUANT DISPLACEMENT, not m/s:
    fn velocity(&self, fwd: Vec3, dt: f32) -> Vec3 {
        if self.is_moving { fwd * (self.cur_speed * dt) } else { Vec3::ZERO }
    }
}
// Speed-mode policy [O]:
//   FIGHT -> stop_all + Run
//   PANIC -> stop_all + Run
//   idle / motive dispatch -> Walk
//   Slow is never chosen by code; only via def or savegame.
// NO acceleration: cur_speed applies instantly, and motion starts and stops at full speed [O].

// ============ 4. SPEED BUFFS [O] ============
pub struct SpeedProperty {
    is_moving: bool,      // +8
    factor: f32,          // +0xc, starts at 1.0
    last_anim_speed: f32, // +0x10, starts at 0.0
}
fn apply_speed_factor(e: &mut Entity, f: f32) {   // 0x4eadc0; no-op without the property
    let Some(p) = e.speed_property_mut() else { return };
    p.factor *= f;
    if (p.factor - 1.0).abs() <= 0.01 { p.factor = 1.0; }
    let f2 = p.factor;
    e.mover_mut().speed_changed(f2);
}
fn remove_speed_factor(e: &mut Entity, f: f32) {
    // identical to apply_speed_factor, with p.factor /= f
} // 0x4eae60
pub struct SpeedFactor { is_lock: bool /*true = not applied*/, factor: f32 } // vtable 0x8833b8
//   apply():  if is_lock  { is_lock = false; apply_speed_factor(e, factor) }   0x4eaf00
//   remove(): if !is_lock { is_lock = true;  remove_speed_factor(e, factor) }  0x4eaf30
// Sources:
//   effect 'speed' -> apply/remove(effect.value); it also scales one more stat [U]
//   effect 'roots' -> factor 0.001
//   party member -> SpeedFactor 1.5; apply when dist >= 15.0, remove when dist <= 10.0,
//     re-checked every 0.8 s (distance to leader [I])
//   console m2SpeedProperty_Apply / _Remove
// Save: 'moving' if is_moving; 'speed_factor' if |factor - 1| > 1e-5.

// ============ 5. PER-QUANT ORDER [O 0x4ebb90] ============
fn foot_mover_quant(m: &mut FootMover, e: &mut Entity, now_ms: u32, dt: f32) {
    let old_pos = e.pos;
    m.anim.tick(e, now_ms);
    let mut moving = false;
    for h in &mut m.handles {
        h.update(e, &mut m.anim, &m.params(), dt, now_ms);
        moving |= h.state == ROTATE || h.state == MOVE;
    }
    m.is_moving = moving;
    if let Some(p) = e.speed_property_mut() { p.is_moving = moving; }
    footfx(e, old_pos, moving); // [U 0x4e99a0]
}
// Animation rate (AnimationsFSM on NC_Quant -> 0x4c8a70) [O].
// prop = the SpeedProperty, or the default one (factor 1).
fn anim_speed_quant(prop: &mut SpeedProperty, tag: Tag, base: f32 /* FSM AnimName {speed} */) {
    let mut s = base;
    if prop.is_moving && (prop.factor - 1.0).abs() > 1e-5 { s = base * prop.factor * 0.75; }
    if (prop.last_anim_speed - s).abs() > 1e-5 {
        animations.set_speed(tag, s);
        prop.last_anim_speed = s;
    }
}
// At animation start [O 0x4c8930]: prop.last_anim_speed = base; start(tag, flags, base).
// cur_speed and step_length NEVER change the animation rate.

// ============ 6. ANIMATION SYNC, FootAnimFoot [O 0x420180..0x4206a0] ============
#[derive(PartialEq)] pub enum SyncTag { None, MovePause, MoveResume }
pub struct FootAnimSync { ready: bool, timer_ms: u32 /* 0 = off */, tag: SyncTag }
impl FootAnimSync {
    fn is_synced(&self, fsm: &Fsm) -> bool {
        self.tag == SyncTag::MoveResume && fsm.current_has_active("move")
    }
    fn start(&mut self, e: &mut Entity, fsm: &Fsm) {            // vt0 0x4203d0
        self.timer_ms = 0;
        if !(self.is_synced(fsm) && fsm.target_has("move")) {
            e.notify(0x36, "move");
        }
    }
    fn stop(&mut self, now_ms: u32, fsm: &Fsm) {                 // vt1 0x420320
        if self.tag == SyncTag::MoveResume && !fsm.heading_to("idle") /* [I] exact predicate */ {
            self.timer_ms = now_ms + 300;
        }
    }
    fn tick(&mut self, e: &mut Entity, now_ms: u32, fsm: &Fsm) { // 0x420540
        if self.timer_ms != 0 && now_ms >= self.timer_ms {
            self.timer_ms = 0;
            if !(fsm.current_has_active("idle") && fsm.target_has("idle")) {
                e.notify(0x36, "idle");
            }
        }
        self.ready = self.is_synced(fsm);
    }
    fn set_tag(&mut self, t: SyncTag) {                          // notify 0x37
        if t != SyncTag::None {
            self.tag = t;
            self.timer_ms = 0;
        }
    }
}
// Notify 0x37 comes from the FSM state's SyncNotifyStart/Finish.
//   guard move_default: start MOVE_RESUME, finish MOVE_PAUSE; idle_default: start MOVE_PAUSE.
// current_has_active(t): the current state (fsm+0x3c) has tag t and state flags bit0 is set
//   [O 0x531020; meaning I].
// target_has(t): the state def at the last index of the fsm+0x48 queue has tag t
//   [O 0x531060; meaning I].

// ============ 7. PATH HANDLE ============
pub const STOP: u32 = 0; pub const ROTATE: u32 = 1; pub const MOVE: u32 = 2; // NONE = 3; state/command enum
pub const PH_WORK: u32 = 2;  // phase enum: NONE / BEGINING / WORK / ENDING = 0..3
pub const ST_FOUND: u32 = 2;
pub const ST_NOT_FOUND: u32 = 4;
pub const ST_MOVING: u32 = 8;
pub const ST_DONE: u32 = 0x10;
pub const ST_FAILED: u32 = 0x20;
pub struct PathHandle {
    state: u32, command: u32, phase: u32,
    waypoints: Vec<Vec2>,   // TRAVEL order; the engine stores them reversed (last element = start)
    loco: LocoPath, ctl: Controller,
    offset: Vec2,           // lateral avoidance offset
    id: u32, flags: u32,    // flags bit0 = exact destination
    status: u32,
    dest: Vec2,
    orient: Vec2,           // look-at POINT
    arrive_radius: f32,     // -1 = off
    repath_request: bool,
    repath_count: i32,
    profile: Profile,
    look: Lookahead,
    start_blocked: bool,
}
impl PathHandle {
    fn init(&mut self) { // 0x4bc7f0
        self.status = 0; self.flags = 0;
        self.state = 0; self.command = 0; self.phase = 0;
        self.dest = Vec2::ZERO;
        self.orient = VEC2_ID; // [U] value
        self.arrive_radius = -1.0;
        self.repath_count = 0;
        self.clear_paths();
    }
    fn clear_paths(&mut self) { // 0x4bc2c0
        self.waypoints.clear();
        self.loco.clear();
        self.ctl.init(None);
        self.offset = Vec2::ZERO;
    }
    fn set_moving(&mut self) { self.status = (self.status & !0x30) | ST_MOVING; }
    fn zero(&mut self) { self.command = 0; self.state = 0; self.phase = 0; self.repath_count = 0; }
    fn done(&mut self) { self.status = (self.status & !0x28) | ST_DONE; self.zero(); }  // 0x4ba7f0
    fn fail(&mut self, a: &mut FootAnimSync) {
        a.stop(..);
        self.status = (self.status & !0x18) | ST_FAILED;
        self.zero();
    }
}
// Bits 2 and 4 are sticky; only init clears them.
// FootMover API (vtable) [O]:
//   set_destination +0x6c; set_arrival_radius +0x7c; set_orient +0x74; find_path -> find_path_wrapper
//   move():   refused if disabled; command = MOVE, then update() synchronously
//   rotate(): command = ROTATE, then update()
//   stop():   command = STOP, then update() -> FAILED if the handle was active
//   stop_all, release, create_path_handle (10 max)
// WalkTask [O 0x5243f0]: flags |= 1; set_destination; set_arrival_radius('distance'); find_path; move.
//   Its status [O 0x5243b0]: &0x10 -> Done (checked first), &0x24 -> Failed, else Running.

// ============ 8. UPDATE / ROTATE / MOVE ============
pub const STRUCK_COUNT: i32 = 5; // m2PathStruckCount
fn update(h: &mut PathHandle, e: &mut Entity, a: &mut FootAnimSync, p: &Params, dt: f32) { // [O 0x4bd150]
    if (h.state != STOP && h.command == STOP) || (STRUCK_COUNT > 0 && h.repath_count >= STRUCK_COUNT) {
        h.fail(a);
        return;
    }
    if !rotate_cmd(h, e, a, p, dt) { move_cmd(h, e, a, p, dt); }
}
fn rotate_cmd(h, e, a, p, dt) -> bool {   // [O 0x4bbfe0]
    if h.command != ROTATE { return false; }
    let (_, need) = heading_err(h, e, Heading::LookAt);
    match h.phase {
        0 => {
            if need && h.state == STOP {
                h.phase = PH_WORK;
                h.repath_count = 0;
                h.state = ROTATE;
                h.set_moving();
            } else {
                h.done();
            }
        }
        1..=3 => {
            if !a.ready { a.start(e) }
            else if !need { a.stop(); h.done(); h.phase = 0; }
            else { rotate_step(h, e, Heading::LookAt, p, dt); }
        }
        _ => {}
    }
    true
}
fn move_cmd(h, e, a, p, dt) -> bool {     // [O 0x4bc9d0]
    if h.command != MOVE { return false; }
    let old_phase = h.phase;
    if h.repath_request { find_path_wrapper(h, e, a); }
    if h.state == STOP || h.repath_request {
        build_locomotion(h, e, p);
        if h.repath_request && h.command == STOP && old_phase != 0 { a.stop(); }
    }
    h.repath_request = false;
    if h.command == MOVE { move_step(h, e, a, p, dt); }
    true
}

// ============ 9. MOVE STEP [O 0x4bbbc0] ============
fn move_step(h, e, a, p, dt) {
    let step = p.angle_speed * dt * DEG2RAD;                  // per-quant turn limit
    let (err0, _) = heading_err(h, e, Heading::PathCorner);
    let need_turn = err0.abs() > step;
    if h.phase == 0 {
        // arming quant, no motion
        h.state = MOVE;
        h.phase = PH_WORK;
        h.set_moving();
        h.repath_count = 0;
        return;
    }
    if !(1..=3).contains(&h.phase) { return; }
    if !a.ready { a.start(e); return; }                       // wait for the MOVE_RESUME sync
    let mut arrived = false;
    let cont = if !on_segment(h) && need_turn {
        rotate_step(h, e, Heading::PathCorner, p, dt);
        heading_err(h, e, Heading::PathCorner).0.abs() > step // [O 0x4ba860]
    } else {
        follow_path(h, e, p, dt);
        let c = on_segment(h);
        if c && 0.1 < h.arrive_radius {
            let d = e.pos.xy() - h.dest;
            arrived = d.x * d.x + d.y * d.y < h.arrive_radius * h.arrive_radius; // strict, 2-D
        }
        c
    };
    if cont && !arrived { return; }
    if h.ctl.is_end() || arrived { a.stop(); h.done(); }
    h.phase = 0;
}
fn on_segment(h: &PathHandle) -> bool {
    !(h.ctl.is_corner() || h.ctl.is_stop() || h.ctl.is_end())
} // [O 0x4ba710]

// ============ 10. HEADING [O 0x4bba00, 0x4bb8b0, 0x4bbaf0] ============
enum Heading { PathCorner, LookAt }
fn heading_err(h, e, m: Heading) -> (f32, bool) {
    let tgt = match m {
        Heading::PathCorner => {
            if !h.ctl.valid() || !(h.ctl.is_corner() || h.ctl.is_stop()) { return (0.0, false); }
            let c = &h.ctl;
            if !(c.seg == 0 && c.t == 0.0) && !c.is_end() && c.seg + 1 < h.loco.len() {
                h.loco.seg(c.seg + 1).tangent(0.0)
            } else {
                c.tangent()
            }
        }
        Heading::LookAt => {
            let v = h.orient - e.pos.xy();
            if v.len_sq() > 1e-5 { v / v.len() } else { Vec2::new(1.0, 0.0) }
        }
    };
    let err = wrap_pi(tgt.y.atan2(tgt.x) - e.fwd.y.atan2(e.fwd.x));
    (err, err.abs() > 0.0174533)                    // 1 degree [O DAT_009b5118]
}
fn wrap_pi(a: f32) -> f32 {                         // single correction [O]
    if a > PI { a - TAU } else if a < -PI { a + TAU } else { a }
}
fn rot(f: Vec3, a: f32) -> Vec3 {
    Vec3::new(a.cos() * f.x - a.sin() * f.y, a.sin() * f.x + a.cos() * f.y, 0.0)
}
fn rotate_step(h, e, m: Heading, p, dt) {
    let s = p.angle_speed * dt * DEG2RAD;
    let (err, _) = heading_err(h, e, m);
    e.set_placement(e.pos, Some(rot(e.fwd, err.clamp(-s, s))));
}

// ============ 11. FOLLOW PATH [O 0x4baa50] ============
pub const PATH_MODE: u32 = 0;           // m2PathMode: 0 curves, 1 polyline, 2 straight with no checks
pub const USE_OBSTACLE_CHECK: bool = true;
fn follow_path(h, e, p, dt) {
    if h.ctl.seg == 0 && h.ctl.t == 0.0 {
        h.start_blocked = h.look.blocked_at(&h.waypoints, 0, 0.0, &h.profile);
    }
    let n = land_normal(e.pos.xy());              // unit Vec3
    let v = p.cur_speed;
    let side = e.row1;                            // entity+0x3c = up x forward
    let c = (n.y * side.x - n.x * side.y) * v;    // equals -(n.xy . fwd.xy) * v when up = +Z
    let mut d = (v * v - c * c).sqrt();
    if v < 0.0 { d = -d; }
    h.ctl.move_to_end(d * dt);
    let tng = h.ctl.tangent();
    let pos = h.ctl.position();
    let fwd = rot(e.fwd, wrap_pi(tng.y.atan2(tng.x) - e.fwd.y.atan2(e.fwd.x))); // instant snap
    let new_pos = Vec3::new(pos.x + h.offset.x, pos.y + h.offset.y, 0.0);
    if PATH_MODE != 2 && USE_OBSTACLE_CHECK && !h.start_blocked {
        let b = h.look.blocked_at(&h.waypoints, h.ctl.seg, h.ctl.t, &h.profile);
        h.start_blocked = b;                      // 0x41f220 writes this same byte
        if b {
            h.repath_count += 1;
            h.repath_request = true;
            return;                               // the unit is NOT moved this quant
        }
    }
    let old = e.pos.xy();
    e.set_placement(new_pos, Some(fwd));
    if PATH_MODE != 2 { avoidance(e, &h.profile, old, new_pos.xy(), &mut h.offset, dt); }
    h.repath_count = 0;
}

// ============ 12. AVOIDANCE [O 0x41f760] ============
fn avoidance(me: &Entity, prof: &Profile, old: Vec2, new: Vec2, off: &mut Vec2, dt: f32) {
    let rs = prof.radius();                       // 1e-4 if there is no profile
    let mut rep = Vec2::ZERO;
    for o in scene.query_sphere(new, 2.0, 0x80) {
        let Some(om) = o.mover() else { continue };
        if !om.avoid_participant { continue; }
        if !om.is_moving() {
            let re = om.radius();
            if sqr_dist_point_segment(o.pos.xy(), old, new) < (rs + re) * (rs + re) {
                let to = o.pos.xy() - old;
                let mut push = if new == old {
                    norm_or_x(to)
                } else {
                    let d = new - old;
                    norm_or_x(Vec2::new(d.y, -d.x))
                };
                if to.dot(push) < 0.0 { push = -push; }
                push = push * dt;
                let t = o.pos.xy() + push;
                if !is_position_blocked(&om.profile, t) { o.set_placement(Vec3::new(t.x, t.y, 0.0), None); }
                *off = *off - push;
            }
        } else {
            let w = new - o.pos.xy();
            let l = w.len();
            let (l, dir) = if l <= 1e-5 { (0.0, Vec2::new(1.0, 0.0)) } else { (l, w / l) };
            rep = rep + dir * (rs / l.max(0.1));
        }
    }
    if rep.x.abs() <= 1e-5 && rep.y.abs() <= 1e-5 {   // relax back toward the path line
        let l = off.len();
        let u = norm_or_x(*off);
        rep = if l > 2.0 * rs { -u } else { -u * (l / (2.0 * rs)).sqrt() };
    }
    if rep.len_sq() > 16.0 { rep = rep * (4.0 / rep.len()); }
    *off = *off + rep * dt;
    let lo = off.len();
    if lo > 4.0 * rs { *off = *off * (4.0 * rs / lo); }
}
// norm_or_x(v): v/|v|, or (1,0) when |v| is about 0.
// is_position_blocked = xPather::IsPositionBlocked(eHandle(profile) with flag byte+9 |= 2) [O 0x421570].

// ============ 13. FIND PATH [O 0x4bc750, 0x4bc0c0] ============
fn find_path_wrapper(h, e, a) {
    h.clear_paths();
    find_path(h, e.pos.xy());
    h.status |= if h.waypoints_valid() { ST_FOUND } else { ST_NOT_FOUND };
    if h.state == MOVE {
        if h.status & ST_FOUND != 0 { h.repath_request = true; }
        else if h.status & ST_NOT_FOUND != 0 { h.fail(a); }
    }
}
fn find_path(h, pos: Vec2) {
    if PATH_MODE == 2 {
        h.waypoints = vec![pos, h.dest];         // then Setup(handle, 0)
        return;
    }
    let n = h.repath_count;
    if n < 1 && !is_position_blocked(&h.profile, pos) {
        normal_search(pos, h.dest, h.flags & 1 != 0, h.arrive_radius);   // 0x4bef60
    } else {
        if n > 1 {
            h.arrive_radius = h.arrive_radius.max(1.3f32.powi(n + 1) * h.profile.radius);
            h.flags &= !1;
        }
        escape_search(h, 2 * n, STRUCK_COUNT);   // 0x4bb910: random escape leg, then search
    }
    if !h.waypoints_valid() { escape_search(h, STRUCK_COUNT, STRUCK_COUNT); }
    if h.waypoints.len() == 2 && path_length(&h.waypoints) < 0.1 {
        h.waypoints.push(h.dest);
    }
}
// normal_search (0x4bef60):
//   from == to (|dx|, |dy| <= 1e-5) -> empty path, ok
//   radius <= 0 -> exact ? 0x4bed70 : 0x4bee00
//   radius > 0  -> (exact && 0x4beea0 area search) else 0x4bee00
// Escape point (0x4bae00): radius = ((x >> 8) * 2.98e-8 + 0.5) * 1.7^k * profile.radius,
//   LCG x = x * 0x7ff8a3ed + 0x2aa01d31. Query cost limit 100000. [U] search internals.

// ============ 14. LOCOMOTION BUILD [O 0x4bc8a0, 0x4bc460] ============
pub const MAX_ANGLE_DEG: f32 = 90.0;
fn build_locomotion(h, e, p) {
    if !h.waypoints_valid() || path_length(&h.waypoints) <= 0.1 {
        h.loco.clear();
        h.done();
        return;
    }
    if !build_inner(h, e, p) {
        h.loco.clear();
        h.status = (h.status & !0x18) | ST_FAILED;
        h.zero();
    }
}
fn build_inner(h, e, p) -> bool {
    h.offset = Vec2::ZERO;
    if (e.pos.xy() - h.waypoints[0]).len_sq() >= 0.1 { return false; }
    h.loco = if PATH_MODE == 0 {
        let q = if h.waypoints.len() > 1 { h.waypoints[1] } else { Vec2::ZERO };
        let mut w = q - e.pos.xy();
        w = if w.len_sq() > 1e-5 { w / w.len() } else { Vec2::new(1.0, 0.0) };
        let ang = (w.x * e.fwd.x + w.y * e.fwd.y).acos();
        let use_dir = h.repath_count == 0 && h.waypoints.len() >= 2 && MAX_ANGLE_DEG * DEG2RAD > ang;
        curve_path(&h.waypoints, p.r_min, p.r_max, use_dir.then(|| e.fwd.xy()), &h.profile)
    } else {
        polyline_path(&h.waypoints)   // 0x4bc400
    };
    let ok = if h.loco.len() != 0 {
        h.loco.build();
        h.ctl.init(Some(&h.loco));
        h.ctl.total > 0.1
    } else {
        false
    };
    h.look.reset();
    if ok {
        h.look.init(&h.waypoints, &h.loco);
        h.start_blocked = false;
    }
    ok
}

// ============ 15. CURVE BUILDER (scene.dll eCurveBuilder) [O] ============
// curve_path: builder(pts, r_min, r_max) [+ DirectionAtStart(dir)]
//   -> build_rotors -> clean_rotors -> check_passability -> create.
// Rotor: { p, n (unit), dir, level, entry, exit, entry_ok, exit_ok }
//   r = if level < 0 { 0 } else { r_min + level as f32 * (r_max - r_min) * 0.2 };  c = p + r * n
// Starting levels:
//   interior rotors: 5 (r = r_max)
//   end rotors: 5 only if a direction is given (start = forward when use_dir; the end direction is
//   never set by FootMover), otherwise -1 (r = 0)
// Interior normal [0x10105130], waypoint B with neighbours A, C:
//   t = norm(norm(B - A) + norm(C - B)); dir = cross(B - A, C - A) >= 0; n = dir ? (-t.y, t.x) : (t.y, -t.x)
// End rotor [0x10105280], direction d, neighbour Q: dir = cross(d, Q - P) > 0; n built from d the same way.
// Clamp [0x10105590]: lower level until |c - Q| >= r and |P - Q| >= r (Q = neighbour [I]).
// Tangents [0x10105630]:
//   rotor0.entry = pts[0] and rotorN.exit = pts[N], both valid.
//   For each i:
//     dd = c_i - c_{i+1}; same = (dir_i == dir_{i+1})
//     k = same ? r_i - r_{i+1} : r_i + r_{i+1}
//     solve unit n with n . dd = -k [0x10105410].
//       It fails if |dd.x| <= 1e-5 && |dd.y| <= 1e-5, or if the discriminant < 0.
//       Branch |dd.y| < |dd.x|: L2 = |dd|^2, S = sqrt(4 dx^2 (L2 - k^2)),
//         y0 = -(2k dy + S) / (2 L2), y1 = (S - 2k dy) / (2 L2), x = -(k + y dy) / dx.
//       The other branch swaps the roles of x and y.
//     v = dir_i ? (-n0.y, n0.x) : (n0.y, -n0.x);  n = ((c_{i+1} - c_i) . v > 0) ? n0 : n1
//     exit_i = c_i + r_i n;  entry_{i+1} = c_{i+1} + (same ? r_{i+1} : -r_{i+1}) n;  both flags true
//     on failure: exit_i = P_i, entry_{i+1} = P_{i+1}, flags stay false
// Clean [0x10105e00]: a rotor fails [0x10105310] if entry ~ exit, a tangent is invalid, sweep > PI,
//   or P is outside the sweep. The failing rotor and its neighbours lower their level; retangent;
//   repeat until stable.
// Passability [0x10106030]: a rotor whose cost >= 100000 gets level -1; then clean again.
// Create [0x10106e60]:
//   for r_i > 0: arc(entry_i -> P_i) and arc(P_i -> exit_i) about c_i; an arc is skipped if |from - to| < 1e-5
//   if i < N and |exit_i - entry_{i+1}| > 1e-5: line(exit_i, entry_{i+1})
//   if nothing was emitted: line(rotor0.exit, rotor1.entry)

// ============ 16. TRAJECTORIES (scene.dll) ============
// Line [O 0x10107c90]:
//   dir = |d|^2 > 1e-5 ? d / |d| : 0, with d = b - a;  len = |d|
//   pos(t) = a + dir * t * len [I];  tangent = dir
// Arc [O 0x10108210, pos 0x10107e80, tangent 0x101082a0]:
//   a1 = atan2(from - c); a2 = atan2(to - c)
//   if dir { if a2 < a1 { a2 += TAU } } else { if a2 > a1 { a2 -= TAU } }
//   a0 = a1; sweep = a2 - a1; len = r * |sweep|
//   pos(t) = c + r * (cos th, sin th), th = a0 + t * sweep
//   tangent = sweep >= 0 ? (-sin th, cos th) : (sin th, -cos th); facing mode 1 negates it

// ============ 17. LOCO PATH + CONTROLLER (scene.dll) [O] ============
pub const F_STOP: u32 = 0x100;
pub const F_CORNER: u32 = 0x200;
// build [0x101068a0]:
//   seg[0] |= CORNER
//   for each i:
//     if facing_i != facing_{i+1}: seg_i |= STOP
//     if tan_i(1) . tan_{i+1}(0) < cos(0.005): seg_i |= STOP and seg_{i+1} |= CORNER  (tan_i(1) is [I])
//   last |= STOP
//   seg_i.stop_dist = distance from path start to the end of the first STOP segment at or after i
struct Controller { seg: usize, t: f32, travelled: f32, total: f32 }
fn move_to_edge(c: &mut Controller, d: &mut f32) {   // forward case [0x10106af0]
    let l = seg_len(c.seg);
    let s = c.t * l;
    if s + *d < l {
        c.t = (s + *d) / l;
        c.travelled += *d;
        *d = 0.0;
    } else if c.seg == last {
        c.travelled = c.total;
        c.t = 1.0;
        *d = 0.0;                 // the overshoot is discarded
    } else {
        c.seg += 1;
        *d -= l - s;
        c.travelled += l - s;
        c.t = 0.0;
    }
    // backward (d < 0) is symmetric: clamp to t = 0 at seg 0; else seg -= 1, d += s, travelled -= s, t = 1
}
fn move_to_end(c: &mut Controller, mut d: f32) { // passes CORNER and STOP points [0x10106c20]
    while d != 0.0 { move_to_edge(c, &mut d); }
}
// is_stop   = (t == 1 && STOP) || (t == 0 && seg > 0 && prev STOP)
// is_corner = CORNER && t == 0
// is_end    = seg == last && t >= 1

// ============ 18. OBSTACLE LOOKAHEAD [O 0x41f040..0x41f750] ============
struct Lookahead {
    a: Vec<(f32, f32)>,  // <= 300 entries
    b: Vec<(f32, f32)>,  // <= 300 entries
}
// init [0x41f720]:
//   a = per waypoint segment, normalized cumulative length [u0, u1] (travel order)
//   b = the same per loco segment
//   denominator = max(total, 1.1920929e-7); values clamped to [0, 1]
//   a[0].0 = b[0].0 = 0; a[last].1 = b[last].1 = 1; start_blocked = false
// reset [0x41f2a0]: empties both tables.
// point_at(seg, t) [0x41f040]:
//   if a.len() != waypoints.len() - 1 { return ZERO }
//   u = clamp(lerp(b[seg].0, b[seg].1, clamp(t, 0, 1)), 0, 1)
//   find k with a[k].0 <= u <= a[k].1 (binary search)
//   f = clamp((u - a[k].0) / max(a[k].1 - a[k].0, 1.1920929e-7), 0, 1)
//   return lerp(waypoints[k], waypoints[k + 1], f)
// blocked_at(seg, t) [0x41f220] = is_position_blocked(profile, point_at(seg, t)), stored into start_blocked.

// ============ 19. PLACEMENT (scene.dll) [O 0x10003c80 -> 0x10003810 -> 0x100036e0] ============
// set_placement(pos, dir) sends Notify 0x1d; an extender may supply the matrix.
// Otherwise the mode is entity+0xb4 bits 9..11:
//   0  pos as given
//   1  z = LandAltitude(xy), upright
//   2  z = 0
//   3  z = WaterAltitude
//   4  z = LandAltitude(xy), up = LandNormal
// Basis [0x10004da0]: row2 = up; row0 = normalize(dir - (dir . up) up); row1 = up x row0.
// dir = None keeps the current rotation.

// ============ 20. CONSTANTS ============
// Turning and heading:
//   DEG2RAD 0.017453292; heading need threshold 0.0174533; PI/360 0.008726646
//   r_min = 0.25 R; rotor level step 0.2 (R - r_min); start level 5; corner break cos(0.005)
// Path tolerances:
//   arrival radius enabled when > 0.1; start snap |d|^2 < 0.1; min path length 0.1; min loco total 0.1; eps 1e-5
// Avoidance:
//   query radius 2.0, mask 0x80; rep clamp 4; offset clamp 4 rS; distance floor 0.1; relax knee 2 rS
// Repath:
//   struck count 5; repath radius 1.3^(n+1) r; escape 1.7^k; cost limit 100000; max start angle 90 deg
// Animation:
//   buff multiplier 0.75; idle delay 300 ms
// Buffs:
//   snap 0.01; roots 0.001; party 1.5 / 15 / 10 / 0.8 s
// Timestep:
//   DT 0.010 [I]
// Test vectors:
//   radii(1, 45) = (0.3266407, 1.3065630); radii(2, 300) = (0.5, 2.0)
//   guard at DT: turn step 0.05235988 rad per quant; walk 0.025 m per quant on flat ground


### Findings

* **observed**: FootMover instance layout and defaults. Size is 0x9c; the factory at 0x4ed040 does new(0x9c); the ctor is 0x4eca80 on top of the eIMover base ctor 0x421530. Fields: +0x14 owner; +0x1c eProfile* = 0; +0x20 avoid-participant byte = 1; +0x28 eUIDManager(capacity 10); +0x4c..+0x54 vector<PathHandle*>; +0x58/+0x5c/+0x60 speed[3] = 1.0; +0x64 angleSpeed = 45.0; +0x68 rMin; +0x6c R; +0x70 stepLength = 1.0; +0x74 curSpeed; +0x78 mode; +0x7c FootAnimFoot; +0x90 isMoving; +0x91 disabled; +0x94 footfx. The handles receive the params block at FootMover+0x58 (walk, run, slow, angleSpeed, rMin, R, stepLength, curSpeed, mode).  
  _Evidence:_ ctor 0x4eca80: in_ECX[0x16..0x18]=1.0, [0x19]=0x42340000 (45.0), [0x1c]=1.0. Base ctor 0x421530: mov [esi+0x1c],0; mov byte [esi+0x20],1. vtables 0x8912dc/0x8912b0/0x8912a8; SpeedChanged vtable 0x8912a0 with slot0 = 0x4ebd30. FootAnimFoot ctor 0x4206a0 (vtable 0x882da8). footfx ctor 0x4e9750.
* **observed**: speed[] is indexed by the speed-mode enum WALK=0, RUN=1, SLOW=2.  
  _Evidence:_ Static enum name table at 0xac4f6c is built at 0x4ed1a7..0x4ed448: {0,'WALK' 0x89125c}, {1 (ebx),'RUN' 0x891258}, {2,'SLOW' 0x891250}, {-1, default}. Guard .def has {speed 2.5 3.0 1.5}, so walk=2.5, run=3.0, slow=1.5.
* **observed**: The effective speed is curSpeed = speed[mode] * SpeedProperty.factor. If the entity has no .speed_property, the default static instance (factor 1.0) is used. curSpeed is recomputed by SetSpeedMode, by NC_Spawn, and by every Apply/RemoveSpeedFactor. GetSpeed(i) returns the raw speed[i] with no factor.  
  _Evidence:_ SpeedChanged 0x4ebd30; default property static 0xac4f54; SetSpeedMode (vt slot 26, 0x4eb440): +0x78=m then SpeedChanged; GetSpeed (vt slot 27, 0x4ed610); NC_Spawn branch of OnNotify 0x4ebf30 re-applies +0x78.
* **observed**: Mode policy. RUN is set after the FIGHT and PANIC behaviour notifies (each preceded by StopAll). WALK is set by the MotiveType dispatch and when returning to idle. No code calls SetSpeedMode(SLOW).  
  _Evidence:_ An exhaustive scan of vt+0x68 calls with immediate arguments found only 5 sites: 0x4b3dd6 RUN after Notify 0x39 'FIGHT' (fn 0x4b3d00, caller 0x50c631); 0x4b63a8 RUN after 'PANIC' (fn 0x4b6290, callers 0x4ee19d/0x4efa89); 0x4b3582 and 0x4b35f2 WALK (MotiveType dispatch 0x4b4080/0x4b5a36, Behaviour.cpp); 0x4b3ec5 WALK after StopAll and before the 'idle' notify (fn 0x4b3e30, caller 0x50c75b). Other writers of +0x78: the DDA loader 0x4ec230, the SDL 'movemode' token, and NC_Spawn.
* **observed**: Turning radii: R = stepLength / (2*sin(angleSpeed*0.008726646)) and rMin = 0.25*R, with angleSpeed in degrees. There is no guard for sin <= 0. Defaults give R=1.3065630, rMin=0.3266407. For the guard (stepLength 2, angleSpeed 300): R=2.0, rMin=0.5.  
  _Evidence:_ 0x4eb460(stepLength, angleSpeed, eax=&rMin, ecx=&R), raw bytes checked including fdivrp (de f1). The ctor uses the constant pi/8 (double at 0x891428). Recomputed in the DDA loader 0x4ec230 and inline in NC_Spawn at 0x4ec02e.
* **observed**: stepLength is used only in the radius formula. It does not set the animation playback rate or the movement speed.  
  _Evidence:_ No params+0x18 reads in the handle code 0x4ba590-0x4bf100. The only params reads are +0xc (angleSpeed: 0x4ba870, 0x4bbbe7), +0x1c (curSpeed: 0x4baac6), and rMin/R passed to the curve builder 0x4bc330. Animation speed comes from the FSM AnimName {speed} (guard walk 1.9).
* **observed**: angleSpeed (deg/s) sets the per-quant turn limit step = angleSpeed*dt*0.017453292. This clamps RotateStep, sets needTurn in MoveStep (|err| > step), and sets the turn-continue test (|err| > step). angleSpeed also defines R.  
  _Evidence:_ MoveStep 0x4bbbe7-0x4bbc06; 0x4ba860 (fld [params+0xc]; fmul [delta]; fmul 0.017453292; returns |err| > step); RotateStep 0x4bbaf0; delta multiply at 0x4bbb15.
* **observed**: While following the path, the facing snaps every quant to the path tangent with no rate limit: forward' = rot(forward, wrap(atan2(T) - atan2(forward))), z=0. angleSpeed only limits turning in place: at a CORNER/STOP/END point (rare except at path start) or for the Rotate command.  
  _Evidence:_ FollowPath 0x4bab52-0x4babd4: fpatan of tangent minus fpatan of [esi+0x34],[esi+0x30]; single wrap with pi/2pi (0x88da88/0x88da8c/0x882df8); fsincos; rotation matrix applied to forward; no clamp before SetPlacement 0x4bac74.
* **observed**: There is no acceleration or deceleration. Each quant moves curSpeed*dt*slopeFactor along the curve, from the first moving quant until the end. Overshoot past the path end is discarded (t clamps to 1), and Done is set in the same quant.  
  _Evidence:_ FollowPath 0x4baac6-0x4bab00 computes d from curSpeed directly; no velocity state exists in FootMover or PathHandle. eController::MoveToEdge 0x10106af0 on the last segment sets travelled=total, t=1, d=0.
* **observed**: Quant timestep source: dt = eQuantImpl::delta (f32 seconds, data init 0.001). Its only writers are scene.dll eQuantControl::DeltaQuants(n), which sets ms = clamp(ftol(n*SpeedScale), 1, 1000), +0x48 = ms, delta = ms*0.001, and two exe stores of 0.05. Each of those stores is immediately followed by DeltaQuants(10). SpeedScale (+0x44) is 1.0 at construction. NextQuant adds round(delta*1000) to current_ms.  
  _Evidence:_ scene 0x100c9a40 (DeltaQuants; fmul [esi+0x44]; clamp 1..0x3e8; fmul 0.001; fstp [delta] at 0x100c9a99). exe 0x4129ef/0x4129fb and 0x412aaf/0x412abb store 0.05 (0x8819dc), then push 0xa; call [0x87df4c] at 0x412a11/0x412ad1 under location flag 0x20. findref shows no other DeltaQuants references. Ctor 0x100ca010 (fld1; fstp [esi+0x44]). NextQuant 0x100c9de0. No other writes in gembase, scene, features, audio, pf or ps.
* **inferred**: In normal play dt is 0.010 s per quant. The 0.05 stores are dead. BeginSpeed/EndSpeed (game speed) change SpeedScale but delta is never recomputed afterwards, so game speed most likely changes the quant frequency instead.  
  _Evidence:_ Follows from the observed writer set above. The real-time pacing of NextQuant (app.dll eApplication::Quant) was not traced.
* **observed**: Arrival rule. After a FollowPath step, cont = onSegment(), re-evaluated. If cont and arriveRadius > 0.1, then arrived = (pos.x-dest.x)^2 + (pos.y-dest.y)^2 < r^2 (strict, 2D). If !cont or arrived: when IsEnd or arrived, anim.stop() and Done (status 0x10); phase is set to 0 in every case. arriveRadius defaults to -1 (disabled); WalkTask sets it from 'distance'. At the end the unit rests at path end + avoidance offset, not exactly at dest.  
  _Evidence:_ MoveStep 0x4bbc78-0x4bbcf5: fcomp 0.1 (0x88da84) vs [esi+0x7c]; fcompp r^2 vs d^2 with test ah,0x41; IsEnd call at 0x4bbcd5; Done 0x4ba7f0. Handle init 0x4bc7f0 sets +0x7c=-1.0.
* **observed**: Path tolerances. The unit must be within |pos.xy - pathStart|^2 < 0.1 of the path start, or the locomotion build fails (status 0x20). An invalid pather path, or one with Length <= 0.1, completes immediately as Done (0x10). The locomotion total length must be > 0.1.  
  _Evidence:_ 0x4bc4ac-0x4bc4e1 (start = last element of the reversed vector, fcomp 0.1, jp to fail); 0x4bc8a0 done/fail branches; 0x4bc6cf fcomp 0.1 on controller total.
* **observed**: Start-of-move latency. Move() (vt slot 21) sets command=MOVE and runs Update synchronously: BuildLocomotion, then MoveStep with phase 0. That is a motionless arming quant: state=2, phase=2, status=(status&~0x30)|8, repathCount=0. Later quants call anim.start() and do not move while FootAnimFoot.ready is false. Motion begins only when the sync tag is MOVE_RESUME and the current FSM state has tag 'move' with flags bit0 set. Exact landings on corners/stops and finished in-place turns also cost one phase-0 quant.  
  _Evidence:_ vt Move 0x4eba20; MoveStep 0x4bbd11-0x4bbd41 (phase 0 path) and 0x4bbc22-0x4bbc2a (ready test, then vt0 start); 0x4bbcf5 sets phase 0.
* **observed**: FootAnimFoot sync object (FootMover+0x7c). Fields: +4 ready, +8 entity, +0xc absolute ms timer, +0x10 sync tag. SetTag accepts only MOVE_PAUSE/MOVE_RESUME and clears the timer. IsSynced = tag==MOVE_RESUME && fsm.0x531020('move'). start: timer=0, then unless (IsSynced && fsm.0x531060('move')) send Notify(0x36,'move'). stop: if tag==MOVE_RESUME and the FSM is not already heading to idle, timer = now+300 ms. tick: if timer is set and now >= timer, clear it and, unless (0x531020('idle') && 0x531060('idle')), send Notify(0x36,'idle'); then ready = IsSynced.  
  _Evidence:_ 0x420180 IsSynced, 0x4203d0 start (vt0), 0x420320 stop (vt1), 0x420540 tick, 0x420500 SetTag (called from OnNotify 0x37 at 0x4ec186). Constants 0.3 at 0x9b0b84 and -1000 at 0x882da0. Tags 'move' 0xa0f68c, 'idle' 0xa0f688, MOVE_PAUSE 0xa0f6bc, MOVE_RESUME 0xa0f6c0. Notify 0x37 is sent by the FSM sync events 0x4c8340/0x4c83e0/0x4c85f0. Guard FSM: move_default has SyncNotifyStart MOVE_RESUME and SyncNotifyFinish MOVE_PAUSE; idle_default has SyncNotifyStart MOVE_PAUSE.
* **inferred**: FSM helper semantics. 0x531020(tag) is true when the current state (fsm+0x3c) lists the tag and state flags bit0 is set. 0x531060(tag) is true when the state definition at the last index of the fsm+0x48 vector (table fsm+0x18, stride 0x58) lists the tag. Read as: 'currently active in a state with the tag' and 'queued/target state has the tag'.  
  _Evidence:_ The code is observed at 0x531020-0x53104e and 0x531060-0x5310bd; the meaning (active vs queued) is inferred.
* **observed**: Animation playback rate is the FSM constant AnimName {speed} (guard walk 1.9; move_fight ag_walk 0.9; pose_to_walk 0.25), independent of curSpeed and stepLength. Only buffs change it. Every quant, if prop.isMoving and |factor-1| > 1e-5, then s = base*factor*0.75. If |prop.lastAnimSpeed - s| > 1e-5, it calls Animations.SetSpeed(tag, s) and stores s. At animation start, lastAnimSpeed = base.  
  _Evidence:_ AnimationsFSM::OnNotify 0x5316f0 case 9 calls 0x4c8a70; 0.75 = DAT_00abf274 (static init 0x85e3ea); start path 0x4c8930 calls eAnimationSystem::Start(tag, flags, anim.speed).
* **observed**: SpeedProperty extender ('speed_property'): +8 isMoving, +0xc factor = 1.0, +0x10 lastAnimSpeed = 0. Save writes 'moving' if set and 'speed_factor' if |f-1| > 1e-5.  
  _Evidence:_ Registered at 0x85fa30; factory 0x4eb050; vtables 0x891104/0x8910f4; size 0x14; save 0x4eaa20; load 0x4eabd0; default static instance 0xac4f54.
* **observed**: ApplySpeedFactor(f): factor *= f; if |factor-1| <= 0.01 then factor = 1.0 exactly; then mover.SpeedChanged(). RemoveSpeedFactor is the same with factor /= f. Both are silent no-ops when the entity has no SpeedProperty (default instance).  
  _Evidence:_ 0x4eadc0 / 0x4eae60. The mover is found through the eIMover extender id getter 0x41fdc0.
* **observed**: SpeedFactor helper: is_lock=1 means not applied. Apply: if is_lock then clear it and ApplySpeedFactor(factor). Remove is the inverse. Save tokens are 'is_lock' and 'factor'.  
  _Evidence:_ vtable 0x8833b8; Apply 0x4eaf00; Remove 0x4eaf30; save 0x4eab20; load 0x4eacf0.
* **observed**: Buff sources. Effect 'speed' calls Apply/RemoveSpeedFactor(effect value) and also scales an unknown second stat. Effect 'roots' applies factor 0.001. PartyMember owns a SpeedFactor of 1.5, applied when distance >= m2Party_AccelerateRadius 15.0 and removed when distance <= m2Party_TranquillityRadius 10.0, checked every m2Party_UpdatePeriod 0.8 s. Console atoms m2SpeedProperty_Apply/Remove act on all scene entities.  
  _Evidence:_ Effect tags at 0xa131a8 'speed' and 0xa131ac 'roots'; handlers 0x48a100 and 0x48ae00 (0x48ae45 calls 0x4eae60 with [edi+4]); roots constant at 0x88ac80. Effects are dispatched by Game::RPGModule (0x66c09c and others). PartyMember: vtable 0x883328, ctor 0x4233c0, factor at 0x883334, update 0x4c0130, radii at 0xabf004 and 0xabf034. Console: 0x4eb2e0->0x4eaf60 and 0x4eb330->0x4eafa0.
* **inferred**: The party distance is measured from the member to the party leader.  
  _Evidence:_ Inferred from 0x4c0130 structure; the operands were not fully traced.
* **observed**: FootMover::OnNotify dispatch. 0x37: SetTag. 7 (NC_Spawn): recompute radii, SetSpeedMode(+0x78), re-register handle ids. 9 (NC_Quant): Tick then eUIDManager::Quant. 0x26 (NC_GetVelocity): isMoving ? forward*(curSpeed*delta) : ZERO, which is a per-quant displacement, not m/s.  
  _Evidence:_ 0x4ebf30; the delta multiply is at 0x4ebfaa; the error string 'FootMover::NC_Spawn ID collision <' is in the NC_Spawn branch.
* **observed**: Tick order per quant: FootAnimFoot.tick; isMoving=0; for each handle Update(owner, anim, params) with isMoving |= state in {1,2}; SpeedProperty.isMoving = isMoving; footfx(entity, oldPos, isMoving).  
  _Evidence:_ Tick 0x4ebb90; Update 0x4bd150; footfx 0x4e99a0.
* **observed**: Disabled flag (+0x91, save token 'freezed'). SetDisabled(true) calls StopAll. Move is refused while disabled, and StatusFlags returns a static value 0x24 (NotFound|Failed).  
  _Evidence:_ vt slot 28 0x4eb420; vt slot 21 0x4eba20; vt slot 14 0x4eb6b0 returns &static (init 0x85fb10).
* **observed**: PathHandle (0x1358 bytes). +0 state and +4 command use the enum STOP=0, ROTATE=1, MOVE=2, NONE=3. +8 phase uses NONE=0, BEGINING=1, WORK=2, ENDING=3; code only assigns 0 and 2. Other fields: +0xc pather path (stored reversed); +0x30 loco path; +0x44 controller; +0x58 avoidance offset; +0x60 id; +0x64 flags (bit0 exact); +0x68 status (2 found, 4 notfound, 8 moving, 0x10 done, 0x20 failed); +0x6c dest; +0x74 orient (look-at point); +0x7c arriveRadius = -1; +0x80 restored; +0x81 repathRequest; +0x84 profile; +0x88 repathCount; +0x8c lookahead, with the start-blocked byte at +0x1354.  
  _Evidence:_ ctor 0x4bc920; init 0x4bc7f0; enum tables 0xabef38 (built 0x4bd4b0) and 0xabef68 (built 0x4bd8e0); save 0x4bbd50 with tokens handle, flag, state(=status), distance (only if != -1), destination, lookat, action(+0), goal(+4), anim(+8).
* **observed**: Update fails the handle in two cases: (state != 0 && command == 0), or (m2PathStruckCount=5 > 0 && repathCount >= 5). Failing means anim.stop, status=(status&~0x18)|0x20, and command, state, phase, repathCount set to 0. Otherwise Update runs Rotate, and Move if Rotate did not apply. Stop (vt slot 24) and Rotate (vt slot 23) set the command and call Update immediately, so Stop on an active handle reports FAILED.  
  _Evidence:_ 0x4bd150; Stop 0x4ebb10 (0x4ba640(0) then 0x4bd150 at 0x4ebb7b); Rotate 0x4eba90; DAT_00abeed0 = 5.
* **observed**: Rotate command (0x4bbfe0) uses heading-error mode 1 (look at orient; need = |err| > 1 degree). Phase 0: if need && state == 0, then phase=2, state=1, set moving, repathCount=0; otherwise Done. Phase 1..3: if !ready, anim.start(); else if !need, anim.stop() and Done with phase=0; else RotateStep.  
  _Evidence:_ 0x4bbfe0; 0x4bba00 mode 1 with fallback (1,0) via 0x4ba660.
* **observed**: MoveStep 0x4bbbc0 control flow, exactly. step = angleSpeed*dt*DEG2RAD; err0 = heading mode 0; needTurn = |err0| > step. Phase 0 is the arming quant. Phases outside 1..3 return. If !ready, anim.start() and return. If !onSeg && needTurn: RotateStep, then cont = |err1| > step. Otherwise FollowPath, then cont = onSeg plus the arrival test. If cont && !arrived, return. If IsEnd or arrived, anim.stop() and Done. Then phase = 0.  
  _Evidence:_ Full disassembly 0x4bbbc0-0x4bbd41, re-read after the summary.
* **observed**: Move (0x4bc9d0): if repathRequest, run the FindPath wrapper. If state==0 or repathRequest, BuildLocomotion; also anim.stop if repathRequest, command became 0 and the old phase != 0. Then repathRequest=0. If command==MOVE, MoveStep.  
  _Evidence:_ 0x4bc9d0.
* **observed**: FindPath wrapper (0x4bc750). It clears the paths (pather Clear, loco reset, controller Init(null), offset=0), then runs FindPath(profile, repathCount, &dest, &flags) with ECX=&arriveRadius, EAX=&path, ESI=&pos. Then status |= 2 if the path is valid, else 4. Found/notfound bits are sticky; only init clears them. If state==MOVE: when status&2, repathRequest=1; else when status&4, fail.  
  _Evidence:_ 0x4bc750-0x4bc7e7; 0x4bc2c0. vt slot 19 0x4eb930 and slot 20 0x4eb9a0 call 0x4bc750.
* **observed**: FindPath (0x4bc0c0). m2PathMode==2: straight path [dest, pos] with Setup(handle, 0). Otherwise: if repathCount < 1 and the current position is not blocked, run the normal search 0x4bef60. Else, when repathCount > 1, set arriveRadius = max(arriveRadius, 1.3^(n+1)*profile.radius) and clear exact bit0, then run the escape search 0x4bb910(handle, dest, 2n, 5, exact, arriveRadius). If the result is invalid, run 0x4bb910(..., 5, 5, ...). A 2-point path with Length < 0.1 gets dest inserted.  
  _Evidence:_ fm3.c pseudocode and the 0x4bc750 call setup (ECX = handle+0x7c). 0x4bd350 = powi(1.3f = 0x3fa66666, n+1). 0x421490 = IsPositionBlocked(eHandle(profile)|2, pos). 0x4bef60 dispatch: from==to returns an empty path; exact ? 0x4bed70 : 0x4bee00; area search 0x4beea0 when radius > 0.
* **observed**: Obstacle lookahead. Table A (0x41f2c0) gives each pather-polyline segment its normalized cumulative-length interval in travel order. Table B (0x41f510) does the same for each locomotion segment. Both are StackArray<300>. 0x41f040 maps controller (seg,t) to u = lerp(B[seg], clamp(t,0,1)), binary-searches A, and lerps along the ORIGINAL polyline (denominator floor 1.1920929e-7). 0x41f220 stores IsPositionBlocked(eHandle(profile)|2, point) into the start-blocked byte and returns it. Init 0x41f720 resets the byte to 0; reset 0x41f2a0 empties both tables.  
  _Evidence:_ Disassembly of 0x41f040-0x41f750 re-read after the summary; 'StackArray<%d>: overflow %d' (0x87ff30) with 0x12c = 300.
* **observed**: FollowPath obstacle use. At (seg 0, t 0) it records whether the start point is blocked. After advancing the controller, if m2PathMode != 2, m2PathUseObstaclesCheck=1 and the start was not blocked, it tests the new (seg,t). If that point is blocked: repathCount++, repathRequest=1, and return without placing the unit; the controller has already advanced.  
  _Evidence:_ FollowPath 0x4baa64-0x4baa94 (seg==0 && t==0) and 0x4babfe-0x4bac50 (globals 0xabee40, 0xabee70, byte +0x1354, then +0x88 += 1, +0x81 = 1).
* **observed**: FollowPath slope factor: d = sign(v)*sqrt(v^2 - (c*v)^2)*dt, where c = n.y*E[+0x3c] - n.x*E[+0x40] and n = LandNormal(pos.xy). E+0x3c is matrix row1 = up x forward. With up=+Z, c = -(n_xy . forward), so d = v*sqrt(1-(n_xy.f)^2)*dt.  
  _Evidence:_ FollowPath 0x4baabc-0x4bab00. scene.dll basis builder 0x10004da0: row2 = up; row0 = dir projected and normalized; row1 = U x F (0x10004e9f-0x10004ece).
* **inferred**: The slope factor makes the 3D speed along the slope equal v when walking along the gradient (horizontal = v*cos(slope)); in other directions it is an approximation.  
  _Evidence:_ Geometric reading of the observed formula.
* **observed**: FollowPath placement: MoveToEnd(d*dt); T = controller tangent, P = controller position; snap forward; newPos = (P + offset, z=0); obstacle check; SetPlacement(newPos, forward); if pathMode != 2, avoidance(entity, profile, oldPos, newPos, &offset); repathCount = 0.  
  _Evidence:_ 0x4bab00-0x4baca0. Imports: MoveToEnd 0x87de04, GetTangent 0x87de00, GetPosition 0x87de08, SetPlacement 0x87df84.
* **observed**: Avoidance algorithm (0x41f760). rS is the profile radius (1e-4 without a profile). It queries a sphere of radius 2.0 (mask 0x80) around newPos and considers only movers with +0x20 != 0. Static neighbours hit by the swept segment (sqr distance < (rS+rE)^2) are pushed by perp(dir)*dt, or toward E when there is no motion, if the target is not blocked; offset -= push. Moving neighbours add (newPos-E)/L * rS/max(L,0.1) to rep. If rep is near zero: rep = -u when L > 2rS, else -u*sqrt(L/(2rS)), with u the offset direction and L = |offset|. |rep| is clamped to 4; offset += dt*rep; |offset| is clamped to 4rS.  
  _Evidence:_ 0x41f760-0x41fd00 (two delta reads at 0x41fb19 and 0x41fca6); radius getter 0x4213d0; blocked test 0x421570.
* **observed**: Avoidance participant flag (mover+0x20) defaults to 1 in the eIMover ctor. The 'steermode' token sets it to 0. 0x4215a0 sets it to 1; 0x4215e0 sets it to 0, including on death.  
  _Evidence:_ 0x421562 mov byte [esi+0x20],1. 0x4215a0 callers 0x5530c9, 0x55328c, 0x716dbe. 0x4215e0 callers 0x55316d (death) and 0x716ba0. Copy helper 0x4213f0.
* **observed**: BuildLocomotion (0x4bc460), curve mode (m2PathMode 0). w = normalize(pts[1] - entity.pos.xy) (fallback (1,0) if |w|^2 <= 1e-5; ZERO if fewer than 2 points); angle = acos(w . forward.xy). useDir = repathCount==0 && pts>=2 && 90*DEG2RAD > angle. Then eCurveBuilder(pts, rMin, R), DirectionAtStart(forward) if useDir, BuildRotors, CleanRotors, CheckPassability, Create. Other modes use plain lines (0x4bc400). Then Build, controller Init, ok = total > 0.1, lookahead init if ok.  
  _Evidence:_ 0x4bc593-0x4bc6ff (CRT _CIacos at 0x4bc647; m2PathMaxAngle 0xabef00 set to 90 by static init; 0x4bc330 call with &forward and useDir).
* **observed**: eCurveBuilder rotors. Radius r = level<0 ? 0 : rMin + level*step, with step = (R-rMin)*0.2; centre c = P + r*N. Interior rotors start at level 5 (r = R). End rotors start at level 5 only when a direction is given, otherwise -1 (r=0). Interior normal: t = norm(norm(B-A)+norm(C-B)); dir = cross(B-A, C-A) >= 0; N = dir ? (-t.y, t.x) : (t.y, -t.x). Common tangents use the unit-normal solver n.d = -k. Create emits arc entry->P, arc P->exit and a connecting line.  
  _Evidence:_ scene.dll ctor 0x10105b80; interior 0x10105130; end 0x10105280; clamp 0x10105590; BuildTangents 0x10105630; solver 0x10105410; check 0x10105310; CleanRotors 0x10105e00; CheckPassability 0x10106030 (cost >= 100000 collapses r to 0); Create 0x10106e60; InsertArc 0x10106c50 (skip if |from-to| < 1e-5).
* **observed**: eArc. a1 = atan2(from-c), a2 = atan2(to-c), unwrapped by dir. Fields: +0x10 a0, +0x14 sweep, +0x18 r, +0x1c c. Length = r*|sweep|. pos(t) = c + r(cos th, sin th) with th = a0 + t*sweep. tangent = sweep >= 0 ? (-sin, cos) : (sin, -cos), negated for facing mode 1. eLine: dir = d/|d| if |d|^2 > 1e-5; length = |d|.  
  _Evidence:_ eArc ctor 0x10108210; position (slot 3) 0x10107e80 decoded after the summary (fsincos; c + r*(cos, sin)); tangent (slot 2) 0x101082a0; facing transform 0x10107c20; eLine ctor 0x10107c90.
* **observed**: xLocomotion::ePath::Build flags. seg0 gets CORNER (0x200). A change of facing mode between segments sets STOP (0x100) on seg i. Where the tangent dot < cos(0.005), seg i gets STOP and seg i+1 gets CORNER. The last segment gets STOP. Segment +8 is then set to the absolute distance at the end of the first STOP segment at or after i.  
  _Evidence:_ 0x101068a0-0x10106a7c (cmp [traj+0xc],1 facing test; fcomp of the dot product; final loop accumulating traj lengths into seg+8).
* **observed**: eController. MoveToEdge advances within the segment, crosses to the next one (t=0), or clamps at the end (t=1, leftover discarded). MoveToEnd loops while d != 0 and so passes through CORNER and STOP points. IsStop = (t==1 && STOP) || (t==0 && seg>0 && prev STOP). IsCorner = CORNER && t==0. IsEnd = last && t>=1. MoveToCorner (stops at STOP) is used only by the unreferenced 0x420f60.  
  _Evidence:_ scene.dll 0x10106af0, 0x10106c20, 0x10106bd0. A raw search of all sections found no pointer to 0x420f60.
* **observed**: Heading error (0x4bba00). Mode 0 needs a valid controller and (IsCorner || IsStop). Its target (0x4bb8b0) is the tangent of seg+1 at t=0 when not at (seg 0, t 0), not IsEnd and seg+1 < count; otherwise the current tangent. Mode 1 targets normalize(orient - pos). err = atan2(target) - atan2(forward), wrapped once. need = |err| > 0.0174533. RotateStep turns forward by clamp(err, +/-step) and calls SetPlacement(pos, forward).  
  _Evidence:_ 0x4bba00; 0x4bb8b0; DAT_009b5118 = 0.0174533; RotateStep 0x4bbaf0.
* **observed**: SetPlacement (scene.dll) calls GetPlacement, which first sends Notify 0x1d so an extender may override the matrix. Otherwise GetPlacementDefault uses entity+0xb4 bits 9..11: 0 keep z; 1 z = LandAltitude, upright; 2 z = 0; 3 z = WaterAltitude; 4 z = LandAltitude with up = LandNormal. So FootMover's z=0 is replaced according to the placement mode.  
  _Evidence:_ scene.dll 0x10003c80 -> 0x10003810 (Notify 0x1d, flag 0x80000000) -> 0x100036e0 (jump table at 0x100037f0: 0x10003732 / 0x100037a3 / 0x10003762 / 0x10003781 / 0x100037c5).
* **observed**: Console-variable defaults: m2PathUseObstaclesCheck=1 (0xabee70), m2PathShowStruck=0, m2PathStruckCount=5 (0xabeed0), m2PathMaxAngle=90.0 (0xabef00, data value 0.0 before static init), m2PathMode=0 (0xabee40; atoms 0x4bd450/0x4be080), m2PTest=0, m2Party_UpdatePeriod=0.8, m2Party_AccelerateRadius=15, m2Party_TranquillityRadius=10.  
  _Evidence:_ Static initializers 0x85ddfa-0x85e065.
* **observed**: Mover users. WalkTask Start: flags |= 1, SetDestination, SetArrivalRadius('distance'), FindPath (slot 19), Move. WalkTask Status: &0x10 -> done (checked first), &0x24 -> failed, else running. WalkTask Stop: Stop, Release. PathsFinder follows the same sequence with slot 20. RotateTask calls IsValid, CreatePathHandle, StatusFlags, SetOrient (+0x58), Rotate (+0x5c), Stop (+0x60), Release (+0x34).  
  _Evidence:_ WalkTask vtable 0x89516c: Start 0x5243f0, Status 0x5243b0, Stop 0x524490. PathsFinder 0x4f7af0. RotateTask region 0x51ca70-0x51cc30 (vtable call offsets listed).
* **inferred**: A repath that finds nothing while the unit is moving can still end as DONE. FindPath sets sticky bit 4 but keeps bit 2 from the earlier search, so repathRequest is set. BuildLocomotion then sees an invalid path and sets Done (0x10), and WalkTask reports done because it checks 0x10 first.  
  _Evidence:_ Chain of observed rules: 0x4bc7a2 (test al,2 before 4), 0x4bc8a0 (invalid path -> Done), WalkTask status order. The scenario was not run.
* **unknown**: Not decoded: footfx 0x4e99a0 (footstep effects); the second stat scaled by the 'speed' effect ([esi+4]->vt+0x18 and [esi]->vt+0x24(v,0,0) in 0x48a100/0x48ae00); real-time quant pacing. RPGModule caches GetSpeed(WALK) into its own +0x170 at 0x66dbe2, but no reader was found in 0x640000-0x700000.  
  _Evidence:_ Code at these addresses was not decoded; the +0x170 scan matched only writes 0x66d7d5 (1.0) and 0x66dbe2.

### Open questions

* Real-time pacing is not traced. How many quants run per real second (app.dll eApplication::Quant)? Do game-speed changes (BeginSpeed/EndSpeed changing SpeedScale) take effect through quant frequency? delta is only recomputed by DeltaQuants(10) at map preparation.
* Is SLOW (speed[2]) ever selected at runtime? No SetSpeedMode(2) caller exists; it can only come from .def/save 'movemode'.
* Which second stat does the 'speed' effect scale ([esi+4]->vt+0x18 and [esi]->vt+0x24(v,0,0) in 0x48a100/0x48ae00)? Attack speed?
* footfx 0x4e99a0 (footstep effects driven by oldPos/isMoving) was not decoded.
* Pathfinder search internals (0x4bef60 -> 0x4bee00 smart / 0x4bed70 exact / 0x4beea0 area; escape 0x4bae00/0x4bb910) and the meaning of the eHandle flag byte+9 |= 2 used by IsPositionBlocked belong to the pathfinder spec.
* Which placement mode (entity+0xb4 bits 9..11) do units use, and does an extender answer Notify 0x1d? This decides z and whether up=+Z, and so the exact slope-factor axis.
* In eCurveBuilder, which neighbour Q does the BuildRotors clamp use? Also unconfirmed: the exact CleanRotors/CheckPassability iteration order, which geometry is cost-tested, and eLine GetPosition (assumed a + dir*t*len).
* In ePath::Build's corner test, are the tangents taken at t=1 of seg i and t=0 of seg i+1, and how is the cos(0.005) threshold stored?
* In heading mode 0, when the controller rests exactly at t=0 of a CORNER segment j>0, the target is the tangent of seg j+1 per the decompile. Is that an engine quirk? Needs verification.
* What exact predicate does FootAnimFoot.stop use for 'FSM already heading to idle', and what do 0x531020 and 0x531060 mean semantically?
* What does 0x4bc840 do? It looks like post-load restore: FindPath again if status&2, and reset state/phase if moving.
* What is the value of geometry.dll Vec2::ID, the initial PathHandle orient?
* What reference point does the party update 0x4c0130 measure distance from (the leader)?
* Avoidance details: the zero-motion test (old == new) epsilon, whether self is excluded explicitly, and whether SqrDistance is to the segment or the infinite line.
* Is the 0.75 animation-speed multiplier intended? It applies only when factor != 1, so animation drops to 0.75x the moment any buff is active.
* angleSpeed >= 360 gives sin <= 0, so R is negative or infinite. No guard was observed; do any defs use such values?
* Which classes own the FIGHT/PANIC behaviour functions 0x4b3d00/0x4b6290 and their callers 0x50c631, 0x4ee19d and 0x4efa89?

## Pathfinding

_Scope: Pathfinding and navigation: the xPather namespace in scene.dll (pf.dll is xParticleFlow, the particle system, not pathfinding), plus the game-side callers in Majesty2.exe_

**Provisional** (single trace).

### Spec

RUST SPEC: Majesty 2 pathing (xPather in scene.dll)
Unless marked 'exe', all addresses are in scene.dll.
- INF = 100000.0_f32. A cost >= INF means impassable.
- The pathing plane is world X/Y; Z is up (Vec3::K = (0,0,1)).
- Use f32. The original computes intermediates in x87 extended precision, so aim for the same behaviour, not bit-identical results.
- Load every input at runtime from the player's install. Never ship data.

1. TYPES
- ObstacleDesc {name, flags: u16}. Source: obstacles.set. The id is the index as u8; 0xFF means none.
- PpType (u4). Source: land_pp_types.set, then land_pp_types+.set. Values: undef 0, ground 1, no_pass 2, shallow_water 3, water 4, deep_water 5, fly_over 6.
- Profile:
  - name
  - linear_path: bool
  - ignore_world_bound: bool
  - radius: f32 = 1.5
  - priority: i32
  - blockers: u16
  - network: Option<String>
  - slot: Option<u8> (the profile's index inside its network)
  - obstacle_cost: Vec<f32> (one per descriptor)
  - slope: [f32; 16]
  - terrain: [f32; 16] (default -1)
- Handle:
  - entity
  - profile
  - slot: i8 (negative means no network)
  - use_blockers: bool (flag bit0)
  - ignore_mask: u16
- Network:
  - index; name
  - profiles: Vec<ProfileId>, at most 8; slot = position
  - max_radius
  - r = max_radius + 0.005
  - world_rect (from ClipperCommon)
  - stamp
  - nodes, free_nodes, portals, obstacles
  - blocks: nx*ny with nx = (w/10 + 1) as i32, same for ny
  - dirty_rects, dirty_land
- Node:
  - portals: Vec<u32>
  - g, parent_portal
  - stamp (10 bits), closed, in_heap, heap_idx
  - unit_blocked (bit30)
  - bx, by
  - center: Vec2
  - factor: [f32; 8] = 1.0
- Portal {a, b, cost: [f32; 8], p: Vec2, d: Vec2}
- Obstacle:
  - entity, shape
  - cost: [f32; 8]
  - poly: Vec<Vec2> (CCW, inflated)
  - bbox, block range
  - desc_flags
  - flags: owned/terrain, unit, disabled
- Block {obstacle_ids, segments, bsp: Vec<BspEdge>, node_ids}
- BspEdge {a, b, c, le: u32, gt: u32, parent: u32}. A child with bit31 set is an edge index (low 31 bits); otherwise it is a leaf (node id).
- Path:
  - points: Vec<(Vec2, f32 cost)>, ordered DESTINATION FIRST and START LAST
  - cost = points[0].cost
  - handle
  - valid

2. PROFILES (pp_profiles.set)
- Keys are case-insensitive.
- 'from X' clones X. Error if X is undefined, or if the profile name is already defined.
- 'network N' sets the network name.
- 'radius', 'priority', 'blockers', 'linearpath', 'ignoreworldbound' set the matching fields.
- 'obstacles [def] {name cost}...':
  - obstacle_cost = vec![INF; ndesc], or vec![def; ndesc] when def is given.
  - A cost < 0 becomes INF.
  - An unknown name logs a warning.
- 'terrains [def] {name cost}...': terrain[EnumPP(name)] = cost. A negative value means impassable.
- 'slope {angle cost}...':
  - Sort the points by angle.
  - slope[i] = piecewise-linear(curve, i*5.625 deg) for i in 0..16.
  - x < first.x gives first.y; x > last.x gives -1.
- A .mover 'pathprofile NAME' resolves to a profile. An unknown name creates and registers an inline profile.
- TerrainPenalty T = terrain[cell.bits & 0xF].
- SlopePenalty S = slope[(cell.bits >> 11) & 0xF].

3. HEIGHTFIELD (per map)
3.1 Cell encoding (eHeightmap::Load 0x100b6810)
- Cell = {h: i16 (cm), bits: u16}.
- bits 0..3 = PpType via the MAP0 name table and EnumPP.
- bits 4..10 = land type via MAP1 and EnumII. This is visual only.
- bits 11..14 = slope level.
- bit 15 = no-data. It is cleared at load.
3.2 Slope level per cell (BuildNormals 0x100b41f0, run over the whole grid at load)
- If bit15 is set: level = 0.
- Otherwise, for each offset in [(-3,0), (-2,2), (0,3), (2,2), (3,0), (2,-2), (0,-3), (-2,-2), (0,0)]:
  - sx = clamp(x+dx, 0, w-1); sy = clamp(y+dy, 0, h-1).
  - Skip the sample if its bit15 is set.
  - Add the point (dx, dy, (h[s]*0.01 - h[c]*0.01)/cell_size) to the integrator.
- Least-squares fit z = a*x + b*y + c:
  - Accumulate n, Sx, Sy, Sxx, Syy, Sxy, Sxz, Syz, Sz.
  - Solve with Cramer's rule. The fit fails if |det| < 1e-5.
- nz:
  - If n < 3 or the fit fails: nz = 1.
  - Else q = 1 + a*a + b*b; nz = if q > 1e-10 { 1/sqrt(q) } else { 1 }.
- level = clamp((acos(nz) * 10.1859) as i32, 0, 15). The 'as i32' truncates; 10.1859 = 32/pi.

4. OBSTACLES
4.1 Sources: entity eZones
- Explicit .mdl 'obstacle' zone shapes: polygon2, obb2, circle2, capsule2 or box2, each with a radius and an optional rotate.
- With no explicit zone (CreateObstacleFromVolumes 0x10097aa0):
  - Transform the volume hull by the entity's scale and transform.
  - Compute the bounding circle and the OBB.
  - Use the OBB if its metric is smaller, otherwise the circle.
- Class id:
  - 'obstacleid "name" [tag]' builds a list of (tag, id).
  - At spawn, ObstacleSelect(tag) runs; the default tag is eTag::ZERO.
  - With no match the id is 0xFF: there is no pathing obstacle, and a warning is logged.
- Toggles: 'rotateobstacle', '{disableobstacles}' and '{areadisable "prefix"}' from .mi files, plus the script/engine call PnetDisableObstacle.
4.2 Per-network costs
- Let P[0..k] be the network's profiles.
- cost[s] = P[s].obstacle_cost.get(id).unwrap_or(INF).
- Skip the obstacle if id == 0xFF or max_s cost[s] == 0.
- unit = entity_is_pathing_mover, i.e. entity flag +0xb7 bit0 is set and its handle slot >= 0.
4.3 Inflation by R' = shape.radius + net.r
- Circle: n = (5.0 + R') as i32 vertices on radius R'/cos(pi/n). The vertices are circumscribed.
- OBB: extents + R.
- Box: min - R, max + R.
- Polygon: offset each edge by R + poly.radius. Join with a mitre if cos(half angle) > 0.6, otherwise with a bevel.
- Capsule: a stadium with k = (((1.3333*R') as i32) + 4)/2 - 1 arc steps.
- The result must be CCW.
- Register the obstacle id in every block its bbox covers.
4.4 Terrain pseudo-obstacles (quadtree 0x100f9b90, per network)
- Leaf costs, per cell and slot:
  - T = P[s].terrain[pp].
  - S = if pp in {4, 5} { 0 } else { P[s].slope[level] }.
  - cost[s] = if T < 0 || S < 0 { INF } else { 1 + T + S }.
- A leaf is non-trivial if |max_s cost - 1| > 1e-5.
- Build the quadtree over a power-of-two size:
  - Four equal uniform children propagate upward.
  - Otherwise merge equal sibling pairs (0,1), (1,3), (2,3), (0,2) and emit the rest.
- Emit each region as a box: world rect = cells*cell_size + origin, shrunk by R and inserted with the terrain flag. Insertion re-inflates it by R, so the net size is unchanged.
4.5 Geometry vs soft obstacles
- An obstacle is GEOMETRY iff !unit && min_s cost[s] >= INF.
- Only geometry edges feed the BSP.
- Every non-disabled obstacle feeds node factors.

5. NETWORK BUILD
- Trigger: map-load event 0x3305, after the heightmap.
- Create one network per distinct profile network name, in sorted order. Set profile.slot.
- Build (0x100faee0) runs in this order:
5.1 Obstacles and terrain
- Insert all existing obstacle areas inside world_rect (section 4.2).
- Insert the terrain pseudo-obstacles (section 4.4).
5.2 Per block: segments and BSP
- Segments are the inflated edges of geometry obstacles that touch the block, clipped against the block and against other geometry obstacles (0x100f40a0; exact rule open).
- No segments: the block gets one node at its centre.
- Otherwise build the BSP:
```
fn build(segs, begin, end) loop {
  if end <= begin { return }
  let n = end - begin; let mut best = 10000; let mut pick = 0;
  if n > 7 { for _ in 0..4 { let i = begin + (rng_next() >> 8) % n; let s = score(i); if s < best { best = s; pick = i } } }
  else { for i in begin..end { let s = score(i); if s < best { best = s; pick = i } } }
  let line = edge_from_seg(segs[pick], parent = 0);
  if bsp.is_empty() { bsp.push(line) } else { insert(0, segs[pick]) }
  let base = segs.len(); segs.resize(base + 2*(n-1), _);
  let (mut ne, mut pe) = (base, base+n-1);
  for i in begin..end, i != pick { let (neg,pos) = split(line, segs[i]); if neg.d != 0 { segs[ne] = neg; ne += 1 } if pos.d != 0 { segs[pe] = pos; pe += 1 } }
  build(segs, base, ne); begin = base+n-1; end = pe;
}
score(i) = |#neg - #pos| + 2*#split over j != i in the range (class 4 ignored)
rng_next: state = state.wrapping_mul(0x7ff8a3ed).wrapping_add(0x2aa01d31); counter += 1; return state
edge_from_seg(s, parent): u = if |s.d|^2 > 1e-5 { s.d.normalize() } else { (1,0) }; a = u.y; b = -u.x; c = -(a*s.p.x + b*s.p.y)
classify(line, s), eps = 0.01: s0 = a*px+b*py+c; ds = a*dx+b*dy;
  if |s0| < eps { if |ds| < eps {4} else if ds > 0 {1} else {0} }
  else { s1 = s0+ds; if |s1| < eps || s0*s1 > 0 { if s0 > 0 {1} else {0} } else { X = p + (-s0/ds)*d; if s0 > 0 {3} else {2} } }
split -> (neg, pos): 0 => (s, -), 1 => (-, s), 2 => ([p,X], [X,p+d]), 3 => ([X,p+d], [p,X]), 4 => (-, -)
insert(e, s): (neg, pos) = split(bsp[e], s);
  for (part, child) in [(neg, le), (pos, gt)] if part nonempty:
    if child has bit31 { insert(child & 0x7fffffff, part) } else { child = 0x80000000 | bsp.len(); bsp.push(edge_from_seg(part, parent = e)) }
```
- Point location:
  - Block = trunc((p - origin)/10), clamped.
  - Walk from edge 0: go to le if a*x + b*y + c <= 0, otherwise gt.
  - Stop at a child without bit31; that child is the node.
- Every leaf is a node. Node ids come from a free-list allocator.
5.3 Portals
- For each BSP edge:
  - Take the segment of the edge's line inside its cell: the ancestor half-planes intersected with the block square.
  - Split it into intervals by the leaves of the le subtree and by the leaves of the gt subtree.
  - Each overlapping (le-leaf, gt-leaf) interval becomes a portal {a, b, p, d}.
- Border portals: along each block's right and top edges, intersect both blocks' leaf intervals in the same way.
- Every portal index is added to both nodes' lists.
5.4 Node finalisation (0x100f5820)
- center = sum(len_i * (p_i + 0.5*d_i)) / sum(len_i), using all portals. If sum(len_i) <= 1e-5, center = (0,0).
- factor = [1.0; 8], then for each non-disabled obstacle in the block whose polygon contains the center (for all edges, cross(cur - prev, center - prev) >= 0):
  - factor[s] = min(INF, factor[s] + cost[s]).
  - If max_s cost >= INF:
    - unit obstacle: unit_blocked = true; continue.
    - non-unit obstacle: unit_blocked = false; break.
5.5 Portal cost per slot (0x100f4e50)
- If fA >= INF or fB >= INF: cost = INF.
- Otherwise:
  - X = p + clamp(t, 0.05, 0.95)*d, where t is the parameter on the portal line of its intersection with the line cA -> cB. Ignore the parallel case.
  - cost = |X - cA|*fA + |cB - X|*fB.

6. DYNAMIC UPDATES
- insert_obstacle(entity, shape, id): add the obstacle to every network and queue its block range as a dirty rect. Return a handle (an obstacle-map slot).
- remove_obstacle: remove it from every network, mark the block range dirty, and free the slot.
- landscape_changed(box): queue the box on every network's dirty_land.
- Before every network query (0x100faa90):
  - If dirty_land is non-empty: redo the terrain pseudo-obstacles in those boxes.
  - Merge the dirty rects (only when there are 2 or more).
  - Rebuild the affected blocks: segments, BSP, nodes, portals (including portals to neighbour blocks), factors and costs.
  - Clear both queues.
- set_obstacle_enabled(id, on):
  - Toggle the disabled flag.
  - Recompute the factor of every node whose center is inside the obstacle polygon.
  - Recompute those nodes' portal costs.
  - The BSP is not rebuilt.
- During its own query, a mover's own obstacle is disabled and then re-enabled.

7. QUERIES
7.1 Point task (ePointTask::GetPath, 0x10103800)
- target = adjust_end(target). This only applies when profile.blockers != 0 and |target - from|^2 < 100. Shipped data never meets that condition.
- c = evaluate_cost(handle, from, target), see section 9.
- If profile.linear_path || c <= 1.5*|target - from|: return [(target, c), (from, 0)] with valid = true.
- Otherwise run the full path:
  - handle.slot >= 0: network point goal with allow_partial = task.allow_partial. The exe smart tasks always pass 1.
  - Otherwise: grid fallback (section 8).
- Exact and area tasks use the same structure with their own goals: ePointExact; eAreaInside (nearest area point, parameter 8.0); eAreaOutside. Their goal tests are open.
7.2 Network point goal (0x101007a0)
- Clip 'to' to the world bound. If clipping 'from' reports outside, return with no path. A profile with ignore_world_bound skips both clips.
- Apply the queued updates (section 6). Disable the own obstacle.
- start = locate(from); goal = locate(to); best = 1e38; found = None.
- Run A* (section 7.3).
- Partial result (allow_partial && found != goal):
  - np = the closest point to 'to' among found.center and points on found's portals, moved 1% toward found.center.
  - d1 = |from - np|; d2 = |np - to|; d3 = |from - to|; r = profile.radius.
  - If d3 < d2 + 4r && d2 < 10r: build_path(start, from, from).
  - Else if d2 < d1: build_path(found, from, np).
  - Else: no path.
- Otherwise: build_path(found, from, if found == goal { to } else { found.center }).
- Re-enable the own obstacle.
7.3 A*
- stamp += 1. On reaching 1000, set stamp = 1 and clear all node flags.
- The open set is a binary min-heap on f, with initial capacity 512.
- Nodes whose center lies outside the handle-clipped bound rect are skipped.
- Push start with g = 0.
- Loop:
  - Pop the minimum node n and mark it closed.
  - Goal test:
    - If n == goal: found = n; stop.
    - Else if dist^2(n.center, to) < best: best = that value; found = n.
    - If task.max_cost (default INF) < n.g: stop.
  - For each portal p of n:
    - o = the other node.
    - If o.stamp is stale: o.g = INF and clear o's flags.
    - ng = n.g + p.cost[slot].
    - Accept only if ng < o.g (strictly) and o is inside the bounds.
    - On accept: o.g = ng; o.parent = p; f = ng + |o.center - goal.center|; decrease-key if o is in the heap, otherwise push. A closed node may reopen.
7.4 build_path(found, from, end), 0x10100130
- Gates, in order:
  - {node: found, P: end, D: 0}
  - then, walking parent portals from found back to start: {node: end-side node, P: portal.p, D: portal.d, t: 0.5}
  - then {start, from, 0}.
  - Ensure at least 2 gates.
- If dbg_pathOptimize (default 1) && task.optimize (default 1), relax: a forward pass, then a backward pass. Each pass sets
  t_i = clamp(intersect_param(line pt(i-1) -> pt(i+1), gate i), 0.05, 0.95)
  where pt(k) = P_k + t_k*D_k.
- Costs: cost[last] = 0; cost[i] = cost[i+1] + |pt(i) - pt(i+1)| * node(gate i+1).factor[slot].
- Shortcut (only when optimising): for gate i, find the farthest j such that segment pt(i) -> pt(j) crosses every intermediate gate segment with both parameters in [0,1]. Drop gates i+1..j-1. Costs are not recomputed.
- Output: points (pt, cost), destination first; path.cost = cost[0]; valid = true.

8. GRID FALLBACK (eGrider)
- Only used when slot < 0, which never happens with shipped profiles.
- Cells are 1.6 m over the goal rect clipped to the bound.
- A* with 8 neighbours. f = g + |cell center - target|.
- step = terrain_integral + passage_cost. Skip a step if step >= INF.
- Optional edge-mask goal (bits 1/2/4/8 must reach 0xf).
- Finish:
  - If d^2(end cell, target) < 5.12 and the linear cost < INF, push the target.
  - Push cell centers back along the parents, each with its g.
  - Push the start with cost 0.
  - Smooth x dbg_pathSmooth (default 0).
- Optimize (dbg_pathOptimize): from each kept point A, drop the following points while evaluate_cost(A -> P) < 1.5*(P.cost - A.cost).
- Undupe consecutive equal points.

9. COST FUNCTIONS
- evaluate_cost(handle, a, b), 0x100ef550:
  - If clipping changed a point and IsStrictClip: return INF.
  - area_sum = sum of passage_cost(area) over obstacle areas hit by the swept circle of profile.radius from a to b, excluding the mover's own zones.
  - If area_sum >= INF: return INF, with blockage (1, owner).
  - Terrain: walk n = (len/0.5) as i32 + 1 sub-steps with a DDA over heightmap cells. Add (1 + T + S) * length in each cell. There is no water exemption here.
  - If any T < 0 or S < 0: return INF, with blockage (2, none).
  - Return area_sum + terrain.
- passage_cost(area), 0x100ee9f0, in this order:
  - 0 for the own entity, id 0xFF, a child entity, a moving mover farther than 0.5 m, or a related unit whose relation != 2.
  - 0 if handle.ignore_mask & desc_flags != 0.
  - INF if handle.use_blockers && profile.blockers & desc_flags != 0.
  - Otherwise obstacle_cost(id).

10. GAME LAYER (exe)
- m2PathMode (0xabee40): 2 means a straight 2-point path. Modes 0 and 1 are open.
- The smart tasks ePointSmart and ePointExactSmart equal the base point and exact tasks with allow_partial = 1, task.optimize = 1 and max_cost = INF.
- FootMover stuck handling (0x4bc0c0):
  - For stuck count n > 1, radius = 1.3^(n+1) * radius.
  - Request the path with (n*2, m2PathStruckCount = 5).
  - If invalid, retry with (5, 5).
  - Follower details belong to the movement subsystem.
- Other cvars:
  - m2PathMaxAngle = 90 deg
  - m2PathUseObstaclesCheck = 1
  - m2CheckExactPath = 0
  - m2WaypointBoldTask external/internal radius 20/15
  - m2Party radii 15/10
  - m2Animation_MoveFactor 0.75

11. CONSTANTS
- INF = 1e5; block size = 10 m; R = max_radius + 0.005.
- BSP: eps = 0.01; 4 random candidates when n > 7; score = |neg - pos| + 2*splits; degenerate edge direction when |d|^2 <= 1e-5.
- Clamps: portal crossing [0.05, 0.95]; gate relaxation [0.05, 0.95]; initial gate t = 0.5.
- Linear acceptance factor 1.5 (also used by Optimize and IsPassable).
- Partial path: 4r and 10r; 1% nudge toward the center.
- Search: stamp wraps at 1000; heap starts at 512; preallocate 20000 nodes and 50000 portals.
- Slope: bucket 5.625 deg (32/pi per radian); fit window +-3 cells, 9 samples; det eps 1e-5.
- Epsilons: terrain trivial 1e-5; node center 1e-5.
- Grid: cell 1.6; finish snap d^2 < 5.12.
- Cost integration sub-step 0.5 m.
- End adjust: rings 2..12 (step 2) x radius; int(k*2*pi) points per ring; phase = entity+0xaa*0.1.
- best initial value 1e38.

12. PER-MAP INPUTS
- (a) The .heightmap: size, cell size (0.5 m), origin, i16 heights, the MAP0 passability names and the per-cell MAP0 index. Slope levels are derived from these.
- (b) The world/pather clip rect, and the strict inner rect at Clipper+0x10. The source key is open. The rect sets the network origin and the block grid.
- (c) Placed entities: .def ObstacleID, .mdl obstacle zones or volumes, rotate flags, and the initial disableobstacles/areadisable state from .mi.
- (d) Global data: obstacles.set, land_pp_types(+).set, pp_profiles.set, and each unit type's .mover pathprofile.
- (e) No navigation file exists. Everything is built at load and updated incrementally.

13. PARITY NOTES
- The BSP draws from the global RNG, so the exact node layout depends on RNG state. Use a seeded RNG for determinism; paths will match only approximately.
- Keep these to reproduce tie-breaking: the strict '<' comparisons, destination-first waypoint order, the 2+T+S terrain multiplier, and the rule that soft (non-INF) obstacles affect only nodes whose centers they contain.

### Findings

* **observed**: pf.dll is the xParticleFlow particle system, not the pathfinder. All unit pathfinding is in scene.dll under the xPather namespace (194 exports). The xPather-related exports in features.dll (vehicle chassis, xCollision) are not part of unit pathing.  
  _Evidence:_ Export tables were parsed with the custom PE loader (wf/tools/pe.py). The export list is in wf/pather_exports.txt and the RTTI in wf/pathing/rtti_pather.txt. Source file names seen in the strings: '.\pp_network.cpp' and '.\entity_zones.cpp'.
* **observed**: Profile store and layout. eProfiles::GM_Create (0x10103120) loads /set/pp_profiles.set into vector<eProfile*> at eProfiles+4. eProfile is 0xe0 bytes (ctor 0x10102960, Load 0x10102a50). Fields: +0 linearpath u8; +1 ignoreworldbound u8; +4 radius f32 (default 1.5); +8 priority i32; +0xc blockers u16 (FFS_OBSTACLEFLAGS); +0x10 network name; +0x2c hasNetwork; +0x2d slot u8 (initially 0xff); +0x30 eNetwork*; +0x34 profile name; +0x50 vector<f32> of obstacle costs; +0x60 slope[16]; +0xa0 terrain[16] (default -1).  
  _Evidence:_ Disassembly in wf/d_profiles1.txt, wf/d_profile_load.txt and wf/d_profile_helpers.txt. Accessors: SlopePenalty 0x1005d190 = slope[(u16@cell+2>>11)&0xf]; TerrainPenalty 0x1005d1b0 = terrain[(u8@cell+2)&0xf]; ObstacleCost 0x1005f2a0 returns 100000 when the id is out of range; UsingNetwork 0x1005d0b0 = (i8@handle+8 >= 0); ObstacleId 0x10101520 returns 0xff when the name is unknown; ObstacleDescriptor 0x10101500 uses 32-byte descriptors with u16 flags at +0x1c.
* **observed**: Profile keys (matched case-insensitively). 'from' copies another profile; the errors are 'Pather profile not defined' and 'already defined'. The other keys are network, linearpath, ignoreworldbound, blockers, priority, radius, obstacles, terrains and slope. 'obstacles [default] {name cost}' sizes the vector to the number of obstacle descriptors, fills it with 100000 (or with the default number when given), stores any cost < 0 as 100000, and reports 'Unknown obstacle' for an unknown name. 'terrains [default] {name cost}' resolves the index with xLand::EnumPP (0x100a6bc0). For 'slope {angle cost}...' the curve is sorted, then sampled piecewise-linearly at angle i*5.625 deg for i in 0..15. Below the first point the value is the first point's; above the last x it is -1.  
  _Evidence:_ Profile Load at 0x10102a50; slope sampler at 0x100d2740 (wf/d_profile_cost.txt). The pp_profiles.set header comment states pathCost = distance*(1+terrainCost+slopeCost).
* **observed**: Shipped profiles. Every profile has Priority 1; obstacles nothing 0, fly_over -1, no_pass -1; terrains ground 0, shallow_water 1.5, water/deep_water/fly_over -1; slope {0 0, 25 0, 30 2, 31 -1}, which samples to [0,0,0,0,0,1.25, then -1 x10]. Per profile (network / radius / destructable cost): DEFAULT medium/0.8/-1; DEFAULT_1 medium_1/1.0/-1; DEFAULT_0_5 medium_0_5/0.5/-1; DEFAULT_1_5 medium_1_5/1.5/-1; DEFAULT_DESTROYER medium_destroyer_1/1/1; DESTROYER_1_5 medium_destroyer_1_5/1.5/1; DONT_DELETE_MODIFY dont_delete_modify/1.0. No profile sets blockers, linearpath or ignoreworldbound.  
  _Evidence:_ Read with m2tool (expansion 3), cat set/pp_profiles.set. Every profile names a Network, and each network has exactly one profile.
* **observed**: Mover-to-profile mapping. destroyer->DEFAULT_DESTROYER, destroyer_15->DESTROYER_1_5, human->DEFAULT, non_dest_05->DEFAULT_0_5, non_dest_08->DEFAULT, non_dest_10->DEFAULT_1, non_dest_15->DEFAULT_1_5. Usage across .def files: DEFAULT 77, DEFAULT_0_5 10, DEFAULT_1 6, DEFAULT_1_5 8, DEFAULT_DESTROYER 13, DESTROYER_1_5 18.  
  _Evidence:_ m2tool cat of the .mover files and grep of 'pathprofile' across the .def files.
* **observed**: Id tables. obstacles.set: nothing=0, fly_over=1, destructable=2, no_pass=3, with no flags set; the second token of a descriptor is a flag, as in the commented example {"fire" "damage"}. land_pp_types: undef 0, ground 1, no_pass 2, shallow_water 3, water 4, deep_water 5; fly_over (6) comes from land_pp_types+.set.  
  _Evidence:_ m2tool cat of set/obstacles.set and set/land_pp_types*.set. Commented-out entries in obstacles.set: human, tank, trench_wall, tree, unbreakable, building, small_building, construction, stuff.
* **observed**: How the exe binds a profile. eIMover::LoadIt (0x421a10) parses 'pathprofile NAME' via 0x421620 and stores xPather::Profile(name) at eIMover+0x1c. An unknown name creates an inline eProfile, which is Loaded and appended to eProfiles. FootMover::LoadIt (0x4ed830) calls 0x4ecc90 and then 0x421620.  
  _Evidence:_ Majesty2.exe disassembly (VA = file offset + 0x400000) in wf/pathing/d_exe_pp_callers.txt and exe_pather_imports.txt.
* **observed**: eHandle. The ctor at 0x100f3a60 sets +0 entity and +4 profile (initially 0), then sends eNotify 0x2b to the entity. If no profile results, it falls back to the first entry of eProfiles. +8 slot = profile+0x2d (i8; negative means no network); +9 flags (bit0 = use blockers); +0xa u16 ignore mask. Init is at 0x100f3980. Clip (0x100f39b0) returns false at once if profile.ignoreworldbound. Otherwise it clamps the point to the full Clipper rect when the entity has the ignore_pather_bound bit (entity+0x28/+0x2c mask), else to the inner rect at Clipper+0x10, using 0x100f38f0. IsStrictClip is at 0x100f3a20.  
  _Evidence:_ wf/d_fb3a0.txt and the handle disassembly. INFERRED: Clip's return value means 'the point was outside'. The handler of eNotify 0x2b that fills in the profile is not traced.
* **observed**: Heightmap cell encoding at load. eHeightmap::Load (0x100b6810) first turns the MAP0 name table into a remap via xLand::EnumPP (stored at 0x101b14e8) and the MAP1 name table into a remap via xLand::EnumII (stored at 0x101b14a8). It then reads 'GRID' (error 'no GRID marker'). For every cell (rows y, then columns x) it reads an i16 height (cm) into cell+0, a MAP0 byte and a MAP1 byte, and writes u16 cell+2 = (remapPP[b0]&0xf) | ((remapII[b1]&0x7f)<<4); bits 11..15 are cleared. Min and max height in metres are kept at hm+0x30 and hm+0x2c. Load then calls BuildLODData (0x100b52f0) and BuildNormals (0x100b41f0) over the whole grid.  
  _Evidence:_ 0x100b6c25..0x100b6c91 (cell decode; the 0x7ff mask at 0x100b6c8d); 0x100b6ab2 EnumPP; 0x100b6ba2 EnumII; 0x100b6d15 BuildLODData; 0x100b6d44 BuildNormals. Output in wf/pathing/d_hmload.txt.
* **observed**: Slope level, which fills cell bits 11..14 and is computed in BuildNormals (0x100b41f0). If the centre cell has bit15 set, the level is 0. Otherwise up to 9 samples are taken at offsets (-3,0),(-2,2),(0,3),(2,2),(3,0),(2,-2),(0,-3),(-2,-2),(0,0) in cells. The sample index is clamped to the grid, but the unclamped offset is used as x,y. Samples whose cell has bit15 set are skipped. Each sample is the point (dx, dy, (h_s*0.01 - h_c*0.01)/cellSize). A least-squares plane z = a*x + b*y + c is fitted. If n < 3 or the fit fails, nz = 1; otherwise nz = 1/sqrt(1+a^2+b^2), or 1 when 1+a^2+b^2 <= 1e-10. level = clamp(trunc(acos(nz)*10.1859), 0, 15), where 10.1859 = 32/pi, so one level is 5.625 deg.  
  _Evidence:_ Offset table built at 0x100b42e6..0x100b4361. bit15 tests at 0x100b43b1 and 0x100b4470. Point construction at 0x100b4476..0x100b44b6 (0.01 at 0x101221ac; 1/cellSize computed at 0x100b42dc). n>=3 check at 0x100b44cb. Normal z at 0x100b44e5..0x100b4527. _CIacos at 0x1010eac2. 10.1859 at 0x101221c8. Clamp 0..15 at 0x100b4577..0x100b458e. Bitfield write at 0x100b4595..0x100b45a5 (mask 0x7800).
* **observed**: Plane fit. eHeightIntegrator has: +0 n (int), +4 Sx, +8 Sy, +0xc Sxx, +0x10 Syy, +0x14 Sxy, +0x18 Sxz, +0x1c Syz, +0x20 Sz. EvaluatePlane (0x100a6390) solves the 3x3 normal equations by Cramer's rule, fails if |det| < 1e-5, and writes a, b, c to +0x24, +0x28, +0x2c.  
  _Evidence:_ Reset 0x100a62f0, Integrate 0x100a6330, EvaluatePlane 0x100a6390 (1e-5 at 0x10121a94). Output in wf/pathing/d_hint.txt.
* **observed**: v_heightmapSlopeLevel (0x101b1584) is used only by the debug heightmap overlay: it colours cells BLUE or GRAY by comparing the slope level with the cvar. Pathing does not use it.  
  _Evidence:_ 0x100b4fb3..0x100b4fe7 inside the debug draw function around 0x100b4ac0. Also in that function: land-type bits 4..10 go to xLand::TypeParam at 0x100b4d03..0x100b4d23.
* **observed**: Per-entity obstacle class id. eZones+0xde (u8) starts at 0xff (ctor 0x10097720, which also sets +0xdf=0x20). The 'obstacleid "name" [tag]' parser (0x10099270) calls xPather::ObstacleId and keeps a list of {tag, u8 id} at eZones+0xc4, updating the entry if the tag already exists. ObstacleSelect (0x10097300) copies the id for the matching tag into +0xde and calls UpdateAreasObstacleId (0x10096d80); a missing tag gives the warning 'Obstacle "%1%" not defined in %2%'. eZones::Spawn (0x100981c0): if +0xde == 0xff it calls ObstacleSelect(eTag::ZERO); it then calls UpdateRadius and, if there is no obstacle, ConstructObstacle (0x10097e60), followed by ConstructBoundary; areas flagged 0x40 get area+0x1c = id; it warns 'No obstacle ID in %1%' if an obstacle exists but the id is still 0xff; if +0xdf&8 it calls EnableObstacles(0). Other keywords handled: rotateobstacle 0x10099410, useboundaryforfreeposition, areadisable/disableobstacles in eZones::LoadLocal (0x10099040).  
  _Evidence:_ wf/pathing/d_zonesload.txt, d_obsselect.txt, d_zonesctor.txt. Strings: 'obstacleid' at 0x1012136c, 'No obstacle ID in %1%' at 0x10121304.
* **observed**: When an entity has volumes but no explicit obstacle zone, its obstacle is derived from the volumes. CreateObstacleFromVolumes (0x10097aa0) transforms the volume hull by the entity scale (entity+0x54) and transform, then evaluates xGeometry::CalculateCircle and xGeometry::CalculateObb2(...,9). If the OBB value is smaller it creates an eObb2 (0x1c bytes, vt 0x1011e7c8); otherwise it creates an eCircle2 (0x10 bytes, vt 0x10121284).  
  _Evidence:_ 0x10097b55..0x10097bfa. INFERRED: the two compared return values are areas.
* **observed**: Network container. The scene extender 'networks' is eNetworksExtender (vt 0x10126a94, factory 0x100fc910). Its HandleEvent (0x100fb3a0) works as follows. On event 0x3305 (only when a heightmap exists) it shows the progress text 'loading/pathernetwork', collects the distinct profile Network names into a sorted std::set, initialises the obstacle-handle map at +0x20 (0x101013c0: width = number of networks, 0x200 rows, filled with -1), and constructs one eNetwork (0x114 bytes, ctor 0x100fb190) per name. On event 0x3303 it destroys all of them.  
  _Evidence:_ wf/pathing/d_netctor.txt. INFERRED shipped network order (sorted): dont_delete_modify 0, medium 1, medium_0_5 2, medium_1 3, medium_1_5 4, medium_destroyer_1 5, medium_destroyer_1_5 6.
* **observed**: eNetwork layout: +0 index; +4 name; +0x20 max profile radius; +0x24 R = max radius + 0.005; +0x28..+0x34 world rect (from xScene::ClipperCommon 0x100c6460); +0x38 search stamp; +0x3c profiles[8] (more gives 'Too many profiles assigned to network'); +0x5c profile count; +0x60 nodes (0x4c bytes each, 20000 reserved); +0x70 free node ids; +0x80 current node id; +0x84 portals (0x38 bytes each, 50000 reserved); +0xa8 obstacles (0x54 bytes each); +0xc8 last created obstacle id; +0xcc blocks (0x40 bytes each); +0xdc/+0xe0 nx/ny = (int)(size/10 + 1); +0xe4 queue of pending dirty rects; +0xf4 queue of pending landscape boxes. The ctor writes profile+0x2d = slot and profile+0x30 = network, then calls Build (0x100faee0).  
  _Evidence:_ 0x100fb2c5/0x100fb2c8 write the profile backlinks; 0x100fb2ce..0x100fb2dd keep the max radius; 0x100faee6..0x100faef6 do the +0.005; 0x100fb36a..0x100fb38b set the rect and build.
* **observed**: Build order (0x100faee0). (1) Reserve storage. (2) 0x100fad50 inserts every PathStorage obstacle area inside the world rect via 0x100f9fa0. (3) 0x100faca0 runs the terrain quadtree 0x100f9b90 over the heightmap, size rounded up to a power of two. (4) For each block, 0x100f8bc0 builds geometry and the BSP. (5) For each block, 0x100f8780 builds intra-block portals per BSP edge (via 0x100f8310); 0x100f8510(x,y,1,0) and (x,y,0,1) build border portals to the neighbour blocks; 0x100f5820 finalises the nodes. (6) For each block, 0x100f53e0 computes the costs of all its portals via 0x100f4e50.  
  _Evidence:_ wf/pathing/d_netbuild.txt and d_netblocks1.txt.
* **observed**: Per-network obstacle insert (0x100f9fa0). An obstacle id of 0xff inserts nothing. cost[s] = profile[s].obstacleCost[id] (100000 if the id is out of range). If the maximum cost over the slots is 0, nothing is inserted. Otherwise it calls 0x100f96f0(shape, costs, 0), then sets +0x50 = descriptor flags and +0 = entity. Flag bit1 (unit obstacle) is set when entity+0xb7&1 and eHandle(entity).slot >= 0, i.e. the entity is itself a pathing mover.  
  _Evidence:_ wf/pathing/d_addobs.txt and d_obsins.txt.
* **observed**: Obstacle record (0x54 bytes): +0 entity; +4 bounding object (cloned when flagged); +8 cost[8]; +0x28 vertex vector (CCW, already inflated); +0x38..+0x44 bbox; +0x48..+0x4e u16 block range bx0,by0,bx1,by1; +0x50 descriptor flags; +0x52 flags (bit0/bit3 owned or terrain, bit1 unit obstacle, bit2 disabled). Insert (0x100f96f0) inflates via 0x100f7170, allocates via 0x100f9610/0x100f4df0, requires CCW order ('need vertices in CCW order'), registers each edge via 0x100f6fa0, and pushes the obstacle id into the obstacle list of every block it covers (block range from 0x100f3e40/0x100f3f40).  
  _Evidence:_ wf/pathing/d_obsins.txt and d_expand.txt.
* **observed**: Inflation by R (0x100f7170), with R' = shape radius + R. eCircle2: n = (int)(5 + R') vertices on the circumscribed polygon of radius R'/cos(pi/n). eObb2: extents + R. eBox2: min - R, max + R. ePolygon2: offset by R + poly.radius; mitre when cos(half angle) > 0.6, otherwise bevel (via IntersectingLines). eCapsule2: a stadium with k = ((int)(1.3333*R') + 4)/2 - 1 arc steps.  
  _Evidence:_ wf/pathing/d_expand.txt. The capsule arc step count is only partly traced (INFERRED).
* **observed**: Terrain pseudo-obstacles (quadtree 0x100f9b90). For each heightmap leaf cell and each slot s: T = terrain[pp]; S = slope[level], except that S is forced to 0 when pp is 4 or 5 (water, deep_water); cost[s] = 100000 if T < 0 or S < 0, otherwise 1 + T + S. A leaf is emitted only if |max_s cost - 1| > 1e-5. If all 4 children are uniform and equal, the uniform region propagates up; otherwise equal sibling pairs (0,1),(1,3),(2,3),(0,2) are merged and the rest emitted. 0x100f9ad0 converts cells to a world rect (cell*cellSize - origin), shrinks it by R on each side, and inserts it with 0x100f96f0(box, costs, flag=1), which re-inflates it by R.  
  _Evidence:_ Re-verified this session at 0x100f9c3b..0x100f9cef (fld1 base; the pp 4..5 test at 0x100f9cab; INF at 0x100f9c9d/0x100f9cd9) and 0x100f9d30 (1e-5 test). wf/pathing/d_terrobs.txt and d_terrobs2.txt.
* **observed**: Node factor (0x100f5820). factor[0..7] starts at 1.0. For each non-disabled obstacle in the block whose polygon contains the node centre (0x100f57c0: for every edge, (cur-prev) x (p-prev) >= 0): factor[s] = min(100000, factor[s] + cost[s]). If that obstacle's max cost is >= 100000: for a unit obstacle (bit1) the node is marked bit30 ('blocked only by units') and the scan continues; for a non-unit obstacle bit30 is cleared and the scan stops. The node centre is the length-weighted mean of its portal midpoints (P + 0.5*D); if the total length is <= 1e-5 the centre stays (0,0).  
  _Evidence:_ Init 1.0f at 0x100f5912..0x100f5933; accumulate and clamp at 0x100f599c..0x100f59bc; max-cost test at 0x100f59c2..0x100f59e9; unit test at 0x100f59eb; bit30 store at 0x100f5a1a..0x100f5a3a. wf/pathing/d_nodefactor.txt.
* **inferred**: The effective cost multiplier inside an emitted terrain rect is 2+T+S (the base 1 plus the obstacle cost 1+T+S), not the documented 1+T+S. Cells where every slot costs exactly 1 are not emitted and keep factor 1. With shipped data: slopes of 28.125-33.75 deg give 3.25, shallow water gives 3.5, and water/deep water/steeper slopes are impassable geometry.  
  _Evidence:_ Combines the observed leaf cost 1+T+S (0x100f9ced) with the observed node factor init 1.0 plus the sum (0x100f5912, 0x100f59a0). The design intent is unknown.
* **observed**: Block geometry (0x100f8bc0). An obstacle is BSP geometry only if its minimum cost over the network's slots is >= 100000 and flag bit1 (unit) is clear. Its inflated edges become 0x14-byte segments {P, D, obsId}, held in a global vector at 0x101b2254 and clipped against the other geometry obstacles (0x100f40a0). The BSP is built by 0x100ffb10. A block with no segments gets one node at the block centre.  
  _Evidence:_ wf/pathing/d_nodes.txt and d_netblocks1.txt. The exact clipping rule in 0x100f40a0 is not traced.
* **observed**: BSP construction (0x100ffb10, recursive on the negative side, looping on the positive side) over segments [begin,end). n = end-begin; best = 10000. If n > 7, four candidate indices are drawn as begin + ((rng()>>8) % n), where rng is the GLOBAL xRnd::randomizer LCG: state = state*0x7ff8a3ed + 0x2aa01d31, counter at +4 incremented. If n <= 7, every index is tried. Lowest score wins (strict <). The first splitter becomes edge 0; later splitters are inserted from the root via 0x100ff810. The segment vector is resized by 2*(n-1); every other segment is split by the splitter line into a negative part (appended from index base) and a positive part (appended from base+n-1), keeping only parts whose D != 0. The function recurses on [base, negEnd) and then loops on [base+n-1, posEnd).  
  _Evidence:_ LCG at 0x100ffb64..0x100ffb88; exhaustive loop at 0x100ffbb3..0x100ffbe2; root/insert at 0x100ffc09..0x100ffc46; resize at 0x100ffcf6 (0x10042fa0); partition at 0x100ffd24..0x100ffda3; recursion at 0x100ffdc0. wf/pathing/d_bsp.txt.
* **observed**: Splitter score (0x100ff2e0) = |neg - pos| + 2*splits, summed over the other segments in the range. Collinear segments (class 4) are ignored.  
  _Evidence:_ Jump table at 0x100ff380 = [0x100ff34a neg++, 0x100ff351 pos++, 0x100ff358 split++, 0x100ff358 split++]; result at 0x100ff366..0x100ff375. wf/pathing/d_bsp2.txt.
* **observed**: BSP edge from a segment (0x100fef50). u = normalize(D), or (1,0) when |D|^2 <= 1e-5. a = u.y, b = -u.x, c = -(a*P.x + b*P.y); le = gt = 0; +0x14 = parent edge index. The edge is 24 bytes {a,b,c,le,gt,parent}. Positive side = right of the directed segment, which is outside for a CCW polygon.  
  _Evidence:_ 0x100fef50..0x100fefcc; 1e-5 at 0x10126c94. wf/pathing/d_bsp2.txt.
* **observed**: Segment classification (0x100fefd0), eps = 0.01. s0 = a*Px + b*Py + c; ds = a*Dx + b*Dy; s1 = s0 + ds. If |s0| < eps: return 4 (collinear) if |ds| < eps, else ds > 0 ? 1 : 0. Else if |s1| < eps: s0 > 0 ? 1 : 0. Else if s0*s1 > 0: s0 > 0 ? 1 : 0. Else crossing: X = P + (-s0/ds)*D, return s0 > 0 ? 3 : 2. Codes: 0 = negative, 1 = positive, 2 = negative to positive, 3 = positive to negative, 4 = collinear.  
  _Evidence:_ 0x100fefd0..0x100ff0b2; 0.01 at 0x101af040. wf/pathing/d_bsp3.txt.
* **observed**: Split and insert. Split (0x100ff0c0, jump table 0x100ff270) returns (negPart, posPart): class 0 gives (seg, empty); 1 gives (empty, seg); 2 gives ([P,X], [X,P+D]); 3 gives ([X,P+D], [P,X]); 4 gives (empty, empty), so collinear segments are dropped. Empty means D = (0,0); the 0x14 obsId field is not copied. Insert (0x100ff810) splits the segment at edge e. The negative part goes to 0x100ff560: if e.le has bit31 it recurses into edge (le & 0x7fffffff); otherwise it sets le = 0x80000000|newIndex and pushes edge_from_seg(part, parent=e). The positive part goes to 0x100ff610, which does the same with gt.  
  _Evidence:_ wf/pathing/d_bsp3.txt, d_bsp4.txt, d_bsp5.txt. 0x100f3d50 builds a segment from two points (P = a, D = b - a).
* **observed**: Point location and nodes. Locate (0x100f4a90): block = trunc((p - origin)/10) (0x100f3e40), then descend the block BSP from edge 0 (0x100ff390): go to le if a*x+b*y+c <= 0, otherwise gt. A child with bit31 is an edge index; otherwise it is the leaf node id. Node (0x4c bytes): +4/+8 portal index list; +0x10 g; +0x14 parent portal (-1); +0x18 = stamp (bits 31..22) | closed (bit21) | in-heap (bit20) | heap index (bits 19..0); +0x1c = edge back-reference (low 30 bits) | bit30 flag; +0x20/+0x22 u16 bx, by; +0x24/+0x28 centre; +0x2c factor[8]. Init is 0x100f4d60; allocation is 0x100f8ac0, which reuses a free id or pushes a new one.  
  _Evidence:_ wf/pathing/d_locate.txt and d_nodes.txt. How leaves are assigned node ids is in 0x100f8bc0 and not fully traced.
* **observed**: Portals (0x38 bytes): nodeA +0, nodeB +4, cost[8] +8, P +0x28, D +0x30. For each BSP edge, 0x100f8310 gets the edge's segment inside its cell (0x100f48e0, 0x100f3ff0, 0x100f47c0). It collects the leaves crossed along that segment in the le subtree (0x100ff6c0, or a single record if le is a leaf) into the global list 0x101b221c, and likewise for gt into 0x101b220c; the records are 28 bytes {P, D, f32, f32, node}. 0x100f8150 merges the two lists into portals between overlapping le-leaf and gt-leaf intervals. Border portals to the right and top neighbour blocks come from 0x100f8510, which classifies both blocks' BSPs along the shared edge and merges the same way.  
  _Evidence:_ wf/pathing/d_intraportal.txt, d_portals.txt, d_portals2.txt. INFERRED: the exact interval and epsilon rules in 0x100ff6c0 and 0x100f8150.
* **observed**: Portal cost (0x100f4e50), per slot: 100000 if either node's factor >= 100000, otherwise |X - cA|*fA + |cB - X|*fB. X (0x100f4820) = P + clamp(t, 0.05, 0.95)*D, where t is the parameter along the portal of the intersection of line(cA, cB - cA) with line(P, D) from xGeometry::IntersectingLines (last out-parameter). The return value of IntersectingLines (parallel lines) is ignored.  
  _Evidence:_ 0x100f4820..0x100f48d0 (0.95 at 0x10126a38, 0.05 at 0x1011aab0). wf/pathing/d_xpoint.txt and d_cost*.txt.
* **observed**: Dynamic obstacles. InsertObstacle (0x100fab60) inserts the obstacle into every network, queues its block range on +0xe4, and returns an obstacle-map handle. RemoveObstacle (0x100f7f80) calls 0x100f7c80 per network and frees the map slot (0x10101490). OnLandscapeChanged (0x100f8000) queues the box on +0xf4 of every network. The queues are applied lazily (0x100faa90) at the start of every network GetPath: if +0xf4 is non-empty, 0x100fa1c0 runs; if +0xe4 has 2 or more rects they are merged (0x100f6860); each rect is rebuilt (0x100f9210); then the queues are cleared.  
  _Evidence:_ wf/pathing/d_dynobs.txt. The internals of 0x100f9210, 0x100fa1c0, 0x100f6860 and 0x100f7c80 are not traced.
* **observed**: Enable/disable without a rebuild. PnetDisableObstacle (0x10096e60) calls 0x100f67e0, then 0x100f5c90, which toggles flag bit2, recomputes the factor of every node whose centre lies inside (skipping disabled obstacles), and recomputes those nodes' portal costs. The BSP keeps the disabled geometry. During its own query a mover's own obstacle is disabled: 0x10100080(handle,1) before the search and 0x10100080(handle,0) after.  
  _Evidence:_ wf/pathing/d_disobs.txt and d_disobs2.txt; GetPath at 0x101007e2 and 0x10100915.
* **observed**: Network point goal. xNetwork::xGoal::ePoint: vt 0x10126ce4 (dtor 0x100ffde0, GetPath 0x101007a0, IsReached 0x100fffb0, UseHeuristic 0x1001bcd0 = true). The ctor 0x10100ab0(handle, path, from, to, allowPartial) fills +4 from, +0xc handle (slot at +0x14), +0x18 task, +0x1c to, +0x24 goal node, +0x28 found node, +0x2c best, +0x30 allowPartial, +0x34 path.  
  _Evidence:_ wf/pathing/d_netgoal.txt and d_netgoal2.txt.
* **observed**: Network GetPath (0x101007a0): (1) Clip(to); if Clip(from) returns true, return with no path. (2) Apply the lazy updates and disable the mover's own obstacle. (3) Locate the start and goal nodes. (4) Set best = 1e38, found = NULL, goal = the goal node, then run A* (0x100f5fa0). (5) If allowPartial and found != goal: np = 0x100f51d0(found, to), the closest point to 'to' among found's centre and its portal segments, moved 1% toward the centre. With d1 = |from-np|, d2 = |np-to|, d3 = |from-to| and r = profile radius: if d3 < d2 + 4r and d2 < 10r, BuildPath(startNode, from, from); else if d2 < d1, BuildPath(found, from, np); else no path. (6) Otherwise BuildPath(found, from, found == goal ? to : found.centre). (7) Re-enable the own obstacle.  
  _Evidence:_ 0x101007a0..0x10100924; 1e38 at 0x10126cac, 4.0 at 0x10126900, 10.0 at 0x1011ebcc. The distance and comparison order was re-traced on the x87 stack this session.
* **observed**: A* (0x100f5fa0). The search bounds are the handle-clipped +-1e38 rect, and nodes whose centre is outside are skipped. The stamp increments and wraps from 1000 back to 1, clearing all node flags. The open set is a global binary heap (size 0x101b21fc, capacity 0x101b2200, data 0x101b2204; 8-byte entries; initial capacity 512, doubling). Each step pops the minimum and marks it closed; if IsReached(node), stop. For each portal: other = the opposite node; a stale-stamp node is reset to g = 100000; newg = g + portal.cost[slot]; accept only if newg < other.g (strict) and other is inside the bounds. Then parent = portal; f = newg + |other.centre - goalNode.centre|; decrease-key if already in the heap, else push. Closed nodes can be reopened.  
  _Evidence:_ wf/pathing/d_netastar.txt and d_netsearch1.txt.
* **observed**: IsReached (0x100fffb0): if node == goal, found = node and return true. Otherwise, if dist^2(node.centre, to) < best, set best and found = node. Return task.maxCost (task+8) < node.g. Because GetPath resets best to 1e38, found is never NULL after the first pop.  
  _Evidence:_ wf/pathing/d_netgoal.txt; reset at 0x101007fe..0x1010081b.
* **observed**: BuildPath (0x10100130). The corridor is a global vector (0x101b2358) of 28-byte gates {node, P, D, t=0.5, cost}: first the end point (D=0), then one gate per parent portal walking back from the found node (node = the end-side node), then the start point (D=0), padded to at least 2 gates. If dbg_pathOptimize (0x101b2164, default 1) and task.optimize (task+4): a forward pass and then a backward pass set each gate's t = clamp(intersection of line pt(i-1)->pt(i+1) with the gate, 0.05, 0.95) (0x10100c20). Costs are then accumulated from the start: cost[last] = 0; cost[c] = cost[c+1] + |pt(c) - pt(c+1)| * factor(node of gate c+1)[slot]. After that a shortcut pass removes gates i+1..j-1 when segment i->j crosses every intermediate gate with s,t in [0,1] (0x100ffe50). The waypoints {pos = P + t*D, cost} are ordered DESTINATION FIRST, start last. path.cost = cost[0]; the handle is copied; valid = 1.  
  _Evidence:_ wf/pathing/d_buildpath.txt and d_buildpath2.txt. ePath layout: waypoint vector at +4 (12-byte {Vec2, f32}), +0x10 cost, +0x14 eHandle, +0x20 valid.
* **observed**: Task layer. ePointTask::GetPath (0x10103800): take the target from vt[1] and adjust it (0x10103650). Build eLinearPath (ctor 0x100ef500), c = EvaluateCost. If profile.linearpath or c <= 1.5*|to-from|, the result is the 2-point path [to (cost c), from (0)] (0x100ef170). Otherwise it calls vt[5] GetFullPath. ePoint::GetFullPath (0x10103430) uses the network ePoint (allowPartial = task+0x14) when slot >= 0, else the eGrider with goal 0x100f34e0(!flag). ePointExact (0x10103370) uses the network pair 0x10100a50/0x10100700 or the grid 0x100f3290. eAreaInside (0x101038d0) uses 0x10100b20/0x10100930 or grid eSingleArea 0x100f33d0, with nearest area point 0x100ee860(...,8.0). eAreaOutside (0x10103520) uses 0x10100ba0/0x101009d0 or grid 0x100f3430. The eAreaTask ctor (0x101035d0) sets +4 = 1 and +8 = 100000.  
  _Evidence:_ wf/pathing/d_tasks.txt and d_linear.txt.
* **observed**: End-point adjust (0x10103650) runs only when profile.blockers != 0 and |target-from|^2 < 100. If IsPositionBlocked (0x100efee0), it searches rings k = 2,4,...,12 times radius with int(k*2*pi) points per ring and phase entity+0xaa*0.1. If no free point is found it falls back to MoveUntilBlocked (0x100ef2e0). Because no shipped profile sets blockers, this never runs in shipped data.  
  _Evidence:_ wf/pathing/d_endpt.txt (constants 100 at 0x1011aab4, 0.1 at 0x1011bb00, 6.28319 at 0x10126f8c). The 'never runs' conclusion is INFERRED from pp_profiles.set.
* **observed**: EvaluateCost (0x100ef550). If the point was clipped and the clip is strict, the cost is 100000. Otherwise a swept shape (0x100f02a0) of profile.radius collects spatial obstacle areas, excluding the mover's own zones; PassageCost (0x100eeb30) sums the per-area costs, and a sum >= 100000 gives 100000 with blockage {1, owner}. Then n = int(len/0.5) + 1 sub-steps go through eAccurateCostIntegrator (0x100ee5a0), a DDA over heightmap cells adding (1+T+S)*segment length per cell with no water exemption; T < 0 or S < 0 gives 100000 with blockage {2, 0}. The warning text is 'too many iterations count'.  
  _Evidence:_ wf/pathing/d_cost.txt and d_cost2.txt.
* **observed**: Per-area PassageCost (0x100ee9f0) returns 0 for: the mover's own entity, obstacle id 0xff, a child entity, a non-stationary mover farther than 0.5 m, or a related unit whose Relation != 2. It also returns 0 if (handle.ignoreMask & descFlags) != 0. It returns 100000 if handle flag bit0 is set and (profile.blockers & descFlags) != 0. Otherwise it returns ObstacleCost(id).  
  _Evidence:_ wf/pathing/d_cost.txt. INFERRED: what Relation==2 means and which point the 0.5 m is measured from.
* **observed**: Grid fallback (eGrider), used only when slot < 0: ctor 0x100f18d0, setup 0x100f19a0, Search 0x100f1bb0. Cells are 1.6 m over the goal rect clipped by the handle. Each cell is 8 bytes {g, flags: bit31 closed, bit30 open, bits 27..29 parent direction, low bits heap index}. 8 neighbours; heap at 0x101b20e8/ec/f0. f = g + |centre - target|. Step cost comes from 0x100f2990 (terrain integral plus PassageCost), and a step costing >= 100000 is skipped. Goal+0x38 enables an edge mask 1/2/4/8 and the search stops when the mask reaches 0xf. Finish (0x100f2af0): append the target if within d^2 < 5.12 of the end cell and its linear cost < 100000; append cell centres back along the parents (with g); append the start (cost 0); g_pathHeuristic only logs; run dbg_pathSmooth (default 0) passes of ePath::Smooth (0x10101e50); if dbg_pathOptimize, run ePath::Optimize (0x10102380), which drops intermediate points while EvaluateCost(A->P) < 1.5*(P.cost - A.cost). IsPassable (0x10101de0) uses the same rule; Undupe (0x101024b0) removes consecutive duplicates.  
  _Evidence:_ wf/pathing/d_grider.txt, d_grider2.txt, d_gridfinish.txt, d_pathopt.txt.
* **inferred**: The grid fallback is effectively unused with shipped content, because every shipped profile has a Network, so slot >= 0.  
  _Evidence:_ pp_profiles.set contents plus the slot >= 0 branches in 0x10103430, 0x4beb00 and 0x4bec70.
* **observed**: scene.dll cvars: g_pnetGridSize = 10 (block edge in metres); g_pnetPreallocateNodes = 20000; dbg_pathOptimize = 1 (0x101b2164); dbg_pathSmooth = 0 (0x101b2194); g_pathHeuristic (0x101b21c4, debug print only); g_waypointRadius = 10 (used in 0x100d82f0 and 0x100d86e0); v_heightmapSlopeLevel (debug only); v_patherId; v_pathInsideGrid; pro_pnetBuild; dbg_pnetDump; dbg_pathStat.  
  _Evidence:_ wf/pathing/scene_cvars.txt.
* **observed**: Majesty2.exe cvars: m2PathUseObstaclesCheck = 1 (0xabee70, used at 0x4baa50); m2PathShowStruck = 0; m2PathStruckCount = 5 (0xabeed0, used at 0x4bc0c0 and 0x4bd150); m2PathMaxAngle = 90 (0xabef00, used at 0x4bc550, multiplied by 0.017453292); m2PathShowAll = 0; m2ShowImpassableAreas = 0 (0xac5100); m2CheckExactPath = 0 (0xac5130, read in 0x5101c0, 0x5124b0, 0x512800, 0x516430, 0x5192f0, 0x51b080, 0x521a30); m2WaypointBoldTask external/internal radius 20/15; m2Party accelerate/tranquillity radius 15/10; m2Animation_MoveFactor 0.75.  
  _Evidence:_ wf/pathing/exe_cvars.txt.
* **observed**: m2PathMode is a global int at 0xabee40 with values 0..2, set by console atom 0x4ba830 and script function 0x4be080, and read at 0x4baa50, 0x4bc0c0 and 0x4bc550. Mode 2 means a straight 2-point path with no pathfinding. What modes 0 and 1 do is not known.  
  _Evidence:_ wf/pathing/exe_region_4ba.txt; the movement agent's decompile wf/movement/fm3.c (0x4bc0c0).
* **observed**: ePointSmart (exe vt 0x88dc98, GetFullPath 0x4beb00) and ePointExactSmart (vt 0x88dce4, 0x4bec70) override only the full-path stage. If handle slot >= 0 they construct a network xGoal::ePoint(handle, path, from, to, allowPartial=1), write 0.01 to goal+0x2c, set goal+0x18 = this, and call GetPath. The 0.01 write has no effect because GetPath resets best to 1e38. Otherwise they use a stack ePointTask (vt 0x88dcb4: +4=1, +8=100000, +0xc/+0x10 target, +0x14=1) and xTask::ePointTask::GetPath. Clones (0x4bebc0, 0x4bed30) allocate 0x14 bytes with +4=1 and +8=100000.  
  _Evidence:_ 0x4beb3c..0x4beb5c (goal at esp+0x20; 0.01 stored at esp+0x4c = goal+0x2c); scene.dll 0x1010080e overwrites it. wf/pathing/d_exe_smart.txt.
* **observed**: FootMover path request (exe 0x4bc0c0). Mode 2 gives a straight 2-point path. Otherwise, with stuck count n: if n < 1 and FUN_00421490(profile) is false, call FUN_004bef60. Otherwise, for n > 1 the radius becomes 1.3^(n+1)*profile.radius (FUN_004bd350(1.3f, n+1)). It then calls FUN_004bb910(handle, target, n*2, m2PathStruckCount, flag&1, r); if the path is invalid it retries with (StruckCount, StruckCount); a 2-point path shorter than 0.1 goes to FUN_007d13d0.  
  _Evidence:_ Read from the movement agent's decompile wf/movement/fm3.c. The follower logic belongs to the movement subsystem.
* **observed**: Maps contain no prebuilt navigation data. The navigation graph is built at map load from the heightmap and the obstacle zones of placed entities. The only map.net file (campaign_exp_03/intro) is itself a 22x22 HMAP grid of all ground. The .heightmap is HMAP v2 with 0.5 m spacing.  
  _Evidence:_ wf/map.net inspected; the HMAP header and the GRID/MAP0/MAP1 chunks (fourcc immediates at 0x100b69b2, 0x100b69d9, 0x100b6bd2) are decoded by eHeightmap::Load.
* **observed**: Obstacle data in game files: .mdl zones carry 'obstacle' shapes (polygon2/obb2 with radius and rotate); .def files carry ObstacleID; .mi files carry {disableobstacles} and {areadisable "obstacle_l1_"}. Counts: 5183 'destructable', 181 'fly_over', 1914 disableobstacles. Keyword references in scene.dll: obstacle 0x10096945/0x100990a3; areadisable 0x10096a50/0x1009910f; disableobstacles 0x10096a05/0x1009917b; rotateobstacle 0x10099410; obstacleid 0x10099338; ignore_obstacle_height 0x10113825.  
  _Evidence:_ m2tool grep counts; scene.dll string cross-references (wf/tools/strrefs.py).
* **inferred**: 'construction' is commented out in obstacles.set, so ObstacleID 'construction' resolves to 0xff. That gives no network obstacle, and Spawn's 'No obstacle ID' warning fires if a shape exists.  
  _Evidence:_ ObstacleId (0x10101520) returns 0xff for an unknown name; 0x100f9fa0 skips id 0xff; 0x10098250..0x100982b5 is the warning.
* **inferred**: Building the network consumes the global RNG. Any block with more than 7 segments draws 4 values from xRnd::randomizer, so the node layout depends on the RNG state at load, and later random sequences depend on the map's obstacle geometry.  
  _Evidence:_ Observed LCG use at 0x100ffb64 with the imported xRnd::randomizer (0x10119534). Whether it is the same generator as gameplay randomness, and how it is seeded at load, is not traced.

### Open questions

* What exactly do the portal and interval helpers do: 0x100f48e0, 0x100f3ff0 and 0x100f47c0 (the edge's segment inside its BSP cell), 0x100ff6c0 (collecting leaves along a segment), 0x100f8150 (merging intervals) and 0x100f8510 (border portals)? This covers their epsilons, how they handle zero-length portals, and their ordering.
* How does 0x100f40a0 clip segments against other geometry obstacles? For example, are edges inside another INF obstacle removed, and is the clip half-open?
* In 0x100f8bc0, in what order are BSP leaves assigned node ids? This matters only for reproducing A* tie-breaking exactly.
* How do the incremental rebuild functions 0x100f9210, 0x100fa1c0, 0x100f6860 and 0x100f7c80 work? In particular, are neighbour border portals rebuilt, and are node ids reused through the free list?
* What are the goal tests and heuristics of the exact and area network goals (0x10100a50/0x10100700, 0x10100b20/0x10100930, 0x10100ba0/0x101009d0) and of the grid goals (0x100f3290, 0x100f33d0, 0x100f3430, 0x100f34e0)?
* What geometry do the swept shape 0x100f02a0 and the grid step cost 0x100ef1f0/0x100f2990 use, and from which point is the 0.5 m moving-mover distance in PassageCost (0x100ee9f0) measured? What does Relation == 2 mean, and what is 0x10056260?
* Which component answers eNotify 0x2b and fills eHandle.profile?
* What are m2PathMode values 0 and 1? They are read at 0x4baa50, 0x4bc0c0 and 0x4bc550.
* Who uses Node bit30 ('blocked only by unit obstacles')? It is not seen in A* or BuildPath.
* What do ePath::Smooth (0x10101e50) and Shorten do? Smooth is off by default (dbg_pathSmooth = 0).
* How do IsPositionBlocked (0x100efee0), IsSectorBlocked, FindAvoidancePoint and MoveUntilBlocked (0x100ef2e0) work? These are local avoidance and end-point adjust, which shipped profiles never trigger.
* What is g_waypointRadius = 10 used for in 0x100d82f0 and 0x100d86e0?
* What is the eProfile ctor's default slope[16] when a profile has no 'slope' key? Every shipped profile defines one.
* Is the effective terrain multiplier of 2+T+S inside emitted terrain rects (versus factor 1 on plain ground) intended, and does it match observed in-game behaviour?
* What metric does CreateObstacleFromVolumes compare when it picks an OBB over a circle? Presumably area.
* Where does the map's world/pather clip rect come from (ClipperCommon 0x100c6460 and Clipper+0x10), and which entities set ignore_pather_bound?
* Is xRnd::randomizer, used by the BSP builder, the same generator as gameplay randomness? Is it reseeded before the network is built at event 0x3305, which matters for multiplayer and replay sync?
* How does the follower consume destination-first paths, and when are paths re-requested? This belongs to the movement subsystem.

## Combat

_Scope: combat (RPGModule stats, UnitAction/ActionManager, Attacker range and facing, ComputeHit/ApplyHit, effects, Missile, Health, Level/exp)_

**Provisional** (single trace).

### Spec

COMBAT SPEC (Majesty2.exe; addresses are VAs). Use f32 throughout (x87 keeps intermediates in 80-bit; the values stored are raw, dmg and exp). Time: now_ms: u32 = eQuantImpl::current (ms); dt: f32 = eQuantImpl::delta (seconds). The world is Z-up; '2D' means (x, y).

== 0. CONSTANTS ==
DEG2RAD = 0.017453292
DEF_NUM = 55.0 (0x889fc4); DEF_OFS = 50.0 (0x882b6c); DEF_SUB = 0.1 (0x882d90); EXP_LVL_STEP = 0.1
EPS_DIV = 1e-6 (divisor guard; mana_cost>0 test; aoe>0 test in the score); EPS_HIT = 1e-5 (ApplyHit |dmg|, HealthChange |delta|)
MAX_HITS = 30; MAX_EFFECTS = 8; AOE_CAP = 150; MAX_PETS = 10
MISSILE_DEFAULT_VELOCITY = 13.0; MISSILE_CEILING_Z = 200.0; ACTION_WATCHDOG_S = 10.0
KNOCKBACK: force = 300.0 + ((rng.next_u32() >> 8) as f32) * 2.98023e-05   // xRnd: s = s*0x7ff8a3ed + 0x2aa01d31; value = s>>8; range [300,800)
Tunables (xSet, overridable by .con): m2MinDPS = 1.0; m2ManaAndHealthGrowLevelFactor = 1.2; m2DPSGrowLevelFactor = 0.07; m2LevelUpSpeed = 1.0 in code, 6.0 in the shipped interface/cs/m2gameconst.con.

== 1. STATIC DATA ==
#[repr(usize)] enum Skill { Melee = 0 /*hth,h2h*/, Missile = 1 /*range,dst*/, Magic = 2 }
struct RpgParams {            // gamedata/units/rpg_params.xml
  strength, agility, intellect, stamina, max_health, max_mana: f32,  // default 0
  movement: f32 /*1*/, dps: [f32;3], defence: [f32;3], frequency_factor: f32 /*1*/,
  angle: [f32;4]  /*radians = xml_deg*DEG2RAD; default deg [1,2,10,15]*/,
  distance: [f32;4] /*default [1,2,10,15]*/,   // index: 0 h2hDa, 1 h2hDe, 2 dstDa, 3 dstDe
  min_distance, max_distance: f32 }
// Meaning (inferred): De = max engage distance/angle at which an attack may start; Da = approach (stop) distance used by movement.

enum Alignment { Harm=0, Help=1, Buff=2 }  enum ActKind { None=0 /*also ''*/, Attack=1, Heal=2 }  enum Location { Self_=0, Target=1 }
enum EffectKind { Damage=1, Summon=2, Theft=3, Taunt=4, Knockback=5, AddPerk=6, RemovePerk=7, AddPerkSelf=8, HealSelf=9 }
struct Effect { tag: Tag, value: f32, cap: i32, remove_pets: bool, kind: EffectKind }
struct ActionStatic {         // gamedata/units/unit_actions.xml
  name: Tag, ranged: bool, trim_distance: bool /*default false*/, mana_cost: f32 /*0*/, cool_down: f32 /*seconds, 0*/,
  aoe_radius: f32 /*0*/, range_mod: f32 /*1, unused*/, missile_velocity: f32 /*13*/, alignment: Alignment, kind: ActKind,
  used_skill: Skill, skill_mod: f32 /*1*/, min_unit_level: i32, location: Location,
  groups: [bool;6] /*[never_set, self, ally_unit, ally_building, enemy_unit, enemy_building]*/,
  filter_classes: Vec<Tag>, units: Vec<Tag>, system: bool, animation: Tag /*from action_effects*/, fx: ActionFx,
  effects: ArrayVec<Effect, 8> }
Effects parse order: if kind is Attack or Heal, push Effect{kind: Damage, value: 0} first. Then, in file order: taunt -> Taunt; theft -> Theft; healSelf=v -> HealSelf{value: v}; knockback -> Knockback; addPerk=t -> AddPerk{t}; removePerk=t -> RemovePerk{t}; addPerkSelf=t -> AddPerkSelf{t}; <Summon name cap removePets> -> Summon. 'healthRestore' is ignored.
struct ActionFx { missile: EntityId, self_/weapon/target/arrow: FxSlot{ event: None=0|OnStart=1|OnApply=2|OnSpawnMissile=3, effect: Tag, bone: Tag } }   // action_effects.xml
struct Weapon { time_diff: f32 /*1*/, guns_count: i32 /*1*/, enchants: ArrayVec<Tag,4>, missile, fx1, fx2, .. }   // unit_decour.xml; all shipped weapons have time_diff = 1

== 2. DERIVED STATS (RPGModule) ==
struct EffectorCache { strength, agility, intellect, stamina, max_health, max_mana: f32 /*additive, 0*/, dps: [f32;3], defence: [f32;3] /*additive*/, movement: f32 /*mult, 1*/, frequency_factor: f32 /*mult, 1*/ }
Perk blocks: MeleeSkill dps[0] += v; MeleeResistance defence[0] += v; MissileSkill/MissileResistance index 1; MagicSkill/MagicResistance index 2. Removing a perk subtracts v.
Item and effector events: additive fields do cache.x += delta; movement and frequency_factor do cache.x *= factor.
struct Rpg { base: &RpgParams, rnd: [f32;4] /*str,agi,int,sta*/, cache: EffectorCache, is_hero: bool /*class tag 'hero'*/, level: i32 /*Level.level, 1-based*/ }
fn stat(r, k) = r.cache[k] + r.rnd[k] + r.base[k]          // k in {str, agi, int, sta}
fn l_hp(r)  = if r.is_hero { (r.level + 2) as f32 * m2ManaAndHealthGrowLevelFactor } else { 1.0 }
fn l_dps(r) = if r.is_hero { (r.level + 5) as f32 * m2DPSGrowLevelFactor } else { 1.0 }
fn max_health(r) = (base.max_health + base.stamina + rnd.sta) * l_hp(r) + (cache.max_health + cache.stamina)
fn max_mana(r)   = (base.max_mana + base.intellect + rnd.int) * l_hp(r) + (cache.max_mana + cache.intellect)
fn dps(r, i) { let (b, rn, c) = match i { 0 => (base.strength, rnd.str, cache.strength), 1 => (base.agility, rnd.agi, cache.agility), _ => (base.intellect, rnd.int, cache.intellect) };
               f32::max(m2MinDPS, (base.dps[i] + b + rn) * l_dps(r) + cache.dps[i] + c) }
fn defence(r, i) = f32::max(0.0, base.defence[i] + cache.defence[i])
fn movement(r) = cache.movement * base.movement;  fn frequency_factor(r) = cache.frequency_factor * base.frequency_factor
fn ff_or_one(e) = e.rpg.map(frequency_factor).unwrap_or(1.0)   // 0x4d2d30

== 3. HIT ==
#[derive(Clone, Default)] struct Hit { effects: ArrayVec<Effect,8>, archer: Option<EntityId>, target: Option<EntityId>, exp: f32, damage: f32, raw: f32, skill: Skill }
fn compute_hit(att, tgt, divisor, skill, skill_mod, h: &mut Hit) {           // 0x4d2730
  let (Some(ar), Some(tr), Some(al), Some(tl)) = (att.rpg, tgt.rpg, att.level, tgt.level) else { return };
  if !(divisor > 1e-6) { return }
  let raw = frequency_factor(ar) * dps(ar, skill) * skill_mod / divisor;
  let dmg = (55.0 / (defence(tr, skill) + 50.0) - 0.1) * raw;
  let a = att.animations_fsm().map(|f| f.current_anim_value()).unwrap_or(0.0);  // 0x530c80; meaning unknown, see open questions
  let lvl = f32::max(1.0, 1.0 + 0.1 * (tl.level - al.level) as f32);
  h.exp = (a + 1.0) * m2LevelUpSpeed * lvl;  h.damage = dmg;  h.raw = raw;  h.skill = skill;
  h.archer = Some(att);  h.target = Some(tgt);
}
fn build_hits(act, att, targets, divisor) -> ArrayVec<Hit,30> {                 // 0x4a2960
  for t in targets { if !t.death.alive || act.effects.is_empty() || !filter(act, t) { continue }
    let mut h = Hit { effects: act.effects.clone(), archer: Some(att), target: Some(t), ..Default::default() };
    compute_hit(att, t, divisor, act.used_skill, act.skill_mod, &mut h);
    if act.kind == Heal { h.damage = -h.raw }    // heals ignore defence
    out.push(h) }                                // more than 30 is an error
}
fn filter(act, t) = act.filter_classes.is_empty() || act.filter_classes.iter().any(|c| t.has_class(c))

== 4. EXECUTE (UnitAction::Apply core, 0x4a3820) ==
fn execute(inst, att, target) -> bool {
  inst.prune_dead_pets();
  let Some(target) = target else { return false };  if att.inventory.is_none() { return false }
  let w = att.inventory.weapon();                                   // item dynamic_cast to Weapon
  let divisor = ff_or_one(att) * w.map_or(1.0, |w| w.time_diff);    // raw = dps*skill_mod/time_diff
  let guns = w.map_or(1, |w| w.guns_count);
  let targets = if act.aoe_radius > 0.0 { gather_aoe(act, att, target) } else { vec![target] };
  let mut hits = build_hits(act, att, &targets, divisor);
  if !hits.is_empty() {
    if act.alignment == Harm { for tag in w.enchants { for h in &mut hits { if !h.effects.iter().any(|e| e.kind == AddPerk && e.tag == tag) { h.effects.push(Effect{kind: AddPerk, tag, ..}) } } } }
    if act.ranged { spawn_missiles(act, att, target, hits, guns) } else { apply_hits(&hits, ctx); inst.pets.extend(ctx.summoned) }
  }
  if act.mana_cost > 1e-6 { att.mana.add(-act.mana_cost) }          // charged even with zero hits
  inst.cooldown_end_ms = now_ms + (act.cool_down * 1000.0) as u32;   // truncation
  true
}
fn gather_aoe(act, att, target) {                                    // 0x4a3440; requires att.nationality active
  let c = if act.location == Target { target.pos } else { att.pos };  let r = act.aoe_radius;
  // candidates deduplicated, at most 150; inclusion test: dist2d(e.pos, c) < r (strict)
  self: include att if dist3d(att.pos, c) < r;  ally_unit: units with relation in {3, 2};  ally_building: buildings with relation 3, then 2;
  enemy_unit: units with relation 1;  enemy_building: buildings with relation 1
}
Group predicates (CanUse/score): self: owner == target; ally_unit: target.has(Game::Unit) && relation in {2, 3}; ally_building: target.has(Building) && relation in {2, 3};
enemy_unit: Unit && relation == 1; enemy_building: Building && relation == 1; slot 0 is always false. relation = diplomacy(owner.nat, target.nat) (0x5575d0; both nationalities active, else false).

== 5. EFFECTS ==
fn apply_hits(hits, ctx) { for h in hits { apply_effects(h, ctx) } }   // 0x4a9390
fn apply_effects(h, ctx) -> bool {                                     // 0x4a8e30
  let t = h.target; if t.dead() || t.in_building() { return false }
  if let Some(e) = h.effects.iter().find(|e| e.kind == Knockback) { if knockback(h, e) { return true } }   // all other effects skipped
  let mut any = false; for e in h.effects.iter().filter(|e| e.kind != Knockback) { any |= handler(e.kind)(h, e, ctx) } any
}
Damage     -> apply_hit(h)
Summon     -> require archer && ctx.count != 3; d = normalize(t.x - a.x, 0, t.z - a.z) /*sic: x and z*/; spawn e.tag at t.pos - 2*d; honour e.cap and e.remove_pets
Theft      -> gold = sum of the target's two stores (unit: Game::Unit purses +0x44/+0x48; building: two treasuries); zero both; if gold > 0 { att.add_gold(gold); fx 'theft' }
Taunt      -> require archer; if t.rpg.is_some() && !t.rpg.test('test_taunt') { return false }; force_target(t, archer)
Knockback  -> require t.knockback idle && t.rpg.test('test_knockback'); n = normalize2d(t.xy - a.xy) (fallback (0,0,1)); v = normalize(n.x, n.y, 1.0); kb.start(v * force, h.clone()) /*hit applied later, inferred*/; true
AddPerk    -> t.rpg.add_perk(e.tag);  RemovePerk -> t.rpg.remove_perk(e.tag);  AddPerkSelf -> att.rpg.add_perk(e.tag)
HealSelf   -> require archer; let mut h2 = h.clone(); h2.target = h.archer; h2.damage = -(e.value * h.raw).abs(); apply_hit(&h2)   // exp NOT cleared: archer gains h.exp again
rpg.test(tag): returns false if the test object is trivially neutral; otherwise apply each of the unit's perks to it and return true only if a non-neutral active block survives (0x66c620).

== 6. APPLY HIT (0x4d2d80) ==
fn apply_hit(h) -> bool {
  let Some(t) = h.target else { return false };
  if h.damage.abs() < 1e-5 { return false }
  if t.unit().map_or(false, |u| u.in_building) { return false }
  if !t.death.alive { return false }
  if let Some(a) = h.archer { a.level.add_experience(h.exp) }
  if h.damage > 0.0 && t.unit().is_some() { play_hit_fx(t) }
  t.health.add(-h.damage);                       // clamp, then set_value(v, false)
  emit_event(0x6ad00a, t);
  let pct = if t.health.has_max { h.damage / t.health.max * 100.0 } else { h.damage };
  if t.health.value > 0.0 { notify(t, 0x47 /*Damaged*/, {attacker: h.archer, pct}) }
  else { notify(t, 0x50 /*Killed*/); emit_event(0x6ad00b, {attacker: h.archer, target: t}) }
  script_notify(t, 8, h.archer);                 // 0x679830
  true
}
Health { value, min, max, has_min, has_max, lock_a, lock_b }
fn set_value(v, force) { if (lock_a || lock_b) && !force { return } if v == value { return } let delta = v - value; value = clamp(v); emit_event(0x6ad122, {owner, delta}) }
// clamp: if has_min && v < min { min } else if has_max && v > max { max } else { v }
// set_max(m): buildings max = m; units keep the value/max ratio. On notify 0x50, Death.alive = false.

== 7. MISSILE ==
spawn_missiles: bones = attacker launch bones sorted by distance to target; for g in 0..guns { m = spawn(fx.missile, bones[g].pos); m.launch(start, target, hits.clone(), act.missile_velocity) }
launch: aim = attacker's current target point if hits[0].archer is attacking this target, else the target's aim point (buildings: their position); no target means cancel.
setup: d2 = (aim.xy - start.xy).len_sq(); k = 0.01 * d2.powf(0.04); slope = (k*d2 + aim.z - start.z) / d2.sqrt(); mode = 1 (ballistic)
tick(dt): step = dt * velocity; rem = (aim.xy - pos.xy).len();
  if step > rem || pos.z >= 200.0 { if launched { apply_hits(&hits); play arrival fx } delete; return }
  dir = if rem_sq > 1e-5 { (aim.xy - pos.xy) / rem } else { (1, 0) }; pos.xy += dir * step;
  if mode == 1 { let s = (pos.xy - start.xy).len(); pos.z = start.z + slope*s - k*s*s }
  aim = target's current aim point (homing every tick)
No miss chance; damage and exp are fixed at launch.

== 8. ACTION SELECTION ==
fn can_use(inst, owner, target, score: &mut f32) -> bool {     // 0x4a2780
  *score = -1.0;
  if inst.cooldown_end_ms != 0 { if now_ms < inst.cooldown_end_ms { return false } inst.cooldown_end_ms = 0 }
  if act.mana_cost > 1e-6 && !(act.mana_cost <= owner.mana.value) { return false }
  if owner.level < act.min_unit_level { return false }
  if !summon_caps_ok() { return false }
  if act.kind == Heal && target.health.map_or(false, |h| h.max <= h.value) { return false }
  if owner.rpg.map_or(false, |r| r.block_counter > 0 && act.mana_cost > 1e-6) { return false }
  if act.alignment == Buff && target.rpg.is_some() && act.effects.iter().all(|e| target.rpg.has_perk(e.tag)) { return false }
  if owner.team != target.team && !act.ranged && act.trim_distance && !target.is_building()
     && dist2d(owner.pos, target.pos) - rsum > avg_param(owner, target, distance[H2H_DE]) + rsum { return false }
  if !filter(act, target) || !(0..6).any(|i| act.groups[i] && group_pred(i, owner, target)) { return false }
  *score = dps(owner.rpg, act.used_skill) * act.skill_mod * act.effects.len() as f32;
  if act.aoe_radius > 1e-6 { *score *= 1.5 }
  true
}
choose_action(mgr, alignment): best = -0.5; pick the first entry with the strictly greatest score among those with static.alignment == alignment and can_start.

== 9. ACTION MANAGER ==
phase: 0 idle, 1 started, 2 applying, 3 applied; timer: f32; lock: bool
start(idx, target): fail if locked || owner.knocked_back || !can_start(idx) (idx valid; not running with phase > 1; can_use).
  phase = 1; timer = 0; if act.animation is empty { enter_apply(); apply(); finish() } else { notify(owner, 0x36, act.animation) }
on notify 0x37 with marker 'ATTACK' and phase >= 1: type 0 -> enter_apply() (phase 2; fx OnStart); type 1 -> cancel(); type 2 -> finish()
on notify 0x38 with marker 'ATTACK': flag 0 -> apply(), otherwise cancel()
on quant: if phase == 1 && has animation { timer += dt; if timer >= 10.0 { enter_apply(); apply(); finish() } }
apply(): require phase 2 && target alive && !target.in_building, else abort; lock; if execute(..) { phase = 3; fx: ranged -> OnSpawnMissile + arrow fx, melee -> OnApply } else abort
finish(): phase 3 -> 0; notify(owner, 0x30 /*ActionFinished*/).  cancel(): reset when phase > 1.
Attack cadence = animation timing plus AI latency; cool_down only gates that action.

== 10. ATTACKER UPDATE (0x52c170) ==
if owner.team == target.team { return start_best() }                    // no range or facing test
tp = attacker_target_point(target)                                      // 0x52c020; contains randomness
rsum = mover_radius(owner) + mover_radius(target)
edge = (tp.xy - owner.xy).len() - rsum
max_range = if ranged { owner.distance[DST_DE] + rsum } else { avg_param(owner, target, distance[H2H_DE]) + rsum }
if max_range < edge { return State::Approach /*2*/ }
dir = normalize2d(tp.xy - owner.xy) (fallback (1,0)); angle = acos(min(1.0, dot(owner.forward.xy, dir)))
limit = if ranged { owner.angle[H2H_DE] } else { owner.angle[DST_DE] }  // SIC: swapped
if !(angle < limit) { return State::Turn /*3*/ }  return if start_best() { State::Acting /*4*/ } else { State::Idle /*0*/ }
avg_param(o, t, f) = if t.rpg.is_some() && !t.has_class('building') { (f(o) + f(t)) / 2.0 } else { f(o) }
Movement uses Da: avg h2hDa + rsum (melee), avg dstDa + rsum, or owner dstDa + rsum.

== 11. LEVEL / EXPERIENCE ==
Level { max: i32 /*1*/, level: i32 /*1*/, exp: f32, points: ArrayVec<f32,102> /*points[level] = exp needed to leave 'level' (stored at +0x30+4*level)*/, locked: bool }
add_experience(x): if !locked && level != max { exp += x; check_level_up() }
check_level_up(): while !locked && exp >= points[level] {
  let thr = points[level]; level += 1;
  if level == max { notify(0x35, level); emit_event(0x6ad125, {owner, level}); exp = 0.0; return }
  exp -= thr; if exp < points[level] { notify(0x35, level); emit_event(0x6ad125, {owner, level}); return } }
Health handles notify 0x35 by calling set_max(max_health()) with the ratio kept.

== 12. IDS ==
Notifies: 0x47 Damaged{attacker, pct}, 0x50 Killed, 0x30 ActionFinished, 0x35 LevelChanged, 0x36 PlayAnimation(tag), 0x37 AnimMarker{tag, type}, 0x38 AnimEvent{tag, flag}, 9 Quant, 0x4a ally-attacked (sent by Death to group members when pct > 0).
Events: 0x6ad122 HealthDelta{owner, delta}, 0x6ad00a Attacked{target}, 0x6ad00b Killed{attacker, target}, 0x6ad125 LevelUp{owner, level}, 0x6ad09a..0x6ad0c0 EffectorParams field changes.
Non-combat HP writers, outside this spec: HealthChange perk 0x48a880 (clamp(hp+value) per tick; no defence, no exp), CommodityRest 0x442bd0, potion 0x6506e0, RepairBuildingTask 0x51bb70, BuildingDeath 0x554f40, GoSafetyBuildingMovement 0x514340.

### Findings

* **observed**: rpg_params.xml is loaded (0x451700) into a 0x68-byte RPGParams: +0 strength, +4 agility, +8 intellect, +0xc stamina, +0x10 maxHealth, +0x14 maxMana, +0x18 movement, +0x1c dps[3], +0x28 defence[3], +0x34 frequencyFactor, +0x38 Angle[4], +0x4c Distance[4], +0x60 minDistance, +0x64 maxDistance.  
  _Evidence:_ Loader 0x451700. Sub-loader 0x451680 pushes the keys 'h2hDa','h2hDe','dstDa','dstDe' in that order for both the Angle and Distance blocks. Angle is multiplied by 0.017453292 (degrees to radians) before it is stored. Defaults: movement 1, frequencyFactor 1, Angle {1,2,10,15} degrees, Distance {1,2,10,15}; stats, dps and defence default to 0.
* **observed**: Damage channels: index 0 is melee (hth, h2h, hand_to_hand), 1 is missile (range, dst, distance), 2 is magic. There are no other damage types or elements.  
  _Evidence:_ The DDA editor (0x452100) labels the indices hand_to_hand, distance and magic. The unit_actions used_skill enum is parsed in 0x4a6590 as melee=0, missile=1, magic=2. Perk blocks in 0x48a440 map melee* to index 0, missile* to 1 and magic* to 2.
* **observed**: The base stat getters return cache + unitclassrandomization + static.  
  _Evidence:_ The RPGModule access interface is at RPG+0x18, with vtable slots 0 str 0x66c0f0, 1 agi 0x66c110, 2 int 0x66c140 and 3 sta 0x66c170. Each adds the EffectorParams cache (RPG+0x28, params at +0x30), the random offsets (RPG+0x104 str, +0x108 agi, +0x10c int, +0x110 sta; setter 0x66c290 takes them as (agi,str,sta,int)) and the static RPGParams (RPG+0x100).
* **observed**: maxHealth = (base.maxHealth + base.stamina + rnd.sta) * Lhp + (cache.maxHealth + cache.stamina). maxMana = (base.maxMana + base.intellect + rnd.int) * Lhp + (cache.maxMana + cache.intellect). Lhp = isHero ? (level+2) * m2ManaAndHealthGrowLevelFactor : 1.  
  _Evidence:_ Slot 4 is 0x66ca40 and slot 5 is 0x66cac0. m2ManaAndHealthGrowLevelFactor lives at 0xad0510; its xSet initializer 0x86db10 sets the default 1.2.
* **observed**: dps(i) = max(m2MinDPS, (base.dps[i] + base.stat_i + rnd.stat_i) * Ld + cache.dps[i] + cache.stat_i), where stat_i = [strength, agility, intellect][i] and Ld = isHero ? (level+5) * m2DPSGrowLevelFactor : 1.  
  _Evidence:_ Slot 7 is 0x66cb40. m2MinDPS is at 0xad04e0 (default 1.0, init 0x86dad0). m2DPSGrowLevelFactor is at 0xad0540 (default 0.07, init 0x86db60).
* **observed**: defence(i) = max(0, base.defence[i] + cache.defence[i]). It has no stat term and no level term. movement = cache.movement * base.movement. frequencyFactor = cache.ff * base.ff.  
  _Evidence:_ Slot 8 is 0x66c310, slot 6 movement is 0x66c1a0 and slot 9 ff is 0x66c1c0.
* **observed**: isHero means EntityClasses has the class tag 'hero'. Level is Level component +0x1c and is 1-based: the Level ctor sets level=1 and max=1.  
  _Evidence:_ 0x572060 checks tag global 0xacb734 ('hero'). 0x66ee30 returns the Level component. The Level ctor 0x56a3b0 writes [+0x18]=1, [+0x1c]=1, exp [+0x24]=0.0 and lock [+0x1c4]=0.
* **observed**: Shipped data sets m2LevelUpSpeed to 6; its code default is 1.0. Nothing in the data overrides m2MinDPS, m2ManaAndHealthGrowLevelFactor or m2DPSGrowLevelFactor.  
  _Evidence:_ interface/cs/m2gameconst.con contains 'm2LevelUpSpeed 6'; the global is 0xac05cc, initialized by 0x85f150. An m2tool grep for the other three names found no hits.
* **observed**: Effector cache aggregation: stat, maxHealth and maxMana changes are added to the cache, but movement and frequencyFactor changes are multiplied into it.  
  _Evidence:_ Event handler 0x647e60 reads the current value through the getter slot and either does fadd [event data] (slots str..maxMana, e.g. 0x647f17) or fmul [event data] (movement at 0x6480a5, ff at 0x6481a2) before calling the setter. EffectorParams setters emit events 0x6ad09a..0x6ad0c0.
* **observed**: Perk blocks change per-channel stats additively: MeleeSkill adds to dps[0] and MeleeResistance adds to defence[0]; the Missile* and Magic* variants act on indices 1 and 2. Removing a perk subtracts the same amount.  
  _Evidence:_ Apply is 0x48a440 and remove is 0x48a530; block tag globals are 0xa13174..0xa13190. Other block types (perks.xsd BlockType list up to Fearless) were not analysed.
* **observed**: The HealthChange perk tick bypasses combat math: no defence, no exp.  
  _Evidence:_ 0x48a880 computes new = clamp(hp + value) and returns if |delta| < 1e-5. If the value went down it sends event 0x6ad00a. It then sends notify 0x47 (alive) or 0x50 (killed) with a null attacker and calls Health.SetValue(new, false).
* **observed**: ComputeHit(att, tgt, divisor, skill, skill_mod, hit), 0x4d2730: raw = att.ff * att.dps(skill) * skill_mod / divisor; dmg = (55/(tgt.defence(skill) + 50) - 0.1) * raw. It leaves the hit untouched if either entity is null, lacks RPGModule or Level, or if !(divisor > 1e-6).  
  _Evidence:_ 0x4d2878 calls dps (slot +0x1c), 0x4d2885 calls ff (+0x24), then fmul skill_mod, fdiv divisor (raw); 0x4d28a5 calls the target's defence (+0x20). Constants: fadd 50 @0x882b6c, fdivr 55 @0x889fc4, fsub 0.1 @0x882d90, fmul raw. The guard uses 1e-6 @0x88f398. Attacker RPG/Level and target RPG/Level are taken from args 0 and 1 (0x4d2735, 0x4d2776).
* **observed**: Defence multiplier m(def) = 55/(def+50) - 0.1, with no clamp: m(0)=1.0, m(50)=0.45, m(100)=0.2667, m(200)=0.12, m(500)=0, and negative above 500, which would heal the target.  
  _Evidence:_ This is the formula above. Shipped defence_* values range from 0 to 200, so the multiplier stays at or above 0.12 unless perks add defence. ApplyHit only rejects |dmg| < 1e-5, so a negative value would be applied.
* **observed**: Exp per hit = (A + 1) * m2LevelUpSpeed * max(1, 1 + 0.1 * (tgt.level - att.level)). It is written to hit+0xb4 and granted per successful ApplyHit, not per kill. Heals grant it as well.  
  _Evidence:_ 0x4d28d9: eax = [tgtLevel+0x1c] - [attLevel+0x1c]; fild; fmul 0.1; fld1; fadd; then fcom/test ah,0x41 selects max(1, x); fmul [0xac05cc]; fmulp; fstp [esi+0xb4]. A comes from 0x530c80 when 0x420710 (dynamic_cast to AnimationsFSM) succeeds, and is 0 otherwise.
* **unknown**: A, the animation term in the exp formula, is a float taken from the attacker's current animation. Its exact meaning is unknown; it is probably the duration of the current or attack animation.  
  _Evidence:_ 0x530c80: if [fsm+0x7c] != 0 it calls 0x4c8250(owner, &fsm[+0x70]). That function looks up Animations(owner).Animator(tag) and calls animator[+8]->vfunc slot 6 (+0x18) with float [desc+4]. It returns 0 if there is no state or animator.
* **observed**: In the UnitAction path, frequencyFactor cancels out of per-hit damage. divisor = ff * Weapon.timeDiff, so raw = dps(skill) * skill_mod / timeDiff. All 86 shipped weapons have timeDiff = 1 and rpg_params never sets frequencyFactor, so per-hit raw = dps(skill) * skill_mod.  
  _Evidence:_ 0x4a3964: weapon = 0x647c70 (inventory item dynamic_cast to Game::Weapon). Weapon present: fld [w+0x17c], else fld1. Then 0x4d2d30 (ff, or 1.0 without RPG), fmul, stored as divisor. guns = [w+0x180] or 1. Weapon loader 0x58dcb0 keys include timeDiff and gunsCount. Data check: unit_decour has 86 weapons, all timeDiff=1, none with gunsCount.
* **observed**: No other frequencyFactor consumer was found. StartAction does not pass ff to the animation, so ff does not change attack speed either.  
  _Evidence:_ Scanning for RPG getter calls followed by vtable +0x24 found only ComputeHit, 0x4d2d30 and the cache handler 0x647e60. StartAction 0x70d1f0 sends eNotify 0x36 with only the animation tag (0x70d387 to 0x70d3a6, via 0x4b8be0/0x4206e0).
* **observed**: There is no randomness in hit resolution: no hit chance, no miss, no crit and no damage variance. Every hit that passes the target filters lands. Missiles home onto the target.  
  _Evidence:_ Randomizer use (xRnd 0x87d0d0, LCG multiplier 0x7ff8a3ed) appears in the combat ranges 0x4a0000-0x4aa000, 0x4d2000-0x4d4000, 0x52b000-0x52d000, 0x70a000-0x710000 and 0x723000-0x725000 only for the knockback force (0x4a91c5) and the Attacker target point (0x52c020).
* **observed**: BuildHits(att, targets, divisor, out), 0x4a2960: for each target that is alive, where the action has at least one effect and the Filter passes, it builds a Hit (ctor 0x44fb00, zero-initialized), copies the effects, sets archer and target, and calls ComputeHit(used_skill +0x24, skill_mod +0x28). It then calls the type handler and appends to a StackArray<30>.  
  _Evidence:_ Type handlers are installed by ctor 0x4a2250: none 0x4a1ca0 and attack 0x4a1c70 both return true; heal 0x4a1c80 sets hit.damage = -hit.raw, so heals ignore defence.
* **observed**: Every action of type attack or heal gets an implicit Damage effect (kind 1) as its first effect. Effects keys map to kinds: Summon 2, theft 3, taunt 4, knockback 5, addPerk 6, removePerk 7, addPerkSelf 8, healSelf 9. The maximum is 8 effects.  
  _Evidence:_ Parser 0x4a6977: if type is 1 or 2, push {kind 1}. Key handling: 'taunt' edi=4 (0x4a6a07); 'theft' ebp=3; 'healSelf' kind 9 (0x4a6b68); 'knockback' edi=5; 'addPerk' 6 (0x4a6d66); 'removePerk' 7; 'addPerkSelf' 8; 'Summon' 2 (0x4a7240). Each effect entry is 0x14 bytes: +0 tag, +4 value, +8 cap, +0xc removePets, +0x10 kind. More than 8 triggers the 'StackArray<8>: overflow' assert.
* **observed**: Effect application, 0x4a8e30: returns false if the target is dead or in a building. If a Knockback effect is present and its handler returns true, the call returns true at once and every other effect, including Damage, is skipped. Otherwise all non-knockback effects run in order and their results are OR-ed.  
  _Evidence:_ The handler table at 0xa1358c is initialized by 0x4a9750: 1 0x4a8de0 ApplyHit, 2 0x4a94e0 Summon, 3 0x4a8e00 Theft, 4 0x4a8fe0 Taunt, 5 0x4a9060 Knockback, 6 0x4a9240 AddPerk, 7 0x4a9320 RemovePerk, 8 0x4a92b0 AddPerkSelf, 9 0x4a93e0 HealSelf. 0x4a9390 applies a whole hit list.
* **observed**: ApplyHit(hit) -> bool, 0x4d2d80, in this order: (1) reject if the target is null, |dmg| < 1e-5, the target Game::Unit has in_building set, or the target's Death is not alive; (2) if there is an archer, Level.AddExperience(exp); (3) if dmg > 0 and the target has a Game::Unit, play hit FX (0x744b80); (4) Health.Add(-dmg); (5) event 0x6ad00a; (6) pct = hasMax ? dmg/max*100 : dmg; (7) if hp > 0 send notify 0x47 {attacker, pct} to the target, otherwise notify 0x50 plus event 0x6ad00b {attacker, target}; (8) call 0x679830(target, {8}, attacker); (9) return true.  
  _Evidence:_ Helpers: Unit comp 0x415590 (Unit+0x20 in_building, +0x21 can_interact); Death check 0x4d36a0; AddExperience 0x56a460; Health comp 0x4b9e20; Add 0x443070, then clamp 0x443010/0x442f50, then SetValue 0x56d260.
* **observed**: Health.SetValue(v, force), 0x56d260: returns if either lock byte (+0x2d, +0x2e) is set and force is false. Returns if v == value. Otherwise delta = v - old (computed before clamping), value = clamp(v), and it sends event 0x6ad122 {owner, delta}. The clamp uses min only if hasMin and max only if hasMax.  
  _Evidence:_ Health fields: +0x18 clamp object, +0x1c value, +0x20 min, +0x24 max, +0x28 hasMin, +0x29 hasMax. Clamp 0x442f50 checks the lower bound first, then the upper. SetMax 0x56d5b0 keeps the value/max ratio for units and sets max directly for buildings.
* **observed**: HealSelf (kind 9) copies the hit, retargets the copy to the archer and sets its damage to -|value * hit.raw| (raw excludes defence), then calls ApplyHit. The copied exp is not cleared, so the archer is granted the hit's exp a second time.  
  _Evidence:_ 0x4a93e0 calls copy 0x4a97b0, which copies +0xb4 exp, +0xb8, +0xbc and +0xc0. It relinks target (+0xac) to archer (+0xa4), then fld [effect+4]; fmul [copy+0xbc]; fabs; fchs; stores to +0xb8; calls 0x4d2d80. Data examples: healSelf = 0.1, 2 and 5.
* **observed**: Knockback (kind 5) requires the target's Knockback component to be idle ([+0x18]==0) and RPG Test('test_knockback') to pass. It computes n = normalize2D(t.xy - a.xy) (fallback Vec3::K), v = normalize(n.x, n.y, 1) and force = 300 + (rnd>>8)*2.98023e-05, which lies in [300, 800). It then calls 0x70a9c0(kb, v*force, hit) and returns true.  
  _Evidence:_ Handler 0x4a9060; the randomizer is used at 0x4a91c5; the wrapper 0x66c750 calls Test(0xad0550 = 'test_knockback', created at 0x86dbec).
* **inferred**: Knockback probably keeps the hit and applies its damage later, when the knockback resolves.  
  _Evidence:_ 0x70a9c0 receives the hit, and 0x70a460/0x70a6c0 reference 'damage'. The deferred application was not traced.
* **observed**: RPG Test(tag), 0x66c620: fetches a test object (0x66ba70 uses SE 0xad042c and the perk DB lookup 0x48bd10, falling back to a default). It returns false if the test is trivially neutral. Otherwise it applies each of the unit's perks (RPG+0x178..+0x17c, via 0x48a3f0) and returns true only if some active, non-neutral block remains (0x48cdd0, which checks 10 blocks against neutral tags 0xa13194/0xa131c8).  
  _Evidence:_ Code at 0x66c65b-0x66c6c6. Neither 'test_knockback' nor 'test_taunt' appears in shipped text data, and gamedata/units/perks.xml contains only its root element in all expansions (txml 104 bytes).
* **observed**: Taunt (kind 4) needs an archer. If the target has an RPG module and fails Test('test_taunt') it returns false; otherwise it calls 0x4d2ab0(target, archer), which forces the target to attack the archer. Theft (kind 3, 0x4d2fd0) takes all gold from both of the target's stores (a unit's two purses at Game::Unit +0x44/+0x48, or a building's two treasuries), gives it to the attacker (0x718280) and plays a 'theft' FX.  
  _Evidence:_ Taunt handler 0x4a8fe0 and test wrapper 0x66c780. Theft: 0x4d3045 and 0x4d3071 read amounts with 0x4b1120 and zero them through vtable +0xc; the 0x4d3128 test is 'total > 0'; then 0x718280 and 0x680820; the 'theft' tag is at 0x88c088.
* **observed**: Summon (kind 2) needs an archer and ctx.count != 3. It computes dir = normalize(dx, 0, dz) from target minus attacker, using the x and z axes even though the world is Z-up, and spawns at target.pos - 2*dir. AddPerk adds to the target (0x66dfc0(tag,0)), RemovePerk removes from the target (0x66d9f0), AddPerkSelf adds to the attacker.  
  _Evidence:_ Handlers 0x4a94e0, 0x4a9240, 0x4a9320 and 0x4a92b0. Summoned entities go into the action instance's pet list (+0x30 count, +0x34 softlinks with stride 8, at most 10); dead pets are pruned at the start of Execute.
* **observed**: For harm actions, Execute adds an AddPerk effect to each hit for each enchant tag on the attacker's weapon (up to 4), unless that tag is already present.  
  _Evidence:_ 0x4a2010 is called from Execute when alignment == 0. Weapon+0x184 holds the enchant count and +0x188 the tags.
* **observed**: Execute(attacker, target), 0x4a3820, in order: prune pets; fail if the target is null or the attacker has no M2Inventory; compute divisor and guns; targets = AoE gather if aoe_radius > 0, else [target]; BuildHits; if any hits, add weapon enchants (harm only), then spawn missiles (ranged) or apply immediately; spend mana if mana_cost > 1e-6 (even when there are no hits); cooldown_end = now_ms + trunc(cool_down*1000); return true.  
  _Evidence:_ AoE test at 0x4a39b6 (fldz; fcomp [static+0x10]); AoE gather 0x4a3440; missile spawn 0x4a3280; apply 0x4a9390; mana 0x4a4640/0x5694d0; the cooldown is stored at instance+0x2c.
* **observed**: AoE gather, 0x4a3440: requires an active EntityNationality on the attacker. The centre is the target if location == target(1), otherwise the attacker. Candidates are deduplicated, up to 150. Self is included if its 3D distance < radius. ally_unit uses relation 3 or 2, ally_building relation 3 then 2, enemy_unit and enemy_building relation 1. Inclusion test (0x4a4940): 2D distance < radius, strict.  
  _Evidence:_ Uses group flags static+0x35..+0x39, nationality comp 0x40fcf0 (+0x2c active), unit relation 0x4a4a60, building registry SE 0xacad98 with relation 0x65c6f0.
* **observed**: Action groups and Filter. Group bytes: +0x34 is never set (its predicate 0x4a1c50 always returns false); +0x35 self (owner == target, 0x4a1c60); +0x36 ally_unit (Game::Unit and relation 2 or 3, 0x4a1e70); +0x37 ally_building (Building comp 0x4131a0 and relation 2 or 3, 0x4a1ee0); +0x38 enemy_unit (Unit and relation 1, 0x4a1f50); +0x39 enemy_building (Building and relation 1, 0x4a1fb0). Filter (0x4a2290) passes if the class-tag list (+0x40..+0x44) is empty or the target has any listed class tag.  
  _Evidence:_ Group string parser 0x4a6334-0x4a6397; predicate table set at 0x4a2250; relation 0x5575d0(a,b,r) requires both nationalities active and compares diplomacy SE 0xacb4d8 entry [+4] with r; HasClass 0x571e00 via EntityClasses 0x43a780.
* **inferred**: Relation codes: 1 is hostile; 2 and 3 are friendly (one of them probably own side, the other allied).  
  _Evidence:_ enemy_* groups test 1 and ally_* groups test 2 or 3 (0x4a1f91, 0x4a1eb5/0x4a1ec5).
* **observed**: Missiles: one per gun, spawned at the attacker's launch bones sorted by distance and launched by 0x723ca0 with velocity static+0x18 (default 13). Trajectory (0x723420): d2 = |aim.xy - start.xy|^2, k = 0.01*pow(d2, 0.04), slope = (k*d2 + aim.z - start.z)/sqrt(d2), z(s) = start.z + slope*s - k*s^2, applied when mode (+0x1754) == 1. Hits, including damage and exp, are snapshotted at launch.  
  _Evidence:_ Spawn 0x4a3280 with bone list 0x4a3030. Missile component fields: +0x18 start, +0x24 aim, +0x30 slope, +0x34 k, +0x38 launched, +0x3c hits StackArray<30>, +0x1738 target, +0x1740 velocity, +0x1754 mode. Unless the target is a building, aim = 0x52b9d0(target). Launch reuses the active Attacker's target point when hits[0].archer is attacking this target.
* **observed**: Missile update on quant notify 9 (0x7234d0): step = dt*velocity. If step > remaining 2D distance, or z >= 200.0, it arrives: if launched it calls vtable slot 11 (0x7233e0, which applies the hits via 0x4a9390 and plays FX 0x4a5a50), then deletes the missile. Otherwise it moves along normalize2D(aim - pos) (fallback (1,0)), applies the ballistic z if mode == 1, and re-aims every tick.  
  _Evidence:_ 0x723541 compares step with dist (je 0x72374f means arrival). The ceiling is fld [0xa0b84c], initialized .data 200.0, compared with z (0x723560). The only writer of 0xa0b84c, 0x7233c0, has no code or data references. Epsilon [0xa0b850] = 1e-10.
* **observed**: UnitAction CanUse(owner, target, &score), 0x4a2780, in order: score = -1; static data present; cooldown (fails if now < end, otherwise clears end); mana_cost <= mana.value when cost > 1e-6 (0x4a2190); owner level >= minUnitLevel; summon caps (0x4a1cc0); heal type fails if the target has Health and value >= max (0x4a21f0); RPG block 0x66c0b0 (RPG+0x198 > 0 and cost > 1e-6); buff alignment fails if the target already has every effect tag (0x66c6e0); for a different team with !ranged, trim_distance set and a non-Building target, edge <= average h2hDe + radii is required; then groups, filter and score (0x4a2670).  
  _Evidence:_ Disassembly 0x4a2780-0x4a2943. trim_distance defaults to false (0x4a66ce, GetBool with default 0). mana_cost defaults to 0.
* **observed**: AI action choice: score = dps(used_skill) * skill_mod * effectCount, multiplied by 1.5 if aoe_radius > 1e-6. effectCount includes the implicit Damage effect. 0x52bbc0 picks, among actions of the requested alignment that can start, the one with the strictly highest score (initial best -0.5, so ties keep the first). A higher-skill_mod special attack is therefore used whenever it is off cooldown.  
  _Evidence:_ 0x4a2711-0x4a276d calls the dps slot (+0x1c) with 0x4a1b90 (used_skill), multiplies by skill_mod [static+0x28] and by fild of the count [+0x68], then by 1.5 @0x883334. 0x52bc3c compares alignment [static+0x1c] and calls 0x70bf00. 0x52bb80 starts the action and returns 4 on success, 0 on failure.
* **observed**: ActionManager phases: 0 idle, 1 started, 2 applying, 3 applied. StartAction (0x70d1f0) sets phase 1 and timer 0, then sends notify 0x36 (play animation tag static+0x60) to the owner, or runs EnterApply, Apply and Finish at once if there is no animation. Notify 0x37 with marker 'ATTACK': type 0 runs EnterApply (0x70c6c0, FX onStart), type 1 cancels, type 2 runs Finish (0x70bf90, which sends notify 0x30). Notify 0x38 'ATTACK': flag 0 runs Apply (0x70ca60, which runs Execute), otherwise cancels. Quant: in phase 1 with an animation, timer += dt, and at 10 s it forces EnterApply, Apply and Finish.  
  _Evidence:_ OnNotify 0x70cc70; the 'ATTACK' tag global is 0xa0f6ac (string 0x884268). Apply aborts (0x70be90) if the target is gone or in a building. FX on success: ranged sends event 3 (onSpawnMissile) plus Arrow; melee sends event 2 (onApply). StartAction fails if the manager is locked, the owner is knocked back (0x44a1c0) or CanStart fails, logging 'AM: Cannot start action'.
* **inferred**: There is no fixed attack interval. The time between hits is the attack animation's time to its 'ATTACK' marker plus the rest of the animation (until marker type 2), plus Attacker/AI re-evaluation. cool_down (seconds) only blocks reuse of that particular action. Weapon timeDiff only scales damage (by 1/timeDiff), not timing.  
  _Evidence:_ Derived from the ActionManager flow above and from Execute setting the cooldown. No timer between consecutive attacks was found in Attacker 0x52c170 or ActionManager.
* **observed**: Attacker update, 0x52c170: if the target is on the same team (word +0xa8) it starts the action immediately. Otherwise: tp = target point (0x52c020); rsum = moverRadius(owner) + moverRadius(target) (0x4f7c60, 0x4213d0); edge = |tp.xy - owner.xy| - rsum; maxRange = ranged ? owner.dstDe + rsum (0x4f8020) : avg(h2hDe) + rsum (0x4f7ea0). If maxRange < edge the state becomes 2 (approach); the radii are effectively counted twice. Facing: angle = acos(min(1, dot(fwd.xy, normalize2D(tp - owner)))); limit = ranged ? Angle[h2hDe] (+0x3c) : Angle[dstDe] (+0x44), i.e. swapped relative to the field names. If !(angle < limit) the state becomes 3 (turn); otherwise it starts the best action (4 or 0).  
  _Evidence:_ The average used is (owner + target)/2 when the target has RPG and is not class 'building', otherwise the owner's value alone. Other helpers: 0x4f7de0 avg h2hDa, 0x4f7f60 avg dstDa, 0x4f7d00 owner dstDa, 0x4f7d70 owner dstDe, each plus rsum. AI CollectLootTask 0x528ca0 also uses Angle h2hDe (+0x3c) as a facing tolerance.
* **inferred**: Meaning of Da and De: De (h2hDe, dstDe) is the maximum engage distance or facing tolerance at which an attack may start. Da (h2hDa, dstDa) is the approach or stop distance that movement aims for. Data always has Da < De (h2h 1-3 vs 2-4.5; dst 10-12 vs 15), which gives hysteresis. Angle Da was not seen being read.  
  _Evidence:_ De is read by Attacker 0x52c170 and the CanUse trim check; Da by the movement code around 0x52c5b0 (0x4f7de0, 0x4f7f60, 0x4f7d00). Data Angle values: h2hDa/h2hDe 10/15 deg (51 entries), 1/2 (39), 360 (6); dstDe 15 (85), 90 (5), 360 (6).
* **observed**: Level: CheckLevelUp (0x56a160) loops while not locked and exp >= points[level], where points[level] is at Level+0x30+4*level. Each step does level += 1. On reaching max: notify 0x35 and event 0x6ad125 {owner, level}, exp = 0, stop. Otherwise exp -= threshold, and once exp < points[level] it sends notify 0x35 and event 0x6ad125. AddExperience (0x56a460) only adds when not locked and level != max.  
  _Evidence:_ Fields: +0x18 max, +0x1c level, +0x24 exp, +0x28 StackArray<102> count, +0x1c4 locked. DDA keys: maxlevel, currentlevel, currentexperience, locked, 'Levels points'. Health handles notify 0x35 by calling SetMax.
* **observed**: Death bookkeeping: on notify 0x50 the Death component clears alive (Death+0x18 = 0, via 0x43a370). On notify 0x47 with pct > 0 and a non-null attacker, Death (0x43a420) sends notify 0x4a to the members of the owner's group (0x429440), probably a call for help. UnitDeath (0x553950) handles the 'FINAL_DEATH' animation event.  
  _Evidence:_ 0x43a56d-0x43a580 (notify 0x50); 0x43a455-0x43a4e0 (notify 0x47, using eNotify id 0x4a); the Death vtable at 0x88512c has OnNotify at slot 9.
* **observed**: Legacy Game::ShooterAbility (Fighting/Abilities/Shooter.cpp) is a second damage path that no shipped data uses. It calls 0x4d3410 with divisor ff/timeDiff, so raw = dps_range * timeDiff; its next shot is at now + 100 ms; its arrow variant spawns from bone 'p_missile' at velocity 13.  
  _Evidence:_ 0x44ef60 and 0x44f3b0; 0x4d3410 = ComputeHit followed by ApplyHit.
* **observed**: unit_actions.xml records are 0x13c bytes (loader 0x4a6590): +0 name, +4 ranged, +6 trim_distance, +8 mana_cost, +0xc cool_down, +0x10 aoe_radius, +0x14 range_mod (default 1, never read in the analysed code), +0x18 missile_velocity (13), +0x1c alignment (harm0/help1/buff2), +0x20 type (none0/attack1/heal2), +0x24 used_skill, +0x28 skill_mod (1), +0x2c minUnitLevel, +0x30 location (self0/target1), +0x34..+0x39 groups, +0x40 Filter class tags, +0x4c Units (unit classes that own the action), +0x5c system, +0x60 animation tag, +0x64 action_effects record, +0x68 effect count, +0x6c effects[8].  
  _Evidence:_ The loader reads ranged (0x4a66c0), trim_distance with default 0 (0x4a66ce), mana_cost (0x4a66e3), missile_velocity (0x4a673e), system (0x4a674f), groups (0x4a6334) and Filter (0x4a63b9). The data contains 188 Actions.
* **observed**: action_effects.xml: Action{name, animation, showgui, missile, Self/Weapon/Target/Arrow {event, effect, bone}}, where event is none=0, onStart=1, onApply=2, onSpawnMissile=3. animation is stored at static+0x60 and the record pointer at +0x64. The missile entity id is [static+0x64]+0xc.  
  _Evidence:_ Event enum 0x4a5db0-0x4a5e3c; the animation and missile keys are read in 0x4a6020 (0x4a6055, 0x4a6155) and stored at [edi+0x60] and [edi+0x64]. The data contains 187 Actions.
* **observed**: The 'healthRestore' field in unit_actions.xsd is never consumed: neither the exe nor the data contains it.  
  _Evidence:_ findstr finds no 'Restore' string in Majesty2.exe, and the unit_actions data dump has no healthRestore key.
* **inferred**: ApplyHit calls 0x679830, which forwards to 0x4e21f0 with kind 8 and the target position. It appears to be a trigger, script or GUI notification ('unit attacked') and does not affect combat math.  
  _Evidence:_ 0x679830 calls 0x4e21f0(target, {8}, attacker, byte [0x9c5fb4], singleton+0x28). 0x4e21f0 handles kinds 8 and 0xb and builds a message from tags 0xad0a0c/0xad0a10 and [ebp+0x54] (position) via 0x67a260/0x67a2c0/0x67a800.
* **observed**: Ranges of combat values in the shipped rpg_params data.  
  _Evidence:_ dps_hth 2-250; dps_range 6-250; dps_magic 6-250; defence_hth 0-200; defence_range 0-200; defence_magic 0-200; maxHealth 4-60000; stamina 6-15; movement 4-6; frequencyFactor never set.

### Open questions

* Meaning of A in the exp formula. 0x530c80 calls 0x4c8250, which calls animator[+8]->vfunc slot 6 (+0x18) with float [desc+4] for the attacker's current AnimationsFSM state. It is probably the current or attack animation length in seconds; confirming it needs scene.dll eAnimator analysis or a runtime trace.
* Do test_knockback and test_taunt ever pass in vanilla? RPG Test (0x66c620) looks the tag up in a perk DB (via 0x66ba70, 0x66bc40, 0x48bd10) with a default fallback, and returns false for a trivially neutral test. Neither tag exists in shipped text data, and gamedata/units/perks.xml is empty in every expansion. Yet 'Knockback' extenders and antiknockback FX exist. The definition source (possibly binary .def or another loader) is unknown.
* Knockback deferral: 0x70a9c0 stores a copy of the hit. When, and whether, its Damage and the other effects are applied on landing (0x70a460/0x70a6c0 reference 'damage') was not traced.
* 0x679830 / 0x4e21f0 (kind 8 or 0xb, tags 0xad0a0c and 0xad0a10, target position): exact consumer (quest triggers, GUI alerts, statistics) not identified.
* Relation codes from the diplomacy SE 0xacb4d8 (0x42a650): 1 is hostile; which of 2 and 3 means own side and which means allied is unresolved.
* Level points indexing: CheckLevelUp reads +0x30+4*level, while the StackArray<102> count is at +0x28. How the DDA list 'Levels points' maps to indices, and the per-class level tables, still need the Level DDA loader (0x56a9e0, 0x56aba0) or data.
* Summon (0x4a94e0) builds its direction from (dx, 0, dz) in a Z-up world. Is this an original bug, and what does a reimplementation need to match on screen?
* Attacker facing uses Angle h2hDe for ranged and Angle dstDe for melee, the opposite of the field names (0x52c170). It is observed in code; in-game confirmation is still needed. Angle h2hDa and dstDa readers were not found.
* Do all damageable buildings and towers carry Level and RPGModule? If either side lacks them, ComputeHit leaves damage at 0 and ApplyHit rejects the hit silently.
* Mana regeneration, ManaChange perk blocks, the remaining BlockTypes (e.g. Fearless, DamageBlock/HealBlock), and who increments RPG+0x198/+0x1a0 (the action block counter) were not analysed.
* The spell system (gamedata/magic/spells.xml, MagicMissile 0x65b190/0x65b7e0, 'mass_damage' near 0x480b00) is a separate damage path that does not go through UnitAction; it is not covered here.
* Listeners of events 0x6ad122, 0x6ad00a and 0x6ad00b (GUI health bars, morale, bounty or reward payout, statistics) were not enumerated.
* The summon cap check 0x4a1cc0 internals, and whether ally_building gathering in AoE (relation 3, then 2) can produce duplicates beyond the dedup check, were not verified.
* Unused or unclear fields: range_mod (+0x14), system (+0x5c), showgui, and the record byte at +5 (copied by 0x4a7bd0).
* Exact numeric parity: ComputeHit products are kept in x87 80-bit precision until stored to f32 (raw at 0x4d28a1, dmg at 0x4d28c1, exp at 0x4d2921). Whether bit-exact replay matters for lockstep multiplayer is undecided.

## Animation timing

_Scope: Animation timing and animation FSM. Engine side: scene.dll xBone::eAnimationSystem, eStateAnimator, eBlendAnimator and xEntity::xFsm::eFsm. Game side: Majesty2.exe Game::Animation::AnimationsFSM/WorkState, Game::SpeedProperty, Game::AI::FootMover/FootAnimFoot. Also covers the engine timestep that drives them._

**Verified.** Adversarial check: 20 confirmed, 15 corrected, 0 refuted, 1 unverifiable.

### Spec (corrected by verifier)

// Conventions: OBSERVED unless tagged [INFERRED] or [UNKNOWN].
// x87 runs at 53-bit precision during quants. Evaluate every float expression in f64 and round to f32
// exactly where the original stores (fstp dword). trunc = C cast (_ftol / _ftol2 / fistp with RC=chop).

=== 0. Clock ===
struct QuantControl { speed_cur: f32 = 1.0 /*+0x44, ramped*/, d: i32 = 1 /*+0x48*/, acc_ms: u32 = 0 /*+0x40*/,
  immediate: bool /*+0x3c*/, stack: Vec<SpeedEntry { target: f32, rate: f32, quants: f32, id }> }
globals: delta: f32 = 0.001, current_ms: u32 = 0
host_frame():                                   // Game::Application::Working 0x403660
  ms = trunc(real_elapsed_ms).clamp(1, 100); scheduler_check_up(); game_quant(ms)
game_quant(ms):                                 // Game::Application::Quant 0x403560
  ms = mp_update(ms, last_quant_secs)           // identity without a type-4 MP service
  if ms <= 0 { return }                         // whole tick skipped (MP stall)
  ms = ms.min(70); if paused { sound_paused_hook() }
  app_quant(ms); emit(0x6ad000, ms as f32 * 0.001)
  if !paused { last_quant_secs = measured real duration of this quant }
app_quant(ms):                                  // app.dll 0x10013a40
  delta_quants(ms); ui_update(); inside_quant_push()   // xRnd -> synced, FPU default state
  emit(0x3309); emit(0x2722, &ms)               // all scene/entity simulation; current_ms = start-of-tick value
  if !paused { next_quant() }
  inside_quant_pop(); update_camera()
delta_quants(ms): d = clamp(trunc(ms as f64 * speed_cur as f64) as i32, 1, 1000); self.d = d;
  delta = (d as f64 * 0.001f32 as f64) as f32
next_quant(): speed_update(); acc_ms += trunc(delta as f64 * 1000.0) as u32; current_ms = acc_ms; emit(0x3308)
  // advances d-1 ms for d in {33,66,132,147,257,264,294,505,514,528,551,565,588}
speed() = stack.top().target, or 1.0          // NOT used by delta_quants
begin_speed(id, target, quants): if global_lock { return }; upsert entry; if immediate { speed_cur = target }
  if entry is top { rate = (target - speed_cur) / quants; emit(0x32f4) }
speed_update(): if |speed_cur - top.target| > 1e-5 { speed_cur += rate (once per quant); clamp at target; emit(0x32f5);
  if reached { on_reached() /*0x100c9a00*/ } }
reset_speed() = begin_speed(1.0, 1.0)
scene_load(flags): if flags & 0x20 { delta = 0.05; delta_quants(10) }   // net delta 0.010 at speed 1
Every animation, blend, FSM and mover step uses `delta` (seconds) and `current_ms`.

=== 1. Clip resources (anim.inc and .def) ===
binary NAME { ... }:
  speed S (default 1.0); after parsing fps = S * 50.0. Shipped: 2611 of 2675 clips use 0.6 (30 fps).
    The others (all in .def files) are 0.5 x26, 1 x12, 0.3 x8, 0.4 x7, 0.7/0.9/0.2/0.8 x2, 0.85, 0.25, and one clip
    without speed (50 fps).
  duration { frames N }: S = (L+1)/N (N == 0 -> Error); duration { percent P }: S = P*0.01
  movement: bare flag; pinback [int]: bare key = 1, absent = 0; resume: flags |= 1; autostart: flags |= 2 (56 .def clips)
  smooth s: clamp(0,1); default = file-level {smooth} global (reset to 0 before and after each file); shipped: unused
  altitudecorrection f; rotate { tag vec3 deg } (rad = deg * 0.01745329)
  dynamicspeed { a b c }*: points [-1e38:0, a:c*50, b:0, ..., +1e38:0], values <= 0 -> fps, keys increasing or Error
    [UNKNOWN integration 0x1001eaf0 / 0x1001f235; unused by shipped data]
L = FRMS.count - 1 (Error if < 0)
.anm: FRMS; BMAP (<= 255 bones, per bone {mirror: u8, channel: i32}); FRM2 per key per bone flags:
  1 translation, 2 quat xyz with w = sqrt(|1 - x^2 - y^2 - z^2|), 4 mirror, 0x08/0x10 visibility (mode = (f>>3)&1),
  0x20 mesh name (sets has_mesh_switch). FRMN alternative format: BONE / MATR / VISI (int != 0) / MESH sub-chunks.
  VisEntry { bone: u8, mode: u8 (default 2 = mesh-only), mesh: Option<Name> }. Keys hold full carried-forward poses.
duration(mul) = (L+1) as f32 / (fps*mul); remaining(spd) = (if spd > 0 { L - frame } else { frame }) / (|spd|*fps)
blend NAME { pose CLIP begin|end }; uv NAME (10 shipped) [UNKNOWN semantics]
get_instance(): clips with autostart -> anims.op(tag, START|LOOP, 1.0, -1)

=== 2. StateAnimator ===
fields: frame f32, speed f32 (0 = stopped), looped, no_mesh, simulate, no_placement, cur: usize,
  last_processed: Option<usize>, notify_id: i32 = -1, smooth_on, smooth_frames, saved poses, placement state
operation(flags, v) -> bool:                    // 0x1001f920, test order as listed
  no_mesh = NO_MESH; no_placement = NO_PLACEMENT; simulate = SIMULATE      // every call
  if WIND { if clip.has_mesh_switch { v = if BEGIN { -1000.0 } else { 1000.0 }; flags = START|NO_SMOOTH }
            else { v = if BEGIN { 1.0 } else { -1.0 }; flags = START|STOP|NO_SMOOTH } }
  if SET_SPEED && speed != 0.0 { speed = v; if v == 0.0 { Error('Wrong animation speed!') } }
  if (START|RESUME) && v.abs() < 1e-5 { Warning('Zero animation speed is invalid!'); return false }
  if START {
    if movement || pinback != 0 { placement_setup(v >= 0.0) }
    smooth_on = false
    if !NO_SMOOTH && pinback == 0 { smooth_on = smooth > 0.0; smooth_frames = trunc(L as f64 * smooth as f64 + 1.0) }
    speed = v; looped = LOOP; last_processed = None
    if v >= 0.0 { frame = 0.0; cur = 0 } else { frame = L as f32; cur = n - 1 }
    quant()                                      // first step happens inside START
  }
  if RESUME { if !clip.resume { Warning('calling ANM_RESUME for unresumable animation') }
              speed = v; frame = frame.clamp(0, L); cur = seek(frame) }   // no quant, last_processed kept
  if SET_FRAME { frame = v.clamp(0, L); speed = 1.0; cur = seek(frame); if APPLY { apply() } }
  if STOP { speed = 0.0 }
  speed != 0.0
seek(f): if n <= 2 { lo = 0; hi = n-1 } else { binary search keys[lo].frame < f <= keys[hi].frame }; speed >= 0 ? lo : hi
quant() -> u8:                                   // 0x1001f190
  if speed == 0.0 { return 3 }
  saved = speed; apply()
  if frame < 0.0 || frame > L as f32 { operation(STOP, 1.0) }     // tests the pre-advance frame
  else if dynamicspeed.is_empty() { frame = (((fps*delta) as f64 * speed as f64) + frame as f64) as f32 }
  if speed == 0.0 { if looped { operation(START|NO_SMOOTH|LOOP|(no_mesh?NO_MESH:0), saved); return 2 }; return 0 }
  1
apply(): placement (if !no_placement && placement_on && clip.movement && root_bone >= 0); key walk as before
  (process_key(cur); forward while keys[next].frame <= frame && cur != last; backward while !(keys[prev].frame < frame) && cur != 0);
  process_key(cur); if simulate { return }
  t = if keys[cur].frame == keys[other].frame { 0 } else { (frame - keys[cur].frame)/(keys[other].frame - keys[cur].frame) }
  per bone: slerp rot, lerp pos; mirror -> negate row 2; if smooth_on and w < 1 { blend from saved pose,
  w = (spd >= 0 ? frame+1 : L-frame+1)/smooth_frames }
process_key(k): if simulate || last_processed == Some(k) { return }; last_processed = Some(k)
  for e in keys[k].vis { if e.mode != 2 { vis = if speed > 0 { e.mode == 1 } else if key.frame == 0 || key.frame == L { e.mode == 1 } else { e.mode == 0 } } ; apply mesh switch if any }

=== 3. BlendAnimator ===
fields: time, duration, src[], dst[]
operation(flags, v) -> bool:
  if WIND { time = 0.001; duration = 0.001; capture(); apply(); duration = 0.0 }      // snap to target
  if START|RESUME { duration = if TIME { v } else { 0.001 }; if duration <= 0 { Warning('Blend duration is invalid!'); return false } }
  if RESUME { if !resumable { Warning }; time = time.clamp(0, duration) }               // no capture, no quant
  if START { time = 0.0; capture(); quant() }
  if STOP { duration = 0.0 }
  duration > 0.0                                 // SET_SPEED has no handler
capture(): src = current bone matrices; dst = key[0] (begin) or key[last] (end) of CLIP;
  if max |src.t - dst.t| < 0.5 && max acos(min(|dot(qs,qd)|,1)) < 0.1 { duration = 0.001 }  // completes inside START
quant() -> u8: if !(duration > 0) { return 3 }; time += delta; w = (time/duration).clamp(0,1); pose = slerp/lerp(src,dst,w)
  if time >= duration { operation(STOP); return 0 }; 1
is_active = duration > 0; frame() = time (seconds)

=== 4. AnimationSystem ===
op(tag, flags, v, id) -> Option<&Animator>:     // 0x10023d60
  if bone_instance.instanced && !NO_INSTANCE && instancing_hook().is_some() { flags |= SIMULATE }
  a = find(tag)
  if a.is_none() { if STOP || clip(tag).is_none() { if START|RESUME { notify_end(tag, id) }; return None }; a = create(clip) }
  if START|RESUME { a.notify_id = id }
  if !a.operation(flags, v) { notify_end(tag, a.notify_id); a.notify_id = -1 }
  Some(a)
start(tag, flags, v, id) = op(tag, flags, v, id); stop(tag) = op(tag, STOP, 1.0, -1); wind(tag, f) = op(tag, WIND|f, 1.0, -1);
set_speed(tag, v) = op(tag, SET_SPEED, v, -1)
quant():                                         // 0x10023a90
  n = animators.len(); for i in 0..n { match animators[i].quant() { 0 | 2 => { notify_end(tag, id); mark } 3 => if !clip.resume { mark } _ => {} } }
  if marked { for a in animators.rev() { if !a.is_active() && !a.clip.resume { delete a } } }; update distributor registration
notify_end(tag, id): if id == -1 || no instance/owner { return }; synchronously deliver NS_AnimationEnd { name: tag, event: id } to the owner's extenders

=== 5. FSM WorkState (AnimationsFSM StateWork) ===
WorkState { name: Tag, sync_start: Tag, sync_finish: Tag, looped, random, pose, anims: Vec<Entry> (<= 5) }
Entry { name: Tag, speed: f32 = 1.0, count: f32 = 1.0, cum: f32 = 1.0, events: Vec<(i32, Tag)> (<= 15) }
  overflow -> fatal 'StackArray<%d>: overflow %d'; empty event tag -> Warning
finalize(): if anims.is_empty() { return }; total = sum(count as f64); if total <= 0 { Warning('Wrong probability'); return }
  inv = 1.0/total; run = 0.0; for e { run += e.count as f64 * inv; e.cum = run as f32 }
pick(): if !random { Some(&anims[0]) } else { s = rng.s.wrapping_mul(0x7ff8a3ed).wrapping_add(0x2aa01d31); rng.s = s; rng.calls += 1;
  r = (((s >> 8) % 100) as f64) * (0.01f32 as f64); anims.find(|e| r <= e.cum as f64) }
  // rng = current xRnd randomizer (synced inside quants)
Slot (AnimationsFSM+0x70) { cur: Option<&Entry>, mask: u32, interrupted: bool, ws: Option<&WorkState> }
POSE_FINISHED = eNamedId 'POSE_FINISHED'; THREAD = tag 'tread_pose'
enter(ent, slot): slot.ws = Some(self); if !sync_start.is_empty() { send(ent, N37 { sync_start, 0 }) }; start_anim(ent, slot)
exit(ent, slot): stop_anim(ent, slot); slot.ws = None; if !sync_finish.is_empty() { send(ent, N37 { sync_finish, 1 }) }
start_anim(ent, slot):
  if anims.is_empty() { return }                // no thread -> FSM passes through
  e = pick(); slot.cur = e; let Some(e) = e else { return }
  if let Some(p) = ent.speed_property() /*non-default*/ { p.last = e.speed }
  a = ent.anims.start(e.name, START | if pose { TIME } else { 0 }, e.speed, POSE_FINISHED)  // may re-enter on_anim_end
  if a.map_or(false, |a| a.is_active()) { if let Some(f) = ent.fsm() { f.thread_start(THREAD); slot.mask = (1 << e.events.len()) - 1 } }
  else { slot.cur = None }
stop_anim(ent, slot): if let Some(e) = slot.cur { slot.interrupted = true; ent.anims.stop(e.name) /* -> on_anim_end */;
  fire(ent, e, -1, slot); slot.cur = None; slot.interrupted = false }
on_anim_end(ent, n, slot):  // only when slot.ws is Some (that ws is `self`)
  if n.event != POSE_FINISHED { return }        // clip tag not compared
  let Some(f) = ent.fsm() else { return }
  if let Some(e) = slot.cur { f.thread_stop(THREAD); fire(ent, e, -1, slot); slot.cur = None }
  if looped && !slot.interrupted { start_anim(ent, slot) }   // same call stack; frame restarts at 0; overshoot dropped
tick(ent, slot):            // on NC_Quant after eFsm::quant, before the deferred request
  let Some(e) = slot.cur else { return }
  if slot.mask != 0 { if let Some(a) = ent.anims.animator(e.name) { fire(ent, e, round_half_away(a.frame() as f64) as i32, slot) } }
  if let Some(p) = ent.speed_property() {
    let mut new = e.speed as f64
    if p.moving && (p.factor as f64 - 1.0).abs() > 1e-5f32 as f64 { new = (p.factor as f64 * MOVE_FACTOR as f64) * e.speed as f64 }
    if (p.last as f64 - new).abs() > 1e-5f32 as f64 { ent.anims.set_speed(e.name, new as f32); p.last = new as f32 } }
MOVE_FACTOR: f32 = 0.75   // xSet float 'm2Animation_MoveFactor', overridable via xSet; no shipped override
round_half_away(x) = if x < 0 { ceil(x - 0.5) } else { floor(x + 0.5) }   // then truncating cast
fire(ent, e, cf, slot): for i in 0..e.events.len() { if slot.mask == 0 { break }; if slot.mask & (1 << i) == 0 { continue }
  let (f, tag) = e.events[i]
  if f == -1 && cf == -1 { send(ent, N37 { tag, 2 }) }
  else if f < 0 || (cf != -1 && f > cf) { continue }
  else { send(ent, N38 { tag, slot.interrupted }) }
  slot.mask &= !(1 << i) & 0xffff }
Pose states: a.frame() is blend time in seconds; a blend that completes inside START makes start_anim run
on_anim_end nested (flush, maybe restart) and then clear the slot -> the FSM passes through in the same quant [INFERRED from code].

=== 6. eFsm core ===
State (0x58): index +0, flags +8 (bit0 enabled), succ Vec<idx> +0x10 (built from 'from X': X.succ.push(this)),
  default_next +0x1c (-1 none), tags +0x24..+0x28, filter Vec<Tag> +0x44, dist +0x50, pred +0x54
  loader keywords: request{duration exit priority interrupt switch} state condition tag transit from fromtagged split subset{enable disable}
  [UNKNOWN: keyword filling filter (+0x44) and default_next]
Fsm: cur +0x3c, phase +0x40, path +0x44 (back = NEXT state), transitioning +0x54, chain_phase +0x68,
  threads (res+0x64), pending_threads (res+0x74), requests (res+0x14, 0x34 bytes)
switch_subset(tag) -> bool: s = subset(tag)?; for st { en = true; for r in s.rules { if r.tags.iter().all(|t| st.tags.contains(t)) { en = r.enable } }; st.enabled = en }; true
thread_start(t): if !threads.contains(t) { threads.push(t) }; thread_stop(t): threads.remove(t); pending_threads.remove(t)
on_state_change(st, enter): threads.clear(); [split bookkeeping, UNKNOWN]; hook(-1, st.tag, enter);
  if enter && !pending_threads.is_empty() { threads = take(pending_threads) }
phase_quant(): match phase { 0 => { on_state_change(cur, true); phase = 1; if threads.is_empty() { phase = 2 } }
  1 => if threads.is_empty() { phase = 2 }, 3 => { on_state_change(cur, false); phase = 4; if threads.is_empty() { phase = 5 } }
  4 => if threads.is_empty() { phase = 5 }, _ => Error('wrong phase') }
quant():
  for r in requests.active { match r.kind { 1 => { if r.counter == 0 { drop(r) }; r.counter = 0 } 2 => { r.counter += 1; if r.counter > r.limit { drop(r) } } _ => {} } }
  while transitioning { phase_quant(); flag_1c = true
    match phase { 2 => if !path.is_empty() || cur.default_next >= 0 { activate_by_state(); phase = 3 } else { transitioning = false; activate() }
      5 => { next = path.pop().unwrap_or(cur.default_next) /* Error 'next state not found' if < 0 */; transitioning = true; phase = 0; cur = next }
      _ => return } }
start_path(p): phase = 3; phase_quant(); path = p; cur = path.pop(); phase = 0; transitioning = true   // exit threads not awaited
activate(): activate_by_state(); if transitioning { return }
  cands = active && !flag28 && phase == chain_phase; sort by priority desc (std::sort, unstable)
  first r with can_start(r) [UNKNOWN details] -> chain_phase = r.phase; start_path inline
AnimationsFSM::on_notify(n): eFsm::on_notify(n) /* 7 -> vtbl+0x38, 9 -> quant() */; match n.id {
  9 => { if let Some(ws) = slot.ws { ws.tick() }; if DEFER && stored != ZERO { t = take(stored); handle_request(t) } }
  0x36 => if DEFER { if n.tag != stored { stored = n.tag } } else { handle_request(n.tag) }   // DEFER = byte 0x9b89ca = 1
  0x39 => if n.tag != subset() { old = subset(); switch_subset(n.tag); send(owner, N3A { old, n.tag }) }
  0x7ffffff0 => subscribe NC_Quant, first 0x39, first 0x36; 0x7ffffff1 => set dont_store_skeleton_state, register NS_AnimationEnd }
handle_request(tag): (ok, path) = bfs(cur, tag); if !ok { return }
  if path.is_empty() && cur.enabled { path = vec![cur] }      // re-enters the current state
  if !path.is_empty() { start_path(path); quant() }
bfs(start, tag): all dist = pred = -1; dist[start] = 0; q = [start]
  while let Some(s) = q.pop_front() { if s.enabled && s.tags.contains(tag) { return (true, [s, pred(s), ...] without start) }
    nd = dist[s] + 1; for t in s.succ.iter().rev() { if !t.enabled || (!t.filter.is_empty() && !t.filter.contains(tag)) { continue }
      if dist[t] < 0 || dist[t] > nd { dist[t] = nd; pred[t] = s; q.push_back(t) } } }
  (false, [])
hook(_, state_tag, enter) (vtbl 15): ws = table.find(state_tag)?; if enter { ws.enter() } else if slot.ws == Some(ws) { ws.exit() }
current_has(tag) = cur.enabled && cur.tags.contains(tag); next_has(tag) = path.last().map_or(false, |s| s.enabled && s.tags.contains(tag))

=== 7. Locomotion coupling ===
SpeedProperty { moving: false, factor: 1.0, last: 0.0 }   // absent -> read-only default
  mul(m) / div(m): f = factor as f64 */ m as f64; factor = f as f32; if (f - 1.0).abs() <= 0.01f32 as f64 { factor = 1.0 }; foot_mover.on_speed_changed()
  modifier { applied, factor }: apply() = if !applied { applied = true; div(factor) }; remove() = if applied { applied = false; mul(factor) }
FootMover { speed: [f32; 3] +0x58, angle_speed +0x64, r_quarter +0x68, radius +0x6c, step_length +0x70, cur_speed +0x74, gait +0x78, foot +0x7c, moving +0x90 }
  recompute(): inv = 1.0/(2.0*sin(angle_speed as f64 * (PI/360) as f32 as f64)); r_quarter = (0.25*step*inv) as f32; radius = (step*inv) as f32
    // after angleSpeed and stepLength keys; NC_Dda also recomputes and calls set_gait(gait); trajectory only
  set_gait(g): gait = g; on_speed_changed(); on_speed_changed(): cur_speed = (speed[gait] as f64 * factor as f64) as f32
  on_nc_quant(): foot.idle_check(); moving = false
    for r in requests { step(r); moving |= r.status == 1 || r.status == 2 }; prop.moving = moving
  step for status 1..=3: max_turn = angle_speed * delta * (PI/180); if !foot.can_move { foot.on_move_gated(); return }
  when a move request ends: foot.on_move_end()
FootAnimFoot { can_move: bool +4, idle_at_ms: u32 +0xc (0 = none), last_sync: Tag +0x10 }
  on_sync37(tag): if tag == MOVE_PAUSE || tag == MOVE_RESUME { last_sync = tag; idle_at_ms = 0 }
  can_move_now() = last_sync == MOVE_RESUME && fsm.current_has('move')
  on_move_gated(): idle_at_ms = 0; if !(can_move_now() && fsm.next_has('move')) { send(ent, N36 { 'move' }) }
  on_move_end(): if last_sync == MOVE_RESUME && !fsm.next_has('idle') { idle_at_ms = current_ms + 300 }
  idle_check(): if idle_at_ms != 0 && current_ms >= idle_at_ms { idle_at_ms = 0
      if !(fsm.current_has('idle') && fsm.next_has('idle')) { send(ent, N36 { 'idle' }) } }
    can_move = can_move_now()
Walk fps = 50 * S_anim * e.speed, times factor*0.75 only when moving and |factor-1| > 1e-5. stepLength never scales animation.
[INFERRED from code, not run] While gated, 'move' is re-sent every mover tick and handle_request has no 'already heading there'
check, so a pose_to_* state entered on the way to a 'move' state is exited at the next FSM quant that processes a re-sent request.
[UNKNOWN] Order of the scene-level animation quant distributor versus entity NC_Quant (id 9; NC_QuantBefore id 8 exists).

### Verifier corrections

* (corrected) F1 Global timestep: ms=trunc(ToMs(now-last)) clamp [1,100]; MP pass-through in SP; clamp <=70; DeltaQuants d=clamp(trunc(ms*gameSpeed),1,1000), delta=d*0.001; NextQuant current+=trunc(delta*1000) unless paused; speed default 1.0, Speed()=top of stack or 1.0: Working 0x403660: ms=_ftol2(ToMs(diff)) (truncation, 0x7f3840), clamped [1,100] at 0x4037ae-0x4037c6; 'last' (0xa0e820/24) is stored from a first Current() sample while the diff uses a second Current() call. Quant 0x403560: ms=Multiplayer::Update(ms,[this+0x8c]); if the result <=0 the WHOLE quant is skipped (0x403587); then min(ms,70); 0x4030c0 calls the sound extender vtbl+0x24 when paused; eApplication::Quant(ms); event 0x6ad000 with ms*0.001; if !paused [this+0x8c]=ToSecond(real quant duration). Multiplayer.dll 0x1000c730 returns ms unchanged only if [0x10093208]==0 or no service with type byte 4, else returns 0x1000d650(...). app.dll 0x10013a40 order: DeltaQuants(ms) -> xUi::Update -> InsideQuantPush(1) -> events 0x3309 then 0x2722(&ms) (simulation) -> NextQuant only if !Paused, AFTER the events -> InsideQuantPop -> UpdateCamera. DeltaQuants 0x100c9a40 multiplies by the CURRENT RAMPED speed [this+0x44], not Speed() (Speed() 0x100c9af0 returns the top entry's target). NextQuant 0x100c9de0 calls SpeedUpdate first, then [+0x40]+=fistp_chop(delta*1000.0f), current=[+0x40], event 0x3308. x87 runs at 53-bit precision (CRT 0x7f3d64 _controlfp_s(0x10000,0x30000); render.dll restores FPU state around device creation; scene InsideQuantChanged 0x100c9d80 -> xFpu::SetDefaultState), so d in {33,66,132,147,257,264,294,505,514,528,551,565,588} advances current by d-1. SpeedUpdate 0x100c9bd0 adds rate once PER QUANT (rate=(target-speed)/b from SpeedCalculate 0x100c9b80) => BeginSpeed's 3rd arg is a quant count; eps 1e-5 @0x101236f8; BeginSpeed ignored when [0x101b1822] set; [+0x3c] makes it immediate. Initial eQuantImpl::delta=0.001 (gembase 0x1001d6d0), current=0. Evidence mislabel: gembase 0x10011574 is the 0.001f constant; xUnits::ToSecond is 0x1000bfb0.
* (corrected) F2 fps = 50*S; ctor speed 1.0; all shipped binary clips use {speed 0.6} -> 30 fps: Tail 0x100204f7 fmul [0x1011bd60]=50.0 and ctor 0x1001f4a0 speed=1.0 confirmed. 'All shipped use 0.6' refuted: of 2675 binary clips (anim.inc and .def), 2611 use 0.6; others 0.5x26, 1x12, 0.3x8, 0.4x7, 0.7/0.9/0.2/0.8 x2 each, 0.85x1, 0.25x1, and one clip with no speed (50 fps, 'flattern' autostart in an entity/service .def). All non-0.6 clips are inside .def files; all 130 anim.inc files use 0.6.
* (corrected) F3 Alternate loader keys (duration frames/percent, dynamicspeed *50, rotate, altitudecorrection, smooth clamp, resume bit0, autostart bit1, pinback int default 1, movement byte); none used by shipped anim.inc: Loader 0x1001fe30 confirmed: name +4; movement = bare flag, byte +0xc=1; pinback +0x10 = following int (lex type 9) if present else 1 (bare key = 1; the ctor default when absent is 0, see F11); resume +8|=1; speed +0x14; altitudecorrection +0x1c; rotate tag +0x24, Vec3 +0x28 (0x10016b80), angle*0.01745329 +0x34; smooth +0x18 clamped [0,1]; duration{frames N} = (data[0xc]+1)/N with Error 'Invalid duration parameter (must be non-zero)'; duration{percent P}=P*0.01; autostart +8|=2; dynamicspeed vector +0x38: sentinel {-1e38,0} first, each {a b c} pushes/overwrites {a,c*50} and pushes {b,0}, {+1e38,0} appended, values <=0 replaced by fps, Error 'Bad dynamic speed sequence' if keys not increasing. Tail: rotate angle!=0 && tag non-empty && data+0x61==0 -> 0x10021990 and data+0x61=1. 'Not used' holds only for anim.inc: 56 .def clips use autostart; kinds: binary 2675, blend 2399 (pose only), uv 10.
* (corrected) F8 ProcessKey 0x10020c70 run-once/SIMULATE/visibility rule; entries come from FRM2 flags&0x18 with mode=(flags>>3)&1; mode 2 unchanged; loader only emits 0/1: Rule confirmed. Mode 2 is the DEFAULT set by the entry creator 0x10022e00 and marks mesh-only entries (FRM2 flag 0x20 = mesh name, which also sets data+0x60). FRM2 handler 0x10022150: &1 translation, &2 quaternion xyz with w=sqrt(|1-xyz^2|), &4 mirror (0x10021bb0 with mirror=(flags>>2)&1), &0x18 visibility. Missed format 'FRMN' (0x10021d40) with BONE/MATR/VISI(int!=0)/MESH sub-chunks; dispatcher 0x100223c0 also handles BMAP (<=255 bones). Key {frame,poseIdx,firstEntry,entryCount} (16 bytes); entries at data+0x50, 12 bytes {u8 bone,u8 mode,ptr mesh@+4,u8@+8}.
* (corrected) F10 SET_SPEED/STOP/SET_FRAME/WIND semantics, both WIND variants add NO_SMOOTH, return speed!=0: SET_SPEED: applies only if speed!=0; v==0 sets speed 0 THEN Error 'Wrong animation speed!'. STOP speed=0. SET_FRAME: clamp [0,L], speed=1.0, Seek, Apply if ANM_APPLY. WIND: with mesh switches v = BEGIN?-1000:+1000 and the flags are REPLACED by START|NO_SMOOTH (LOOP etc. dropped); otherwise v = BEGIN?+1:-1 with flags START|STOP|NO_SMOOTH. Missed RESUME: Warning 'calling ANM_RESUME for unresumable animation' if clip bit0 clear (continues), frame=clamp(frame,0,L), speed=v, Seek; no immediate quant, lastProcessed not reset.
* (corrected) F11 Smoothing needs anim +0x10==0 ... ; field +0x10 is pinback default 1 (open question) so smoothing never engages: smoothFrames=_ftol(L*smooth+1), +0xa4=(smooth>0) in 0x1001f6a0 confirmed. +0x10 is pinback but the ctor 0x1001f4a0 sets it to 0, so the gate does not block smoothing. smooth (+0x18) is initialised from the global [0x101afaa4]; Load 0x10024380 resets it to 0, a file-level {smooth} sets it (clamped) and it is reset to 0 at the end. Smoothing is off in shipped data only because no file uses smooth.
* (corrected) F13 eAnimationSystem::Operation creates animators on demand, stores notifyId on START/RESUME, NotifyEnd on failure; wrappers Start/Stop/SetSpeed/Wind: Missed instancing: if the bone instance flag ([inst+0x11c]>>8)&1 is set and NO_INSTANCE is not, 0x1001d380 is called and a non-null result adds ANM_SIMULATE (no pose output). Missing clip, or STOP with no animator: if START|RESUME a synchronous NotifyEnd is sent and null returned. NotifyEnd 0x100237b0 no-op for id -1 or missing instance/owner; NS_AnimationEnd fields name(+0x14), event(+0x1c), dispatched synchronously 0x10067ac0 -> 0x10059940 -> extender vtbl+0x20. Wrappers: Start 0x10023f40 forwards the CALLER's flags (not a fixed START); Wind 0x10023f60 = WIND,1.0,id -1; Stop 0x10023fa0 = STOP,1.0,id -1; SetSpeed 0x10023fe0.
* (corrected) F19 Runtime slot at AnimationsFSM+0x70; Enter sends SyncNotifyStart then sets WorkState then StartAnim; Exit stops anim, sends SyncNotifyFinish then clears WorkState: Layout {cur,mask,interrupted u8,WorkState*} confirmed ([this+0x7c]=slot+0xc). Order corrections: 0x4c8340 stores slot.ws=this FIRST (0x4c835f), then sends 0x37(syncStart,0) if not the empty tag; 0x4c83e0 clears slot.ws FIRST (0x4c83ff), then sends 0x37(syncFinish,1). Hook 0x530ea0 (vtbl slot 15, args (-1, stateTag, enter)) finds the WorkState by name tag in the table at [this+0x6c]; exit runs only if [this+0x7c] equals it. No-AnimName pass-through confirmed.
* (corrected) F22 Walk scaling: new = speed or speed*factor*MoveFactor when moving && |factor-1|>1e-5; SetSpeed if |last-new|>1e-5; MoveFactor xSet default 0.75 (name at 0x9afc68); 39 fps for guard walk: Behaviour confirmed at 0x4c8ad5-0x4c8b7d; precision: (factor*0.75) first, then *speed, in 53-bit; the |last-new| test uses the unrounded value, SetSpeed and last get f32(new). Evidence mislabel: 0x9afc68 is typeid(float) (vtable 0x8d2474, '.M'), the name 'm2Animation_MoveFactor' is at 0x88e8f0; xSet::eAbstract object 0xabf248, value at +0x2c (0xabf274), only written by static init 0x85e3f5. Data: mks_guard anim.inc walk {speed 0.6}, fsm walk {speed 1.3} -> 39 fps.
* (corrected) F26 Locomotion requests: 0x4203d0 sends 'move' unless target already move; 0x420320 arms now+300 when walk stops; 0x420540 sends 'idle' unless current and target idle: 0x531060 tests path.back(), the NEXT state on the path, not the final target. 0x4203d0: idle timer=0; send 0x36 'move' unless (can_move_now && next state has enabled 'move'); observed caller is the gated branch 0x4bbd04. 0x420320 (called at 0x4bd182 when a move request ends): only if lastSync==MOVE_RESUME and the next state is NOT an enabled 'idle' state: timer=current - fistp_chop(0.3f*-1000f) = current+300. 0x420540 (start of every FootMover quant): if timer!=0 && current>=timer: timer=0; send 'idle' unless (current has enabled 'idle' && next state has enabled 'idle'); then can_move recomputed.
* (corrected) F29 SwitchSubset 0x100846e0 sets bit0 = xTags::Has(state subset tags, subset): 0x100846e0 is the protected SwitchSubset(const eSubset&); public SwitchSubset(const eTag&) is 0x10084b60 (lookup 0x10084a40, true if found). For each state: en=1; for each rule {u8 enable, tags} (0x14-byte entries at subset+8): if xTags::Has(state.tags, rule.tags) then en=rule.enable (last match wins); bit0=en. gembase 0x1000f230 Has(a,b) = every tag of b is in a (empty b matches). Untagged states stay enabled. No transition is started.
* (corrected) F30 eFsm phase machine 0..5, Quant loops while +0x54: Quant 0x10085c30 after request expiry: while transitioning { PhaseQuant; [+0x1c]=1; phase 2: HasNextState (0x100840d0 = path non-empty || state.defaultNext(+0x1c)>=0) ? ActivateByState(0x10084610)+phase 3 : transitioning=0 + Activate(); phase 5: next=path.pop_back() or defaultNext (Error 'next state not found' line 0x27a), transitioning=1, phase 0; other phases return }. PhaseQuant: 0 enter->1->(no threads)2; 1 wait; 3 exit->4->(no threads)5; 4 wait; 2 or >4 Error 'wrong phase'. OnStateChange 0x100851b0 CLEARS the thread list before calling hook vtbl+0x3c(-1,tag,enter), and on enter replaces threads with res+0x74 if non-empty. StartPath 0x100853a0 does not wait for exit threads. ThreadStart adds only if absent; ThreadStop removes from +0x64 and +0x74 (no-op if absent).
* (corrected) F33 Fixed-step path delta=0.05 + DeltaQuants(10) under flag 0x20, purpose unknown: 0x4129ef is in Game::DefaultSceneLoad vtbl[1] (0x412990) and 0x412aaf in Game::SyncRestoreSceneLoad vtbl[1] (0x412a50, loads map.sav/mission.sav/state.sav): scene loading with xScene::eManager flag 0x20, before eManager::Process. The 0.05 store is dead: DeltaQuants(10) immediately rewrites delta = clamp(trunc(10*speed),1,1000)*0.001 (0.010 at speed 1). current is not advanced.
* (corrected) rust_spec s4: Wrappers start = START flags: Start forwards the caller's flags; the FSM passes START|(pose?TIME:0).
* (corrected) rust_spec s6: start_path: phase=3, phase_quant, set path, then quant(): StartPath itself pops path.back() into current and sets phase 0 / transitioning 1; the following eFsm::Quant is called by AnimationsFSM HandleRequest (0x5316af), not by StartPath.
* (unverifiable) open question: tick order of scene eAnimationSystem distributor vs entity NC_Quant: Not resolved. Observed only: NC_Quant id 9, NC_QuantBefore id 8 (0x100013d0); AnimationsFSM and FootMover both handle NC_Quant (order among extenders follows subscription order, inferred).

### Added by verifier

* MP stall: Game::Application::Quant 0x403560 skips the entire tick (no DeltaQuants, no NextQuant) when Multiplayer::Update returns <= 0 (0x403587); Multiplayer.dll 0x1000c730 is identity only without a type-4 service.
* Tick order inside app.dll 0x10013a40: DeltaQuants -> xUi::Update -> InsideQuantPush(1) -> events 0x3309, 0x2722(&ms) (simulation) -> NextQuant (only if !Paused) -> InsideQuantPop -> UpdateCamera. eQuantImpl::current during simulation is the start-of-tick value; it advances afterwards.
* DeltaQuants uses the ramped speed [this+0x44], not Speed(). SpeedUpdate (called first in NextQuant) adds rate once per quant, so BeginSpeed(id,target,b) ramps over b quants and affects the NEXT tick's delta.
* 53-bit x87 precision (CRT 0x7f3d64; render.dll FPU save/restore around device creation; xFpu::SetDefaultState in synced quants) makes NextQuant advance current by d-1 for d in {33,66,132,147,257,264,294,505,514,528,551,565,588}. A bit-exact port must compute in f64 and round at the original f32 stores.
* Shipped clip speeds are not all 0.6: 64 .def clips differ (0.5,1,0.3,0.4,0.7,0.9,0.2,0.8,0.85,0.25, one with no speed = 50 fps); 56 .def clips use autostart (START|LOOP at 1.0 from GetInstance); 10 'uv' animations exist (untraced).
* Pinback ctor default is 0 (0x1001f4a0), not 1; smooth defaults to a file-level {smooth} global [0x101afaa4] reset by Load 0x10024380. Smoothing is off only because no shipped file sets smooth.
* Instanced skeletons: eAnimationSystem::Operation adds ANM_SIMULATE when bone instance flag ([inst+0x11c]>>8)&1 is set, NO_INSTANCE is not, and 0x1001d380 returns non-null. Animators then advance time but output no pose, visibility or placement.
* .anm: visibility entries default to mode 2 (entry creator 0x10022e00) for mesh-only keys (FRM2 flag 0x20); a second key format 'FRMN' (0x10021d40, BONE/MATR/VISI/MESH) and BMAP (<=255 bones) are handled by dispatcher 0x100223c0.
* eStateAnimator WIND with mesh switches replaces the flags with START|NO_SMOOTH and plays at +/-1000; RESUME clamps the frame, reseeks, does no immediate quant and keeps lastProcessed. Blend WIND snaps to the target pose and RESUME only clamps time.
* A pose blend whose captured source already matches the target (translation < 0.5, angle < 0.1 rad) completes inside START. NotifyEnd(POSE_FINISHED) then reaches WorkState::OnAnimEnd nested inside StartAnim, before the IsActive check, so no thread starts and the FSM passes through that pose state in the same quant.
* NS_AnimationEnd handling (0x4c8b90) matches only the event id POSE_FINISHED (+0x1c), never the clip tag. It needs both the current WorkState ([this+0x7c]) and an eFsm extender; a looped, non-interrupted state restarts even when slot.cur was already null.
* WorkState Enter stores the current-WorkState pointer before sending SyncNotifyStart; Exit clears it before sending SyncNotifyFinish (0x4c8340 / 0x4c83e0).
* Frame events of {pose} states are compared against round(blend time in seconds), because the blend animator's frame getter 0x1001d2c0 returns time.
* Random AnimName picks use the current xRnd::randomizer (synced inside quants, switched in scene 0x100c9d80) and increment its call counter (+4), which matters for MP determinism. A sum(count) <= 0 gives the warning 'Wrong probability' and leaves every cum at 1.0.
* eFsm::OnStateChange 0x100851b0 clears the whole thread list before calling the state hook, on both enter and exit; on enter it adopts res+0x74 pending threads. StartPath does not wait for exit threads; ThreadStart is set-like and ThreadStop is a no-op for absent tags.
* Subset rules: a state is enabled unless the LAST subset rule whose tag list is fully contained in the state's tags says disable (xTags::Has = subset test); untagged states are always enabled. Successor lists are built by inverting 'from' lines in the eFsm loader (0x1008740c).
* AnimationsFSM HandleRequest re-enters the current state when it already carries the requested tag and is enabled (path [current]). There is no dedupe against the pending path.
* FootAnimFoot conditions use path.back() = the NEXT state on the path (0x531060), not the final target. The idle timer is also cancelled by any MOVE_PAUSE/MOVE_RESUME sync and by on_move_gated. can_move is recomputed only at the start of each FootMover NC_Quant.
* Gated locomotion (0x4bbd04) calls FootAnimFoot slot 0 on every tick, re-sending the 'move' request while can_move==0. Combined with deferred HandleRequest, this should cut pose_to_walk blends short after about one FSM quant [INFERRED; not runtime-verified].
* Speed modifiers: activation (flag 0->1, 0x4eaf30) divides the factor and deactivation multiplies. The 0.01 snap uses the unrounded product. A console command 'm2SpeedProperty_Apply' (handler 0x4eb220, registered 0x85fab0) exists [UNKNOWN behaviour].
* m2Animation_MoveFactor is an xSet float (object 0xabf248, value +0x2c, type_info 0x9afc68 = float) and can be changed at runtime through the xSet/console system. The deferral byte 0x9b89ca has no code writers.
* The 'fixed-step path' is scene loading (Game::DefaultSceneLoad / Game::SyncRestoreSceneLoad vtbl[1], flag 0x20). Its delta=0.05 store is overwritten at once by DeltaQuants(10).
* eFsm Activate first calls ActivateByState and filters requests by chain phase (this+0x68); std::sort by descending priority is unstable for ties. Phase 2 with a next state also calls ActivateByState before exiting.

### Findings

* **observed**: Global timestep. Game::Application::Working computes ms = trunc(ToMs(now-last)) and clamps it to [1,100]. Multiplayer::Update passes it through unchanged in single player. It is then clamped to <=70 ms and passed to app.dll eApplication::Quant. eQuantControl::DeltaQuants computes d = clamp(trunc(ms*gameSpeed),1,1000) and sets eQuantImpl::delta = d*0.001 seconds. NextQuant does current_ms += trunc(delta*1000) unless paused. Game speed defaults to 1.0; Speed() returns the top of the speed stack, or 1.0 if the stack is empty.  
  _Evidence:_ Majesty2.exe 0x403660 (clamp [1,100], clamp 0x46). Multiplayer.dll 0x1000c730. app.dll 0x10013a40. scene.dll DeltaQuants 0x100c9a40 (const 0.001 @0x101abb30). NextQuant 0x100c9de0. eQuantControl ctor 0x100ca010 (speed=1.0). Speed() 0x100c9af0. BeginSpeed 0x100ca110 / SpeedUpdate 0x100c9bd0 ramp game speed with eps 1e-5. gembase xUnits::ToSecond = ms*0.001 (0x10011574).
* **observed**: Base playback rate is 50 frames per second times the anim.inc {speed S}. After parameter parsing, eStateAnimation.fps(+0x14) = speed*50.0, and the ctor default for speed is 1.0. The shipped binary clips all use {speed 0.6}, which gives 30 fps.  
  _Evidence:_ scene.dll eStateAnimation loader 0x1001fe30, tail 0x100204f7: fld [ebx+0x14]; fmul [0x1011bd60]=50.0; fstp [ebx+0x14]. Ctor 0x1001f4a0 sets speed=1.0. Data: entity_units_citizens_mks_guard_anim.inc has {binary "walk"{speed 0.6}} and so on.
* **observed**: Alternate duration keys in the eStateAnimation loader. duration{frames N} sets speed=(lastFrame+1)/N, so the clip lasts N/50 s. duration{percent P} sets speed=P*0.01. dynamicspeed triples are read with the third value *50. Other keys: rotate (deg*0.01745329), altitudecorrection, smooth (clamped to [0,1]), resume (flag bit0), autostart (bit1), pinback (int, default 1) and movement (byte). None of these appear in the shipped anim.inc, which uses only binary/blend/pose/speed.  
  _Evidence:_ Loader 0x1001fe30..0x100204f7. Dynamicspeed *50 at 0x10020464. Keyword survey of 391 dumped include files.
* **observed**: lastFrame = FRMS frame count - 1. The eStateAnimation virtual slot 6 Duration(mul) returns (lastFrame+1)/(fps*mul) seconds. Majesty2.exe uses it via 0x4c8250 to get the current WorkState clip length at the FSM speed.  
  _Evidence:_ 0x1002265b. 0x100206d0: fild (data[0xc]+1); fld [ecx+0x14]; fmul arg; fdivp. Exe 0x4c8250 calls [animator+8]->vtbl[0x18](entry.speed); caller 0x530c97.
* **observed**: eStateAnimator::Quant order of operations: (1) if speed==0 return 3 (inactive); (2) saved=speed; (3) Apply() the pose at the current frame; (4) if frame<0 or frame>lastFrame (the pre-advance frame), Operation(STOP) sets speed=0; (5) otherwise, when there is no dynamicspeed, frame += anim.fps * eQuantImpl::delta * animator.speed; (6) if speed is now 0: when looped, restart with Operation(START|NO_SMOOTH|LOOP[|NO_MESH], saved) and return 2; otherwise return 0; (7) otherwise return 1.  
  _Evidence:_ scene.dll 0x1001f190. The emptiness check 0x100d6bd0 on anim+0x38 (dynamicspeed vector) selects the simple branch 0x1001f1fc: fld [edi+0x14]; fmul [delta]; fmul [esi+0x18]; fadd [esi+0x14]. End test at 0x1001f1c9/0x1001f1df. Restart at 0x1001f321-0x1001f34f. The dynamicspeed branch 0x1001f215-0x1001f2ee (iterative, via 0x1001eaf0, with +/-1e-5 consts 0x1011bd74/0x1011bd6c) is unused by shipped data.
* **observed**: Apply (0x1001f0c0) uses a key iterator over 16-byte frame entries {i32 frame,...}. It first processes the current key. When speed>0 it advances while keys[next].frame <= frame and cur != last, processing each newly reached key; next = min(cur+1, last). When speed<=0 it walks backwards while keys[prev].frame >= frame and cur != first; prev = max(cur-1, first). It processes the current key again and then interpolates between cur and next (or prev). Interpolation (0x1001ed00) uses t = (cur.frame==other.frame) ? 0 : (frame-cur.frame)/(other.frame-cur.frame). Rotations are slerped and translations lerped between full carried-forward poses.  
  _Evidence:_ 0x1001f0c0 loops at 0x1001f100 / 0x1001f140. 0x1001ed00: fild cur.frame; fsubr [ebx+0x14]; fidiv (other.frame-cur.frame). Placement call 0x10023280(t,cur,other) comes first. Full-pose carry-forward was observed earlier in the .anm loader 0x10021b00 / 0x10021bb0.
* **observed**: Seek (0x1001f040), used by START and SET_FRAME, binary-searches the frame entries for lo/hi with entry[lo].frame < f <= entry[hi].frame. The current key is entry[lo] when speed>=0 and entry[hi] when speed<0.  
  _Evidence:_ 0x1001f040: the mid loop at 0x1001f06d with test ah,1 (C0) chooses lo/hi. The final fldz; fcomp [speed]; test ah,0x41; je picks hi when speed<0.
* **observed**: ProcessKey (0x10020c70) runs at most once per key (it remembers the last processed key at animator+0x28) and does nothing under ANM_SIMULATE. It applies the per-bone visibility entries of that key (12-byte entries: u8 bone, u8 mode, ptr at +4). Mode 2 means unchanged. When speed>0, visible = (mode==1). When speed<=0, visible = (mode==1) if key.frame is 0 or lastFrame, otherwise (mode==0). These entries come from .anm FRM2 keys with flags&0x18, with mode=(flags>>3)&1. This explains the previously untraced FLAG_8/FLAG_10 in m2-anim: they are bone visibility keys.  
  _Evidence:_ 0x10020c70: cmp [ebx+0x28],edi; Visible@eBone 0x10002b10. The 0x18-flag entries were created in the .anm key loader 0x10021bb0 (earlier analysis). Mesh/attachment switching at 0x10020d0b is skipped under ANM_NO_MESH.
* **observed**: eStateAnimator::Operation (0x1001f920), START path. If |value| < 1e-5 it warns 'Zero animation speed is invalid!' and returns 0, so the system immediately sends NotifyEnd. Otherwise speed=value and looped=has(ANM_LOOP). Forward (value>=0): frame=0, key=first. Reverse (value<0): frame=lastFrame, key=last. lastProcessed is reset, then Quant runs immediately, so the first advance happens inside START. ANM_TIME is not tested for state animators; scene.dll references ANM_TIME only in the blend animator.  
  _Evidence:_ 0x1001fa75 fabs/fcomp [0x1011bd6c]=1e-5 leads to the warning at 0x1001fa9b. Speed set at 0x1001fb49. Forward/reverse at 0x1001fc3f-0x1001fc76. Immediate call [vtbl+0x14] at 0x1001fc81. grep ANM_TIME: only 0x1001c382 (blend) and the export thunk 0x10110227.
* **observed**: Other state-animator ops. SET_SPEED applies only if the animator is running (speed != 0) and sets speed=value; a value of 0 raises an error. STOP sets speed=0. SET_FRAME clamps the frame to [0,lastFrame], sets speed=1.0, reseeks, and with ANM_APPLY also calls Apply. WIND: if data+0x60 is set it starts at +/-1000 (ANM_BEGIN picks -1000); otherwise it starts at +/-1 with STOP. Both add NO_SMOOTH. The return value is (speed != 0).  
  _Evidence:_ 0x1001f9fd-0x1001fa4f (SET_SPEED). 0x1001fc8b-0x1001fd0f (SET_FRAME: fld1; fst [esi+0x18]). WIND 0x1001f967-0x1001f9f9 with consts -1000 @0x1011b580, 1000 @0x1011b574, -1 @0x1011aa70. Return at 0x1001fd26.
* **observed**: Smoothing (cross-fade from the previous pose at START) needs START without NO_SMOOTH, anim field +0x10 == 0, and anim.smooth > 0. Then smoothFrames = trunc(lastFrame*smooth + 1). The weight is w=(frame+1)/smoothFrames forward or (lastFrame-frame+1)/smoothFrames reverse, and the pose is slerped from the captured pose while w<1. eAnimationSystem::Load resets the default smooth global to 0 and the shipped data never sets smooth, so smoothing is effectively off.  
  _Evidence:_ Gate at 0x1001fb15-0x1001fb34 calls 0x1001f6a0. Weights at 0x1001ed59-0x1001ed97 (fidiv [ebx+0xa8]). Load 0x10024380 resets [0x101afaa4]=0. The +0x10 field is believed to be pinback (default 1), which would also disable smoothing.
* **observed**: eAnimationSystem::Quant (0x10023a90) calls Quant on every animator. Status 0 (finished) and status 2 (looped wrap) both call NotifyEnd(clipTag, animator.notifyId). Afterwards, animators that are inactive (IsActive=false) and whose clip lacks the resume flag are deleted.  
  _Evidence:_ 0x10023acd switch at 0x10023acf. NotifyEnd 0x100237b0. Cleanup loop 0x10023b41 uses vtbl+0x18 IsActive and anim[+8]&1.
* **observed**: eAnimationSystem::Operation (0x10023d60) creates the animator on demand from Animation(tag)->CreateAnimator unless the op is STOP. On START/RESUME it stores notifyId into animator+4. It calls animator->Operation(flags,value); if that returns 0 it sends NotifyEnd synchronously and sets notifyId=-1. Start/Stop/SetSpeed/Wind are thin wrappers: Stop = ANM_STOP with value 1.0, SetSpeed = ANM_SET_SPEED, Wind = ANM_WIND with value 1.0. NotifyEnd does nothing when notifyId==-1; otherwise it sends NS_AnimationEnd {tag, id} to the owner entity.  
  _Evidence:_ 0x10023d60-0x10023f38. Start 0x10023f40, Wind 0x10023f60, Stop 0x10023fa0, SetSpeed 0x10023fe0. NotifyEnd 0x100237b0 (cmp [esi],-1).
* **observed**: GetInstance autostarts clips that have the autostart flag (bit1) with START|LOOP at speed 1.0, so they loop at 50*S fps.  
  _Evidence:_ scene.dll GetInstance 0x10024240 (earlier analysis).
* **observed**: Blend ('pose') animator. Operation (0x1001c320), on START/RESUME, sets duration = (flags has ANM_TIME) ? value : 0.001; a duration <= 0 warns 'Blend duration is invalid!' and returns 0. START sets time=0 and captures source = current bone matrices and target = the first (begin) or last (end) key of the referenced clip. If the max translation delta < 0.5 and the max half-angle acos|dot| < 0.1, duration is forced to 0.001. Quant then runs immediately. Quant (0x1001bed0) returns 3 if duration <= 0; otherwise time += delta, applies the pose with w = clamp(time/duration,0,1) (linear, slerp+lerp), and on time >= duration does STOP (duration=0) and returns 0; otherwise returns 1. IsActive = duration > 0. SET_SPEED is ignored. The frame getter (slot 10) returns time.  
  _Evidence:_ 0x1001c320 (default 0.001 @0x1011ba1c). Capture 0x1001c020 (thresholds 0.5 @0x1011aedc, 0.1 @0x1011bb00 from earlier analysis). Apply 0x1001bd30. Quant 0x1001bed0-0x1001bf4f. IsActive 0x1001d2d0. Frame getter 0x1001d2c0. Loader 0x1001c5e0 handles {blend NAME {pose CLIP begin|end}}.
* **observed**: WorkState loader (StateWork block). Keys: {pose} sets +0x12=1; {looped} sets +0x10=1; {random} sets +0x11=1; {SyncNotifyStart T} sets +8; {SyncNotifyFinish T} sets +0xc. Each {AnimName N ...} creates a 0x8c-byte entry {tag name, f32 speed=1.0, f32 count=1.0, f32 cum=1.0, u32 nEvents, events[15]{i32 frame, tag}} with sub-keys {speed f}, {count f} and {frame i "TAG"} (an empty tag warns). Limits: at most 5 AnimName entries per state and 15 events per entry. Keys are matched lowercase.  
  _Evidence:_ Majesty2.exe 0x42d860: pose 0x42d8f0, syncnotifystart 0x42d90e, syncnotifyfinish 0x42d968, looped 0x42d9db, random 0x42da0c, animname 0x42da24 with entry ctor 0x42de30, speed 0x42dc08, count 0x42dc42, frame 0x42dc59. Limits cmp 0xf at 0x42dd47 and cmp 5 at 0x42ddaf. Strings at 0x884204..0x8841b4.
* **observed**: Random clip choice uses weights. Cumulative values are computed as cum_i = sum_{j<=i} count_j / sum(count) (0x42d4e0). The pick (0x4c87b0) advances the xRnd LCG with state = state*0x7ff8a3ed + 0x2aa01d31 and computes r = ((state>>8) % 100) * 0.01. It returns the first entry with r <= cum, or null. Without {random}, the first AnimName is always used, so count matters only for random selection (it is a weight, not a repeat count).  
  _Evidence:_ 0x42d4e0 (faddp sum, fdivr 1/total, running sum stored to [entry+0xc]). 0x4c87b0: imul 0x7ff8a3ed, add 0x2aa01d31, shr 8, mul 0x51eb851f (/100), fmul [0x881a90]=0.01, fcom [entry+0xc] with test ah,0x41/jnp (<=).
* **observed**: WorkState::StartAnim (0x4c8930) chooses an entry (random or first) and stores it in the per-entity slot. It writes SpeedProperty+0x10 = entry.speed and calls eAnimationSystem::Start(entry.tag, ANM_START | (pose ? ANM_TIME : 0), value=entry.speed, notifyId=0xabf27c). If the returned animator is active (vtbl+0x18), it calls eFsm::ThreadStart(0xabf278) and sets the pending-event mask to bits 0..nEvents-1; otherwise it clears the slot. So for {pose} states the FSM {speed} is the blend duration in seconds (e.g. pose_to_walk 0.25 s, pose_to_ag_idle 0.07 s, pose_from_death 0.5 s). For clip states it is the animator speed multiplier.  
  _Evidence:_ 0x4c8930-0x4c8a67: ANM_START @0x87dbb8, ANM_TIME @0x87dbbc (only if [ebx+0x12]), Start @0x87dbc0, ThreadStart @0x87dbc4. Data: mks_guard fsm.inc {StateWork pose_to_move_default {pose}{AnimName pose_to_walk {speed 0.25}}}; anim.inc {blend pose_to_walk {pose walk begin}}.
* **observed**: The per-entity WorkState runtime lives at AnimationsFSM+0x70: {+0 current entry*, +4 pending event mask, +8 interrupted byte, +0xc current WorkState*}. Enter (0x4c8c30) first sends SyncNotifyStart (notify 0x37, value 0) when the tag is non-empty and sets the current WorkState, then calls StartAnim. Exit (0x4c8840) first stops the animation (0x4c8750: interrupted=1, Stop(tag), flush events, clear) and then sends SyncNotifyFinish (notify 0x37, value 1) and clears the current WorkState. A StateWork with no AnimName starts no thread, so the FSM passes straight through it.  
  _Evidence:_ 0x4c8340 (notify 0x37 via 0x4c8c60(tag,0)). 0x4c83e0 (0x4c8c60(tag,1)). 0x4c8750. AnimationsFSM state-change hook 0x530ea0 (vtbl slot 15) calls 0x4c8c30 on enter and 0x4c8840 on exit with the data at this+0x70.
* **observed**: Frame events (0x4c85f0) and WorkState::Quant (0x4c8a70). Each FSM tick with a pending mask, curFrame = round_half_away(animator.frameGetter()) using floor(x+0.5), or ceil(x-0.5) for x<0. Each unfired event with 0 <= frame <= curFrame fires notify 0x38 {tag, interrupted byte} and its bit is cleared. When an animation ends or is interrupted (curFrame=-1), all remaining events fire: events with frame>=0 as 0x38, and {frame -1} events as notify 0x37 with value 2.  
  _Evidence:_ 0x4c8a81-0x4c8ad0 (vtbl+0x28 frame getter 0x100ee270 = fld [ecx+0x14]; 0x43b180 rounding with 0.5 @0x880130 and floor/ceil). 0x4c85f0 branches at 0x4c865f / 0x4c86b9. Notify ids are set via and 0x80000037|0x37 and 0x80000038|0x38.
* **observed**: NS_AnimationEnd handling. AnimationsFSM::OnNotifyScript (0x530e30) leads to WorkState::OnAnimEnd (0x4c8b90) when the notify id matches 0xabf27c. It calls ThreadStop(0xabf278), flushes the remaining events with curFrame=-1, and clears the slot. If the state is {looped} and not interrupted, it restarts at once with StartAnim (re-rolling {random}). This all happens inside the NotifyEnd that eAnimationSystem::Quant sends, so a looped FSM clip restarts at frame 0 in the same tick its end is detected and the overshoot is discarded. The FSM never passes ANM_LOOP itself.  
  _Evidence:_ 0x4c8b90-0x4c8c1e. 0x530e30 (ir_info NS_AnimationEnd @0x87db50, dynamic_cast, cmp [esi+0x7c],0).
* **observed**: Movement-based scaling of the walk animation. Every FSM tick, WorkState::Quant computes newSpeed = entry.speed, or entry.speed * SpeedProperty.factor * m2Animation_MoveFactor when SpeedProperty.moving is set and |factor-1| > 1e-5. If |SpeedProperty.lastSpeed - newSpeed| > 1e-5 it calls SetSpeed(tag,newSpeed) and stores lastSpeed=newSpeed. m2Animation_MoveFactor is an xSet tweak variable, default 0.75. stepLength plays no part. With an unmodified factor (exactly 1.0), the walk clip plays at FSM speed * 50 * 0.6 fps (guard walk {speed 1.3} gives 39 fps) whatever the gait speed.  
  _Evidence:_ 0x4c8ad5-0x4c8b7d: fld [0x88e8dc]=1e-5; fsub [0x87ff80]=1.0; fmul [0xabf274]; SetSpeed @0x87dbb4. 0xabf274 initialised at 0x85e3ea from 0x88e8ec=0.75, xSet::eAbstract name 'm2Animation_MoveFactor' (0x9afc68). No override found in pak data or loose cfg/ini/txt/inc files.
* **observed**: Game::SpeedProperty (vtbl 0x891104, per-entity property found via index [0xac4f44], default instance 0xac4f54) has fields +8 moving (bool), +0xc factor (default 1.0) and +0x10 last applied anim speed (default 0). Speed modifiers multiply or divide factor (0x4eadc0 / 0x4eae60); factor snaps to exactly 1.0 when |factor-1| <= 0.01, and then the FootMover speed-changed callback runs. FootMover writes moving = (any move request has status 1 or 2) every mover quant.  
  _Evidence:_ Static init 0x85fa60 ([0xac4f60]=1.0, [0xac4f64]=0, [0xac4f5c]=0). Mul 0x4eadc0 / Div 0x4eae60 (fcomp [0x881a90]=0.01, fstp to snap). Modifier toggles 0x4eaf00/0x4eaf30 (keys 'factor' 0x88e948, 'is_lock' 0x88d4f0). FootMover quant 0x4ebb90 sets [esi+0x90] and copies it to prop+8 at 0x4ebc88.
* **observed**: FootMover parameters: speed[3] at +0x58 (gait speeds; mks_guard {speed 2.5 3.0 1.5}), angleSpeed (deg/s) at +0x64, stepLength at +0x70. Current move speed +0x74 = speed[gait(+0x78)] * SpeedProperty.factor. stepLength is used only to derive the turning radius R = stepLength / (2*sin(angleSpeed*pi/360)) at +0x6c, plus 0.25*R at +0x68. These feed xPather::xTrajectory::eCurveBuilder (path smoothing), not animation.  
  _Evidence:_ DDA loader 0x4ec230 ('speed' sublevel x3, 'angleSpeed' 0x8913b0, 'stepLength' 0x8913a4). Recompute at 0x4ec396/0x4ec48f/0x4ec02e (fmul [0x88ebb4]=pi/360; fsin; fadd st0,st0; 1/x; fmul [0x88f348]=0.25). Speed callback 0x4ebd30. SetGait 0x4eb440. GetGaitSpeed 0x4ed610. Curve builder 0x4bc330 reads params+0x10/+0x14. Locomotion 0x4bbbc0 uses angleSpeed*delta*pi/180 (0x88da90).
* **observed**: Animation gates movement. FootAnimFoot (FootMover+0x7c) receives the WorkState sync notifies (0x37) MOVE_RESUME and MOVE_PAUSE (the walk states use SyncNotifyStart MOVE_RESUME / SyncNotifyFinish MOVE_PAUSE). Its can-move flag (+4) = (last sync == MOVE_RESUME && current FSM state tagged 'move'). The locomotion step skips translation while the flag is 0, so units do not slide during pose_to_walk blends.  
  _Evidence:_ FootMover OnNotify 0x4ebf30 case 0x37 calls 0x420500(tag) at 0x4ec186. Tags [0xa0f6bc]='MOVE_PAUSE', [0xa0f6c0]='MOVE_RESUME', [0xa0f688]='idle', [0xa0f68c]='move' (static inits 0x8574a0..0x858565). Gate flag set at 0x420682 from 0x420180. Check at 0x4bbc26 (cmp byte [ecx+4],0; je skip).
* **observed**: Locomotion drives animation requests. When movement starts, 0x4203d0 sends request 'move' (notify 0x36) unless the FSM target state is already 'move'. When movement stops while the walk is active, 0x420320 arms a timer at now_ms + trunc(0.3*1000). On expiry, 0x420540 sends request 'idle' (notify 0x36) unless both the current and target states are tagged idle.  
  _Evidence:_ 0x420320 (fld [0x9b0b84]=0.3 from .data; fmul [0x882da0]=-1000; fistp; current-x). 0x420540 (cmp current_ms; 0x531020/0x531060 with 'idle'; notify 0x36 via 0x4b8be0). 0x4203d0 (notify 0x36 with tag 'move').
* **observed**: AnimationsFSM::OnNotify (0x5316f0) first calls eFsm::OnNotify, which on NC_Quant (id 9) runs eFsm::Quant. Then on id 9 it runs WorkState::Quant (events and speed scaling) and processes any deferred request. On id 0x36 (request by tag) it stores the tag when the global [0x9b89ca] is set (static initial value 1; no direct writers found), otherwise it calls HandleRequest at once. On id 0x39 it switches subset (0x530cd0, e.g. default/fight) and notifies 0x3a.  
  _Evidence:_ 0x5316f0-0x5318fe. .data bytes at 0x9b89c8 = 40 00 01 00. eFsm::OnNotify scene.dll 0x10083dd0 (id 9 calls vtbl+0x2c).
* **observed**: HandleRequest (0x5315f0) runs a BFS (0x531350) from the current state for the nearest state that is enabled (flags bit0) and carries the request tag ({tag "move"} etc.). Dist/pred are stored in each 0x58-byte state (+0x50/+0x54). Successors (+0x10 list) are visited last-to-first and must be enabled and pass an optional per-state tag filter (+0x44 list). The path is stored reversed, so the next state is at the back. If the current state itself matches (empty path) and it is enabled, the path is [current], which re-enters it. Then StartPath and an immediate eFsm::Quant run, so the current state is exited (interrupted) at once.  
  _Evidence:_ 0x531350 (deque 0x465140; target test 0x531433; succ loop 0x531490 with test [eax+8],1 and filter at +0x44; dist compare at 0x5314e4; path build 0x531544). 0x5315f0: StartPath @0x87db2c, Quant @0x87daf8.
* **observed**: Subset enable bit: eFsm::SwitchSubset recomputes state.flags bit0 = xTags::Has(state subset tags, subset) for every state. This is what limits BFS targets to the active subset (default/fight).  
  _Evidence:_ scene.dll 0x100846e0: call xTags::Has (0x101195e0), then xor/and 1/xor [edi+8] for each 0x58 stride.
* **observed**: eFsm phase machine (scene.dll entity_fsm.cpp). Phases: 0 enter (OnStateChange(state,true), then phase 1); 1 wait until the thread list is empty, then phase 2; 2 in state: if a path has a next state, exit (phase 3), else idle and Activate() requests; 3 exit (OnStateChange(state,false), then phase 4); 4 wait for threads, then phase 5; 5 pop the next state from the path (or the state's default next +0x1c, error 'next state not found'), then phase 0. Quant loops these while the transition flag +0x54 is set. A state with a playing WorkState clip holds phase 1 until its NotifyEnd ThreadStop; looped states re-ThreadStart and so hold indefinitely until a request starts a new path.  
  _Evidence:_ Quant 0x10085c30. PhaseQuant 0x100852e0 (jump table 0x10085374: 0x100852f3, 0x10085305, 0x10085359, 0x10085326, 0x10085338). StartPath 0x100853a0. ThreadStart 0x100852a0 / ThreadStop 0x10084dc0 (thread tag vector at res+0x64). HasNextState 0x100840d0. Activate 0x10085490. OnStateChange 0x100851b0.
* **observed**: eFsm request lifetimes (generic Request API). A type-1 request is dropped if it was not renewed during the quant (its counter is 0); a type-2 request is dropped after counter > req[+0x14] quants. Activate sorts active, not-started requests by priority (std::sort with comparator 0x10083bf0) and starts the first that CanStart accepts.  
  _Evidence:_ 0x10085c50-0x10085c8c. Activate 0x10085490 (sort 0x100b9650, CanStart 0x100850f0).
* **inferred**: Root motion (placement) is applied only when ANM_NO_PLACEMENT is unset, animator+0x9c is set, anim.movement (+0xc) is non-zero and data+0x38 (root bone) >= 0. The shipped anim.inc never uses movement, so the shipped content has no animation-driven root motion.  
  _Evidence:_ Gate at scene.dll 0x10023280 is observed. The 'unused' part rests on the keyword survey of the dumped anim.inc files.
* **unknown**: Majesty2.exe has a fixed-step path that sets delta=0.05 (0x8819dc) and calls DeltaQuants(10) under flag 0x20. Its purpose (replay, benchmark or step mode) is not identified.  
  _Evidence:_ Majesty2.exe 0x4129ef, 0x412aaf.

### Open questions

* Within one tick, what is the order between the scene-level eAnimationSystem quant distributor (scene extender SE_Get 0x101afad8) and the entity NC_Quant (AnimationsFSM 0x5316f0, FootMover 0x4ebf30)? This decides whether START's immediate quant plus the same-tick system quant advance a clip twice on its first tick, and whether frame events fire one tick late.
* The fixed-delta path in Majesty2.exe (0x4129ef / 0x412aaf: delta=0.05, then DeltaQuants(10) under flag 0x20) has no known purpose or trigger.
* Not traced: how AnimRequest {System "PRE_*"} entries and the AnimatedDoll requests (StandRequest/MoveRequest/RotateRequest/MeleeAttackRequest) become FSM requests, and the fsm_common.inc {Request {priority}{interrupt}} semantics through eFsm::Request/CanStart/IsSuitable (scene.dll 0x10085a50, 0x100850f0, 0x10084550).
* What does the per-state list at +0x44 that filters BFS successors in 0x531350 come from (which fsm.inc keyword fills it)?
* Is the anim field +0x10, which gates smoothing at 0x1001fb23 and placement setup at 0x1001fabb, really pinback (default 1)? If so, smoothing can never engage with default params.
* dynamicspeed integration (0x1001eaf0 and the loop at 0x1001f235) is not decoded; it is unused by shipped data.
* RESUME semantics (frame clamping, the resume-flag warning at 0x1001fb7b) were only partly decoded; the FSM does not use RESUME.
* Can m2Animation_MoveFactor (xSet variable 0xabf248) or the deferred-request flag byte 0x9b89ca be changed at runtime (console or config) through pointer writes? No direct writers were found.
* The walk-speed scaling has a discontinuity: factor exactly 1.0 gives x1, but factor 1.02 gives x0.765. It is reproduced as observed; whether it was intended is unknown.
* In the ProcessKey visibility rule for reverse play (mode==0 means visible except at frame 0 or lastFrame), where do mode-2 entries come from? The .anm loader only emits modes 0/1.
