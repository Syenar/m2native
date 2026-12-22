# Effects

How the original runs `{fx}` entities: particle flows (pf.dll `xParticleFlow`), sprite views,
decals and lights (scene.dll), and the sprite animators they share (render.dll `xSprite`,
`eFXAnimator`, `eTimer`). Ported in `crates/m2-fx`. Addresses are virtual addresses in the
named DLL. Everything was read statically in the binaries and the shipped data (the game was
not run); [I] marks an inference, [?] an open point. ps.dll (`particle_system`) is left out:
one enabled use in the data (lich_aoe_control_attack, which spawns an entity).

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
  characters and prepends the default path; other relative names also land under
  `/texture/fx/` [I]; absolute names stay. `<name>.ebm` is read if present, else `<name>.dds`.

## Lifetime (scene FUN_1006aaf0)

Notify 7 starts group 0, plays the sound and computes the minimum lifetime (FUN_1006a900): the
largest delay-group start + animator timer base + spread over the **sprite views carrying the
view flag `notify_owner`**; no shipped sprite view has it, so it is 0 in practice. Notify 9
starts due groups (FUN_1006a810) and deletes the entity when it is not endless, the minimum
lifetime has passed, FUN_1006b1c0 allows it (not `fromfxeditor` and the entity has a raw id,
i.e. every spawned fx [I]) and the view walk FUN_1006b340 passes. The walk visits the bone's
views in order: a dead light ends it as deletable; sprite views (exact class) are not looked
at; any other view without F_DEAD ends it as not deletable; then child bones are walked. A
flow gets F_DEAD when its birth `time_to_live` runs out, so a flow without one, or a live
light, keeps the fx forever; sprite views live exactly as long as the rest of the fx.
Particles sit in a global pool (40000, g_PFMaxParticles) and finish their own lives after the
entity is deleted [I].

## Random numbers

One generator everywhere: s = s·0x7FF8A3ED + 0x2AA01D31 (u32) with a draw counter. Draws use
s>>8: u01 = (s>>8)·2^-24, signed = ((s>>8) − 2^23 + 0.5)·2^-23, `n`-way choice = (s>>8) mod n.
Each particle owns three seeds drawn at spawn from the global generator (DAT_10022f84) in the
order shared, render, quant. Before every evaluation the streams are reloaded from them: the
tick (FUN_100073d0) uses quant + shared, the paint (FUN_10004370) render + shared, and an op
draws from the stream of its pass mask (1 quant, 2 render, 3 shared; eDualOperator LoadEnd
0x1000fdb0). So every random op value is a per-particle constant: `test.random p` keeps a
fixed fraction, `split` a fixed branch, `effect.scale 0.065 0.015` a fixed size. Vector
samplers draw z, then y, then x (FUN_100012d0, FUN_100023d0).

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

**Spawn** (FUN_1000f070): pos = T, born = stage clock = now, init pass 1 runs with **dt = 1**
(so `effect.move` is an offset, `effect.acc` a start velocity). Without local_cs the n new
particles are spread along the emitter's path this tick, backdated and ticked for the rest of
the tick (position correction; the exact fractions are [I]). An opacity byte from the
map-edge fade is fixed at spawn.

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
{precized}{on_collision}`: below max(ground, water) the particle snaps up; from the second
evaluation the first contact bounces (xy·r, z·−r, or a reflection about the land normal) and
runs on_collision, later contacts zero the velocity.

**animate D {loop}{async}{entry {from}{to}{linear|peak|sqr|power p}}... {on_end}** (0x100115d0,
0x10011450): e = seconds since the stage started (+u01·D with async, mod D with loop), t =
min(e/D, 1); on_end runs on every evaluation once t = 1. linear from + (to − from)t; peak
rises to `to` at t = ½ and returns; sqr uses t²; power t^p. Entries are channels or
eEffectCustom effects with their own defaults (brightness from 1, scale from the current
scale, acc_z/speed from 0); `effect.move` and `effect.acc` interpolate each axis between two
sampled vectors (0x10002680, 0x10002930; `from` 0 when absent [I]).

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
center_axis) times 0.05, UVs inset by half a texel, strip order (x0,y0) (x0,y1) (x1,y0)
(x1,y1). Corner = (c·M)·O + pos with O: billboard = camera (right, −up, forward); trace = x
along the velocity, y = x × camera forward, z = x × y (CalcTraceMatrix render 0x10021740);
axis_x/y/z = the emitter rows (E0,E1,E2) / (E0,E2,E1) / (E2,E1,E0); horizontal = no rotation
at pos + (0,0,0.05). The frame channel picks the frame: f ≥ 0 is a tau over the total
duration, f < 0 a time −f. Opacity scales all four bytes for ADD and MOD2X, else alpha only.
Default layer: alpha when blend ≥ BLEND, else entity; alpha sprites are depth-sorted on the
camera depth of pos. **shape.skeleton** (0x1000d8f0, Paint 0x1000e1d0) draws one instance of
an `entity/fx/fx_meshes` def per particle, frame = frame channel × animation length, matrix =
M·O (origin: emitter rows swapped back; billboard: camera rows with M pre-rotated by Rx(π));
alpha ≠ 255 forces the alpha layer. `shape.none` and the default debug cross draw nothing.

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
`light` scales the rgb, red/green/blue replace them, visibility is alpha, bytes wrap; the
matrix (0x10018860) exists only when a transform channel is present.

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
(s>>8) mod 2^32−1; `asyncstart` bitmaps start at a random phase.
Decals (eDecalView, Cast 0x1002d1d0) force orientation normal with use_direction and use_scale
on, so they lie flat in world XY with yaw only, and are projected onto the terrain polygons
under them with UVs from world position (planar).

## Lights (scene loader FUN_10031f60, update FUN_100326a0)

Keys: type point|spot, animator, offset, intensity (1), radius (1), radius0 (0), angle, angle0
(deg), pulseperiod, effectonground, priority, falloff (old names range, phi, theta,
attenuation* are mapped or ignored). Each light has its own seeded generator. pos = bone +
offset, spot direction = bone row 0. With an animator: tau from its timer; when a set timer
ends without a pulse period the light dies for good; a pulse period restarts the animator
every R seconds. colour = round(byte·visibility/512)/255 per channel from highlight and
red/green/blue light channels; radius and radius0 × the `scale` channel; intensity ×
LocalLightIntensity.

## The port

`FxLibrary::get` loads and caches defs and bitmaps; `check_install` loads them all and counts
(no unknown keys, failures or missing bitmaps in the base game). `FxInstance` runs one
entity: `tick(dt_ms, world)` then `draw(view, out)` appends `Quad`s (world corners, UV, RGBA,
.dds path, blend, alpha ref, layer, target, sort depth), `FxLight`s and `MeshRequest`s.
Approximations: no map-edge fade or fog of war (opacity 255); one pool of 40000 per instance
without stealing; `kill_with_owner` ignored; alpha ref 128 for TEST; decals are one flat quad
with each corner dropped onto max(ground, water) + 0.02 instead of a terrain projection;
`auto_visible` reads "animating" as a running timer or looping frames; LocalLightIntensity
= 1; skeleton orientation speed uses the trace
rows, world the identity [I]; `change_flow` moves particles with the birth counts of their
first flow; particle_system views are not run.

## Open questions

1. Skeleton orientations `world` and `speed`; what the `notify_owner` flag does on flows.
2. Exact fractions and ms rounding of the emission position correction.
3. Default `test.position` radius; `force.damping` with τ ≤ 0.
4. Decal projection details (target list, FUN_10012fb0 with 0.1, `decal/bias`).
5. The sprite "animating" bits (sprite +0xe4 / +0xd0) behind auto_visible and decal re-cast.
6. Alpha-test reference values; whether ADD sprites are premultiplied in the shader.
7. Glow and refraction post-process passes; the weather .fx emitter.
8. How the game attaches fx to units and buildings (`FXAttachment`, exe not decompiled).
