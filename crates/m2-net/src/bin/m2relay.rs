//! m2relay: the optional UDP relay for players whose routers cannot be punched.
//!
//!   m2relay [--port 27777] [--bind 0.0.0.0]
//!
//! The port can also come from M2RELAY_PORT (or M2ONLINE_PORT, as m2online's
//! `relay/relay.ts`). Speaks m2online's relay protocol, so one relay serves both
//! m2online and m2native players (their room names never meet: m2native's start with
//! "M2N-"). It also answers STUN binding requests on the same port.

use std::net::UdpSocket;
use std::sync::atomic::AtomicBool;

use m2_net::relay::{serve, DEFAULT_PORT};
use m2_net::util::Logger;

fn usage() -> ! {
    eprintln!("usage: m2relay [--port N] [--bind ADDR]   (env M2RELAY_PORT or M2ONLINE_PORT; default {DEFAULT_PORT})");
    std::process::exit(2)
}

fn main() {
    let mut port: u16 = std::env::var("M2RELAY_PORT")
        .or_else(|_| std::env::var("M2ONLINE_PORT"))
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(DEFAULT_PORT);
    let mut bind = "0.0.0.0".to_string();
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--port" | "-p" => port = args.next().and_then(|p| p.parse().ok()).unwrap_or_else(|| usage()),
            "--bind" => bind = args.next().unwrap_or_else(|| usage()),
            "--version" | "-V" => {
                println!("m2relay {}", env!("CARGO_PKG_VERSION"));
                return;
            }
            _ => usage(),
        }
    }
    let sock = match UdpSocket::bind((bind.as_str(), port)) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("m2relay: cannot listen on udp {bind}:{port}: {e}");
            std::process::exit(1)
        }
    };
    let log: Logger = std::sync::Arc::new(|m: &str| println!("{} {m}", stamp()));
    let stop = AtomicBool::new(false);
    if let Err(e) = serve(sock, log, &stop) {
        eprintln!("m2relay: {e}");
        std::process::exit(1)
    }
}

/// UTC time of day, as relay.ts logs it.
fn stamp() -> String {
    let t = m2_net::util::unix_secs();
    format!("{:02}:{:02}:{:02}", t / 3600 % 24, t / 60 % 60, t % 60)
}
