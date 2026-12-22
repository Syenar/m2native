# m2native

A native, open-source reimplementation of the **Majesty 2** engine in Rust,
for Windows, macOS and Linux.

m2native contains **no game data**. It runs on the files of your own, legally
owned copy of *Majesty 2* (for example the *Majesty 2 Collection* on Steam or
GOG), read from your install folder at run time. Nothing from the game is
copied into this repository or its releases.

Status: early. The data layer works on the whole Collection, and `m2` plays
the first single mission in part; see [docs/MILESTONES.md](docs/MILESTONES.md)
for the plan.

## Play

```
cargo build --release
target/release/m2                      # the main menu; Single Mission, Quick Mission
target/release/m2 --map single_01      # straight into a mission
target/release/m2 --game "D:/Games/Majesty 2 Collection" --windowed
```

`m2` finds your install like the launcher does (or takes `--game DIR`) and
opens borderless fullscreen; Alt+Enter switches to a window. In a mission:
WASD or the arrow keys scroll, the wheel zooms, the middle or right button
rotates, left click selects, R recruits at a selected guild of yours, Space
pauses, + and - set the speed, Home goes to your castle, Escape returns to the
menu. What runs and what does not yet is in [docs/play.md](docs/play.md):
the menu over its movie with music and sounds, the map with the HUD, treasury
and minimap, and a deterministic world tick in which peasants and taxers walk
the town, the castle raises houses, heroes look for adventure and fight, and
monsters come out of their lairs. `m2 --map single_01 --ticks 2400 --shot
out.png` saves a picture instead of opening a window.

## What works today

```
cargo build --release
target/release/m2tool --game "C:/Program Files (x86)/Steam/steamapps/common/Majesty 2 Collection" info
target/release/m2tool ls entity/buildings/castle
target/release/m2tool cat entity/buildings/castle/castle.def
target/release/m2tool validate
target/release/m2tool --expansion 3 verify
```

* `m2-vfs` mounts the game's `.pak` archives and the `resource.mod` folder
  into one case-insensitive file system, including the encrypted paks of the
  expansions, DLC packs and localized text. Keys are derived from your own
  `Majesty2.exe`; none are in this repository.
* `m2-sdl` parses the brace-structured text the game uses for nearly all of
  its definitions (`.def`, `.inc`, `.mi`, `.set`, `.material`, `.fx`, ...).
  With all three expansions, all 18,972 such files parse (2.25 million nodes).
* `m2-mesh` reads `.mesh` models and map geometry, with skinning data.
  All 6,525 mesh files of the Collection parse.
* `tools/rtti.ts` (Bun) lists the classes and vtables of the game executable from its RTTI.
* `m2-anim` reads `.anm` bone animations (all 1,499 parse).
* `m2-terrain` reads map heightmaps and grass maps (all shipped maps parse).
* `m2-world, m2-txml (binary game data tables), m2-def (typed entity definitions)` reads map instances and model skeletons.
* `m2view` shows a model (animated with `--anim CLIP`) or a whole map with its scenery and buildings:
  `m2view --expansion 3 map/multiplayer_missions/mp_01` (add `--shot out.png`
  to save a picture instead of opening a window). `--fullscreen` starts it
  fullscreen; fullscreen is always borderless windowed, and Alt+Enter switches
  between fullscreen and a window.
* `m2-ui` builds the game's interface from its own layouts, skins, fonts and
  string table, lays it out with the rules traced from the executable,
  routes mouse input and draws it. `m2tool ui shot MENU_MAIN menu.png`
  renders the main menu over its background movie; `m2tool ui check`
  validates every layout of every edition.
* `m2-audio` replaces Miles: sound definitions, 3-D falloff, mixing and music
  playlists. `m2tool sounds` decodes every referenced sound.
* `m2-video` decodes the Theora movies (bit-exact against the game's own
  decoder). `m2tool videos` checks every movie and playlist.
* `m2tool` lists, extracts and validates resources, and exports a mesh as OBJ.

## How it is built

The engine is mapped from the shipped binaries with
[REA](https://github.com/morluto/rea) (static analysis and Frida runtime
observation). Findings are written up in [docs/](docs/):

* [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md): the original engine's modules
  and how m2native maps onto them.
* [docs/formats.md](docs/formats.md): data formats, as far as they are known.

## Multiplayer, launcher, updater

The serverless multiplayer of [m2online](https://github.com/Syenar/m2online)
is now part of the engine (`m2-net`, see [docs/net.md](docs/net.md)): players
meet in a room through encrypted notes on public MQTT brokers, punch through
their routers with STUN, or fall back to a small relay (`m2relay`), and play in
lockstep. The game itself does not use it yet; try it from a terminal:

```
target/release/m2net stun             # public address, and whether direct play can work
target/release/m2net browse           # who is online, and in which rooms
target/release/m2net room MYROOM      # join a room and chat with the others in it
```

`m2launch` finds your Majesty 2 install (Steam or GOG, on Windows, macOS and
Linux), keeps the settings in `m2native.ini`, updates m2native from its GitHub
releases and opens `m2native://join/ROOM` links; see
[docs/distribution.md](docs/distribution.md).

```
target/release/m2launch find          # the installs found on this machine
target/release/m2launch status
```

## Legal

Majesty 2 is a trademark of its owners. This project is not affiliated with
or endorsed by them. You need your own copy of the game to use it.
