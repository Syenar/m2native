# Milestones

Each milestone ends with something runnable and a validation pass against a
real install. Every step starts by mapping the original behaviour with REA.

## M1 Data layer (in progress)

* [x] Map the module structure and pak handling with REA.
* [x] `m2-vfs`: plain ZIP paks, `resource.mod` overrides, case-insensitive names.
* [x] `m2-sdl`: parser for all SDL text; 12,075/12,075 base-game files parse.
* [x] `m2tool`: `verify` decrypts and CRC-checks every pak.
* [x] `m2tool`: `info`, `ls`, `cat`, `validate`.

## M1b Encrypted paks and mount table (done)

* [x] Trace the key derivation (`PakSetKeyCrypters`, `PakExeDecryptPassword`)
  and the block cipher with REA.
* [x] Decrypt on the fly, with the table read from the player's own
  `Majesty2.exe`. All 24 game paks verify (about 2 GB); all 18,972 SDL files
  of the full Collection parse.
* [x] Mount points and order traced in `FileSystem::MountDefault` and
  `MountExpansion`; `m2-vfs` follows them (see `docs/formats.md`).
* [x] `m2tool grep` searches text resources.

## M2 Asset formats and a viewer

* [x] `m2-mesh`: `.mesh` (models `PM01` and map geometry `BM01`); all 6,525
  files of the Collection parse with range checks. `m2tool meshes`, `mesh`,
  `obj`.
* [x] `m2-anim`: `.anm` bone animations; all 1,499 files parse.
  `m2tool anims`.
* [x] `m2-terrain`: `.heightmap` and `.grass`; all shipped maps parse.
  `m2tool terrain`.
* [x] Textures are standard DDS (DXT1/3/5 and uncompressed); `m2tool
  textures` tallies them.
* [x] `m2view` (wgpu + winit): textured models and maps from the install,
  orbit camera, `--shot` for off-screen PNGs. Materials read from `.material`
  (diffuse, second `blend` layer, alpha test).
* [x] `m2-world`: map instances (`map`, `.mi`), bone links, building pieces
  and `.mdl` skeletons; `m2view` places every entity on all 58 shipped maps.
* [x] Skinned models and animation playback in `m2view` (`--anim CLIP`).
* [ ] Animation frame rate, blending (`blend`/`pose` in `anim.inc`) and the
  `.anm` key flags 0x04/0x08/0x10.
* [x] Effects (`m2-fx`: particle flows, sprite views, lights; all 584 fx
  defs load) and ground decals (`m2-render`).
* [ ] Building piece and upgrade visibility from the game logic (provisional
  rule in the renderer).
* `.tuv` files are font and GUI atlases: moved to M5.
* `m2view`: a wgpu window that shows any model with its animation, and any
  map's terrain with its objects.

## M3 Renderer

`m2-render` (wgpu), used by `m2view`; see [rendering.md](rendering.md) and the
traced evidence in `docs/render/`.

* [x] Layers in the game's order with their Z modes, depth bias and sorting;
  blend states and alpha test as SetupBlend sets them.
* [x] Materials of every `.material` library (simple, blend, multiply, morph,
  vertex colour, envmap, bump with specular, water); `m2tool materials`.
* [x] Environment presets (sun, ambient, haze with boundary haze, sky, wind);
  `m2tool envs`.
* [x] Terrain: the land mesh with its two-texture blend, lit, boundary haze.
* [x] Water: bump volume, Fresnel, real reflection of the opaque entity layers.
* [x] Sky dome with the preset's cube.
* [x] Grass from `.grass` with wind and the transparent-mip fade.
* [x] Ground decals projected onto the land.
* [x] Particles and sprite effects (`m2-fx`), drawn per frame.
* [x] Fog of war at mission start (visors, render map, entity rules).
* [x] Sun shadow map (depth-map type, high quality).
* [x] Game camera: M2 controller, zoom and pitch limits, projection, z range,
  reflection camera.
* [x] Bloom (0.14 at a quarter of the viewport).
* [ ] Glow post-processing; local lights.
* [ ] Animated UVs (water scroll), skeleton-shape particles, refraction.
* [ ] Fog of war updates and fades while the game runs (needs M4).
* [ ] Frame captures of the original to confirm colours, bias and filtering.

## M4 Simulation

* Entity definitions, buildings, heroes, monsters, economy and bounty flags.
* Unit, building and economy logic: native `Game::` code in Majesty2.exe
  (traced with REA; see classes.md for the 2,076 classes). Animation state machines (`fsm.inc`; `.graphml` is its
  editor source) and the small `.es` script interpreter.
* A fixed-step, deterministic tick (needed for multiplayer lockstep).
* Done when a campaign map runs headless and matches the original's
  outcomes on recorded scenarios.

## M5 Interface, audio, video

* GUI from the XML layouts and textures, fonts, localization.
* Audio with a cross-platform mixer (replacing Miles), Theora movies.

## M6 Full game

* Campaigns, single maps, the three expansions, save and load.

## M7 Multiplayer

* Port m2online's serverless design into the engine: STUN hole punching,
  room signalling over public MQTT brokers, optional UDP relay, and the
  server browser, without the Winsock hook.

## M8 Distribution

* Installer that finds Steam/GOG installs, in-app updater from GitHub
  releases, CI builds for Windows, macOS and Linux.
