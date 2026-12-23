//! m2tool subcommands for m2-ui.
//!
//!   m2tool ui check [-v]            every layout of every edition parses and
//!                                   every texture, font, colour, template,
//!                                   string and sound it names exists and loads
//!   m2tool ui windows               the window registry of the mounted edition
//!   m2tool ui tree NAME [--size WxH]   component tree with laid-out rectangles
//!   m2tool ui shot NAME OUT.png [--size WxH] [--no-movie] [--frame N]
//!                    [--hover X,Y] [--press X,Y] [--show NAME]...
//!                                   render a window off-screen to PNG
//!   m2tool ui text KEY              look up a localized string
//!   m2tool ui click NAME X,Y [--size WxH]   route a click and print events
//!   m2tool ui regions [NAME] [-v]   lay every window out at the size it was
//!                                   saved at and compare each component with
//!                                   the rectangle the editor stored for it

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use anyhow::{bail, Context, Result};
use m2_ui::{Canvas, Component, DrawCmd, Gui, Image, Input, MouseButton, Painter, Value};
use m2_vfs::{Edition, Vfs};

const USAGE: &str = "usage: m2tool ui check [-v] | windows | tree NAME [--size WxH] | shot NAME OUT.png [--size WxH] [--no-movie] [--frame N] [--hover X,Y] [--press X,Y] [--show NAME]... | text KEY | click NAME X,Y [--size WxH] | regions [NAME] [-v]";

pub fn run(vfs: &Vfs, game: &Path, args: &[String]) -> Result<()> {
    let rest = args.get(1..).unwrap_or(&[]);
    match args.first().map(String::as_str) {
        None | Some("check") => check(game, rest.iter().any(|a| a == "-v")),
        Some("windows") => windows(vfs),
        Some("tree") => tree(vfs, rest),
        Some("shot") => shot(vfs, rest),
        Some("text") => text(vfs, rest),
        Some("click") => click(vfs, rest),
        Some("regions") => regions(vfs, rest),
        Some("help" | "-h" | "--help") => {
            println!("{USAGE}");
            Ok(())
        }
        Some(x) => bail!("unknown ui subcommand {x:?}\n{USAGE}"),
    }
}

fn opt<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).map(String::as_str)
}

fn opts<'a>(args: &'a [String], name: &str) -> Vec<&'a str> {
    args.windows(2).filter(|w| w[0] == name).map(|w| w[1].as_str()).collect()
}

/// Positional arguments: everything that is not an option or its value.
fn positional(args: &[String]) -> Vec<&str> {
    let with_value = ["--size", "--frame", "--hover", "--press", "--show"];
    let mut out = Vec::new();
    let mut i = 0;
    while i < args.len() {
        if with_value.contains(&args[i].as_str()) {
            i += 2;
        } else if args[i].starts_with("--") {
            i += 1;
        } else {
            out.push(args[i].as_str());
            i += 1;
        }
    }
    out
}

fn size(args: &[String]) -> Result<(i32, i32)> {
    let s = opt(args, "--size").unwrap_or("1024x768");
    let (w, h) = s.split_once(['x', 'X']).context("--size WxH")?;
    Ok((w.parse()?, h.parse()?))
}

fn point(s: &str) -> Result<(i32, i32)> {
    let (x, y) = s.split_once(',').context("point X,Y")?;
    Ok((x.trim().parse()?, y.trim().parse()?))
}

fn load(vfs: &Vfs) -> Result<Gui> {
    Gui::load(vfs).context("loading the interface data")
}

fn windows(vfs: &Vfs) -> Result<()> {
    let gui = load(vfs)?;
    for (name, path) in &gui.skin.windows {
        println!("{name:28} {path}");
    }
    println!("{} windows, skin {} ({})", gui.skin.windows.len(), gui.skin.skin_name, gui.skin.skin_dir);
    Ok(())
}

fn text(vfs: &Vfs, args: &[String]) -> Result<()> {
    let key = args.first().context("ui text KEY")?;
    let gui = load(vfs)?;
    match gui.loc.get(key) {
        Some(t) => println!("{t}"),
        None => bail!("no string {key} ({} strings loaded)", gui.loc.len()),
    }
    Ok(())
}

fn tree(vfs: &Vfs, args: &[String]) -> Result<()> {
    let name = positional(args).first().copied().context("ui tree NAME")?;
    let (w, h) = size(args)?;
    let gui = load(vfs)?;
    let mut win = gui.window(vfs, name)?;
    win.layout(w, h);
    fn walk(c: &Component, depth: usize) {
        let r = c.client;
        let mut extra = String::new();
        for k in ["texture", "caption", "text", "font", "align"] {
            let v = c.props.str(k);
            if !v.is_empty() {
                extra.push_str(&format!(" {k}={v:?}"));
            }
        }
        if std::env::var_os("M2_UI_ALL_PROPS").is_some() {
            for (k, v) in &c.props.0 {
                extra.push_str(&format!(" {k}={v:?}"));
            }
        }
        if !c.visible() {
            extra.push_str(" hidden");
        }
        for (m, a) in &c.events {
            extra.push_str(&format!(" {m}->{a}"));
        }
        println!("{:indent$}{} {:?} [{} {} {}x{}]{extra}", "", c.kind, c.name, r.x, r.y, r.w, r.h, indent = depth * 2);
        for l in &c.links {
            println!("{:indent$}  link {} -> {}.{}", "", l.alias, l.child, l.property, indent = depth * 2);
        }
        for ch in &c.children {
            walk(ch, depth + 1);
        }
    }
    walk(&win.root, 0);
    println!("{} components from {}", win.root.count(), win.path);
    Ok(())
}

fn click(vfs: &Vfs, args: &[String]) -> Result<()> {
    let pos = positional(args);
    let (Some(name), Some(p)) = (pos.first(), pos.get(1)) else { bail!("ui click NAME X,Y [--size WxH]") };
    let (x, y) = point(p)?;
    let (w, h) = size(args)?;
    let gui = load(vfs)?;
    let mut win = gui.window(vfs, name)?;
    win.layout(w, h);
    for input in [Input::Move { x, y }, Input::Down { x, y, button: MouseButton::Left }, Input::Up { x, y, button: MouseButton::Left }] {
        for e in win.handle(input) {
            println!("{e:?}");
        }
    }
    Ok(())
}

/// Compare the layout pass with the editor's saved regions.
fn regions(vfs: &Vfs, args: &[String]) -> Result<()> {
    let verbose = args.iter().any(|a| a == "-v");
    let gui = load(vfs)?;
    let names: Vec<String> = match positional(args).first() {
        Some(n) => vec![n.to_string()],
        None => gui.skin.windows.keys().cloned().collect(),
    };
    let (mut total, mut same, mut clamped, mut other, mut windows) = (0, 0, 0, 0, 0);
    for name in names {
        let Ok(mut win) = gui.window(vfs, &name) else { continue };
        let r = m2_ui::gui::check_regions(&mut win);
        if r.compared == 0 {
            continue;
        }
        windows += 1;
        total += r.compared;
        same += r.matched;
        clamped += r.clamped;
        other += r.other.len();
        if verbose || r.matched != r.compared {
            println!("{name:28} {:5}/{:<5} at {}x{}  ({} under a clamped parent)", r.matched, r.compared, r.size.0, r.size.1, r.clamped);
        }
        if verbose {
            for (c, got, want) in r.other.iter().take(20) {
                println!("    {c}: laid out {got:?}, saved {want:?}");
            }
        }
    }
    println!("{same}/{total} saved component regions reproduced in {windows} windows ({:.2}%); {clamped} differ under a parent the game moves back inside its own parent (can_be_outside false, 0x7bd220), {other} other", 100.0 * same as f64 / total.max(1) as f64);
    Ok(())
}

/// Frame `n` of the main menu background movie, the first entry of
/// `video/mainmenu.playlist`.
fn menu_movie_frame(vfs: &Vfs, n: u64) -> Result<Image> {
    let list = String::from_utf8_lossy(&vfs.read("video/mainmenu.playlist")?).into_owned();
    let first = list.lines().map(str::trim).find(|l| !l.is_empty()).context("empty playlist")?;
    let path = format!("video/{}", m2_vfs::normalize(first));
    let mut m = m2_video::Movie::open(vfs.read(&path)?).with_context(|| format!("opening {path}"))?;
    m.seek_frame(n)?;
    let r = m.picture_rect();
    let f = m.frame().context("no picture")?;
    Ok(Image { width: r.width, height: r.height, rgba: f.to_rgba_region(r) })
}

fn shot(vfs: &Vfs, args: &[String]) -> Result<()> {
    let pos = positional(args);
    let (Some(name), Some(out)) = (pos.first(), pos.get(1)) else { bail!("ui shot NAME OUT.png [--size WxH]") };
    let (w, h) = size(args)?;
    let mut gui = load(vfs)?;
    let mut win = gui.window(vfs, name)?;
    for s in opts(args, "--show") {
        let c = win.root.find_mut(s).with_context(|| format!("no component {s}"))?;
        c.props.set("visible", Value::Bool(true));
    }
    win.layout(w, h);
    if let Some(p) = opt(args, "--hover") {
        let (x, y) = point(p)?;
        win.handle(Input::Move { x, y });
    }
    if let Some(p) = opt(args, "--press") {
        let (x, y) = point(p)?;
        win.handle(Input::Move { x, y });
        win.handle(Input::Down { x, y, button: MouseButton::Left });
    }
    let mut list = gui.draw(vfs, &win, (w, h));
    let full = m2_ui::Rect { x: 0, y: 0, w, h };
    let movie = !args.iter().any(|a| a == "--no-movie") && name.eq_ignore_ascii_case("MENU_MAIN");
    if movie {
        let n: u64 = opt(args, "--frame").map(str::parse).transpose()?.unwrap_or(250);
        let frame = menu_movie_frame(vfs, n)?;
        let r = m2_video::letterbox(frame.width, frame.height, w as u32, h as u32);
        gui.store.images.insert("movie".into(), frame);
        let dst = [r.x as f32, r.y as f32, (r.x + r.width) as f32, (r.y + r.height) as f32];
        list.cmds.insert(0, DrawCmd::Image { key: "movie".into(), dst, clip: full });
    }
    let mut canvas = Canvas::new(w as u32, h as u32, [0, 0, 0, 255]);
    canvas.paint(&list, &gui.store);
    std::fs::write(out, canvas.image.to_png()).with_context(|| format!("writing {out}"))?;
    println!("{} ({}) {w}x{h}: {} components, {} quads{} -> {out}", win.name, win.path, win.root.count(), list.quads(), if movie { ", menu movie behind" } else { "" });
    for m in &gui.missing {
        println!("  missing {m}");
    }
    Ok(())
}

/// Everything one edition's layouts refer to, and what failed.
#[derive(Default)]
struct Tally {
    layouts: usize,
    components: usize,
    textures: BTreeSet<String>,
    fonts: BTreeSet<String>,
    colors: BTreeSet<String>,
    strings: BTreeSet<String>,
    sounds: BTreeSet<String>,
    /// Problem kind to items; `true` in the key's second field marks a
    /// data gap the shipped game also has (reported, not a failure).
    problems: BTreeMap<(bool, String), BTreeSet<String>>,
}

impl Tally {
    fn fail(&mut self, kind: &str, what: String) {
        self.problems.entry((false, kind.to_owned())).or_default().insert(what);
    }

    fn note(&mut self, kind: &str, what: String) {
        self.problems.entry((true, kind.to_owned())).or_default().insert(what);
    }
}

fn collect(c: &Component, t: &mut Tally) {
    t.components += 1;
    for (k, v) in &c.props.0 {
        let Value::Str(s) = v else { continue };
        let s = s.trim();
        if s.is_empty() {
            continue;
        }
        if k.ends_with("texture") {
            t.textures.insert(s.to_ascii_uppercase());
        } else if k.ends_with("font") {
            t.fonts.insert(s.to_ascii_uppercase());
        } else if k.ends_with("color") {
            t.colors.insert(s.to_ascii_uppercase());
        } else if k.ends_with("sound") {
            t.sounds.insert(s.to_ascii_uppercase());
        }
        if s.starts_with('#') && matches!(k.as_str(), "caption" | "text" | "hint" | "inactive_hint") {
            t.strings.insert(s.to_ascii_uppercase());
        }
    }
    for ch in &c.children {
        collect(ch, t);
    }
}

/// Check one mounted edition.
fn check_edition(vfs: &Vfs) -> Result<Tally> {
    let mut gui = load(vfs)?;
    let mut t = Tally::default();
    for w in gui.skin.warnings.clone() {
        t.note("skin data warning", w);
    }
    // Every layout file in the windows folder, listed in the registry or not.
    let mut files: BTreeSet<String> = vfs.names().into_iter().filter(|n| n.starts_with(&gui.skin.windows_dir) && n.ends_with(".xml")).map(str::to_owned).collect();
    for (name, path) in &gui.skin.windows {
        if !vfs.exists(path) {
            t.note("registry entry without a layout file", format!("{name} -> {path}"));
        }
        files.insert(path.clone());
    }
    for path in files.iter().filter(|p| vfs.exists(p)) {
        let win = match gui.window(vfs, path) {
            Ok(w) => w,
            Err(e) => {
                t.fail("layout does not parse", format!("{path}: {e}"));
                continue;
            }
        };
        t.layouts += 1;
        for m in &win.report.missing_templates {
            t.note("template not defined", format!("{m} (in {path})"));
        }
        collect(&win.root, &mut t);
    }
    // Templates are also instantiated by code: check their references too.
    let templates: Vec<_> = gui.skin.templates.values().cloned().collect();
    for te in &templates {
        let mut rep = m2_ui::widget::BuildReport::default();
        let c = Component::build(te, &gui.skin, &mut rep);
        for m in &rep.missing_templates {
            t.note("template not defined", format!("{m} (in templates.xml)"));
        }
        collect(&c, &mut t);
    }
    // Load every defined set, unit and texture file, used or not; then the
    // names the layouts use.
    let full = m2_ui::Rect { x: 0, y: 0, w: 256, h: 256 };
    let defined: Vec<String> = gui.skin.sets.keys().chain(gui.skin.units.keys()).chain(gui.skin.textures.keys()).cloned().collect();
    for name in defined {
        let mut list = m2_ui::DrawList::default();
        gui.draw_texture(vfs, &name, full, 0xFFFF_FFFF, full, &mut list);
    }
    for name in t.textures.clone() {
        if gui.skin.texture_kind(&name).is_none() {
            t.note("texture name not defined", name);
        }
    }
    let sets: Vec<(String, m2_ui::skin::SetDef)> = gui.skin.sets.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    for (name, set) in sets {
        if let Some((_, tuv)) = gui.texture_file(vfs, &set.file) {
            for i in set.cells.iter().filter_map(|c| c.tuv) {
                if i >= tuv.rects.len() {
                    t.fail("tuv index out of range", format!("set {name}: cell {i} of {} entries", tuv.rects.len()));
                }
            }
        }
    }
    let units: Vec<(String, m2_ui::skin::UnitDef)> = gui.skin.units.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    for (name, u) in units {
        if let Some((_, tuv)) = gui.texture_file(vfs, &u.file) {
            if u.tuv >= tuv.rects.len() {
                t.fail("tuv index out of range", format!("unit {name}: {} of {} entries", u.tuv, tuv.rects.len()));
            }
        }
    }
    let defined_fonts: BTreeSet<String> = gui.skin.fonts.keys().cloned().collect();
    for f in t.fonts.clone() {
        if !defined_fonts.contains(&f) {
            t.note("font name not defined", f);
        }
    }
    for f in defined_fonts {
        match gui.font(vfs, &f) {
            Some(font) if font.tuv.rects.len() < 224 => t.fail("font glyph table short", format!("{f}: {} glyphs", font.tuv.rects.len())),
            Some(_) => {}
            None => t.fail("font does not load", f),
        }
    }
    for c in t.colors.clone() {
        if gui.skin.color(&c).is_none() {
            t.note("colour not defined", c);
        }
    }
    for s in t.strings.clone() {
        if gui.loc.get(&s).is_none() {
            t.note("string not localized", s);
        }
    }
    let sound_stems: BTreeSet<String> = vfs
        .names()
        .into_iter()
        .filter(|n| n.starts_with("sound/interface/") && (n.ends_with(".wav") || n.ends_with(".mp3")))
        .filter_map(|n| n.rsplit('/').next().and_then(|f| f.rsplit_once('.')).map(|(s, _)| s.to_ascii_uppercase()))
        .collect();
    for s in t.sounds.clone() {
        if !sound_stems.contains(&s) {
            t.note("sound without a file under sound/interface", s);
        }
    }
    for m in gui.missing.clone() {
        if m.starts_with("texture ") || m.starts_with("font ") || m.starts_with("color ") {
            continue; // names reported above
        }
        t.fail("resource does not load", m);
    }
    if gui.loc.is_empty() {
        t.fail("strings", "locdata.md gave no strings".into());
    }
    Ok(t)
}

fn check(game: &Path, verbose: bool) -> Result<()> {
    let mut failed = false;
    let shown = if verbose { usize::MAX } else { 10 };
    for e in [Edition::Base, Edition::Expansion(1), Edition::Expansion(2), Edition::Expansion(3)] {
        let label = match e {
            Edition::Base => "base".to_string(),
            Edition::Expansion(n) => format!("expansion {n}"),
        };
        let vfs = match Vfs::mount_install(game, e) {
            Ok(v) => v,
            Err(err) => {
                println!("{label}: not mounted ({err})");
                continue;
            }
        };
        let t = check_edition(&vfs).with_context(|| format!("checking {label}"))?;
        println!(
            "{label}: {} layouts, {} components; references: {} texture names, {} fonts, {} colours, {} strings, {} sounds",
            t.layouts,
            t.components,
            t.textures.len(),
            t.fonts.len(),
            t.colors.len(),
            t.strings.len(),
            t.sounds.len()
        );
        for ((note, kind), items) in &t.problems {
            println!("  {} {kind}: {}", if *note { "data gap" } else { "FAIL" }, items.len());
            for i in items.iter().take(shown) {
                println!("    {i}");
            }
            if items.len() > shown {
                println!("    ... {} more (-v lists all)", items.len() - shown);
            }
            failed |= !note;
        }
    }
    if failed {
        bail!("interface check found load failures");
    }
    println!("ok: every layout parses and every defined texture, texture set, unit and font loads");
    Ok(())
}
