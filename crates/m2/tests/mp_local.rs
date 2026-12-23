//! Multiplayer games between `m2 --headless --mp` processes on this machine:
//! a local MQTT broker and STUN server (no public servers), every player
//! through the lobby, the lockstep game, the state hashes compared.
//! Skipped without the install.

use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use m2_net::mqtt::Broker;
use m2_net::stun::StunServer;

fn install() -> Option<String> {
    let path = std::env::var("M2_GAME").unwrap_or_else(|_| r"D:\SteamLibrary\steamapps\common\Majesty 2 Collection".into());
    if !Path::new(&path).join("Majesty2.exe").exists() {
        eprintln!("install not found at {path}: skipping");
        return None;
    }
    Some(path)
}

struct Net {
    broker: Broker,
    stun: StunServer,
    room: String,
}

impl Net {
    fn start(room: &str) -> Net {
        Net { broker: Broker::start("127.0.0.1:0").unwrap(), stun: StunServer::start("127.0.0.1:0").unwrap(), room: room.into() }
    }

    fn player(&self, game: &str, name: &str, args: &[&str]) -> Child {
        let mut c = Command::new(env!("CARGO_BIN_EXE_m2"));
        c.args(["--game", game, "--expansion", "3", "--headless", "--name", name, "--room", &self.room, "--net-fast", "--bind", "127.0.0.1:0", "--tick-ms", "10", "--stall-secs", "5"])
            .args(["--brokers", &self.broker.addr().to_string(), "--stun", &self.stun.addr().to_string()])
            .args(args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        c.spawn().unwrap()
    }
}

/// Wait for a player; its `mp:` lines.
fn finish(name: &str, c: Child, limit: Duration) -> Vec<String> {
    let t = Instant::now();
    let mut c = c;
    loop {
        if c.try_wait().unwrap().is_some() {
            break;
        }
        if t.elapsed() > limit {
            let _ = c.kill();
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let out = c.wait_with_output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    let err = String::from_utf8_lossy(&out.stderr).into_owned();
    let lines: Vec<String> = text.lines().filter(|l| l.starts_with("mp: ")).map(str::to_owned).collect();
    eprintln!("--- {name} ({:?})\n{}\n{}", out.status, lines.join("\n"), err.lines().filter(|l| l.contains("rror")).collect::<Vec<_>>().join("\n"));
    assert!(out.status.success(), "{name} failed: {err}");
    lines
}

/// `tick N hash H` lines.
fn hashes(lines: &[String]) -> Vec<(u32, String)> {
    lines
        .iter()
        .filter_map(|l| {
            let w: Vec<&str> = l.split_whitespace().collect();
            let i = w.iter().position(|x| *x == "tick")?;
            (w.get(i + 2) == Some(&"hash")).then(|| (w[i + 1].parse().ok(), w[i + 3].to_owned())).and_then(|(t, h)| Some((t?, h)))
        })
        .collect()
}

/// Three players on "Darkness Comes to the Jungle" (mp_02) for three game
/// minutes; one drops out at 60 s without a word, the others go on with
/// the same state; one of them saves and loads the game on the way.
#[test]
fn three_players_three_minutes() {
    let Some(game) = install() else { return };
    let net = Net::start("TESTMP3");
    let host = net.player(&game, "Host", &["--mp", "host", "--map", "mp_02", "--players", "3", "--seconds", "180", "--seed", "7"]);
    std::thread::sleep(Duration::from_millis(500));
    let bob = net.player(&game, "Bob", &["--mp", "join", "--save-at", "1600", "--seconds", "180"]);
    std::thread::sleep(Duration::from_millis(300));
    let cee = net.player(&game, "Cee", &["--mp", "join", "--crash-at", "1200"]);
    let limit = Duration::from_secs(600);
    let cee = finish("Cee", cee, limit);
    let bob = finish("Bob", bob, limit);
    let host = finish("Host", host, limit);
    let (h, b, c) = (hashes(&host), hashes(&bob), hashes(&cee));
    assert!(h.iter().any(|(t, _)| *t == 3600), "the host played to the end: {h:?}");
    assert_eq!(h, b, "host and Bob hashes");
    // Until it left, Cee had the same state as well.
    assert!(!c.is_empty() && c.iter().all(|x| h.contains(x)), "Cee {c:?}");
    for l in [&host, &bob] {
        assert!(l.iter().any(|x| x.contains("desyncs 0")), "{l:?}");
        assert!(l.iter().any(|x| x.starts_with("mp: gone [")) && l.iter().any(|x| x.contains("left") || x.contains("gone [2]") || x.contains("gone [1]")), "{l:?}");
    }
    assert!(bob.iter().any(|x| x.contains("saved and loaded at tick 1600")), "{bob:?}");
    assert!(bob.iter().any(|x| x.contains("loaded copy at tick 3600") && x.contains("(same)")), "{bob:?}");
    // The players' own commands went through.
    assert!(host.iter().any(|x| x.contains("final tick 3600") && !x.contains("commands-sent 0")), "{host:?}");
}

/// A machine whose state goes its own way is found by the state hashes.
#[test]
fn desync_is_found() {
    let Some(game) = install() else { return };
    let net = Net::start("TESTMPD");
    let host = net.player(&game, "Host", &["--mp", "host", "--map", "mp_01", "--players", "2", "--seconds", "20"]);
    std::thread::sleep(Duration::from_millis(500));
    let bob = net.player(&game, "Bob", &["--mp", "join", "--desync-at", "100", "--seconds", "20"]);
    let limit = Duration::from_secs(300);
    let bob = finish("Bob", bob, limit);
    let host = finish("Host", host, limit);
    for l in [&host, &bob] {
        assert!(l.iter().any(|x| x.contains("DESYNC at tick 100") || x.contains("DESYNC at tick 120")), "{l:?}");
    }
}

/// The `final tick T hash H` line's (T, H).
fn final_hash(lines: &[String]) -> Option<(u32, String)> {
    let l = lines.iter().find(|l| l.contains("final tick"))?;
    let w: Vec<&str> = l.split_whitespace().collect();
    let i = w.iter().position(|x| *x == "tick")?;
    Some((w[i + 1].parse().ok()?, w[i + 3].to_owned()))
}

/// The sync restore (GameStateConfirmSyncRestore): a machine out of step is
/// found, the host holds the game and sends its state, both reload it and play
/// on in step to the end.
#[test]
fn a_desync_is_mended_by_a_sync_restore() {
    let Some(game) = install() else { return };
    let net = Net::start("TESTMPR");
    let host = net.player(&game, "Host", &["--mp", "host", "--map", "mp_01", "--players", "2", "--seconds", "40", "--sync-restore", "yes"]);
    std::thread::sleep(Duration::from_millis(500));
    let bob = net.player(&game, "Bob", &["--mp", "join", "--desync-at", "100", "--seconds", "40"]);
    let limit = Duration::from_secs(400);
    let bob = finish("Bob", bob, limit);
    let host = finish("Host", host, limit);
    assert!(host.iter().any(|x| x.contains("holding at tick")), "{host:?}");
    assert!(bob.iter().any(|x| x.contains("waiting for the host's state")), "{bob:?}");
    for l in [&host, &bob] {
        assert!(l.iter().any(|x| x.contains("restored the host's state at tick")), "{l:?}");
        assert!(l.iter().any(|x| x.contains("restores 1")), "{l:?}");
    }
    assert!(host.iter().any(|x| x.contains("everyone restored")), "{host:?}");
    let (h, b) = (final_hash(&host).expect("host final"), final_hash(&bob).expect("bob final"));
    assert_eq!(h, b, "back in step to the end");
    assert_eq!(h.0, 800, "40 s of 50 ms ticks");
    // In step after the restore: the hashes logged after it agree.
    let r = |l: &[String]| l.iter().position(|x| x.contains("restored the host's state")).unwrap();
    let after = |l: &[String]| hashes(&l[r(l)..]);
    assert_eq!(after(&host), after(&bob));
}

/// The host says No to the sync restore: the game ends for everyone.
#[test]
fn a_refused_sync_restore_ends_the_game() {
    let Some(game) = install() else { return };
    let net = Net::start("TESTMPN");
    let host = net.player(&game, "Host", &["--mp", "host", "--map", "mp_01", "--players", "2", "--seconds", "40", "--sync-restore", "no"]);
    std::thread::sleep(Duration::from_millis(500));
    let bob = net.player(&game, "Bob", &["--mp", "join", "--desync-at", "100", "--seconds", "40"]);
    let limit = Duration::from_secs(300);
    let bob = finish("Bob", bob, limit);
    let host = finish("Host", host, limit);
    assert!(host.iter().any(|x| x.contains("sync restore refused")), "{host:?}");
    assert!(bob.iter().any(|x| x.contains("ended: the host ended the game")), "{bob:?}");
}
