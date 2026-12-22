# m2native

A native, open-source reimplementation of the **Majesty 2** engine in Rust,
for Windows, macOS and Linux.

m2native contains **no game data**. It runs on the files of your own, legally
owned copy of *Majesty 2* (for example the *Majesty 2 Collection* on Steam or
GOG), read from your install folder at run time. Nothing from the game is
copied into this repository or its releases.

Status: early. The data layer works on the whole Collection; see
[docs/MILESTONES.md](docs/MILESTONES.md) for the plan.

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

## Multiplayer, installer, updater

Serverless peer-to-peer multiplayer, the server browser, the installer and the
updater from [m2online](https://github.com/Syenar/m2online) will be carried
over as native parts of the engine (milestone M7/M8).

## Legal

Majesty 2 is a trademark of its owners. This project is not affiliated with
or endorsed by them. You need your own copy of the game to use it.
