//! pf.dll `particle_flow` definitions and their operator trees.
//!
//! * View loader FUN_1000ed10 (`axis_z`, `offset`, `birth`, `local`), flow
//!   loader FUN_10012a90 (`init`, `common`, `stages`; stages are 1-based,
//!   FUN_10012840), tags (at most 8 per flow, FUN_10012960).
//! * `eBirth` loader 0x1000fff0 (`limit`, `batch`, `speed`, `time_to_live`,
//!   `kill_with_owner`).
//! * Every block is one tree here; each operator carries a pass mask (1 the
//!   simulation pass, 2 the paint pass, containers the OR of their children),
//!   which is what the game's two op lists per block amount to (eDualOperator
//!   LoadEnd 0x1000fdb0). The mask also picks the per-particle random stream.

use std::f32::consts::PI;
use std::sync::Arc;

use m2_sdl::Value;

use crate::rng::Rp;
use crate::sdl::{argb, El};
use crate::sprite::{parse_blend, Bitmap, SpriteDef};
use crate::{Blend, Layer, Loader, Target};

pub(crate) const SIM: u8 = 1;
pub(crate) const PAINT: u8 = 2;

/// pf paint channels (ids DAT_10021af0..ca8).
pub(crate) const CHANNELS: [&str; 23] = [
    "alpha",
    "red",
    "green",
    "blue",
    "prescale_x",
    "prescale_y",
    "prescale_z",
    "scale_x",
    "scale_y",
    "scale_z",
    "preshift_x",
    "preshift_y",
    "preshift_z",
    "shift_x",
    "shift_y",
    "shift_z",
    "prerotate_x",
    "prerotate_y",
    "prerotate_z",
    "rotate_x",
    "rotate_y",
    "rotate_z",
    "frame",
];
pub(crate) const ALPHA: usize = 0;
pub(crate) const SCALE_X: usize = 7;
pub(crate) const FRAME: usize = 22;

pub(crate) fn ch_default(c: usize) -> f32 {
    match c {
        0..=3 => 255.0,
        4..=9 => 1.0,
        _ => 0.0,
    }
}

/// Unit applied at load (eChannelOperator::Load 0x100012f0).
pub(crate) fn ch_unit(c: usize) -> f32 {
    match c {
        0..=3 => 255.0,
        16..=21 => PI / 180.0,
        _ => 1.0,
    }
}

fn channel(name: &str) -> Option<usize> {
    CHANNELS.iter().position(|c| *c == name)
}

/// `eBirth`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Birth {
    /// Most particles alive at once; 0 or less is no limit.
    pub limit: i32,
    pub batch: i32,
    /// Particles per second; 0 keeps `limit` alive.
    pub speed: f32,
    /// Seconds of emission; 0 or less is forever.
    pub time_to_live: f32,
    pub kill_with_owner: bool,
}

impl Default for Birth {
    fn default() -> Self {
        Birth { limit: 0, batch: 0, speed: 0.0, time_to_live: -1.0, kill_with_owner: false }
    }
}

/// shape.sprite orientations (shape+0x30).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PfOrientation {
    Billboard,
    Trace,
    AxisX,
    AxisY,
    AxisZ,
    Horizontal,
}

/// `shape.sprite` (Load 0x1000cc90, post-load 0x1000ca60).
#[derive(Debug, Clone, PartialEq)]
pub struct SpriteShape {
    pub sprite: String,
    pub bitmap: Option<Arc<Bitmap>>,
    pub layer: Option<Layer>,
    pub targets: Vec<Target>,
    pub orientation: PfOrientation,
    /// `blend_mode` (material bits 13..15), overriding the bitmap's blend.
    pub blend: Option<Blend>,
    /// Hot spot at the rectangle centre instead of the bitmap axis.
    pub center_axis: bool,
    /// Material overrides from the sprite block.
    pub(crate) def: Option<Box<SpriteDef>>,
}

impl SpriteShape {
    pub fn blend(&self) -> Blend {
        self.blend.unwrap_or_else(|| self.def.as_ref().map(|d| d.blend()).unwrap_or(Blend::None))
    }

    /// Post-load default: BLEND and above go to the alpha layer.
    pub fn layer(&self) -> Layer {
        self.layer.unwrap_or(if self.blend() >= Blend::Blend { Layer::Alpha } else { Layer::Entity })
    }

    pub fn axis(&self) -> [i32; 2] {
        self.def.as_ref().map(|d| d.axis()).unwrap_or([0, 0])
    }
}

/// shape.skeleton orientations (Paint 0x1000e1d0).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkelOrientation {
    World,
    Origin,
    Billboard,
    Speed,
}

/// `shape.skeleton "entity"`: one mesh instance per particle.
#[derive(Debug, Clone, PartialEq)]
pub struct SkeletonShape {
    pub entity: String,
    pub animation: Option<String>,
    pub orientation: SkelOrientation,
    pub layer: Option<Layer>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Shape {
    Sprite(SpriteShape),
    Skeleton(SkeletonShape),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Cmp {
    Ge,
    Lt,
    Range,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Cont {
    pub mask: u8,
    pub ops: Vec<Op>,
}

impl Cont {
    fn new(ops: Vec<Op>) -> Cont {
        Cont { mask: ops.iter().fold(0, |m, o| m | o.mask()), ops }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Func {
    Linear,
    Peak,
    Sqr,
    Power(Rp),
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Anim {
    Ch(usize),
    Brightness,
    Scale,
    ScaleXy,
    AccZ,
    Speed,
    AnmFrame {
        reverse: bool,
        auto: bool,
    },
    Color {
        from: Option<[f32; 3]>,
        to: Option<[f32; 3]>,
    },
    /// `effect.move` / `effect.acc` animated through eEffectCustom
    /// Interpolate (0x10002680 / 0x10002930): per axis F(from, to, t) x dt
    /// added to the position / velocity; `from` is 0 when absent [I].
    Vector {
        acc: bool,
        from: Option<[Rp; 3]>,
        to: [Rp; 3],
        local: bool,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Entry {
    pub what: Anim,
    pub from: Option<Rp>,
    pub to: Option<Rp>,
    pub func: Func,
}

impl Entry {
    pub fn mask(&self) -> u8 {
        match self.what {
            Anim::AccZ | Anim::Speed | Anim::Vector { .. } => SIM,
            _ => PAINT,
        }
    }
}

/// `animate` (Load 0x100115d0, Apply 0x10011450).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Animate {
    pub dur: Rp,
    pub looped: bool,
    pub async_start: bool,
    pub entries: Vec<Entry>,
    pub on_end: Vec<Op>,
    pub mask: u8,
}

/// `collide.land` (Load 0x10011070, Apply 0x10010dd0 after integration).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Collide {
    pub restitution: f32,
    pub real_reflection: bool,
    pub precized: bool,
    pub on_collision: Vec<Op>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Op {
    /// None restarts the stage clock only.
    Stage(Option<u8>),
    Delete,
    Randomize,
    ChangeFlow(String),
    Tag {
        bit: u8,
        set: bool,
        ops: Cont,
    },
    TestTagged {
        bit: u8,
        want: bool,
        ops: Cont,
    },
    TestStage {
        stage: u8,
        ops: Cont,
    },
    TestAge {
        t: Rp,
        cmp: Cmp,
        born: bool,
        ops: Cont,
    },
    TestSpeed {
        v: Rp,
        cmp: Cmp,
        ops: Cont,
    },
    TestPosition {
        inside: bool,
        radius: Rp,
        ops: Cont,
    },
    TestRandom {
        p: f32,
        ops: Cont,
    },
    Split {
        branches: Vec<Vec<Op>>,
        mask: u8,
    },
    Animate(Box<Animate>),
    PosSphere {
        r: Rp,
        hollow: bool,
        angle: f32,
    },
    PosCylinder {
        r: Rp,
        hollow: bool,
        height: Rp,
    },
    SpeedRadial {
        s: Rp,
        axis: bool,
    },
    SpeedTangent(Rp),
    SpeedCone {
        s: Rp,
        angle: f32,
        hollow: bool,
    },
    SpeedOwner,
    Damping(f32),
    Wind(Rp),
    Attraction {
        k: Rp,
        axis: bool,
    },
    ForceTangent(Rp),
    Move {
        v: [Rp; 3],
        local: bool,
    },
    Acc {
        v: [Rp; 3],
        local: bool,
    },
    AccZ(Rp),
    Speed(Rp),
    CollideLand(Box<Collide>),
    /// Index into [`FlowDef::shapes`]; None is shape.none / shape.default.
    Shape(Option<u16>),
    Channel {
        ch: usize,
        v: Rp,
    },
    Color([f32; 3]),
    Brightness(Rp),
    Scale(Rp),
    ScaleXy(Rp),
    AnmFrame {
        auto: bool,
    },
}

impl Op {
    pub fn mask(&self) -> u8 {
        match self {
            Op::Tag { ops, .. } => SIM | ops.mask,
            Op::TestTagged { ops, .. }
            | Op::TestStage { ops, .. }
            | Op::TestAge { ops, .. }
            | Op::TestSpeed { ops, .. }
            | Op::TestPosition { ops, .. }
            | Op::TestRandom { ops, .. } => ops.mask,
            Op::Split { mask, .. } => *mask,
            Op::Animate(a) => a.mask,
            Op::Channel { .. } | Op::Color(_) | Op::Brightness(_) | Op::Scale(_) | Op::ScaleXy(_) | Op::AnmFrame { .. } => PAINT,
            _ => SIM,
        }
    }
}

/// One `particle_flow` view.
#[derive(Debug, Clone, PartialEq)]
pub struct FlowDef {
    pub name: String,
    /// Added to the emitter position in world space, unrotated.
    pub offset: [f32; 3],
    /// Emitter rotation is the identity instead of the bone rows.
    pub axis_z: bool,
    /// Particles follow the emitter rigidly.
    pub local_cs: bool,
    pub birth: Birth,
    pub stage_names: Vec<String>,
    pub tags: Vec<String>,
    pub shapes: Vec<Shape>,
    pub(crate) init: Vec<Op>,
    pub(crate) common: Vec<Op>,
    pub(crate) stages: Vec<Vec<Op>>,
}

impl FlowDef {
    pub(crate) fn stage(&self, s: u8) -> Option<&[Op]> {
        (s > 0).then(|| self.stages.get(s as usize - 1)).flatten().map(|v| v.as_slice())
    }

    /// Operator count over all blocks, for reports.
    pub fn op_count(&self) -> usize {
        fn count(ops: &[Op]) -> usize {
            ops.iter()
                .map(|o| {
                    1 + match o {
                        Op::Tag { ops, .. }
                        | Op::TestTagged { ops, .. }
                        | Op::TestStage { ops, .. }
                        | Op::TestAge { ops, .. }
                        | Op::TestSpeed { ops, .. }
                        | Op::TestPosition { ops, .. }
                        | Op::TestRandom { ops, .. } => count(&ops.ops),
                        Op::Split { branches, .. } => branches.iter().map(|b| count(b)).sum(),
                        Op::Animate(a) => a.entries.len() + count(&a.on_end),
                        Op::CollideLand(c) => count(&c.on_collision),
                        _ => 0,
                    }
                })
                .sum()
        }
        count(&self.init) + count(&self.common) + self.stages.iter().map(|s| count(s)).sum::<usize>()
    }

    pub(crate) fn load(e: El, ld: &mut Loader) -> FlowDef {
        let mut f = FlowLoader {
            ld,
            flow: FlowDef {
                name: e.str(0).unwrap_or("").to_string(),
                offset: [0.0; 3],
                axis_z: false,
                local_cs: false,
                birth: Birth::default(),
                stage_names: Vec::new(),
                tags: Vec::new(),
                shapes: Vec::new(),
                init: Vec::new(),
                common: Vec::new(),
                stages: Vec::new(),
            },
        };
        // Stage names first, so `stage "n"` can name a later stage.
        if let Some(st) = e.child("stages") {
            f.flow.stage_names = st.children().map(|s| s.name.to_string()).take(254).collect();
        }
        for c in e.children() {
            match c.key().as_str() {
                "offset" => f.flow.offset = c.v3(),
                "axis_z" => f.flow.axis_z = c.flag(),
                "local_cs" | "local" => f.flow.local_cs = c.flag(),
                "birth" => f.flow.birth = birth(c, f.ld),
                "init" => f.flow.init = f.ops(c),
                "common" => f.flow.common = f.ops(c),
                "stages" => {
                    let stages: Vec<Vec<Op>> = c.children().take(254).map(|s| f.ops(s)).collect();
                    f.flow.stages = stages;
                }
                // eView::LoadIt generic keys.
                // notify_owner is a view flag only sprite views use.
                "layer" | "name" | "external_params" | "notify_owner" => {}
                _ => f.ld.unknown("particle_flow", &c),
            }
        }
        f.flow
    }
}

fn birth(e: El, ld: &mut Loader) -> Birth {
    let mut b = Birth::default();
    for c in e.children() {
        match c.key().as_str() {
            "limit" => b.limit = c.f32(0).unwrap_or(0.0) as i32,
            "batch" => b.batch = c.f32(0).unwrap_or(0.0) as i32,
            "speed" => b.speed = c.f32(0).unwrap_or(0.0),
            "time_to_live" => b.time_to_live = c.f32(0).unwrap_or(-1.0),
            "kill_with_owner" => b.kill_with_owner = c.flag(),
            _ => ld.unknown("birth", &c),
        }
    }
    b
}

struct FlowLoader<'l, 'a> {
    ld: &'l mut Loader<'a>,
    flow: FlowDef,
}

impl FlowLoader<'_, '_> {
    fn ops(&mut self, e: El) -> Vec<Op> {
        e.children().filter_map(|c| self.op(c)).collect()
    }

    /// Children as operators, leaving out a container's own option keys.
    fn cont(&mut self, e: El, options: &[&str]) -> Cont {
        let mut ops = Vec::new();
        for c in e.children() {
            if options.iter().any(|o| c.is(o)) {
                continue;
            }
            if c.is("on_changed") {
                ops.extend(self.ops(c));
            } else if let Some(o) = self.op(c) {
                ops.push(o);
            }
        }
        Cont::new(ops)
    }

    fn stage_index(&mut self, name: &str, line: u32) -> u8 {
        match self.flow.stage_names.iter().position(|s| s.eq_ignore_ascii_case(name)) {
            Some(i) => i as u8 + 1,
            None => {
                self.ld.warn(line, format!("{}: Invalid stage \"{name}\"", self.flow.name));
                0
            }
        }
    }

    fn tag(&mut self, name: &str, line: u32) -> Option<u8> {
        if let Some(i) = self.flow.tags.iter().position(|t| t.eq_ignore_ascii_case(name)) {
            return Some(i as u8);
        }
        if self.flow.tags.len() >= 8 {
            self.ld.warn(line, format!("too many tags ({name})"));
            return None;
        }
        self.flow.tags.push(name.to_string());
        Some(self.flow.tags.len() as u8 - 1)
    }

    /// Report option children a leaf op does not read.
    fn options(&mut self, c: &El, allowed: &[&str]) {
        for o in c.children() {
            if !allowed.iter().any(|a| o.is(a)) {
                self.ld.unknown(&c.key(), &o);
            }
        }
    }

    fn op(&mut self, c: El) -> Option<Op> {
        let k = c.key();
        let allowed: &[&str] = match k.as_str() {
            "position.sphere" => &["hollow", "angle"],
            "position.cylinder" => &["hollow", "height"],
            "speed.radial" | "force.attraction" => &["application"],
            "speed.cone" => &["angle", "hollow"],
            "collide.land" => &["precized", "real_reflection", "restitution", "on_collision(once)"],
            "effect.move" | "effect.acc" => &["x", "y", "z", "local_cs", "global_cs"],
            "stage"
            | "delete"
            | "randomize"
            | "change_flow"
            | "speed.tangent"
            | "speed.owner"
            | "force.damping"
            | "force.wind"
            | "force.tangent"
            | "effect.acc_z"
            | "effect.speed"
            | "effect.color"
            | "effect.brightness"
            | "effect.scale"
            | "effect.scale_xy"
            | "effect.anm_frame"
            | "effect.anm_frame[auto]" => &[],
            _ if k.strip_prefix("effect.").and_then(channel).is_some() => &[],
            _ => &["*"],
        };
        if allowed != ["*"] {
            self.options(&c, allowed);
        }
        let rp = |d: f32| c.rp().unwrap_or(Rp::k(d));
        let application_axis = || c.child("application").and_then(|a| a.str(0)).is_some_and(|s| s.eq_ignore_ascii_case("axis"));
        let cmp = |c: &El| match c.child_str("test_type").map(|s| s.to_ascii_lowercase()).as_deref() {
            Some("younger") | Some("slower") => Cmp::Lt,
            Some("range") => Cmp::Range,
            _ => Cmp::Ge,
        };
        Some(match k.as_str() {
            "stage" => Op::Stage(c.str(0).map(|n| self.stage_index(n, c.line()))),
            "delete" => Op::Delete,
            "randomize" => Op::Randomize,
            "change_flow" => Op::ChangeFlow(c.str(0).unwrap_or("").to_string()),
            "tag" | "untag" => {
                let bit = self.tag(c.str(0)?, c.line())?;
                Op::Tag { bit, set: k == "tag", ops: self.cont(c, &[]) }
            }
            "test.tagged" | "test.not_tagged" => {
                let bit = self.tag(c.str(0)?, c.line())?;
                Op::TestTagged { bit, want: k == "test.tagged", ops: self.cont(c, &[]) }
            }
            "test.stage" => {
                let stage = self.stage_index(c.str(0).unwrap_or(""), c.line());
                Op::TestStage { stage, ops: self.cont(c, &[]) }
            }
            "test.age" => {
                let born = c.child_str("time").is_some_and(|s| s.eq_ignore_ascii_case("born"));
                Op::TestAge { t: rp(0.0), cmp: cmp(&c), born, ops: self.cont(c, &["test_type", "time"]) }
            }
            "test.speed" => Op::TestSpeed { v: rp(0.0), cmp: cmp(&c), ops: self.cont(c, &["test_type"]) },
            "test.position" => {
                let inside = !c.values().iter().any(|v| v.as_str().is_some_and(|s| s.eq_ignore_ascii_case("sphere_outside")));
                let radius = c.child_rp("radius").unwrap_or(Rp::k(1.0));
                Op::TestPosition { inside, radius, ops: self.cont(c, &["radius"]) }
            }
            "test.random" => Op::TestRandom { p: c.f32(0).unwrap_or(0.0), ops: self.cont(c, &[]) },
            "split" => {
                let mut branches = Vec::new();
                for b in c.children() {
                    if b.is("branch") {
                        branches.push(self.ops(b));
                    } else {
                        self.ld.unknown("split", &b);
                    }
                }
                if branches.is_empty() {
                    self.ld.warn(c.line(), "split without branches".into());
                    return None;
                }
                let mask = branches.iter().flatten().fold(0, |m, o| m | o.mask());
                Op::Split { branches, mask }
            }
            "animate" => return self.animate(c),
            "position.sphere" => {
                Op::PosSphere { r: rp(1.0), hollow: c.child_flag("hollow"), angle: c.child_f32("angle").unwrap_or(180.0) * (PI / 180.0) }
            }
            "position.cylinder" => {
                Op::PosCylinder { r: rp(1.0), hollow: c.child_flag("hollow"), height: c.child_rp("height").unwrap_or_default() }
            }
            "speed.radial" => Op::SpeedRadial { s: rp(0.0), axis: application_axis() },
            "speed.tangent" => Op::SpeedTangent(rp(0.0)),
            "speed.cone" => {
                Op::SpeedCone { s: rp(0.0), angle: c.child_f32("angle").unwrap_or(30.0) * (PI / 180.0), hollow: c.child_flag("hollow") }
            }
            "speed.owner" => Op::SpeedOwner,
            "force.damping" => Op::Damping(c.f32(0).unwrap_or(0.0)),
            "force.wind" => Op::Wind(rp(1.0)),
            "force.attraction" => Op::Attraction { k: rp(0.0), axis: application_axis() },
            "force.tangent" => Op::ForceTangent(rp(0.0)),
            "effect.move" | "effect.acc" => {
                let v = ["x", "y", "z"].map(|a| c.child_rp(a).unwrap_or_default());
                let local = !(c.has_word("global_cs") || c.has("global_cs"));
                if k == "effect.move" {
                    Op::Move { v, local }
                } else {
                    Op::Acc { v, local }
                }
            }
            "effect.acc_z" => Op::AccZ(rp(0.0)),
            "effect.speed" => Op::Speed(rp(0.0)),
            "collide.land" => {
                // The loader (0x10011070) knows only `on_collision(once)`.
                let on_collision = c.child("on_collision(once)").map(|o| self.ops(o)).unwrap_or_default();
                Op::CollideLand(Box::new(Collide {
                    restitution: c.child_f32("restitution").unwrap_or(0.0),
                    real_reflection: c.child_flag("real_reflection"),
                    precized: c.child_flag("precized"),
                    on_collision,
                }))
            }
            "shape.sprite" => Op::Shape(Some(self.sprite_shape(c))),
            "shape.skeleton" => Op::Shape(Some(self.skeleton_shape(c))),
            "shape.none" | "shape.default" | "shape.point" => Op::Shape(None),
            "effect.color" => {
                let v = c.value(0).and_then(argb).unwrap_or(0xFFFF_FFFF);
                Op::Color(rgb(v))
            }
            "effect.brightness" => Op::Brightness(rp(1.0)),
            "effect.scale" => Op::Scale(rp(1.0)),
            "effect.scale_xy" => Op::ScaleXy(rp(1.0)),
            "effect.anm_frame" => Op::AnmFrame { auto: false },
            "effect.anm_frame[auto]" => Op::AnmFrame { auto: true },
            _ => match k.strip_prefix("effect.").and_then(channel) {
                Some(ch) => Op::Channel { ch, v: rp(0.0).scaled(ch_unit(ch)) },
                None => {
                    self.ld.unknown("op", &c);
                    return None;
                }
            },
        })
    }

    fn animate(&mut self, c: El) -> Option<Op> {
        let dur = c.rp().unwrap_or_default();
        if dur.min() < 1e-5 {
            self.ld.warn(c.line(), "animate: Invalid duration".into());
            return None;
        }
        let mut a = Animate { dur, looped: false, async_start: false, entries: Vec::new(), on_end: Vec::new(), mask: 0 };
        for e in c.children() {
            match e.key().as_str() {
                "loop" => a.looped = e.flag(),
                "async" => a.async_start = e.flag(),
                "on_end" => a.on_end = self.ops(e),
                _ => match entry(&e) {
                    Some(en) => {
                        self.options(&e, &["from", "to", "linear", "peak", "sqr", "power"]);
                        a.entries.push(en)
                    }
                    None => self.ld.unknown("animate", &e),
                },
            }
        }
        a.mask = a.entries.iter().fold(0, |m, e| m | e.mask()) | a.on_end.iter().fold(0, |m, o| m | o.mask());
        Some(Op::Animate(Box::new(a)))
    }

    fn sprite_shape(&mut self, c: El) -> u16 {
        let mut s = SpriteShape {
            sprite: String::new(),
            bitmap: None,
            layer: None,
            targets: vec![Target::Scene],
            orientation: PfOrientation::Billboard,
            blend: None,
            center_axis: false,
            def: None,
        };
        for o in c.children() {
            match o.key().as_str() {
                "sprite" => {
                    let d = SpriteDef::load(o, self.ld);
                    s.sprite = d.name.clone();
                    s.bitmap = d.bitmap.clone();
                    s.def = Some(Box::new(d));
                }
                "layer" => s.layer = o.str(0).and_then(|n| self.ld.layer(n, o.line())),
                "target" => {
                    s.targets.clear();
                    for v in o.values() {
                        match v.as_str().map(|t| t.to_ascii_lowercase()).as_deref() {
                            Some("scene") => s.targets.push(Target::Scene),
                            Some("glow") => s.targets.push(Target::Glow),
                            Some("refraction") => s.targets.push(Target::Refraction),
                            _ => self.ld.warn(o.line(), format!("unknown sprite target {v:?}")),
                        }
                    }
                }
                "orientation" => {
                    s.orientation = match o.str(0).map(|n| n.to_ascii_lowercase()).as_deref() {
                        Some("billboard") => PfOrientation::Billboard,
                        Some("trace") => PfOrientation::Trace,
                        Some("axis_x") => PfOrientation::AxisX,
                        Some("axis_y") => PfOrientation::AxisY,
                        Some("axis_z") => PfOrientation::AxisZ,
                        Some("horizontal") => PfOrientation::Horizontal,
                        other => {
                            self.ld.warn(o.line(), format!("unknown sprite orientation {other:?}"));
                            PfOrientation::Billboard
                        }
                    }
                }
                "blend_mode" => s.blend = o.str(0).and_then(parse_blend),
                "center_axis" => s.center_axis = o.flag(),
                _ => self.ld.unknown("shape.sprite", &o),
            }
        }
        if s.def.is_none() {
            self.ld.warn(c.line(), "No sprite specified".into());
        }
        self.push_shape(Shape::Sprite(s))
    }

    fn skeleton_shape(&mut self, c: El) -> u16 {
        let mut s =
            SkeletonShape { entity: c.str(0).unwrap_or("").to_string(), animation: None, orientation: SkelOrientation::World, layer: None };
        for o in c.children() {
            match o.key().as_str() {
                "entity" => s.entity = o.str(0).unwrap_or("").to_string(),
                "animation" => s.animation = o.str(0).map(str::to_string),
                "layer" => s.layer = o.str(0).and_then(|n| self.ld.layer(n, o.line())),
                "orientation" => {
                    s.orientation = match o.str(0).map(|n| n.to_ascii_lowercase()).as_deref() {
                        Some("origin") => SkelOrientation::Origin,
                        Some("billboard") => SkelOrientation::Billboard,
                        Some("speed") => SkelOrientation::Speed,
                        _ => SkelOrientation::World,
                    }
                }
                "add_view" | "link_to" | "state" | "speed" => {}
                _ => self.ld.unknown("shape.skeleton", &o),
            }
        }
        self.push_shape(Shape::Skeleton(s))
    }

    fn push_shape(&mut self, s: Shape) -> u16 {
        self.flow.shapes.push(s);
        self.flow.shapes.len() as u16 - 1
    }
}

fn rgb(v: u32) -> [f32; 3] {
    [(v >> 16) & 0xff, (v >> 8) & 0xff, v & 0xff].map(|b| b as f32)
}

/// One `{<effect> {from R}{to R}{linear|peak|sqr|power p}}` entry of animate.
fn entry(e: &El) -> Option<Entry> {
    let k = e.key();
    let what = match k.as_str() {
        "effect.brightness" => Anim::Brightness,
        "effect.scale" => Anim::Scale,
        "effect.scale_xy" => Anim::ScaleXy,
        "effect.acc_z" => Anim::AccZ,
        "effect.speed" => Anim::Speed,
        "effect.anm_frame" | "effect.anm_frame[auto]" => Anim::AnmFrame { reverse: e.has_word("reverse"), auto: k.ends_with("[auto]") },
        "effect.move" | "effect.acc" => {
            let v = |n: &str| e.child(n).map(|c| ["x", "y", "z"].map(|a| c.child_rp(a).unwrap_or_default()));
            Anim::Vector { acc: k == "effect.acc", from: v("from"), to: v("to").unwrap_or_default(), local: !e.has_word("global_cs") }
        }
        "effect.color" => {
            let c = |n: &str| e.child(n).and_then(|c| c.value(0).and_then(argb)).map(rgb);
            Anim::Color { from: c("from"), to: c("to").or_else(|| e.value(0).and_then(argb).map(rgb)) }
        }
        _ => Anim::Ch(k.strip_prefix("effect.").and_then(channel)?),
    };
    let unit = match what {
        Anim::Ch(c) => ch_unit(c),
        _ => 1.0,
    };
    let mut func = Func::Linear;
    for c in e.children() {
        match c.key().as_str() {
            "linear" => func = Func::Linear,
            "peak" => func = Func::Peak,
            "sqr" => func = Func::Sqr,
            "power" => func = Func::Power(c.rp().unwrap_or(Rp::k(1.0))),
            _ => {}
        }
    }
    let numeric = |v: &&Value| matches!(v, Value::Int(_) | Value::Float(_) | Value::Str(_));
    let direct = if e.values().first().is_some_and(numeric) { e.rp() } else { None };
    Some(Entry { from: e.child_rp("from").map(|r| r.scaled(unit)), to: e.child_rp("to").or(direct).map(|r| r.scaled(unit)), what, func })
}

impl Func {
    /// FUN_1000e890 and the power functional 0x10003ad0.
    pub fn eval(&self, from: f32, to: f32, t: f32, rng: &mut crate::rng::Lcg) -> f32 {
        match self {
            Func::Linear => from + (to - from) * t,
            Func::Peak => {
                if t < 0.5 {
                    from + 2.0 * t * (to - from)
                } else {
                    to + 2.0 * (t - 0.5) * (from - to)
                }
            }
            Func::Sqr => from + t * t * (to - from),
            Func::Power(p) => from + (to - from) * t.max(0.0).powf(p.sample(rng)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rng::Lcg;

    #[test]
    fn animate_functionals() {
        let mut r = Lcg::new(0);
        assert_eq!(Func::Linear.eval(1.0, 3.0, 0.25, &mut r), 1.5);
        let peak: Vec<f32> = [0.0, 0.25, 0.5, 0.75, 1.0].iter().map(|&t| Func::Peak.eval(0.0, 1.0, t, &mut r)).collect();
        assert_eq!(peak, [0.0, 0.5, 1.0, 0.5, 0.0]);
        assert_eq!(Func::Sqr.eval(0.0, 4.0, 0.5, &mut r), 1.0);
        assert_eq!(Func::Power(Rp::k(3.0)).eval(0.0, 8.0, 0.5, &mut r), 1.0);
        assert_eq!(r.draws, 0);
    }
}
