# Distribution: m2launch, settings, updates

How m2native finds the Majesty 2 data, where its settings live, and how a
release install updates itself. The code is `crates/m2-launch` (library
`m2_launch`, program `m2launch`).

m2native ships no game data. Every program needs a legal Majesty 2 install
(Steam, GOG, retail) to read the paks from, and the pak keys come out of that
install's `Majesty2.exe` (see [formats.md](formats.md)). `Majesty2.exe` is only
ever read, never started.

## What m2launch does

```
m2launch                                 the launcher window when started from
                                         Explorer, Finder or the .app; else the menu
                                         (status when not run in a terminal)
m2launch gui                             the launcher window
m2launch find                            list the Majesty 2 installs found
m2launch setup [--game DIR] [--expansion N]
                                         choose the install (default: the best found)
m2launch status                          settings, install, updates
m2launch config [KEY [VALUE]]            show or change a setting ("" clears it)
m2launch update [--check]                install the newest m2native release
m2launch register-links                  open m2native:// links with this m2launch
m2launch unregister-links
m2launch open-link URL                   join the room of an m2native:// link
m2launch --version
```

* `find` searches the computer (below) and checks each install: `Majesty2.exe`
  present and holding the pak key table, `resource/resource.pak`, and which
  expansions are there.
* `setup` writes `game` (and `expansion`) to the settings. A folder without
  `Majesty2.exe`, or an expansion that isn't installed, is refused and the
  settings are left as they were.
* The menu (`m2launch` in a terminal) starts the background updater, then
  offers: choose the install, update now, quit.
* **The launcher window** (`m2launch gui`). It also opens when `m2launch` is
  double-clicked on Windows (the console Explorer opens is released) or
  started as the `.app` on macOS. It shows the Majesty 2 folder in use, its
  check (as `find`) and any problems. You can choose another folder from the
  installs found, by typing one ("Use"), with the system's folder picker
  ("Browse...": the native dialog on Windows and macOS, zenity or kdialog on
  Linux), or by searching again. The edition can be the base game or an
  installed expansion. Each choice is saved to `m2native.ini` at once, and a
  folder without `Majesty2.exe` is refused, as in `setup`.
  The update check runs when the window opens if `update=1`, and again on
  "Check for updates". A newer release is installed only when you press
  "Install", and only in a release install. Otherwise the window names the
  archive to download. "Play" starts `m2` from beside m2launch and closes the
  window; it waits while an update is being installed. The window is egui in
  a winit window, painted on the CPU (`m2_launch::raster`) into a softbuffer
  surface, so it needs no GPU. Its state and actions are
  `m2_launch::panel::Panel`, tested without a window. Built with the default
  feature `gui`.
* Every start first tidies up after an earlier update (below).

Other crates use the library directly:

* `m2_launch::default_install() -> Option<PathBuf>`: the configured `game`
  folder if it holds `Majesty2.exe`, else the best install found (one whose key
  table reads, then one found through Steam, then the first), else `None`.
* `m2_launch::Config::load_default()` and its getters: `game()`,
  `expansion()`, `room()`, `name()`, `relay()`, `brokers()`, `listed()` /
  `is_listed()`, `update()`, `prerelease()`, `verbose()`.
* `m2_launch::update::start_background(&cfg)` for a program that should update
  itself while it runs.

## Settings: `m2native.ini`

One file for all m2native programs, found in this order (first match wins):

1. the file named by the `M2NATIVE_CONFIG` environment variable;
2. `m2native.ini` next to the running program, if it exists (a portable
   install: create an empty one to make it so);
3. per user:
   * Windows: `%APPDATA%\m2native\m2native.ini`
   * macOS: `~/Library/Application Support/m2native/m2native.ini`
   * Linux: `$XDG_CONFIG_HOME/m2native/m2native.ini`, default
     `~/.config/m2native/m2native.ini`

The format is m2online's: `key=value` lines, `#` and `;` comments, keys
without case, `[sections]` ignored, the last line of a key wins. Saving changes
only the lines of changed keys: comments, unknown keys, order, a BOM and CRLF
line ends survive. Writes go to a temporary file that is then renamed over the
old one (a symlinked settings file is written through, and its permissions are
kept). A settings file that exists but can't be read (a folder, over 1 MiB) is
never overwritten.

| key          | meaning |
|--------------|---------|
| `game`       | folder of the Majesty 2 install (the one with `Majesty2.exe`) |
| `expansion`  | 0 = base game; 1, 2 or 3 = that expansion |
| `room`       | multiplayer room code (A-Z, 0-9, `_` and `-`, up to 16, stored uppercase); default `PUBLIC`, the open lobby |
| `name`       | player name (up to 32 characters) |
| `relay`      | optional relay server, `host:port` |
| `brokers`    | meeting-point MQTT brokers, comma-separated `host[:port]` (empty = built-in list) |
| `listed`     | 1 = show a private room in the server browser (`PUBLIC` always is) |
| `update`     | 0 = don't install new m2native versions automatically (default 1) |
| `prerelease` | 0 = update to full releases only (default 1: pre-releases are how the project ships for now) |
| `verbose`    | 1 = detailed logs |

Booleans accept `1/true/yes/on` and `0/false/no/off`. `m2launch config KEY VALUE`
checks values of known keys (a `game` folder must hold `Majesty2.exe`); other
keys are stored as given, with a note.

## Finding Majesty 2

A folder counts when it holds `Majesty2.exe` in any case. Results are
deduplicated by the folder's identity (device and inode on Unix, the
canonical path ignoring case on Windows) and remember every way they were found.
All reads are bounded (file sizes, list lengths, libraries, prefixes, parent
folders), and Steam files being rewritten while we read them are tolerated.

In order:

1. **The configured folder** (`game`), if it holds `Majesty2.exe`.
2. **Steam**, both editions: Majesty 2 Collection (app 73020) and the
   standalone Majesty 2 (app 25990). Every library in `libraryfolders.vdf`
   (old and new format, `steamapps/` and `config/`) is read; the install folder
   comes from `appmanifest_<app>.acf` (`installdir`, a relative path that must
   stay inside `steamapps/common`), and any `steamapps/common/*majesty*` folder
   counts too.
   Steam roots:
   * Windows: registry `HKCU\Software\Valve\Steam` `SteamPath`, then
     `HKLM\SOFTWARE\WOW6432Node\Valve\Steam` and `HKLM\SOFTWARE\Valve\Steam`
     `InstallPath`.
   * Linux: `~/.steam/steam`, `~/.steam/root`, `~/.steam/debian-installation`,
     `~/.local/share/Steam`, `$XDG_DATA_HOME/Steam`, Flatpak
     (`~/.var/app/com.valvesoftware.Steam/...`) and Snap
     (`~/snap/steam/common/.local/share/Steam`).
   * macOS: `~/Library/Application Support/Steam`.
   * On Linux and macOS, Proton prefixes in every library's
     `steamapps/compatdata/*/pfx` are searched like wine prefixes (a GOG or
     retail copy added to Steam as a non-Steam game).
3. **GOG** (Windows): `HKLM\SOFTWARE\WOW6432Node\GOG.com\Games\*` and
   `HKLM\SOFTWARE\GOG.com\Games\*` entries whose `gameName` is Majesty 2
   (`path`, `workingDir` or `exe`).
4. **Heroic** (its GOG library): `gog_store/installed.json` in
   `~/.config/heroic`, `$XDG_CONFIG_HOME/heroic`,
   `~/Library/Application Support/heroic`, the Flatpak config and
   `%APPDATA%\heroic`.
5. **Uninstall entries** (Windows, retail discs and other stores):
   `...\Microsoft\Windows\CurrentVersion\Uninstall\*` under HKLM (both views)
   and HKCU, by `DisplayName`, using `InstallLocation` or the folder of
   `DisplayIcon`.
6. **Wine-style prefixes** (Linux and macOS): `$WINEPREFIX`, `~/.wine`,
   CrossOver (`~/Library/Application Support/CrossOver/Bottles/*`,
   `~/.cxoffice/*`), Whisky, Bottles (native and Flatpak), Lutris (`~/Games/*`)
   and Heroic prefixes. In each prefix (anything with a `drive_c`), the Steam
   in `Program Files (x86)/Steam` with its libraries (Windows paths in the
   prefix's `libraryfolders.vdf` are mapped: `C:` to `drive_c`, `Z:` to `/`,
   other letters through `dosdevices`), `GOG Games/*`, GOG Galaxy's games and
   the usual folders.
7. **Usual folders**: `Majesty 2`, `Majesty 2 Collection`,
   `Paradox Interactive/Majesty 2`, `1C Company/Majesty 2` and GOG Galaxy's
   `Games/Majesty 2 [Collection]` under the Program Files folders, `C:\Games`,
   `D:\Games`, `C:\GOG Games`, `D:\GOG Games` (Windows), or `~/Games` and
   `~/GOG Games` (Linux, macOS).
8. **The current folder and the launcher's folder**, and their parents (so
   m2native unpacked inside the game folder finds it).

`validate` (shown by `find` and `status`) reports the `Majesty2.exe` file name
as found (case), whether its pak key table reads, `resource/resource.pak`, and
the expansions: `resource.expansion_N/resource.expansion_N.pak` for N = 1 to 3.

## Updates

### Release conventions

A release is a GitHub release of `Syenar/m2native` whose tag is a semantic
version, `vMAJOR.MINOR.PATCH[-PRE]` (the `v` is optional). Drafts are ignored;
pre-releases count unless `prerelease=0`. A release is a pre-release if GitHub
marks it as one or its tag has a `-PRE` part (so `v1.0.0-rc.1` is skipped with
`prerelease=0` even when it isn't marked). For each target it carries one
archive:

* Windows: `m2native-<target>.zip`, for example
  `m2native-x86_64-pc-windows-msvc.zip`
* Linux and macOS: `m2native-<target>.tar.gz`, for example
  `m2native-x86_64-unknown-linux-gnu.tar.gz`, `m2native-aarch64-apple-darwin.tar.gz`

`<target>` is the Rust target triple the programs were built for (`m2launch
--version` prints it). Files sit at the archive's top level or in one top
folder (which is then dropped). Every archive contains the **release manifest**
`m2native-release.txt`:

```
m2native 0.2.0 x86_64-unknown-linux-gnu
m2launch
m2
m2tool
m2view
README.md
LICENSE
```

The first line is `m2native <version> <target>`; every further line is a file of
the release, a relative path with `/` (blank lines and `#` comments are
ignored). The version must equal the release tag's, the target the archive's,
the list must name `m2launch` (`m2launch.exe` on Windows) and every listed file
must be in the archive. Files in the archive but not listed (such as macOS
`__MACOSX/` or `._*` entries) are not installed. A manifest may not list
`m2native.ini`, the updater's own files or `*.old` names. Releases ship the
programs `m2launch`, `m2` (the game), `m2tool`, `m2view`, `m2net` and `m2relay` (`.exe` on
Windows); on Unix those, anything the archive marks executable, and anything
starting with an ELF, Mach-O or `#!` header are installed with mode 755, the
rest 644.

**Checksums.** The archive's SHA-256 comes from GitHub's asset `digest`
(`sha256:<hex>`, which GitHub fills in for uploaded assets). Without one, the
release must carry a `SHA256SUMS` asset in `sha256sum` format
(`<hex>  <name>`, `<hex> *<name>`, `./<name>`, or BSD `SHA256 (<name>) = <hex>`).
With neither, the update is refused.

**The new m2launch is checked** before anything is installed: a Windows PE,
Linux ELF or macOS Mach-O (thin or fat) for the target's CPU, containing the
version marker `m2native/<version>` exactly (`m2native/0.1.1` does not match
`0.1.10` or `0.1.1-rc.1`; `+build` metadata after it is ignored, as in version
comparisons). m2launch embeds its marker (`m2_launch::VERSION_MARK`, from the
crate version), so the workspace version must be bumped to the tag's version
before a release is built.

The release build has to produce exactly this: per target, the archive with
the programs and the manifest, uploaded to a release whose tag matches the
version in the manifests. Until every target's archive is uploaded, updaters on
the missing targets simply see no update.

**The workflows** (`.github/workflows`). `ci.yml` builds the workspace and
runs the in-process tests on Windows, Linux and macOS for every push to main
and every pull request (the four `mp_local` tests that start several `m2`
games are skipped; tests that need the install skip on their own).
`release.yml` builds and smoke-tests the archives above for
x86_64-pc-windows-msvc, x86_64-unknown-linux-gnu (on Ubuntu 22.04, for its
glibc), aarch64-apple-darwin and x86_64-apple-darwin (cross-built), checks
that the workspace version matches a pushed tag, and adds `SHA256SUMS`. Run by
hand it keeps them as workflow artifacts; with the `draft` input, or on a
pushed `v*` tag, it also uploads them to a **draft** pre-release `v<version>`.
It never publishes: m2launch ignores drafts, and a maintainer publishes the
draft (which creates the tag when there was none).

**The macOS app** (`packaging/macos/bundle.sh`, run by `release.yml` on both
macOS targets). Each macOS target also gets `m2native-<target>-app.zip`
holding `m2native.app`:

* `Contents/Info.plist`: from `packaging/macos/Info.plist`, with the version
  filled in. The executable is `m2launch` and the identifier
  `io.github.syenar.m2native`.
* `Contents/MacOS`: the six programs.
* `Contents/Resources`: `README.md`, `LICENSE`, and `m2native.icns`. The icon
  is a crown drawn by `packaging/macos/make_icon.py` (no game art), scaled
  with `sips` and packed with `iconutil`.

Opening the app opens the launcher window. The app is signed ad hoc only
(`codesign --sign -`, helpers first, then the bundle, then
`codesign --verify --deep --strict`). It uses no certificate and is not
notarized, so Gatekeeper asks on the first open (right-click, Open). The
smoke test unpacks the zip, verifies the signature and runs the bundled
`m2launch --version`.

The tar.gz stays the archive release installs update from. The updater
matches `m2native-<target>.tar.gz` exactly, and the bundle has no manifest,
so the updater never touches the `.app`; a newer one is downloaded instead.
The Info.plist claims the `m2native` URL scheme (`CFBundleURLTypes`).
macOS hands a link to the app as a Get URL Apple Event, not on the command
line, so the launcher window installs a handler for it (`src/macurl.rs`,
NSAppleEventManager through objc2). The handler goes in after winit creates
the NSApplication and before it finishes launching, so the link that
started the app arrives too. The link then goes through `open-link`'s code
(sets the room, starts the game if it is beside m2launch) and the window
shows what happened. This has not run on a Mac yet; it is type-checked for
both macOS targets. Not done: signing with a Developer ID.

### What an install does

The updater only touches a **release install**: a folder holding
`m2native-release.txt` for the running program's target. A development build
(`cargo run`, `target/release`) has none and is left alone ("not a release
install"); so is an install for another target.

1. `GET https://api.github.com/repos/Syenar/m2native/releases?per_page=10`
   (anonymous; GitHub allows 60 such checks an hour per address, HTTP 403/429
   is reported as that). The highest version newer than both the installed
   manifest's and the running program's is picked, if it has an uploaded
   archive for this target.
2. Take the lock: an OS file lock on `.m2native-update.lock` in the install
   folder (released by the OS if the process dies). A second updater gives up.
   A swap left half done by a crash (below) is rolled back first.
3. Download the archive (at most 256 MiB; the size must match the release's),
   verify the SHA-256, unpack it in memory (ZIP: stored and deflate; tar.gz:
   ustar, GNU and pax long names; entries that are absolute, contain `..`,
   drive letters, links or devices, or repeat a name in another case are
   refused; at most 10,000 files and 1 GiB unpacked), and check the manifest
   and the new m2launch.
4. Stage the files in `.m2native-update/`.
5. Swap: for each file, record the step in `.m2native-update.journal` (synced),
   rename the current file to `<name>.old` (or `<name>.N.old` if an older
   `.old` is still in use), then move the new file in. Renaming works for a
   running program on Windows too, so m2launch updates itself and the other
   programs while they run; the new version is used from the next start. The
   manifest goes last. Any failure rolls back every step done, and the install
   is exactly as before.
6. Remove the staging folder, the journal and, best effort, the `.old` copies
   (a running program's copy can't be removed on Windows until it exits).
7. Write the outcome to `m2native-update.txt` in the install folder (UTC time
   and a sentence: updated, up to date, or why it failed).

The background updater (`update::start_background`, used by the m2launch menu)
does all of this on a thread 3 seconds after start unless `update=0`, logging
`[update] ...` lines to stderr.

**Cleanup on start.** Every m2launch start (and `update::cleanup()`) looks at
its own release install: if the journal is there without a final `done` line,
the swap was cut off by a crash or power loss, and it is rolled back from what
is on disk (moved-aside files are moved back, new files removed); then the
staging folder and the `.old` copies of release files are removed. Nothing is
done while another update holds the lock.

Files an update never writes or removes: `m2native.ini`, `m2native-update.txt`,
and anything not listed in the new manifest (saves, logs, notes the player keeps
there). Files of the old release that the new one no longer lists stay.

### HTTP

No TLS or HTTP crate is used. On Windows requests go through WinHTTP (system
proxy and certificate store, redirects followed, never from https to http);
elsewhere through the system `curl` (`--proto =https`, at most 10 redirects).
Only `https://` URLs are fetched, except plain http to `127.0.0.1`, `[::1]` and
`localhost` (for tests, without a proxy). Bodies are capped per request, a
request gives up after 10 s without a connection or 30 s without data, and
every request sends `User-Agent: m2native/<version>`.

## `m2native://` links

The server browser's Join buttons are links of the form

```
m2native://join/<ROOM>[/][?listed=1]
```

ROOM is 1 to 16 of `A-Z a-z 0-9 _ -` and is uppercased; the scheme, `join` and
the query don't depend on case. `m2launch open-link URL` sets `room` (and
`listed=1` when the link says so or the room is `PUBLIC`, else clears
`listed`) in the settings, then starts the native game program `m2` (`m2.exe`)
from m2launch's folder if it is there, or says that the room is set. A link that
doesn't parse changes nothing.

`m2launch register-links` makes the system send these links to `m2launch
open-link`:

* Windows: a per-user URL protocol, `HKCU\Software\Classes\m2native`
  (`URL:m2native`, `URL Protocol`, `shell\open\command` =
  `"<path>\m2launch.exe" open-link "%1"`). No administrator rights needed.
* Linux: `~/.local/share/applications/m2native-join.desktop`
  (`$XDG_DATA_HOME` if set) with `MimeType=x-scheme-handler/m2native;`, made
  the default with `xdg-mime` and announced with `update-desktop-database`
  when they are installed.
* macOS: the scheme is declared by `m2native.app`'s `Info.plist`, which
  Launch Services reads when it first sees the app. `register-links` run from
  inside the bundle asks `lsregister -f` to read it now; run from anywhere
  else it says to use the app. The link arrives as an Apple Event to the
  launcher window (see "The macOS app"). Nothing to unregister: deleting the
  app removes the claim.

`unregister-links` removes only what register-links wrote (it checks the
registry command and the desktop file are m2launch's).

## Carried over from m2online, and what changed

m2online (the earlier Winsock-hook mod) had the same jobs spread over its
installer and its DLL. The relevant files there are `hook/src/update.rs` (the
in-game updater) and `installer/installer.ts` (install discovery, the ini file,
the join-link script and its registry protocol).

Carried over:

* **Discovery sources** (`findGameDirs`, `steamRoots` in `installer.ts`): Steam
  registry roots and every `libraryfolders.vdf` library, both Steam app ids,
  GOG's registry keys, uninstall entries, and the same usual folders
  (Program Files, `C:\Games`, `D:\Games`, `C:\GOG Games`, `D:\GOG Games`).
* **The ini format and key names** (`readIni`, `writeIni`): `room`, `name`,
  `relay`, `listed`, `update`, `verbose`; `PUBLIC` as the open lobby, always
  listed.
* **The join-link rules** (`joinScript`): the same pattern (`[A-Za-z0-9_-]{1,16}`,
  optional `/` and `?listed=1`), uppercasing, and the `listed` rule; the same
  per-user URL protocol layout under `HKCU\Software\Classes`.
* **The updater's shape** (`update.rs`): the GitHub release list with
  pre-releases included, SHA-256 from the asset `digest`, a version marker
  checked in the downloaded binary, the rename-aside swap that works on a
  running module, removing the `.old` copy at the next start, the delayed
  background thread, the `update=0` switch and the status file
  (`m2online-update.txt` there, `m2native-update.txt` here). The WinHTTP calls
  follow its `https_get`.

Changed:

* **A folder of programs instead of one DLL.** m2online replaced
  `dinput8.dll` in the game folder; m2native lives in its own folder and
  updates every file a release lists, from an archive with a manifest. A swap
  journal and rollback make the multi-file swap all-or-nothing, also across a
  crash, and a file lock keeps two updaters apart.
* **Checksums are required.** m2online installed a download without a digest;
  here a release without a digest or `SHA256SUMS` is refused.
* **The release is picked by version**, not by being first in the list: the
  highest version newer than the install that has this target's archive, with
  proper semantic-version ordering (pre-releases below their release).
  Archive sizes and contents are bounded and checked.
* **The game folder is never written.** m2online put its files, ini and join
  script into the game folder; m2native only reads the install, and keeps its
  settings in the per-user location (or next to its own programs).
* **Settings rewrite in place.** m2online's installer regenerated the whole ini;
  here comments and unknown keys survive, and an unreadable file is never
  overwritten.
* **Links open the native game.** m2online's PowerShell script started
  `Majesty2.exe` (after refusing while it ran); `m2launch open-link` starts `m2`
  and needs no script file. It doesn't check whether a game is already
  running.
* **Linux and macOS.** Discovery of wine, Proton, CrossOver, Whisky, Bottles,
  Lutris and Heroic installs, curl instead of WinHTTP, per-OS settings
  locations, and a desktop entry for links are new.
* **No uninstaller.** m2native changes nothing outside its own folder, its
  settings file and the link registration; deleting the folder,
  `m2launch unregister-links` first, is the whole uninstall.
