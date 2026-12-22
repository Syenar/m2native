# The in-game camera

How the original drives its camera; ported in `crates/m2-render/src/camera.rs`. The math is
`xRender::eCamera`; `app: xSceneControl::eCameraControl`/`eSceneControl` handle input, the
map clamp and the lift volume; the Majesty 2 controller (`exe:`, M2CameraControl.cpp) adds
the pitch rule, start position, key scroll and lift. Addresses are render.dll unless marked
`app:`, `scene:` or `exe:`. Everything is traced (read statically in the binaries; the game
was not run) unless marked inferred. The x87 code rounds to f32 only on stores; the port
computes in f64 and rounds at the same stores. The game uses row vectors (`p·M`); glam
matrices are their transposes, so `to_cols_array()` lists the game's 16 floats.

## Frame

Input is applied first: in `xUi::Update` the wheel (`app:` 0x10005260) and the middle drag
(`app:` 0x10005e30) change distance and angles at once. After the game tick,
`eSceneControl::UpdateCamera` (`app:` 0x100058f0) runs the controller (`exe:` 0x4cbfb0)
with dt = min(wall-clock ms·0.1, 50) centiseconds (1.0 on the first call):

1. Copy `cam_invertMouseWheel` to app.dll. Unless the gate (0x4cabf0: console closed,
   scene present, dialog state) passes and no map jump (+0xd0) runs: Follow(0, 0), clear
   the move integrator, return. Pending edge-scroll pixels (+0x14/+0x18) also cancel
   follow and the integrator, but the frame goes on.
2. Edge-scroll ramp (0x4caf90), key scroll (0x4cb950, behind UI checks), grab-pan with
   both buttons (0x4cb7e0, not under `DisableControl`).
3. Pitch rule (0x4cb380) on the current pitch and distance; applied in step 6.
4. Base update (`app:` 0x1000e020): edge-scroll pixels via `CalculateScroll` (0x1000d390),
   the move integrator and follow; with `cam_clip` target xy is clamped per axis to the
   user clipper's camera rect (`ClipperUser()+0x20`, `scene:` 0x100c66c0), else to
   ±30000; if anything changed, `SetCameraPosition` (0x1000d330) rebuilds keeping z.
5. Lift (0x4cb730): with `cam_clip` and `cam_liftAuto` 0, target z = the lift depth
   around the eye of the **last rebuild** (one frame behind); rebuild if it changed.
6. `ViewAngle(rule pitch)`, which rebuilds.

`cam_clip` (`app:` 0x1003159c, default 1, in no .con) is not a clip plane: it enables the
distance and pitch limits, the map clamp, the pitch rule and the M2 lift.

## eCamera

Fields: pitch (view angle above the ground) +0x0c, yaw +0x10, fov +0x14, distance +0x18,
MaxHeight/MinHeight +0x1c/+0x20, viewport +0x24/+0x28, target +0x2c, DisableUpdate +0x39,
WideScreenCorrect +0x3a, eye +0x3c, far/near +0x88/+0x90 (overrides +0x8c/+0x94), bias
+0x98, ConstantZRange +0x9c. The constructor (0x10020c90) sets pitch 35°, distance 100 and
heights 25.6/0; `cameraPerspective` (0x100607c0) gets fov 65° (`0x3f91361e`) and
WideScreenCorrect. No .con sets the fov.

`Update` (0x10021180) runs from every setter unless DisableUpdate is set (`Position` and
`ViewPortSize` skip unchanged values):

* eye = target + d·(sin yaw·cos p, cos yaw·cos p, sin p), from the f32 sines and cosines
  of f32(π/2 − yaw) and f32(π/2 − p): yaw 0 puts the eye on the +Y side, looking to −Y.
* BuildView (0x10020f00 → 0x10020460) is LookAtLH with +Z up (glam `look_at_lh`): dir =
  normalize(target − eye), right = normalize(Z × dir), up = dir × right, translation
  −(axis·eye). Straight down, right is +X turned by roll −yaw about dir (0x10021f10).
* Then BuildZRange, BuildProjection and BuildXform (0x10020710: XForm = View·Proj by the
  imported `Matrix44::SetMultiply`, its inverse, the frustum). RenderBefore (0x10051e70)
  uploads transpose(XForm) to VS c9–c12.

## Near and far: BuildZRange (0x10020960)

Skipped for fov 0 or ConstantZRange. With hf = fov/2, c = π/2 − p, eyeZ = sin(p)·d +
target.z:

* near = cos(hf)·(eyeZ − MaxHeight)/cos(c − hf), far = cos(hf)·(eyeZ − MinHeight)/
  cos(c + hf): where the frustum's lower and upper edges meet the highest and lowest
  ground, the edges taken at fov/2 = 32.5° (wider than the real vertical 25.5°).
* near = max(near, 0.4 if d < 25 or p < 10° else 5); far = d + 5000 if far ≤ 0 or
  near ≥ far, else min(far, d + 5000). Non-zero overrides replace either plane.
* With neither override set and the haze on (0x10092f84), `eHaze::Update` (0x1004bb30)
  runs and far = min(far, haze end), end = MinEnd·scale (0x10092f50) + max(0, d − 100).

Start state (p 0.76, d 43.6, target z 0, heights 0/25.6): eyeZ 30.037, near 3.856 → **5**,
far **132.234**. The heights only grow: `scene: eLand::UpdateCameraByHeightmap`
(0x100a4490; on eLand event 0x3304 and after building placement, `exe:` 0x54e8b0) sets
Min = min(Min, heightmap min − 0.25) and Max = max(Max, heightmap max).

## Projection and depth bias

BuildProjection (0x10020810): f = tan(fov/2), times 0.75·w/h with WideScreenCorrect;
m00 = 1/f, m11 = (w/h)/f, Q = far/(far − near), m22 = Q, m23 = 1, m32 = −Q·near, m33 = 0
(LH, depth 0..1, no half-pixel offset). So m11 = 2.0929141 (`0x4005f24e`) at every aspect,
a fixed vertical fov of 51.08°; m00 = 1.5696856 at 4:3 (65° across) and 1.1772642 at 16:9
(80.7°). Fov 0 is an orthographic branch the game never takes. w and h are the viewport,
set on both static cameras at device init (0x1004ddf0), presumably the back buffer
(inferred).

RenderBefore and SetupProjMatrix (0x10051e10) pass the layer description's +0x1c to
`SetDepthBias` (0x10020e90). With `r_useDepthBias` 0 (0x100a8c40, the default)
BuildProjection post-multiplies Translate(0, 0, −bias·`r_scaleBias`·`0x37800080`); with
`r_scaleBias` 1 and the constant 1/65535, NDC depth moves by −bias/65535.

## Water reflection camera

With `reflection_type` 2, `scene:` 0x100a00c0 takes the plane (0, 0, 1, −w), w =
WaterAltitude, copies `cameraPerspective` into the reflection camera with NearZOverride
0.5 and FarZOverride = haze end (haze +8), and calls `MakeReflective` (0x10021a40). That
mirrors target and eye, sets View = Reflect·View (glam `view * mirror`: negate the z
column, add 2w·z to the translation) and rebuilds z range, projection, XForm and frustum.
So the reflection camera has the main fov and viewport, near 0.5 and far = haze end; its
planes see the mirrored target height and, with the near override set, no haze clamp. With
a haze end of 0, far is the geometric plane (inferred).

The pass (0x100477d0) sets bias 0, then each layer's, and sets user clip plane 0 from the
water plane through the transposed matrix at 0x100a60e4 (presumably to clip space,
inferred). `xWater::AddPrimitive` (0x10047980) swaps CCW and CW for the copied draws
(materials.md).

## M2 pitch rule (`exe:` 0x4cb380)

State: angle, distance, init flag, alpha (constructor −1, −1, `cam_clip`, 0). Without
`cam_clip` it clears init and returns the pitch; the next call resets (0x4cb2a0) or
consumes the restored flag (+0xa0). Otherwise ("changed" = by more than 1e-5, f32):

1. Nothing changed: keep the pitch.
2. s = (d − dMin)/(dMax − dMin); outside 0..1 it warns, puts d back at 80% zoom (no
   rebuild) and uses 0.8. viewA = MinA + (MaxA − MinA)·s, viewB = MinB + (MaxB − MinB)·s;
   if B < A then A = B; A = max(A, viewAngleMin); B = min(B, viewAngleMax). The bands are
   radians: [0.6, 0.87] at d 18, [0.8, 1.0] at d 50, [0.76, 0.974] at d 43.6.
3. |A − B| ≤ 1e-5: alpha 0, pitch A.
4. Distance changed: if the pitch is the rule's own, pitch = A + (B − A)·alpha (alpha
   kept) and the stored distance = clamp(d); if the user also turned, their pitch is kept
   for this frame only.
5. Pitch changed: pitch = clamp(pitch, A, B), alpha = its place in the band (bad: 0 or 1).

## Start position (`exe:` 0x4cbdf0)

`GameStateCameraInitHelper` (0x452cf0) calls it with FindCastle (0x63e810) unless a save is
restored; the reset handler 0x4cc180 (events 0x3315/0x3306) calls it with no entity,
which skips target and yaw. With the restored flag (+0xa0, event 0x6ad0f2) set it only
clears the flag and adds 0.5° to the pitch. Otherwise:

1. DisableUpdate, Follow(0, 0), clear the move integrator, and reset (0x4cb2a0): alpha
   0.5; d = dMin + 0.8·(dMax − dMin) = 43.6 (an f32 tie, 43.59999847); pitch 80% of the way
   between the band midpoints with the bands times π/180 as if degrees (0.015 with
   camera.con's radians).
2. Target = the castle's `door_p` bone (0x5441b0) and yaw = acos(|Δy|/|castle − bone|)
   (3D length); without the bone, target = the castle and the yaw stays. A bone on the
   castle origin divides by zero; the port keeps the yaw.
3. `Rotate(0.001, 0.001)`: the pitch rises to 0.6 and the yaw drops by 0.001.

The next update's rule clamps 0.6 into [0.76, 0.974], giving **d 43.6, pitch 0.76,
alpha 0**; the lift then sets target z.

## Input and lift

* Wheel: `OnScroll` ignores it while the middle button is held or `DisableControl`
  (0x1003144c) is set; otherwise it stops camera motion and zooms 2.5 per notch (Ctrl 7.5,
  Shift 0.5; notches = trunc(−ΔZ/120) from the DirectInput poll, `app:` 0x10010cd0).
  Forward is closer; `cam_invertMouseWheel` flips it. `Zoom` (0x1000da20) clamps to
  [dMin, dMax] (≥ 0.5 without `cam_clip`) and rebuilds; there is no smoothing.
* Middle drag: each mouse move stops camera motion and sends the pixel delta × 0.2°
  (`0x3b64c388`) per axis through a 3-sample moving average (0x10006de0), then `Rotate`
  (0x1000dac0): yaw −= x (no wrap), pitch += y clamped to [viewAngleMin, viewAngleMax]
  (1°–90° without `cam_clip`). The filters re-arm (+0xdc, `CreateMouseIntegrator`
  0x10007350) only at construction and on scene events 0x3303/0x3306 (`HandleEvent`
  0x100060a0), so they carry over between drags; the first move after a re-arm only
  re-anchors the mouse.
* Keys (`exe:` 0x4cb950): arrows with `cam_enableArrows`, WASD with `cam_enableWASD`,
  gamepad axes +0x98/+0x9c. Up/Down go along normalize(right × Z), Left/Right along right
  (row 0 of the inverse view), each by dir·speed·dt under DisableUpdate, both in one frame.
  No key: speed = timer = 0; else the timer adds dt until `cam_keybScrollDelay`, then
  speed = min(speed + acceleration·dt, max). With camera.con: 1.0 per cs (100 units/s)
  after about 0.25 s.
* Lift volume (`app:` 0x1000e390): 95 points in rings i = 0..5 of radius i, j < 29·i/5 + 1
  points each (1, 7, 13, 19, 25, 30). `Depth` (0x1000dd20) is the max over them of
  Waterize(LandAltitude(eye.xy + p·`cam_liftRadius`)), from −1e38 (radius 1: a 5-unit
  disk).

## Settings: engine default → camera.con

| cvar | engine | camera.con | | cvar | engine | camera.con |
|---|---|---|---|---|---|---|
| viewAngleMin / Max | 5° / 85° (rad) | 0.6 / 1.0 | | keybScrollDelay | 1.0 | 0.5 |
| viewAngleMinA / MinB | 5 / 5 | 0.6 / 0.87 | | keybScrollMaxSpeed / Accel | 1.5 / 0.01 | 1.0 / 0.04 |
| viewAngleMaxA / MaxB | 85 / 85 | 0.8 / 1.0 | | mouseScrollDelay | 0.1 | 0.02 |
| distanceMin / Max | 2.5 / 50 | 18 / 50 | | mouseScrollMaxSpeed / Accel | 1.5 / 0.1 | 0.2 / 0.2 |
| liftAuto / liftRadius | 1 / 0.075 | 0 / 1 | | mapShuffleTime / LiftingTime | 0.5 / 2 | 0.5 / 2.0 |
| liftSteadyUp / Down | 2.5 / 2.5 | 0.2 / 0.2 | | liftAcceleration / Speed | 0.015 / 1 | 0.08 / 1 |

Not in camera.con: `cam_clip`, `cam_shake`, `cam_enableWASD` and `cam_enableArrows` (1)
and `cam_wndOutScrollZone` (5). The reset handler (0x4cc180) sets `r_allowMouseScroll` 0,
turning off the engine's own edge scroll; `cam_mapLiftingTime` is never read.
`cam_type "m2"` makes the factory (0x4cccc0) build the M2 controller. app.dll registers
`cam_clip`, `cam_lift*`, `cam_viewAngleMin/Max`, `cam_distance*` and `cam_shake`, the exe
the rest. m2startup.con runs camera.con (`exec "camera"`); only an editor-only startup
.con also sets camera values.

## Port

`start_at` is SetDefaultCameraPosition, `zoom_wheel` `OnScroll`, `rotate_pixels` the drag,
`update` the key scroll and frame steps 3–6, `view`/`projection`/`depth_bias` BuildView,
BuildZRange + BuildProjection and the layer bias, and `reflected_view`/
`reflection_projection` the reflection camera. The caller supplies the clipper rect,
Waterize(LandAltitude) and the key state (honouring `cam_enable*`), and skips the wheel
while the middle button is held. Not ported: edge scroll (0x4caf90, 0x4cc200), grab-pan,
the minimap jump (event 0x6ad0ee; 0x4cb0c0/0x4cb200/0x4cc0f0: a linear move that starts at
the eye and takes |eye − dest|·0.01·`cam_mapShuffleTime` s, not confirmed at runtime),
follow, shake (`app:` 0x1000ea00), the gamepad (0x4cc400), engine autolifting, the
restored flag, ConstantZRange, the orthographic branch and `r_useDepthBias` 1.

## Open questions

* `SetCameraPosition` uses z = 0 when byte 5 of `xScene::state` is set; assumed clear.
* Is the `door_p` bone position in world space (it decides the start target and yaw)?
* What exactly does `Waterize` do (assumed max(land, water level))?
* Do the widened MaxHeight/MinHeight carry across missions (static camera: probably)?
* The matrix at 0x100a60e4 behind the reflection clip plane; the reflection far plane
  with the haze off.
* `Matrix44::SetMultiply` rounding (the port leaves `proj * view` to glam), and 1-ulp
  differences of x87 fsin/fcos from f64.
* The engine defaults of `cam_type` and `cam_invertMouseWheel` (camera.con sets both).
