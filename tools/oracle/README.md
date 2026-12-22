# Reference recorder

These scripts drive the original Majesty 2 from the command line and record
values from it, which the Rust port is tested against (REA's differential
oracle practice). They need no screen control, and the game can stay behind
other windows.

1. `pwsh start.ps1` starts `Majesty2.exe` minimized without activating it
   and prints its pid. The game waits at its launcher. `start.ps1 -Multi`
   adds the game's `-multi_run` switch so several copies can run at once.
   Every script writes to `<tmp>/m2oracle-<pid>-<name>`, so the copies'
   logs and recordings stay apart.
2. Attach Frida, for example with REA `start_frida_session` (attach, pid),
   and load the scripts with `load_frida_script`:
   * `background.js` (first): answers the launcher with Majesty 2, creates
     the game's windows hidden, off-screen and without a taskbar button,
     never lets them activate, makes the game believe it is still the
     active window so it keeps running, and reports dialogs instead of
     showing them. In a test the game held the foreground for 0 seconds.
     (A separate hidden desktop does not work: Direct3D 9 cannot create a
     device there.)
     It also silences OutputDebugString: that call raises exception
     0x40010006 and catches it itself, and Frida's native-call wrapper takes
     the exception for a crash, so any game function called from a script
     would be abandoned halfway.
   * `statewatch.js`: logs the menu/game state machine's active state.
   * `startmission.js`: starts a single mission the way the menus do
     (evSingleGame, then the mission list's 0x6ddd18 with an eLocation
     "map:mission", then the start button's 0x6ddd14).
   * `statewatch.js` + `startmission.js` reach `GameStateLevel` and the
     mission runs normally. Then load `unpause.js` (the level starts with two
     pauses set) and `record_movement.js`.
   * `loadmap.js`: calls the level loader (`OnConsoleLoadLevel`, 0x452790)
     directly from the main menu. The map loads, but the level state's own
     start-up (game mode, starting units, mission script) does not run.
   * `events.js`, `exec.js`: send game events / run console commands on the
     main thread.
   * `unpause.js`: clears the scene clock's pause set (and refuses new
     pauses while recording).
   * `record_tick.js`: records the game clock.
   * `record_movement.js`: records every FootMover tick and combat hits.
  * `record_avoid.js`: records avoidance calls (offset before/after, the
    neighbours seen, pushes); spawn a crowd with `exec.js` first.
  * `record_curve.js`: records path curves (waypoints, rotors after each
    stage, and the final lines and arcs).
  * `record_follow.js`: records path-following steps (controller before and
    after, step distance, path point, turn, new position and facing).
  * `record_pnet.js`: records each path network build at map load (input
    obstacles, block edges and randomizer state; output trees, nodes and
    portals). Load it together with `background.js`, before the map loads.
  * `record_behaviour.js`, `record_targets.js`: drafts that have **not been
    run yet**. They read memory only and record the AI behaviour cadence,
    draws and motive counts, and target scores, bounty payouts, purchase
    needs, safety-field emissions and sensor lists (docs/gameplay.md
    sections 8.1 and 8.3 give the hooks and the predicted values).

Scripts log to files in the temp folder (`m2oracle-*.log`, `*.jsonl`).
Calls into the game run from the main thread's message loop (`GetMessageA`
is pumped once per frame), never from inside the scene clock step.

What is recorded so far:

| File | What it holds | Checked by |
|---|---|---|
| `crates/m2-sim/tests/oracle_tick.json` | 1,000 quants on single_01 | `cargo test -p m2-sim` |
| `crates/m2-sim/tests/oracle_movement.json` | FootMover definitions and 2,000 moving ticks on single_01 | `cargo test -p m2-sim` |
| `crates/m2-sim/tests/oracle_combat.json` | Recorded rat hits | `cargo test -p m2-sim` |
| `crates/m2-sim/tests/oracle_avoid.json` | 1,565 avoidance calls | `cargo test -p m2-sim` |
| `crates/m2-sim/tests/oracle_curve.json` | 283 path curves | `cargo test -p m2-sim` |
| `crates/m2-sim/tests/oracle_follow.json` | 2,234 path-following steps (sample of 30,000, all of which match) | `cargo test -p m2-sim` |
| `crates/m2-sim/tests/oracle_pnet.json.gz` | One path network build on single_01 (all 7 match; set `M2_PNET_RECORDING` to a full recording to check them all) | `cargo test -p m2-sim` |
