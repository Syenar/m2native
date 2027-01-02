//! Unit poses and the boundary boxes they give the scene storage.
//!
//! A unit's area in the main storage (`World::unit_area`) is its zones'
//! boundary box through its matrix. The box is the model-space box of the
//! posed volumes' boundary points that `eZones::ConstructBoundary`
//! (scene.dll 0x100978f0) leaves; `eZones::Quant` (0x10097d70) rebuilds it
//! when its 0.15 s timer fires and a volume's bone version changed, and
//! `UpdateArea` (0x10096af0) puts it through the entity's matrix [O]. The
//! storage box is that box's corners through the matrix: exact for every
//! standing unit of run probe13-24868 ('bn' box against its 'su' rows) [R].
//!
//! The pose is the animation system's (scene.dll `xBone`, REA decompile):
//! - a state animator (`eStateAnimator`, vt 0x1011bde8) plays a binary
//!   clip at `fps = 50 * speed` (`eStateAnimation` load 0x1001fe30, its
//!   `speed` times 50) times the start's speed; each quant (0x1001f190)
//!   applies the current frame, keys slerped (0x1001ed00), then advances
//!   it by `delta * fps`; past the last frame it stops and a looped one
//!   starts again at frame 0 (shown at once: Start 0x1001f920 applies and
//!   advances in the same call) [O];
//! - a blend (`eBlendAnimator`, vt 0x1011bc44) captures the bones' local
//!   matrices (0x1001c020) and goes to its target clip's first or last
//!   frame (`{blend "pose_to_walk" {pose "walk" begin}}`, 0x1001c5e0):
//!   `t += delta`, weight `clamp(t / duration)`, rotations slerped and
//!   positions lerped (0x1001bd30), stopped once `t >= duration`
//!   (0x1001bed0). Its start runs its first quant at once; a capture within
//!   0.5 of the target's positions and 0.1 of its rotations (acos of the
//!   quaternion dot) gets duration 0.001 [O].
//! - A bone whose bind matrix is mirrored (determinant below 0) has its
//!   third row negated around the quaternion (the animation's per-bone
//!   flag, 0x1001ed00 and 0x1001c020) [O; I: the flag is the bind's
//!   mirroring].

use std::collections::HashMap;
use std::rc::Rc;

use m2_def::EntityDef;
use m2_sdl::Value;
use m2_vfs::Vfs;
use m2_world::{Matrix34, Skeleton};

/// Per-bone local rotation (quaternion x, y, z, w) and position.
pub type Pose = Vec<([f32; 4], [f32; 3])>;

/// One binary clip on the model's skeleton.
pub struct PoseClip {
    pub name: String,
    pub clip: m2_anim::Clip,
    /// The clip track of each skeleton bone.
    pub track: Vec<Option<usize>>,
    /// Frames per second: 50 times the skeleton's `binary` speed.
    pub fps: f32,
    /// The last frame (the frame count less one).
    pub last: f32,
}

/// A blend's target: the clip and whether its first frame (`begin`).
#[derive(Clone, Copy)]
pub struct BlendTo {
    pub clip: usize,
    pub begin: bool,
    /// The FSM state's duration (its `AnimName` speed), seconds.
    pub dur: f32,
}

/// What a unit's model needs to pose it.
pub struct PoseModel {
    pub sk: Skeleton,
    mirror: Vec<bool>,
    scale: f32,
    /// Each volume: its bone, its own frame, its boundary points.
    volumes: Vec<(Option<usize>, Matrix34, Vec<[f32; 3]>)>,
    /// Each volume's shape for traceable.dll, as `volumes` (None: no
    /// shape the port knows).
    shapes: Vec<Option<m2_sim::solid::Convex>>,
    /// Each volume's VA_CONTACT, from its ables word ([`volume_ables`]).
    contact: Vec<bool>,
    /// The def's `{"volumes" {defaultMaterial}}` physics (`/set/materials
    /// .set`, the dummy's without one): the volumes' side of a contact.
    pub material: m2_game::buildings::pieces::Physics,
    pub clips: Vec<PoseClip>,
    /// `move_default`: the walk clip and its speed.
    pub walk: Option<(usize, f32)>,
    /// `pose_to_move_default` and `pose_to_idle_default`.
    pub to_walk: Option<BlendTo>,
    pub to_idle: Option<BlendTo>,
    /// The FSM's way to the corpse (`to_death`, `death_anim`, `death`).
    pub death: Option<DeathModel>,
    /// The AnimationsFSM's graph (`m2_game::anim_fsm`).
    pub fsm: Option<Rc<m2_game::anim_fsm::Fsm>>,
    /// Each subset's move and idle family, by subset index (the
    /// `WorkSubset`'s is `walk`, `to_walk` and `to_idle`).
    pub families: Vec<Family>,
    /// Each FSM state's `{pose}` blend, by state index.
    pub pose_states: Vec<Option<BlendTo>>,
}

/// One subset's move and idle family: its move state's clip and speed,
/// and the `{pose}` states the FSM's paths enter its move and idle states
/// by (`move_fight`, `pose_to_move_fight`, `pose_to_idle_fight`).
#[derive(Clone, Copy, Default)]
pub struct Family {
    pub walk: Option<(usize, f32)>,
    pub to_walk: Option<BlendTo>,
    pub to_idle: Option<BlendTo>,
}

/// A unit's place in its AnimationsFSM's subsets (`World::anim_runs`;
/// absent: the `WorkSubset`, its family playing).
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Default)]
pub struct AnimRun {
    /// The subset the behaviour last switched to (notify 0x39,
    /// AnimationsFSM 0x530cd0 → SwitchSubset).
    pub subset: u8,
    /// The subset whose family the unit plays: it follows `subset` at the
    /// next 'move' request (or idle start) after a switch.
    pub fam: u8,
    /// The behaviour's attack and fear modes as last seen (0x4b3d00 /
    /// 0x4b3e30, 0x4b6290 / 0x4b3410).
    pub attack: bool,
    pub fear: bool,
    /// MoveStep asked the legs for 'move' in its last quant.
    pub move_req: bool,
    /// The path's `{pose}` states ahead of the family's own: the one
    /// playing first, its time and duration.
    pub transit: Option<Transit>,
    /// The unit's attack state (`attack_fight`): its `{pose}` blend or
    /// the clip it plays; the pose stays when the clip stops, until a
    /// request leaves the state.
    pub blow: Option<Blow>,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Transit {
    pub path: Vec<u16>,
    pub t: f32,
    pub dur: f32,
    /// A path the attack mode's end asked for ('idle', 0x4b3e30): its
    /// states play their full time (no legs asking again), then the
    /// family's idle blend.
    pub idle: bool,
    /// Asked for in the legs' quant ahead of the animation's: its first
    /// quant is the next one.
    pub wait: bool,
}

/// The attack state's animation (`AnimRun::blow`).
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Blow {
    /// The clip picked (the model's clip), `None` while the state's
    /// `{pose}` blend runs.
    pub clip: Option<u16>,
    /// The clip's next frame and its frames a second.
    pub frame: f32,
    pub rate: f32,
}

/// A unit's death in its AnimationsFSM: `to_death`'s blend if its state
/// has one (the guards' `pose_to_ag_idle` 0.07 s, the skeletons' none),
/// `death_anim`'s clip at its speed, then the `death` state's blend
/// (`pose_from_death`, 0.5 s, to the death clip's last frame).
#[derive(Clone, Copy)]
pub struct DeathModel {
    pub to_death: Option<BlendTo>,
    pub clip: usize,
    /// Frames a second: the clip's fps times the state's speed.
    pub rate: f32,
    pub from_death: Option<BlendTo>,
}

/// Where a dead unit's death animation is (saved).
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
pub enum DeathAnim {
    /// `to_death`'s blend: its time and duration.
    ToDeath { t: f32, dur: f32 },
    /// The death clip and its next frame.
    Clip { frame: f32 },
    /// `pose_from_death`: its time and duration (FINAL_DEATH sent).
    From { t: f32, dur: f32 },
}

fn quat_of(m: &Matrix34) -> [f32; 4] {
    let r = &m.rows;
    let tr = r[0][0] + r[1][1] + r[2][2];
    let q = if tr > 0.0 {
        let w = (tr + 1.0).sqrt() * 0.5;
        let k = 0.25 / w;
        [(r[1][2] - r[2][1]) * k, (r[2][0] - r[0][2]) * k, (r[0][1] - r[1][0]) * k, w]
    } else if r[0][0] >= r[1][1] && r[0][0] >= r[2][2] {
        let x = (1.0 + r[0][0] - r[1][1] - r[2][2]).sqrt() * 0.5;
        let k = 0.25 / x;
        [x, (r[0][1] + r[1][0]) * k, (r[2][0] + r[0][2]) * k, (r[1][2] - r[2][1]) * k]
    } else if r[1][1] >= r[2][2] {
        let y = (1.0 - r[0][0] + r[1][1] - r[2][2]).sqrt() * 0.5;
        let k = 0.25 / y;
        [(r[0][1] + r[1][0]) * k, y, (r[1][2] + r[2][1]) * k, (r[2][0] - r[0][2]) * k]
    } else {
        let z = (1.0 - r[0][0] - r[1][1] + r[2][2]).sqrt() * 0.5;
        let k = 0.25 / z;
        [(r[2][0] + r[0][2]) * k, (r[1][2] + r[2][1]) * k, z, (r[0][1] - r[1][0]) * k]
    };
    if q[3] < 0.0 { q.map(|v| -v) } else { q }
}

fn det(r: &[[f32; 3]; 3]) -> f32 {
    r[0][0] * (r[1][1] * r[2][2] - r[1][2] * r[2][1]) - r[0][1] * (r[1][0] * r[2][2] - r[1][2] * r[2][0]) + r[0][2] * (r[1][0] * r[2][1] - r[1][1] * r[2][0])
}

fn sdl_f(n: &m2_sdl::Node, k: &str) -> Option<f32> {
    n.child(k).and_then(|c| c.value(0)).and_then(Value::as_f64).map(|v| v as f32)
}

/// The `{pose}` state on the FSM's one-way chain into `death_anim` (each
/// state of it with that single transition): the guards' `to_death`
/// (after `to_death_temp_1`), the heroes' `to_death1` (after `to_death`:
/// hero_warrior's `pose_to_death_2`, 0.075 s), none for the skeletons
/// (`blank01`, `to_death`) [data, every unit FSM].
fn to_death_state(g: &m2_game::anim_fsm::Fsm) -> Option<String> {
    let mut cur = g.states.iter().position(|s| s.name.eq_ignore_ascii_case("death_anim"))?;
    for _ in 0..8 {
        let p = g.states.iter().position(|s| s.next.len() == 1 && s.next[0] as usize == cur)?;
        if g.states[p].work.pose {
            return Some(g.states[p].name.clone());
        }
        cur = p;
    }
    None
}

impl PoseModel {
    pub fn load(vfs: &Vfs, def: &EntityDef, dir: &str, doc: &m2_sdl::Document, scale: f32) -> Option<PoseModel> {
        let sk = Skeleton::parse(doc);
        if sk.bones.is_empty() {
            return None;
        }
        let mirror = sk.bones.iter().map(|b| det(&b.local.rows) < 0.0).collect();
        let (mut volumes, mut shapes, mut contact) = (Vec::new(), Vec::new(), Vec::new());
        for v in doc.nodes().filter(|n| n.name.eq_ignore_ascii_case("volumes")).flat_map(|z| z.children()) {
            let bone = v.child("bone").and_then(|c| c.value(0)).and_then(Value::as_str).and_then(|b| sk.find(b));
            let pts = super::defs::boundary_points_of(v);
            volumes.push((bone, super::defs::volume_frame(v), pts));
            shapes.push(m2_game::buildings::pieces::Shape::of(v).map(|s| super::piecebody::convex(&s)));
            contact.push(volume_ables(&def, &v.name) & (1 << VA_CONTACT) != 0);
        }
        let material = def
            .components("volumes")
            .flat_map(|c| c.children())
            .find(|c| c.name.eq_ignore_ascii_case("defaultMaterial"))
            .and_then(|c| c.value(0))
            .and_then(Value::as_str)
            .map(|m| m2_game::buildings::pieces::Materials::load(vfs).unwrap_or_default().physics(m))
            .unwrap_or(m2_game::buildings::pieces::DUMMY);
        let mut clips: Vec<PoseClip> = Vec::new();
        let mut blends: HashMap<String, (String, bool)> = HashMap::new();
        for skn in def.components("Skeleton") {
            for an in skn.children().filter(|c| c.name.eq_ignore_ascii_case("animation")) {
                for b in an.children() {
                    let Some(n) = b.value(0).and_then(Value::as_str).map(str::to_ascii_lowercase) else { continue };
                    if b.name.eq_ignore_ascii_case("blend") {
                        if let Some(p) = b.child("pose") {
                            let to = p.value(0).and_then(Value::as_str).unwrap_or("").to_ascii_lowercase();
                            let begin = p.values().any(|v| v.as_str().is_some_and(|s| s.eq_ignore_ascii_case("begin")));
                            blends.insert(n, (to, begin));
                        }
                    } else if b.name.eq_ignore_ascii_case("binary") && !clips.iter().any(|c| c.name == n) {
                        let Ok(d) = vfs.read(&format!("{dir}/{n}.anm")) else { continue };
                        let Ok(a) = m2_anim::parse(&d) else { continue };
                        let clip = m2_anim::Clip::new(&a);
                        let track = sk.bones.iter().map(|bn| clip.bones.iter().position(|x| x.eq_ignore_ascii_case(&bn.name))).collect();
                        let last = a.frame_count.saturating_sub(1) as f32;
                        clips.push(PoseClip { name: n, clip, track, fps: 50.0 * sdl_f(b, "speed").unwrap_or(1.0), last });
                    }
                }
            }
        }
        let fsm = def.component("FSM.AnimationsFSM");
        let first = |state: &str| {
            let w = fsm?.children().find(|c| c.name.eq_ignore_ascii_case("StateWork") && c.value(0).and_then(Value::as_str).is_some_and(|n| n.eq_ignore_ascii_case(state)))?;
            let e = w.children().find(|c| c.name.eq_ignore_ascii_case("AnimName"))?;
            Some((e.value(0).and_then(Value::as_str)?.to_ascii_lowercase(), sdl_f(e, "speed").unwrap_or(1.0)))
        };
        let index = |n: &str| clips.iter().position(|c| c.name == n);
        let blend = |state: &str| {
            let (b, dur) = first(state)?;
            let (to, begin) = blends.get(&b)?;
            Some(BlendTo { clip: index(to)?, begin: *begin, dur })
        };
        let walk = first("move_default").and_then(|(n, sp)| Some((index(&n)?, sp)));
        let to_walk = blend("pose_to_move_default");
        let to_idle = blend("pose_to_idle_default");
        let graph = m2_game::anim_fsm::Fsm::load(def).map(Rc::new);
        let death = first("death_anim").and_then(|(n, sp)| {
            let clip = index(&n)?;
            let to_death = graph.as_deref().and_then(to_death_state).and_then(|s| blend(&s));
            Some(DeathModel { to_death, clip, rate: clips[clip].fps * sp, from_death: blend("death") })
        });
        let (mut families, mut pose_states) = (Vec::new(), Vec::new());
        if let Some(g) = graph.as_deref() {
            let state_blend = |s: u16| {
                let w = &g.states[s as usize].work;
                let (b, dur, _) = w.anims.first().filter(|_| w.pose)?;
                let (to, begin) = blends.get(b)?;
                Some(BlendTo { clip: index(to)?, begin: *begin, dur: *dur })
            };
            pose_states = (0..g.states.len() as u16).map(state_blend).collect();
            for k in 0..g.subsets.len() as u8 {
                let sub = Some(k);
                if Some(k) == g.work_subset {
                    families.push(Family { walk, to_walk, to_idle });
                    continue;
                }
                let mv = g.work_state("move", sub);
                let idle = g.work_state("idle", sub);
                let walk = mv.and_then(|s| g.states[s as usize].work.anims.first()).and_then(|(n, sp, _)| Some((index(n)?, *sp)));
                let to_walk = idle.and_then(|s| g.entry(s, "move", sub)).and_then(state_blend);
                let to_idle = mv.and_then(|s| g.entry(s, "idle", sub)).and_then(state_blend);
                families.push(Family { walk, to_walk, to_idle });
            }
        }
        Some(PoseModel { sk, mirror, scale, volumes, shapes, contact, material, clips, walk, to_walk, to_idle, death, fsm: graph, families, pose_states })
    }

    /// The family of subset `k` (the `WorkSubset`'s when there is none).
    pub fn family(&self, k: u8) -> Family {
        self.families.get(k as usize).copied().unwrap_or(Family { walk: self.walk, to_walk: self.to_walk, to_idle: self.to_idle })
    }

    pub fn clip_index(&self, name: &str) -> Option<usize> {
        self.clips.iter().position(|c| c.name.eq_ignore_ascii_case(name))
    }

    pub fn bind(&self) -> Pose {
        self.sk.bones.iter().zip(&self.mirror).map(|(b, &m)| (self.quat(&b.local, m), b.local.pos)).collect()
    }

    fn quat(&self, l: &Matrix34, mirror: bool) -> [f32; 4] {
        let mut l = *l;
        if mirror {
            l.rows[2] = l.rows[2].map(|v| -v);
        }
        quat_of(&l)
    }

    /// The bind pose with `clip`'s tracks at `frame`.
    pub fn clip(&self, clip: usize, frame: f32) -> Pose {
        let mut p = self.bind();
        let Some(c) = self.clips.get(clip) else { return p };
        for (slot, tr) in p.iter_mut().zip(&c.track) {
            let Some(ti) = *tr else { continue };
            let (t, r) = c.clip.sample(ti, frame);
            if let Some(q) = r {
                slot.0 = q;
            }
            if let Some(t) = t {
                slot.1 = t;
            }
        }
        p
    }

    /// The blend target's pose.
    pub fn target(&self, to: BlendTo) -> Pose {
        let last = self.clips.get(to.clip).map_or(0.0, |c| c.last);
        self.clip(to.clip, if to.begin { 0.0 } else { last })
    }

    /// The blend's duration from `from`: 0.001 when every bone the target
    /// animates is within 0.5 and 0.1 rad of it (0x1001c020) [O; I: the
    /// dot taken in the same hemisphere].
    pub fn blend_dur(&self, from: &Pose, to: BlendTo) -> f32 {
        let target = self.target(to);
        let Some(c) = self.clips.get(to.clip) else { return to.dur };
        let (mut dp, mut da) = (0f32, 0f32);
        for (bi, tr) in c.track.iter().enumerate() {
            if tr.is_none() {
                continue;
            }
            let (a, b) = (&from[bi], &target[bi]);
            dp = dp.max(((a.1[0] - b.1[0]).powi(2) + (a.1[1] - b.1[1]).powi(2) + (a.1[2] - b.1[2]).powi(2)).sqrt());
            let d: f32 = (0..4).map(|k| a.0[k] * b.0[k]).sum();
            da = da.max(libm::acosf(d.abs().min(1.0)));
        }
        if dp < 0.5 && da < 0.1 { 0.001 } else { to.dur }
    }

    pub fn world(&self, p: &Pose) -> Vec<Matrix34> {
        let locals: Vec<Matrix34> = p
            .iter()
            .zip(&self.mirror)
            .map(|((q, t), &m)| {
                let mut l = Matrix34::from_quat(*q, *t);
                if m {
                    l.rows[2] = l.rows[2].map(|v| -v);
                }
                l
            })
            .collect();
        self.sk.world_with(&locals)
    }

    /// The posed volumes with a shape, each with its world frame in model
    /// space, the def scale applied: `eVolume::UpdateTransform`
    /// (0x10091a60) makes a volume's matrix (+0x20) its model frame times
    /// its bone's world matrix [O].
    /// Each with its VA_CONTACT.
    pub fn volume_frames(&self, p: &Pose) -> Vec<(m2_sim::solid::Convex, Matrix34, bool)> {
        let world = self.world(p);
        let k = Matrix34 { rows: [[self.scale, 0.0, 0.0], [0.0, self.scale, 0.0], [0.0, 0.0, self.scale]], pos: [0.0; 3] };
        self.volumes
            .iter()
            .zip(&self.shapes)
            .zip(&self.contact)
            .filter_map(|(((bone, local, _), sh), &c)| {
                let bw = bone.and_then(|i| world.get(i).copied()).unwrap_or(Matrix34::IDENTITY);
                Some((sh.clone()?, local.then(&bw).then(&k), c))
            })
            .collect()
    }

    /// Each volume's own frame (the model's, unscaled) with its shape.
    pub fn volume_shapes(&self) -> Vec<(Matrix34, Option<m2_sim::solid::Convex>)> {
        self.volumes.iter().zip(&self.shapes).map(|((_, l, _), s)| (*l, s.clone())).collect()
    }

    /// The model-space box (min x, y, z, max x, y, z) of the posed volumes'
    /// boundary points, the def scale applied (ConstructBoundary).
    pub fn local_box(&self, p: &Pose) -> [f32; 6] {
        self.local_box_with(p, false)
    }

    /// `local_box`, with the grave's volume when `grave`: the tombstone's
    /// spawn (UnitDeath 0x553730 → 0x552d10 with CL 1) adds the entity a
    /// box volume of size (0.8, 0.3, 0.8) at (0, 0, 0.5) on its root bone
    /// (`VolumeAdd`; eBox ctor with 0x3f4ccccd / 0x3e99999a; the local
    /// position +0x74..+0x7c) [O]. The root bone is the entity's matrix
    /// with the model's scale, so in the entity's frame the volume is only
    /// scaled; the box's half extents are half its size [R fight13-38644:
    /// the skeleton 0x4dc04048's rebuild at 123871 ms lists the volume on
    /// its root bone (rows x1.4) and its box's top rises from 0.813 to
    /// 1.26 = (0.5 + 0.4) x 1.4]. `ConstructBoundary` (scene 0x100978f0)
    /// takes every volume (GetBoundaryPoints 0x10091ce0 with VA_NONE), so
    /// the selection bits 0x552d10 sets do not matter here [O].
    pub fn local_box_with(&self, p: &Pose, grave: bool) -> [f32; 6] {
        let world = self.world(p);
        let k = Matrix34 { rows: [[self.scale, 0.0, 0.0], [0.0, self.scale, 0.0], [0.0, 0.0, self.scale]], pos: [0.0; 3] };
        let mut b = [f32::MAX, f32::MAX, f32::MAX, f32::MIN, f32::MIN, f32::MIN];
        if grave {
            let local = Matrix34 { rows: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], pos: [0.0, 0.0, 0.5] };
            let frame = local.then(&k);
            let h = GRAVE_SIZE.map(|s| s * 0.5);
            for i in 0..8 {
                let q = [if i & 1 == 0 { -h[0] } else { h[0] }, if i & 2 == 0 { -h[1] } else { h[1] }, if i & 4 == 0 { -h[2] } else { h[2] }];
                let w = frame.transform(q);
                for j in 0..3 {
                    b[j] = b[j].min(w[j]);
                    b[j + 3] = b[j + 3].max(w[j]);
                }
            }
        }
        for (bone, local, pts) in &self.volumes {
            let bw = bone.and_then(|i| world.get(i).copied()).unwrap_or(Matrix34::IDENTITY);
            let frame = local.then(&bw).then(&k);
            for &q in pts {
                let w = frame.transform(q);
                for i in 0..3 {
                    b[i] = b[i].min(w[i]);
                    b[i + 3] = b[i + 3].max(w[i]);
                }
            }
        }
        b
    }
}

/// The grave volume's box size (0x552d10's eBox).
pub const GRAVE_SIZE: [f32; 3] = [0.8, 0.3, 0.8];

/// Blend two poses (0x1001bd30).
pub fn blend(a: &Pose, b: &Pose, w: f32) -> Pose {
    a.iter().zip(b).map(|(x, y)| (m2_anim::slerp(x.0, y.0, w), std::array::from_fn(|k| x.1[k] + (y.1[k] - x.1[k]) * w))).collect()
}

/// What a unit's legs animation plays outside its idle state (the idle
/// state is `Unit::idle`).
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
pub enum Moving {
    /// The blend into the walk (`pose_to_move_default`): seconds so far
    /// and the duration.
    Blend { t: f32, dur: f32 },
    /// The walk clip's next frame.
    Walk { frame: f32 },
}

/// A unit's pose state (saved, STATE_VERSION 42).
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Default)]
pub struct PoseState {
    /// eZones::Quant's 0.15 s timer (0x10097d88).
    pub zone: m2_sim::timers::Periodic,
    /// The box ConstructBoundary last made (`PoseModel::local_box`).
    pub local: Option<[f32; 6]>,
    /// The bones as the animation last left them.
    pub pose: Option<Pose>,
    /// A blend's captured start pose.
    pub from: Option<Pose>,
    pub moving: Option<Moving>,
    /// The idle clip playing (the model's clip) and its next frame.
    pub idle_next: Option<(u16, f32)>,
    /// The bones changed since the box was made (the bone versions).
    pub dirty: bool,
    /// This quant's pose before the FSM's requests: what a zones extender
    /// quanted ahead of the AnimationsFSM sees (not saved: made and used in
    /// the same entity quant).
    #[serde(skip)]
    pub pre: Option<Pose>,
    /// The pose the zones last boxed (`local`), which the volumes'
    /// matrices follow (UpdateTransform runs in that rebuild, 0x10097d70)
    /// [O]. Saved apart from the rest (STATE_VERSION 51's trailer), so
    /// the state's layout stays 42's.
    #[serde(skip)]
    pub zoned: Option<Pose>,
}

/// One quant of a unit's animation: `idle` its idle state after this
/// quant's `idle_anims`, `delta` seconds. The FSM's requests as run
/// anim13-13568 logs them ('an': eAnimationSystem::Operation) [R]:
/// - an AnimationsFSM's first quant starts its idle state whatever the
///   unit does (every unit of the run, the castle's walkers too); a walk
///   requested then starts at the next quant;
/// - leaving the idle state stops its clip and starts `pose_to_walk`
///   (START|TIME, 0.25 s), whose start quant shows it at `delta / 0.25`;
///   the next quant stops it and starts the walk clip (START, the FSM's
///   speed) at frame 0, which restarts at frame 0 at each end inside the
///   animator's own quant (0x1001f190: past the clip's last frame it stops,
///   and a looping animator starts again at once, ANM_START|ANM_LOOP) [O],
///   so a box made in that quant is frame 0's, not the last frame's
///   [R anim13-13568: the heroes' and peasants' wrap quants, 'bn'/'su'];
/// - a walk that ends stops and starts `pose_to_idle` when the port's idle
///   blend has its first time (`IdleAnim::pose` above 0, a quant after its
///   START), and the idle clip follows when it ends, as `idle_anims` has it.
pub fn animate(m: &PoseModel, st: &mut PoseState, idle: Option<&super::IdleAnim>, was: Option<&super::IdleAnim>, idles: Option<&m2_game::combat::IdleAnims>, delta: f32, fam: &Family) {
    let Family { walk: fam_walk, to_walk: fam_to_walk, to_idle: fam_to_idle } = *fam;
    let first = st.pose.is_none();
    let cur = st.pose.clone().unwrap_or_else(|| m.bind());
    let idle_clip = |anims: &m2_game::combat::IdleAnims| anims.clips.iter().position(|c| c.name.eq_ignore_ascii_case("idle")).or((!anims.clips.is_empty()).then_some(0)).and_then(|k| m.clip_index(&anims.clips[k].name));
    // What the animators playing apply first this quant (the animation
    // system quants before the FSM changes them [R anim13-13568: 'aq'
    // before 'an' in each quant]): a request captures that pose.
    let applied = |st: &PoseState| -> Pose {
        if let Some((c, f)) = st.idle_next {
            let c = c as usize;
            return m.clip(c, f.min(m.clips.get(c).map_or(0.0, |x| x.last)));
        }
        // `pose_to_idle` playing, a quant on from where the last quant
        // left it [R anim13-13568: the boss ogre's 'aq' at 4925 ms, the
        // blend at 0.123 before the FSM's move request].
        if let (None, Some(from), Some(t), Some(anims)) = (&st.moving, &st.from, was.and_then(|i| i.pose).filter(|t| *t > 0.0), idles) {
            let to = fam_to_idle.unwrap_or(BlendTo { clip: idle_clip(anims).unwrap_or(0), begin: true, dur: anims.pose });
            let w = if anims.pose > 0.0 { ((t + delta) / anims.pose).clamp(0.0, 1.0) } else { 1.0 };
            return blend(from, &m.target(to), w);
        }
        match (&st.moving, fam_walk) {
            (Some(Moving::Walk { frame }), Some((wc, _))) => m.clip(wc, frame.min(m.clips[wc].last)),
            (Some(Moving::Blend { t, dur }), _) => match (&st.from, fam_to_walk) {
                (Some(from), Some(to)) => blend(from, &m.target(to), ((t + delta) / dur).min(1.0)),
                _ => cur.clone(),
            },
            _ => cur.clone(),
        }
    };
    // The pose before the FSM's requests: the playing animators' (at a
    // request), else this quant's own.
    let mut pre: Option<Pose> = None;
    let walking = match (idle, idles) {
        (Some(i), Some(_)) => i.pose.is_some_and(|t| t <= 0.0) && st.moving.is_some(),
        _ => true,
    };
    let next = if first && idle.is_none() {
        // The first quant's idle start, frame 0 shown.
        pre = Some(cur.clone());
        match idles.and_then(idle_clip) {
            Some(ci) => {
                st.idle_next = Some((ci as u16, m2_sim::num::st(m.clips[ci].fps as f64 * delta as f64)));
                m.clip(ci, 0.0)
            }
            None => cur.clone(),
        }
    } else if !walking {
        let (i, anims) = (idle.unwrap(), idles.unwrap());
        match i.pose {
            Some(t) if t > 0.0 => {
                if st.moving.is_some() || st.idle_next.is_some() {
                    st.from = Some(applied(st));
                    pre = st.from.clone();
                    st.moving = None;
                    st.idle_next = None;
                }
                let to = fam_to_idle.unwrap_or(BlendTo { clip: idle_clip(anims).unwrap_or(0), begin: true, dur: anims.pose });
                let w = if anims.pose > 0.0 { (t / anims.pose).clamp(0.0, 1.0) } else { 1.0 };
                blend(st.from.as_ref().unwrap_or(&cur), &m.target(to), w)
            }
            Some(_) => cur.clone(),
            None => {
                st.from = None;
                st.moving = None;
                match i.clip.and_then(|k| anims.clips.get(k as usize)) {
                    // The frame shown is the one before this quant's
                    // advance (apply, then advance).
                    Some(c) => match m.clip_index(&c.name) {
                        Some(ci) => {
                            if st.idle_next.is_some_and(|(c, f)| c as usize != ci || f > m.clips[ci].last) {
                                pre = Some(applied(st));
                            }
                            st.idle_next = Some((ci as u16, i.frame));
                            m.clip(ci, (i.frame - c.fps * c.speed * delta).max(0.0))
                        }
                        None => cur.clone(),
                    },
                    None => cur.clone(),
                }
            }
        }
    } else {
        match fam_walk {
            Some((wc, speed)) => {
                let rate = m.clips[wc].fps * speed;
                let last = m.clips[wc].last;
                let mv = if st.idle_next.is_some() { None } else { st.moving.clone() };
                let (pose, mv) = match mv {
                    None => {
                        let from = applied(st);
                        pre = Some(from.clone());
                        st.idle_next = None;
                        let pose = match fam_to_walk {
                            Some(to) => {
                                let dur = m.blend_dur(&from, to);
                                blend(&from, &m.target(to), (delta / dur).min(1.0))
                            }
                            None => from.clone(),
                        };
                        st.from = Some(from);
                        (pose, Moving::Blend { t: delta, dur: fam_to_walk.map_or(0.001, |to| to.dur) })
                    }
                    Some(Moving::Blend { .. }) => {
                        pre = Some(applied(st));
                        st.from = None;
                        (m.clip(wc, 0.0), Moving::Walk { frame: m2_sim::num::st(rate as f64 * delta as f64) })
                    }
                    Some(Moving::Walk { frame }) => {
                        // At the end the animator restarts itself, no FSM
                        // request: what the zones see is frame 0 (0x1001f190) [O].
                        let f = if frame < 0.0 || frame > last { 0.0 } else { frame };
                        (m.clip(wc, f), Moving::Walk { frame: m2_sim::num::st(f as f64 + rate as f64 * delta as f64) })
                    }
                };
                st.moving = Some(mv);
                pose
            }
            None => cur.clone(),
        }
    };
    if next != cur || first {
        st.dirty = true;
    }
    st.pre = Some(pre.unwrap_or_else(|| next.clone()));
    st.pose = Some(next);
}

/// The FSM state the unit's pose stands for in family `fam`: its move
/// state while it walks, the `{pose}` state into it while it blends there,
/// else its idle state (or the blend into it).
fn fam_state(m: &PoseModel, g: &m2_game::anim_fsm::Fsm, st: &PoseState, fam: u8) -> Option<u16> {
    let sub = Some(fam);
    let (mv, idle) = (g.work_state("move", sub), g.work_state("idle", sub));
    let _ = m;
    match (&st.moving, &st.idle_next, &st.from) {
        (Some(Moving::Walk { .. }), ..) => mv,
        (Some(Moving::Blend { .. }), ..) => idle.and_then(|s| g.entry(s, "move", sub)).or(mv),
        (None, None, Some(_)) => mv.and_then(|s| g.entry(s, "idle", sub)).or(idle),
        _ => idle,
    }
}

/// scene.dll's volume ability names, in bit order: the flag-name table
/// DAT_101b0170 as read at run time [R av2s-41644].
const VA_NAMES: [&str; 13] =
    ["visible", "bullet", "overlap", "obstacle", "contact", "contact_ground", "blast", "select", "hole", "holed", "touch", "float", "window"];
/// VA_CONTACT's bit [R av2s-41644: the export reads 4].
const VA_CONTACT: u32 = 4;
/// A fresh volume's ables, DAT_101b0d30 (FUN_10093a70) [R av2s-41644: 251].
const VA_DEFAULT: u32 = 251;

/// A volume's ables word as the game builds it: VolumeAdd starts it at
/// the default, then every `{"volumes"}` block of the def, in order, whose
/// entry names the volume or is `"*"` applies its `{able}`, each flag set
/// for true and cleared for false (FUN_10093950; an unknown name changes
/// nothing) [O]. [R av2u-3108: boss_ogre's selection boxes go 251 → 132
/// at selection_box6.inc's `able` → 148 at its own `{"volumes" {"*" {able
/// {contact 1} ...}}}`, the contact the ogre's hits carry.]
fn volume_ables(def: &EntityDef, name: &str) -> u32 {
    let mut f = VA_DEFAULT;
    for e in def.components("volumes").flat_map(|c| c.children()) {
        if e.name != "*" && !e.name.eq_ignore_ascii_case(name) {
            continue;
        }
        for a in e.children().filter(|c| c.name.eq_ignore_ascii_case("able")).flat_map(|c| c.children()) {
            let Some(bit) = VA_NAMES.iter().position(|n| *n == a.name.as_str()) else { continue };
            let Some(on) = a.value(0).map(|v| v.as_f64().map_or_else(|| v.as_str().is_some_and(|w| w.eq_ignore_ascii_case("true")), |x| x != 0.0)) else { continue };
            if on { f |= 1 << bit } else { f &= !(1 << bit) }
        }
    }
    f
}

/// The attack state `tag` names, enabled in `subset` (`attack_fight`).
pub fn attack_state(m: &PoseModel, tag: &str, subset: u8) -> Option<u16> {
    let g = m.fsm.as_deref()?;
    (0..g.states.len() as u16).find(|&s| g.tagged(s, tag) && g.enabled(s, Some(subset)) && !g.states[s as usize].work.pose)
}

/// The `{pose}` state that enters the attack state, and its blend
/// (`pose_to_attack_fight`: `pose_to_blow_01`).
fn attack_entry(m: &PoseModel, state: u16, subset: u8) -> Option<BlendTo> {
    let g = m.fsm.as_deref()?;
    (0..g.states.len() as u16)
        .find(|&s| g.states[s as usize].work.pose && g.states[s as usize].next.contains(&state) && g.enabled(s, Some(subset)))
        .and_then(|s| m.pose_states.get(s as usize).copied().flatten())
}

/// What the animators playing apply first this quant, for a request that
/// captures it: the idle clip's or the walk's frame, else the pose.
fn applied_now(m: &PoseModel, st: &PoseState, fam: &Family) -> Pose {
    let cur = st.pose.clone().unwrap_or_else(|| m.bind());
    if let Some((c, f)) = st.idle_next {
        let c = c as usize;
        return m.clip(c, f.min(m.clips.get(c).map_or(0.0, |x| x.last)));
    }
    match (&st.moving, fam.walk) {
        (Some(Moving::Walk { frame }), Some((wc, _))) => m.clip(wc, frame.min(m.clips[wc].last)),
        _ => cur,
    }
}

/// One quant of a unit's attack state, after its swing's (`swing_anim`)
/// [O: ActionManager 0x70d6f0's 'attack' request; R fight13-38644, the
/// guard 0x460452b8 and the boss ogre, 'an'/'aq'/'bn']:
/// - the request leaves the state the unit is in for the attack state's
///   `{pose}` blend (`pose_to_attack_fight`: `pose_to_blow_01`, 0.11 s),
///   from what the animators applied first (the guard's walk stopped at
///   110245 ms), its weight the swing's time over the blend's length;
/// - the clip picked as the blend ends (`World::swing_anim`, `Blow`)
///   starts at frame 0 in that quant, then applies its frame and advances
///   (`blow_02` at 2.688 frames after 110309 ms);
/// - a clip that stops leaves the pose; the next swing in the state starts
///   its clip with no blend (the ogre at 33268 ms).
/// `swing` is the swing's FSM time, `None` with no swing (the state held).
/// `false` when the unit is not in its attack state.
pub fn swing_pose(m: &PoseModel, st: &mut PoseState, run: &mut AnimRun, tag: &str, swing: Option<super::fight::SwingFsm>, delta: f32) -> bool {
    let cur = st.pose.clone().unwrap_or_else(|| m.bind());
    let pose = match (swing, &mut run.blow) {
        (Some(f), blow) if f.blend.is_some() => {
            let b = f.blend.unwrap();
            if !matches!(blow, Some(Blow { clip: None, .. })) {
                let from = applied_now(m, st, &m.family(run.fam));
                st.pre = Some(from.clone());
                st.from = Some(from);
                st.moving = None;
                st.idle_next = None;
                run.transit = None;
                run.fam = run.subset;
                run.blow = Some(Blow::default());
            } else {
                st.pre = Some(cur.clone());
            }
            let from = st.from.clone().unwrap_or_else(|| cur.clone());
            match attack_state(m, tag, run.subset).and_then(|s| attack_entry(m, s, run.subset)) {
                Some(to) => blend(&from, &m.target(to), if b > 0.0 { (f.time / b).min(1.0) } else { 1.0 }),
                None => from,
            }
        }
        (_, Some(Blow { clip: Some(c), frame, rate })) => {
            let c = *c as usize;
            let pose = m.clip(c, frame.min(m.clips[c].last));
            if *frame != 0.0 || swing.is_none() {
                st.pre = Some(cur.clone());
            }
            // A clip past its last frame stops on its last key, and the
            // bones stay there [R fight13-38644: the guard's box at
            // 113143 ms, blow_02 stopped a quant before, is its last
            // frame's, not the frame it applied before].
            if swing.is_some() {
                *frame = m2_sim::num::st(*frame as f64 + *rate as f64 * delta as f64);
            }
            pose
        }
        (None, Some(_)) => {
            st.pre = Some(cur.clone());
            cur.clone()
        }
        _ => return false,
    };
    if pose != cur {
        st.dirty = true;
    }
    st.pose = Some(pose);
    true
}

/// The clip a swing picked (`World::swing_anim`, the blend's end or a swing
/// in the attack state): it starts at frame 0 this quant.
pub fn blow_start(m: &PoseModel, st: &mut PoseState, run: &mut AnimRun, clip: &str, rate: f32, tag: &str) {
    let Some(c) = m.clip_index(clip) else { return };
    let cur = st.pose.clone().unwrap_or_else(|| m.bind());
    // What the zones extender ahead of the FSM sees: the blend's last
    // quant applies its full weight before it stops.
    st.pre = Some(match &run.blow {
        Some(Blow { clip: None, .. }) => attack_state(m, tag, run.subset).and_then(|s| attack_entry(m, s, run.subset)).map_or(cur, |to| m.target(to)),
        _ => cur,
    });
    if run.blow.is_none() {
        // A swing straight into the attack state (no `{pose}`, or the
        // state the unit was in): the animators' pose stops.
        st.from = Some(applied_now(m, st, &m.family(run.fam)));
        st.moving = None;
        st.idle_next = None;
        run.transit = None;
        run.fam = run.subset;
    }
    run.blow = Some(Blow { clip: Some(c as u16), frame: 0.0, rate });
}

/// The attack state left for a request (a move, the legs' idle): the next
/// blend starts from the pose the attack left.
pub fn leave_attack(m: &PoseModel, st: &mut PoseState, run: &mut AnimRun) {
    if run.blow.take().is_some() {
        st.from = Some(st.pose.clone().unwrap_or_else(|| m.bind()));
        st.moving = None;
        st.idle_next = None;
    }
}

/// The attack mode's end (Behaviour 0x4b3e30: notify 0x39 "default",
/// then 0x36 with the legs' idle tag → AnimationsFSM 0x5315f0, the legs'
/// search, StartPath and Quant at once) [O], for a unit in its attack
/// state: the path's `{pose}` states ahead of the family's idle blend play
/// from the next quant, each its full time [R fight13-38644: the guard
/// 0x4dc05c08's AttackEntityTask ends at 146089 ms, `pose_to_idle_fight`
/// (`pose_to_ag_idle` 0.25) shows at 146152 at a quant's time].
pub fn attack_end_idle(m: &PoseModel, st: &mut PoseState, run: &mut AnimRun, tag: &str, fight: u8) -> bool {
    let (Some(g), true) = (m.fsm.as_deref(), run.blow.is_some()) else { return false };
    let Some(s) = attack_state(m, tag, fight) else { return false };
    leave_attack(m, st, run);
    let path = g.legs_search(s, "idle", Some(run.subset)).unwrap_or_default();
    let pre: Vec<u16> = path[..path.len().saturating_sub(2)].to_vec();
    if pre.is_empty() {
        return false;
    }
    let cur = st.pose.clone().unwrap_or_else(|| m.bind());
    let dur = m.pose_states.get(pre[0] as usize).copied().flatten().map_or(0.0, |to| m.blend_dur(&cur, to));
    run.transit = Some(Transit { path: pre, t: 0.0, dur, idle: true, wait: false });
    true
}

/// The legs' idle request (FootAnimFoot 0x420540: notify 0x36 with the
/// idle tag → AnimationsFSM 0x5315f0, the legs' search 0x531350 from the
/// state the unit is in, StartPath and Quant) [O] for a unit whose family
/// its subset switch disabled: the path's `{pose}` states ahead of the new
/// family's idle blend play first, each its full time, from the next quant
/// (`move_fight` to "idle" under "default": `from_fight`, `from_default`,
/// then `pose_to_idle_default`) [O def FSMs; no recorded case]. `false`
/// when the path has none (the family's own blend starts).
pub fn idle_path(m: &PoseModel, st: &mut PoseState, run: &mut AnimRun) -> bool {
    let Some(g) = m.fsm.as_deref() else { return false };
    if run.fam == run.subset || run.transit.is_some() {
        return false;
    }
    let path = fam_state(m, g, st, run.fam).and_then(|s| g.legs_search(s, "idle", Some(run.subset))).unwrap_or_default();
    let pre: Vec<u16> = path[..path.len().saturating_sub(2)].to_vec();
    if pre.is_empty() {
        return false;
    }
    let from = applied_now(m, st, &m.family(run.fam));
    st.from = Some(from.clone());
    st.moving = None;
    st.idle_next = None;
    let dur = m.pose_states.get(pre[0] as usize).copied().flatten().map_or(0.0, |to| m.blend_dur(&from, to));
    run.transit = Some(Transit { path: pre, t: 0.0, dur, idle: true, wait: true });
    true
}

/// FootAnimFoot's `can_move` (+4, set at the end of its quant 0x420540
/// from 0x420180): the AnimationsFSM's current state carries the `move`
/// tag and is enabled (0x531020: state +0x3c, its tags, bit +8 & 1) [O].
/// Only the move states carry it (`move_default`, `move_fight`), so the
/// legs wait while a path's `{pose}` states play, the family is one its
/// subset disabled, or the family's walk blend runs; the FSM's quant comes
/// before the mover's [R fight13-38644: the guard 0x460452b8's walk armed
/// at 108747 ms first steps at 108933, the quant `ag_walk` starts].
pub fn can_move(run: &AnimRun, st: &PoseState) -> bool {
    run.transit.is_none() && run.fam == run.subset && run.blow.is_none() && matches!(st.moving, Some(Moving::Walk { .. }))
}

/// Before `animate`, the AnimationsFSM's way out of a family its subset
/// switch disabled [O, scene.dll; R fight13-38644: the guard's walk at
/// 108811 ms, its subset switched to "fight" at 108626]:
/// - a 'move' request (MoveStep, the legs out of an enabled move state)
///   takes the path `Fsm::search` gives from the state the unit is in; the
///   path's `{pose}` states ahead of the new family's own play first (the
///   guard's `from_default`, `pose_to_idle` 0.07 s, then `from_fight`,
///   `pose_to_ag_idle` 0.07 s), each blending from the pose it found;
/// - a state whose time reaches its duration (`blend_dur`: 0.001 when the
///   bones are already near its pose, 0x1001c020) ends in the animation
///   system's quant, and the next starts in the same quant at `delta`
///   (the guard's `from_default` at 108872 ms);
/// - while the walk waits the legs ask for 'move' again each quant
///   (FootAnimFoot 0x4203d0 sends it unless the current state and the
///   path's target are both enabled move states [O]), which leaves the
///   state playing for the next (the guard's `from_fight` starts and stops
///   at 108872 ms); with no request (the walk stopped) each state plays its
///   time [R: the guards 0x460452b8 and 0x4dc05c08, and the default
///   family's one-quant `pose_to_walk`];
/// - with the path's own states left, the family switches and `animate`
///   starts its walk blend in the same quant.
///
/// Returns whether the transit holds the pose this quant (`animate` is
/// not run then). A walk that ends mid-way drops it [U: the idle paths
/// out of a disabled family, `from_*` there, are not played].
pub fn transit(m: &PoseModel, st: &mut PoseState, run: &mut AnimRun, walking: bool, delta: f32) -> bool {
    let Some(g) = m.fsm.as_deref() else { return false };
    let req = std::mem::take(&mut run.move_req);
    let cur = st.pose.clone().unwrap_or_else(|| m.bind());
    let mut started = false;
    // The state an idle path is in, left by a move request.
    let mut from_state = None;
    let mut tr = match run.transit.take() {
        Some(tr) if tr.idle && req && walking => {
            from_state = tr.path.first().copied();
            None
        }
        // A path plays on when the walk stops [R fight13-38644: the
        // guard 0x4dc05c08's walk stops at 146212 ms, `from_fight` and
        // `from_default` play their time and `pose_to_walk` starts at
        // 146333].
        Some(mut tr) => {
            if tr.wait {
                tr.wait = false;
            } else {
                tr.t = m2_sim::num::st(tr.t as f64 + delta as f64);
            }
            Some(tr)
        }
        None => None,
    };
    let mut tr = match tr.take() {
        Some(tr) => tr,
        None => {
            if !(req && walking && (run.fam != run.subset || from_state.is_some())) {
                return false;
            }
            let path = from_state.or_else(|| fam_state(m, g, st, run.fam)).and_then(|s| g.legs_search(s, "move", Some(run.subset))).unwrap_or_default();
            let pre: Vec<u16> = path[..path.len().saturating_sub(2)].to_vec();
            if pre.is_empty() {
                // Straight into the family's `{pose}` state: the walk
                // starts again by its blend [R fight13-38644: the boss
                // ogre's walk at 0.7 stops at 29157 ms for `pose_to_walk`
                // and its fight walk at 0.8].
                if !path.is_empty() {
                    st.moving = None;
                    st.idle_next = None;
                }
                run.fam = run.subset;
                return false;
            }
            started = true;
            st.from = Some(cur.clone());
            st.moving = None;
            st.idle_next = None;
            let dur = m.pose_states.get(pre[0] as usize).copied().flatten().map_or(0.0, |to| m.blend_dur(&cur, to));
            Transit { path: pre, t: delta, dur, idle: false, wait: false }
        }
    };
    // The states whose time is up end, the next starting at `delta`.
    let play = |tr: &mut Transit, st: &mut PoseState, mut pose: Pose| -> Pose {
        loop {
            let Some(&s) = tr.path.first() else { return pose };
            let Some(to) = m.pose_states.get(s as usize).copied().flatten() else {
                tr.path.remove(0);
                continue;
            };
            let from = st.from.clone().unwrap_or_else(|| pose.clone());
            if tr.t >= tr.dur {
                pose = m.target(to);
                tr.path.remove(0);
                st.from = Some(pose.clone());
                tr.t = delta;
                tr.dur = tr.path.first().and_then(|&n| m.pose_states.get(n as usize).copied().flatten()).map_or(0.0, |to| m.blend_dur(&pose, to));
                continue;
            }
            return blend(&from, &m.target(to), tr.t / tr.dur);
        }
    };
    let mut pose = play(&mut tr, st, cur.clone());
    // After the FSM's quant the legs ask for 'move' again (the walk still
    // waits on them): the search from the state playing leaves it for the
    // next, which starts from the pose it reached [R fight13-38644: the
    // guard's `from_fight` starts and stops at 108872 ms, its pose far from
    // `from_default`'s; the default family's `pose_to_walk` lasts a quant].
    let skip = !started && req;
    // Whether the request's skip found the path already played out.
    let played_out = tr.path.is_empty();
    if skip && !tr.path.is_empty() {
        tr.path.remove(0);
        st.from = Some(pose.clone());
        tr.t = delta;
        tr.dur = tr.path.first().and_then(|&n| m.pose_states.get(n as usize).copied().flatten()).map_or(0.0, |to| m.blend_dur(&pose, to));
        pose = play(&mut tr, st, pose);
    }
    if pose != cur {
        st.dirty = true;
    }
    // The zones extender ahead of the FSM saw the pose before the request.
    st.pre = Some(if started { cur.clone() } else { pose.clone() });
    st.pose = Some(pose);
    if tr.path.is_empty() {
        run.fam = run.subset;
        // The path's own states all ended in the FSM's quant: the legs'
        // request leaves the family's walk `{pose}` state instead, and the
        // walk clip starts in this quant a quant's frames on [R av2e-30656:
        // the panicking hero's `from_panic` (near `from_default`'s pose)
        // ends at 128851 ms, `pose_to_coward_walk` starts and stops there,
        // `coward_walk` at 2.268].
        if skip && played_out {
            st.moving = Some(Moving::Blend { t: 0.0, dur: 0.0 });
            st.idle_next = None;
            st.from = None;
        }
        return false;
    }
    run.transit = Some(tr);
    true
}

/// One quant of a dead unit's animation (`World::death_poses`); `None` at
/// its death quant. The FSM's death requests as run fight13-38644 logs
/// them [R, 'an'/'aq' of three skeletons and a guard]:
/// - at the death quant `to_death`'s blend starts (START|TIME, its speed
///   the time, so the guard's `pose_to_ag_idle` shows `delta` of 0.07 s),
///   or, with no blend in the state (the skeletons), the death clip starts
///   at once (START), its frame already a quant on (`rate · delta`);
/// - a blend whose time passes its duration in the animation system's
///   quant ends there, and the FSM starts the death clip in the same quant;
/// - the death clip applies its frame and advances; a frame to apply past
///   its last stops it inside the animator's quant (0x1001f190: the clip
///   past its last frame at 116.70 stays a quant, then stops), and the `death`
///   state's `pose_from_death` starts (START|TIME 0.5, the 0.001 of a
///   target the bones are already near, 0x1001c020) with FINAL_DEATH: the
///   skeletons' 3.82 to 3.89 s and the guard's 2.66 s after death.
pub fn animate_death(m: &PoseModel, st: &mut PoseState, death: Option<DeathAnim>, delta: f32) -> Option<DeathAnim> {
    let dm = m.death?;
    let cur = st.pose.clone().unwrap_or_else(|| m.bind());
    let last = m.clips[dm.clip].last;
    let start_clip = |st: &mut PoseState| {
        st.pose = Some(m.clip(dm.clip, 0.0));
        DeathAnim::Clip { frame: m2_sim::num::st(dm.rate as f64 * delta as f64) }
    };
    let next = match death {
        None => {
            st.moving = None;
            st.idle_next = None;
            match dm.to_death {
                Some(to) => {
                    let dur = m.blend_dur(&cur, to);
                    st.pose = Some(blend(&cur, &m.target(to), (delta / dur).min(1.0)));
                    st.from = Some(cur);
                    DeathAnim::ToDeath { t: delta, dur }
                }
                None => start_clip(st),
            }
        }
        Some(DeathAnim::ToDeath { t, dur }) => {
            let t = m2_sim::num::st(t as f64 + delta as f64);
            match dm.to_death {
                Some(to) if t < dur => {
                    st.pose = Some(blend(st.from.as_ref().unwrap_or(&cur), &m.target(to), t / dur));
                    DeathAnim::ToDeath { t, dur }
                }
                _ => start_clip(st),
            }
        }
        Some(DeathAnim::Clip { frame }) => {
            let nf = m2_sim::num::st(frame as f64 + dm.rate as f64 * delta as f64);
            let shown = m.clip(dm.clip, frame.min(last));
            if frame > last {
                let to = dm.from_death.unwrap_or(BlendTo { clip: dm.clip, begin: false, dur: 0.5 });
                let dur = m.blend_dur(&shown, to);
                st.pose = Some(blend(&shown, &m.target(to), (delta / dur).min(1.0)));
                st.from = Some(shown);
                DeathAnim::From { t: delta, dur }
            } else {
                st.pose = Some(shown);
                DeathAnim::Clip { frame: nf }
            }
        }
        Some(DeathAnim::From { t, dur }) => {
            let t = m2_sim::num::st(t as f64 + delta as f64);
            if let Some(to) = dm.from_death {
                st.pose = Some(blend(st.from.as_ref().unwrap_or(&cur), &m.target(to), (t / dur).min(1.0)));
            }
            DeathAnim::From { t, dur }
        }
    };
    st.dirty = true;
    Some(next)
}

#[cfg(test)]
mod ables_tests {
    use super::*;

    /// boss_ogre's two `volumes` blocks, as its def has them [O]: the
    /// selection boxes end with overlap, contact and select (148) as the
    /// game's do [R av2u-3108]; a volume no block names keeps the default.
    #[test]
    fn volume_ables_fold_every_volumes_block_in_order() {
        let def = EntityDef::parse(
            "boss_ogre.def",
            br#"{entity
                {"volumes" {"selection_box1" {able {visible 0}{bullet 0}{overlap 1}{obstacle 0}{contact 0}{contact_ground 0}
                    {blast 0}{hole 0}{holed 0}{touch 0}{float 0}{window 0}{select 1}}}}
                {"volumes" {defaultMaterial "rock"} {"*" {able {visible 0}{obstacle 0}{overlap 1}{contact 1}} {Tags "body"}}}
            }"#,
            None,
        )
        .unwrap();
        assert_eq!(volume_ables(&def, "selection_box1"), 148);
        assert_eq!(volume_ables(&def, "other") & (1 << VA_CONTACT), 1 << VA_CONTACT);
        let bare = EntityDef::parse("x.def", br#"{entity {"volumes" {defaultMaterial "rock"}}}"#, None).unwrap();
        assert_eq!(volume_ables(&bare, "selection_box1"), VA_DEFAULT);
    }
}
