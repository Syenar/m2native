# Reference recorder

These scripts drive the original Majesty 2 from the command line and record
values from it, which the Rust port is tested against (REA's differential
oracle practice). They need no screen control, and the game can stay behind
other windows.

1. `pwsh start.ps1` starts `Majesty2.exe` minimized without activating it
   and prints its pid. The game waits at its launcher.
2. Attach Frida, for example with REA `start_frida_session` (attach, pid),
   and load the scripts with `load_frida_script`:
   * `background.js` (first): answers the launcher with Majesty 2, creates
     the game's windows hidden, off-screen and without a taskbar button,
     never lets them activate, makes the game believe it is still the
     active window so it keeps running, and reports dialogs instead of
     showing them. In a test the game held the foreground for 0 seconds.
     (A separate hidden desktop does not work: Direct3D 9 cannot create a
     device there.)
   * `console.js`: runs a console command on the main thread.
   * `unpause.js`: clears the scene clock's pause set.
   * `record_tick.js`: records the game clock.

Loading a map: `m2LoadLevel "<folder under map/>" "<mission>"` (for example
`"single_missions/single_01" "single_01"`) reaches the game, but at the main
menu its event only updates the mission preview. `loadmap.js` calls the level
loader (`OnConsoleLoadLevel`, 0x452790) directly instead. Status: called from
inside the scene clock step, `eManager::Prepare` throws ("operation was not
completed"); the next try is to call it from the message loop instead.

What is recorded so far:

| File | What it holds | Checked by |
|---|---|---|
| `crates/m2-sim/tests/oracle_tick.json` | 1,000 quants on single_01 | `cargo test -p m2-sim` |
