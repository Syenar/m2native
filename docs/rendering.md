# Rendering

How m2native draws Majesty 2, and where the evidence for each part lives. The
original renderer is GEM's Direct3D 9 pipeline: `render.dll` (layers, materials,
shaders, camera, haze, shadows), `scene.dll` (land, grass, water, sky, views,
decals, fog of war layer), `pf.dll` (particle flows) and `Majesty2.exe` (the M2
camera controller, fog of war logic, building pieces). m2native reimplements it on
wgpu in `crates/m2-render`, with effects simulated on the CPU in `crates/m2-fx`.

The traced behaviour, with addresses, is in `docs/render/`:

| Topic | Document | Code |
|---|---|---|
| Layers, blend states, materials, haze, lights, water and sky shading, wind, sampling, post-processing | [render/materials.md](render/materials.md) | `material.rs`, `scene.rs`, `shader.wgsl`, `gpu.rs`, `env.rs` |
| Land, grass, ground decals, water and sky geometry | [render/land.md](render/land.md) | `scene.rs`, `grass.rs`, `decal.rs` |
| Game camera: controller, projection, z range, reflection camera | [render/camera.md](render/camera.md) | `camera.rs` |
| Fog of war: maps, visors, exploring while playing | [render/fog.md](render/fog.md) | `fog.rs`, `crates/m2/src/world/fog.rs`, `crates/m2/src/game.rs` |
| Sun shadows | [render/shadows.md](render/shadows.md) | `shadow.rs`, `gpu.rs`, `shader.wgsl` |
| Effects: particle flows, sprites, decals, lights | [render/effects.md](render/effects.md) | `crates/m2-fx`, `effects.rs` |
| Game effects (missiles, hits, fires, level ups, spells) and hero looks (equipment, texture modifiers) | [render/game-fx.md](render/game-fx.md) | `crates/m2/src/visuals.rs`, `crates/m2/src/models.rs` |
| Building pieces: which parts show at load, under construction and when damaged; bone link placement | [render/buildings.md](render/buildings.md) | `crates/m2-world/src/pieces.rs`, `buildings.rs`, `scene.rs` |

## Conventions

* Z is up. The game uses D3D9 row vectors; glam matrices are their transposes.
  The camera is `LookAtLH` with +Z up and a left-handed projection with depth 0..1.
* Every asset is stored mirrored in y and placed through a y mirror, so front faces
  are clockwise on screen: wgpu `FrontFace::Cw`, D3DCULL_CCW is `Face::Back`. An entity
  linked to a bone takes the bone's world matrix with row 1 negated
  (`scene: eLinker::UpdatePosition` 0x1008b9f0), so it goes through one mirror too.
* Shading happens in gamma space as on the original: textures and targets are UNORM,
  never sRGB.
* The game's fixed constants (vertical field of view, haze boundary width, depth bias
  scale, wind direction) are quoted with their addresses where they are used.
* Game facts are checked with REA. Each section of the `render/` documents ends with a
  "REA evidence" line. Its short names are REA decompile-all outputs, one per module:

  | Short name | Module | REA evidence id |
  |---|---|---|
  | exe-decomp | Majesty2.exe | ev_9aafb6b411f7bd09c1e4f4b31e51c855a5c83c6e4214b91b5f92cf9f66ac2f97 |
  | render-decomp | render.dll | ev_a9ab26d825ee914ec81e7aa6fe8d9efafaa2196c1e3aa9be0c96b2954f2e9b69 |
  | scene-decomp | scene.dll | ev_8570f4d5734f65091e4a56311f34f23fad6d754f0884abd8d885754bd2ef4196 |
  | pf-decomp | pf.dll | ev_c77b84b247740463af303d3588d908b72ef5826dbdfc3433c1db8b440870229f |
  | app-decomp | app.dll | ev_a07a568aba572cda792623d28e86e3e34dd8c21e59063aa902d0868b806b990b |
  | features-decomp | features.dll | ev_d0b0cc05a2961dd837f4977caa7869f3d431c395749aad52e6fd3bb54a85c894 |
  | geometry-decomp | geometry.dll | ev_b27077df3d9f06763cd45942c939577661b858794494267e749138783aa8a678 |

  `0x1008b9f0.c` after a short name is that function's file in the output. Other ids
  (MCP or CLI reads, xrefs) are written in full. Shader files (`shader/*.hlsl`) and set
  files are shipped data, not RE claims.

REA evidence: scene-decomp 0x1008b9f0.c (`xEntity::eLinker::UpdatePosition` copies the
bone's world rows and negates row 1).

## Frame

`Renderer::render` (gpu.rs) draws one frame:

1. Frame constants: the sun from the mission's environment preset
   (`set/environment/*.set`), haze range shifted by the camera distance, boundary
   haze rect from the map's clippers, fog of war transform, wind phase.
2. Shadow pass: casters into a 2048² depth map fitted to the view (`shadow::fit`):
   static draws by their boxes, dynamic draws (units, missiles, buildings raised in
   play) by their centres (render/shadows.md "Port notes").
3. Water reflection pass: the opaque entity layers seen by the mirrored camera
   into a 512² target, clipped at the water plane, without bias.
4. Main pass: the sky dome, then every draw by layer in the game's order
   (background, entity_opaque, entity_opaque_biased, ground, entity_alphatest,
   groundstatic, grounddecal, grounddynamic, groundshadow, water, alpha,
   alphazwrite), alpha back to front. Each layer has the game's Z mode and depth bias.
5. Bloom (`post.rs`): the frame at a quarter size, blurred with the 7-tap kernel of
   `gauss_blur` both ways and blended over the frame with alpha 0.14.

`shader.wgsl` holds one vertex and one fragment program with per-draw flags standing
in for the game's shader defines (simple, two-texture blend, multiply, morph,
envmap, bump with specular, water with bump volume and real reflection, the sky).
Lighting: the sun pass plus up to 8 local lights (fx lights: castle fires,
spell lights) summed in the same pass with tools.inc's point and spot
attenuation; the original draws one additive pass per group of 3 (2 on SM2)
and picks the most effective per object (MostEffective 0x10040980), the port
one list per frame nearest the camera target first [I].

## Scene

`scene::load` builds a static scene from a model folder or a map folder:

* the land mesh with its two-texture materials, the heightmap for placement;
* every entity of `map` and the `.mi`, placed through bone links and constrain
  modes, with its layers, materials and cull states; of the building pieces those the
  game's building logic shows (static meshes for whole buildings, parts for damaged
  ones and ones under construction, scaffolds while building);
* ground decals projected onto the land triangles;
* grass clusters from `.grass`, one draw per cluster and texture;
* the fog of war at mission start, which also hides entities in unexplored cells;
* the sky dome and the environment cube; effect placements for `m2-fx`.

`effects::Effects` runs the map's `{fx}` entities and turns their sprite quads
into per-frame draws; `camera::GameCamera` is the game's camera controller.

## Viewer

`m2view NAME` shows a model or a map; maps start on the game's start view at the
castle door with the game camera, its zoom and pitch limits. `--shot OUT.png`
renders off screen; `--time`, `--at`, `--yaw`, `--pitch`, `--size`, `--no-fog`,
`--no-grass`, `--no-fx`, `--no-sky` and `--cube-reflection` change what is shown.
`--building-health PCT` moves every building's health to PCT (pieces break off or are
built as in the game) and `--construct PCT` shows every building bought fresh and built
to PCT.

## Unit pose blends

When a unit's clip changes, the drawn pose blends from the last drawn bone locals to
the new clip's over the blend time (simulation.md 5.4 and 5.6: the blend animator's
linear weight over `duration`; for pose states `speed` is that duration): rotations
slerp, positions lerp (`scene::blend_locals`). The time comes from the unit's anim.inc
`{blend "pose_to_x" {pose "x" begin}}` and fsm.inc pose states (`models::blend_times`,
test `install_blend_times`: warrior_student walk 0.25 s), else 0.25 s [I]. The blend is
presentation only; the simulation's clip timing does not change. The capture shortcut
(no blend when already close, 5.4) is not modelled [I].

## Video options

| Option | Port |
|---|---|
| `shadow_quality` | shadow type and map size (render/shadows.md) |
| `grass`, `water/reflection` (real reflection) | read when a mission loads |
| `refraction` | the refraction layer on or off (render.dll's `refraction` cvar DAT_100a6630, registered at 0x1004dc00; 1 in the running game with the high options [R: Frida ev_145af512…]; that the option sets the cvar is [I] from the shared name). See render/effects.md "Refraction layer" |
| `gamma` | the display ramp of render.dll (0x1005b3a0, `m2_render::gamma`): `video/gamma` = 1 + 0.1 × the slider, brightness and contrast 1; applied to the finished window frame (scene and interface) by a copy and a table lookup per channel. `--shot` frames stay without it, like grabs of the real game (GetRenderTargetData does not see a device gamma ramp) |
| `screen/vertical_sync` | full screen only (the options window enables the box only there, exe 0x60f3c0): Fifo when on, else Immediate or Mailbox; a window always presents with Fifo [I] |
| `texture_filtering`, `anisotropy` | xRender::SetFiltering (render.dll 0x10059bd0, values set by 0x1005b170) [O]: magnification linear; minification anisotropic when `anisotropy` is on, else linear; the mip filter linear only for `trilinear` (`none` and `bilinear` both give point mips); max anisotropy max(1, value). wgpu takes anisotropy only with a linear mip filter, so bilinear with anisotropy samples mips linearly [deviation]. Applied when a mission loads and when the options are accepted (`Renderer::set_filtering` remakes every material bind group) |
| `glow` | the glow pass's amount (default 0.5; 0 turns it off) |
| `lights_quality` | off: no local lights, medium: 3, full: all (MostEffective, render.dll 0x10040980) [O] |
| `texture_quality` | the `/texture/quality.set` preset (detail_low / _medium / _high): a `default` count of top mip levels dropped and path prefixes with their own count, first prefix match, case-insensitive (GM_Create 0x1000d220, lookup 0x1000d060); only 2D textures at least 4 << n texels each way, at most levels − 1 (eSurface::ApplyQuality 0x10031850) [O]. The game reloads every bitmap; the port applies it from the next map load. `memory` (the video memory a preset needs) is ignored |
| `model_quality` | nothing to apply: it shifts an entity's LOD class bands (`set/lod_classes.set`: distances from the eye in metres with NoFog / NoGetShadow / NoCastShadow / off) one band nearer for `low` (scene.dll 0x10048730: band index = bands passed + model_quality − 1; the enum at 0x101a7d10 is `high` 0, `low` 1, REA ev_95a4b30d…, ev_7d882666…) [O]. The class comes from a def's `lod_class` property (registered by 0x10110c50; xLod::GetInfo 0x10049710 returns nothing without it) [O], and no shipped def, include or mission sets `lod_class` (a search of all 24141 resources finds only the file list naming lod_classes.set), so the option changes nothing in the game's own data |
| `fx_quality` | nothing to apply yet: only ps.dll reads it (`xDda::Param("fx_quality", eFxQuality)` 0x10001870, registered by 0x100011c0 into DAT_10010178, which also sets DAT_100108e8 = 1 / max(1, fx_quality)) [O]. The one reader is ps.dll's emitter spawn (0x10007c30): each new particle draws a 24-bit random r and gets its "drawn" flag only when r < 1 / fx_quality, fx_quality is 1, or the emitter has spawned fewer than DAT_10010920 particles so far [O] (REA decompile-all of ps.dll, ev_0da5a07a…). So a lower quality thins `particle_system` emitters. pf.dll's particle flows (everything m2-fx runs) do not read it, and only three defs use `particle_system` (unit_water_splash, lich_aoe_control_attack, test_01), which the port does not run (m2-fx `View::Other`). The enum's numbers per name (high / medium / low) were not read |
| `screen/antialiasing/mode` | `none`: one sample; `Nx` (the high preset has `4x`): the main and glow passes draw into N-sample colour and depth targets resolved into the frame (`Renderer::msaa`; the water reflection stays single-sampled). N is brought down to the largest count the device has at or below it (`Renderer::samples`). The device's counts are those of 2, 4, 8 and 16 that the depth format and every frame colour format support with resolve (`gpu::sample_counts`, from the adapter's own format features when it offers them, else the WebGPU minimum, 4). The game checks D3DMULTISAMPLE_TYPE 2 to 16 at start-up (0x660550, `MultiSampleSupported`) [O] and asks D3D for a multisampled back buffer [I: the D3D present parameters were not traced]. `--shot ... --aa 8x` for shots |

## Not done yet

* Done in round 4: fx meshes take the particle's colour (pf 0x1000e1d0
  writes it into the skeleton's +0x98, drawn as TFACTOR [O]) and play their
  `animation` at the particle's frame channel (the clip's frame =
  channel × (frames − 1) [I: pf sets the frame as the animator's length
  times the channel]); 4x antialiasing; the nation colour on simple
  materials too.
* Done in round 3: skeleton-shape particles (fx meshes, drawn at the
  particle matrix with its alpha), the defs' luminosity overrides (glow on fx meshes),
  glow-target sprites (glow pass only [I]), UV animation on units and fx
  meshes, local lights, the ruin fade, falling pieces with dust, damaged map
  buildings losing pieces.
* Done in round 5: the refraction layer (render/effects.md); missiles fly
  the Missile extender's ballistic arc (render/game-fx.md); the buildings'
  VisialStateManager effects (torch fires, lantern and market lights,
  chimney smoke while people are inside). Local-light shadows need nothing:
  the original never shadows local lights [O] (render/materials.md
  "Lighting").
* Broken building pieces as rigid bodies (a scripted fall stands in);
  upgrades in progress.
* Distance culling bands of shadows, grass removal under buildings. Entities fade
  over a second as the fog covers or uncovers them (0x59d000).
* Comparison with the running game: see visual-compare.md (round 3: the
  scene's colours match the real frame to 1 % once the real game's 50 %
  dimming under its message box is taken out).
