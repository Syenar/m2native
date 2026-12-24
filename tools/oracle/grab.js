// Frame grabber: dumps the game's back buffer to PNG files, for comparing
// frames of the original with the port's `--shot` (docs/visual-compare.md).
//
// Hooks render.dll's xRender::eScreen::Present (export, 0x10056c20): it holds
// the IDirect3DDevice9 at +0x18 and calls TestCooperativeLevel (vtable +0xc)
// then Present (+0x44) [O render decompile-all 0x10056c20]. Before the
// present the back buffer holds the whole frame, interface included. The
// grab copies it the way the game's own eRenderDevice::GetRenderTargetData
// (0x10055c90, device vtable +0x80) does: GetBackBuffer (+0x48) ->
// CreateOffscreenPlainSurface in system memory (+0x90) -> GetRenderTargetData
// (+0x80), with a StretchRect (+0x88) to a plain render target (+0x70) first
// when the back buffer is multisampled; then LockRect and an uncompressed
// PNG (stored deflate blocks) written from JavaScript.
//
// Trigger: lines of <tmp>/m2oracle-<pid>-grab.txt. Every line not seen yet is
// one grab on the next frame: a bare name writes <tmp>/m2oracle-<pid>-<name>.png,
// a path (with / or \) is used as given (.png added when missing). exec.js
// writes this file for its `shot NAME` lines. Log: <tmp>/m2oracle-<pid>-grab.log.
// Load it at any time (also late: the device is read from eScreen per frame).
'use strict';
const dir = Process.getTmpDir ? Process.getTmpDir() : '.';
const trig = dir + '/m2oracle-' + Process.id + '-grab.txt';
const logf = new File(dir + '/m2oracle-' + Process.id + '-grab.log', 'a');
const log = (s) => { logf.write(new Date().toISOString() + ' ' + s + '\n'); logf.flush(); };

const rd = Process.getModuleByName('render.dll');
const present = rd.getExportByName('?Present@eScreen@xRender@@QAEXXZ');
const vfn = (obj, off, ret, args) => new NativeFunction(obj.readPointer().add(off).readPointer(), ret, ['pointer'].concat(args), 'stdcall');

// ---- PNG (RGB8, stored deflate) ------------------------------------------
const CRC = new Uint32Array(256);
for (let n = 0; n < 256; n++) { let c = n; for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1; CRC[n] = c >>> 0; }
function crc(buf, s, e, c) { c = c ^ 0xffffffff; for (let i = s; i < e; i++) c = CRC[(c ^ buf[i]) & 0xff] ^ (c >>> 8); return (c ^ 0xffffffff) >>> 0; }
function be32(b, o, v) { b[o] = v >>> 24; b[o + 1] = (v >>> 16) & 255; b[o + 2] = (v >>> 8) & 255; b[o + 3] = v & 255; }
function png(w, h, rows /* Uint8Array, h*(1+3w) with filter bytes */) {
  const raw = rows.length, MAX = 65535, nblk = Math.ceil(raw / MAX);
  const zlen = 2 + raw + nblk * 5 + 4;
  const out = new Uint8Array(8 + 25 + 12 + zlen + 12);
  out.set([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a], 0);
  let o = 8;
  const chunk = (type, len, fill) => {
    be32(out, o, len); const s = o + 4;
    for (let i = 0; i < 4; i++) out[s + i] = type.charCodeAt(i);
    fill(s + 4);
    be32(out, s + 4 + len, crc(out, s, s + 4 + len, 0));
    o = s + 4 + len + 4;
  };
  chunk('IHDR', 13, (p) => { be32(out, p, w); be32(out, p + 4, h); out[p + 8] = 8; out[p + 9] = 2; out[p + 10] = 0; out[p + 11] = 0; out[p + 12] = 0; });
  chunk('IDAT', zlen, (p) => {
    out[p++] = 0x78; out[p++] = 0x01;
    let a = 1, b = 0;
    for (let k = 0; k < nblk; k++) {
      const s = k * MAX, n = Math.min(MAX, raw - s);
      out[p++] = k === nblk - 1 ? 1 : 0; out[p++] = n & 255; out[p++] = n >>> 8; out[p++] = ~n & 255; out[p++] = (~n >>> 8) & 255;
      out.set(rows.subarray(s, s + n), p); p += n;
      for (let i = s; i < s + n; i++) { a = (a + rows[i]) % 65521; b = (b + a) % 65521; }
    }
    be32(out, p, ((b << 16) | a) >>> 0);
  });
  chunk('IEND', 0, () => {});
  return out.buffer;
}

// ---- the grab ------------------------------------------------------------
function grab(dev, path, step, box) {
  step = step || 1;
  const pp = Memory.alloc(8);
  pp.writePointer(ptr(0));
  let hr = vfn(dev, 0x48, 'int', ['uint', 'uint', 'uint', 'pointer'])(dev, 0, 0, 0, pp); // GetBackBuffer
  if (hr < 0) throw new Error('GetBackBuffer ' + hr);
  const bb = pp.readPointer();
  const desc = Memory.alloc(32);
  vfn(bb, 0x30, 'int', ['pointer'])(bb, desc); // GetDesc
  const fmt = desc.readU32(), ms = desc.add(16).readU32(), w = desc.add(24).readU32(), h = desc.add(28).readU32();
  const rel = (o) => vfn(o, 8, 'uint', [])(o);
  let src = bb, tmp = null;
  if (ms !== 0) {
    hr = vfn(dev, 0x70, 'int', ['uint', 'uint', 'uint', 'uint', 'uint', 'int', 'pointer', 'pointer'])(dev, w, h, fmt, 0, 0, 0, pp, ptr(0)); // CreateRenderTarget
    if (hr < 0) { rel(bb); throw new Error('CreateRenderTarget ' + hr); }
    tmp = pp.readPointer();
    hr = vfn(dev, 0x88, 'int', ['pointer', 'pointer', 'pointer', 'pointer', 'uint'])(dev, bb, ptr(0), tmp, ptr(0), 0); // StretchRect
    src = tmp;
  }
  hr = vfn(dev, 0x90, 'int', ['uint', 'uint', 'uint', 'uint', 'pointer', 'pointer'])(dev, w, h, fmt, 2, pp, ptr(0)); // CreateOffscreenPlainSurface, SYSTEMMEM
  if (hr < 0) { rel(bb); if (tmp) rel(tmp); throw new Error('CreateOffscreenPlainSurface ' + hr); }
  const off = pp.readPointer();
  hr = vfn(dev, 0x80, 'int', ['pointer', 'pointer'])(dev, src, off); // GetRenderTargetData
  if (hr < 0) { rel(off); rel(bb); if (tmp) rel(tmp); throw new Error('GetRenderTargetData ' + hr); }
  const lr = Memory.alloc(8);
  hr = vfn(off, 0x34, 'int', ['pointer', 'pointer', 'uint'])(off, lr, ptr(0), 0x10); // LockRect READONLY
  if (hr < 0) { rel(off); rel(bb); if (tmp) rel(tmp); throw new Error('LockRect ' + hr); }
  const pitch = lr.readS32(), bits = lr.add(4).readPointer();
  // `step` > 1 keeps every step-th pixel of every step-th line (bursts).
  // `box` [x0, y0, x1, y1] in a 1280x720 frame keeps only that part.
  const bx0 = box ? Math.floor(box[0] * w / 1280) : 0, by0 = box ? Math.floor(box[1] * h / 720) : 0;
  const bw = box ? Math.floor((box[2] - box[0]) * w / 1280) : w, bh = box ? Math.floor((box[3] - box[1]) * h / 720) : h;
  const ow = Math.floor(bw / step), oh = Math.floor(bh / step);
  const stride = 1 + 3 * ow, rows = new Uint8Array(stride * oh);
  for (let y = 0; y < oh; y++) {
    const line = new Uint8Array(bits.add((by0 + y * step) * pitch + bx0 * 4).readByteArray(bw * 4));
    let o = y * stride; rows[o++] = 0;
    for (let x = 0; x < ow; x++) { const i = x * step * 4; rows[o++] = line[i + 2]; rows[o++] = line[i + 1]; rows[o++] = line[i]; }
  }
  vfn(off, 0x38, 'int', [])(off); // UnlockRect
  rel(off); rel(bb); if (tmp) rel(tmp);
  const f = new File(path, 'wb'); f.write(png(ow, oh, rows)); f.close();
  return ow + 'x' + oh + ' of ' + w + 'x' + h + ' fmt ' + fmt + ' ms ' + ms;
}

let seen = 0, frame = 0;
// The game clock (eQuantControl +0x40, game ms, as record_tick.js reads it)
// goes into every grab line, so frames can be placed in game time.
let quants = null;
try {
  const nq = Process.getModuleByName('scene.dll').getExportByName('?NextQuant@eQuantControl@xScene@@QAEXXZ');
  Interceptor.attach(nq, { onEnter() { quants = this.context.ecx; } });
} catch (e) {}
const gameMs = () => { try { return quants ? quants.add(0x40).readU32() : -1; } catch (e) { return -1; } };
const pending = [];
Interceptor.attach(present, {
  onEnter() {
    frame++;
    if (frame % 5 === 0 && pending.length === 0) {
      try {
        const lines = File.readAllText(trig).split(/\r?\n/).map((s) => s.trim()).filter((s) => s.length);
        while (seen < lines.length) {
          const l = lines[seen++];
          // `burst NAME COUNT [STEP] [EVERY]`: COUNT grabs NAME_000.. one
          // every EVERY frames (default 1), STEP-times smaller (default 4),
          // e.g. to see which way a UI panel slides.
          // Four more numbers keep only that box of a 1280x720 frame.
          const b = /^burst\s+(\S+)\s+(\d+)(?:\s+(\d+))?(?:\s+(\d+))?((?:\s+\d+){4})?$/.exec(l);
          if (b) {
            const every = parseInt(b[4] || '1', 10);
            const box = b[5] ? b[5].trim().split(/\s+/).map(Number) : null;
            for (let i = 0; i < parseInt(b[2], 10); i++) pending.push({ name: b[1] + '_' + String(i).padStart(3, '0'), step: parseInt(b[3] || '4', 10), box, at: frame + 1 + i * every });
          } else pending.push({ name: l, step: 1, at: 0 });
        }
      } catch (e) {}
    }
    if (!pending.length || pending[0].at > frame) return;
    const { name, step, box } = pending.shift();
    let path = /[\\/]/.test(name) ? name : dir + '/m2oracle-' + Process.id + '-' + name;
    if (!/\.png$/i.test(path)) path += '.png';
    try {
      const dev = this.context.ecx.add(0x18).readPointer();
      const t0 = Date.now();
      const what = grab(dev, path, step, box);
      log('grabbed ' + path + ' (' + what + ', frame ' + frame + ', game ' + gameMs() + ' ms, ' + (Date.now() - t0) + ' ms, wall ' + Date.now() + ')');
    } catch (e) { log('grab ' + path + ' failed: ' + e); }
  },
});
log('grab.js loaded; trigger ' + trig);
