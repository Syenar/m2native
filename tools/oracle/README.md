# Reference recorder

These scripts drive the original Majesty 2 from the command line and record
values from it, which the Rust port is tested against (REA's differential
oracle practice). They need no screen control, and the game can stay behind
other windows.

1. Start `Majesty2.exe` from its folder. Pass the launcher's first button
   (Majesty 2) with a posted click:
   `pwsh launcher.ps1 click <pid> M2_LauncherWindow 110 62`
   (the coordinates are in the launcher's 227×227 client area).
2. Attach Frida, for example with REA `start_frida_session` (attach, pid),
   and load the scripts with `load_frida_script`:
   * `background.js`: keeps the game running and playing videos while it is
     not the active window. Set `M2_HWND` to the `GEM_MainWindow` handle from
     `launcher.ps1 list <pid>`.
   * `console.js`: runs a console command on the main thread, such as
     `m2LoadLevel "single_missions/single_01"`.
   * `unpause.js`: clears the scene clock's pause set.
   * `record_tick.js`: records the game clock.

What is recorded so far:

| File | What it holds | Checked by |
|---|---|---|
| `crates/m2-sim/tests/oracle_tick.json` | 1,000 quants on single_01 | `cargo test -p m2-sim` |
