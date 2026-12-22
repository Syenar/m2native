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
* [ ] Building piece and upgrade visibility from the game logic (provisional
  rule in the viewer), effects and decals, `.tuv` atlases.
* `m2view`: a wgpu window that shows any model with its animation, and any
  map's terrain with its objects.

## M3 Renderer

* Terrain, water, grass, models, materials, particles (`.fx`), fog of war,
  camera matching the original.

## M4 Simulation

* Entity definitions, buildings, heroes, monsters, economy and bounty flags.
* Unit, building and economy logic: native `Game::` code in Majesty2.exe
  (traced with REA; see classes.md for the 2,076 classes). Animation state machines (`fsm.inc`; `.graphml` is its
  editor source) and the small `.es` script interpreter.
* A fixed-step, deterministic tick (needed for multiplayer lockstep).
* Done when a campaign map runs headless and matches the original's
  outcomes on recorded scenarios.

## M5 Interface, audio, video

* [x] `m2-ui`: window layouts, templates and default properties; merged
  texture registries, texture sets and units; bitmap fonts; the compiled
  string table `locdata.md` and SpreadsheetML tables. Alignment and
  rectangle rules ported from the executable. Mouse routing to layout events
  and GUI sounds. A draw list with a CPU rasterizer for off-screen PNGs
  (`m2tool ui shot`). `m2tool ui check`: all 103 layouts of all four
  editions parse and every defined texture, unit, set and font loads.
  `m2tool ui regions`: 2,122 of 2,147 editor-saved rectangles are reproduced
  exactly, and the other 25 are explained. See [ui.md](ui.md).
* [x] `m2-audio`: sound definitions and categories, Miles-equivalent 3-D
  falloff, a software mixer with cpal output, music channels, playlists and
  ducking. `m2tool sounds`: every referenced sound exists and decodes in all
  four editions (WAV bit-exact against ffmpeg). See [audio.md](audio.md).
* [x] `m2-video`: Theora decoder bit-exact against `rk_theora.dll` on all
  37 shipped movies (27,277 frames), Vorbis through lewton, playlists and
  the player's timing. `m2tool videos`. See [video.md](video.md).
* [ ] Behaviour of lists, scroll bars, edit boxes, progress bars, the
  minimap and 3-D portraits. Effects, hints, dragging, keyboard input and
  tab order. Runtime texts.
* [ ] Miles' mix loop, ramps and resampler are approximated, not traced.
  The per-frame music driver and the campaign movie flow remain.

## M6 Full game

* Campaigns, single maps, the three expansions, save and load.

## M7 Multiplayer

* Port m2online's serverless design into the engine: STUN hole punching,
  room signalling over public MQTT brokers, optional UDP relay, and the
  server browser, without the Winsock hook.

## M8 Distribution

* Installer that finds Steam/GOG installs, in-app updater from GitHub
  releases, CI builds for Windows, macOS and Linux.
