# Materials, lighting and haze

How the original renderer (D3D9) draws materials, lights, haze and environment presets.
Addresses are render.dll unless marked `scene:`, `app:`, `features:` or `exe:`. "Traced"
means read in the binaries, "seen" means observed in shipped data or shaders, "inferred"
means reasoned but not confirmed. Z up, row vectors (`p·M`), colours 0xAARRGGBB with
floats = byte/255.
Evidence short names (exe-decomp, render-decomp, scene-decomp, …) are listed in [rendering.md](../rendering.md#conventions);
app-decomp, features-decomp and geometry-decomp are REA decompile-all of app.dll
(ev_a07a568aba572cda792623d28e86e3e34dd8c21e59063aa902d0868b806b990b), features.dll
(ev_d0b0cc05a2961dd837f4977caa7869f3d431c395749aad52e6fd3bb54a85c894) and geometry.dll
(ev_b27077df3d9f06763cd45942c939577661b858794494267e749138783aa8a678).

## Frame order and layers (traced)

`app: eApplication::SetupRC` (0x10014b70) and `exe: 0x00403330` build the operation list
(`eContext::Add(op, before)` inserts before `before`, `OP_NONE` appends; 0x1004eaf0):
sprite.batching, sorting.stripe, sprite.mesh, line.mesh, shadowcaster, water_reflection,
fogofwar, [zpass if `r_useZPassLayer`], clear, background, entity_opaque,
entity_opaque_biased, ground, [occlusion_test], entity_alphatest, groundstatic,
grounddecal, grounddynamic, shadow, waterscissor, water, alpha, alphazwrite, halo, glow,
refraction, debug, info, pp_bloom, pp_motion_blur, dialog. The exe adds sprite.gui_cache
first, m2FlagLayerFirst/Second before halo, fullscreen_video before debug, and appends
sprite.gui_batching, gui_video, pp_css_layer. `clear` (0x1004e620, 0x1004e780) uses the
haze colour when haze is on, else the context colour, and Z 1.

| Layer | Z | Sort | Bias | Flags |
|---|---|---|---|---|
| background | off | – | – | HAZE_OFF |
| entity_opaque (desc 0x100524c0) | write | front to back | – | LIGHTING, WATER_REFLECTION, SHADOW, FOG_SIMPLE |
| entity_opaque_biased (desc 0x10052520) | write | front to back | 0.2 | entity_opaque's + SHADOW_RECEIVER |
| ground; entity_alphatest | write | none; front to back | – | |
| groundstatic, grounddynamic | test | front to back | 1.0 | |
| grounddecal | test | none | 1.0 | |
| water (desc 0x10048080) | test | – | – | FOG_USING_MAP, LIGHTING, SHADOW |
| alpha | test | back to front | 1.0 | |
| alphazwrite | write | – | – | |
| glow (desc 0x1004c790) | test | – | – | HAZE_OFF |

Z "test" is LESSEQUAL without writes, "write" is LESSEQUAL with writes. A draw goes to the
layer its render parameters name; otherwise blend none goes to entity_opaque, the test
modes to entity_alphatest, blend and above to alpha. Entity opacity (`scene: 0x1009faf0`)
moves the draw to alphazwrite with FORCEBLEND; a material of mode blend or above in alphazwrite
goes to alpha.

REA evidence: app-decomp 0x10014b70.c (order; zpass behind `r_useZPassLayer`, occlusion_test behind
`cullingAvailable`), exe-decomp 0x403330.c, render-decomp 0x1004eaf0.c, 0x1004e620.c, 0x1004e780.c (haze colour
0x10092f6c = haze +0x18, Z 1.0), 0x100524c0.c (also sets OPF_FOG_SIMPLE, missing here before), 0x10052520.c
(bias 0x3e4ccccd = 0.2), 0x10051da0.c (Z mode 1 = LESSEQUAL test, 2 = LESSEQUAL write, else off),
0x10027cf0.c (layer choice, alphazwrite → alpha for modes ≥ blend), 0x10052b50.c; scene-decomp 0x1009faf0.c
(opacity < 1 → alphazwrite, tFactor alpha), 0x10034f20.c (flag 0x40 when the tFactor alpha ≠ 0xff). CLI seeded
decompile ev_f482a4f49e00e6a20c8c4546ab2ca8c9378fbc70d0c3ff7f156cd530ced70442 (water desc 0x10048080: Z mode 1,
FOG_USING_MAP, LIGHTING, SHADOW) and ev_1ebb5b6cb75f7cc9c558589cc6818b53548c7f8ed46d7edcab69d95c18296dc3 (glow desc
0x1004c790: Z mode 1, HAZE_OFF). The rows without a desc address (background, ground, entity_alphatest,
groundstatic, grounddecal, grounddynamic, alpha, alphazwrite) and the sort orders are [unconfirmed]: their
description code is not in render-decomp.

## Camera, winding and culling (traced; settles the sky question)

* Camera (0x10020460, from `eCamera::BuildView` 0x10020f00): forward
  `f = normalize(target - eye)`, right `r = normalize(Z × f) = (-f.y, f.x, 0)/len`
  ((1,0,0) if f is vertical), up `u = f × r`; view = `(r·(p-eye), u·(p-eye), f·(p-eye))`.
  `BuildProjection` (0x10020810) is D3D left-handed: m00 = 1/tan(fov/2) (fov spans x),
  m11 = aspect·m00, m22 = far/(far-near), m23 = 1, m32 = -near·m22. Looking along +Y, +X
  is on the left: the world is shown left-handed.
* Assets are stored mirrored in Y and placed through a Y mirror (`.mdl` root
  `orientation 1 0 0 0 -1 0 0 0 1`, the land bone in `set/landscape/startup/land.set`,
  the sky Paint), so the picture is not mirrored. Seen: in stored meshes (b-a)×(c-a)
  points against the vertex normals (triangles agreeing: castle 3/4367, a unit 0/1018, a
  weapon 0/116, 11_tutorial land 0/27144, sky 0/224); after the mirror, front faces are
  clockwise on screen.
* Cull (0x1004ee20): primitive flag bit 0 → D3DCULL_CCW, bit 1 → CW, neither → NONE.
  `ePolyMesh::Render` (0x10027cf0) sets bit 0 unless SUBM flags bit 0 (two-sided), as
  does terrain paint (`scene: 0x10040490`). The sky extender (`scene: 0x100b9e00`) loads
  `interface/scene/sky/.mesh` and dynamic_casts it to ePolyMesh, so it is culled CCW too
  (SUBM flags 0); its normals point inward and Paint (`scene: 0x100b9990`) negates row 1,
  the mirror models get, so the inner faces are front faces. No special cull state.
* Port: glam `look_at_lh` + `perspective_lh` with wgpu `FrontFace::Cw`, `Face::Back`. A
  right-handed look-at (m2view today) shows the game mirrored and front faces CCW.
* Depth bias: the layer bias (description +0x1c) reaches the camera via
  `eLayer3d::SetupProjMatrix`; `BuildProjection` post-multiplies a z translation of
  `-bias·r_scaleBias/65535` (NDC z −1.53e-5 per unit). `r_scaleBias` = 1.0 (0x100a8c10,
  registered at 0x100626d0). `eRenderDevice::SetDepthBias` (0x10055a30, D3DRS_DEPTHBIAS)
  runs only with `r_useDepthBias` (0x100a8c40), default 0.

REA evidence: render-decomp 0x10020460.c (forward, `K × f`, I when |f.z| = 1, up `f × r`), 0x10020f00.c,
0x10020810.c (m00, m11 = (w/h)·m00, Q, bias ·1.5259022e-05), 0x10020e90.c, 0x10055a30.c (D3DRS 0xc3),
0x1004ee20.c (D3DRS_CULLMODE 3/2/1), 0x10027cf0.c (SUBM flag bit 0); scene-decomp 0x10040490.c (terrain flags `| 9`),
0x100b9990.c (rotZ(azimuth + π), row 1 negated). Mirrored stored meshes are data. Sky extender: CLI seeded decompile scene 0x100b9e00
ev_e3a6b96def118eb962577dfe0cbbb7b6f84e66a25145ba8a96b6cf3495093ea9 (loads `/interface/scene/sky/` + `sky`, dynamic_cast
to ePolyMesh). `r_scaleBias` 1.0: seeded decompile of 0x100626d0 ev_4bc37856bc89429c6ecab87244f3060a166dade8089a97715fea54e1b95d0ed0;
`r_useDepthBias` 0: inspect ev_32957b8f8c5429cbe4ab6d383b1a7eee889cb8f21c289258dcf052eb6eab280a (written only at
0x1006271a) and ev_863df8183713de7862ecd0bb52977d411b42f6932b183128aa0b9f952e378295 (`MOV byte ptr [0x100a8c40],0x0`).

## Materials (traced)

Base `eMaterial` (ctor 0x1001ad90; keys in LoadLocal 0x1001a3e0 and LoadIt 0x10001660):

| Key | Field | Default |
|---|---|---|
| `diffuse "tex"` | texture slot 0 (vector at +0x14, 8-byte entries) | – |
| `blend` none, test_equal, test, blend, add, sub, mod2x | +0x30 bits 13–15 = 0..6 (names 0x10065b08) | none; an unknown name stores 7, which SetupBlend ignores |
| `alpharef N` | +0x32 low byte | 127 |
| `luminosity C` | +0x28 (colour or colour word) | black |
| `luminosity_glow`, `no_lighting` | +0x30 bits 11, 12 | off |
| (set by code) | +0x30 class id (bits 0–6), filtering (7), GlobalEnvmap (8), TangentSpace (9), WriteAlphaOnly (10); +0x32 LinkedLight 0x100, NeedUVTM 0x200 (sprites clear it); +0x2c geometry P-bits (0x10002950) | filtering, NeedUVTM on |

`NoLighting()` (0x10001580) = no_lighting, add or mod2x. `.def` overrides (0x1001b060):
`materials/luminosity/color`, `.../glow`, `depend_on_wind`. Seen: blend none 760, test
230, blend 147, add 18; classes blend 711, water 52, bump 44, envmap 14–20, sky 1, simple.

| Class | Extra keys → field (default) | Shaders | Notes |
|---|---|---|---|
| simple | – | simple_vs, simple_ps | |
| blend (0x10065edc) | `diffuse1` → slot 1 | twotex_ps | TWO_TEX; forced opaque with two textures [unconfirmed] |
| multiply | `diffuse1`, `modulate2x` → MOD2X | twotex_ps | `r_noLightmapMtl` drops MOD2X [unconfirmed]; unused |
| morph | `diffuse1`; `.def` `morph.k` → +0x34; prim+0x62 = round(255 - 255·clamp01(k)) [unconfirmed] | twotex_ps, PS c30 = that/255 (0x1001fae0) | unused |
| vertex_color | – | simple, VCOLOR, TEXCOORDS=0 | unused |
| envmap (0x100660ac) | `envmap` cube → slot 1 (absent: GlobalEnvmap, `global_env_map` 0x100b0514), `mask` → slot 2, `amount` → +0x34 (1.0) | envmap_ps (REFLECTION_CUBE, MASK) | PS c3 = amount, splat, without mask |
| bump (vtable 0x10065fbc) | `bump` → slot 1 (s3), `specular` → slot 2 (s4), `color` → +0x34 (0; alpha 0 → 1; only with reader flag 8), `bumpiness` → +0x38 (1.0, ≥ 0) | bump_specular/bump_spec_vs, _ps | BUMP needs option `bump`, SPEC option `specular`; DDA glossiness = alpha·100/255; OnPassBegin 0x1001e700 |
| water (0x100674a4) | `simple` slot 0, `environment` slot 1, `bumpvolume` slot 2, `color` (DGREEN), `specularpower` (0), `period` (2.0), `reflectionmin` (0.01), `reflectionmax` (1.0), `reflectionpower` (2.0), `fakereflection` (off) | bump_specular/water_vs, _ps | data spells `bumpVolume` and `FakeReflection` (keys compare with std::string ==; io's `eReader::GetIdent` 0x10018570 can lowercase idents, whether the material reader asks for it is [unconfirmed]); `envamount` is never read |
| sky (`scene:` vtable 0x1012268c) | base keys | sky.hlsl, fixed (`scene: 0x100b9fd0`) | ctor sets GlobalEnvmap and space 0 |
| silhouette, highlight (`features: 0x10038530, 0x10038550` [unconfirmed], not function starts in features-decomp) | none | silhouette_ps (TEXTURED, HAZE) | no context adds their layers in M2 |

REA evidence: render-decomp 0x1001ad90.c (ctor: +0x32 = 0x7f | 0x200, +0x30 = class | 0x80, +0x28 BLACK), 0x1001a3e0.c,
0x10001660.c (LoadIt, same body), 0x10001580.c, 0x10002950.c, 0x1001b060.c, 0x1001e360.c (blend), 0x1001fff0.c (multiply),
0x1001fca0.c, 0x1001fae0.c (morph), 0x1001f5f0.c, 0x1001f8c0.c (envmap, amount 1.0, bit 0x100), 0x1001e420.c, 0x1001f350.c
(bump, bumpiness 1.0), 0x1001e700.c, 0x10049320.c, 0x10049a70.c (water keys and defaults), 0x1001f980.c (REFLECTION_CUBE);
scene-decomp 0x100b9740.c (sky ctor), 0x100b9fd0.c; features-decomp 0x10037890.c (silhouette_ps); exe/app have no
`silhouette`/`highlight` operation strings. CLI read-bytes render
ev_4eedfb588e65c9028529747cc6a60add8a4860b27f82939ec94877dfe49c9b37 (vtables 0x10065edc, 0x10065fbc, 0x100660ac with their
RTTI locators, `twotex_ps`, `bump_specular/bump_spec_*`, BUMP, SPEC strings), ev_ecd5f44247b31c81af03694a3103d91c65dd8e8315b5e56c30527c07afdaeda3
and ev_28554f475fd265d340fab422a5838f0a8dc11189f172a2edcff8f4da66e17bae (blend name table 0x10065b08: NONE 0, TEST_EQUAL 1, TEST 2,
BLEND 3, ADD 4, SUB 5, MOD2X 6), ev_97b890896e9da931fbf9209e70662eede16e994bd89b19b4fc4b884e87580486 (water vtable 0x100674a4);
scene read-bytes ev_bedcfb9bf5852353e20fb8f82908d8636e93afe73d1df3eddbe81db85d80360c (sky vtable 0x1012268c); inspect
ev_6d17189d0b2c81178bd1527a66c6feaf58a9bbef43fbd8ad7af5b0e09328bb6a (`global_env_map` eTexture at 0x100b0514). Usage counts are data.

## Shader defines and maths

Shaders ship as HLSL under `shader/`. Defines come from the P-bitset at prim+0x5c (eBool →
NAME, eInt → NAME=v, eEnum its text; `@` names are not emitted [unconfirmed]) and a per-pass byte
(ADDITIVE_PASS, LIGHTS, LIGHT_TYPE). Traced:

| Define | When |
|---|---|
| HAZE | layer lacks OPF_HAZE_OFF and haze is on (0x1001a530) |
| BOUNDARY_HAZE | terrain, models with flag 0x80, decals, grass, sprites; kept only if the boundary is enabled (always) |
| NO_NORMAL, VCOLOR, TEXCOORDS | format lacks 0x2; format has 0x4; (format >> 4) & 0xf |
| TFACTOR, FORCEBLEND | primitive flag 4 or 0x40; flag 0x40 |
| COMPRESSED_NORMAL, UV_FROM_POSITION | group meshes; decals [unconfirmed] |
| SHADOW | `@shadow_type` (0x1001a6f0), not in additive passes |
| FOGMAP, FOG_OF_WAR | fog-of-war type 1, 2 (0x10019ce0; CLI seeded decompile ev_0b1152bf8ecb0cf7ba65ec9f6ba8ee3cc5f09c963598798d78b8cbe3a1940ba1) |
| SIMPLE, SKIN_2B, SKIN_3B, WIND, WIND_GLOBAL, SPRITE, DECAL | geometry type (0x100687a8) |
| water: BUMP, SPEC, TANGENT_FROM_DIRECTION, REAL_REFLECTION | BUMP needs option `bump` and a `bumpvolume` texture; SPEC needs SM3, option `specular` and specularpower ≠ 0; TANGENT_FROM_DIRECTION when the format lacks 0x100; REAL_REFLECTION = !fakereflection && GlobalEnvmap && reflection_type == 2 |

REA evidence: render-decomp 0x1001a530.c (HAZE, BOUNDARY_HAZE cleared when haze +0x32 is 0; the eHaze ctor
0x1004b8d0.c sets it to 1 and no render or scene function writes it), 0x10027cf0.c (VCOLOR, TFACTOR, FORCE_BLEND,
BOUNDARY_HAZE for flag 0x80), scene-decomp 0x10040490.c (terrain VCOLOR, BOUNDARY_HAZE), 0x1001a6f0.c (SHADOW,
CROSS_SHADOW, FILTER, ATI_DEPTH), 0x10049450.c and 0x100491b0.c (water defines, options `bump`, `reflection`);
geometry type names 0x100687a8 = SIMPLE 0 … DECAL 6 by CLI read-bytes ev_cfbb60af39dedba146c2b30e5668c5f695f43917e8cc0c9a857e2127100b893a.
The HLSL below is shipped data.

Seen in the HLSL (L = summed lighting, lum = PS c13):

* simple `(L + lum)·tex0 [·tFactor] [·vcolor]`, additive passes also ·a; twotex
  `2·(L + lum)·(TWO_TEX ? lerp(tex1, tex0, vc.a) : tex0)`, a = tex0.a, then ·vcolor.
* envmap `(L + lum)·tex0 + cube(uvw)·(mask or c3)`, `r = reflect(cam - posW, N)`,
  `uvw = (-r.x, -r.z, r.y)`. bump `n = normalize(2·tex.agb - 1)·bumpiness`, spec
  `pow(N·H, c31.a)·c31.rgb·specTex`, tFactor always. Water Fresnel
  `lerp(rmin, rmax, pow(1 - |V·N|, rpow))`.
* Lights: parallel `max(N·-dir, 0)·I`, point ×`saturate(d·a.x + a.y)`, spot
  ×`saturate(cosθ·a.z + a.w)`. Wind `xy += c16.xy·sin(t)·s`.

## Render states per blend mode (SetupBlend 0x10019e10, traced)

| Mode | Alpha test | Blend |
|---|---|---|
| none | off | off |
| test_equal, test | EQUAL, GREATER alpharef | off |
| blend | GREATER 0 | SRCALPHA, INVSRCALPHA |
| add | GREATER 0 | ONE, INVSRCCOLOR |
| sub | GREATER 0 | REVSUBTRACT, ONE, ONE |
| mod2x | off | DESTCOLOR, SRCCOLOR |

FORCEBLEND turns none and the test modes into blend. Additive light passes use
ONE/INVSRCCOLOR, BLENDOP ADD and a black haze colour.

REA evidence: render-decomp 0x10019e10.c: modes 3..6 set ALPHAFUNC GREATER, ALPHAREF 0 and alpha test on unless
mode 6, so add and sub test GREATER 0 (the table said "not recorded" before); the test modes skip the alpha test
when the global byte 0x100a3a04 is set (it also sends `entity` draws to entity_opaque in `ePrimitive::Insert`
0x10052b50.c). Additive passes: 0x1001e700.c, 0x100496f0.c.

## Per-draw constants (traced)

| VS | | PS | |
|---|---|---|---|
| c3 | light direction (shadow sm.hlsl only) | c1 | ambient × intensity |
| c4 | haze (1/(End-Start), End, width, 0) | c2 | tFactor |
| c5 | haze rectangle (minX, minY, maxX, maxY) | c3 | class parameter (envmap amount; bump (bumpiness, 0, 0, 0); water rmin, rmax, rpow) |
| c6 | camera origin (camera +0x3c) | c4, c5 | camera; water colour |
| c7–8 | UV transform rows | c6–9 | transpose(main view·proj), REAL_REFLECTION only |
| c9–12 | transpose(view·proj) (camera +0x184) | c11, c12 | haze colour; (r_fogAmount, r_fogBrightness) |
| c13–15 | world | c13 | luminosity, set in pass 0 only and never cleared, so additive passes add it again |
| c16–17 | wind vector, or sky dome axes | c14–29 | 4 lights × (diffuse.rgb, I), (position, 1), (−1/(r−r0), r/(r−r0), 1/(cos(a0/2) − cos(a/2)), −cos(a/2)·z), (direction, 1); r0/r inner/outer range, a0/a inner/outer cone |
| c20, c21 | decal tangent [unconfirmed]; water phase (frac(t/period), 1, 1, 1) | c30 | morph |
| c96–99 | fog map transform | c31 | bump (spec.rgb·light specular, spec.a·100/255; local passes use the local light's colour); water (light specular, specularpower·100) |

Camera constants come from `SetupShaderCamera` (0x10059b50), lights from
`SetupShaderLights` (0x10059e70).

REA evidence: render-decomp 0x10059b50.c (VS c6, only in shadow mode 0), 0x10019d00.c (VS c7–8), 0x10019d40.c
(SetupWorldTransform, VS c13), 0x10027710.c (VS c16), 0x10051e70.c (VS c5 = haze +0x1c..+0x28, VS c9–12 =
transpose(camera +0x184), Z usage desc +0x20, bias desc +0x1c), 0x1004ba30.c (VS c4), 0x1004b980.c (PS c11),
0x1003e940.c (VS c96–99, PS c12, s10 linear, no mips, CLAMP), 0x10059e70.c (PS c1, c14–29), 0x1001e700.c
(bump PS c2, c3, c4, c13, c31), 0x100496f0.c (water PS c2–9, c13, c31, VS c21), 0x1001f690.c (envmap c3),
0x1001fae0.c (c30). VS c3 and c88 are in the shadow code (shadows.md).

## Lighting (traced)

* Pass 0 uses the sun description (light id prim+0x58, default 2), parallel (descriptions
  zeroed at 0x1003f9c0, LT_PARALLEL = 0). Passes 1..N each add one group of same-type
  local lights: up to 3 on SM3, 2 on SM2, 1 for bump on SM2 (`GetPassCount` 0x10059c90).
  `MostEffective` (0x10040980) keeps lights by `lights_quality`: off 0, medium 3, full all.
* Local lights are never shadowed [O]: `eMaterial::OnShaderSetup` (render 0x1001ae80) sets
  the pass bit DAT_100a3abc for every pass above 0, and `OnShaderInit` (0x1001a6f0) adds the
  `SHADOW` / `CROSS_SHADOW` defines only when that bit is clear, so only pass 0 (the sun)
  multiplies by the shadow term (simple_ps.hlsl `k *= shadowTerm` inside `#if SHADOW`). The
  port's `local_lights` is added after the shadowed sun term, the same (REA decompile
  ev_e5a29735…, ev_cfdd8287…).
* Local intensity = global × local × own; `global_intensity` scales the sun diffuse (.w)
  and the ambient on the CPU, not the specular.
* Highlight descriptions (render 0x1003f920, run by the sun setters such as `xLight::Ambient`
  0x1003fc30, which the scene light preset 0x100b8d90 calls): desc0 ambient A·h, desc1 ambient (A.r·h,
  A.g·h/2, A.b·h/2), h = `r_highlightAmount` (2). Hover (`exe: 0x5785d0`, 0x579350) draws
  with light id 0 and moves desc0's ambient between the sun's (desc2) and max(sun ambient,
  `m2HiColor`) over `m2HiFadeTime` (initialize.con: 220 220 220, 0.5 s).

REA evidence: render-decomp 0x1003f9c0.c (memset of three 0x60-byte descriptions), 0x10059c90.c, 0x10040980.c
(count from `lights_quality` 0x10092c9c, registered in 0x10042cf0.c; the off/medium/full values are option data
[unconfirmed]), 0x10059e70.c (pass 0 PS c1 = ambient × desc +0x54), 0x1003f920.c (desc0, desc1 from desc2 with
h = 0x100a5264; its default 2 [unconfirmed]: the only write, 0x10061170, is an x87 store,
inspect ev_ba9ba626bc63788c188b0084fc6683e0201af07342398082b59c1231763dc156), 0x1003fc30.c; scene-decomp 0x100b8ce0.c (local light intensity =
global × local); exe-decomp 0x5785d0.c, 0x579350.c (desc0 ambient max and fade). The highlight code was cited as
`scene: 0x100b8d90` before; that is the light preset Apply, the maths is render 0x1003f920.

## Haze (traced)

* `eHaze` (0x10092f54, ctor 0x1004b8d0): Start/End +4/+8 (2000/4200), MinStart/MinEnd
  +0xc/+0x10, colour +0x18 (0xFFB4BED2), rectangle +0x1c, width +0x2c (500). `Update`
  (0x1004bb30): `off = max(camDist - 100, 0)` (camera +0x18), Start = MinStart + off,
  End = MinEnd + off (a factor at 0x10092f50 is 1.0 and never written).
* `On` (0x1004ba30), per primitive from `eLayer::RenderPrepare` unless HAZE_OFF: on =
  enable && End > Start && Start ≥ 0; sets VS c4 and PS c11 (black for add and mod2x).
* tools.inc: `haze = saturate((End - |c6 - posW|)·c4.x)` per vertex; BOUNDARY_HAZE, per
  axis, `k = max(min(x - minX, maxX - x), 0)`, `haze *= k/width` when k < width. SM3
  pixel: `rgb = lerp(hazeColor, rgb, haze)`; SM2 uses fixed-function fog: `On` sets D3DRS_FOGENABLE, FOGVERTEXMODE LINEAR and
  RANGEFOGENABLE below shader model 3.
* `scene: eClipper::UpdateHaze` (0x100c6620) copies the clipper rectangle and sets width =
  `r_hazeBoundaryDistance` (25). The far plane is clamped to camera +0x8c (`BuildZRange`
  0x10020960); the reflection camera puts the haze End there.

REA evidence: render-decomp 0x1004b8d0.c (2000, 4200, 0xFFB4BED2, width 500, +0x30 0, +0x31 0, +0x32 1),
0x1004bb30.c (Start = MinStart·factor + off, End = MinEnd·factor + off, +0x14 = End), 0x1004ba30.c (Start < 0 turns
haze off), 0x1004ee20.c; scene-decomp 0x100c6620.c (width = 0x101b1a3c, rectangle). CLI read-bytes
ev_4f78feea6507923570e3c838f29794ecdbfbdea63b58a9ad321e0fa9efcf254a (eHaze at 0x10092f54, vtable 0x10065b60, factor
0x10092f50 = 1.0). `r_hazeBoundaryDistance` (0x101b1a3c) 25 is [unconfirmed]: its only write,
scene 0x10114900, is an x87 store (inspect ev_137d127e3ff485ac9257e9f746047ecb5259e60a0587ae8c6a32414de3f22ec1,
ev_8b037044c4d799c07f8047ec9680f7fe55b0bdb1249e6e74a11da007c69fd9b1). The tools.inc maths is shipped data.

## Environment presets (`scene:`, traced)

| Section | Keys (default) | Renderer |
|---|---|---|
| haze (Apply 0x100b8830) | enable (0), color (0xFFB4BED2), start (3000), end (4200) | enable, colour, MinStart, MinEnd |
| light (Apply 0x100b8d90) | direction (−0.78, 0, −0.62), ambient 0xff4b4b4b, diffuse 0xff7f7f7f, specular 0xffffffff, night, global_intensity 1, local_intensity 1 | sun; direction is the travel direction, normalised (zero → (0,0,1), \|z\| < 1e-5 → (0,0,−1)); shaders light with −dir |
| sky (0x100b9c00) | enable, globalEnvironment, luminosity, space | `global_env_map` is set even when disabled |
| thunder | color, interval, sound, enable | ambient flash with white diffuse, toggled 30% of the time |
| wind | speed → WindSpeed (unused by render), amplitude → windAmplitude | render 0x1005b890: `p = sin(0.01·\|xy - (500, 500)\|)` (local; 0 for global); direction = world⁻¹·(0.4, 0.91, 0)·amplitude·0.005 (local) or ·0.05 (global); phase `z = 2π·(frac(t/4) + p)` |
| weather | particle effects | not traced |

Sky dome (Paint 0x100b9990): rotZ(light azimuth + π) scaled by ≈12.85, row 1 negated, at
(cam.x, cam.y, WaterAltitude; the eye z when `space` is set); s0 CLAMP; VS c16/c17 = (c, s, 0)/(s, −c, 0); PS c13 white.
sky.hlsl: `z = 0.999·w`, `d = normalize(posW + (0,0,150) - c6)`,
`uvw = (d·c16, d.z, d·c17)`. Seen mesh: 114 vertices, format 0x17, vertex alpha 0 for
z ≤ 0, 0x40 near z 19–22, 0xff from z 38, so it fades into the clear colour.

REA evidence: scene-decomp 0x100b8830.c (haze apply: +0x30, MinStart, MinEnd, colour), 0x100b8bf0.c (haze keys),
0x100b8d90.c (direction, zero → K, |z| < 1e-5 → _K), 0x100b8f00.c (light keys; global and local intensity default 1),
0x100b9c00.c (sky apply; `global_env_map` before the enable test), 0x100b9990.c (sky paint), render-decomp 0x1005b890.c
(wind: (0.4, 0.91, 0) unxformed, ·0.005 local, ·0.05 global, w 1/0, phase). The other preset defaults (haze enable,
colour, start, end; light direction and colours) and the thunder behaviour are [unconfirmed]: their constructors and
the thunder code are not in scene-decomp. Mesh facts are data.

## Water reflection (traced; how s5 is filled)

* Option `{video {water {reflection real|none}}}` (0x100491b0 → `xWater::reflection_type`,
  real = 2): real in the default and high video sets, none in low and medium (seen).
  0x10047730 then creates one 512×512 target with its own depth surface (if
  DAT_10093494, not traced; `eTarget::Create` flags 3).
* Per frame (`scene: 0x100a00c0`): plane z = WaterAltitude; the reflection camera copies
  the main one (far = haze End, +0x94 = 0.5) and `eCamera::MakeReflective` (0x10021a40)
  reflects eye and target and sets view = mirror·view (determinant −1). If water is
  visible (`scene: 0x1009ff70`) the entities in the reflected pyramid are painted.
* Draws into OPF_WATER_REFLECTION layers (entity_opaque, entity_opaque_biased only) are
  copied by `xWater::AddPrimitive` (0x10047980; from `ePolyMesh::Render`, `eSprite::Draw`
  with the reflected billboard basis, 0x1002cc60) into water_reflection, CCW and CW
  swapped. Ground, alpha-tested, blended and sky draws are not reflected.
* water_reflection (vtable 0x10067324, Execute 0x100477d0): clear the target as `clear`
  does, reflection camera with bias 0, MSAA off [unconfirmed], user clip plane 0 = the water plane in
  clip space (D3DXPlaneTransform); per draw the layer's projection, cull and Z write.
* Water pass (0x100496f0): REAL_REFLECTION binds the target to s5 and PS c6–9 =
  transpose(main view·proj); otherwise s5 = the `environment` cube or `global_env_map`.
  Plane points land on the same pixel in both cameras, so the shader samples at the main
  projection of `posW + (N.x, N.y, 0)·4`, mapped by `·(0.5, −0.5) + 0.5`.

REA evidence: render-decomp 0x100491b0.c, 0x10047730.c (512×512, `eTarget::Create(…, 3)`), 0x10047980.c
(reflection_type 2, OPF_WATER_REFLECTION, bit 0 ↔ bit 1), 0x100477d0.c (ClearTarget, SetDepthBias 0, plane through
the transposed 0x100a60e4, ZWRITE = desc +0x20 == 2), 0x100524c0.c, 0x10052520.c (WATER_REFLECTION flag),
0x10021a40.c, 0x100496f0.c, 0x10049b70.c; scene-decomp 0x100a00c0.c (plane (0, 0, 1, −w), +0x94 = 0.5, +0x8c =
haze End), 0x100b9990.c (sky draws in L_BACKGROUND, which lacks OPF_WATER_REFLECTION). The value names real/none
are option data; vtable 0x10067324 with Execute 0x100477d0 at slot 11: CLI read-bytes
ev_97b890896e9da931fbf9209e70662eede16e994bd89b19b4fc4b884e87580486. The sampling maths is shipped HLSL.

## Texture sampling and colour space (traced)

* `SetFiltering` (0x10059bd0). Video options (`interface/cs/default_options.set`):
  anisotropy 4x, trilinear, gamma/brightness/contrast 1, bloom 0.14, glow 0.5, bump,
  specular, environment and refraction on; the low set turns most off. `r_mipbias` 0.
  WRAP by default; CLAMP for sprites and decals (`Tile()` 0x1001a150), envmap s5 and the
  sky; water s3 WRAP [unconfirmed]; fog map s10 linear CLAMP without mips.
* No sRGB states: textures are sampled and blended as stored, in gamma space; gamma,
  brightness and contrast go through SetDeviceGammaRamp [unconfirmed]. Use non-sRGB formats to match.

REA evidence: render-decomp 0x10059bd0.c (filtering on: MAG linear, MIN/MIP from options, anisotropy ≥ 1; off:
point, mip point only with 0x100afe9c), 0x1001a150.c (geometry types 5, 6 = SPRITE, DECAL clamp), 0x1001f690.c
(s0 by Tile, s5 CLAMP), 0x1003e940.c (s10), 0x10061be0.c (`r_mipbias` registered with 0). Option values are data.

## Glow, bloom and fog of war (traced)

* Glow (0x1004c4f0, 0x1004c140): luminosity_glow draws are set up again (no haze, one
  pass, light id 2, intensity zeroed) into a target cleared to 0, then downscaled (max),
  thickened, blurred H and V and added ONE/ONE × glow (0.5); `r_glowScale` 8. Bloom
  (0x1004bbb0): `lerp(scene, blur(viewport/4), 0.14)`; `r_bloomScale` 4. The /4, `r_glowScale` 8 and
  `r_bloomScale` 4 are [unconfirmed].
* Fog of war: `lumK = 1 - min(fogK + r_fogAmount, 1)` (0.7), colour ×
  `lerp(r_fogBrightness, 1, fogK)`; the game sets `r_fogBrightness` 0 and
  `r_fogHalfBrightness` 1; fog map = max(instant, overall·halfBrightness) [unconfirmed here; fog.md].

Port (`m2_render::post::Glow`, gpu.rs): after the main pass the draws whose material
has `luminosity_glow` are drawn again into a black target with the scene's depth (LessEqual,
no write change), with the frame's `clip.w` = 1: no haze, the sun's term dropped (ambient
only) [I: light 2 is read as the sun]. The target is scaled down by 8 with glow.hlsl's
`DownscalePS` (max of the centre and four half-texel taps), thickened with `ThickenPS`
(max over 4 × 4 taps 3 half texels apart), blurred with gauss_blur horizontally then
vertically and added ONE/ONE × `video/glow` before the bloom. Only two material
libraries use `luminosity_glow` (`entity/fx/fx_meshes/heal_base`, `star`; test
`glow_and_uv_scroll_users`), so it shows on fx meshes only; nothing was compared with the
running game.

## UV animations

`{animation {uv "name" {view V} {shiftU from to step [pingpong] [random_start_phase]}
{shiftV ..} [autostart]}}` (scene.dll bone_ani_uv.cpp: key reader 0x10025da0, shift
reader 0x10025c00 with the step × 50) builds an eUvAnimator (0x10026330, vtable
0x1011c5f0, read_bytes `ev_969285b0bb1e4b6c71ceba580f5779ca5a5d9d3b358a1a8a9a107febbe06cc71`;
function `ev_db4bf5aa959dd3176b410f172808a84bbdb7814b10034ad2d727f4ec0f7fb5dc`). Each
quant (0x10026200) moves each shift by step·delta (0x10025ce0): past the end it jumps
back to the start, or turns round with pingpong; the start value is `from`, or a random
point of the range with `random_start_phase` (0x10026420). The offsets go to
ePolyMesh::UVTransform. 78 defs have UV animations and 43 of them move [O]: 19 water
defs (water_m2_02 `{shiftV 0 1 0.0006}`, the sea, river and foam defs; water_m2_01 has
no shift and stays still), 4 landscape patches (lava_01..03, waterfall), 3 rock
cracks, 8 fx meshes (`big_light`, `magic_trap`, `lava_plane`, ...), 2 hero items, 6
monsters (boss_lich, undead_ghost's view "ghost_skin", ...) and
`tower_magic_uv.inc`. The port (`UvAnim` in scene.rs) adds the offsets to the texture
transform's translation of the draws of the named view (every view when the def
names none) on map entities, unit models (load_unit) and fx meshes; the random start
comes from a hash of the placement [I], and `autostart`'s default is taken as on [I]. In the
real game the lava ribbons of pp01 (lava_01, no `autostart`) scroll on their own [R]:
frames of the explored lava 1.84 s apart move about 26 px at 4K, linearly (52 px over
3.66 s), against about 28 to 32 px for the port's (`m2view map/pp01 --no-fog`, nearly
the same framing) over the same time; this backs the default [R, rough].

Def overrides of the material (0x1001b060): `materials/luminosity/color C` sets the
luminosity and `materials/luminosity/glow` the glow bit on the def's views [O]. The
port applies both (`LumOverride` in scene.rs) on map entities, units and fx meshes;
the only glow users are fx meshes (`big_light`, `big_light_central`, `heal_base`,
`star`), so the glow pass lights up with mass heal, level up and the like.

REA evidence: render-decomp 0x1004c4f0.c (copies draws with material bit 11, one pass, light id 2, saves light 2
+0x54; clear to black), 0x1004c140.c (downscale, copy with a second shader, blur H and V, ONE/ONE with PS c1 =
0x100a654c, light 2 +0x54 restored), 0x1004bbb0.c (blur H and V, SRCALPHA/INVSRCALPHA with PS c1 = 0x100a64e8).

## Open questions

1. States of the halo, refraction and m2Flag layers; shadows.
2. Other `eReflectionType` names; what DAT_10093494 and reflection camera +0x94 do;
   whether features.dll (it imports OPF_WATER_REFLECTION) flags its own layers.
3. Haze enable/boundary bytes (+0x30..+0x32); is the main camera's far also the haze End?
4. The exact bump normal scale, a user of light id 1, weather.
