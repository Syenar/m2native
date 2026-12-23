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

## Frame

`Renderer::render` (gpu.rs) draws one frame:

1. Frame constants: the sun from the mission's environment preset
   (`set/environment/*.set`), haze range shifted by the camera distance, boundary
   haze rect from the map's clippers, fog of war transform, wind phase.
2. Shadow pass: casters into a 2048² depth map fitted to the view (`shadow::fit`).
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
Lighting is the sun pass only; local lights are not drawn yet.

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

## Not done yet

* Glow post-processing (luminosity_glow materials, glow-target sprites).
* Local lights (fx lights, building lights) and their additive passes.
* Animated UVs (`{animation {uv "run" ...}}`, the water scroll), skeleton-shape
  particles, particle lights and the refraction target.
* Transient building piece looks: broken pieces falling and fading, built and
  appearing pieces fading in, scaffolds fading out; upgrades in progress.
* Fades of the fog of war, its updates while units move, distance culling bands of
  shadows, grass removal under buildings.
* Comparison with the running game: everything here is read statically from the
  binaries and data; frame captures of the original are needed to confirm colours,
  bias and filtering.
