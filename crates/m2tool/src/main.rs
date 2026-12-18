//! m2tool: inspect a Majesty 2 install through the m2native readers.
//!
//! Usage:
//!   m2tool [--game DIR] [--expansion N] info
//!   m2tool [--game DIR] ls [PREFIX]
//!   m2tool [--game DIR] cat NAME            (raw bytes to stdout)
//!   m2tool [--game DIR] validate            (parse every SDL text file)
//!   m2tool [--game DIR] grep TEXT [PREFIX]  (case-insensitive search in text resources)
//!   m2tool [--game DIR] meshes              (parse every .mesh file)
//!   m2tool [--game DIR] anims               (parse every .anm file)
//!   m2tool [--game DIR] mesh NAME           (describe one .mesh)
//!   m2tool [--game DIR] obj NAME            (first mesh of a .mesh as Wavefront OBJ on stdout)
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
        "meshes" => meshes(&vfs),
        "anims" => anims(&vfs),
        "mesh" => mesh_info(&vfs, args.get(1).context("mesh needs a resource name")?),
        "obj" => mesh_obj(&vfs, args.get(1).context("obj needs a resource name")?),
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

fn meshes(vfs: &Vfs) -> Result<()> {
    let (mut ok, mut models, mut tris, mut skinned) = (0usize, 0usize, 0usize, 0usize);
    let mut formats: BTreeMap<u16, usize> = BTreeMap::new();
    let mut failed: Vec<(String, String)> = Vec::new();
    for n in vfs.names().into_iter().filter(|n| ext(n) == "mesh") {
        match m2_mesh::parse(&vfs.read(n)?) {
            Ok(f) => {
                ok += 1;
                for m in &f.meshes {
                    models += 1;
                    tris += m.indices.len() / 3;
                    if !m.bones.is_empty() {
                        skinned += 1;
                    }
                    for sm in &m.submeshes {
                        *formats.entry(sm.format).or_default() += 1;
                    }
                }
            }
            Err(e) => failed.push((n.to_owned(), e.to_string())),
        }
    }
    println!("mesh: {ok} files, {models} meshes ({skinned} skinned), {tris} triangles, {} failed", failed.len());
    for (f, c) in &formats {
        let l = m2_mesh::VertexLayout::from_format(*f);
        println!("  format {f:#06x}: {c} submeshes, {} bytes", l.size);
    }
    for (n, e) in failed.iter().take(40) {
        println!("  FAIL {n}: {e}");
    }
    if !failed.is_empty() {
        std::process::exit(1);
    }
    Ok(())
}

fn mesh_info(vfs: &Vfs, name: &str) -> Result<()> {
    let f = m2_mesh::parse(&vfs.read(name)?)?;
    for m in &f.meshes {
        println!(
            "{}: {} vertices x {} bytes, {} triangles, {} bones, bounds {:?}",
            m.name,
            m.vertex_count,
            m.stride,
            m.indices.len() / 3,
            m.bones.len(),
            m.bounds
        );
        for sm in &m.submeshes {
            println!(
                "  {:<24} format {:#06x} tris {}+{} verts {}+{} flags {:#x} palette {:?}",
                sm.material, sm.format, sm.first_triangle, sm.triangle_count, sm.first_vertex, sm.vertex_count, sm.flags, sm.bone_palette
            );
        }
        if !m.bones.is_empty() {
            println!("  bones: {}", m.bones.join(", "));
        }
    }
    Ok(())
}

fn mesh_obj(vfs: &Vfs, name: &str) -> Result<()> {
    let f = m2_mesh::parse(&vfs.read(name)?)?;
    let m = f.meshes.first().context("no meshes")?;
    let mut out = std::io::BufWriter::new(std::io::stdout().lock());
    let fmt = m.submeshes.iter().map(|s| s.format).max_by_key(|f| m2_mesh::VertexLayout::from_format(*f).size).unwrap_or(1);
    let l = m2_mesh::VertexLayout::from_format(fmt);
    for i in 0..m.vertex_count as usize {
        let [x, y, z] = m.floats::<3>(i, l.position.unwrap_or(0));
        writeln!(out, "v {x} {y} {z}")?;
        if l.texcoords.1 > 0 {
            let [u, v] = m.floats::<2>(i, l.texcoords.0);
            writeln!(out, "vt {u} {}", 1.0 - v)?;
        }
        if let Some(o) = l.normal {
            let [x, y, z] = m.floats::<3>(i, o);
            writeln!(out, "vn {x} {y} {z}")?;
        }
    }
    for sm in &m.submeshes {
        writeln!(out, "g {}", sm.material)?;
        for [a, b, c] in m.triangles(sm) {
            let (a, b, c) = (a + 1, b + 1, c + 1);
            writeln!(out, "f {a}/{a}/{a} {b}/{b}/{b} {c}/{c}/{c}")?;
        }
    }
    Ok(())
}

fn anims(vfs: &Vfs) -> Result<()> {
    let (mut ok, mut keys) = (0usize, 0usize);
    let mut flags: BTreeMap<u16, usize> = BTreeMap::new();
    let mut versions: BTreeMap<u32, usize> = BTreeMap::new();
    let mut failed: Vec<(String, String)> = Vec::new();
    for n in vfs.names().into_iter().filter(|n| ext(n) == "anm") {
        match m2_anim::parse(&vfs.read(n)?) {
            Ok(a) => {
                ok += 1;
                *versions.entry(a.version).or_default() += 1;
                for f in &a.frames {
                    if u32::from(f.frame) >= a.frame_count {
                        failed.push((n.to_owned(), format!("key frame {} of {}", f.frame, a.frame_count)));
                    }
                    for k in &f.keys {
                        keys += 1;
                        *flags.entry(k.flags).or_default() += 1;
                    }
                }
            }
            Err(e) => failed.push((n.to_owned(), e.to_string())),
        }
    }
    println!("anm: {ok} files, {keys} bone keys, versions {versions:x?}, {} failed", failed.len());
    for (f, c) in &flags {
        println!("  key flags {f:#06x}: {c}");
    }
    for (n, e) in failed.iter().take(40) {
        println!("  FAIL {n}: {e}");
    }
    if !failed.is_empty() {
        std::process::exit(1);
    }
    Ok(())
}
