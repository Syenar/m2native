# Architecture

## The original engine

Majesty 2 (2009) runs on Ino-Co's in-house engine, built with Visual C++ 2005
for 32-bit Windows. The game is split into one executable and a set of DLLs
that export C++ classes (namespaces such as `xIo`, `xCrypt`, `xSdl`). Mapped
with REA from the Steam *Majesty 2 Collection* build:

| Module | Role | m2native crate |
|---|---|---|
| `Majesty2.exe` | Game logic: launcher, entities, heroes, AI, campaign, pak key handling (`FileSystem::Crypt`) | `m2-game` (planned), `m2-vfs` (crypto) |
| `io.dll` | Streams, `xRepository` mount table, ZIP mounting (minizip 1.01 + zlib 1.2.3), SDL reader (`xIo::xSdl`) | `m2-vfs`, `m2-sdl` |
| `base.dll` | Core types, MD5 (`xCrypt::eMD5`), formatting, debug | std + small helpers |
| `scene.dll`, `render.dll`, `geometry.dll` | Scene graph, Direct3D 9 renderer, meshes | `m2-render` (planned, wgpu) |
| `features.dll`, `ps.dll`, `advanced.dll` | Terrain, water, grass, particles, effects | `m2-render` |
| `script.dll` | Interpreter for `.es` scripts (SDL syntax, read by `xScript::eModule::Load`); used for small entity effects | `m2-script` (planned) |
| `Majesty2.exe` (`GUI::`, "enGUIne") | The game's interface: XML layouts, skins, fonts, string table (see [ui.md](ui.md)) | `m2-ui` |
| `ui.dll` | `xUi`, the developer tools' toolkit (editor and console skins); the game's menus do not use it | not needed |
| `dda.dll`, `pf.dll`, `traceable.dll` | Decision/AI helpers, path finding, tracing | `m2-game` |
| `audio.dll` | Sound via Miles (`mss32.dll`); see [audio.md](audio.md) | `m2-audio` |
| `rk_theora.dll` | Theora `.ogg` movies; see [video.md](video.md) | `m2-video` |
| `video.dll` | An AVI/XviD player the game does not use | not needed |
| `net.dll`, `Multiplayer.dll` | LAN/online multiplayer over Winsock | `m2-net` (planned, from m2online) |
| `app.dll`, `gembase.dll` | Application shell, window, main loop | `m2` binary |
| `editor.dll`, `M2Editor.exe` | Map editor | out of scope for now |

## Start-up

1. `Majesty2.exe` shows a launcher (`M2_LauncherWindow`, buttons for the base
   game and the three expansions). Command-line switches seen in the binary:
   `-profile`, `-multi_run`, `-safemode`, `-licenses`, `-windowed`,
   `-fullscreen`.
2. It installs `FileSystem::Crypt::StreamFactory` as io.dll's global stream
   factory, so every file opened through io.dll can be transparently
   decrypted.
3. It checks pak integrity (last four bytes of each pak XOR its size, compared
   against a table in the exe; failure reports "data integrity was damaged").
4. It mounts the paks for the chosen edition into the repository and loads
   `gameData`, the interface and the selected map.

## m2native layout

```
crates/
  m2-vfs   ZIP reader, pak decryption, the game's mount table
  m2-sdl   SDL text parser
  m2-ui    interface: layouts, skin registries, fonts, strings, layout, input, draw list
  m2-audio sound definitions, Miles-equivalent 3-D maths, mixer, music
  m2-video Ogg demuxer, Theora decoder, movie player and playlists
  m2tool   command-line inspector and validator
```

Planned crates are listed in [MILESTONES.md](MILESTONES.md). Rules that hold
for all of them:

* No game data in the repository or releases. Anything derived from the
  game's files, including decryption keys, is computed on the player's
  machine from their own install.
* Each subsystem is validated against every relevant file in a real install
  (`m2tool validate`), not just samples.
* Behaviour that matters for gameplay or multiplayer parity is traced in the
  original binaries with REA before it is reimplemented, and the evidence is
  summarized in `docs/`.
