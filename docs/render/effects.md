# Effects

How the original runs `{fx}` entities: particle flows (pf.dll `xParticleFlow`), sprite views,
decals and lights (scene.dll), and the sprite animators they share (render.dll `xSprite`,
`eFXAnimator`, `eTimer`). Ported in `crates/m2-fx`. Addresses are virtual addresses in the
named DLL. Everything was read statically in the binaries and the shipped data (the game was
not run); [I] marks an inference, [?] an open point. ps.dll (`particle_system`) is left out:
one enabled use in the data (lich_aoe_control_attack, which spawns an entity).

REA evidence ids used below (REA decompile-all manifests; `<x>-decomp <addr>.c` is the function file):

| short name | module | manifest evidence id |
|---|---|---|
| pf-decomp | pf.dll | ev_c77b84b247740463af303d3588d908b72ef5826dbdfc3433c1db8b440870229f |
| scene-decomp | scene.dll | ev_8570f4d5734f65091e4a56311f34f23fad6d754f0884abd8d885754bd2ef4196 |
| render-decomp | render.dll | ev_a9ab26d825ee914ec81e7aa6fe8d9efafaa2196c1e3aa9be0c96b2954f2e9b69 |
| io-decomp | io.dll | ev_b55a17bc72d18e4510fb40ec11e12041629abd81c0dfd17837462c809ca92064 |
| gembase-decomp | gembase.dll | ev_1cfb95c38748b0bc84cadf022c78dfd6734c26edaca497eeb54c3838b9cec4bc |

## Data

* fx defs are the `entity/**.def` files whose first node is `{fx ...}`: 584 in the base game,
  1215 flows, 14 sprite views, 2 decals, 73 lights, 13288 operators.
* `{##...}` and `{##+...}` subtrees are disabled and skipped by the reader; `{#+...}` is an
  enabled editor marker (io.dll SkipBlock 0x10018980). Disabled code is common: the main flow
  of land_fx/firefly.def is disabled. Key names are matched case-insensitively [I].
* A random parameter R (gembase eRandomParameter 0x1000c720) is `k a` (constant), `k a s`
  (a ± s) or `k "a b"` (uniform in [a, b], stored as centre and half-width). A sample is
  base + spread·u with a signed draw u; **a spread of 0 consumes no draw**.
* The fx root (scene FUN_1006ae50) pushes `/texture/fx/` as the bitmap default path, then
  reads `sound`, `fire`, `fromfxeditor`, `endless`, `storeable`, `ground`, `delay R` and
  views by class name (`particle_flow`, `sprite`, `decal`, `light`, `particle_system`).
  Each `delay` opens a new group: the views after it start once the sum of the delays so
  far has passed. Clones re-roll the delays (FUN_1006ada0).
* Sprite names (render xBitmap::ExpandName 0x10005710): `$/x` drops its first two
  characters and prepends the default path; `#name` is looked up in the presets; other
  names go through the repository name, and relative ones also land under `/texture/fx/`
  [I]; absolute names stay. `<name>.ebm` is read if present, else `<name>.dds` [unconfirmed].

REA evidence: io-decomp 0x10019ab0.c (eReader::Get: a block whose opener, less its first two
characters, still holds `#` is skipped), 0x10018490.c, 0x10018980.c; gembase-decomp 0x1000c720.c
(Load), 0x1000c630.c (`"a b"` → centre (a+b)/2, half-width b − centre); pf-decomp 0x100023d0.c (no
draw when the spread is 0); scene-decomp 0x1006ae50.c (keys, `/texture/fx/`, delay groups; flags
endless 1, fromfxeditor 2, fire 4), 0x1006ada0.c; render-decomp 0x10005710.c. Counts are shipped data.

## Lifetime (scene FUN_1006aaf0)

Notify 7 starts group 0, plays the sound and computes the minimum lifetime (FUN_1006a900): the
largest delay-group start + animator timer base + spread over the **sprite views carrying the
view flag `notify_owner`**; no shipped sprite view has it, so it is 0 in practice. Notify 9
starts due groups (FUN_1006a810) and deletes the entity when it is not endless, the minimum
lifetime has passed, FUN_1006b1c0 allows it (not `fromfxeditor` and the entity has a raw id,
i.e. every spawned fx [I]) and the view walk FUN_1006b340 (through FUN_1006b430) passes. The walk visits the bone's
views in order: a dead light ends it as deletable; sprite views (exact class) are not looked
at; any other view without F_DEAD ends it as not deletable; then child bones are walked. A
flow gets F_DEAD when its birth `time_to_live` runs out, so a flow without one, or a live
light, keeps the fx forever; sprite views live exactly as long as the rest of the fx.
Particles sit in a global pool (40000 [unconfirmed], g_PFMaxParticles) and finish their own
lives after the entity is deleted [I]. When the pool is full a new particle frees a random live
one (up to 10 quant-stream draws, pf 0x1000fa80) after a "pool overflow" warning.

REA evidence: scene-decomp 0x1006aaf0.c (notify 7, 9; delete needs !endless, now ≥ +0x50 and
FUN_1006b1c0 = 0), 0x1006a900.c, 0x1006a810.c, 0x1006b1c0.c (0 when not fromfxeditor and the
entity string at +0x84 is set), 0x1006b430.c, 0x1006b340.c (a light whose byte +0xe8 is set
stops the walk as deletable; other non-sprite classes without F_DEAD clear it); pf-decomp
0x1000fa80.c. The `g_PFMaxParticles` name: CLI search ev_fb3d8f16cbebaa69d1d4cbc03501dfd4a58e894295e7f8002a546fcc235c90aa
(string 0x10017fd4), xrefs ev_9bce650d81a9341a56921895b340a353f677e4b0943ac67ac2aea0bc97e3e6d8
(one use at 0x10014bc5), read-bytes ev_51d65d9da463e654e3b311d44257fd69d208b8f5c8d6e680e524217f09cdefa0,
ev_71afafe14bd6d2e23c03857e07fa2f56d8a3e2c2c481e37cac774674d2c2045e,
ev_1af8c077284aadd9c3d42579d45510425f4eb23973e888a26ff32af5a68eac0c,
ev_d053b70231a97280a41d12c7b8fdefef7526da6514733fdeee3b1427d336d6bd (it registers a setting; its
default value was not found in the binary). The flag behind `notify_owner` (DAT_101a9cc0) was
not tied to its name with REA [unconfirmed].

## Random numbers

One generator everywhere: s = s·0x7FF8A3ED + 0x2AA01D31 (u32) with a draw counter. Draws use
s>>8: u01 = (s>>8)·2^-24, signed = ((s>>8) − 2^23 + 0.5)·2^-23, `n`-way choice = (s>>8) mod n.
Each particle owns three seeds drawn at spawn from the global generator (DAT_10022f84) in the
order shared, render, quant. Before every evaluation the streams are reloaded from them: the
tick (FUN_100073d0) uses quant + shared, the paint (FUN_10004370) render + shared, and an op
draws from the stream of its pass mask (1 quant, 2 render, 3 shared; eDualOperator LoadEnd
0x1000fdb0). So every random op value is a per-particle constant: `test.random p` keeps a
fixed fraction, `split` a fixed branch, `effect.scale 0.065 0.015` a fixed size. Vector
samplers draw z, then y, then x (FUN_100023d0).

REA evidence: pf-decomp 0x1000f500.c (three draws from DAT_10022f84 into +0x20 shared, +0x1c
render, +0x18 quant), 0x1000bac0.c (calls it at spawn), 0x100073d0.c (+0x18 → DAT_100230fc,
+0x20 → DAT_1002310c), 0x10004370.c (+0x1c → DAT_10023104), 0x1000fdb0.c (mask 1/2/3 →
DAT_100230fc/DAT_10023104/DAT_1002310c), 0x100023d0.c (z, y, x; signed draw with 2^-23),
0x10011450.c (u01 with 2^-24), 0x1000b0b0.c (`(s>>8) mod n`). Corrected: FUN_100012d0 is a
string-table lookup, not a vector sampler.

## Particle flows

A flow (view loader FUN_1000ed10, flow loader FUN_10012a90) has `offset`, `axis_z`,
`local_cs`/`local`, `birth`, and the blocks `init`, `common`, `stages {"name" {...}}` (stages
numbered from 1, 0 = none). Each block is split into a simulation list (pass 1) and a paint
list (pass 2); containers (`test.*`, `split`, `animate`, `tag`) appear in both.

**Emitter** (FUN_1000eac0): T = bone position + offset (world space, not rotated); rotation =
identity with `axis_z`, else the bone rows with rows 0 and 2 swapped. Velocity = ΔT/dt.

**Birth** (FUN_100101b0, keys limit, batch, speed /s, time_to_live s, kill_with_owner): the
first call sets start = now and acc = batch; later, with ttl > 0 and now − start ≥ ttl the
flow is F_DEAD. acc = speed == 0 ? limit : acc + speed·dt; cap = pool free, also ≤ limit −
alive when limit > 0; n = min(cap, trunc acc); fewer than `batch` gives none; without batch
acc −= n, with batch exactly `batch` are born and acc = 0. Speed 0 keeps `limit` alive.

**Spawn** (FUN_1000f070, per particle FUN_1000bac0): pos = T, born = stage clock = now, init pass 1 runs with **dt = 1**
(so `effect.move` is an offset, `effect.acc` a start velocity). Without local_cs the n new
particles are spread along the emitter's path this tick, backdated and ticked for the rest of
the tick (position correction; the exact fractions are [I]). An opacity byte from the
map-edge fade (round(WorldBoundOpacity·255)) is fixed at spawn.

**Tick** (FUN_1000f7a0): common pass 1, then the stage's pass 1 with the stage as it is after
common; a pending delete frees the particle, a pending stage change restarts the stage clock;
pos += vel·dt (explicit Euler, nothing implicit: no gravity, drag or lifetime); queued
`collide.land`; with local_cs the particle is carried rigidly by the emitter's motion.

**Operators.** Control: `stage`, `delete`, `randomize`, `change_flow`, `tag`/`untag`
`{on_changed}`, `test.tagged`/`not_tagged`/`stage`, `test.age T {test_type older|younger|range}
{time stage|born}`, `test.position sphere_inside|outside {radius}`, `test.random p`,
`test.speed`, `split {branch}...`. Position (overwrite pos): `position.sphere R {hollow}
{angle}`, `position.cylinder R {hollow}{height}`. Velocity: `speed.radial S {application
origin|axis}`, `speed.tangent`, `speed.cone S {angle 30}{hollow}`, `speed.owner`,
`effect.acc`, `effect.acc_z`, `effect.speed` (sets |vel|). Position per second:
`effect.move`, and the forces `force.wind k`, `force.attraction k` (constant-speed pull to T
or the emitter axis) and `force.tangent` — these three move the position, not the velocity;
`force.damping τ` scales vel by exp(−dt/τ). `collide.land {restitution}{real_reflection}
{precized}{on_collision}`: below max(ground, water) the particle snaps up (water only on
water cells of the heightmap; `precized` takes the precise land altitude and no water); from the second
evaluation the first contact bounces (xy·r, z·−r, or a reflection about the land normal) and
runs on_collision, later contacts zero the velocity.

**animate D {loop}{async}{entry {from}{to}{linear|peak|sqr|power p}}... {on_end}** (0x100115d0,
0x10011450): e = seconds since the stage started (+u01·D with async, mod D with loop), t =
min(e/D, 1); on_end runs on every evaluation once t = 1. linear from + (to − from)t; peak
rises to `to` at t = ½ and returns; sqr uses t²; power t^p. Entries are channels or
eEffectCustom effects with their own defaults (brightness from 1, scale from the current
scale, acc_z/speed from 0); `effect.move` and `effect.acc` interpolate each axis between two
sampled vectors (0x10002680, 0x10002930; `from` 0 when absent [I]).

REA evidence: pf-decomp 0x1000ed10.c, 0x10012a90.c (loaders), 0x1000eac0.c (T = bone position +
offset unrotated; identity with `axis_z`, else bone rows 0 and 2 swapped), 0x1000f070.c
(velocity ΔT/dt, emission spread), 0x1000bac0.c (spawn with dt = 1.0), 0x100101b0.c and CLI
instructions ev_08f490f8b1555f0a0fa92655c3147fd0a7305bdfd1427742ea9ba9f3764e766a (birth: n <
batch returns 0, with batch acc = 0), 0x1000f7a0.c (tick, Euler step, local_cs carry; owner
gone with kill_with_owner marks delete), 0x10010dd0.c (collide.land), 0x100092c0.c (`angle` in
degrees), 0x10011450.c (animate evaluation: async u01·D, fmod with loop, on_end when t ≥ 1),
0x100115d0.c (animate loader: `loop`, `async`, `from`, `to`, `on_end`). The other operator
formulas were not re-read one by one in this audit [unconfirmed].

## Paint

Channels (alpha, red, green, blue, prescale_xyz, scale_xyz, preshift_xyz, shift_xyz,
prerotate_xyz, rotate_xyz, frame; defaults 255, 1 or 0; colours ×255 and rotations deg→rad at
load) are set by `effect.<channel>`, `effect.color 0xAARRGGBB` (rgb only), `effect.brightness`
(rgb ×k), `effect.scale`, `effect.scale_xy` and `effect.anm_frame [reverse]` (frame = t or 1−t
inside animate, 0 outside; `[auto]` gives −seconds, a time). The colour (FUN_10011a10) starts
white and each present channel becomes trunc(v) & 0xFF: **bytes wrap, they do not clamp**.
The model matrix M (FUN_10011ba0) applies prescale, prerotate x/y/z, preshift, scale, rotate,
shift in that order.

**shape.sprite** (Load 0x1000cc90, batch 0x1000d290): `sprite`, `layer`, `target
scene|glow|refraction` (a list), `orientation`, `blend_mode`, `center_axis`. The quad is the
frame's pixel rectangle around the hot spot (.ebm Axis, or the integer centre with
center_axis) times 0.05, UVs inset by half a texel [unconfirmed], strip order (x0,y0) (x0,y1) (x1,y0)
(x1,y1). Corner = (c·M)·O + pos with O: billboard = camera (right, −up, forward); trace = x
along the velocity, y = x × camera forward, z = x × y (CalcTraceMatrix render 0x10021740);
axis_x/y/z = the emitter rows (E0,E1,E2) / (E0,E2,E1) / (E2,E1,E0); horizontal = no rotation
at pos + (0,0,0.05). The frame channel picks the frame: f ≥ 0 is a tau over the total
duration, f < 0 a time −f. Opacity o scales all four bytes for ADD and MOD2X (blend codes 4
and 6 of the material), else alpha only: byte' = round(byte·o·(1/255)), capped at 255 (not a
floor). Default layer: alpha when blend ≥ BLEND, else entity [unconfirmed]. The sprite batch
keeps the smallest camera depth of pos over its particles; that this is the alpha sort key is
[I]. **shape.skeleton** (0x1000d8f0, Paint 0x1000e1d0) draws one instance of
an `entity/fx/fx_meshes` def per particle, frame = frame channel × animation length, matrix =
M·O (origin: emitter rows swapped back, no translation; billboard: camera rows with row 1
negated and M rotated by Rx(π); `world` and `speed` both keep the identity rows), then + pos;
alpha ≠ 255 forces the alpha layer. `shape.none` and the default debug cross draw nothing.
Port (round 3): `Effects::mesh` loads the def's model once and draws it at the particle
matrix in its bind pose (the animation frame is not played [I]); the particle alpha
multiplies the opacity and moves opaque draws to alphazwrite; the def's UV animation and
luminosity overrides apply (render/materials.md). Fx lights become the renderer's local
lights (rendering.md); `{target glow}` sprites draw into the glow pass only [I].

REA evidence: pf-decomp 0x10011a10.c (bytes truncate and wrap), 0x10011ba0.c (matrix order),
0x1000cc90.c, 0x1000d290.c (orientation switch 0 billboard, 1 trace, 2–4 axis rows, else pos +
(0, 0, 0.05); frame by tau or −time; opacity; GetDepth min), 0x10005cb0.c (trace: to = pos +
unit velocity·w·0.05, so row 0 is unit), 0x10005ad0.c (row swap), 0x10005b90.c (rounded scale
of four bytes), 0x1000d8f0.c (orientation world 0, origin 1, billboard 2, speed 3),
0x1000e1d0.c (only 1 and 2 turn the mesh); render-decomp 0x10021740.c, 0x10021920.c
(CalcTraceMatrix). Corrected: `speed` was documented as the trace rows; the opacity scale was a
floor in the port.

## Sprites and animators (render.dll)

`.ebm`: `{axis cx cy}`, `{blend mode}`, `{animation play reverse loop pingpong asyncstart}`
(bitmap flags 0x40/0x80/0x100/0x200/0x400) and `{frame "file" ms}`; frame times are whole
milliseconds, cumulative, the index clamps to the last frame (0x10001710/0x10001790).
`xSprite::Load` (0x10012c50): `{sprite "name" {material simple {diffuse "tex" {Axis}}{Blend}}
{timer}{highlight 0xAARRGGBB}{channel}...}`. Animator channels: light, redlight, greenlight,
bluelight, visibility, prescalex/y, scale, scalex/y, preturn, turn, preshiftx/y/z, shiftx/y/z,
each `N` or `[N] {const|linear|power|npower|peak {min}{max}{pow}{value}}` (FUN_10018fb0;
turns deg→rad, colours ×255). Functionals over tau (0x10018590): linear a + (b−a)t, power
sign·|a + (b−a)t|^p, npower a + (b−a)t^p, peak a → b → a. eTimer (`{mode play|loop|pingpong|
reverse}{duration D}`, Tau 0x100196e0, ms): play ends after D, loop tau = (e mod (D+1))/D,
pingpong has period 2D; without a timer tau = 1. Update (0x10018cc0): colour = highlight,
red/green/blue replace their bytes, `light` then scales each rgb (channel value or highlight
byte), visibility is alpha, bytes wrap; the matrix (0x10018860) exists only when a transform
channel is present.

REA evidence: render-decomp 0x10001710.c, 0x10001790.c (cumulative, clamp to last; tau × total
at +0x5c), 0x10012c50.c, 0x10018fb0.c (functional keys; channels 10–11 ×π/180, 1–4 ×255),
0x100193b0.c (`timer`, `highlight`, channel by name), 0x10018590.c (const, linear, power with
sign, npower, peak), 0x100196e0.c (flags 1 reverse, 2 loop, 4 pingpong; play/loop
e mod (D+1), pingpong period 2D), 0x10018cc0.c, 0x10018860.c (prescale x/y, preturn,
preshift, scale or scalex/y, turn, shift). Channel names and indices: render read-bytes
ev_c00fb325b456f0c7a455fed2ef21af9d187d8785b97362f7e45cd11a262ad2e3 (table 0x100657b8: name
pointer, index) and ev_bc49d2bbc44a62c13afe4e9e9d50fc4a966d5efe96706b5b13ed35f3df3f5667 (names
0x100656fc–0x10065778). The `.ebm` keys and bitmap flag bits were not re-read [unconfirmed].

## Sprite views and decals (scene.dll)

`{sprite {sprite ...}{orientation}{offset}{layer}{ground}...}` (eSpriteView::LoadLocal
0x10034270): the sprite's pixels ×0.05 without UV inset. Placement (GetMatrix 0x10034670):
the bone matrix, offset added in world space, with `ground` the land/water height under it.
normal keeps the bone matrix (yaw only with use_direction, uniform |row 0| with use_scale),
normalxy the same, normalxz/normalyz swap rows 1↔2 / 0↔2, billboard uses the camera rows,
trace the trace rows of the bone's x row (render 0x10021920; the rotation is dropped, so the
quad runs along the bone's facing). Default orientation: normal on the ground, else
billboard [I]. Corner = (c·M_anim)·O·W_R + W_T. View
flags: `auto_visible` hides the view while its sprite is not animating (Paint 0x10034540),
`night_only` stops the animation by day (0x100344a0). The animator seed is the global draw
(s>>8) mod 2^32−1 [unconfirmed]; `asyncstart` bitmaps start at a random phase [unconfirmed].
Decals (eDecalView, Cast 0x1002d1d0) force orientation normal with use_direction and use_scale
on, so they lie flat in world XY with yaw only, and are projected onto the terrain polygons
under them with UVs from world position (planar).

REA evidence: scene-decomp 0x10034270.c (keys `offset`, `sprite`, `orientation` normal,
normalxy, normalxz, normalyz, billboard, trace), 0x10034670.c (offset added to the world
translation; `ground`: LandAltitude then Waterize, then + offset z; case 1 normal with
use_direction/use_scale, 2 billboard identity rows, 3 trace via CalcTraceMatrix of the bone x
row with zero origin, 5 and 6 row swaps), 0x10034540.c (`auto_visible` returns unless sprite
bit +0xe4 or +0xd0 is set), 0x100344a0.c (`night_only` clears F_ANIMATING by day),
0x1002d1d0.c (decal cast; details in `land.md`).

## Lights (scene loader FUN_10031f60, update FUN_100326a0)

Keys: type point|spot, animator, offset, intensity (1), radius (1), radius0 (0), angle, angle0
(deg), pulseperiod, effectonground, priority, falloff (old names range, phi, theta,
attenuation* are mapped or ignored). Each light has its own seeded generator. pos = bone +
offset, spot direction = bone row 0. With an animator: tau from its timer; when a set timer
ends without a pulse period the light dies for good; a pulse period restarts the animator
every R seconds. colour = round(byte·visibility/512)/255 per channel from highlight and
red/green/blue light channels; radius and radius0 × the `scale` channel; intensity ×
LocalLightIntensity.

REA evidence: scene-decomp 0x10031f60.c (the keys above, `range`, `phi`, `theta`,
`attenuation0/1/3`; angles ×π/180), 0x10031ed0.c (ctor: intensity 1, radius 1, radius0 0),
0x100326a0.c (own randomizer seeded from +0x5c; pulse period R restarts; timer over without a
pulse: notify 2 and byte +0xe8 = 1; colour round(round(c)·visibility/512)/255; scale channel on
radius and radius0; offset on the world translation; direction = bone row 0).

## Refraction layer (traced)

A sprite with `{target refraction}` (or `scene refraction`) is the same sprite put into the
`refraction` operation (pf 0x1000cc90 keeps it at +0x70, operation id "refraction" at +0x74)
[O]. The layer sits after `glow` and before `pp_bloom` (render/materials.md "Frame order").
render.dll [O, REA decompile ev_3e681a81… (0x1004d800), ev_2a75a39d… (0x1004da00)]:

* Init (0x1004dac0), only when the cvar `refraction` (DAT_100a6630, 0x1004dc00) is on:
  `postprocess/refraction` VS and PS and a target texture `CreateTargetTexture(1, 0x15)`
  (A8R8G8B8). The layer runs only with primitives and the cvar on (0x1004dbd0).
* RenderBefore (0x1004da00): every primitive gets +0x60 = 1 and its material set up again;
  the current frame is copied into the target texture (xPostProcess::Copy); the render
  target becomes a temporary surface with the scene's depth buffer, cleared to D3DCOLOR
  0x008080ff (a flat normal, alpha 0). The sprites then draw there with their own
  materials.
* RenderAfter (0x1004d800): the temporary surface is copied to temporary texture 0, the
  default target is set, Z off, Z write off, alpha test on with reference 0 and GREATER,
  alpha blending off; s0 = the normals, s1 = the frame copy, both clamped; PS c1.x =
  DAT_100a6660, a full-screen quad. refraction.hlsl: `n = tex(normals, uv)`,
  `tc = uv + normalize(n.rgb·2 − 1).xy · refractionScale`, output the frame copy at `tc`
  with alpha `n.a · tex(normals, tc).a`. DAT_100a6660 is 0 in the file and 0.05 in the
  running game [R: Frida read of render.dll+0xa6660, ev_145af512…], so a cvar or the
  options set it.

Port (`post::Refraction`, gpu.rs after the glow): the draws of refraction quads
(`refraction_only`) are skipped in the main pass and drawn into a frame-sized target
cleared to (128, 128, 255, 0) with the scene's depth (multisampled when the frame is),
with pipelines that blend and write alpha with D3D's shared factors (`blend_state_alpha`);
the frame was copied out before; a full-screen pass writes the bent copy back where the
alpha product is above 0. It needs the bloom's off-screen frame: with bloom off the layer
is skipped [deviation]. The sprites keep the scene's frame constants (haze, fog of war)
[I: what +0x60 = 1 changes was not read]. Not compared with real frames yet.

## The port

`FxLibrary::get` loads and caches defs and bitmaps; `check_install` loads them all and counts
(no unknown keys, failures or missing bitmaps in the base game). `FxInstance` runs one
entity: `tick(dt_ms, world)` then `draw(view, out)` appends `Quad`s (world corners, UV, RGBA,
.dds path, blend, alpha ref, layer, target, sort depth), `FxLight`s and `MeshRequest`s.
Approximations: no map-edge fade or fog of war (opacity 255); one pool of 40000 per instance
without stealing; `kill_with_owner` ignored; alpha ref 128 for TEST; decals are one flat quad
with each corner dropped onto max(ground, water) + 0.02 instead of a terrain projection;
`auto_visible` reads "animating" as a running timer or looping frames; LocalLightIntensity
= 1; each sprite particle quad carries its own camera depth (the original batch keeps the
smallest); `change_flow` moves particles with the birth counts of their
first flow; particle_system views are not run.

## Open questions

1. What the `notify_owner` flag does on flows.
2. Exact fractions and ms rounding of the emission position correction.
3. Default `test.position` radius; `force.damping` with τ ≤ 0.
4. Decal projection details (target list, FUN_10012fb0 with 0.1, `decal/bias`).
5. The sprite "animating" bits (sprite +0xe4 / +0xd0) behind auto_visible and decal re-cast.
6. Alpha-test reference values; whether ADD sprites are premultiplied in the shader.
7. The weather .fx emitter (glow and refraction passes are traced above and in
   render/materials.md).
8. How the game attaches fx to units and buildings (`FXAttachment`, exe not decompiled).
