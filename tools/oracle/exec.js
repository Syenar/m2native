// Run console commands in the game from the main thread's message loop,
// one every few frames. Output the game prints goes to its own
// M2_Debug.log (Documents/majesty2); console writer output is logged. Load after loadmap.js (it silences
// OutputDebugString, which native calls from Frida cannot survive).
'use strict';
// The commands: <tmp>/m2oracle-<pid>-commands.txt (one per line) when it
// exists, else the default below. A line `wait N` delays the next one by N
// frames.
let COMMANDS = ['m2SpawnCrowd "beast_rat" "bad_rough" 12'];
try {
  const t = File.readAllText((Process.getTmpDir ? Process.getTmpDir() : '.') + '/m2oracle-' + Process.id + '-commands.txt');
  const c = t.split(/\r?\n/).map((s) => s.trim()).filter((s) => s.length);
  if (c.length) COMMANDS = c;
} catch (e) {}
const gb = Process.getModuleByName('gembase.dll');
const scn = Process.getModuleByName('scene.dll');
const msvcp = Process.getModuleByName('MSVCP80.dll');
const strCtor = new NativeFunction(msvcp.getExportByName('??0?$basic_string@DU?$char_traits@D@std@@V?$allocator@D@2@@std@@QAE@PBD@Z'), 'pointer', ['pointer', 'pointer'], 'thiscall');
const exec = new NativeFunction(gb.getExportByName('?ExecString@xConsole@@YAXABVstring@@PAVeValue@xDda@@@Z'), 'void', ['pointer', 'pointer'], 'mscdecl', { exceptions: 'propagate' });
const log = [];
const DIR = Process.getTmpDir ? Process.getTmpDir() : '.';
const stdString = (s) => { try { return (s.add(0x18).readU32() >= 16 ? s.add(4).readPointer() : s.add(4)).readCString(); } catch (e) { return null; } };
const nameOf = (e) => stdString(e.add(0x84));
function ext(e, idxAddr) {
  const t = e.add(0xa0).readPointer();
  if (t.isNull()) return ptr(0);
  const b = t.add(0x14).readPointer(), end = t.add(0x18).readPointer();
  const i = ptr(idxAddr).readU32();
  if (b.isNull() || i >= end.sub(b).toInt32() >> 2) return ptr(0);
  return b.add(4 * i).readPointer();
}
const HEALTH = 0xa0f118, LEVEL = 0xa12a0c;
const units = new Map();
Interceptor.attach(ptr(0x4ebb90), { onEnter() { try { const o = this.context.ecx.add(0x14).readPointer(); units.set(o.toString(), o); } catch (e) {} } });
const living = (sub) => [...units.values()].filter((e) => { try { const h = ext(e, HEALTH); return !h.isNull() && h.add(0x1c).readFloat() > 0 && (nameOf(e) || '').indexOf(sub) >= 0; } catch (x) { return false; } });
const selCtl = new NativeFunction(ptr(0x574a50), 'pointer', [], 'mscdecl', { exceptions: 'propagate' });
// 0x6287a0 is thiscall on the control's +0x108 sub-object, not on the
// control: its caller 0x6241d0 does `call 0x574a50; lea ecx,[eax+0x108];
// push entity; call 0x6287a0` (RET 4) [O, REA assembly]. Round E passed the
// control itself and faulted at 0x96d4.
// GameWorkspace vfunc +0xc4 (0x63aa00), thiscall with one byte argument.
const wsRecompute = new NativeFunction(ptr(0x63aa00), 'void', ['pointer', 'uint8'], 'thiscall', { exceptions: 'propagate' });
const selectRaw = new NativeFunction(ptr(0x6287a0), 'void', ['pointer', 'pointer'], 'thiscall', { exceptions: 'propagate' });
const select = (ctl, e) => selectRaw(ctl.add(0x108), e);
// What a left click does after picking (keyup 0x576220) [O, REA assembly]:
// OnSelect 0x5752c0 on ctl+0x108 pushes the item into the selection list
// (ctl+0x138, items of 0x18 bytes from ctl+0x13c), then, when that list is
// not empty, 0x576690 sends event 0x6ad0e2 with {ctl+0x138, mode
// ctl+0x104}. The in-game interface (ctor 0x6247e0, handler 0x625060) opens
// the card on that event: FUN_00623b10(first item, item type) unless the
// type is 0x100. 0x6287a0 -> 0x575520 sends 0x6ad0e5 instead, which that
// handler does not open the card for, so `select` alone showed nothing [R].
const selChanged = new NativeFunction(ptr(0x576690), 'void', ['pointer'], 'thiscall', { exceptions: 'propagate' });
function openCard(ctl) {
  const list = ctl.add(0x138);
  const b = list.add(4).readPointer(); const e = list.add(8).readPointer();
  if (b.isNull() || b.equals(e)) return 'card: selection list empty';
  const d = Memory.alloc(8); d.writePointer(list); d.add(4).writeU32(ctl.add(0x104).readU32());
  selChanged(d); return 'card: sent 0x6ad0e2, ' + e.sub(b).toInt32() / 0x18 + ' item(s)';
}
// The message box's OK: 0x5de200 (cdecl, no args) closes the box held by
// the ManagerWindows singleton (0x5dee90, "WR_singlet") and sends event
// 0x6ddd35 with its id (singleton +0x34); eAtom_Message_Box (ctor 0x6eac80)
// handles that event and its next run (0x6ea810) lets the script go on [O].
// It closes single_01's opening box [R, interface agent's run]. 0x5de750
// (CloseM2MsgBox's slot 0x8a3828 -> 0x5de8f0) works on another singleton
// (0x5de320) and does not close it [R].
const closeBox = new NativeFunction(ptr(0x5de200), 'void', [], 'mscdecl', { exceptions: 'propagate' });
// The RTTI class name of xSceneControl::Current() (its vtable[-1] is the
// MSVC complete object locator, +0xc its type descriptor, name at +8).
let curExp = null;
for (const mod of Process.enumerateModules()) {
  try { curExp = mod.enumerateExports().find((x) => x.name.indexOf('Current@xSceneControl') >= 0 && x.type === 'function'); } catch (e) {}
  if (curExp) break;
}
function currentControl() {
  if (!curExp) return '(no xSceneControl::Current export)';
  const c = new NativeFunction(curExp.address, 'pointer', [], 'mscdecl')();
  if (c.isNull()) return 'null';
  try { return c.readPointer().sub(4).readPointer().add(0xc).readPointer().add(8).readCString(); } catch (e) { return c.toString(); }
}
const castle = new NativeFunction(ptr(0x63e810), 'pointer', [], 'mscdecl', { exceptions: 'propagate' });
const setHp = new NativeFunction(ptr(0x56d260), 'void', ['pointer', 'float', 'uint8'], 'thiscall', { exceptions: 'propagate' });
const addExp = new NativeFunction(ptr(0x56a460), 'void', ['pointer', 'float'], 'thiscall', { exceptions: 'propagate' });
const seGet = new NativeFunction(ptr(0x87d79c).readPointer(), 'pointer', ['pointer'], 'mscdecl', { exceptions: 'propagate' });
const explore = new NativeFunction(ptr(0x4d14a0), 'void', ['pointer', 'pointer', 'float'], 'thiscall', { exceptions: 'propagate' });
const fogRestore = new NativeFunction(ptr(0x59bec0), 'void', [], 'mscdecl', { exceptions: 'propagate' });
let quants = null;
const camExp = Process.getModuleByName('render.dll').enumerateExports().find((x) => x.name.indexOf('cameraPerspective') >= 0);
const u32m = Process.getModuleByName('user32.dll');
const postMsg = new NativeFunction(u32m.getExportByName('PostMessageW'), 'int', ['pointer', 'uint', 'uint', 'uint'], 'stdcall');
const findWin = new NativeFunction(u32m.getExportByName('FindWindowW'), 'pointer', ['pointer', 'pointer'], 'stdcall');
const clientRect = new NativeFunction(u32m.getExportByName('GetClientRect'), 'int', ['pointer', 'pointer'], 'stdcall');
const toScreen = new NativeFunction(u32m.getExportByName('ClientToScreen'), 'int', ['pointer', 'pointer'], 'stdcall');
const evBase = Process.getModuleByName('base.dll');
const evCtor = new NativeFunction(evBase.getExportByName('??0eEvent@@IAE@KPBVeEventData@@@Z'), 'pointer', ['pointer', 'uint32', 'pointer'], 'thiscall');
const evSend = new NativeFunction(evBase.getExportByName('?Send@eEvent@@QAEXXZ'), 'void', ['pointer'], 'thiscall', { exceptions: 'propagate' });
const uiMod = Process.getModuleByName('ui.dll');
const inCtor = new NativeFunction(uiMod.getExportByName('??0eEvent@xInput@xUi@@QAE@W4eType@012@@Z'), 'pointer', ['pointer', 'uint32'], 'thiscall');
const inProc = new NativeFunction(uiMod.getExportByName('?Process@eEvent@xInput@xUi@@QAEXXZ'), 'void', ['pointer'], 'thiscall', { exceptions: 'propagate' });
const deskGet = new NativeFunction(uiMod.getExportByName('?Get@eDesktop@xUi@@SAPAV12@XZ'), 'pointer', []);
let mousePos = null, mouseHooked = false;
function hookMousePos() {
  if (mouseHooked) return; mouseHooked = true;
  const d = deskGet(); const fn = d.readPointer().add(0xc4).readPointer();
  Interceptor.attach(fn, { onEnter(a) { this.out = a[0]; }, onLeave() { if (mousePos) { this.out.writeS32(mousePos[0]); this.out.add(4).writeS32(mousePos[1]); } } });
}
const holdKeys = new Map(); let camHooked = false;
function hookCamKeys() {
  if (camHooked) return; camHooked = true;
  Interceptor.attach(ptr(0x4cb950), { onEnter(a) { if (!holdKeys.size || a[0].isNull()) return; for (const [k, n] of holdKeys) { a[0].add(0xc + k).writeU8(0x80); if (n <= 1) holdKeys.delete(k); else holdKeys.set(k, n - 1); } } });
}
function uiKey(code, flags) { const e = Memory.alloc(0x40); inCtor(e, 1); e.writeU16(flags); e.add(4).writeU32(code); inProc(e); }
function special(cmd) {
  let m;
  if ((m = /^dikey\s+(0x[0-9a-f]+|\d+)$/i.exec(cmd))) { const c = parseInt(m[1]); uiKey(c, 1); uiKey(c, 2); return 'dikey ' + m[1]; }
  // `dikeydown C` / `dikeyup C`: only the press or only the release, to
  // hold a key over the frames between (camera scroll keys).
  if ((m = /^dikey(down|up)\s+(0x[0-9a-f]+|\d+)$/i.exec(cmd))) { const c = parseInt(m[2]); uiKey(c, m[1] === 'down' ? 1 : 2); return 'dikey' + m[1] + ' ' + m[2]; }
  // `uimouse X Y` / `uimousedown X Y` / `uimouseup X Y` / `uiwheel X Y N`:
  // the GUI's own mouse input (ui.dll eDesktop::ProcessInterface 0x10022120,
  // REA decompile-all): type 2 events, flags 0x10 move, 1 down, 2 up (eDialog::OnMouse
  // 0x1001eb40), code 0 the left button; type 3 the wheel (delta at +0x10).
  // The position is what the desktop's vfunc +0xc4 (xUi::MousePosition) returns,
  // overridden here to (X, Y) of a 1280x720 frame scaled to the window's client area.
  if ((m = /^uimouse(|down|up)\s+(\d+)\s+(\d+)$/.exec(cmd)) || (m = /^ui(wheel)\s+(\d+)\s+(\d+)\s+(-?\d+)$/.exec(cmd))) {
    hookMousePos();
    const hw = findWin(Memory.allocUtf16String('GEM_MainWindow'), ptr(0)); const r = Memory.alloc(16); clientRect(hw, r);
    const sw = r.add(8).readS32(), sh = r.add(12).readS32();
    mousePos = [Math.round(sw * parseInt(m[2], 10) / 1280), Math.round(sh * parseInt(m[3], 10) / 720)];
    const ev = (type, flags, code, d) => { const e = Memory.alloc(0x40); inCtor(e, type); e.writeU16(flags); e.add(4).writeU32(code); e.add(0x10).writeS32(d || 0); inProc(e); };
    ev(2, 0x10, 0);
    if (m[1] === 'down') ev(2, 1, 0);
    if (m[1] === 'up') ev(2, 2, 0);
    if (m[1] === 'wheel') ev(3, 0, 0, 120 * parseInt(m[4], 10));
    return 'uimouse' + m[1] + ' ' + mousePos;
  }
  if ((m = /^callv\s+(0x[0-9a-f]+)\s+(0x[0-9a-f]+)$/i.exec(cmd))) {
    const o = ptr(m[1]).readPointer(); if (o.isNull()) return 'callv: null object';
    new NativeFunction(o.readPointer().add(parseInt(m[2], 16)).readPointer(), 'void', ['pointer'], 'thiscall', { exceptions: 'propagate' })(o);
    return 'called ' + m[2] + ' on ' + o;
  }
  if ((m = /^event\s+(0x[0-9a-f]+)$/i.exec(cmd))) { const ev = Memory.alloc(0x40); evCtor(ev, parseInt(m[1], 16), Memory.alloc(16)); evSend(ev); return 'sent ' + m[1]; }
  if ((m = /^click\s+(\d+)\s+(\d+)$/.exec(cmd))) {
    const hw = findWin(Memory.allocUtf16String('GEM_MainWindow'), ptr(0)); const r = Memory.alloc(16); clientRect(hw, r);
    const x = Math.round(r.add(8).readS32() * parseInt(m[1], 10) / 1280), y = Math.round(r.add(12).readS32() * parseInt(m[2], 10) / 720);
    const lp = ((y & 0xffff) << 16) | (x & 0xffff);
    postMsg(hw, 0x200, 0, lp); setTimeout(() => postMsg(hw, 0x200, 0, lp), 150); setTimeout(() => postMsg(hw, 0x201, 1, lp), 350); setTimeout(() => postMsg(hw, 0x202, 0, lp), 500);
    return 'click ' + x + ',' + y;
  }
  // `wheel X Y N`: the pointer to (X, Y) of a 1280x720 frame, then N wheel
  // notches (WM_MOUSEWHEEL, 120 each; negative scrolls down; screen
  // coordinates in lParam).
  if ((m = /^wheel\s+(\d+)\s+(\d+)\s+(-?\d+)$/.exec(cmd))) {
    const hw = findWin(Memory.allocUtf16String('GEM_MainWindow'), ptr(0)); const r = Memory.alloc(16); clientRect(hw, r);
    const x = Math.round(r.add(8).readS32() * parseInt(m[1], 10) / 1280), y = Math.round(r.add(12).readS32() * parseInt(m[2], 10) / 720);
    const pt = Memory.alloc(8); pt.writeS32(x); pt.add(4).writeS32(y); toScreen(hw, pt);
    const lp = ((y & 0xffff) << 16) | (x & 0xffff), slp = ((pt.add(4).readS32() & 0xffff) << 16) | (pt.readS32() & 0xffff);
    const n = parseInt(m[3], 10), wp = (((n < 0 ? -120 : 120) & 0xffff) << 16) >>> 0;
    postMsg(hw, 0x200, 0, lp);
    for (let i = 0; i < Math.abs(n); i++) setTimeout(() => postMsg(hw, 0x20a, wp, slp), 200 + i * 150);
    return 'wheel ' + n + ' at ' + x + ',' + y;
  }
  if ((m = /^key\s+(\d+)$/.exec(cmd))) {
    const hw = findWin(Memory.allocUtf16String('GEM_MainWindow'), ptr(0)); const vk = parseInt(m[1], 10);
    postMsg(hw, 0x100, vk, 1); setTimeout(() => postMsg(hw, 0x101, vk, 0xc0000001), 150);
    return 'key ' + vk;
  }
  if ((m = /^shot\s+(.+)$/.exec(cmd))) { const g = new File(DIR + '/m2oracle-' + Process.id + '-grab.txt', 'a'); g.write(m[1] + '\n'); g.close(); return 'shot ' + m[1]; }
  if ((m = /^gui\s+(\S+)$/.exec(cmd))) return null; // rewritten below
  if ((m = /^select\s+(\S+)(?:\s+(\d+))?$/.exec(cmd))) {
    const l = living(m[1]); const e = l[parseInt(m[2] || '0', 10)];
    // Units are seen as 0x4ebb90 runs on them, which misses those already
    // there when exec.js loads: load it before the mission starts.
    if (!e) return 'select ' + m[1] + ': none of ' + units.size + ' units seen (load exec.js before the units appear)';
    const ctl = selCtl();
    // 0x574a50 is a dynamic cast of xSceneControl::Current() to
    // GameEntitySelectionControl: null while another control is current
    // (round 5 failed so). Name that control from its RTTI.
    if (ctl.isNull()) return 'select: current control is ' + currentControl() + ', not the selection control';
    select(ctl, e); return 'selected ' + nameOf(e) + ' ' + e + '; ' + openCard(ctl);
  }
  // `selev castle|NAME [i]`: send the selection event 0x6ad0e5 with the
  // entity (what 0x575520 sends after selecting), without the control.
  if ((m = /^selev\s+(\S+)(?:\s+(\d+))?$/.exec(cmd))) {
    const e = m[1] === 'castle' ? castle() : living(m[1])[parseInt(m[2] || '0', 10)];
    if (!e || e.isNull()) return 'selev ' + m[1] + ': none';
    const d = Memory.alloc(16); d.writePointer(e);
    const ev = Memory.alloc(0x40); evCtor(ev, 0x6ad0e5, d); evSend(ev);
    return 'selev ' + nameOf(e);
  }
  // `call0 0xADDR`: call a cdecl function with no arguments.
  if ((m = /^call0\s+(0x[0-9a-f]+)$/i.exec(cmd))) { new NativeFunction(ptr(m[1]), 'void', [], 'mscdecl', { exceptions: 'propagate' })(); return 'called ' + m[1]; }
  // `card`: open the card of the current selection (event 0x6ad0e2).
  // `topwin`: the window on top of the window stack (*(*(DAT_00b43ce8+0x1c)+0x44),
  // read by 0x787b10). The interface handler 0x625060 drops every event
  // unless that is its own window, MainGameWindow "GAME_WINDOW" (vfunc +0x34
  // = 0x61f9e0) [O: r9].
  if (cmd === 'topwin') {
    const top = ptr(0xb43ce8).add(0x1c).readPointer().add(0x44).readPointer();
    let cls = null; try { cls = top.readPointer().sub(4).readPointer().add(12).readPointer().add(8).readCString(); } catch (e) {}
    return 'topwin ' + top + ' ' + cls + ' ' + stdString(top.add(8));
  }
  // `holdkey CODE FRAMES`: hold a DirectInput key for the camera. The
  // camera control 0x4cb950 reads the xHid::eKeyboard device it is given
  // (0x434a70), its 256-byte state at +0xc indexed by DIK code (+0xd4 Up,
  // +0x1d W, +0xdc Down, +0x2b S, +0xd7 Left) [R]; arrows count when
  // DAT_00abf6a4 is set, WASD when DAT_00abf674 and 0x61f7f0() are.
  if ((m = /^holdkey\s+(0x[0-9a-f]+|\d+)\s+(\d+)$/i.exec(cmd))) { holdKeys.set(parseInt(m[1]), parseInt(m[2], 10)); hookCamKeys(); return 'holdkey ' + m[1] + ' for ' + m[2] + ' camera updates; arrows ' + ptr(0xabf6a4).readU8() + ' wasd ' + ptr(0xabf674).readU8(); }
  // `wsflag`: log GameWorkspace (DAT_00acfc34) +0xd1, which makes 0x5747b0
  // drop the card event; `wsclear` sets it to 0 (a test only: the game
  // sets it from 0x63aa00 = vfunc +0xc4, as `a window covers the game`,
  // 0x63b1c0) [O: r10].
  // `wsinput`: what the workspace's own input handlers do with an event no
  // window took: OnMouse 0x63ae80, OnScroll 0x63ad50 and the gamepad case of
  // HandleEvent 0x63abc0 all call vfunc +0xc4 = 0x63aa00(taken), which sets
  // d1 = taken || 0x63b1c0() (a stack top exists and GAME_WINDOW is not it)
  // [O exe decompile-all]. So the real OK click does not clear d1: the next
  // mouse move or click on the world does, once GAME_MSG is popped.
  if (cmd === 'wsinput') { const w = ptr(0xacfc34).readPointer(); wsRecompute(w, 0); return 'wsinput d1=' + w.add(0xd1).readU8(); }
  if (cmd === 'wsflag' || cmd === 'wsclear') { const w = ptr(0xacfc34).readPointer(); if (cmd === 'wsclear') w.add(0xd1).writeU8(0); return cmd + ' d1=' + w.add(0xd1).readU8(); }
  if (cmd === 'card') { const ctl = selCtl(); return ctl.isNull() ? 'card: current control is ' + currentControl() : openCard(ctl); }
  // `okbox`: press OK on the shown message box (0x5de200).
  if (cmd === 'okbox') { closeBox(); return 'okbox'; }
  // `kaifix`: the Kingdom Bot's special-site branch (0x673e00 at
  // 0x674016, `CALL [vt+4]` of the placer at KingdomAI+0x18) runs the
  // placer callback 0x4a0b30 without the 0x4a0af0 fill the normal branch
  // does, so it places the last normal pick or reads a null descriptor.
  // This fills the placer first with the branch's own live values, as
  // 0x4a0af0 would: +4 castle (param_1), +8 kingdom+0xf8 (param_2), +0xc
  // the 0x603330 cost, +0x10 the build item (EDI), +0x14 [0xad07d0]. The
  // callback then builds the trade post or temple at the found site with
  // the game's own BuildingUserAction (0x464270) and ApplyUserAction.
  // Then `m2KingdomAI 1`. The hook sits on the 11-byte MOV at 0x67400b,
  // just before the call (same ESP and ECX; Frida cannot hook the 2-byte
  // `CALL EAX` at 0x674016) [O, REA instructions of 0x673e00].
  if (cmd === 'kaifix') {
    if (globalThis.kaiFix) return 'kaifix: already on';
    globalThis.kaiFix = Interceptor.attach(ptr(0x67400b), function () {
      const sp = this.context.esp, pl = this.context.ecx;
      pl.add(4).writePointer(sp.add(0x94).readPointer());
      pl.add(8).writePointer(sp.add(0x98).readPointer().add(0xf8));
      pl.add(0xc).writeFloat(sp.add(0x18).readFloat());
      pl.add(0x10).writePointer(this.context.edi);
      pl.add(0x14).writeU8(ptr(0xad07d0).readU8());
      log.push('kaifix: filled placer, cost ' + sp.add(0x18).readFloat());
    });
    return 'kaifix on';
  }
  // `buildat RAW X Y [K]`: put down building RAW at (X, Y) for kingdom K
  // of the kingdom list (SE_Get(0xacfeec) +0x18; default the player's,
  // index +0x24, as the apply 0x636a30 checks) the way the
  // Kingdom Bot's placer callback 0x4a0b30 and BuildInZoneAction 0x602120
  // do [O, REA instructions and Frida disassembly of
  // 0x4a0b30 and 0x464270]: BuildingUserAction ctor 0x464270 (thiscall;
  // eTag*, Vec3*, the seller (the castle), whose object id u16 +0xa8 becomes +4, and
  // the kingdom's handle from 0x4b16a0), Game::ApplyUserAction (import
  // 0x87c84c), the tag reference the ctor took dropped again (+8 record
  // +0x28) and Game::UserAction's dtor (import 0x87c8b4). The first
  // argument is not an xRaw::eId (a std::string, seen in the game) but an
  // eTag, one pointer to a record counted at +0x28 (0x4a0b30 passes
  // item+0x2c), made by eTag(const char*) (gembase 0x10002560) and freed by
  // ~eTag (0x10002870) [O, Frida in the game]. For a trade post use a
  // place_tradepost marker's position (`places` lists them).
  if ((m = /^buildat\s+(\S+)\s+(-?[\d.]+)\s+(-?[\d.]+)(?:\s+(\d+))?$/.exec(cmd))) {
    let stage = 'tag', seller = null;
    try {
      const gb = Process.getModuleByName('gembase.dll').base.sub(0x10000000);
      const id = Memory.alloc(16);
      new NativeFunction(gb.add(0x10002560), 'pointer', ['pointer', 'pointer'], 'thiscall', { exceptions: 'propagate' })(id, Memory.allocUtf8String(m[1]));
      stage = 'kingdom';
      const ks = seGet(ptr(0xacfeec)); const ki = m[4] !== undefined ? parseInt(m[4], 10) : ks.add(0x24).readS32(); const k = ks.add(0x18).readPointer().add(4 * ki).readPointer();
      const h = Memory.alloc(4);
      new NativeFunction(ptr(0x4b16a0), 'pointer', ['pointer', 'pointer'], 'thiscall', { exceptions: 'propagate' })(k, h);
      stage = 'ctor';
      const pos = Memory.alloc(12); pos.writeFloat(parseFloat(m[2])); pos.add(4).writeFloat(parseFloat(m[3])); pos.add(8).writeFloat(0);
      // The seller is the castle, as BuildInZoneAction (0x622200) builds a
      // trade post on its site; the apply 0x636a30 finds it by its object id
      // (+0xa8, xEntity::Find 0x87df30) and asks its EntitySeller for the
      // commodity (0x58a9f0; ECommodityNotFound while the castle's list
      // hides it, e.g. a trade post before its market_1 prerequisite) [O].
      seller = castle();
      stage = 'ctor';
      const act = Memory.alloc(0x40);
      new NativeFunction(ptr(0x464270), 'pointer', ['pointer', 'pointer', 'pointer', 'pointer', 'pointer'], 'thiscall', { exceptions: 'propagate' })(act, id, pos, seller, h);
      stage = 'apply';
      new NativeFunction(ptr(0x87c84c).readPointer(), 'void', ['pointer'], 'mscdecl', { exceptions: 'propagate' })(act);
      stage = 'release';
      const raw = act.add(8).readPointer(); raw.add(0x28).writeS32(raw.add(0x28).readS32() - 1);
      new NativeFunction(ptr(0x87c8b4).readPointer(), 'void', ['pointer'], 'thiscall', { exceptions: 'propagate' })(act);
      new NativeFunction(gb.add(0x10002870), 'void', ['pointer'], 'thiscall', { exceptions: 'propagate' })(id);
      return 'buildat ' + m[1] + ' at ' + m[2] + ',' + m[3] + ' kingdom ' + ki + ' seller ' + nameOf(seller) + ' ' + seller.add(0xa8).readU16() + ' (handle ' + h.readU32() + ')';
    } catch (e) { return 'buildat failed at ' + stage + (seller ? ' (seller ' + nameOf(seller) + ')' : '') + ': ' + e; }
  }
  // `flagat fear|explore X Y [REWARD]`: put down the player's fear or explore
  // flag at (X, Y) the way the Kingdom Bot's explore step 0x6726d0 does [O,
  // REA decompile-all 0x6726d0, 0x595710, 0x5950c0]: the action ctor
  // (thiscall; Vec3*, the kingdom's descriptor at kingdom +0xf8) is
  // SetFearFlagAction 0x5950c0 or SetExploreFlagAction 0x595710, which copy
  // the reward from kingdom +0x4053c + 4 * type (fear 2, explore 3; REWARD
  // writes it first), then Game::ApplyUserAction, the descriptor's record
  // reference (+0x18, count +0x28) dropped and Game::UserAction's dtor.
  // `flagat ... rel DX DY [REWARD]`: at the castle's position plus (DX, DY).
  if ((m = /^flagat\s+(fear|explore)\s+rel\s+(-?[\d.]+)\s+(-?[\d.]+)(?:\s+([\d.]+))?$/.exec(cmd))) {
    try { const c = castle(); cmd = 'flagat ' + m[1] + ' ' + (c.add(0x54).readFloat() + parseFloat(m[2])) + ' ' + (c.add(0x58).readFloat() + parseFloat(m[3])) + (m[4] !== undefined ? ' ' + m[4] : ''); } catch (e) { return 'flagat rel: no castle: ' + e; }
  }
  if ((m = /^flagat\s+(fear|explore)\s+(-?[\d.]+)\s+(-?[\d.]+)(?:\s+([\d.]+))?$/.exec(cmd))) {
    let stage = 'kingdom';
    try {
      const ks = seGet(ptr(0xacfeec)); const k = ks.add(0x18).readPointer().add(4 * ks.add(0x24).readS32()).readPointer();
      const type = m[1] === 'fear' ? 2 : 3;
      if (m[4] !== undefined) k.add(0x4053c + 4 * type).writeFloat(parseFloat(m[4]));
      const pos = Memory.alloc(12); pos.writeFloat(parseFloat(m[2])); pos.add(4).writeFloat(parseFloat(m[3])); pos.add(8).writeFloat(0);
      stage = 'ctor';
      const act = Memory.alloc(0x40);
      new NativeFunction(ptr(type === 2 ? 0x5950c0 : 0x595710), 'pointer', ['pointer', 'pointer', 'pointer'], 'thiscall', { exceptions: 'propagate' })(act, pos, k.add(0xf8));
      stage = 'apply';
      new NativeFunction(ptr(0x87c84c).readPointer(), 'void', ['pointer'], 'mscdecl', { exceptions: 'propagate' })(act);
      stage = 'release';
      const rec = act.add(0x18).readPointer(); rec.add(0x28).writeS32(rec.add(0x28).readS32() - 1);
      new NativeFunction(ptr(0x87c8b4).readPointer(), 'void', ['pointer'], 'thiscall', { exceptions: 'propagate' })(act);
      return 'flagat ' + m[1] + ' at ' + m[2] + ',' + m[3] + ' reward ' + k.add(0x4053c + 4 * type).readFloat();
    } catch (e) { return 'flagat failed at ' + stage + ': ' + e; }
  }
  // `upgrade NAME`: start the next upgrade of every building whose name
  // holds NAME (the castle too), the way the Kingdom Bot does it (0x6732f0)
  // and the helper 0x464490 [O, REA decompile-all]: MakeUpgradeAction ctor
  // 0x635a70 (thiscall, one argument: the building; it keeps the
  // building's object id +0xa8 at +4 and its kingdom descriptor at +0x10,
  // whose record +0x14 it counts at +0x28), Game::ApplyUserAction (import
  // 0x87c84c; the apply 0x635bd0 finds the building again by its id and,
  // unless the extender at index [0xa0ebec] (0x4131a0) has +0x74 set, runs
  // GotoNextUpgrade 0x53bcf0 on the Upgrades extender (index [0xa0ebf4],
  // 0x413300), which pays and raises level +0x208 when 0x53bc70 answers 0
  // (1: no slot left, 5 and others: a prerequisite), the descriptor
  // reference dropped and UserAction's dtor (import 0x87c8b4). The ctor
  // takes `this` in ECX and the building at [ESP+4], returns `this` and
  // ends in RET 4 [O, REA read_function_instructions 0x635a70]. Prints the Upgrades
  // level (+0x208) before and after.
  if ((m = /^upgrade\s+(\S+)$/.exec(cmd))) {
    const ctor = new NativeFunction(ptr(0x635a70), 'pointer', ['pointer', 'pointer'], 'thiscall', { exceptions: 'propagate' });
    const apply = new NativeFunction(ptr(0x87c84c).readPointer(), 'void', ['pointer'], 'mscdecl', { exceptions: 'propagate' });
    const dtor = new NativeFunction(ptr(0x87c8b4).readPointer(), 'void', ['pointer'], 'thiscall', { exceptions: 'propagate' });
    const lvl = (e) => { const u = (ptr(0xa0ebf8).readU8() & 1) ? ext(e, 0xa0ebf4) : ptr(0); return u.isNull() ? '-' : u.add(0x208).readU32(); };
    const bl = seGet(ptr(0xacad98)); const r = [];
    for (let p = bl.add(0x38).readPointer(), end = bl.add(0x3c).readPointer(); p.compare(end) < 0; p = p.add(4)) {
      const e = p.readPointer(); if (e.isNull() || (nameOf(e) || '').indexOf(m[1]) < 0) continue;
      const before = lvl(e); let stage = 'ctor';
      try {
        const act = Memory.alloc(0x40);
        ctor(act, e); stage = 'apply';
        apply(act); stage = 'release';
        const kd = act.add(0x14).readPointer(); kd.add(0x28).writeS32(kd.add(0x28).readS32() - 1);
        dtor(act);
        r.push(nameOf(e) + ' ' + e.add(0xa8).readU16() + ' level ' + before + ' -> ' + lvl(e));
      } catch (x) { r.push(nameOf(e) + ' failed at ' + stage + ': ' + x); }
    }
    return 'upgrade: ' + (r.length ? r.join(', ') : 'no building holds ' + m[1]);
  }
  // `bldinfo NAME`: health, max health and Upgrades level of every building
  // whose name holds NAME, changing nothing (a site stands below its max).
  if ((m = /^bldinfo\s+(\S+)$/.exec(cmd))) {
    const bl = seGet(ptr(0xacad98)); const r = [];
    for (let p = bl.add(0x38).readPointer(), end = bl.add(0x3c).readPointer(); p.compare(end) < 0; p = p.add(4)) {
      const e = p.readPointer(); if (e.isNull() || (nameOf(e) || '').indexOf(m[1]) < 0) continue;
      const h = ext(e, HEALTH); const u = (ptr(0xa0ebf8).readU8() & 1) ? ext(e, 0xa0ebf4) : ptr(0);
      r.push(nameOf(e) + ' ' + e.add(0xa8).readU16() + ' at ' + [e.add(0x54).readFloat().toFixed(2), e.add(0x58).readFloat().toFixed(2)] +
        (h.isNull() ? '' : ' hp ' + h.add(0x1c).readFloat().toFixed(1) + ' of ' + h.add(0x24).readFloat()) + ' level ' + (u.isNull() ? '-' : u.add(0x208).readU32()));
    }
    return 'bldinfo: ' + r.join('; ');
  }
  // `spawnat RAW KINGDOM N X Y`: m2SpawnCrowd at a chosen point. The
  // console's SpawnCrowdUserAction ctor 0x560610 (thiscall: std::string*
  // raw, std::string* kingdom name, count; both strings copied by the
  // std::string copy ctor import 0x87c584; RET 0xC [O, REA
  // read_function_instructions 0x560610])
  // puts the point under the cursor (ScreenToWorld) at +0x3c..+0x44; it is
  // overwritten before Game::ApplyUserAction, whose apply 0x5622c0 spawns
  // there (the ground height from LandAltitude; with N > 1 each one is
  // moved by two synced draws, so use N = 1 to leave the generator alone)
  // [O, REA decompile-all]. The two strings are left (a small leak). For
  // 12_trade_posts: `spawnat hero_warrior player_kingdom 1 75.88 -72.61`
  // puts a player unit in zone `nearport` (circle r 20), which wins quest
  // visitport and launches supportcaravan.
  if ((m = /^spawnat\s+(\S+)\s+(\S+)\s+(\d+)\s+(-?[\d.]+)\s+(-?[\d.]+)$/.exec(cmd))) {
    let stage = 'ctor';
    try {
      const raw = Memory.alloc(0x1c), kn = Memory.alloc(0x1c);
      strCtor(raw, Memory.allocUtf8String(m[1])); strCtor(kn, Memory.allocUtf8String(m[2]));
      const act = Memory.alloc(0x60);
      new NativeFunction(ptr(0x560610), 'pointer', ['pointer', 'pointer', 'pointer', 'int'], 'thiscall', { exceptions: 'propagate' })(act, raw, kn, parseInt(m[3], 10));
      act.add(0x3c).writeFloat(parseFloat(m[4])); act.add(0x40).writeFloat(parseFloat(m[5])); act.add(0x44).writeFloat(0);
      stage = 'apply';
      new NativeFunction(ptr(0x87c84c).readPointer(), 'void', ['pointer'], 'mscdecl', { exceptions: 'propagate' })(act);
      stage = 'dtor';
      new NativeFunction(ptr(0x87c8b4).readPointer(), 'void', ['pointer'], 'thiscall', { exceptions: 'propagate' })(act);
      return 'spawnat ' + m[1] + ' x' + m[3] + ' for ' + m[2] + ' at ' + m[4] + ',' + m[5];
    } catch (e) { return 'spawnat failed at ' + stage + ': ' + e; }
  }
  // `places [PREFIX]`: every entity whose name starts with PREFIX
  // (default place_) and its position, by xEntity::Find (import 0x87df30)
  // over every u16 object id.
  if ((m = /^places(?:\s+(\S+))?$/.exec(cmd))) {
    const find = new NativeFunction(ptr(0x87df30).readPointer(), 'pointer', ['pointer'], 'mscdecl', { exceptions: 'propagate' });
    const oid = Memory.alloc(4); const r = [];
    for (let i = 1; i < 0xffff; i++) {
      oid.writeU16(i); const e = find(oid); if (e.isNull()) continue;
      const nm = nameOf(e) || ''; if (nm.indexOf(m[1] || 'place_') !== 0) continue;
      r.push(nm + ' ' + i + ' ' + [e.add(0x54).readFloat().toFixed(2), e.add(0x58).readFloat().toFixed(2)].join(','));
    }
    return 'places: ' + r.join('; ');
  }
  // `selbld NAME X Y`: select the living building whose name holds NAME
  // nearest to (X, Y) in the buildings list (0xacad98 +0x38..+0x3c, as
  // `bldinfo` reads it), the way `selcastle` selects the castle; map
  // positions are the port's, so both pick the same building.
  if ((m = /^selbld\s+(\S+)\s+(-?[\d.]+)\s+(-?[\d.]+)$/.exec(cmd))) {
    // (Infinity reads as NaN in this runtime [O, round 12].)
    const bl = seGet(ptr(0xacad98)); const x = parseFloat(m[2]), y = parseFloat(m[3]); let best = null; let bd = 1e30;
    for (let p = bl.add(0x38).readPointer(), end = bl.add(0x3c).readPointer(); p.compare(end) < 0; p = p.add(4)) {
      const e = p.readPointer(); if (e.isNull() || (nameOf(e) || '').indexOf(m[1]) < 0) continue;
      const h = ext(e, HEALTH); if (h.isNull() || h.add(0x1c).readFloat() <= 0) continue;
      const d = (e.add(0x54).readFloat() - x) ** 2 + (e.add(0x58).readFloat() - y) ** 2; if (d < bd) { bd = d; best = e; }
    }
    if (!best) return 'selbld: no living ' + m[1];
    const ctl = selCtl(); if (ctl.isNull()) return 'selbld: current control is ' + currentControl();
    select(ctl, best);
    return 'selected ' + nameOf(best) + ' ' + best.add(0xa8).readU16() + ' at ' + [best.add(0x54).readFloat().toFixed(1), best.add(0x58).readFloat().toFixed(1)] + '; ' + openCard(ctl);
  }
  // `selcastle`: select the castle (opens its build menu).
  if (cmd === 'selcastle') {
    const ctl = selCtl(); const c = castle();
    if (ctl.isNull()) return 'selcastle: current control is ' + currentControl();
    select(ctl, c); return 'selected castle ' + nameOf(c) + '; ' + openCard(ctl);
  }
  if ((m = /^castlehp\s+([\d.]+)$/.exec(cmd))) {
    const c = castle(); const h = ext(c, HEALTH);
    const max = h.add(0x24).readFloat(); setHp(h, max * parseFloat(m[1]), 1);
    return 'castle ' + nameOf(c) + ' hp ' + h.add(0x1c).readFloat() + ' of ' + max;
  }
  // `unithp NAME FRAC`: every living unit whose name holds NAME to FRAC of
  // its maximum health (0 kills it), through the same setter as castlehp.
  if ((m = /^unithp\s+(\S+)\s+([\d.]+)$/.exec(cmd))) {
    const r = [];
    for (const e of living(m[1])) { const h = ext(e, HEALTH); if (h.isNull()) continue; setHp(h, h.add(0x24).readFloat() * parseFloat(m[2]), 1); r.push(nameOf(e)); }
    return 'unithp: ' + r.join(', ');
  }
  // `bldhp NAME FRAC`: every building in the scene building list
  // (SE_Get(0xacad98) +0x38..+0x3c, as 0x416a30 walks it) whose name holds
  // NAME to FRAC of its maximum health (0 destroys it).
  if ((m = /^bldhp\s+(\S+)\s+([\d.]+)$/.exec(cmd))) {
    const bl = seGet(ptr(0xacad98)); const r = [];
    for (let p = bl.add(0x38).readPointer(), end = bl.add(0x3c).readPointer(); p.compare(end) < 0; p = p.add(4)) {
      const e = p.readPointer(); if (e.isNull() || (nameOf(e) || '').indexOf(m[1]) < 0) continue;
      const h = ext(e, HEALTH); if (h.isNull() || h.add(0x1c).readFloat() <= 0) continue;
      setHp(h, h.add(0x24).readFloat() * parseFloat(m[2]), 1); r.push(nameOf(e) + ' ' + [e.add(0x54).readFloat().toFixed(2), e.add(0x58).readFloat().toFixed(2)]);
    }
    return 'bldhp: ' + r.join(', ');
  }
  if ((m = /^exp\s+(\S+)\s+([\d.]+)$/.exec(cmd))) {
    const r = [];
    for (const e of living(m[1])) { const l = ext(e, LEVEL); if (l.isNull()) continue; addExp(l, parseFloat(m[2])); r.push(nameOf(e) + ' lvl ' + l.add(0x1c).readS32()); }
    return 'exp: ' + r.join(', ');
  }
  // `explore X Y R`: M2Fogmap::Explore (0x4d14a0, thiscall on kingdom +0x104,
  // args Vec3*, f32 radius, as 0x59cae0 calls it) for every kingdom in the
  // kingdom list (SE_Get(0xacfeec) +0x18..+0x1c), so a far area can be
  // looked at without walking there.
  if ((m = /^explore\s+(-?[\d.]+)\s+(-?[\d.]+)\s+([\d.]+)$/.exec(cmd))) {
    const v = Memory.alloc(12); v.writeFloat(parseFloat(m[1])); v.add(4).writeFloat(parseFloat(m[2])); v.add(8).writeFloat(0);
    const ks = seGet(ptr(0xacfeec)); let k = ks.add(0x18).readPointer(); const end = ks.add(0x1c).readPointer(); let n = 0;
    for (; k.compare(end) < 0; k = k.add(4), n++) explore(k.readPointer().add(0x104), v, parseFloat(m[3]));
    return 'explored ' + n + ' kingdoms at ' + m[1] + ',' + m[2];
  }
  // `fogrestore`: 0x59bec0, the load path that rebuilds the shown fog map
  // from the player's explored cells (0x4d12a0, then
  // xFog::ForceRestoreFogmapFromSystemMemory), so `explore` shows on screen.
  if (cmd === 'fogrestore') { fogRestore(); return 'fog map restored'; }
  // `clock`: the game clock (eQuantControl +0x40, ms) and the castle's health.
  if (cmd === 'clock') {
    const c = castle(); const h = ext(c, HEALTH);
    return 'clock ' + (quants ? quants.add(0x40).readU32() : -1) + ' castle ' + h.add(0x1c).readFloat().toFixed(3) + ' of ' + h.add(0x24).readFloat();
  }
  // `control`: the RTTI name of the current scene control.
  if (cmd === 'control') return 'control ' + currentControl();
  if (cmd === 'cam') {
    if (!camExp) return 'cam: no cameraPerspective export';
    const c = camExp.address.readPointer(); // PAVeCamera: a pointer to the camera
    const f = (o) => c.add(o).readFloat().toFixed(4);
    return 'cam ' + camExp.name + ' pitch ' + f(0xc) + ' yaw ' + f(0x10) + ' fov ' + f(0x14) + ' dist ' + f(0x18) + ' target ' + [f(0x2c), f(0x30), f(0x34)] + ' eye ' + [f(0x3c), f(0x40), f(0x44)];
  }
  return undefined;
}
// Console output (xConsole::eWriter::Add) while a command runs.
let running = false, out = '';
Interceptor.attach(Process.getModuleByName('base.dll').getExportByName('?Add@eWriter@xConsole@@IAEXPBD@Z'), { onEnter(a) { if (running) { try { out += a[0].readCString(); } catch (e) {} } } });
let mainTid = -1, frames = 0, i = 0;
Interceptor.attach(scn.getExportByName('?DeltaQuants@eQuantControl@xScene@@QAEXH@Z'), { onEnter() { mainTid = this.threadId; quants = this.context.ecx; } });
// Runs from a replacement of GetMessageA, not an attach callback: the game
// raises and handles exceptions inside these calls, and one crossing
// Frida's attach frames crashes the game.
const gm = Process.getModuleByName('user32.dll').getExportByName('GetMessageA');
const gmOrig = new NativeFunction(gm, 'int', ['pointer', 'pointer', 'uint', 'uint'], 'stdcall');
Interceptor.replace(gm, new NativeCallback(function (msg, hwnd, lo, hi) {
  if (i >= COMMANDS.length || this.threadId !== mainTid || ++frames < 5) return gmOrig(msg, hwnd, lo, hi);
  const cmd = COMMANDS[i++]; frames = 0;
  // `wait N` holds the next command back N more frames.
  const w = /^wait\s+(\d+)$/.exec(cmd);
  if (w) { frames = 5 - parseInt(w[1], 10); log.push('waiting ' + w[1]); return gmOrig(msg, hwnd, lo, hi); }
  let c2 = cmd;
  const g = /^gui\s+(\S+)$/.exec(cmd);
  // `camto NAME [i [dx dy]]`: m2MoveCamera (event 0x6ad0ee with a Vec3,
  // 0x55dc60) to the i-th living unit whose def name holds NAME, shifted by
  // dx, dy (to keep the unit clear of an open message box).
  const ct = /^camto\s+(\S+)(?:\s+(\d+))?(?:\s+(-?[\d.]+)\s+(-?[\d.]+))?$/.exec(cmd);
  if (g) c2 = 'm2ExecuteGUIAction "' + g[1] + '"';
  else if (ct) {
    const e = living(ct[1])[parseInt(ct[2] || '0', 10)];
    if (!e) { log.push(cmd + ': none'); return gmOrig(msg, hwnd, lo, hi); }
    const d = [parseFloat(ct[3] || '0'), parseFloat(ct[4] || '0'), 0];
    c2 = 'm2MoveCamera ' + [0x54, 0x58, 0x5c].map((o, j) => (e.add(o).readFloat() + d[j]).toFixed(2)).join(' ');
  }
  else {
    try { const r = special(cmd); if (r !== undefined) { log.push(r); return gmOrig(msg, hwnd, lo, hi); } } catch (e) { log.push(cmd + ' threw ' + e); return gmOrig(msg, hwnd, lo, hi); }
  }
  running = true; out = '';
  try { const s = Memory.alloc(64); strCtor(s, Memory.allocUtf8String(c2)); exec(s, ptr(0)); log.push('ran ' + c2 + (out ? ': ' + out : '')); } catch (e) { log.push(cmd + ' threw ' + e); }
  running = false;
  return gmOrig(msg, hwnd, lo, hi);
}, 'int', ['pointer', 'pointer', 'uint', 'uint'], 'stdcall'));
const f = new File((Process.getTmpDir ? Process.getTmpDir() : '.') + '/m2oracle-' + Process.id + '-exec.log', 'a');
setInterval(() => { if (log.length) { f.write(log.splice(0).join('\n') + '\n'); f.flush(); } }, 1000);
