//! m2net: try the multiplayer network from a terminal.
//!
//!   m2net stun [HOST:PORT...]           our public address, and whether the router
//!                                       keeps one port for every destination
//!   m2net browse [--watch] [--m2online] players and rooms in the server browser
//!   m2net room CODE [--name NAME]       join a room and chat: each line typed goes to
//!        [--relay HOST:PORT] [--no-p2p]  every linked player
//!        [--m2online]                    (list an m2online room's players instead)
//!   m2net relay [--port N]              run a relay (as m2relay)
//!   m2net broker [--port N]             run a small MQTT broker for a LAN without
//!                                       internet (point --broker at it)
//!
//! Common options: --broker HOST:PORT (repeatable; default: the public brokers),
//! --stun HOST:PORT (repeatable), --bind ADDR (UDP socket, default 0.0.0.0:0),
//! --quiet (no network log on stderr).

use std::io::BufRead;
use std::net::{SocketAddr, SocketAddrV4, UdpSocket};
use std::sync::atomic::AtomicBool;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use m2_net::board::PUBLIC_BROKERS;
use m2_net::endpoint::{Event, Path};
use m2_net::util::{no_log, stderr_log, Logger};
use m2_net::{stun, Config, Endpoint, Namespace, ServerBrowser};

const CHAT: u8 = 2;

struct Opts {
    brokers: Vec<String>,
    stun: Vec<String>,
    bind: String,
    name: String,
    relay: Option<String>,
    p2p: bool,
    namespace: Namespace,
    watch: bool,
    port: Option<u16>,
    log: Logger,
    rest: Vec<String>,
}

fn parse(args: Vec<String>) -> Result<Opts> {
    let mut o = Opts {
        brokers: Vec::new(),
        stun: Vec::new(),
        bind: "0.0.0.0:0".into(),
        name: std::env::var("USERNAME").or_else(|_| std::env::var("USER")).unwrap_or_else(|_| "Player".into()),
        relay: None,
        p2p: true,
        namespace: Namespace::M2Native,
        watch: false,
        port: None,
        log: stderr_log("m2net"),
        rest: Vec::new(),
    };
    let mut it = args.into_iter();
    while let Some(a) = it.next() {
        let mut value = |what: &str| it.next().with_context(|| format!("{a} needs {what}"));
        match a.as_str() {
            "--broker" => o.brokers.push(value("HOST:PORT")?),
            "--stun" => o.stun.push(value("HOST:PORT")?),
            "--bind" => o.bind = value("an address")?,
            "--name" => o.name = value("a name")?,
            "--relay" => o.relay = Some(value("HOST:PORT")?),
            "--port" => o.port = Some(value("a port")?.parse().context("--port")?),
            "--no-p2p" => o.p2p = false,
            "--m2online" => o.namespace = Namespace::M2Online,
            "--watch" => o.watch = true,
            "--quiet" | "-q" => o.log = no_log(),
            s if s.starts_with("--") => bail!("unknown option {s}"),
            _ => o.rest.push(a),
        }
    }
    if o.brokers.is_empty() {
        o.brokers = PUBLIC_BROKERS.iter().map(|s| s.to_string()).collect();
    }
    if o.stun.is_empty() {
        o.stun = stun::PUBLIC_SERVERS.iter().map(|s| s.to_string()).collect();
    }
    Ok(o)
}

fn main() -> Result<()> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || matches!(args[0].as_str(), "help" | "--help" | "-h") {
        print!("{}", include_str!("m2net.txt"));
        return Ok(());
    }
    if matches!(args[0].as_str(), "--version" | "-V") {
        println!("m2net {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    let cmd = args.remove(0);
    let o = parse(args)?;
    match cmd.as_str() {
        "stun" => stun_cmd(&o),
        "browse" => browse(&o),
        "room" => room(&o),
        "relay" => {
            let port = o.port.unwrap_or(m2_net::relay::DEFAULT_PORT);
            let sock = UdpSocket::bind(("0.0.0.0", port)).with_context(|| format!("listen on udp/{port}"))?;
            m2_net::relay::serve(sock, std::sync::Arc::new(|m: &str| println!("{m}")), &AtomicBool::new(false))?;
            Ok(())
        }
        "broker" => {
            let port = o.port.unwrap_or(1883);
            let b = m2_net::mqtt::Broker::start(("0.0.0.0", port)).with_context(|| format!("listen on tcp/{port}"))?;
            println!("MQTT broker on tcp/{}; players use --broker <this machine's address>:{}", b.addr(), b.addr().port());
            loop {
                std::thread::sleep(Duration::from_secs(60));
                println!("{} clients, {} notes so far", b.clients(), b.published());
            }
        }
        other => bail!("unknown command '{other}' (try m2net help)"),
    }
}

fn stun_cmd(o: &Opts) -> Result<()> {
    let servers = if o.rest.is_empty() { o.stun.clone() } else { o.rest.clone() };
    let sock = UdpSocket::bind(&o.bind).context("bind")?;
    sock.set_read_timeout(Some(Duration::from_millis(300)))?;
    let mut seen: Vec<(SocketAddrV4, SocketAddrV4)> = Vec::new();
    let targets: Vec<(String, SocketAddrV4)> = servers.iter().filter_map(|s| stun::resolve_v4(s).map(|a| (s.clone(), a))).collect();
    if targets.is_empty() {
        bail!("none of the STUN servers resolved (offline?)");
    }
    let end = Instant::now() + Duration::from_secs(3);
    let mut buf = [0u8; 1500];
    while Instant::now() < end && seen.len() < targets.len() {
        for (_, a) in &targets {
            if !seen.iter().any(|(s, _)| s == a) {
                sock.send_to(&stun::request(), a)?;
            }
        }
        while let Ok((n, SocketAddr::V4(from))) = sock.recv_from(&mut buf) {
            if let Some(m) = stun::mapped(&buf[..n]) {
                if !seen.iter().any(|(s, _)| *s == from) {
                    seen.push((from, m));
                }
            }
        }
    }
    for (name, a) in &targets {
        match seen.iter().find(|(s, _)| s == a) {
            Some((_, m)) => println!("{name:32} {m}"),
            None => println!("{name:32} no answer"),
        }
    }
    let ports: Vec<u16> = seen.iter().map(|(_, m)| m.port()).collect();
    match ports.as_slice() {
        [] => bail!("no STUN server answered"),
        [_] => println!("one answer: cannot tell whether the router keeps ports"),
        [p, rest @ ..] if rest.iter().all(|q| q == p) => println!("the router keeps one port for every destination: direct play should work"),
        _ => println!("the router changes ports per destination (symmetric NAT): direct play may fail, use a relay"),
    }
    Ok(())
}

fn browse(o: &Opts) -> Result<()> {
    let mut b = ServerBrowser::start(o.brokers.clone(), o.namespace, o.log.clone());
    let wait = Duration::from_secs(12);
    let start = Instant::now();
    let mut last_print = Instant::now();
    loop {
        std::thread::sleep(Duration::from_millis(250));
        let now = Instant::now();
        b.poll(now);
        let done = !o.watch && now.duration_since(start) >= wait;
        if done || (o.watch && now.duration_since(last_print) >= Duration::from_secs(5)) {
            last_print = now;
            let rooms = b.rooms(now);
            let online = b.online(now);
            let private = b.browser().private_players(now);
            println!("{online} online ({private} in private rooms), {} brokers connected", b.brokers_up());
            for r in rooms {
                println!("  {:16} {}", r.room, r.players.join(", "));
                for (who, g) in r.hosting {
                    println!("  {:16}   hosting: {} ({}/{}){}  {}", "", g.name, g.players, g.max_players, if g.password { " [password]" } else { "" }, who);
                }
            }
            if done {
                return Ok(());
            }
        }
    }
}

fn room(o: &Opts) -> Result<()> {
    let code = o.rest.first().cloned().unwrap_or_default();
    let mut cfg = Config::new(&code, &o.name);
    cfg.namespace = o.namespace;
    cfg.brokers = o.brokers.clone();
    cfg.stun = o.stun.clone();
    cfg.relay = o.relay.clone();
    cfg.p2p = o.p2p;
    cfg.bind = o.bind.clone();
    cfg.log = o.log.clone();
    let mut ep = Endpoint::new(cfg)?;
    println!("room {} as {} (id {}); type a line to chat, an empty line lists the room", ep.room().code(), ep.name(), ep.id());
    if o.namespace == Namespace::M2Online {
        println!("(m2online room: its players are listed, but only m2native players link)");
    }
    let (tx, rx) = mpsc::channel::<String>();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    loop {
        for ev in ep.poll(Instant::now()) {
            match ev {
                Event::Message { from, channel: CHAT, data } => {
                    println!("<{}> {}", ep.peer_name(from).unwrap_or("?"), String::from_utf8_lossy(&data))
                }
                Event::PeerConnected { name, .. } => println!("* {name} linked"),
                Event::PeerDisconnected { peer, reason } => println!("* {peer} gone ({reason})"),
                Event::MemberFound { vip, name } => println!("* {name} is in the room (10.77.0.{vip})"),
                Event::MemberLeft { name, .. } => println!("* {name} left the room"),
                Event::RelayError(e) => println!("* relay: {e}"),
                _ => {}
            }
        }
        match rx.try_recv() {
            Ok(line) if line.trim().is_empty() => {
                for m in ep.members() {
                    let how = match ep.links().iter().find(|l| Some(l.peer) == m.id) {
                        Some(l) if l.up => match l.path {
                            Some(Path::Direct(a)) => format!("direct via {a}, {} ms", l.rtt.map_or(0, |r| r.as_millis())),
                            Some(Path::Relay) => format!("relayed, {} ms", l.rtt.map_or(0, |r| r.as_millis())),
                            None => "no path".into(),
                        },
                        _ => "not linked".into(),
                    };
                    println!("  10.77.0.{:<3} {:20} {how}", m.vip, m.name);
                }
                if ep.members().is_empty() {
                    println!("  nobody else yet");
                }
            }
            Ok(line) => {
                for p in ep.connected() {
                    let _ = ep.send(p, CHAT, line.as_bytes());
                }
            }
            Err(mpsc::TryRecvError::Empty) => {}
            Err(mpsc::TryRecvError::Disconnected) => return Ok(()),
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}
