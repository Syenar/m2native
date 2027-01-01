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
// The window on top of the window stack (*(*(DAT_00b43ce8+0x1c)+0x44),
// read by 0x787b10) with its RTTI class name and its name (+8).
function topWin() {
  const top = ptr(0xb43ce8).add(0x1c).readPointer().add(0x44).readPointer();
  let cls = null; try { cls = top.readPointer().sub(4).readPointer().add(12).readPointer().add(8).readCString(); } catch (e) {}
  return { top, cls, name: stdString(top.add(8)) };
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
const itemOf = new NativeFunction(ptr(0x43d120), 'void', ['pointer', 'pointer'], 'mscdecl', { exceptions: 'propagate' });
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
const upKeys = new Set();
function hookCamKeys() {
  if (camHooked) return; camHooked = true;
  // A key whose frames ran out is written up again: with background.js
  // dropping DirectInput reads nothing else clears the state byte.
  Interceptor.attach(ptr(0x4cb950), { onEnter(a) { if (a[0].isNull()) return; for (const k of upKeys) a[0].add(0xc + k).writeU8(0); upKeys.clear(); for (const [k, n] of holdKeys) { a[0].add(0xc + k).writeU8(0x80); if (n <= 1) { holdKeys.delete(k); upKeys.add(k); } else holdKeys.set(k, n - 1); } } });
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
    // The selection item 0x43d120 builds for it (what 0x574f40 checks):
    // +4 type (0x10, 1, 0x80 refused, 0x100, 2, 4), +8 flag byte (0 = not
    // added to the list) [O, REA 0x43d120/0x574f40].
    let item = '';
    try { const it = Memory.alloc(16); itemOf(it, e); item = ' item type 0x' + it.add(4).readU32().toString(16) + ' flag ' + it.add(8).readU8(); } catch (x) { item = ' item ?' + x; }
    select(ctl, e); return 'selected ' + nameOf(e) + ' ' + e + item + '; ' + openCard(ctl);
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
  if (cmd === 'topwin') { const t = topWin(); return 'topwin ' + t.top + ' ' + t.cls + ' ' + t.name; }
  // `win` / `lose`: what the mission-script atom Win_Mission does without
  // kingdom arguments (eAtom_Win_Mission Execute 0x6e0a70): an
  // AfterMatchUserAction (ctor 0x5a3310, thiscall: client id from
  // Multiplayer::MySessionClientID (import 0x87c784), flag 0; the lose
  // path 0x6e0e76 passes 1) applied with Game::ApplyUserAction (import
  // 0x87c84c), then UserAction's dtor (import 0x87c8b4) [O, REA
  // instructions]. The console cannot run the atom.
  if (cmd === 'win' || cmd === 'lose') {
    const imp = (a) => ptr(a).readPointer();
    const id = new NativeFunction(imp(0x87c784), 'uint32', [], 'mscdecl')();
    const buf = Memory.alloc(0x40);
    new NativeFunction(ptr(0x5a3310), 'pointer', ['pointer', 'uint32', 'uint32'], 'thiscall')(buf, id, cmd === 'lose' ? 1 : 0);
    new NativeFunction(imp(0x87c84c), 'void', ['pointer'], 'mscdecl', { exceptions: 'propagate' })(buf);
    new NativeFunction(imp(0x87c8b4), 'void', ['pointer'], 'thiscall')(buf);
    return cmd + ': applied AfterMatchUserAction(' + id + ')';
  }
  // The campaign map (StrategicMapWindow "CAMPAIGN_MAP") keeps its level
  // nodes in two lists, count +0x94 / items +0x98 and count +0x17c / items
  // +0x180; a node's name is the char* +0x10 with its length at +0x14
  // (0x604890 / 0x6049e0 [O, REA decompile]). `maplist` prints them.
  // `mapselect NAME`: what picking a mission on the map does, 0x604700
  // (thiscall, the node): CampaignsManager::SetCurrentMission 0x6064a0 with
  // the node's name and the map's eLocation +0x3c set from its folder; the
  // aftermath (0x62d010) reads that current mission back, so a level
  // loaded without it (the first lords run) has none. `mapstart NAME`:
  // 0x604890 (thiscall, std::string*), the same and then 0x6ddd16 with the
  // eLocation, as the briefing's start 0x62c600 sends it.
  if (cmd === 'maplist' || /^map(select|start)\s/.test(cmd)) {
    const t = topWin();
    if (!t.cls || t.cls.indexOf('StrategicMapWindow') < 0) return cmd + ': top window is ' + t.cls;
    const nodes = [];
    for (const [c, it] of [[0x94, 0x98], [0x17c, 0x180]]) {
      const n = t.top.add(c).readS32();
      for (let k = 0; k < n && k < 64; k++) { const node = t.top.add(it + 4 * k).readPointer(); nodes.push([node, node.add(0x10).readPointer().readUtf8String(node.add(0x14).readU32())]); }
    }
    if (cmd === 'maplist') return 'maplist ' + nodes.map((x) => x[1]).join(' ');
    const [, how, want] = /^map(select|start)\s+(\S+)$/.exec(cmd);
    if (how === 'start') { const s = Memory.alloc(64); strCtor(s, Memory.allocUtf8String(want)); new NativeFunction(ptr(0x604890), 'void', ['pointer', 'pointer'], 'thiscall', { exceptions: 'propagate' })(t.top, s); return 'mapstart ' + want; }
    const hit = nodes.find((x) => x[1] === want);
    if (!hit) return 'mapselect ' + want + ': not on the map (' + nodes.map((x) => x[1]).join(' ') + ')';
    new NativeFunction(ptr(0x604700), 'void', ['pointer', 'pointer'], 'thiscall', { exceptions: 'propagate' })(t.top, hit[0]);
    return 'mapselect ' + want + ' node ' + hit[0];
  }
  // `mapbutton NAME`: what clicking the campaign map's mission button does.
  // The button's click action OpenSelectedCampaignMissionBriefingAction
  // (vtable 0x8a6a20, Execute 0x604b30: thiscall, 3 args, the third the
  // calling control) reads the control's "tag" property (0x63f580: the
  // property table +0x1720 by the id of "tag", std::string at +0x10, or the
  // style's when +0x16ef is set) and passes it to the map window's 0x604890
  // [O, REA]. Through m2ExecuteGUIAction there is no control, hence the
  // fault at 0x16ef. Here the control is the map window's descendant whose
  // tag is NAME, found by walking the children (+0x60/+0x64).
  // `mapbutton NAME [ROOT]`: ROOT (a control address from a dump, e.g. the
  // CAMPAIGN_MAP panel) when the top window object is not a control; a
  // ROOT that is itself the button is used as is when NAME is `@`.
  if ((m = /^mapbutton\s+(\S+)(?:\s+(0x[0-9a-f]+))?$/.exec(cmd))) {
    const t = m[2] ? { top: ptr(m[2]) } : topWin();
    const ts = Memory.alloc(0x20); strCtor(ts, Memory.allocUtf8String('tag'));
    const tagId = new NativeFunction(ptr(0x77bff0), 'int', ['pointer', 'pointer'], 'thiscall', { exceptions: 'propagate' })(ptr(0xb43c44), ts);
    const tagOf = (o) => { try { const tb = o.add(0x1720).readPointer(); if (tb.isNull()) return null; const po = tb.add(4 * tagId).readPointer(); return po.isNull() ? null : stdString(po.add(0x10)); } catch (e) { return null; } };
    const q = [t.top]; const seen = new Set(); let hit = m[1] === '@' ? t.top : null, n = 0, tags = [];
    while (q.length && !hit && n < 5000) {
      const o = q.shift(); if (seen.has(o.toString())) continue; seen.add(o.toString()); n++;
      const tg = tagOf(o); if (tg && tags.length < 40) tags.push(stdString(o.add(4)) + '=' + tg);
      if (tg === m[1]) { hit = o; break; }
      try { const b = o.add(0x60).readPointer(), e = o.add(0x64).readPointer(); const k = e.sub(b).toInt32() >> 2; if (!b.isNull() && k > 0 && k < 3000) for (let j = 0; j < k; j++) q.push(b.add(4 * j).readPointer()); } catch (e) {}
    }
    if (!hit) return 'mapbutton ' + m[1] + ': no control with that tag among ' + n + ' (' + tags.join(' ') + ')';
    new NativeFunction(ptr(0x604b30), 'void', ['pointer', 'pointer', 'pointer', 'pointer'], 'thiscall', { exceptions: 'propagate' })(ptr(0), ptr(0), ptr(0), hit);
    return 'mapbutton ' + m[1] + ': ran 0x604b30 with ' + stdString(hit.add(4)) + ' tag=' + tagOf(hit) + ' ' + hit + '; top now ' + topWin().cls;
  }
  // `herox NAME`: each living unit whose name holds NAME with its position
  // and the extender 0x415590 returns (the one 0x43d120 reads +0x20 of for
  // own units: its byte 0 there makes the card list take the unit).
  // `cardpage N`: what a page button does after its checks: 0x5d96f0
  // (thiscall on the EntityCard, the page) sets +0x3c, the card_*_visible
  // aliases (each only when the page exists, +0x40+N) and tab_title from
  // the table 0x9be050 [O, REA].
  if ((m = /^cardpage\s+(\d)$/.exec(cmd))) {
    const c = new NativeFunction(ptr(0x628860), 'pointer', [], 'mscdecl', { exceptions: 'propagate' })().add(0xa4).readPointer();
    new NativeFunction(ptr(0x5d96f0), 'void', ['pointer', 'int'], 'thiscall', { exceptions: 'propagate' })(c, parseInt(m[1], 10));
    return 'cardpage ' + m[1] + ' -> page ' + c.add(0x3c).readS32();
  }
  // `speed TEXT`: the speed counter's listener, GameSpeedSwitcher (at
  // GameWindow +0xb0, vtable 0x8a9378) slot 1 = 0x5cb920 (thiscall, the
  // counter's value as a std::string, "2x"): below 1e-5 it pauses (+5 =
  // 1, BeginPause), else clears +5, ends its pause unless the user pause
  // +4 is set and BeginSpeed(v) [O, REA]. `pausetoggle`: the pause
  // button's ToggleGamePauseAction execute 0x5cb440 (thiscall, 4 args, none read; not
  // in MP, not while +5): flips +4 [O, REA]. Both print +4/+5 and the game
  // clock (eQuantControl +0x40) so two reads a few seconds apart give the
  // rate.
  if ((m = /^speed\s+(\S+)$/.exec(cmd)) || cmd === 'pausetoggle' || cmd === 'speedx') {
    const g = new NativeFunction(ptr(0x620cc0), 'pointer', [], 'mscdecl', { exceptions: 'propagate' })();
    const sw = g.add(0xb0).readPointer();
    if (m) { const s = Memory.alloc(0x20); strCtor(s, Memory.allocUtf8String(m[1])); new NativeFunction(ptr(0x5cb920), 'void', ['pointer', 'pointer', 'pointer'], 'thiscall', { exceptions: 'propagate' })(sw, s, ptr(0)); } // RET 8: a 2nd arg, unread
    else if (cmd === 'pausetoggle') new NativeFunction(ptr(0x5cb440), 'void', ['pointer', 'pointer', 'pointer', 'pointer', 'pointer'], 'thiscall', { exceptions: 'propagate' })(ptr(0), ptr(0), ptr(0), ptr(0), ptr(0)); // RET 0x10
    return cmd + ' user=' + sw.add(4).readU8() + ' zero=' + sw.add(5).readU8() + ' script=' + sw.add(8).readFloat() + ' ' + special('clock');
  }
  // `enthint NAME`: the entity hint over the first living unit whose name
  // holds NAME, else the first building of the scene building list
  // (0xacad98) whose name does: HintPanel 0x5c4dd0 (thiscall on the
  // HintPanel, GameWindow +0x98; the entity, 1 = take the entity
  // pre/hold times +0x138/+0x13c, 0 = no "only if known" test) as the
  // game's hover over an entity does [O, REA decompile-all 0x5c4dd0; the
  // second argument read as the timing pick, gaps.md hint row]. Dump
  // PANEL_hint a few frames later.
  if ((m = /^enthint\s+(\S+)$/.exec(cmd))) {
    let e = living(m[1])[0] || null;
    if (!e) {
      const bl = seGet(ptr(0xacad98));
      for (let p = bl.add(0x38).readPointer(), end = bl.add(0x3c).readPointer(); p.compare(end) < 0 && !e; p = p.add(4)) {
        const b = p.readPointer(); if (!b.isNull() && (nameOf(b) || '').indexOf(m[1]) >= 0) e = b;
      }
    }
    if (!e) return 'enthint: no ' + m[1];
    const g = new NativeFunction(ptr(0x620cc0), 'pointer', [], 'mscdecl', { exceptions: 'propagate' })();
    try {
      new NativeFunction(ptr(0x5c4dd0), 'void', ['pointer', 'pointer', 'uint32', 'uint32'], 'thiscall', { exceptions: 'propagate' })(g.add(0x98).readPointer(), e, 1, 0);
    } catch (x) { return 'enthint failed: ' + x; }
    return 'enthint ' + nameOf(e) + ' ' + e.add(0xa8).readU16();
  }
  // `hintpanel 0xCTL`: HintPanel::ShowInterfaceHint 0x5c5010 (thiscall on
  // the HintPanel, GameWindow +0x98; the sender control, whose `tag`
  // 0x5c4ad0 parses) as hovering the control does [O, REA]; take CTL
  // from a gtree dump (`a`) and dump PANEL_hint a few frames later.
  if ((m = /^hintpanel\s+(0x[0-9a-f]+)$/i.exec(cmd))) {
    const g = new NativeFunction(ptr(0x620cc0), 'pointer', [], 'mscdecl', { exceptions: 'propagate' })();
    new NativeFunction(ptr(0x5c5010), 'void', ['pointer', 'pointer'], 'thiscall', { exceptions: 'propagate' })(g.add(0x98).readPointer(), ptr(m[1]));
    return 'hintpanel ' + m[1] + ' ' + stdString(ptr(m[1]).add(4));
  }
  // `hintrect 0xHW 0xCTL TEXT`: where the tool tip for TEXT over CTL goes.
  // GUI::HintWindow::OnMouseEnter (0x7ecfd0, thiscall `this` = HW, the
  // HintWindow sub-object whose +0x28 is the enabled flag; HW - 0x24 is
  // its window base, both listed as HintWindow@GUI roots in a gtree dump)
  // finds the HINT layout panel with 0x77a720(HW - 0x24) and calls 0x7ee6a0
  // (thiscall on HW + 0x14, which receives the screen size; RET 0x10: out
  // {x, y, w, h}, the text std::string, the HINT panel, the hovered
  // control): 0x7ede10 wraps the text at a third of the screen width in
  // HINT's hint_text font, 0x7bcb50 reads CTL's rect, 0x7edbe0 places the
  // tip; OnMouseEnter then writes out to HINT's left/top/width/height
  // [O, REA assembly 0x7ed374..0x7ed513]. Here `this` is a scratch buffer.
  // `hinthover 0xHW 0xCTL`: OnMouseEnter itself (RET 4), as the hover
  // does: CTL's own hint text, HINT shown and placed; dump HINT after it.
  if ((m = /^hintrect\s+(0x[0-9a-f]+)\s+(0x[0-9a-f]+)\s+(.+)$/i.exec(cmd))) {
    const hw = ptr(m[1]);
    const hint = new NativeFunction(ptr(0x77a720), 'pointer', ['pointer'], 'thiscall', { exceptions: 'propagate' })(hw.sub(0x24));
    if (hint.isNull()) return 'hintrect: no HINT panel under ' + hw;
    const self = Memory.alloc(0x20), out = Memory.alloc(0x10), s = Memory.alloc(0x20);
    strCtor(s, Memory.allocUtf8String(m[3]));
    new NativeFunction(ptr(0x7ee6a0), 'pointer', ['pointer', 'pointer', 'pointer', 'pointer', 'pointer'], 'thiscall', { exceptions: 'propagate' })(self, out, s, hint, ptr(m[2]));
    return 'hintrect ' + stdString(ptr(m[2]).add(4)) + ' hint=' + hint + ' screen=' + [0, 4, 8].map((o) => self.add(o).readS32()).join(',') + ' rect=' + [0, 4, 8, 12].map((o) => out.add(o).readS32()).join(',');
  }
  if ((m = /^hinthover\s+(0x[0-9a-f]+)\s+(0x[0-9a-f]+)$/i.exec(cmd))) {
    const hw = ptr(m[1]);
    const on = hw.add(0x28).readU8();
    new NativeFunction(ptr(0x7ecfd0), 'void', ['pointer', 'pointer'], 'thiscall', { exceptions: 'propagate' })(hw, ptr(m[2]));
    const hint = new NativeFunction(ptr(0x77a720), 'pointer', ['pointer'], 'thiscall', { exceptions: 'propagate' })(hw.sub(0x24));
    return 'hinthover ' + stdString(ptr(m[2]).add(4)) + ' enabled=' + on + ' hint=' + hint;
  }
  // `cardx`: the entity card's own state. EntityCard = *(GameWindow
  // 0x628860() + 0xa4): +0x2c the entity (soft link), +0x38 open (set by
  // 0x5dd790), +0x3c the page shown, +0x40..+0x47 the pages it has
  // [O, REA 0x5dd790 / 0x5d78b0].
  // `cardopen`: press BUT_hero_info. Its action EntityCardPanel_Open (ctor
  // 0x5ddae0, Execute 0x5dd930: thiscall, 4 args, the third the calling
  // control) does nothing without a control, so through m2ExecuteGUIAction
  // it is a no-op. With one it closes an open card (0x5d9540), else opens
  // it (0x5dd790) on GameWindow (0x620cc0) +0xd4 when +0xd4 is set, +0xc8
  // is not 0x40 and +0xc4 is 3, and the entity is a hero (0x572060), a
  // building (0x572160) or a taxer (0x572080) [O, REA 0x5dd930]. Here the
  // control is the action itself (only its non-null-ness is read).
  if (cmd === 'cardopen') {
    const a = Memory.alloc(0x100);
    new NativeFunction(ptr(0x5ddae0), 'void', ['pointer'], 'thiscall', { exceptions: 'propagate' })(a);
    const g = new NativeFunction(ptr(0x620cc0), 'pointer', [], 'mscdecl', { exceptions: 'propagate' })();
    const pre = 'gw c4=' + g.add(0xc4).readS32() + ' c8=' + g.add(0xc8).readS32() + ' d4=' + g.add(0xd4).readPointer();
    new NativeFunction(ptr(0x5dd930), 'void', ['pointer', 'pointer', 'pointer', 'pointer', 'pointer'], 'thiscall', { exceptions: 'propagate' })(a, ptr(0), ptr(0), a, ptr(0));
    return 'cardopen ' + pre;
  }
  if (cmd === 'cardx') {
    const gw = new NativeFunction(ptr(0x628860), 'pointer', [], 'mscdecl', { exceptions: 'propagate' })();
    const c = gw.add(0xa4).readPointer();
    const e = c.add(0x2c).readPointer();
    const pages = [];
    for (let i = 0; i < 8; i++) pages.push(c.add(0x40 + i).readU8());
    return 'cardx open=' + c.add(0x38).readU8() + ' page=' + c.add(0x3c).readS32() + ' pages=' + pages.join('') + ' entity=' + (e.isNull() ? '-' : nameOf(e) + ' ' + e);
  }
  // `equipx NAME`: each living unit's Game::ItemsAttachment (vftable
  // 0x8bf62c): its 0x24-byte slots from +0x28 to +0x2c, each the bone tag
  // (+0, its name a std::string at tag+0xc), the attached object (+4) and
  // the item's raw id (an eId at +8) [O, REA 0x718f10].
  if ((m = /^equipx\s+(\S+)$/.exec(cmd))) {
    const cstr = (() => { const r = new ApiResolver('module').enumerateMatches('exports:*!?c_str@eId@xRaw@xEntity@@*'); return r.length ? new NativeFunction(r[0].address, 'pointer', ['pointer'], 'thiscall') : null; })();
    return 'equipx ' + living(m[1]).slice(0, 8).map((e, k) => {
      const t = e.add(0xa0).readPointer();
      let ia = null;
      if (!t.isNull()) {
        const b = t.add(0x14).readPointer(), end = t.add(0x18).readPointer();
        for (let p = b; !p.isNull() && p.compare(end) < 0; p = p.add(4)) { const x = p.readPointer(); try { if (!x.isNull() && x.readPointer().equals(ptr(0x8bf62c))) { ia = x; break; } } catch (y) {} }
      }
      if (!ia) return k + ':' + nameOf(e) + ' no ItemsAttachment';
      const slots = [];
      for (let s = ia.add(0x28).readPointer(), end = ia.add(0x2c).readPointer(); s.compare(end) < 0; s = s.add(0x24)) {
        let bone = null, raw = null;
        try { bone = stdString(s.readPointer().add(0xc)); } catch (y) {}
        try { raw = cstr ? cstr(s.add(8)).readCString() : null; } catch (y) {}
        slots.push(bone + '=' + raw + (s.add(4).readPointer().isNull() ? '' : '*'));
      }
      return k + ':' + nameOf(e) + ' ' + slots.join(',');
    }).join(' | ');
  }
  // `itemx NAME`: Unit +0x20 / +0x21 and the 0x43d120 item: type,
  // +8 (outside, the selectable flag), +9, +0xb.
  if ((m = /^itemx\s+(\S+)$/.exec(cmd))) {
    const x415 = new NativeFunction(ptr(0x415590), 'pointer', ['pointer'], 'mscdecl', { exceptions: 'propagate' });
    return 'itemx ' + living(m[1]).slice(0, 14).map((e, k) => { const x = x415(e); const it = Memory.alloc(16); let f = '?'; try { itemOf(it, e); f = it.add(4).readU32().toString(16) + '/' + it.add(8).readU8() + '/' + it.add(9).readU8() + '/' + it.add(0xb).readU8(); } catch (y) {} return k + ':' + nameOf(e) + ' +20=' + (x.isNull() ? '-' : x.add(0x20).readU8()) + ' +21=' + (x.isNull() ? '-' : x.add(0x21).readU8()) + ' item=' + f; }).join(' | ');
  }
  if ((m = /^herox\s+(\S+)$/.exec(cmd))) {
    const x415 = new NativeFunction(ptr(0x415590), 'pointer', ['pointer'], 'mscdecl', { exceptions: 'propagate' });
    return 'herox ' + living(m[1]).slice(0, 12).map((e, k) => { const x = x415(e); let c = null; if (!x.isNull()) { try { c = x.readPointer().sub(4).readPointer().add(0xc).readPointer().add(8).readCString(); } catch (y) {} } return k + ':' + nameOf(e) + '@' + e.add(0x54).readFloat().toFixed(0) + ',' + e.add(0x58).readFloat().toFixed(0) + ' x=' + (x.isNull() ? '-' : c + ' +20=' + x.add(0x20).readU8()); }).join(' | ');
  }
  // `lordwin`: the lords transfer window's soft links: +0x24 the lord
  // chosen (ProcessClose 0x61d670 -> commit 0x62e1c0 with it), +0x2c and
  // +0x3c the list's picks (0x61b110, 0x61b580, 0x61c080 [O, REA
  // decompile]).
  // The Hall of Lords list (lordsSelectionPanel, the in-game interface
  // 0x628860's +0xb8): rows by mission tag, count +0x24, rows of 0x12d4
  // from +0x28 with the tag record at +4 (name at +0xc); the chosen row's
  // tag string +8, the hall +0x20f58 (0x5c0400, 0x5bf8b0 [O, REA]).
  // `lordpanel` prints it; `lordrow N` does what clicking row N does
  // (0x5bfab0 -> 0x5bf8b0, thiscall with the row's tag); `lordkey` runs the
  // L key's handler 0x6233f0 (closes the list when open, else picks the
  // first hall that can summon and opens it).
  if (cmd === 'lordpanel' || /^lordrow\s+\d+$/.test(cmd) || cmd === 'lordkey') {
    if (cmd === 'lordkey') { new NativeFunction(ptr(0x6233f0), 'uint32', [], 'mscdecl', { exceptions: 'propagate' })(); }
    const iface = new NativeFunction(ptr(0x628860), 'pointer', [], 'mscdecl')();
    const p = iface.add(0xb8).readPointer();
    const n = p.add(0x24).readS32();
    const tags = []; for (let k = 0; k < n && k < 28; k++) tags.push(stdString(p.add(0x28 + k * 0x12d4 + 4).readPointer().add(0xc)));
    const m = /^lordrow\s+(\d+)$/.exec(cmd);
    if (m) {
      const t = tags[parseInt(m[1], 10)]; if (t === undefined) return 'lordrow: no row ' + m[1] + ' of ' + n;
      const s = Memory.alloc(64); strCtor(s, Memory.allocUtf8String(t));
      new NativeFunction(ptr(0x5bf8b0), 'void', ['pointer', 'pointer'], 'thiscall', { exceptions: 'propagate' })(p, s);
    }
    const hall = p.add(0x20f58).readPointer();
    return cmd + ': panel ' + p + ' open ' + p.readU8() + ' rows ' + tags.join(',') + ' chosen "' + stdString(p.add(8)) + '" hall ' + (hall.isNull() ? 'none' : nameOf(hall));
  }
  // `focuspause` / `focusresume`: what losing / regaining activation does
  // (MainGameWindow OnEvent 0x625060 on eEvent 0x12) without the window
  // losing it: slot 0 / 1 of the sub-object at +0x4c (vtable 0x8a9578),
  // 0x61fb40 / 0x61fb70, thiscall on that sub-object, no stack argument,
  // plain RET [O, REA instructions: MOV ESI,ECX; CALL 0x476270 (0x4762c0);
  // ...; LEA ECX,[ESI-0x4c]; PUSH paused; CALL 0x61fab0; POP ESI; RET].
  // Only with GAME_WINDOW on top (vtable 0x8a95ac checked). Reports the
  // pause flag the call sets (+0x4c+8, 0x476270) and 0xa0e750 (0x61fab0).
  if (cmd === 'focuspause' || cmd === 'focusresume') {
    const t = topWin();
    if (!t.top.readPointer().equals(ptr(0x8a95ac))) return cmd + ': top is ' + t.cls;
    const sub = t.top.add(0x4c);
    new NativeFunction(ptr(cmd === 'focuspause' ? 0x61fb40 : 0x61fb70), 'void', ['pointer'], 'thiscall', { exceptions: 'propagate' })(sub);
    return cmd + ': flag ' + sub.add(8).readU8() + ' a0e750 ' + ptr(0xa0e750).readU8();
  }
  if (cmd === 'lordwin') {
    const t = topWin();
    const nm = (o) => { const e = t.top.add(o).readPointer(); return e.isNull() ? 'null' : e + ' ' + nameOf(e); };
    return 'lordwin ' + t.cls + ' +24 ' + nm(0x24) + ' +2c ' + nm(0x2c) + ' +3c ' + nm(0x3c);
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
  // Only while an M2MessageBox is on top, so a run of `okbox` / `wait 3`
  // lines can close a scripted dialogue chain box by box and then stop.
  if (cmd === 'okbox') { const t = topWin(); if (String(t.cls).indexOf('M2MessageBox') < 0) return 'okbox: no box, top ' + t.cls + ' ' + t.name; closeBox(); return 'okbox'; }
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
  // Building and hero user actions, built as the game's own callers build
  // them [O, REA decompile-all]: `recruit BLD RAW` (RecruitHeroAction
  // 0x461470 -> 0x5aee20(link, &tag entry, kingdom handle)), `buytmp BLD
  // NAME` (ActivateBuildSpellAction 0x621560 -> 0x5aef20(link, &name,
  // handle, 1)), `invent BLD INV` (InventUserAction ctor 0x634d20, as
  // record_research.js), `cancelprod BLD NAME` (0x5af500: ctor 0x636060(&id,
  // &name) then Game::ApplyUserAction) and `unitup HERO UPG [i]`
  // (UpgradeUnitAction 0x6216e0: ctor 0x635d30(0x40fdf0(hero), hero, &upg,
  // handle) then Game::ApplyUserAction). BLD is the first living building
  // whose def name holds it, or `BLD#I` the I-th of them (scene building
  // list order, as `bldinfo` lists them), or `BLD@X,Y` the one nearest to
  // (X, Y); the last argument may be double-quoted to hold spaces
  // (`invent market@47,47 "mana potion"`); the actions and strings are
  // left (a small leak).
  if ((m = /^(recruit|buytmp|invent|cancelprod)\s+(\S+)\s+("[^"]+"|\S+)$/.exec(cmd)) || (m = /^(unitup)\s+(\S+)\s+("[^"]+"|\S+)(?:\s+(\d+))?$/.exec(cmd))) {
    m = m.slice(); if (m[3][0] === '"') m[3] = m[3].slice(1, -1);
    let stage = 'find';
    try {
      const nf = (a, r, args, abi) => new NativeFunction(ptr(a), r, args, abi, { exceptions: 'propagate' });
      const applyUA = new NativeFunction(ptr(0x87c84c).readPointer(), 'void', ['pointer'], 'mscdecl', { exceptions: 'propagate' });
      const ks = seGet(ptr(0xacfeec)); const k = ks.add(0x18).readPointer().add(4 * ks.add(0x24).readS32()).readPointer();
      const h = Memory.alloc(8); nf(0x4b16a0, 'pointer', ['pointer', 'pointer'], 'thiscall')(k, h);
      const str = (t) => { const s = Memory.alloc(0x20); strCtor(s, Memory.allocUtf8String(t)); return s; };
      let o = null;
      if (m[1] === 'unitup') o = living(m[2])[parseInt(m[4] || '0', 10)] || null;
      else {
        const sel = /^([^#@]+)(?:#(\d+)|@(-?[\d.]+),(-?[\d.]+))?$/.exec(m[2]) || [m[2], m[2]];
        const bl = seGet(ptr(0xacad98)); const found = [];
        for (let p = bl.add(0x38).readPointer(), end = bl.add(0x3c).readPointer(); p.compare(end) < 0; p = p.add(4)) {
          const e = p.readPointer(); if (e.isNull() || (nameOf(e) || '').indexOf(sel[1]) < 0) continue;
          const hp = ext(e, HEALTH); if (!hp.isNull() && hp.add(0x1c).readFloat() > 0) found.push(e);
        }
        if (sel[3] !== undefined) {
          const d2 = (e) => (e.add(0x54).readFloat() - parseFloat(sel[3])) ** 2 + (e.add(0x58).readFloat() - parseFloat(sel[4])) ** 2;
          o = found.reduce((a, e) => (a === null || d2(e) < d2(a) ? e : a), null);
        } else o = found[parseInt(sel[2] || '0', 10)] || null;
        if (o) m[2] = sel[1];
      }
      if (!o) return m[1] + ': no living ' + m[2];
      const link = Memory.alloc(8); link.writePointer(o);
      const id = Memory.alloc(4); id.writeU16(o.add(0xa8).readU16());
      // The unit's Level extender (static index 0xa12a0c, value +0x1c), for the upgrade price.
      const lv = ext(o, 0xa12a0c);
      const who = nameOf(o) + ' ' + o.add(0xa8).readU16() + (m[1] === 'unitup' && !lv.isNull() ? ' level ' + lv.add(0x1c).readS32() : '');
      stage = 'call';
      if (m[1] === 'recruit') {
        const tag = Memory.alloc(16);
        nf(Process.getModuleByName('gembase.dll').base.sub(0x10000000).add(0x10002560), 'pointer', ['pointer', 'pointer'], 'thiscall')(tag, Memory.allocUtf8String(m[3]));
        nf(0x5aee20, 'void', ['pointer', 'pointer', 'pointer'], 'mscdecl')(link, tag, h);
      } else if (m[1] === 'buytmp') {
        nf(0x5aef20, 'void', ['pointer', 'pointer', 'pointer', 'uint32'], 'mscdecl')(link, str(m[3]), h, 1);
      } else if (m[1] === 'invent') {
        const act = Memory.alloc(0x100);
        nf(0x634d20, 'void', ['pointer', 'pointer', 'pointer', 'pointer'], 'thiscall')(act, id, str(m[3]), h); stage = 'apply'; applyUA(act);
      } else if (m[1] === 'cancelprod') {
        const act = Memory.alloc(0x100);
        nf(0x636060, 'void', ['pointer', 'pointer', 'pointer'], 'thiscall')(act, id, str(m[3])); stage = 'apply'; applyUA(act);
      } else {
        const kd = nf(0x40fdf0, 'pointer', ['pointer'], 'mscdecl')(o);
        const act = Memory.alloc(0x100);
        nf(0x635d30, 'void', ['pointer', 'pointer', 'pointer', 'pointer', 'pointer'], 'thiscall')(act, kd, o, str(m[3]), h); stage = 'apply'; applyUA(act);
      }
      return m[1] + ' ' + m[3] + ' on ' + who + ' (handle ' + h.readU32() + ')';
    } catch (e) { return m[1] + ' failed at ' + stage + ': ' + e; }
  }
  // `queue ID` / `cancelq ID [i]`: the game's production queue of building
  // object id ID (SE 0xacb9bc, 0x57e270 by id: a deque, +4 block map, +8
  // map size, +0xc start, +0x10 count, four entries a block; entry +0xc
  // state, +0x14 the request key 0x57ddb0 compares), and cancelling entry i
  // by its key through DeleteProductionRequest 0x636060 (0x5af970 then
  // finds nothing in the UI map and takes the queue's path).
  if ((m = /^(queue|cancelq)\s+(\d+)(?:\s+(\d+))?$/.exec(cmd))) {
    try {
      const nf = (a, r, args, abi) => new NativeFunction(ptr(a), r, args, abi, { exceptions: 'propagate' });
      const id = Memory.alloc(4); id.writeU16(parseInt(m[2], 10));
      const q = nf(0x57e270, 'pointer', ['pointer', 'pointer'], 'thiscall')(seGet(ptr(0xacb9bc)), id);
      if (q.isNull()) return m[1] + ' ' + m[2] + ': no queue';
      const map = q.add(4).readPointer(), msz = q.add(8).readU32(), st = q.add(0xc).readU32(), n = q.add(0x10).readU32();
      const ents = [];
      for (let u = st; u !== st + n; u++) { let b = u >>> 2; if (b >= msz) b -= msz; ents.push(map.add(4 * b).readPointer().add(4 * (u & 3)).readPointer()); }
      if (m[1] === 'queue') return 'queue ' + m[2] + ': ' + (ents.map((e) => stdString(e.add(0x14)) + ' state ' + e.add(0xc).readS32()).join('; ') || 'empty');
      const e = ents[parseInt(m[3] || '0', 10)];
      if (!e) return 'cancelq ' + m[2] + ': no entry';
      const key = stdString(e.add(0x14));
      const ks = Memory.alloc(0x20); strCtor(ks, Memory.allocUtf8String(key));
      const act = Memory.alloc(0x100);
      nf(0x636060, 'void', ['pointer', 'pointer', 'pointer'], 'thiscall')(act, id, ks);
      new NativeFunction(ptr(0x87c84c).readPointer(), 'void', ['pointer'], 'mscdecl', { exceptions: 'propagate' })(act);
      return 'cancelq ' + m[2] + ' key "' + key + '"';
    } catch (x) { return m[1] + ' failed: ' + x; }
  }
  // `prodlist ID`: the production requests of building object id ID as
  // the HUD keeps them. RecruitHeroUserAction's ctor 0x636300 (from
  // 0x5aee20, what `recruit` calls) adds such a record (0x5b0920: the id,
  // the request key 0x634d00 -> 0x6376a0 made at action +0x10, `IMG_`raw,
  // raw, price) only when the price check 0x477d30 passes [O, REA
  // decompile-all]; run 69 found the node but no record 20 frames after
  // two recruits [R r69a]: the action's apply 0x636560 takes the record
  // out again (0x5b0a30(id, key, 1): erase by key from the node's vector)
  // and hands the request to the production queue (SE 0xacb9bc, 0x57eec0)
  // [O, REA decompile-all]; the invention apply 0x635000 does the same
  // (0x57eee0), and 0x5aff80 (from the event handler 0x5b0760 and the
  // cancel 0x636060) erases by key too. So a record only lives between
  // the action's construction and its apply. Records are keyed by that request key, not the
  // raw name, so `cancelprod BLD hero_mage` matches neither 0x5af970 nor
  // the queue's 0x57ddb0 (entry +0x14); read the queue with `queue ID`
  // and cancel with `cancelq ID i`.
  // 0x5af970 walks them (the list 0x620cc0() +0x94, map find 0x5b1400 on
  // its +0x20 by id, end at +0x24, records of 0x5c bytes at node +0x14..+0x18: key string, +0x54
  // price, +0x58).
  if ((m = /^prodlist\s+(\d+)$/.exec(cmd))) {
    const lst = new NativeFunction(ptr(0x620cc0), 'pointer', [], 'mscdecl', { exceptions: 'propagate' })().add(0x94).readPointer();
    const it = Memory.alloc(8); const key = Memory.alloc(4); key.writeU16(parseInt(m[1], 10));
    new NativeFunction(ptr(0x5b1400), 'pointer', ['pointer', 'pointer', 'pointer'], 'thiscall', { exceptions: 'propagate' })(lst.add(0x20), it, key);
    const node = it.readPointer();
    if (node.equals(lst.add(0x24).readPointer())) return 'prodlist ' + m[1] + ': none';
    const r = [];
    for (let p = node.add(0x14).readPointer(), end = node.add(0x18).readPointer(); p.compare(end) < 0; p = p.add(0x5c)) r.push(stdString(p) + ' price ' + p.add(0x54).readFloat() + ' +58 ' + p.add(0x58).readU32());
    return 'prodlist ' + m[1] + ': ' + r.join('; ');
  }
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
  // `spawnnear RAW KINGDOM DX DY`: spawnat one at the castle + (DX, DY).
  // In single_01 the player's kingdom is `player` [R run 22972].
  if ((m = /^spawnnear\s+(\S+)\s+(\S+)\s+(-?[\d.]+)\s+(-?[\d.]+)$/.exec(cmd))) {
    const c = castle(); if (c.isNull()) return 'spawnnear: no castle';
    const x = c.add(0x54).readFloat() + parseFloat(m[3]), y = c.add(0x58).readFloat() + parseFloat(m[4]);
    cmd = 'spawnat ' + m[1] + ' ' + m[2] + ' 1 ' + x.toFixed(2) + ' ' + y.toFixed(2);
  }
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
  // `clicksel castle|NAME [i]`: a left click on the entity, run through the
  // scene control's own click branch of its mouse-up handler 0x576220
  // (mode ctl+0x38 == 1) [O, REA assembly 0x5762ef..0x576481]:
  // (ctl+0x120)->vfunc +8 (ECX ctl+0x120); 0x574cc0 (ECX ctl, out box)
  // makes the box under the cursor (xUi::MousePosition, ScreenToWorld,
  // camera Xform); 0x5764c0 (ECX 0xacb86c) stores it; 0x575c80 (ECX ctl;
  // out, 1, 0xacb86c) picks the item under it into 0xacb8c0 (+4 type, +8
  // flag, +0x10 entity); ctl+0x134 = item present; OnSelect 0x5752c0 (ECX
  // ctl+0x108; 0xacb8c0, present); then, if the card list ctl+0x138 is not
  // empty, 0x576690 sends 0x6ad0e2. The cursor is the desktop's
  // MousePosition override (as `uimouse`), moved over a grid of the client
  // area until the pick returns the entity. Also logs the extender
  // 0x415590 returns, which 0x43d120 reads for own units (+0x20).
  if ((m = /^clicksel\s+(\S+)(?:\s+(\d+))?$/.exec(cmd))) {
    const e = m[1] === 'castle' ? castle() : living(m[1])[parseInt(m[2] || '0', 10)];
    if (!e || e.isNull()) return 'clicksel ' + m[1] + ': none of ' + units.size + ' units seen';
    const ctl = selCtl(); if (ctl.isNull()) return 'clicksel: current control is ' + currentControl();
    hookMousePos();
    const hw = findWin(Memory.allocUtf16String('GEM_MainWindow'), ptr(0)); const r = Memory.alloc(16); clientRect(hw, r);
    const sw = r.add(8).readS32(), sh = r.add(12).readS32();
    const box = Memory.alloc(0x18), tmp = Memory.alloc(0x18), it = ptr(0xacb8c0);
    const pick = new NativeFunction(ptr(0x574cc0), 'pointer', ['pointer', 'pointer'], 'thiscall', { exceptions: 'propagate' });
    const store = new NativeFunction(ptr(0x5764c0), 'void', ['pointer', 'pointer'], 'thiscall', { exceptions: 'propagate' });
    const hover = new NativeFunction(ptr(0x575c80), 'pointer', ['pointer', 'pointer', 'uint32', 'pointer'], 'thiscall', { exceptions: 'propagate' });
    let out = 'clicksel ' + nameOf(e) + ' ' + e, hit = null, tries = 0;
    try {
      const old = mousePos;
      for (let gy = 1; gy < 36 && !hit; gy++) for (let gx = 1; gx < 64 && !hit; gx++) {
        mousePos = [Math.round(sw * gx / 64), Math.round(sh * gy / 36)]; tries++;
        pick(ctl, box); store(ptr(0xacb86c), box); hover(ctl, tmp, 1, ptr(0xacb86c));
        if (it.add(0x10).readPointer().equals(e)) hit = mousePos;
      }
      if (!hit) { mousePos = old; return out + ': not under any of ' + tries + ' grid points'; }
      const sub = ctl.add(0x120);
      new NativeFunction(sub.readPointer().add(8).readPointer(), 'void', ['pointer'], 'thiscall', { exceptions: 'propagate' })(sub);
      pick(ctl, box); store(ptr(0xacb86c), box); hover(ctl, tmp, 1, ptr(0xacb86c));
      const he = it.add(0x10).readPointer();
      const present = (!he.isNull() || it.add(0xc).readU32() !== 0) ? 1 : 0;
      out += ' at screen ' + hit + ' of ' + sw + 'x' + sh + '; item type 0x' + it.add(4).readU32().toString(16) + ' flag ' + it.add(8).readU8() + ' b9 ' + it.add(9).readU8() + ' bb ' + it.add(0xb).readU8() + (he.equals(e) ? ' (it)' : ' (NOT it)');
      ctl.add(0x134).writeU8(present);
      new NativeFunction(ptr(0x5752c0), 'void', ['pointer', 'pointer', 'uint32'], 'thiscall', { exceptions: 'propagate' })(ctl.add(0x108), it, present);
      const x = new NativeFunction(ptr(0x415590), 'pointer', ['pointer'], 'mscdecl', { exceptions: 'propagate' })(e);
      let xn = null; if (!x.isNull()) { try { xn = x.readPointer().sub(4).readPointer().add(0xc).readPointer().add(8).readCString(); } catch (y) {} }
      out += '; ext415590 ' + x + (x.isNull() ? '' : ' ' + xn + ' +0x20=' + x.add(0x20).readU8());
      out += '; ' + openCard(ctl);
      mousePos = old;
    } catch (y) { out += '; error ' + y; }
    return out;
  }
  // `kill NAME [BY]`: kill every living unit whose name holds NAME the way
  // ApplyHit 0x4d2d80 does once health reaches 0 [O, REA decompile-all
  // 0x4d2d80]: the health set to 0 (0x56d260, forced; it sends event
  // 0x6ad122), the hit notify built by 0x47f7c0 (thiscall; attacker, the
  // damage in percent of the maximum) and sent as notify 0x50, death, by
  // 0x47f790 (thiscall; the victim), then, with an attacker BY (the first
  // living unit whose name holds BY), event 0x6ad00b (0x4d34c0, thiscall on
  // {attacker, victim}). `unithp NAME 0` only sets the health: the heroes
  // fled to safety instead of dying [R, run 10].
  if ((m = /^kill\s+(\S+)(?:\s+(\S+))?$/.exec(cmd))) {
    const by = m[2] ? (living(m[2])[0] || null) : null;
    if (m[2] && !by) return 'kill: no living ' + m[2];
    const nCtor = new NativeFunction(ptr(0x47f7c0), 'void', ['pointer', 'pointer', 'float'], 'thiscall', { exceptions: 'propagate' });
    const nDeath = new NativeFunction(ptr(0x47f790), 'void', ['pointer', 'pointer'], 'thiscall', { exceptions: 'propagate' });
    const killEv = new NativeFunction(ptr(0x4d34c0), 'void', ['pointer'], 'thiscall', { exceptions: 'propagate' });
    const r = [];
    for (const e of living(m[1])) {
      const h = ext(e, HEALTH); if (h.isNull()) continue;
      const hp = h.add(0x1c).readFloat(), max = h.add(0x24).readFloat();
      try {
        setHp(h, 0, 1);
        const n = Memory.alloc(0x40); nCtor(n, by || ptr(0), max > 0 ? hp / max * 100 : 100); nDeath(n, e);
        if (by) { const d = Memory.alloc(8); d.writePointer(by); d.add(4).writePointer(e); killEv(d); }
        r.push(nameOf(e) + ' ' + e.add(0xa8).readU16());
      } catch (x) { r.push(nameOf(e) + ' failed: ' + x); }
    }
    return 'kill' + (by ? ' by ' + nameOf(by) : '') + ': ' + r.join(', ');
  }
  // `graveyard NAME [i]`: open the graveyard window for the i-th entity
  // whose name holds NAME (xEntity::Find, as `places`; a graveyard is not in
  // the scene building list `bldhp` walks [R, run 11]), the
  // way GraveyardResurrectAction (ctor 0x62a970, Execute 0x6229c0) does
  // for the selected entity: 0x5c9c40 (thiscall on GameWindow 0x628860()
  // +0xa8, the Graveyard panel; the building) fills greveyard_LIST and sets
  // +0xc4 visible [O, REA assembly 0x6229c0, decompile-all 0x5c9c40].
  // `flaglist NAME [i]`: open the flag list for the i-th entity whose name
  // holds NAME (found the same way), the way
  // EntityCardPanel_Open (0x5dd930) does for a selected flag (0x43d120 kind
  // 1): 0x7289a0 (thiscall on GameWindow +0xac, FlagListPanel; the flag)
  // toggles it, 0x728760 filling FLAG_LIST, +0x2c visible [O, REA
  // decompile-all 0x5dd930, 0x7289a0, 0x728760].
  // `gather NAME [i]`: the tavern's GatherPartyUserAction for the i-th
  // entity whose name holds NAME (found the same way): ctor 0x5b5d30
  // (thiscall: this, &u16 object id; RET 4) opens the party manager when
  // the entity is the player's (PartyControl singleton 0x5b41b0() =
  // 0xacc968, open 0x5b5ad0 with the tavern), then Game::ApplyUserAction
  // runs Execute 0x5b5dc0, which opens it again and starts the tavern's
  // casting (0x4f62c0) [O, REA instructions 0x5b5d30, decompile-all
  // 0x5b5dc0, 0x5b5ad0]. Prints PartyControl +8 (the tavern link).
  if ((m = /^(graveyard|flaglist|gather)\s+(\S+)(?:\s+(\d+))?$/.exec(cmd))) {
    const gw = new NativeFunction(ptr(0x628860), 'pointer', [], 'mscdecl', { exceptions: 'propagate' })();
    const want = parseInt(m[3] || '0', 10); const found = [];
    {
      const find = new NativeFunction(ptr(0x87df30).readPointer(), 'pointer', ['pointer'], 'mscdecl', { exceptions: 'propagate' });
      const oid = Memory.alloc(4);
      for (let i = 1; i < 0xffff; i++) { oid.writeU16(i); const e = find(oid); if (!e.isNull() && (nameOf(e) || '').indexOf(m[2]) >= 0) found.push(e); }
    }
    const e = found[want]; if (!e) return m[1] + ': ' + found.length + ' entities match ' + m[2];
    const where = nameOf(e) + ' ' + e.add(0xa8).readU16() + ' at ' + [e.add(0x54).readFloat().toFixed(1), e.add(0x58).readFloat().toFixed(1)];
    if (m[1] === 'gather') {
      let stage = 'ctor';
      try {
        const id = Memory.alloc(4); id.writeU16(e.add(0xa8).readU16());
        const act = Memory.alloc(0x40);
        new NativeFunction(ptr(0x5b5d30), 'pointer', ['pointer', 'pointer'], 'thiscall', { exceptions: 'propagate' })(act, id);
        stage = 'apply';
        new NativeFunction(ptr(0x87c84c).readPointer(), 'void', ['pointer'], 'mscdecl', { exceptions: 'propagate' })(act);
        stage = 'dtor';
        new NativeFunction(ptr(0x87c8b4).readPointer(), 'void', ['pointer'], 'thiscall', { exceptions: 'propagate' })(act);
        return 'gather ' + where + ' party control tavern ' + ptr(0xacc968).add(8).readPointer();
      } catch (x) { return 'gather failed at ' + stage + ': ' + x; }
    }
    if (m[1] === 'graveyard') {
      const panel = gw.add(0xa8).readPointer();
      new NativeFunction(ptr(0x5c9c40), 'void', ['pointer', 'pointer'], 'thiscall', { exceptions: 'propagate' })(panel, e);
      return 'graveyard ' + where + ' panel ' + panel + ' visible ' + panel.add(0xc4).readU8();
    }
    const panel = gw.add(0xac).readPointer();
    new NativeFunction(ptr(0x7289a0), 'void', ['pointer', 'pointer'], 'thiscall', { exceptions: 'propagate' })(panel, e);
    return 'flaglist ' + where + ' panel ' + panel + ' visible ' + panel.add(0x2c).readU8();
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
  // `herogold NAME AMOUNT [I]`: GiveMoney (0x718280, thiscall on the Unit
  // extender, f32 amount on the stack) as the randomizable chest pays a
  // hero (0x414dc0: "... get N gold from randomizible chest"); the Unit
  // extender is 0x429480(entity) ("Cannot find 'Unit' extender") [O, REA
  // decompile-all]. Conventions from REA `instructions` [O]: 0x429480 reads
  // its one argument at [ESP+0x5c] after 0x58 bytes of pushes and locals,
  // returns the extender in EAX and ends in a plain RET (cdecl); 0x718280
  // takes `this` from ECX (MOV EBP, ECX) and both its returns are RET 0x4
  // (thiscall, the f32 amount on the stack). Prints the two card pointers
  // (+0x44, +0x48) it pays into.
  if ((m = /^herogold\s+(\S+)\s+([\d.]+)(?:\s+(\d+))?$/.exec(cmd))) {
    const e = living(m[1])[parseInt(m[3] || '0', 10)]; if (!e) return 'herogold: no ' + m[1];
    const unit = new NativeFunction(ptr(0x429480), 'pointer', ['pointer'], 'mscdecl', { exceptions: 'propagate' })(e);
    if (unit.isNull()) return 'herogold: no Unit extender';
    const cards = [unit.add(0x44).readPointer(), unit.add(0x48).readPointer()].map((c) => c.toString());
    new NativeFunction(ptr(0x718280), 'uint32', ['pointer', 'float'], 'thiscall', { exceptions: 'propagate' })(unit, parseFloat(m[2]));
    return 'herogold ' + nameOf(e) + ' +' + m[2] + ' cards ' + cards.join(',');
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
  // `gold`: the player's kingdom treasury read from memory, not the label:
  // the kingdom (SE 0xacfeec, list +0x18 at index +0x24) is a TreasureKeeper
  // with money f32 at +4, and its reservable money f32 at +0x4054c
  // (AddReservable 0x656080) [O, REA kai-decomp].
  // `logfocus 0xROW`: what selecting an event-log row does: EventFocusEntity
  // 0x5cfc40, thiscall on the row (the `ecx` record_bldrows.js logs for a
  // `logrow`), no stack arguments, plain RET [O, REA instructions]: with an
  // entity at row +0x5c it sends 0x6ad0f0 and calls 0x63e620(entity).
  if ((m = /^logfocus\s+(0x[0-9a-f]+)$/i.exec(cmd))) {
    // Only a row still in the log's live list: the event log is the game
    // window's +0xb4 (0x62412e: MOV ECX,[ESI+0xb4]; CALL 0x5cc880 from the
    // window update 0x623e90), its rows a std::list at +0x30 (sentinel
    // node; node +0 next, +8 the row) that 0x5cc3c0 adds to and drops the
    // oldest from, and a row leaving it is deleted [O, REA].
    const row = ptr(m[1]);
    const gw = new NativeFunction(ptr(0x620cc0), 'pointer', [], 'mscdecl', { exceptions: 'propagate' })();
    const elog = gw.add(0xb4).readPointer();
    if (elog.isNull()) return 'logfocus: no event log';
    const head = elog.add(0x30).readPointer();
    let live = false;
    for (let n = head.readPointer(), k = 0; !n.equals(head) && k < 256; n = n.readPointer(), k++) if (n.add(8).readPointer().equals(row)) { live = true; break; }
    if (!live) return 'logfocus: ' + m[1] + ' is not in the event log';
    const ent = row.add(0x5c).readPointer();
    new NativeFunction(ptr(0x5cfc40), 'void', ['pointer'], 'thiscall', { exceptions: 'propagate' })(row);
    return 'logfocus ' + m[1] + ' entity ' + ent;
  }
  if (cmd === 'gold') {
    const ks = seGet(ptr(0xacfeec)); const k = ks.add(0x18).readPointer().add(4 * ks.add(0x24).readS32()).readPointer();
    return 'gold ' + k.add(4).readFloat() + ' reservable ' + k.add(0x4054c).readFloat();
  }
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
let mainTid = -1, frames = 0;
// A first line `tail` keeps the script reading the commands file: lines
// appended later run in turn, so a long run needs no reload (unloading
// while the main thread is inside the GetMessageA replacement is not
// safe). `waittop TEXT [N]` holds the next command until the top
// window's class or name holds TEXT (at most N frames, default 2000).
const CMDFILE = DIR + '/m2oracle-' + Process.id + '-commands.txt';
const TAIL = COMMANDS[0] === 'tail';
if (TAIL) COMMANDS.shift();
// In tail mode the lines run so far are counted in
// <tmp>/m2oracle-<pid>-exec.pos, so loading the script again (to pick up a
// new command) goes on after them instead of running the file again. The
// file is append-only in tail mode; the count is the lines after `tail`.
const POSFILE = DIR + '/m2oracle-' + Process.id + '-exec.pos';
let i = 0;
if (TAIL) {
  try { i = Math.min(COMMANDS.length, parseInt(File.readAllText(POSFILE).trim(), 10) || 0); } catch (e) {}
}
const savePos = () => { if (TAIL) { try { File.writeAllText(POSFILE, String(i)); } catch (e) {} } };
let tailRead = 0, waitTop = null;
function tailPoll() {
  try {
    const c = File.readAllText(CMDFILE).split(/\r?\n/).map((s) => s.trim()).filter((s) => s.length).slice(1);
    if (c.length > COMMANDS.length) COMMANDS.push(...c.slice(COMMANDS.length));
  } catch (e) {}
}
Interceptor.attach(scn.getExportByName('?DeltaQuants@eQuantControl@xScene@@QAEXH@Z'), { onEnter() { mainTid = this.threadId; quants = this.context.ecx; } });
// Runs from a replacement of GetMessageA, not an attach callback: the game
// raises and handles exceptions inside these calls, and one crossing
// Frida's attach frames crashes the game.
const gm = Process.getModuleByName('user32.dll').getExportByName('GetMessageA');
const gmOrig = new NativeFunction(gm, 'int', ['pointer', 'pointer', 'uint', 'uint'], 'stdcall');
Interceptor.replace(gm, new NativeCallback(function (msg, hwnd, lo, hi) {
  if (this.threadId !== mainTid) return gmOrig(msg, hwnd, lo, hi);
  if (TAIL && i >= COMMANDS.length && ++tailRead % 20 === 0) tailPoll();
  if (waitTop) {
    let t = null; try { t = topWin(); } catch (e) {}
    const hit = t && ((t.cls || '').indexOf(waitTop.text) >= 0 || (t.name || '').indexOf(waitTop.text) >= 0);
    if (!hit && --waitTop.left > 0) return gmOrig(msg, hwnd, lo, hi);
    log.push('waittop ' + waitTop.text + (hit ? ': ' + t.cls + ' ' + t.name : ': timed out')); waitTop = null; frames = 0;
  }
  if (i >= COMMANDS.length || ++frames < 5) return gmOrig(msg, hwnd, lo, hi);
  const cmd = COMMANDS[i++]; frames = 0; savePos();
  const wt = /^waittop\s+(\S+)(?:\s+(\d+))?$/.exec(cmd);
  if (wt) { waitTop = { text: wt[1], left: parseInt(wt[2] || '2000', 10) }; return gmOrig(msg, hwnd, lo, hi); }
  // `wait N` holds the next command back N more frames.
  const w = /^wait\s+(\d+)$/.exec(cmd);
  if (w) { frames = 5 - parseInt(w[1], 10); log.push('waiting ' + w[1]); return gmOrig(msg, hwnd, lo, hi); }
  let c2 = cmd;
  // `sysno` / `sysyes`: press the shown SYSTEM_MSG's no / yes button through
  // its own GUI actions `_SysMsg_No` (0x779ad0) / `_SysMsg_Yes`: they close
  // SYSTEM_MSG and run the action the box was given (0x778960 keeps them at
  // 0xb43bec / 0xb43c08). The shop's "no connection" box (0x5fe520) gives
  // ShopLoginWindow_ReplyConnect ("Repeat") and ShopLoginWindow_CancelForce
  // ("Skip", which also sets 0xace010 so the box is not shown again), so
  // `sysno` was meant to skip it, but [R r73-7828] it left the box up:
  // 0x779ad0 (thiscall, 4 stack args, RET 0x10) does nothing when its third
  // argument is 0 (0x779aeb), and m2ExecuteGUIAction passes 0 there. r69
  // got past the box with `gui ShopLoginWindow_CancelForce` instead.
  // okbox (0x5de200) only closes M2MessageBox.
  const g = /^gui\s+(\S+)$/.exec(cmd) || (cmd === 'sysno' ? [cmd, '_SysMsg_No'] : cmd === 'sysyes' ? [cmd, '_SysMsg_Yes'] : null);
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
if (i) log.push('loaded again: going on after line ' + i);
setInterval(() => { if (log.length) { f.write(log.splice(0).join('\n') + '\n'); f.flush(); } }, 1000);
