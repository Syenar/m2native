# The in-game camera

How the original drives its camera; ported in `crates/m2-render/src/camera.rs`. The math is
`xRender::eCamera`; `app: xSceneControl::eCameraControl`/`eSceneControl` handle input, the
map clamp and the lift volume; the Majesty 2 controller (`exe:`, M2CameraControl.cpp) adds
the pitch rule, start position, key scroll and lift. Addresses are render.dll unless marked
`app:`, `scene:` or `exe:`. Everything is traced (read statically in the binaries; the game
was not run) unless marked inferred. The x87 code rounds to f32 only on stores; the port
computes in f64 and rounds at the same stores. The game uses row vectors (`p·M`); glam
matrices are their transposes, so `to_cols_array()` lists the game's 16 floats.
Evidence short names (exe-decomp, render-decomp, scene-decomp, app-decomp, …) are listed in
[rendering.md](../rendering.md#conventions). ui-decomp is the REA decompile-all output of
ui.dll, ev_91d084dc864750a9615d37dd35693517765a2c3b60505a57a11eb0297e9371cb.

## Frame

Input is applied first: in `xUi::Update` the wheel (`app:` 0x10005260) and the middle drag
(`app:` 0x10005e30) change distance and angles at once. After the game tick,
`eSceneControl::UpdateCamera` (`app:` 0x100058f0) runs the controller (`exe:` 0x4cbfb0)
with dt = min(wall-clock ms·0.1, 50) centiseconds (1.0 on the first call). It does
nothing at all, and keeps its clock, while `DisableControl` (`app:` 0x1003144c) is set
or no scene is loaded. Otherwise:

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

REA evidence: app-decomp 0x100058f0.c (dt, DisableControl gate), 0x1000e020.c (±30000 box,
`ClipperUser()+0x20`), 0x1000d330.c, 0x1000d6a0.c/0x1000d6c0.c (`ClipMotion` = byte
0x1003159c), 0x100050c0.c (`DisableControl` = 0x1003144c); exe-decomp 0x4cbfb0.c (step
order, +0xd0, +0x14/+0x18, DisableControl around 0x4cb7e0), 0x4cabf0.c, 0x4cb730.c;
scene-decomp 0x100c66c0.c. `cam_clip` default 1: app.dll static init at 0x10018825 stores
byte 1 at 0x1003159c (CLI xrefs of the string
ev_7b392ca076bac10f6e4cfc8dfc580dee2e6b0c083faafff41266e2de51ce6187, read-bytes
ev_c7b0ebca31427ea9c55531bbc3c22179e1d3cbb65c7c5818948e6f1290de8566).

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

REA evidence: render-decomp 0x10020c90.c (pitch `0x3f1c61aa`, distance 100, heights 25.6/0,
flag offsets), 0x10021180.c, 0x10020f00.c, 0x10020460.c, 0x10021f10.c, 0x10020710.c (XForm
+0x184, inverse +0x1c4), 0x10051e70.c. `cameraPerspective` init at 0x100607c0 (no function
in render-decomp; CLI read-bytes
ev_bfc25971c2b2385fcb7e55b04c0572fc5c2b6bb73c2a78f552b77c221840ede0): constructs the camera
at 0x100a3f68, loads the float at 0x10066378 into +0x14 and sets byte +0x3a to 1; that float
is `0x3f91361e` (CLI read-bytes
ev_701ff7e153fe0443c005c5e1c9f92a980ad205c62d8de794945d76353e562cc1).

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

REA evidence: render-decomp 0x10020960.c (0.4/5, 25, 10° = 0.17453292, d + 5000, overrides
+0x8c/+0x94, haze clamp to 0x10092f68 = haze +0x14, the copy of End), 0x1004bb30.c (scale
0x10092f50); scene-decomp 0x100a4490.c, 0x100a4510.c (event 0x3304); exe-decomp 0x54e8b0.c.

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

REA evidence: render-decomp 0x10020810.c (WideScreenCorrect factor, matrix cells, ortho
branch, bias constant 1.5259022e-05), 0x10020e90.c, 0x10051e10.c, 0x10051e70.c, 0x1004ddf0.c
(`ViewPortSize` on `cameraParallel` and `cameraPerspective`).

## Water reflection camera

With `reflection_type` 2, `scene:` 0x100a00c0 takes the plane (0, 0, 1, −w), w =
WaterAltitude, copies `cameraPerspective` into the reflection camera with NearZOverride
0.5 and FarZOverride = haze end (haze +8), and calls `MakeReflective` (0x10021a40). That
mirrors target and eye, sets View = Reflect·View (glam `view * mirror`: negate the z
column, add 2w·z to the translation) and rebuilds z range, projection, XForm and frustum.
So the reflection camera has the main fov and viewport, near 0.5 and far = haze end; its
planes see the mirrored target height and, with the near override set, no haze clamp. The
far override is the haze End as last computed, read whether or not the haze is on; with an
End of 0 the override is skipped and far is the geometric plane.

The pass (0x100477d0) makes the reflection camera (0x100a5f20) the current
`cameraPerspective` while it runs, sets bias 0, then each layer's, and sets user clip plane 0
from the water plane through the transpose of 0x100a60e4, which is the reflection camera's
+0x1c4, the inverse of its XForm. That is the usual inverse-transpose, so the plane goes
to clip space. `xWater::AddPrimitive` (0x10047980) swaps CCW and CW for the copied draws
(materials.md).

REA evidence: scene-decomp 0x100a00c0.c (plane from `K` and WaterAltitude, +0x94 =
`0x3f000000`, +0x8c = haze +8); render-decomp 0x10021a40.c, 0x10020960.c, 0x100477d0.c; CLI
instructions of 0x100477d0 ev_56062156c3425bddd7e49a52ff944de78d8a39076bf4d82ed41a22e5b912afce
(`MOV ECX, 0x100a5f20` stored as the layer camera and `cameraPerspective`). The plane
(0, 0, 1, −w) assumes the imported `K` is +Z [unconfirmed].

## M2 pitch rule (`exe:` 0x4cb380)

State at controller +0x5c: angle, distance, init flag, alpha (constructor 0x4cc790: −1,
−1, 1, 0; the reset handler 0x4cc180 sets the init flag to `cam_clip`). Without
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

REA evidence: exe-decomp 0x4cb380.c (eps 1e-5, 0.8, warnings, MinA/MinB/MaxA/MaxB =
0xabf404/0xabf434/0xabf464/0xabf494), 0x4cc790.c, 0x4cc180.c, 0x4cb2a0.c.

## Start position (`exe:` 0x4cbdf0)

`GameStateCameraInitHelper` (0x452cf0) calls it with FindCastle (0x63e810) unless a save is
restored; the reset handler 0x4cc180 (event 0x3315 with data 1, and 0x3306) calls it with no entity,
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

REA evidence: exe-decomp 0x4cbdf0.c (restored flag, +0.008726646, reset, `door_p` path,
`Rotate(0.001, 0.001)`), 0x452cf0.c, 0x4cc180.c, 0x4cc400.c (0x3315 data 1, 0x3306,
0x6ad0f2 sets +0xa0), 0x5441b0.c, 0x544140.c (`door_p`), 0x63e810.c, 0x4cb2a0.c; MCP
read_function_instructions 0x4cbdf0
ev_b45954d6c017a2e337c8b1633bef0f124e21fad457d2e0f906480523a5178f8f (acos of
|castle.y − bone.y| times 1/|castle − bone|); MCP read_bytes
ev_6173a80d36bc15971a21256a74668f9a34aae66668e632f7e4172587c1e7c683 (0x9b56c0 = π/180, the
factor of the reset's bands).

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

REA evidence: app-decomp 0x10005260.c (mask 0x400, Ctrl bit 0x2000000 → 7.5, Shift bit
0x1000000 → 0.5), 0x10010cd0.c (DIMOFS_Z sum times 0x77777777 >> 6: trunc(−ΔZ/120)),
0x1000da20.c, 0x1000dac0.c (pitch += first argument, yaw −= second; 1°/90° without
`cam_clip`), 0x10005e30.c, 0x10006de0.c, 0x10005c60.c (3 samples), 0x10007350.c,
0x100060a0.c, 0x1000e390.c, 0x1000dd20.c; ui-decomp 0x100131e0.c, 0x10013200.c (`xKeys::Ctrl`
= 0x82000000, `Shift` = 0x81000000); exe-decomp 0x4cb950.c (DIK codes at +0xc: Up 0xc8, Down
0xd0, Left 0xcb, Right 0xcd, W/S/A/D; delay 0xabf554, max 0xabf584, acceleration 0xabf5b4).
CLI instructions of 0x10005e30
ev_7f984f74fee26c16cdf59fb9af2d2dc65beefec15467b68a47e1eb72d2abe2f4 (dy feeds the +0x58
filter and the pitch, dx the +0x80 filter and the yaw, both times the float at 0x1001b4d4)
and read-bytes ev_ca56af7a44b2a963a884fc8d99b54ebeb00c57cbd1745ae954f1fa910124f2b2
(0x1001b4d4 = `0x3b64c388`).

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
`cam_type` is registered as "m2" (0x85ed30); the factory (0x4cccc0) reads it when its
argument is empty or "default" and builds the M2 controller for "m2" or an empty name,
the WASD one otherwise. `cam_invertMouseWheel` starts as a copy of app.dll's
`invert_mouse_wheel`, whose initial value was not read [unconfirmed]. app.dll registers
`cam_clip`, `cam_lift*`, `cam_viewAngleMin/Max`, `cam_distance*` and `cam_shake`, the exe
the rest. m2startup.con runs camera.con (`exec "camera"`); only an editor-only startup
.con also sets camera values.

REA evidence (engine column; the camera.con column is shipped data): app.dll static
initialisers at 0x10018825.. (CLI read-bytes
ev_c7b0ebca31427ea9c55531bbc3c22179e1d3cbb65c7c5818948e6f1290de8566, constants
ev_c251c2e4f6e1610f7ba8507e6d2e0f31d2ec17ad9118e9ad6f333a0e56077a13 and
ev_78c0f0331ebbd4755e7bb17a54cfcec0765545a6207f9c0bc134c568f19205e4, strings
ev_dbc8f5d8fbeefe0b5eb50214077c458f7fa4736629aec08794e6ead2015d0010): `cam_clip` 1,
`cam_liftAuto` 1, liftSteadyUp/Down 2.5, liftSpeed 1, liftAcceleration 0.015, liftRadius
0.075, viewAngleMin/Max `0x3db2b8c2`/`0x3fbde44e` (5°/85°), distanceMin/Max 2.5/50,
`cam_shake` 1. Majesty2.exe static initialisers at 0x85e6xx–0x85ed30 (MCP read_bytes
ev_3ed8b0aaf1936839130bf78ff2fedc226f320dbd4bd7f8cb44655a65e2bb9755, strings
ev_cffdefa8eaf178bb0b5ce39cd4e465cf1a46b16df7d235c9d9c4e1de221b0ec0, constants
ev_e0a742b9a944f8f310945ce829246aaab35cdaa3b58ed5ef2b0b5a9ba9168be2 (5.0),
ev_78d06bc3c66835f7134b04793a65d257af12ba6260023cf023c1e20b53f3badf (1.5),
ev_0caa70cd220db4a6a859e30eaaa80dd6d52f31679e993b598ca93741866521f2 (0.01),
ev_4f1e00823c8ae7e926d67d8c676f153494d324a79724dce5627d3bdef423f484 (0.5),
ev_c1747a963cf59eb3f72ffe0fab540f2728196d2612db541910575d94b77054a6 (2.0)): viewAngleMinA/B
5, MaxA/B 85, mapShuffleTime 0.5, mapLiftingTime 2, keybScrollDelay 1, keybScrollMaxSpeed
1.5, keybScrollAcceleration 0.01, mouseScrollDelay 0.1, MaxSpeed 1.5, Acceleration 0.1,
enableWASD/Arrows 1, wndOutScrollZone 5. `cam_mapLiftingTime`: its string's only reference
is the initialiser (MCP xrefs
ev_ac156635373bafa924f30974c938adc6b2597768f42a8d86a367c350d7454603) and no function in
exe-decomp names its value 0xabf4f4. exe-decomp 0x4cc180.c (`r_allowMouseScroll`),
0x4cccc0.c, 0x85ed30.c.

## Port

`start_at` is SetDefaultCameraPosition, `zoom_wheel` `OnScroll`, `rotate_pixels` the drag,
`update` the key scroll and frame steps 3–6, `view`/`projection`/`depth_bias` BuildView,
BuildZRange + BuildProjection and the layer bias, and `reflected_view`/
`reflection_projection` the reflection camera. The caller supplies the clipper rect,
Waterize(LandAltitude) and the key state (honouring `cam_enable*`), and skips the wheel
while the middle button is held. Not ported: edge scroll (0x4caf90, 0x4cc200), grab-pan,
the minimap jump (event 0x6ad0ee; 0x4cb0c0/0x4cb200/0x4cc0f0: a linear move that starts at
the eye and takes |eye − dest|·0.01·`cam_mapShuffleTime` (the time unit [unconfirmed]),
follow, shake (`app:` 0x1000ea00), the gamepad (0x4cc400), engine autolifting, the
restored flag, `DisableControl`, ConstantZRange, the orthographic branch and
`r_useDepthBias` 1.

REA evidence: exe-decomp 0x4cb0c0.c (length · 0.01 · 0xabf4c4, the `cam_mapShuffleTime`
value), 0x4cc400.c, 0x4caf90.c, 0x4cc200.c; app-decomp 0x1000ea00.c.

## Open questions

* `SetCameraPosition` uses z = 0 when byte 5 of `xScene::state` is set; assumed clear.
* Is the `door_p` bone position in world space (it decides the start target and yaw)?
* What exactly does `Waterize` do (assumed max(land, water level))?
* Do the widened MaxHeight/MinHeight carry across missions (static camera: probably)?
* The reflection far plane with the haze off: it takes the stale haze End.
* `Matrix44::SetMultiply` rounding (the port leaves `proj * view` to glam), and 1-ulp
  differences of x87 fsin/fcos from f64.
* The initial value of app.dll's `invert_mouse_wheel` (camera.con sets the cvar).
