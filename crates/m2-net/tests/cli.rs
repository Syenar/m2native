//! The m2relay and m2net programs, on loopback only.

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

/// No console window for the programs, even when the tests run without one.
fn quiet(c: Command) -> Command {
    #[cfg(windows)]
    let c = {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let mut c = c;
        c.creation_flags(CREATE_NO_WINDOW);
        c
    };
    c
}

struct Proc {
    child: Child,
    lines: Receiver<String>,
}

impl Proc {
    fn start(exe: &str, args: &[&str]) -> Proc {
        let mut cmd = quiet(Command::new(exe));
        let mut child = cmd.args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap();
        let out = child.stdout.take().unwrap();
        let (tx, lines) = mpsc::channel();
        std::thread::spawn(move || {
            for l in BufReader::new(out).lines().map_while(Result::ok) {
                if tx.send(l).is_err() {
                    break;
                }
            }
        });
        Proc { child, lines }
    }

    /// The first line containing `text`, within `secs`.
    fn expect(&self, text: &str, secs: u64) -> String {
        let end = Instant::now() + Duration::from_secs(secs);
        let mut seen = Vec::new();
        while let Some(left) = end.checked_duration_since(Instant::now()) {
            match self.lines.recv_timeout(left) {
                Ok(l) if l.contains(text) => return l,
                Ok(l) => seen.push(l),
                Err(_) => break,
            }
        }
        panic!("no line with {text:?}; got {seen:?}");
    }

    fn stdin(&mut self) -> &mut ChildStdin {
        self.child.stdin.as_mut().unwrap()
    }
}

impl Drop for Proc {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn relay_stun_and_chat_through_the_programs() {
    let relay = Proc::start(env!("CARGO_BIN_EXE_m2relay"), &["--bind", "127.0.0.1", "--port", "0"]);
    let line = relay.expect("listening on udp/127.0.0.1:", 10);
    let addr = line.rsplit("udp/").next().unwrap().trim().to_string();

    let stun = quiet(Command::new(env!("CARGO_BIN_EXE_m2net"))).args(["stun", "--bind", "127.0.0.1:0", &addr]).output().unwrap();
    let text = String::from_utf8_lossy(&stun.stdout);
    assert!(stun.status.success(), "{text}");
    assert!(text.contains(&addr) && text.contains("127.0.0.1:") && text.contains("one answer"), "{text}");

    let room = |name: &str| Proc::start(env!("CARGO_BIN_EXE_m2net"), &["room", "cli-test", "--relay", &addr, "--no-p2p", "--bind", "127.0.0.1:0", "--name", name, "--quiet"]);
    let mut ann = room("Ann");
    let bob = room("Bob");
    ann.expect("Bob linked", 20);
    bob.expect("Ann linked", 20);
    writeln!(ann.stdin(), "hello bob").unwrap();
    ann.stdin().flush().unwrap();
    assert_eq!(bob.expect("hello bob", 20), "<Ann> hello bob");
    writeln!(ann.stdin()).unwrap();
    ann.stdin().flush().unwrap();
    assert!(ann.expect("Bob", 10).contains("relayed"));
    relay.expect("join   Bob", 5);
}
