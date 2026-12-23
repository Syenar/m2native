//! Unit tests on hand-written definitions (no install needed).

use super::*;

const IDENT: [[f32; 3]; 4] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [0.0, 0.0, 0.0]];

fn bitmap(size: [u32; 2], axis: [i32; 2], blend: Blend) -> Bitmap {
    Bitmap {
        path: "texture/fx/test.ebm".into(),
        axis,
        blend,
        anim: 0,
        frames: vec![Frame { texture: "texture/fx/test.dds".into(), size, duration: 0.0 }],
        total: 0.0,
    }
}

fn load(src: &str) -> Arc<FxDef> {
    let mut lib = FxLibrary::new();
    lib.add_bitmap("test", bitmap([64, 32], [0, 0], Blend::Blend));
    lib.add_bitmap("waves", bitmap([500, 100], [250, 0], Blend::Blend));
    let d = lib.load_sdl(None, "test.def", src.as_bytes()).unwrap();
    assert!(d.warnings.is_empty(), "{:?}", d.warnings);
    d
}

fn run(inst: &mut FxInstance, ms: u32, step: u32, w: &dyn FxWorld) {
    for _ in 0..ms / step {
        inst.tick(step, w);
    }
}

fn view() -> FxView {
    FxView::look_at([10.0, 0.0, 10.0], [0.0; 3])
}

fn draw(inst: &FxInstance) -> FxOutput {
    let mut o = FxOutput::default();
    inst.draw(&view(), &mut o);
    o
}

fn flow_count(inst: &FxInstance, i: usize) -> usize {
    match &inst.views[i] {
        ViewRt::Flow(f) => f.particles.len(),
        _ => panic!("view {i} is not a flow"),
    }
}

#[test]
fn birth_counts() {
    let w = FlatWorld::default();
    // speed 5/s: one particle every 200 ms.
    let mut a = FxInstance::new(load("{fx {particle_flow {birth {limit 10}{speed 5}}}}"), IDENT, 1);
    run(&mut a, 1000, 100, &w);
    assert_eq!(a.particle_count(), 5);
    run(&mut a, 2000, 100, &w);
    assert_eq!(a.particle_count(), 10, "capped by limit");
    // speed 0 keeps `limit` alive at once.
    let mut b = FxInstance::new(load("{fx {particle_flow {birth {limit 3}}}}"), IDENT, 1);
    run(&mut b, 100, 100, &w);
    assert_eq!(b.particle_count(), 3);
    // batches: whole batches only, while there is room for one.
    let mut c = FxInstance::new(load("{fx {particle_flow {birth {limit 8}{batch 4}}}}"), IDENT, 1);
    run(&mut c, 100, 100, &w);
    assert_eq!(c.particle_count(), 4);
    run(&mut c, 100, 100, &w);
    assert_eq!(c.particle_count(), 8);
    run(&mut c, 300, 100, &w);
    assert_eq!(c.particle_count(), 8);
    // time_to_live stops emission and ends the entity; particles live on.
    let mut d = FxInstance::new(load("{fx {particle_flow {birth {limit 2}{speed 10}{time_to_live 0.25}}}}"), IDENT, 1);
    run(&mut d, 1000, 100, &w);
    assert!(d.finished());
    assert_eq!(d.particle_count(), 2);
    assert!(d.alive());
}

#[test]
fn colour_bytes_wrap() {
    let w = FlatWorld::default();
    let def = load("{fx {particle_flow {birth {limit 1}} {common {\"shape.sprite\" {sprite \"test\"}} {\"effect.brightness\" 1.2} {\"effect.alpha\" 0.5}}}}");
    let mut i = FxInstance::new(def, IDENT, 7);
    run(&mut i, 100, 100, &w);
    let o = draw(&i);
    assert_eq!(o.quads.len(), 1);
    // 255 * 1.2 = 306 wraps to 50; 0.5 * 255 = 127.5 truncates to 127.
    assert_eq!(o.quads[0].color, [50, 50, 50, 127]);
    assert_eq!(o.quads[0].layer, Layer::Alpha);
    assert_eq!(o.quads[0].texture, "texture/fx/test.dds");
}

#[test]
fn animate_and_on_end() {
    let w = FlatWorld::default();
    let def = load(
        "{fx {particle_flow {birth {limit 1}{batch 1}{time_to_live 0.05}} {common {\"shape.sprite\" {sprite \"test\"}}
          {animate 1 {\"effect.alpha\" {from 0}{to 1}{peak}} {on_end {delete}}}}}}",
    );
    let mut i = FxInstance::new(def, IDENT, 3);
    run(&mut i, 50, 50, &w); // born at 50 ms
    run(&mut i, 250, 50, &w); // 300 ms: t = 0.25
    assert_eq!(draw(&i).quads[0].color[3], 127);
    run(&mut i, 250, 50, &w); // 550 ms: t = 0.5, the peak
    assert_eq!(draw(&i).quads[0].color[3], 255);
    run(&mut i, 450, 50, &w); // 1000 ms: t = 0.95
    assert_eq!(i.particle_count(), 1);
    run(&mut i, 50, 50, &w); // 1050 ms: ended, on_end deletes
    assert_eq!(i.particle_count(), 0);
    assert!(!i.alive());
}

#[test]
fn stages_switch_after_test_age() {
    let w = FlatWorld::default();
    let def = load(
        "{fx {particle_flow {birth {limit 1}{batch 1}{time_to_live 0.01}} {init {stage \"1\"}}
          {common {\"shape.sprite\" {sprite \"test\"}}}
          {stages {\"1\" {\"test.age\" 0.2 {stage \"2\"}}} {\"2\" {delete}}}}}",
    );
    let mut i = FxInstance::new(def, IDENT, 3);
    run(&mut i, 250, 50, &w); // 250 ms: age 0.2 in stage 1, moves to stage 2
    assert_eq!(i.particle_count(), 1);
    run(&mut i, 50, 50, &w); // stage 2 deletes
    assert_eq!(i.particle_count(), 0);
}

#[test]
fn random_choices_are_stable_per_particle() {
    let w = FlatWorld::default();
    let def = load(
        "{fx {particle_flow {birth {limit 400}{batch 400}{time_to_live 0.05}}
          {common {\"shape.sprite\" {sprite \"test\"}} {\"test.random\" 0.5 {delete}}
            {split {branch {\"effect.color\" 0xffff0000}} {branch {\"effect.color\" 0xff00ff00}}}}}}",
    );
    let mut i = FxInstance::new(def, IDENT, 11);
    run(&mut i, 100, 100, &w);
    let n = i.particle_count();
    assert!((120..280).contains(&n), "test.random 0.5 kept {n} of 400");
    let first: Vec<[u8; 4]> = draw(&i).quads.iter().map(|q| q.color).collect();
    run(&mut i, 500, 100, &w);
    assert_eq!(i.particle_count(), n, "the same particles pass every tick");
    let later: Vec<[u8; 4]> = draw(&i).quads.iter().map(|q| q.color).collect();
    assert_eq!(first, later, "split keeps each particle's branch");
    let red = first.iter().filter(|c| c[0] == 255 && c[1] == 0).count();
    assert!(red > n / 4 && red < n * 3 / 4, "{red} red of {n}");
}

#[test]
fn billboard_faces_the_camera() {
    let w = FlatWorld::default();
    let def = load("{fx {particle_flow {birth {limit 1}} {common {\"shape.sprite\" {sprite \"test\"}{center_axis}{blend_mode ADD}}}}}");
    let mut i = FxInstance::new(def, IDENT, 1);
    run(&mut i, 100, 100, &w);
    let o = draw(&i);
    let q = &o.quads[0];
    let v = view();
    for c in &q.corners {
        assert!(dot(*c, v.forward).abs() < 1e-5, "corner {c:?} off the view plane");
    }
    // 64 x 32 pixels at 0.05 around the centre; texture y runs down.
    let want0 = add(mul(v.right, -1.6), mul(v.up, 0.8));
    assert!(len(sub(q.corners[0], want0)) < 1e-5);
    let want3 = add(mul(v.right, 1.6), mul(v.up, -0.8));
    assert!(len(sub(q.corners[3], want3)) < 1e-5);
    assert_eq!(q.uv[0], [0.5 / 64.0, 0.5 / 32.0]);
    assert_eq!((q.blend, q.layer, q.target), (Blend::Add, Layer::Alpha, Target::Scene));
}

#[test]
fn delay_groups_start_late() {
    let w = FlatWorld::default();
    let def = load(
        "{fx {particle_flow {birth {limit 1}{time_to_live 0.2}}} {delay 0.5} {particle_flow \"b\" {birth {limit 1}{time_to_live 0.2}}}}",
    );
    assert_eq!(def.views[1].group, 1);
    let mut i = FxInstance::new(def, IDENT, 1);
    run(&mut i, 400, 100, &w);
    assert_eq!((flow_count(&i, 0), flow_count(&i, 1)), (1, 0));
    run(&mut i, 200, 100, &w);
    assert_eq!(flow_count(&i, 1), 1);
    assert!(!i.finished());
    run(&mut i, 400, 100, &w);
    assert!(i.finished(), "both flows ran out");
}

#[test]
fn collide_land_keeps_particles_above_ground() {
    let w = FlatWorld { ground: -2.0, ..FlatWorld::default() };
    let def = load(
        "{fx {particle_flow {axis_z} {birth {limit 1}{batch 1}{time_to_live 0.01}} {init {\"effect.acc\" {z -20}}}
          {common {\"shape.sprite\" {sprite \"test\"}{center_axis}} {\"collide.land\" {restitution 0.5} {\"on_collision(once)\" {tag \"hit\"}}} {\"effect.acc_z\" -10}
            {\"test.tagged\" \"hit\" {\"effect.color\" 0xffff0000}}}}}",
    );
    let mut i = FxInstance::new(def, IDENT, 1);
    let (mut lowest, mut hit_at) = (f32::MAX, None);
    for k in 0..150 {
        i.tick(20, &w);
        let o = draw(&i);
        let z = centre(&o.quads[0].corners)[2];
        lowest = lowest.min(z);
        if hit_at.is_none() && o.quads[0].color == [255, 0, 0, 255] {
            hit_at = Some(k);
        }
    }
    assert!(lowest >= -2.0 - 1e-4, "went through the ground: {lowest}");
    assert!(lowest < -1.99, "never reached the ground: {lowest}");
    // init runs with dt = 1, so effect.acc there is a start velocity of
    // -20 m/s: the 2 m drop takes about 0.1 s, five 20 ms ticks.
    assert!(hit_at.is_some_and(|k| (3..=7).contains(&k)), "on_collision ran at tick {hit_at:?}");
}

#[test]
fn sprite_view_like_water_waves() {
    let w = FlatWorld::default();
    let def = load(
        "{fx {sprite {sprite \"waves\" {timer {mode loop}{duration 2}} {visibility 1 {peak {min 0}{max 1}}}
            {scaley 1 {linear {min 0.1}{max 0.25}}} {scalex 0.25}} {orientation normalXY}} {endless}}",
    );
    let mut e = IDENT;
    e[3] = [5.0, 5.0, 2.0];
    let mut i = FxInstance::new(def, e, 1);
    run(&mut i, 1000, 100, &w);
    let o = draw(&i);
    let q = &o.quads[0];
    assert_eq!(q.color[3], 255, "visibility peaks at tau 0.5");
    assert_eq!(q.layer, Layer::Alpha);
    // Axis 250 0, x scaled by 0.25, y by 0.1 + 0.15 * 0.5.
    let want = [[1.875, 5.0, 2.0], [1.875, 5.875, 2.0], [8.125, 5.0, 2.0], [8.125, 5.875, 2.0]];
    for (c, w) in q.corners.iter().zip(want) {
        assert!(len(sub(*c, w)) < 1e-4, "{c:?} != {w:?}");
    }
    run(&mut i, 60_000, 100, &w);
    assert!(i.alive() && !i.finished(), "endless");
}

#[test]
fn light_view_with_play_timer() {
    let w = FlatWorld::default();
    let def = load(
        "{fx {light {animator {timer {mode play}{duration 6}} {visibility {peak {max 1}{min 0}}} {highlight 0xffff2800}}
          {offset 0 0 15} {intensity 30} {effectonground} {radius 20}}}",
    );
    let mut i = FxInstance::new(def, IDENT, 1);
    run(&mut i, 3000, 100, &w);
    let o = draw(&i);
    assert_eq!(o.lights.len(), 1);
    let l = &o.lights[0];
    assert_eq!(l.position, [0.0, 0.0, 15.0]);
    assert_eq!((l.intensity, l.radius, l.effect_on_ground), (30.0, 20.0, true));
    assert_eq!(l.color, [127.0 / 255.0, 20.0 / 255.0, 0.0]);
    run(&mut i, 3100, 100, &w);
    assert!(draw(&i).lights.is_empty());
    assert!(i.finished(), "a dead light lets the entity go");
}

#[test]
fn disabled_blocks_are_skipped() {
    let def = load("{fx {## particle_flow {birth {limit 5}}} {#+ particle_flow \"x\" {birth {limit 2}} {## common {bogus}}}}");
    let flows: Vec<&FlowDef> = def.flows().collect();
    assert_eq!(flows.len(), 1);
    assert_eq!((flows[0].name.as_str(), flows[0].birth.limit), ("x", 2));
}

#[test]
fn unknown_keys_are_reported() {
    let mut lib = FxLibrary::new();
    let d = lib.load_sdl(None, "t.def", b"{fx {particle_flow {common {\"effect.nonsense\" 1}}} {zones}}").unwrap();
    assert_eq!(d.unknown, [("op:effect.nonsense".to_string(), 1), ("fx:zones".to_string(), 1)]);
    assert!(matches!(d.views[1].view, View::Other(_)));
}

#[test]
fn trace_sprite_view_runs_along_the_bone_x_axis() {
    let w = FlatWorld::default();
    // A bone turned 90 degrees: its x row points along +y.
    let e = [[0.0, 1.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 5.0, 0.0]];
    let mut i = FxInstance::new(load("{fx {sprite {sprite \"test\"} {orientation trace}} {endless}}"), e, 1);
    i.tick(100, &w);
    let o = draw(&i);
    let q = &o.quads[0];
    let x = normalize(sub(q.corners[2], q.corners[0])).unwrap();
    assert!(dot(x, [0.0, 1.0, 0.0]) > 0.999, "{x:?}");
    // y lies across the view, so the quad faces the camera edge-on to x.
    let y = normalize(sub(q.corners[1], q.corners[0])).unwrap();
    assert!(dot(y, view().forward).abs() < 1e-5 && dot(x, y).abs() < 1e-5);
    assert!(len(sub(q.corners[0], [0.0, 5.0, 0.0])) < 1e-5);
}

#[test]
fn skeleton_speed_orientation_keeps_identity_rows() {
    // pf Paint 0x1000e1d0 turns only `origin` and `billboard`; `speed` (3)
    // falls through to the identity like `world` (0).
    let w = FlatWorld::default();
    let def = load(
        "{fx {particle_flow {axis_z} {birth {limit 1}{batch 1}{time_to_live 0.01}} {init {\"effect.acc\" {x 3}{y 4}}}
          {common {\"shape.skeleton\" \"blizzard_base\" {orientation speed}}}}}",
    );
    let mut i = FxInstance::new(def, IDENT, 1);
    i.tick(50, &w);
    let o = draw(&i);
    assert_eq!(o.meshes.len(), 1);
    let m = o.meshes[0].matrix;
    assert_eq!([m[0], m[1], m[2]], [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]);
}

#[test]
fn particle_opacity_rounds_to_nearest() {
    // pf 0x10005b90: round(byte * opacity * 0.003921569), not a floor.
    assert_eq!(opacity_scale(1, 128), 1);
    assert_eq!(opacity_scale(255, 128), 128);
    assert_eq!(opacity_scale(100, 200), 78);
    assert_eq!(opacity_scale(255, 255), 255);
    assert_eq!(opacity_scale(200, 0), 0);
}
