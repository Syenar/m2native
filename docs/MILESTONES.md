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

## M4 Simulation (in progress)

* Entity definitions, buildings, heroes, monsters, economy and bounty flags.
* Unit, building and economy logic: native `Game::` code in Majesty2.exe
  (traced with REA; see classes.md for the 2,076 classes). Animation state machines (`fsm.inc`; `.graphml` is its
  editor source) and the small `.es` script interpreter.
* A fixed-step, deterministic tick (needed for multiplayer lockstep).
* Done when a campaign map runs headless and matches the original's
  outcomes on recorded scenarios.

Gameplay rules so far (`crates/m2-game`, documented in gameplay.md): the
console settings with the shipped start-up scripts; the cost of crossing
other entities' areas for the pather; behaviours, motivation and their
cadence; task selection and the tasks; target allure, bounty flags,
purchases, sensors and the safety field; construction, repair, upgrades,
guards, spawning, hiring and research; treasuries, taxes, income, rewards,
shops and prices. Each loads its data from the install and is unit tested
for its formulas and draw order. Still open: the parts each section lists
as not traced, and every check against the running game (gameplay.md
section 8).

* [x] One world tick with an entity model (`crates/m2`, [play.md](play.md)):
  m2-game's behaviours, task state machines, spawners and place finder,
  income and treasuries, behind the engine traits, with m2-sim's clock, path
  network, path queries, curves and avoidance. On `single_01` the castle's
  peasants, guards and taxers go about the town, houses and mills go up,
  rogue hunters roam and fight, ogres and bears leave their lairs, and the
  treasury grows with the days. Deterministic: same seed and inputs, same
  state hash.
* [ ] The rest of the trigger language, quests, spells, levels and
  experience, damage to buildings, construction, the Sensor extender and the
  safety field in place of fixed sight and danger distances.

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
* [x] `m2`: the interface on the GPU (`m2_ui::Painter` over wgpu), the
  main and single-mission menus over the menu movie with their sounds and
  music, the in-game HUD (treasury, day, selection panel, advisor messages,
  a minimap from the map's `minimap.dds` with unit dots).
* [ ] Behaviour of lists, scroll bars, edit boxes, progress bars, the
  minimap's own drawing and 3-D portraits. Effects, hints, dragging,
  keyboard input and tab order. Runtime texts.
* [ ] Miles' mix loop, ramps and resampler are approximated, not traced.
  The per-frame music driver and the campaign movie flow remain.

## M6 Full game

* Campaigns, single maps, the three expansions, save and load.
* [x] `m2` starts a single mission from the menu (or `--map`) and plays it
  in part (see [play.md](play.md)).
* [ ] Mission list, campaign flow, victory and defeat, save and load, fog
  of war that follows exploration, building and hiring panels.

## M7 Multiplayer

* Port m2online's serverless design into the engine: STUN hole punching,
  room signalling over public MQTT brokers, optional UDP relay, and the
  server browser, without the Winsock hook.
* [x] `m2-net` (see [net.md](net.md)): rooms and sealed notes on public MQTT
  brokers, STUN, hole punching, the relay protocol (client, relay, `m2relay`),
  lobby notes and `ServerBrowser`; bit for bit compatible with m2online's
  signalling (checked against its code), in a namespace of its own.
* [x] Reliable ordered links per player over direct or relayed paths.
* [x] Lockstep sessions: lobby admission, per-tick input frames sealed by the
  host, leaves and stalls applied at the same tick everywhere, state hash
  exchange with desync reports; `Simulation` trait and an in-memory network
  for `m2-sim` tests.
* [x] `m2net`: STUN check, server browser, room chat, relay, local broker.
* [x] The world tick implements `Simulation` (`crates/m2`): player
  commands are encoded inputs applied at a tick, with a state hash.
* [ ] Drive the world tick through a session from the game's lobby.
* [ ] Hot-join with a state snapshot, reconnects, host migration.
* [ ] Encrypt link traffic; rate limits.
* [ ] Lobby and browser screens in the game (needs M5).

## M8 Distribution

* Installer that finds Steam/GOG installs, in-app updater from GitHub
  releases, CI builds for Windows, macOS and Linux.
* [x] `m2-launch` / `m2launch` (see [distribution.md](distribution.md)): finds
  Steam (library folders, app manifests), GOG, Heroic and Wine-bottle installs
  on Windows, macOS and Linux; the settings file `m2native.ini`; `m2tool` and
  `m2view` use its discovery.
* [x] Updater from GitHub releases of Syenar/m2native: check, download, verify
  the SHA-256, swap with a journal and roll back, clean up; in the background
  from the launcher, as m2online does.
* [x] `m2native://join/ROOM` links from the server browser.
* [x] GitHub Actions: CI on windows-latest, macos-latest and ubuntu-latest; a
  release workflow that builds and packages every target with checksums and
  uploads them to a draft pre-release for a maintainer to publish (committed,
  not run yet).
* [x] A graphical launcher (`m2launch gui`): game folder, edition, update
  check and install, Play. A macOS `.app` bundle built by the release
  workflow, with Info.plist, icon and ad-hoc signing (distribution.md).
* [ ] First release; signing with a Developer ID and notarization;
  `m2native://` links through the `.app`.
