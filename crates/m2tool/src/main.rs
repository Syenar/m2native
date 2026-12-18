//! m2tool: inspect a Majesty 2 install through the m2native readers.
//!
//! Usage:
//!   m2tool [--game DIR] [--expansion N] info
//!   m2tool [--game DIR] ls [PREFIX]
//!   m2tool [--game DIR] cat NAME            (raw bytes to stdout)
//!   m2tool [--game DIR] validate            (parse every SDL text file)
//!   m2tool [--game DIR] grep TEXT [PREFIX]  (case-insensitive search in text resources)
//!   m2tool [--game DIR] verify              (read every file in every pak, checking CRCs)
//!
//! With no --game, the current folder and its parents are searched for
//! Majesty2.exe, then the default Steam library paths.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::PathBuf;

use anyhow::{bail, Context, Result};
use m2_vfs::{Edition, Mount, Vfs};

/// Extensions the game reads as SDL brace text.
const SDL_EXTS: &[&str] = &["def", "inc", "mi", "set", "material", "fx", "ebm", "mover", "mdl", "es", "bg"];

fn default_install() -> Option<PathBuf> {
    let cwd = std::env::current_dir().ok()?;
    if let Ok(p) = Vfs::find_install(&cwd) {
        return Some(p);
    }
    let candidates = [
        r"C:\Program Files (x86)\Steam\steamapps\common\Majesty 2 Collection",
        r"D:\SteamLibrary\steamapps\common\Majesty 2 Collection",
        r"C:\GOG Games\Majesty 2 Collection",
    ];
    candidates.iter().map(PathBuf::from).find(|p| p.join("Majesty2.exe").is_file())
}

fn main() -> Result<()> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut game: Option<PathBuf> = None;
    let mut edition = Edition::Base;
    while let Some(a) = args.first().cloned() {
        match a.as_str() {
            "--game" => {
                args.remove(0);
                game = Some(PathBuf::from(args.remove(0)));
            }
            "--expansion" => {
                args.remove(0);
                edition = Edition::Expansion(args.remove(0).parse().context("--expansion takes 1, 2 or 3")?);
            }
            _ => break,
        }
    }
    let game = match game.or_else(default_install) {
        Some(g) => g,
        None => bail!("Majesty 2 install not found; pass --game <folder with Majesty2.exe>"),
    };
    let vfs = Vfs::mount_install(&game, edition)?;
    let cmd = args.first().map(String::as_str).unwrap_or("info");
    match cmd {
        "info" => info(&vfs),
        "ls" => {
            let prefix = m2_vfs::normalize(args.get(1).map(String::as_str).unwrap_or(""));
            let mut out = std::io::stdout().lock();
            for n in vfs.names().into_iter().filter(|n| n.starts_with(&prefix)) {
                if writeln!(out, "{n}").is_err() {
                    break;
                }
            }
            Ok(())
        }
        "cat" => {
            let name = args.get(1).context("cat needs a resource name")?;
            match std::io::stdout().write_all(&vfs.read(name)?) {
                Err(e) if e.kind() == std::io::ErrorKind::BrokenPipe => Ok(()),
                r => Ok(r?),
            }
        }
        "validate" => validate(&vfs),
        "verify" => verify(&vfs),
        "grep" => {
            let needle = args.get(1).context("grep needs a text to find")?.to_ascii_lowercase();
            let prefix = m2_vfs::normalize(args.get(2).map(String::as_str).unwrap_or(""));
            grep(&vfs, needle.as_bytes(), &prefix)
        }
        other => bail!("unknown command {other}"),
    }
}

fn ext(name: &str) -> &str {
    let file = name.rsplit('/').next().unwrap_or(name);
    file.rsplit_once('.').map(|(_, e)| e).unwrap_or("")
}

fn info(vfs: &Vfs) -> Result<()> {
    println!("install: {}", vfs.install().display());
    for m in vfs.mounts() {
        let n = match m {
            Mount::Pak { archive, .. } => archive.entries().iter().filter(|e| !e.is_dir()).count(),
            _ => 0,
        };
        println!("  mount {:6} files  {}", n, m.label());
    }
    let mut by_ext: BTreeMap<&str, usize> = BTreeMap::new();
    let names = vfs.names();
    for n in &names {
        *by_ext.entry(ext(n)).or_default() += 1;
    }
    println!("{} resources", names.len());
    let mut v: Vec<_> = by_ext.into_iter().collect();
    v.sort_by(|a, b| b.1.cmp(&a.1));
    for (e, c) in v.into_iter().take(25) {
        println!("  .{e:<12} {c}");
    }
    Ok(())
}

fn validate(vfs: &Vfs) -> Result<()> {
    let mut ok = 0usize;
    let mut nodes = 0usize;
    let mut warned = 0usize;
    let mut failed: Vec<(String, String)> = Vec::new();
    for n in vfs.names() {
        if !SDL_EXTS.contains(&ext(n)) {
            continue;
        }
        let data = vfs.read(n)?;
        match m2_sdl::parse(&data) {
            Ok(doc) => {
                ok += 1;
                nodes += doc.node_count();
                if !doc.warnings.is_empty() {
                    warned += 1;
                }
            }
            Err(e) => failed.push((n.to_owned(), e.to_string())),
        }
    }
    println!("SDL: {ok} files parsed ({warned} with recoverable warnings), {nodes} nodes, {} failed", failed.len());
    for (n, e) in failed.iter().take(40) {
        println!("  FAIL {n}: {e}");
    }
    if !failed.is_empty() {
        std::process::exit(1);
    }
    Ok(())
}

/// Read and CRC-check every entry of every mounted pak, including entries
/// that later mounts override.
fn verify(vfs: &Vfs) -> Result<()> {
    let mut bad = 0usize;
    for m in vfs.mounts() {
        match m {
            Mount::Pak { archive, .. } => {
                let mut ok = 0usize;
                let mut bytes = 0u64;
                for e in archive.entries().iter().filter(|e| !e.is_dir()) {
                    match archive.read(e) {
                        Ok(d) => {
                            ok += 1;
                            bytes += d.len() as u64;
                        }
                        Err(err) => {
                            bad += 1;
                            println!("  FAIL {err}");
                        }
                    }
                }
                println!("{:6} files {:>6} MB  {}", ok, bytes >> 20, m.label());
            }
            Mount::Skipped { .. } => {
                bad += 1;
                println!("  SKIPPED {}", m.label());
            }
            Mount::Folder { .. } => println!("  {}", m.label()),
        }
    }
    if bad > 0 {
        bail!("{bad} problems");
    }
    println!("all paks verified");
    Ok(())
}

/// Print lines of text resources that contain `needle` (ASCII case-insensitive).
fn grep(vfs: &Vfs, needle: &[u8], prefix: &str) -> Result<()> {
    const TEXT: &[&str] = &["def", "inc", "mi", "set", "material", "fx", "ebm", "mover", "mdl", "xml", "txt", "con", "graphml", "xsd", "tuv", "hlsl"];
    let mut out = std::io::stdout().lock();
    for n in vfs.names().into_iter().filter(|n| n.starts_with(prefix) && TEXT.contains(&ext(n))) {
        let data = vfs.read(n)?;
        for (i, line) in data.split(|&b| b == b'\n').enumerate() {
            let low: Vec<u8> = line.iter().map(u8::to_ascii_lowercase).collect();
            if low.windows(needle.len()).any(|w| w == needle) {
                let text: String = line.iter().map(|&b| b as char).collect();
                if writeln!(out, "{n}:{}: {}", i + 1, text.trim_end()).is_err() {
                    return Ok(());
                }
            }
        }
    }
    Ok(())
}
