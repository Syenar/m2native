//! Checks against the player's install: every fx definition loads, and a
//! few shipped effects run. Skipped when no install is found.

use m2_fx::{check_install, Blend, FlatWorld, FxInstance, FxLibrary, FxOutput, FxView, FxWorld, Target};
use m2_vfs::{Edition, Vfs};

fn install() -> Option<Vfs> {
    let found = std::env::current_dir().ok().and_then(|d| Vfs::find_install(&d).ok()).or_else(|| {
        [
            r"C:\Program Files (x86)\Steam\steamapps\common\Majesty 2 Collection",
            r"D:\SteamLibrary\steamapps\common\Majesty 2 Collection",
            r"C:\GOG Games\Majesty 2 Collection",
        ]
        .iter()
        .map(std::path::PathBuf::from)
        .find(|p| p.join("Majesty2.exe").is_file())
    });
    let Some(game) = found else {
        eprintln!("skipped: no Majesty 2 install");
        return None;
    };
    match Vfs::mount_install(&game, Edition::Base) {
        Ok(v) => Some(v),
        Err(e) => {
            eprintln!("skipped: {e}");
            None
        }
    }
}

/// Ground with some relief and a water plane, so collisions and ground
/// sprites have something to do.
struct Hills;

impl FxWorld for Hills {
    fn ground(&self, x: f32, y: f32) -> f32 {
        (x * 0.3).sin() + (y * 0.2).cos() * 0.5
    }
    fn water_altitude(&self) -> f32 {
        -1.0
    }
    fn wind(&self) -> [f32; 3] {
        [1.5, 0.5, 0.0]
    }
}

const AT: [[f32; 3]; 4] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [40.0, 30.0, 1.0]];

fn camera() -> FxView {
    FxView::look_at([40.0, 0.0, 30.0], [40.0, 30.0, 1.0])
}

fn finite(o: &FxOutput) -> bool {
    o.quads.iter().all(|q| q.corners.iter().flatten().chain(q.uv.iter().flatten()).all(|v| v.is_finite()) && q.depth.is_finite())
        && o.lights.iter().all(|l| l.position.iter().chain(&l.color).all(|v| v.is_finite()))
        && o.meshes.iter().all(|m| m.matrix.iter().flatten().all(|v| v.is_finite()))
}

/// Run `ms` of an effect at 33 ms steps; the most quads, lights and meshes
/// drawn in one frame.
fn run(lib: &mut FxLibrary, vfs: &Vfs, name: &str, ms: u32, world: &dyn FxWorld) -> (usize, usize, usize, FxInstance) {
    let def = lib.get(vfs, name).unwrap_or_else(|e| panic!("{name}: {e:#}"));
    let mut inst = FxInstance::new(def, AT, 0x1234);
    let (view, mut out) = (camera(), FxOutput::default());
    let mut most = (0, 0, 0);
    for _ in 0..ms / 33 {
        inst.tick(33, world);
        out.clear();
        inst.draw(&view, &mut out);
        assert!(finite(&out), "{name}: non-finite output at {} ms", inst.time_ms());
        for q in &out.quads {
            assert!(vfs.exists(&q.texture), "{name}: texture {} not in the VFS", q.texture);
        }
        most = (most.0.max(out.quads.len()), most.1.max(out.lights.len()), most.2.max(out.meshes.len()));
    }
    (most.0, most.1, most.2, inst)
}

#[test]
fn every_fx_definition_loads() {
    let Some(vfs) = install() else { return };
    let r = check_install(&vfs);
    println!("{r}");
    assert!(r.defs > 500, "only {} fx defs found", r.defs);
    assert!(r.failures.is_empty(), "{:#?}", r.failures);
    assert_eq!(r.loaded, r.defs);
    assert!(r.flows > 1000 && r.sprite_shapes > 1000, "{r}");
    assert!(r.unknown.is_empty(), "unknown keys: {:#?}", r.unknown);
    assert!(r.missing_bitmaps.len() * 50 < r.bitmaps, "{:#?}", r.missing_bitmaps);
}

#[test]
fn shipped_effects_run() {
    let Some(vfs) = install() else { return };
    let mut lib = FxLibrary::new();
    let w = Hills;

    // firefly: its first flow is disabled; "Round_Particles" keeps up to 15
    // flares, one born per second.
    let (q, _, _, i) = run(&mut lib, &vfs, "firefly", 5000, &w);
    println!("firefly: {q} quads, {} particles", i.particle_count());
    assert!((3..=15).contains(&q), "firefly: {q} quads");

    // fog: 60 smoke puffs at 6 per second.
    let (q, _, _, i) = run(&mut lib, &vfs, "entity/fx/common/land_fx/fog.def", 5000, &w);
    println!("fog: {q} quads, {} particles", i.particle_count());
    assert!((20..=60).contains(&q), "fog: {q} quads");
    assert!(i.alive());

    // water_white_waves: one endless sprite view, oriented normalXY.
    let (q, _, _, i) = run(&mut lib, &vfs, "water_white_waves", 5000, &w);
    println!("water_white_waves: {q} quads");
    assert_eq!(q, 1);
    assert!(i.alive() && !i.finished());

    // firestorm_hit: a burst of flows, a delayed flow and a delayed decal.
    let def = lib.get(&vfs, "firestorm_hit").unwrap();
    let mut inst = FxInstance::new(def, AT, 7);
    let (view, mut out) = (camera(), FxOutput::default());
    let (mut most, mut glow, mut decal, mut ended_at) = (0, 0, 0, None);
    for _ in 0..5000 / 33 {
        inst.tick(33, &w);
        out.clear();
        inst.draw(&view, &mut out);
        assert!(finite(&out));
        most = most.max(out.quads.len());
        glow = glow.max(out.quads.iter().filter(|q| q.target == Target::Glow).count());
        decal = decal.max(out.quads.iter().filter(|q| q.texture.contains("decal/")).count());
        if ended_at.is_none() && inst.finished() {
            ended_at = Some(inst.time_ms());
        }
    }
    println!("firestorm_hit: {most} quads ({glow} glow, {decal} decal), finished at {ended_at:?} ms");
    assert!(most >= 40, "firestorm_hit: {most} quads");
    assert_eq!(decal, 1);
    // The decal's 7 s timer keeps the entity past the 5 s run.
    assert_eq!(ended_at, None);
    for _ in 0..3000 / 33 {
        inst.tick(33, &w);
    }
    assert!(inst.finished());
}

#[test]
fn every_fx_runs_two_seconds() {
    let Some(vfs) = install() else { return };
    let mut lib = FxLibrary::new();
    let names: Vec<String> =
        vfs.names().into_iter().filter(|n| n.starts_with("entity/fx/") && n.ends_with(".def")).map(str::to_string).collect();
    let (view, mut out) = (camera(), FxOutput::default());
    let worlds: [&dyn FxWorld; 2] = [&Hills, &FlatWorld::default()];
    let (mut ran, mut drew, mut quads, mut lights, mut meshes) = (0, 0, 0usize, 0usize, 0usize);
    let mut blank = Vec::new();
    let mut by_blend = std::collections::BTreeMap::<String, usize>::new();
    for (k, name) in names.iter().enumerate() {
        let Ok(def) = lib.get(&vfs, name) else { continue };
        let mut inst = FxInstance::new(def, AT, k as u32);
        let mut any = false;
        for _ in 0..40 {
            inst.tick(50, worlds[k % 2]);
            out.clear();
            inst.draw(&view, &mut out);
            assert!(finite(&out), "{name}: non-finite output");
            any |= !(out.quads.is_empty() && out.lights.is_empty() && out.meshes.is_empty());
        }
        quads += out.quads.len();
        lights += out.lights.len();
        meshes += out.meshes.len();
        for q in &out.quads {
            *by_blend.entry(format!("{:?}", q.blend)).or_default() += 1;
        }
        ran += 1;
        drew += any as usize;
        if !any {
            blank.push(name.as_str());
        }
    }
    println!("drew nothing in 2 s: {blank:?}");
    println!("{ran} fx ran, {drew} drew something; at 2 s: {quads} quads, {lights} lights, {meshes} meshes; {by_blend:?}");
    assert!(ran > 500);
    assert!(drew * 10 > ran * 8, "only {drew} of {ran} drew anything");
    assert!(by_blend.contains_key(&format!("{:?}", Blend::Add)));
}
