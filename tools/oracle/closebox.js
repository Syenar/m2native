// Close the mission script's message boxes as soon as they open (what a
// player clicking OK or Start at once does): the SC_MessageBox atom 0x6ea810
// goes on when its +0x2d (closed) is set while +0x2c (shown) is set
// (record_quests.js CLOSE_BOXES alone). Load in GameStateLevel.
'use strict';
let n = 0;
Interceptor.attach(ptr(0x6ea810), { onEnter() {
  const a = this.context.ecx;
  if (a.add(0x2c).readU8() && !a.add(0x2d).readU8()) { a.add(0x2d).writeU8(1); send({ msgboxClosed: ++n }); }
} });
