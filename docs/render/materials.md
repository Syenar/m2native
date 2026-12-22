# Materials, lighting and haze

How the original renderer (D3D9) draws materials, lights, haze and environment presets.
Addresses are render.dll unless marked `scene:`, `app:`, `features:` or `exe:`. "Traced"
means read in the binaries, "seen" means observed in shipped data or shaders, "inferred"
means reasoned but not confirmed. Z up, row vectors (`p·M`), colours 0xAARRGGBB with
floats = byte/255.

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
| entity_opaque (desc 0x100524c0) | write | front to back | – | LIGHTING, WATER_REFLECTION, SHADOW |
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
moves the draw to alphazwrite with FORCEBLEND.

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
| blend (0x10065edc) | `diffuse1` → slot 1 | twotex_ps | TWO_TEX; forced opaque with two textures |
| multiply | `diffuse1`, `modulate2x` → MOD2X | twotex_ps | `r_noLightmapMtl` drops MOD2X; unused |
| morph | `diffuse1`; `.def` `morph.k` → prim+0x62 = round(255 - 255·clamp01(k)) | twotex_ps, PS c30 = that/255 (0x1001fae0) | unused |
| vertex_color | – | simple, VCOLOR, TEXCOORDS=0 | unused |
| envmap (0x100660ac) | `envmap` cube → slot 1 (absent: GlobalEnvmap, `global_env_map` 0x100b0514), `mask` → slot 2, `amount` → +0x34 (1.0) | envmap_ps (REFLECTION_CUBE, MASK) | PS c3 = amount, splat, without mask |
| bump (vtable 0x10065fbc) | `bump` → slot 1 (s3), `specular` → slot 2 (s4), `color` → +0x34 (0; alpha 0 → 1; only with reader flag 8), `bumpiness` → +0x38 (1.0, ≥ 0) | bump_specular/bump_spec_vs, _ps | BUMP needs option `bump`, SPEC option `specular`; DDA glossiness = alpha·100/255; OnPassBegin 0x1001e700 |
| water (0x100674a4) | `simple` slot 0, `environment` slot 1, `bumpvolume` slot 2, `color` (DGREEN), `specularpower` (0), `period` (2.0), `reflectionmin` (0.01), `reflectionmax` (1.0), `reflectionpower` (2.0), `fakereflection` (off) | bump_specular/water_vs, _ps | data spells `bumpVolume` and `FakeReflection` (case-insensitive, inferred); `envamount` is never read |
| sky (`scene:` vtable 0x1012268c) | base keys | sky.hlsl, fixed (`scene: 0x100b9fd0`) | ctor sets GlobalEnvmap and space 0 |
| silhouette, highlight (`features: 0x10038530, 0x10038550`) | none | silhouette_ps (TEXTURED, HAZE) | no context adds their layers in M2 |

## Shader defines and maths

Shaders ship as HLSL under `shader/`. Defines come from the P-bitset at prim+0x5c (eBool →
NAME, eInt → NAME=v, eEnum its text; `@` names are not emitted) and a per-pass byte
(ADDITIVE_PASS, LIGHTS, LIGHT_TYPE). Traced:

| Define | When |
|---|---|
| HAZE | layer lacks OPF_HAZE_OFF and haze is on (0x1001a530) |
| BOUNDARY_HAZE | terrain, models with flag 0x80, decals, grass, sprites; kept only if the boundary is enabled (always) |
| NO_NORMAL, VCOLOR, TEXCOORDS | format lacks 0x2; format has 0x4; (format >> 4) & 0xf |
| TFACTOR, FORCEBLEND | primitive flag 4 or 0x40; flag 0x40 |
| COMPRESSED_NORMAL, UV_FROM_POSITION | group meshes; decals |
| SHADOW | `@shadow_type` (0x1001a6f0), not in additive passes |
| FOGMAP, FOG_OF_WAR | fog-of-war type 1, 2 (0x10019ce0) |
| SIMPLE, SKIN_2B, SKIN_3B, WIND, WIND_GLOBAL, SPRITE, DECAL | geometry type (0x100687a8) |
| water: BUMP, SPEC, TANGENT_FROM_DIRECTION, REAL_REFLECTION | SPEC needs SM3 and specularpower ≠ 0; TANGENT_FROM_DIRECTION when the format lacks 0x100; REAL_REFLECTION = !fakereflection && GlobalEnvmap && reflection_type == 2 |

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
| add | not recorded | ONE, INVSRCCOLOR |
| sub | not recorded | REVSUBTRACT, ONE, ONE |
| mod2x | off | DESTCOLOR, SRCCOLOR |

FORCEBLEND turns none and the test modes into blend. Additive light passes use
ONE/INVSRCCOLOR, BLENDOP ADD and a black haze colour.

## Per-draw constants (traced)

| VS | | PS | |
|---|---|---|---|
| c3 | light direction (shadow sm.hlsl only) | c1 | ambient × intensity |
| c4 | haze (1/(End-Start), End, width, 0) | c2 | tFactor |
| c5 | haze rectangle (minX, minY, maxX, maxY) | c3 | class parameter (envmap amount; water rmin, rmax, rpow) |
| c6 | camera origin (camera +0x3c) | c4, c5 | camera; water colour |
| c7–8 | UV transform rows | c6–9 | transpose(main view·proj), REAL_REFLECTION only |
| c9–12 | transpose(view·proj) (camera +0x184) | c11, c12 | haze colour; (r_fogAmount, r_fogBrightness) |
| c13–15 | world | c13 | luminosity, set in pass 0 only and never cleared, so additive passes add it again |
| c16–17 | wind vector, or sky dome axes | c14–29 | 4 lights × (diffuse.rgb, I), (position, 1), (−1/(r−r0), r/(r−r0), 1/(cos(a0/2) − cos(a/2)), −cos(a/2)·z), (direction, 1); r0/r inner/outer range, a0/a inner/outer cone |
| c20, c21 | decal tangent; water phase | c30 | morph |
| c96–99 | fog map transform | c31 | bump (spec.rgb·light specular, spec.a·100/255; local passes use the local light's colour); water (light specular, specularpower·100) |

Camera constants come from `SetupShaderCamera` (0x10059b50), lights from
`SetupShaderLights` (0x10059e70).

## Lighting (traced)

* Pass 0 uses the sun description (light id prim+0x58, default 2), parallel (descriptions
  zeroed at 0x1003f9c0, LT_PARALLEL = 0). Passes 1..N each add one group of same-type
  local lights: up to 3 on SM3, 2 on SM2, 1 for bump on SM2 (`GetPassCount` 0x10059c90).
  `MostEffective` (0x10040980) keeps lights by `lights_quality`: off 0, medium 3, full all.
* Local intensity = global × local × own; `global_intensity` scales the sun diffuse (.w)
  and the ambient on the CPU, not the specular.
* Highlight descriptions (`scene: 0x100b8d90`): desc0 ambient A·h, desc1 ambient (A.r·h,
  A.g·h/2, A.b·h/2), h = `r_highlightAmount` (2). Hover (`exe: 0x5785d0`, 0x579350) draws
  with light id 0 and moves desc0's ambient between the sun's (desc2) and max(sun ambient,
  `m2HiColor`) over `m2HiFadeTime` (initialize.con: 220 220 220, 0.5 s).

## Haze (traced)

* `eHaze` (0x10092f54, ctor 0x1004b8d0): Start/End +4/+8 (2000/4200), MinStart/MinEnd
  +0xc/+0x10, colour +0x18 (0xFFB4BED2), rectangle +0x1c, width +0x2c (500). `Update`
  (0x1004bb30): `off = max(camDist - 100, 0)` (camera +0x18), Start = MinStart + off,
  End = MinEnd + off (a factor at 0x10092f50 is 1.0 and never written).
* `On` (0x1004ba30), per primitive from `eLayer::RenderPrepare` unless HAZE_OFF: on =
  enable && End > Start && Start ≥ 0; sets VS c4 and PS c11 (black for add and mod2x).
* tools.inc: `haze = saturate((End - |c6 - posW|)·c4.x)` per vertex; BOUNDARY_HAZE, per
  axis, `k = max(min(x - minX, maxX - x), 0)`, `haze *= k/width` when k < width. SM3
  pixel: `rgb = lerp(hazeColor, rgb, haze)`; SM2 uses fixed-function fog (inferred).
* `scene: eClipper::UpdateHaze` (0x100c6620) copies the clipper rectangle and sets width =
  `r_hazeBoundaryDistance` (25). The far plane is clamped to camera +0x8c (`BuildZRange`
  0x10020960); the reflection camera puts the haze End there.

## Environment presets (`scene:`, traced)

| Section | Keys (default) | Renderer |
|---|---|---|
| haze (Apply 0x100b8830) | enable (0), color (0xFFB4BED2), start (3000), end (4200) | enable, colour, MinStart, MinEnd |
| light (Apply 0x100b8d90) | direction (−0.78, 0, −0.62), ambient 0xff4b4b4b, diffuse 0xff7f7f7f, specular 0xffffffff, night, global_intensity 1, local_intensity 1 | sun; direction is the travel direction, normalised (zero → (0,0,1), \|z\| < 1e-5 → (0,0,−1)); shaders light with −dir |
| sky (0x100b9c00) | enable, globalEnvironment, luminosity, space | `global_env_map` is set even when disabled |
| thunder | color, interval, sound, enable | ambient flash with white diffuse, toggled 30% of the time |
| wind | speed → WindSpeed (unused by render), amplitude → windAmplitude | render 0x1005b890: `p = sin(0.01·\|xy - (500, 500)\|)`; direction = world⁻¹·(0.4, 0.91, 0)·amplitude·0.005 (local) or ·0.05 (global); phase `z = 2π·(frac(t/4) + p)` |
| weather | particle effects | not traced |

Sky dome (Paint 0x100b9990): rotZ(light azimuth + π) scaled by ≈12.85, row 1 negated, at
(cam.x, cam.y, WaterAltitude); s0 CLAMP; VS c16/c17 = (c, s, 0)/(s, −c, 0); PS c13 white.
sky.hlsl: `z = 0.999·w`, `d = normalize(posW + (0,0,150) - c6)`,
`uvw = (d·c16, d.z, d·c17)`. Seen mesh: 114 vertices, format 0x17, vertex alpha 0 for
z ≤ 0, 0x40 near z 19–22, 0xff from z 38, so it fades into the clear colour.

## Water reflection (traced; how s5 is filled)

* Option `{video {water {reflection real|none}}}` (0x100491b0 → `xWater::reflection_type`,
  real = 2): real in the default and high video sets, none in low and medium (seen).
  0x10047730 then creates one 512×512 target with its own depth surface (if
  DAT_10093494, not traced).
* Per frame (`scene: 0x100a00c0`): plane z = WaterAltitude; the reflection camera copies
  the main one (far = haze End, +0x94 = 0.5) and `eCamera::MakeReflective` (0x10021a40)
  reflects eye and target and sets view = mirror·view (determinant −1). If water is
  visible (`scene: 0x1009ff70`) the entities in the reflected pyramid are painted.
* Draws into OPF_WATER_REFLECTION layers (entity_opaque, entity_opaque_biased only) are
  copied by `xWater::AddPrimitive` (0x10047980; from `ePolyMesh::Render`, `eSprite::Draw`
  with the reflected billboard basis, 0x1002cc60) into water_reflection, CCW and CW
  swapped. Ground, alpha-tested, blended and sky draws are not reflected.
* water_reflection (vtable 0x10067324, Execute 0x100477d0): clear the target as `clear`
  does, reflection camera with bias 0, MSAA off, user clip plane 0 = the water plane in
  clip space (D3DXPlaneTransform); per draw the layer's projection, cull and Z write.
* Water pass (0x100496f0): REAL_REFLECTION binds the target to s5 and PS c6–9 =
  transpose(main view·proj); otherwise s5 = the `environment` cube or `global_env_map`.
  Plane points land on the same pixel in both cameras, so the shader samples at the main
  projection of `posW + (N.x, N.y, 0)·4`, mapped by `·(0.5, −0.5) + 0.5`.

## Texture sampling and colour space (traced)

* `SetFiltering` (0x10059bd0). Video options (`interface/cs/default_options.set`):
  anisotropy 4x, trilinear, gamma/brightness/contrast 1, bloom 0.14, glow 0.5, bump,
  specular, environment and refraction on; the low set turns most off. `r_mipbias` 0.
  WRAP by default; CLAMP for sprites and decals (`Tile()` 0x1001a150), envmap s5 and the
  sky; water s3 WRAP; fog map s10 linear CLAMP without mips.
* No sRGB states: textures are sampled and blended as stored, in gamma space; gamma,
  brightness and contrast go through SetDeviceGammaRamp. Use non-sRGB formats to match.

## Glow, bloom and fog of war (traced)

* Glow (0x1004c4f0, 0x1004c140): luminosity_glow draws are set up again (no haze, one
  pass, light id 2, intensity zeroed) into a target cleared to 0, then downscaled (max),
  thickened, blurred H and V and added ONE/ONE × glow (0.5); `r_glowScale` 8. Bloom
  (0x1004bbb0): `lerp(scene, blur(viewport/4), 0.14)`; `r_bloomScale` 4.
* Fog of war: `lumK = 1 - min(fogK + r_fogAmount, 1)` (0.7), colour ×
  `lerp(r_fogBrightness, 1, fogK)`; the game sets `r_fogBrightness` 0 and
  `r_fogHalfBrightness` 1; fog map = max(instant, overall·halfBrightness).

## Open questions

1. Alpha test for add and sub; states of the halo, refraction and m2Flag layers; shadows.
2. Other `eReflectionType` names; what DAT_10093494 and reflection camera +0x94 do;
   whether features.dll (it imports OPF_WATER_REFLECTION) flags its own layers.
3. Haze enable/boundary bytes (+0x30..+0x32); is the main camera's far also the haze End?
4. SM2 haze path, the exact bump normal scale, a user of light id 1, weather.
