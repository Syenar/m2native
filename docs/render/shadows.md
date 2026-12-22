# Shadows

How the original renders the sun shadow: `xRender::xShadow::xSingle` in render.dll, caster
selection in scene.dll, shaders `shadow/sm.hlsl` (casters) and `shadow/receive.inc`.
Conventions as in materials.md (row vectors `p·M`, addresses render.dll unless marked).
Port: `crates/m2-render/src/shadow.rs` (glam, column vectors).

## Types and defaults (traced)

| `xShadow::type` (0x10092cf4, names 0x10067044) | Map | Receive term |
|---|---|---|
| 0 none | – | – |
| 1 ground_shadowmap | RGBA + Z buffer; casters write texture alpha | `1 - a`, bilinear |
| 2 cross_shadowmap | depth | one compare |
| 3 cross_filter_shadowmap | depth | 2×2 PCF (FILTER) |

The video option (exe enum 0x8af104, applied by `exe: 0x65f270`, the size through the
console command `r_shadowSingleSize`): off 0/1024, low 1/1024, medium 1/2048, high 3/2048,
highest 3/4096. `default_options.set` ships high: **type 3, 2048²**. Depth path (0x10042d50,
0x10046090): with `r_allowNVShadows` (0x100a5494, 1) and D24X8 depth-texture support the
map is a D24X8 texture (hardware compare and PCF, so types 2 and 3 look alike); otherwise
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

## Frame flow (traced)

`scene: eScene::Paint` (0x100a0560) runs caster selection (`scene: 0x1009fdf0`) when the
type is > 0. The `shadowcaster` op (eLayerShadowCaster 0x100a5cc8, L_SHADOWCASTER
0x100a5cf0) runs before water_reflection and the main layers, and renders (0x10046540) only
if the type is > 0 and the `groundshadow` layer (L_SHADOW 0x100a5b6c; desc 0x100470f0: Z
test, bias 1.0, WATER_REFLECTION only) is enabled (0x100474a0). Casters use
eShadowRenderMaterial (class `shadow_renderer`, 0x100a5b20), which compiles `shadow/sm`
with OPAQUE, SMOOTH, COMPRESSED_NORMAL/NO_NORMAL, CROSS, NV, SOFT (unused) and LOW_RESOLUTION.

## Light camera (traced)

* A copy of the main camera (0x10043640) gets far = min(far, 0.75 · eHaze End 0x10092f5c)
  when haze is on (0x10092f84). End = preset end · scale + max(0, distance - 100), so with
  the usual end 200 the shadow far is 150.
* View (0x100463a0, SetView 0x10021030, frame 0x10020460): eye = camera target - sun·50
  (sun = light 2 +0x40), right = normalize(Z × f), up = f × right (right = X for a vertical
  sun); this is glam `look_at_lh(eye, target, Z)`. Projection: ortho `diag(2/size, 2/size,
  0.01)`, no offset. It only sets units; the fit replaces the extents.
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

## Map and caster pass (traced)

* Target size², eTarget flags 0x13 (types ≥ 2), 3 (type 1), 1 with D24X8. Clear: colour and
  Z, white (R = 1) for types ≥ 2 and (0,0,0,0) for type 1, Z 1; D24X8 clears depth only.
* States (0x100436f0): Z LESS with writes; no depth bias; no blending; alpha test GREATER
  0x7f; colour writes off only with D24X8; caster textures WRAP, point filtered. Types ≥ 2:
  VS c3 = normalised sun (+Z if degenerate), c88 = texel-length matrix. Cull per primitive
  as in the main pass; the fit keeps the winding.
* Per caster (0x10044140; sort key from AddPrimitive 0x100461f0): opaque (key bit 17) =
  ground or opaque-biased layer, no texture, or blend none; opaque casters skip the texture
  and the alpha test, the rest are alpha tested (R32F shader `clip(a - 0.5)`). SMOOTH =
  ground or opaque-biased layer (bit 25 clear). Type 1: Z writes only where layer ≠ alpha
  and primitive alpha = 0xff; ground and opaque-biased casters write Z but no colour.
* Caster VS (types ≥ 2): texel = |p - texelTM(p)| (×2 with LOW_RESOLUTION); b = (1 -
  saturate(n·(-l)))·0.5; SMOOTH moves p by -n·b, else by l·b; then p += (1.2·texel)^1.2·l;
  depth floored at 1e-5 (casters in front of the map are flattened onto it). n = object
  normal times the world 3×3, not renormalised (+Z for NO_NORMAL). sm.hlsl defines the
  bias macros twice; the last (0.5, 1.2, 1.2) win, as D3DPreprocess confirms. The R32F PS
  writes z/w; the type 1 PS writes the texture (or 1).

## Casters and receivers (traced)

* OPF_SHADOW (0x10093158; may cast): entity_opaque, entity_opaque_biased, ground,
  entity_alphatest, alpha, alphazwrite, water, features.dll silhouette and highlight.
  OPF_SHADOW_RECEIVER (0x1009315c): entity_opaque_biased, ground, groundstatic,
  grounddynamic, grounddecal.
* A primitive casts (AddPrimitive) if its layer has OPF_SHADOW, flag 0x10 is set and alpha
  (+0x3b) ≥ 0x33. It receives (Receiver 0x10045db0, sets P_SHADOW_TYPE) if flag 0x20 is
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
  land is always added; type 1 also collects the casting volumes (0x100a5b5c).
* SHADOW is compiled in (OnShaderInit 0x1001a6f0) when P_SHADOW_TYPE ≠ 0 on the base pass
  only (OnShaderSetup 0x1001ae80 marks passes > 0), with CROSS_SHADOW for types ≥ 2, NV
  with D24X8, FILTER for type 3.

## Receive (traced)

* VS: smCoord = texture matrix · posW; falloff = HAZE ? 1 - saturate((0.75·End - d)·2/(End
  - Start)) : 0, d = distance to the eye (End 200, Start 50: fade from 75 to 150).
* PS term: type 1 `1 - a` (LINEAR); D24X8 hardware compare (LINEAR); R32F `z/w < stored`,
  POINT, and with FILTER four taps at +1/size in u and v blended by frac(uv·size). s11
  CLAMP, no mips; PS c10 = (size, 1/size, 0, 0); VS c88 = texture matrix.
* shadow = min(term + falloff, 1). simple, twotex and envmap multiply each light's
  attenuation by it, bump and water the summed diffuse and specular; ambient and
  luminosity come after, so shadow only removes direct light.

## Port notes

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
