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
//!   m2tool [--game DIR] terrain             (parse every .heightmap and .grass file)
//!   m2tool [--game DIR] textures            (tally texture file formats)
//!   m2tool [--game DIR] materials           (parse every .material library)
//!   m2tool [--game DIR] envs                (parse every environment preset)
//!   m2tool [--game DIR] fx                  (load every {fx} entity definition and its sprites)
//!   m2tool [--game DIR] sdlkeys EXT [PREFIX] (tally key paths of SDL files, with an example value)
//!   m2tool [--game DIR] mesh NAME           (describe one .mesh)
//!   m2tool [--game DIR] obj NAME            (first mesh of a .mesh as Wavefront OBJ on stdout)
//!   m2tool [--game DIR] verify              (read every file in every pak, checking CRCs)
//!   m2tool [--game DIR] sounds ...          (m2-audio: sound definitions, decoding, mixing; see audio.rs)
//!   m2tool [--game DIR] videos ...          (m2-video: movies and playlists; see video.rs)
//!   m2tool [--game DIR] ui ...              (m2-ui: layouts, fonts, localization, off-screen renders; see ui.rs)
//!
//! With no --game, the current folder and its parents are searched for
//! Majesty2.exe, then the install set in m2native.ini, then the Steam and GOG
//! installs found on this system (see `m2launch find`).

mod audio;
mod ui;
mod video;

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
    // The configured install, else the best Steam/GOG install found on this system.
    m2_launch::default_install()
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
        // `orig-cat SAVEDIR map|mission|state`: a layer of an original save
        // as text (docs/saves.md §5).
        "orig-cat" => {
            let dir = std::path::PathBuf::from(args.get(1).context("orig-cat SAVEDIR LAYER")?);
            let layer = format!("{}.sav", args.get(2).context("orig-cat SAVEDIR LAYER")?);
            let seed = m2_origsave::cipher::KeySeed::from_exe(&std::fs::read(vfs.install().join("Majesty2.exe"))?).context("no save key in Majesty2.exe")?;
            let text = m2_origsave::cipher::read_layer(&seed, &layer, &std::fs::read(dir.join(&layer))?)?;
            match std::io::stdout().write_all(&text) {
                Err(e) if e.kind() == std::io::ErrorKind::BrokenPipe => Ok(()),
                r => Ok(r?),
            }
        }
        "cat" => {
            let name = args.get(1).context("cat needs a resource name")?;
            match std::io::stdout().write_all(&vfs.read(name)?) {
                Err(e) if e.kind() == std::io::ErrorKind::BrokenPipe => Ok(()),
                r => Ok(r?),
            }
        }
        "anm" => {
            let name = args.get(1).context("anm needs a resource name")?;
            let a = m2_anim::parse(&vfs.read(name)?)?;
            println!("{name}: version {:#x}, {} frames, {} key frames", a.version, a.frame_count, a.frames.len());
            Ok(())
        }
        "which" => {
            let name = args.get(1).context("which needs a resource name")?;
            match vfs.provider(name) {
                Some(m) => println!("{}", m.label()),
                None => println!("not found"),
            }
            Ok(())
        }
        "validate" => validate(&vfs),
        "verify" => verify(&vfs),
        "meshes" => meshes(&vfs),
        "anims" => anims(&vfs),
        "terrain" => terrain(&vfs),
        "extenders" => extenders(&vfs),
        "defs" => defs(&vfs, args.get(1).map(String::as_str)),
        "txml" if args.get(2).is_some_and(|a| a == "--all") => {
            // Every mounted copy, in mount order (the game merges them).
            let n = &args[1];
            for (i, d) in vfs.read_all(n)?.iter().enumerate() {
                let mut out = String::new();
                m2_txml::parse_any(d)?.dump(0, &mut out);
                println!("== copy {i}");
                print!("{out}");
            }
            Ok(())
        }
        "txml" => match args.get(1) {
            Some(n) => {
                let mut out = String::new();
                m2_txml::parse(&vfs.read(n)?)?.dump(0, &mut out);
                print!("{out}");
                Ok(())
            }
            None => txml_all(&vfs),
        },
        "animcheck" => animcheck(&vfs, args.get(1).context("animcheck DIR ANIM")?, args.get(2).context("animcheck DIR ANIM")?),
        "skincheck" => skincheck(&vfs, args.get(1).context("skincheck DIR")?),
        "textures" => textures(&vfs),
        "materials" => materials(&vfs),
        "envs" => envs(&vfs),
        "fx" => {
            let r = m2_fx::check_install(&vfs);
            println!("{r}");
            Ok(())
        }
        "sdlkeys" => sdlkeys(&vfs, args.get(1).context("sdlkeys EXT [PREFIX]")?, args.get(2).map(String::as_str).unwrap_or("")),
        "sounds" => audio::run(&vfs, &game, &args[1..]),
        "videos" => video::run(&vfs, &game, &args[1..]),
        "ui" => ui::run(&vfs, &game, &args[1..]),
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
        if let Some(b) = m.basis {
            println!("  basis {b:?}");
        }
        if let Some(g) = &m.grid {
            println!("  grid rect {:?} params {:?} cells {}", g.rect, g.params, g.cells.len());
        }
        for sm in &m.submeshes {
            let l = m2_mesh::VertexLayout::from_format(sm.format);
            if let (Some(bi), Some((wo, wn))) = (l.bone_indices, l.weights) {
                let (mut max_idx, mut wmin, mut wmax) = (0u8, f32::MAX, f32::MIN);
                for v in sm.first_vertex as usize..(sm.first_vertex + sm.vertex_count) as usize {
                    let raw = m.vertex(v);
                    let ws: f32 = (0..wn).map(|k| f32::from_le_bytes(raw[wo + 4 * k..wo + 4 * k + 4].try_into().unwrap())).sum();
                    wmin = wmin.min(ws);
                    wmax = wmax.max(ws);
                    for k in 0..=wn {
                        max_idx = max_idx.max(raw[bi + k]);
                    }
                }
                println!("  skin: {wn} weights (+1 implied), max bone index {max_idx}, explicit weight sum {wmin}..{wmax}");
            }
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

fn terrain(vfs: &Vfs) -> Result<()> {
    let mut failed: Vec<(String, String)> = Vec::new();
    let (mut hm, mut gr) = (0usize, 0usize);
    let mut sizes: BTreeMap<(u16, u16, u8), usize> = BTreeMap::new();
    let mut classes: BTreeMap<String, usize> = BTreeMap::new();
    for n in vfs.names() {
        match ext(n) {
            "heightmap" => match m2_terrain::parse_heightmap(&vfs.read(n)?) {
                Ok(h) => {
                    hm += 1;
                    *sizes.entry((h.width, h.height, h.cell_size_cm)).or_default() += 1;
                    for (_, c) in h.passability.iter().chain(&h.layer2) {
                        *classes.entry(c.clone()).or_default() += 1;
                    }
                }
                Err(e) => failed.push((n.to_owned(), e.to_string())),
            },
            "grass" => match m2_terrain::parse_grass(&vfs.read(n)?) {
                Ok(_) => gr += 1,
                Err(e) => failed.push((n.to_owned(), e.to_string())),
            },
            _ => {}
        }
    }
    println!("terrain: {hm} heightmaps, {gr} grass maps, {} failed", failed.len());
    for ((w, h, c), k) in &sizes {
        println!("  {w}x{h} samples at {c} cm: {k}");
    }
    println!("  classes: {classes:?}");
    for (n, e) in failed.iter().take(40) {
        println!("  FAIL {n}: {e}");
    }
    if !failed.is_empty() {
        std::process::exit(1);
    }
    Ok(())
}

/// Tally the node paths of every SDL file with extension `ext` (under
/// `prefix`): how often each `root/child/...` path occurs, with an example
/// of its values. Shows every key a format uses across the install.
fn sdlkeys(vfs: &Vfs, ext_name: &str, prefix: &str) -> Result<()> {
    fn walk(n: &m2_sdl::Node, path: &str, out: &mut BTreeMap<String, (usize, String)>) {
        let p = if path.is_empty() { n.name.to_ascii_lowercase() } else { format!("{path}/{}", n.name.to_ascii_lowercase()) };
        let e = out.entry(p.clone()).or_insert_with(|| (0, String::new()));
        e.0 += 1;
        if e.1.is_empty() {
            e.1 = n.values().take(6).map(|v| format!("{v:?}")).collect::<Vec<_>>().join(" ");
        }
        for c in n.children() {
            walk(c, &p, out);
        }
    }
    let prefix = m2_vfs::normalize(prefix);
    let mut out = BTreeMap::new();
    let (mut files, mut failed) = (0usize, 0usize);
    for n in vfs.names().into_iter().filter(|n| n.starts_with(&prefix) && ext(n).eq_ignore_ascii_case(ext_name)) {
        match m2_sdl::parse(&vfs.read(n)?) {
            Ok(doc) => {
                files += 1;
                for node in doc.nodes() {
                    walk(node, "", &mut out);
                }
            }
            Err(_) => failed += 1,
        }
    }
    println!("{files} .{ext_name} files ({failed} failed to parse)");
    for (p, (c, ex)) in &out {
        println!("{c:7} {p}  {}", ex.chars().take(100).collect::<String>());
    }
    Ok(())
}

/// Parse every `.material` library with the renderer's material reader.
fn materials(vfs: &Vfs) -> Result<()> {
    let r = m2_render::material::check_install(vfs);
    println!("{} material files", r.files);
    println!("classes: {:?}", r.classes);
    println!("blend modes: {:?}", r.blends);
    for f in r.failed.iter().take(20) {
        println!("failed: {f}");
    }
    if !r.failed.is_empty() {
        bail!("{} failures", r.failed.len());
    }
    Ok(())
}

/// Parse every environment preset (`set/environment/*.set`).
fn envs(vfs: &Vfs) -> Result<()> {
    let all = m2_render::env::check_install(vfs);
    let mut bad = 0;
    for (name, r) in &all {
        match r {
            Ok(e) => println!(
                "{name:32} haze {} {:08x} {}..{}  sun ({:.2} {:.2} {:.2}) x{}  sky {:?}  wind {}",
                if e.haze.enable { "on " } else { "off" },
                e.haze.color,
                e.haze.start,
                e.haze.end,
                e.light.direction[0],
                e.light.direction[1],
                e.light.direction[2],
                e.light.global_intensity,
                e.sky.global_environment,
                e.wind.amplitude
            ),
            Err(err) => {
                bad += 1;
                println!("{name}: {err:#}");
            }
        }
    }
    println!("{} presets, {bad} failed", all.len());
    if bad > 0 {
        bail!("{bad} presets failed");
    }
    Ok(())
}

fn textures(vfs: &Vfs) -> Result<()> {
    let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
    for n in vfs.names() {
        let e = ext(n);
        if !["dds", "tga", "png", "jpg", "bmp"].contains(&e) {
            continue;
        }
        let d = vfs.read(n)?;
        let k = if e == "dds" {
            if d.len() < 128 || &d[..4] != b"DDS " {
                "dds: bad header".to_owned()
            } else {
                let pf_flags = u32::from_le_bytes(d[80..84].try_into().unwrap());
                let caps2 = u32::from_le_bytes(d[112..116].try_into().unwrap());
                let fourcc = String::from_utf8_lossy(&d[84..88]).into_owned();
                let bits = u32::from_le_bytes(d[88..92].try_into().unwrap());
                let shape = if caps2 & 0x200 != 0 { " cube" } else if caps2 & 0x200000 != 0 { " volume" } else { "" };
                if pf_flags & 4 != 0 { format!("dds {fourcc}{shape}") } else { format!("dds rgb{bits} flags {pf_flags:#x}{shape}") }
            }
        } else {
            e.to_owned()
        };
        *kinds.entry(k).or_default() += 1;
    }
    for (k, c) in &kinds {
        println!("{c:>7}  {k}");
    }
    Ok(())
}

/// Which skin slot layout puts vertices next to their bones in the bind pose?
fn skincheck(vfs: &Vfs, dir: &str) -> Result<()> {
    let dir = m2_vfs::normalize(dir);
    let name = dir.rsplit('/').next().unwrap_or("");
    let sk = m2_world::Skeleton::parse(&m2_sdl::parse(&vfs.read(&format!("{dir}/{name}.mdl"))?).map_err(|e| anyhow::anyhow!("{e:?}"))?);
    let world = sk.world();
    let f = m2_mesh::parse(&vfs.read(&format!("{dir}/.mesh"))?)?;
    for m in f.meshes.iter().filter(|m| !m.bones.is_empty()) {
        let view = sk.bones.iter().position(|b| b.views.iter().any(|v| v.0.eq_ignore_ascii_case(&m.name)));
        let Some(view) = view else { continue };
        let vw = world[view];
        for (label, off) in [("names first, extra last", 0i32), ("extra first, names after", -1)] {
            let (mut sum, mut n) = (0f64, 0usize);
            for sm in &m.submeshes {
                let l = m2_mesh::VertexLayout::from_format(sm.format);
                let (Some(bi), Some(po)) = (l.bone_indices, l.position) else { continue };
                for v in sm.first_vertex as usize..(sm.first_vertex + sm.vertex_count) as usize {
                    let raw = m.vertex(v);
                    let slot = sm.bone_palette.get(raw[bi] as usize).copied().unwrap_or(0) as i32 + off;
                    let bone = if slot < 0 || slot as usize >= m.bones.len() { view } else {
                        match sk.find(&m.bones[slot as usize]) { Some(b) => b, None => continue }
                    };
                    let p = vw.transform(m.floats::<3>(v, po));
                    let o = world[bone].pos;
                    sum += ((p[0] - o[0]).powi(2) + (p[1] - o[1]).powi(2) + (p[2] - o[2]).powi(2)).sqrt() as f64;
                    n += 1;
                }
            }
            println!("{}: {label}: mean distance to first bone {:.3} over {n} vertices", m.name, sum / n.max(1) as f64);
        }
    }
    Ok(())
}

/// Compare the first key of each animated bone with the `.mdl` bind pose.
fn animcheck(vfs: &Vfs, dir: &str, anim: &str) -> Result<()> {
    let dir = m2_vfs::normalize(dir);
    let name = dir.rsplit('/').next().unwrap_or("");
    let sk = m2_world::Skeleton::parse(&m2_sdl::parse(&vfs.read(&format!("{dir}/{name}.mdl"))?).map_err(|e| anyhow::anyhow!("{e:?}"))?);
    let a = m2_anim::parse(&vfs.read(&format!("{dir}/{anim}.anm"))?)?;
    println!("{} frames, {} bones, {} key frames", a.frame_count, a.bones.len(), a.frames.len());
    let mut seen = vec![false; a.bones.len()];
    for f in &a.frames {
        for k in &f.keys {
            if std::mem::replace(&mut seen[k.bone as usize], true) { continue }
            let bn = &a.bones[k.bone as usize].name;
            let Some(b) = sk.find(bn) else { println!("{bn}: not in skeleton"); continue };
            let l = &sk.bones[b].local;
            let q = k.rotation.unwrap_or([0.0, 0.0, 0.0, 1.0]);
            println!("{bn:28} frame {:3} flags {:#04x} t {:?} vs pos {:?}", f.frame, k.flags, k.translation.map(|t| t.map(|v| (v * 1000.0).round() / 1000.0)), l.pos.map(|v| (v * 1000.0).round() / 1000.0));
            // quaternion -> rows, both conventions
            let [x, y, z, w] = q;
            let m = [[1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y + z * w), 2.0 * (x * z - y * w)],
                     [2.0 * (x * y - z * w), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z + x * w)],
                     [2.0 * (x * z + y * w), 2.0 * (y * z - x * w), 1.0 - 2.0 * (x * x + y * y)]];
            let (mut d_row, mut d_col) = (0f32, 0f32);
            for i in 0..3 { for j in 0..3 { d_row = d_row.max((m[i][j] - l.rows[i][j]).abs()); d_col = d_col.max((m[j][i] - l.rows[i][j]).abs()); } }
            println!("{:28} rot diff as rows {d_row:.3}, transposed {d_col:.3}", "");
        }
    }
    Ok(())
}

/// Tally the top-level nodes of every `.def` (`{entity ...}` children):
/// these name the entity extenders (components) the game creates.
/// Parse every binary TXML document in the install.
fn txml_all(vfs: &Vfs) -> Result<()> {
    let (mut ok, mut text, mut bad) = (0, 0, 0);
    let names: Vec<String> = vfs.names().into_iter().filter(|n| n.ends_with(".xml")).map(String::from).collect();
    for n in &names {
        let d = vfs.read(n)?;
        if !m2_txml::is_binary(&d) {
            text += 1;
            continue;
        }
        match m2_txml::parse(&d) {
            Ok(_) => ok += 1,
            Err(e) => {
                bad += 1;
                println!("{n}: {e}");
            }
        }
    }
    println!("{ok} binary TXML documents parsed, {bad} failed, {text} plain-text .xml skipped");
    Ok(())
}

/// Load every entity definition; with a name, print that one's typed data.
fn defs(vfs: &Vfs, only: Option<&str>) -> Result<()> {
    let report = m2_def::load_all(vfs)?;
    let (all, bad) = (&report.defs, &report.failed);
    if let Some(name) = only {
        for d in all.iter().filter(|d| d.name.eq_ignore_ascii_case(name)) {
            println!("{} ({})", d.name, d.path);
            println!("  classes: {}", d.classes.join(" "));
            println!("  components: {}", d.nodes.iter().map(|n| n.name.as_str()).collect::<Vec<_>>().join(", "));
            println!("  mover: {:?}", d.mover);
            println!("  rpg: {:#?}", d.rpg.as_ref().map(|r| (r.max_health, r.dps_hth, r.dps_range, r.dps_magic, r.distance, r.angle)));
        }
        return Ok(());
    }
    for (n, e) in bad {
        println!("{n}: {e}");
    }
    let movers = all.iter().filter(|d| d.mover.is_some()).count();
    let rpg = all.iter().filter(|d| d.rpg.is_some()).count();
    println!("{} entity definitions loaded, {} failed; {movers} with a foot mover, {rpg} with combat stats", all.len(), bad.len());
    println!("other .def roots: {:?}", report.other);
    Ok(())
}

fn extenders(vfs: &Vfs) -> Result<()> {
    let mut count: std::collections::BTreeMap<String, usize> = Default::default();
    let (mut files, mut bad) = (0, 0);
    let names: Vec<String> = vfs.names().into_iter().filter(|n| n.ends_with(".def")).map(|n| n.to_string()).collect();
    for n in &names {
        files += 1;
        let Ok(doc) = vfs.read(n).map_err(|_| ()).and_then(|d| m2_sdl::parse(&d).map_err(|_| ())) else { bad += 1; continue };
        for e in doc.nodes().filter(|e| e.name.eq_ignore_ascii_case("entity")) {
            for c in e.children() {
                *count.entry(c.name.clone()).or_default() += 1;
            }
        }
    }
    let mut v: Vec<_> = count.into_iter().collect();
    v.sort_by(|a, b| b.1.cmp(&a.1));
    println!("{files} .def files, {bad} failed to parse, {} distinct node names", v.len());
    for (k, c) in v {
        println!("{c:6} {k}");
    }
    Ok(())
}
