# Shadows

How the original renders the sun shadow: `xRender::xShadow::xSingle` in render.dll, caster
selection in scene.dll, shaders `shadow/sm.hlsl` (casters) and `shadow/receive.inc`.
Conventions as in materials.md (row vectors `p·M`, addresses render.dll unless marked).
Port: `crates/m2-render/src/shadow.rs` (glam, column vectors).
Evidence short names (exe-decomp, render-decomp, scene-decomp, …) are listed in [rendering.md](../rendering.md#conventions).
Two more decompile-all outputs are cited here: features-decomp (features.dll,
ev_d0b0cc05a2961dd837f4977caa7869f3d431c395749aad52e6fd3bb54a85c894) and geometry-decomp (geometry.dll,
ev_b27077df3d9f06763cd45942c939577661b858794494267e749138783aa8a678); app-decomp is app.dll
(ev_a07a568aba572cda792623d28e86e3e34dd8c21e59063aa902d0868b806b990b).

## Types and defaults (traced)

| `xShadow::type` (0x10092cf4, names 0x10067044) | Map | Receive term |
|---|---|---|
| 0 none | – | – |
| 1 ground_shadowmap | RGBA + Z buffer; casters write texture alpha | `1 - a`, bilinear |
| 2 cross_shadowmap | depth | one compare |
| 3 cross_filter_shadowmap | depth | 2×2 PCF (FILTER) |

The video option (exe enum 0x8af104, applied by `exe: 0x65f270`, the size through the
console command `r_shadowSingleSize`): off 0/1024, low 1/1024, medium 1/2048, high 3/2048,
highest 3/4096. `default_options.set` ships high: **type 3, 2048²**. The engine's own default
before the option is applied is type 1 (static value at 0x10092cf4). Depth path (0x10042d50,
0x10046090): with `r_allowNVShadows` (0x100a5494, 1), D24X8 depth-texture support and type ≥ 2
the map is a D24X8 texture (hardware compare and PCF, so types 2 and 3 look alike); otherwise
an R32F colour target plus Z buffer. The ATI_DEPTH texture (0x100a57cc) is never created.
A device check in 0x10042d50 can force type 0; features.dll 0x1000d9f0 sets 0 for its draws.

| Cvar | Address | Default | Effect |
|---|---|---|---|
| r_shadowSingleSize | 0x100a5804 | 1024 (preset 2048) | map size; LOW_RESOLUTION below 1024 |
| r_shadowDistance | 0x100a5864 | 0.75 | shadow far = min(far, 0.75 · haze End) |
| r_shadowSortItems | 0x100a5834 | 1 | casters sorted by key, then texture |
| r_shadowMIP | 0x100afe9c | 1 | caster textures: point mips, else none |
| r_meshGroupSeparateShadowData | 0x100a4830 | 0 | separate caster vertex buffer, no visual effect |
| r_texelLengthScale | 0x100a5d20 | 100 | depth step (/65535) of the texel-length bias |
| r_tsmMoveTopLine, t_tsmScaleTopLine | 0x100a5d84, 0x100a5d54 | 1, 1 | trapezoid options |

`shadowmapTime` (0x100a57bc) and `timeValid` (0x100a57b8) are exported but unused: the map
is fitted and redrawn every frame, with no texel snapping.

REA evidence: render-decomp 0x10042d50.c, 0x10046090.c, 0x100436f0.c (r_texelLengthScale 100),
0x100445f0.c (both tsm cvars 1), 0x10043630.c, 0x10059bd0.c; exe-decomp 0x65f270.c (types 0,1,1,3,3;
sizes 1024,1024,2048,2048,4096); MCP read_bytes ev_a5208a5e93517c4948472f331e76e68edd5d72cc44bdc115c26fc93b9fc23f50
(exe enum 0x8af104, values 0..4); CLI read-bytes ev_bc6c54517801b8e5ccddd685c0ff4b80924ce080565e9f8b482ac8a38bf80b27
and ev_92845eecd869574c1c6195e1824499562a761b627e9b515413f4292580c753a6 (type names, enum 0x10067044),
ev_a149606d048c40d559274cfc826d18ba13ffd29c50cc98401a03e376ff03f08a (type default 1 at 0x10092cf4);
cvar initialisers: CLI xrefs ev_4c987bac372f8524cc6b5f49bfe5ec43a37b6dff0a65be8edff54ff806a3d7fa (0x100a5494),
ev_881727f694cd5254ab80dfc77c103156b3c8da626a9e1e1b8af69e115cfaccb5 (0x100a5804),
ev_36c67038c9257af0151e924e0eb9f3410da973cba5563cdbb7a6f8bd6dc760be (0x100a5834),
ev_26d8f12230148cfc5538826cc12affabf685372806d3f789547f4d344eb03a09 (0x100a5864),
ev_bb3ce342861cc25213dc4551ed5cded8d25e346a5d717337bb9db78ef99b2309 (0x100afe9c),
ev_2c8f7b2a7ea8891b80498fb9cfff8c1ccf39d04522b9c965824fdbb9e2acbdeb (0x100a4830); initialiser bytes
ev_8df74e21e204c6d9e43a307f47cfb8b52f5d0e597881a8b9809d269ccdd72fca, ev_f93cb175a2720c58cf3afac6935f3d7f921d129197b84f16614497718dad53e9,
ev_8a444e3a48c06f460e0fd7437ff4e667e88ba2e71ff3ab655eb8620d9398e698, names ev_dbc804321ced99a7f37e68ce805663a850badebcacfa73d6cd60944474a9db2f,
0.75 at 0x1006633c ev_efa56bbdcb31acc8e433daafb91b7188aae278df6ae77677585d7029be57dc69; decoded stores
ev_b098957b3cef047e120058243a658d12716a6419363d2e94a3d4f6ea149e8174 (MOV [0x100a5804], 0x400),
ev_11ee5930adf7bc07a66d7ff22a802236fc15a2cab38d02196b8bbf978e1449c7 / ev_c06323fd18adeb55997e4d6f725d13d9377e99bc9f32318c2526b3d09ee8e164
(FLD [0x1006633c], FSTP [0x100a5864]); features-decomp 0x1000d9f0.c. That `shadowmapTime`/`timeValid` are
exported is not checked [unconfirmed]; render-decomp has no users of either.

## Frame flow (traced)

`scene: eScene::Paint` (0x100a0560) runs caster selection (`scene: 0x1009fdf0`) when the
type is > 0. The `shadowcaster` op (eLayerShadowCaster 0x100a5cc8, L_SHADOWCASTER
0x100a5cf0) runs before water_reflection and the main layers, and renders (0x10046540) only
if the type is > 0 and the `groundshadow` layer (L_SHADOW 0x100a5b6c; desc 0x100470f0: Z
test, bias 1.0, WATER_REFLECTION only [unconfirmed]) is enabled (0x100474a0: type > 0 and the
L_SHADOW operation's byte +4 clear; that 0x10046540 is gated by it is [unconfirmed], both are
vtable slots with no direct caller in the decompile). 0x10046540 itself draws only when the
caster list is not empty. Casters use eShadowRenderMaterial (class `shadow_renderer`
[unconfirmed], class id 0x100a5b20), which compiles `shadow/sm` with OPAQUE, SMOOTH,
COMPRESSED_NORMAL/NO_NORMAL, CROSS (types ≥ 2), NV (D24X8) or ATI_DEPTH, SOFT (defined with
D24X8 or type 3; the shader does not use it) and LOW_RESOLUTION (size < 1024).

REA evidence: scene-decomp 0x100a0560.c (selection when type > 0), app-decomp 0x10014b70.c
(shadowcaster then water_reflection); render-decomp 0x10046540.c, 0x100474a0.c, 0x100473f0.c,
0x10047480.c, 0x10046090.c.

## Light camera (traced)

* A copy of the main camera (0x10043640) gets far = min(far, 0.75 · eHaze End 0x10092f5c)
  when haze is on (0x10092f84). End = preset end · scale + max(0, distance - 100), so with
  the usual end 200 the shadow far is 150.
* View (0x100463a0, SetView 0x10021030, frame 0x10020460): eye = camera target - sun·50
  (sun = light 2 +0x40), right = normalize(Z × f), up = f × right (right = X for a vertical
  sun); this is glam `look_at_lh(eye, target, Z)`. Projection: ortho `diag(2/size, 2/size,
  0.5/distance)` = `diag(2/size, 2/size, 0.01)` (BuildProjection's fov-0 branch; SetView sets
  the distance to |eye − target| = 50, the sun being normalised by `xLight::Direction`
  0x1003fb10), no offset. It only sets units; the fit replaces the extents. That the static
  light camera 0x100a5868 keeps the constructor's fov 0 is [unconfirmed] (its construction is
  not in the decompile; the eCamera constructor 0x10020c90 sets fov 0).
* Slab: zmin = camera MinHeight (+0x20), zmax = MaxHeight (+0x1c), raised for types ≥ 2 to
  the scene top (0x100a57d0, OnSceneInit 0x100434b0). zmax drops to the top of the near
  plane (far plane if the top screen edge looks at or above the horizon: camera flag +0x84,
  BuildXform 0x10020710); zmin rises to the far bottom-left corner.
* Trapezoid fit (0x100445f0), for pitch within 2°..88° (0x10067170, 0x10067174): clip the
  12 frustum edges to the slab, take the points to light space and normalise depth over
  them (type 1: over the casting volumes). The top line runs parallel to the near edge of
  the z = zmin footprint through the nearest point, the base through the farthest, the
  sides along the footprint's sides through the outermost points. t_tsmScaleTopLine widens
  the top edge to min(e, base - 1e-5), e = near-edge length in 3D light space with the
  normalised depth included. Then: centre and level the top edge, apex to the origin,
  shear, scale, projective step `(x, y + w, z, y)`, y to -1..1. Map = light · trapezoid;
  after the texture matrix the near side is at v = 1.
* The unit mix in e widens the top to the base whenever the light crosses the view; the
  sides go parallel, IntersectingLines (geometry.dll 0x1001e890, limit 1e-5) fails, and the
  box fit runs instead. With six shipped suns over the game's camera range the trapezoid
  is used in about 30% of views (sun behind or in front of the camera).
* Box fit (0x10044320): the four screen-corner rays at zmin and zmax (UnXform 0x100203b0),
  bounded in light space and mapped to x, y -1..1 and depth 0..1 (type 1: depth from the
  casting volumes); extents ≥ 1e-5. It ignores the far plane and needs all four corner
  rays to point down, which the game camera guarantees.
* Texture matrix (0x100a5c20) = map · (u = 0.5x + 0.5, v = 0.5 - 0.5y); no half-texel term.
  Texel-length matrix (caster VS c88): map, +100/65535 in depth, back to world.

REA evidence: render-decomp 0x10043640.c (far ≤ r_shadowDistance · haze End 0x10092f5c when
0x10092f84), 0x100463a0.c (eye = target − sun·50, ViewPortSize size², texture matrix),
0x10021030.c, 0x10020810.c, 0x10020c90.c, 0x1003fb10.c, 0x100445f0.c (slab from camera +0x20/+0x1c,
0x100a57d0, flag +0x84; pitch limits 0.034906585 and 1.5358897), 0x10044320.c, 0x10043a30.c,
0x100203b0.c, 0x10013340.c, 0x100434b0.c, 0x100436f0.c; geometry-decomp 0x1001e890.c (|cross| <
1e-5); CLI read-bytes ev_92845eecd869574c1c6195e1824499562a761b627e9b515413f4292580c753a6
(0x10067170 = 2°, 0x10067174 = 88°). The ~30% trapezoid share is a port experiment, not RE.

## Map and caster pass (traced)

* Target size², eTarget flags 0x13 (types ≥ 2), 3 (type 1), 1 with D24X8. Clear: colour and
  Z, white (R = 1) for types ≥ 2 and (0,0,0,0) for type 1, Z 1; D24X8 clears depth only.
* States (0x100436f0): Z LESS with writes; no depth bias; no blending; alpha test GREATER
  0x7f; colour writes off only with D24X8; caster textures WRAP, point filtered
  (`SetFiltering` with xShadow::mode 1; mips point with `r_shadowMIP`, else none). Types ≥ 2:
  VS c3 = normalised sun (the imported constant `K` if |sun|² ≤ 1e-10, presumably +Z
  [unconfirmed]), c88 = texel-length matrix. Cull per primitive as in the main pass; the
  winding-swap flag 0x100a57ba is always 0 here.
* Per caster (0x10044140; sort key from AddPrimitive 0x100461f0): opaque (key bit 17) =
  ground or opaque-biased layer, no texture, or blend none; opaque casters skip the texture
  and use the OPAQUE pixel shader. The D3D alpha test is toggled per caster (off for opaque)
  only for type 1 and D24X8; on the R32F path it stays on (GREATER 0x7f) for every caster, and
  the non-opaque shader also clips (`clip(a - 0.5)`). SMOOTH =
  ground or opaque-biased layer (bit 25 clear). Type 1: Z writes only where layer ≠ alpha
  and primitive alpha = 0xff; ground and opaque-biased casters write Z but no colour.
* Caster VS (types ≥ 2): texel = |p - texelTM(p)| (×2 with LOW_RESOLUTION); b = (1 -
  saturate(n·(-l)))·0.5; SMOOTH moves p by -n·b, else by l·b; then p += (1.2·texel)^1.2·l;
  depth floored at 1e-5 (casters in front of the map are flattened onto it). n = object
  normal times the world 3×3, not renormalised (+Z for NO_NORMAL). sm.hlsl defines the
  bias macros twice; the last (0.5, 1.2, 1.2) win, as D3DPreprocess confirms. The R32F PS
  writes z/w; the type 1 PS writes the texture (or 1).

REA evidence: render-decomp 0x10046090.c (eTarget flags), 0x10046540.c (clear, cull, caster loop),
0x100436f0.c (states, c3, c88), 0x10044140.c (opaque bit 17, SMOOTH from bit 25, Z and colour writes),
0x100461f0.c (key), 0x10059bd0.c, 0x100476c0.c/0x10047210.c (sort by key, then texture).
The caster VS and PS lines are shader-file facts (`shadow/sm.hlsl`), not RE.

## Casters and receivers (traced)

* OPF_SHADOW (0x10093158; may cast): entity_opaque, entity_opaque_biased, ground,
  entity_alphatest, alpha, alphazwrite, water, features.dll silhouette and highlight.
  OPF_SHADOW_RECEIVER (0x1009315c): entity_opaque_biased, ground, groundstatic,
  grounddynamic, grounddecal. REA confirms entity_opaque (desc 0x100524c0) casting, entity_opaque_biased
  (0x10052520, bias 0.2) adding the receiver flag, the water desc (0x10048080) casting, and that
  four more render.dll layer descriptions set each flag (OPF_SHADOW at 0x10052585, 0x1005260c,
  0x10052751, 0x100527b5; OPF_SHADOW_RECEIVER at 0x1005259a, 0x1005268b, 0x100526ef), which
  matches the counts above; which layer each of those is, and the features.dll entries, are
  [unconfirmed].
* A primitive casts (AddPrimitive) if its layer has OPF_SHADOW, flag 0x10 is set and alpha
  (+0x3b) ≥ 0x33. It receives (Receiver 0x10045db0 returns the test; its caller, e.g.
  `ePolyMesh::Render` 0x10027cf0, sets P_SHADOW_TYPE = type) if flag 0x20 is
  set, alpha ≥ 0x33 and the type is ≥ 2 or the layer has OPF_SHADOW_RECEIVER.
* Views (`scene: ePolyView` 0x10034d50, `xBigMesh::eBigPolyView` 0x10036690) cast and
  receive by default; `{shadow {caster 0}}` / `{shadow {receiver 0}}` turn that off
  (`scene: eView::DDA_Handle` 0x1002a6d0). ePolyView::Paint (`scene: 0x10034f20`) drops the
  flags for the LOD flags NoCastShadow 0x800 and NoGetShadow 0x400 (distance bands in
  `set/lod_classes.set`, e.g. stuff_small: NoGetShadow from 350, NoCastShadow from 600).
* So the land casts and receives; decals, groundstatic and grounddynamic only receive;
  grass (`scene: 0x100aabd0`) receives with types ≥ 2 and never casts; alpha-tested
  entities cast through their alpha test.
* Selection (`scene: 0x1009fdf0`, test 0x1009f960): boxes must meet the main view frustum
  (off-screen objects cast nothing) and, with haze on, a sphere of radius 0.75 · End; the
  land is always added; type 1 also collects the casting volumes (0x100a5b5c). Boxes whose
  half extents are all ≤ 1e-5 are rejected.
* SHADOW is compiled in (OnShaderInit 0x1001a6f0) when P_SHADOW_TYPE ≠ 0 on the base pass
  only (OnShaderSetup 0x1001ae80 marks passes > 0), with CROSS_SHADOW for types ≥ 2, NV
  with D24X8, FILTER for type 3 (and ATI_DEPTH, never created).

REA evidence: render-decomp 0x100461f0.c, 0x10045db0.c, 0x10027cf0.c, 0x100524c0.c, 0x10052520.c,
0x1001a6f0.c, 0x1001ae80.c; scene-decomp 0x10034d50.c, 0x10036690.c, 0x1002a6d0.c, 0x10034f20.c
(LOD 0x800 → no cast, 0x400 → no receive), 0x100aabd0.c (grass: P_SHADOW_TYPE for types ≥ 2, flags
|8 only), 0x1009fdf0.c, 0x1009f960.c (frustum, sphere 0.75·haze End at frustum +0x48 when haze
enable +0x30); CLI xrefs ev_31afce27d931f6f22ba23edda6c4b4eb6d07afad58ffe12b250397ee69377594
(OPF_SHADOW users), ev_4bcba090de8df74da2c2c232fdbb89d7fe4a0ca94c65936f66778cbd00aa4b89
(OPF_SHADOW_RECEIVER users); read-bytes ev_20bde30a390b4b71b718fc4519b65d28e6a418ab72a7281f81c7b718ad76c926,
ev_ed3254dd99b202f6eb31377896d172ac2341055cdfa206ea7778e7566b3002bb (layer description code).
The `lod_classes.set` bands are shipped data.

## Receive (traced)

* VS: smCoord = texture matrix · posW; falloff = HAZE ? 1 - saturate((0.75·End - d)·2/(End
  - Start)) : 0, d = distance to the eye (End 200, Start 50: fade from 75 to 150).
* PS term: type 1 `1 - a` (LINEAR); D24X8 hardware compare (LINEAR); R32F `z/w < stored`,
  POINT, and with FILTER four taps at +1/size in u and v blended by frac(uv·size). s11
  CLAMP, no mips; PS c10 = (size, 1/size, 0, 0); VS c88 = texture matrix.
* shadow = min(term + falloff, 1). simple, twotex and envmap multiply each light's
  attenuation by it, bump and water the summed diffuse and specular; ambient and
  luminosity come after, so shadow only removes direct light.

REA evidence: render-decomp 0x10043cb0.c (s11: LINEAR for type 1 or D24X8, else POINT; no mips;
CLAMP; PS c10 = (size, 1/size, 0, 0); VS c88 = 0x100a5c20). The VS and PS maths are shader-file
facts (`shadow/receive.inc`), not RE.

## Port notes

* Units and other dynamic draws (missiles, buildings raised in play, linked gear) cast:
  the selection's `ePyramid::FindShadow` walks every entity of the spatial index
  (scene-decomp 0x1009fdf0) with no static-only test [O], and a unit model's primitives keep
  the caster flag on casting layers like any map entity. The port keeps no box for a
  dynamic draw, so its centre must lie inside the main frustum grown by 4 m and within the
  haze radius [I: the margin]. The real game's frames show a soft shadow under a tax
  collector at the start of single_01 [R: grab `m2oracle-44828-start_units.png`, kept in
  `target/oracle-recordings`].

* `shadow::fit` normalises the sun, and for type 1 without casting volumes uses the point
  depth range (the original divides by garbage).
* GPU: Depth32Float map cleared to 1, Less with writes, no depth bias, main-pass cull,
  non-opaque casters discard below alpha 0.5; the VS does the bias and the depth floor.
  Receive with a LessEqual comparison sampler, Linear for both depth types (as on D24X8),
  ClampToEdge, uv = smCoord.xy/w, reference smCoord.z/w.
* Half texel: D3D9 puts pixel centres on integers, wgpu at +0.5, and no offset is added.
  The R32F FILTER blend comes out exactly centred; D24X8 and the unfiltered path are half
  a texel off. A wgpu Linear comparison sampler matches the R32F FILTER result.

## Open questions (provisional)

1. Depth path on players' machines: read 0x100a5464 and 0x100a57c8 in a running game.
2. Trapezoid share: XformMatrix (0x100a5be0) column 3 is (0,0,0,1) after a box fit.
3. Scene top (0x100a57d0): compare with the land's highest point after map load.
4. Selector sphere centre (main frustum +0x48): compare with the camera eye.
5. LOD bands accumulating: dump a stuff_small entity's LOD flags at 400 and 700.
6. Camera flag +0x84 and main depth bias +0x98 (assumed 0): read both at two pitches.
7. d3dx9 keeping the last bias macros: dump the caster shader's constants.
8. R32F path: the alpha test stays on for opaque casters; check the alpha the OPAQUE pixel
   shader writes (the port, like the D24X8 path, never discards opaque casters).
